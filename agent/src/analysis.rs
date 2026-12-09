//! Turns raw samples into a summary and actionable findings.
//!
//! The savings model is intentionally conservative. GPU power is modelled as
//! a fixed baseline plus a part proportional to frame rate:
//!
//! ```text
//! P(fps) = P_static + (P_measured - P_static) * fps / fps_measured
//! ```
//!
//! In reality power falls faster than linearly when clocks drop (voltage drops
//! too), so real savings are usually *higher* than this estimate. A safety
//! margin is added on top, and the result can never go below the driver's
//! minimum power limit, because that is the only knob Overwatt will ever use.

use crate::eco::EcoStats;
use crate::frames::quantile;
use crate::model::{
    Finding, GpuInfo, PacingStats, PacingSummary, Sample, Severity, Summary, UncappedStats,
};
use crate::perf::{PERF_TEMP_LIMIT_C, PerfStats};

/// Share of the default power limit treated as baseline (memory, VRM, fans...).
const STATIC_FRACTION: f64 = 0.15;
/// Extra headroom added to the estimated power need.
const SAFETY_MARGIN: f64 = 0.10;
/// Below this utilisation the GPU is considered idle.
const IDLE_UTIL_PCT: u32 = 10;
/// Above this utilisation the GPU is considered under load.
const LOAD_UTIL_PCT: u32 = 30;
/// Idle draw above this many watts is reported as unusually high.
const IDLE_HIGH_W: f64 = 40.0;
const HOT_TEMP_C: f64 = 83.0;
/// Frame rates at or above this multiple of the target count as "uncapped".
pub const UNCAPPED_FACTOR: f64 = 2.0;
/// Uncapped stretches are reported when they cover at least this share of the session...
const UNCAPPED_MIN_SHARE_PCT: f64 = 10.0;
/// ...and span at least this many samples.
const UNCAPPED_MIN_SAMPLES: usize = 10;

/// Split the samples with a known frame rate into "far above the target" and the
/// rest. Works for any game: it relies only on measured FPS, power and the target.
pub fn uncapped_stats(samples: &[Sample], target_fps: f64) -> Option<UncappedStats> {
    let threshold_fps = target_fps * UNCAPPED_FACTOR;
    // (fps, power) for every sample with a known frame rate.
    type FpsPower = (f64, f64);
    let with_fps: Vec<FpsPower> = samples
        .iter()
        .filter_map(|s| Some((s.fps?, s.power_w?)))
        .collect();
    let (above, rest): (Vec<FpsPower>, Vec<FpsPower>) =
        with_fps.iter().partition(|(f, _)| *f >= threshold_fps);
    if above.len() < UNCAPPED_MIN_SAMPLES {
        return None;
    }
    let share_pct = 100.0 * above.len() as f64 / with_fps.len() as f64;
    if share_pct < UNCAPPED_MIN_SHARE_PCT {
        return None;
    }
    Some(UncappedStats {
        threshold_fps,
        share_pct,
        avg_fps: mean(above.iter().map(|x| x.0))?,
        avg_power_w: mean(above.iter().map(|x| x.1))?,
        rest_avg_power_w: mean(rest.iter().map(|x| x.1)),
    })
}

/// Power cap that would still deliver `target_fps`, clamped to driver limits.
pub fn required_power_w(gpu: &GpuInfo, power_w: f64, fps: f64, target_fps: f64) -> f64 {
    // Nothing to save when the frame rate is already at or below the target, or
    // when the card already draws less than the lowest limit the driver accepts
    // (light games often do): a power limit could not go any lower.
    if !(fps > target_fps && power_w > gpu.min_power_limit_w) || !power_w.is_finite() {
        return power_w;
    }
    let p_static = (gpu.default_power_limit_w * STATIC_FRACTION).min(power_w);
    let needed = p_static + (power_w - p_static) * (target_fps / fps) * (1.0 + SAFETY_MARGIN);
    // Not `clamp`: it panics when its bounds are inverted. Here min < power_w is guaranteed above.
    needed.max(gpu.min_power_limit_w).min(power_w)
}

/// Per-sample version of [`required_power_w`], used for the report's chart.
pub fn sample_cap(gpu: &GpuInfo, s: &Sample, target_fps: f64) -> Option<f64> {
    let loaded = s.gpu_util_pct.is_some_and(|u| u >= LOAD_UTIL_PCT);
    loaded.then_some(())?;
    Some(required_power_w(gpu, s.power_w?, s.fps?, target_fps))
}

fn mean(it: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, n) = it.fold((0.0, 0usize), |(s, n), x| (s + x, n + 1));
    (n > 0).then(|| sum / n as f64)
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let m = v.len() / 2;
    Some(if v.len().is_multiple_of(2) {
        (v[m - 1] + v[m]) / 2.0
    } else {
        v[m]
    })
}

/// Energy in watt-hours using trapezoidal integration over time.
fn energy_wh(points: &[(f64, f64)]) -> Option<f64> {
    if points.len() < 2 {
        return None;
    }
    let joules: f64 = points
        .windows(2)
        .map(|w| (w[1].0 - w[0].0) * (w[0].1 + w[1].1) / 2.0)
        .sum();
    Some(joules / 3600.0)
}

/// Pacing statistics for a set of frame times (ms) and the stutters counted among them.
pub fn pacing_stats(frame_times: &[f64], stutters: u64) -> Option<PacingStats> {
    if frame_times.len() < 30 {
        return None;
    }
    let minutes = frame_times.iter().sum::<f64>() / 60_000.0;
    let mut v = frame_times.to_vec();
    let p99 = quantile(&mut v, 0.99)?;
    (p99 > 0.0 && minutes > 0.0).then(|| PacingStats {
        frames: frame_times.len() as u64,
        low1_fps: 1000.0 / p99,
        stutters,
        stutters_per_min: stutters as f64 / minutes,
    })
}

/// Frame times collected by the recorder, split by the uncapped threshold.
#[derive(Debug, Default, Clone)]
pub struct FrameLog {
    pub all: Vec<f64>,
    pub all_stutters: u64,
    pub near: Vec<f64>,
    pub near_stutters: u64,
}

impl FrameLog {
    /// Add the frames of one sample; `near` is true when the sample's FPS is below
    /// the uncapped threshold.
    pub fn add(&mut self, frame_times: &[f64], stutters: u32, near: bool) {
        self.all.extend_from_slice(frame_times);
        self.all_stutters += u64::from(stutters);
        if near {
            self.near.extend_from_slice(frame_times);
            self.near_stutters += u64::from(stutters);
        }
    }
}

/// Attach smoothness statistics and, when relevant, a finding about stutters.
pub fn add_pacing(summary: &mut Summary, log: &FrameLog) {
    let Some(all) = pacing_stats(&log.all, log.all_stutters) else {
        return;
    };
    let near = pacing_stats(&log.near, log.near_stutters);
    let focus = near.as_ref().unwrap_or(&all);
    if focus.stutters_per_min >= 2.0 {
        summary.findings.push(Finding {
            severity: Severity::Warning,
            code: "stutter".into(),
            message: format!(
                "{} stutters ({:.1} per minute) were measured, frames that took more than twice as long as \
                 the ones around them and fell below your target. The slowest 1% of frames ran at {:.0} FPS. Common causes: VRAM or RAM \
                 running out, shader compilation, background apps, or thermal throttling.",
                focus.stutters, focus.stutters_per_min, focus.low1_fps
            ),
        });
    }
    summary.pacing = Some(PacingSummary {
        all,
        near_target: near,
    });
}

/// Attach eco-mode statistics and an explanatory finding to a summary.
/// Share of gaming samples at which a CPU-bound game counts as limited by the GPU
/// instead: below this average load, the GPU was waiting for the rest of the PC.
const CPU_BOUND_UTIL_PCT: f64 = 80.0;

/// Read-only checks of how the PC ran the game, from data the driver already reports:
/// what limited the frame rate, heat slowdowns and the PCIe link. Each one says what
/// to look at; Overwatt changes none of it.
pub fn checkup(gpu: &GpuInfo, samples: &[Sample]) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut add = |severity, code: &str, message: String| {
        out.push(Finding {
            severity,
            code: code.into(),
            message,
        })
    };
    let gaming: Vec<&Sample> = samples.iter().filter(|s| s.fps.is_some()).collect();
    if gaming.len() < 20 {
        return out;
    }
    let share = |hit: usize, of: usize| 100.0 * hit as f64 / of.max(1) as f64;

    // Limited by the processor: low GPU load while the frame rate moves freely
    // (a frame cap or V-Sync also lowers the load, but pins the frame rate).
    let utils: Vec<f64> = gaming
        .iter()
        .filter_map(|s| s.gpu_util_pct.map(f64::from))
        .collect();
    let mut fps: Vec<f64> = gaming.iter().filter_map(|s| s.fps).collect();
    let free = quantile(&mut fps, 0.95).is_some_and(|top| {
        let pinned = fps
            .iter()
            .filter(|f| (top - **f).abs() <= top * 0.03)
            .count();
        share(pinned, fps.len()) < 60.0
    });
    if let Some(u) = mean(utils.iter().copied()).filter(|u| *u < CPU_BOUND_UTIL_PCT)
        && utils.len() >= 20
        && free
    {
        add(
            Severity::Info,
            "cpu-bound",
            format!(
                "The GPU averaged only {u:.0}% load while gaming: it was waiting for the processor or the \
                 game engine, not the other way round. More GPU power or lower graphics settings will barely \
                 raise FPS here. What helps: closing heavy background apps and lowering settings that load the \
                 processor (view or simulation distance, crowds, physics)."
            ),
        );
    }

    // Held back by the power limit, measured on samples with the normal limit.
    let normal: Vec<&Sample> = gaming
        .iter()
        .copied()
        .filter(|s| s.power_limit_w.is_none() && s.power_capped.is_some())
        .collect();
    let capped = normal
        .iter()
        .filter(|s| s.power_capped == Some(true))
        .count();
    if normal.len() >= 20
        && share(capped, normal.len()) >= 50.0
        && gpu.max_power_limit_w >= gpu.enforced_power_limit_w + 2.0
    {
        add(
            Severity::Info,
            "power-limited",
            format!(
                "The GPU was held back by its power limit during {:.0}% of the time a game was running. \
                 Performance mode can raise the limit from {:.0} W to {:.0} W, the most the driver allows for \
                 this card, for one session; expect a few percent more FPS at most, with more heat and noise.",
                share(capped, normal.len()),
                gpu.enforced_power_limit_w,
                gpu.max_power_limit_w
            ),
        );
    }

    // Slowing down because of heat.
    let thermal: Vec<&Sample> = gaming
        .iter()
        .copied()
        .filter(|s| s.thermal_throttled.is_some())
        .collect();
    let hot = thermal
        .iter()
        .filter(|s| s.thermal_throttled == Some(true))
        .count();
    if thermal.len() >= 20 && share(hot, thermal.len()) >= 5.0 {
        add(
            Severity::Warning,
            "thermal-throttle",
            format!(
                "The GPU slowed itself down because of heat during {:.0}% of the time a game was running. \
                 That costs FPS. Check the case airflow and clean dust from the card and its fans.",
                share(hot, thermal.len())
            ),
        );
    }

    // PCIe link slower than the card and the PC support (measured under load: the
    // link drops at idle on purpose).
    let top_gen = gaming.iter().filter_map(|s| s.pcie_gen).max();
    let top_width = gaming.iter().filter_map(|s| s.pcie_width).max();
    if let (Some(g), Some(w), Some(max_g), Some(max_w)) =
        (top_gen, top_width, gpu.max_pcie_gen, gpu.max_pcie_width)
        && (g < max_g || w < max_w)
    {
        add(
            Severity::Warning,
            "pcie-link",
            format!(
                "While gaming the graphics card ran on PCIe Gen {g} x{w}, but it and this PC support Gen {max_g} \
                 x{max_w}. Check that the card sits in the top full-length slot, that a riser cable is not \
                 limiting it, and the PCIe setting in the BIOS."
            ),
        );
    }
    out
}

/// Describe what performance mode did, honestly: including when the extra power
/// was not used because something else (often the processor) limited the game.
pub fn add_performance(summary: &mut Summary, stats: PerfStats, samples: &[Sample]) {
    let gaming: Vec<&Sample> = samples.iter().filter(|s| s.fps.is_some()).collect();
    let raised: Vec<&Sample> = gaming
        .iter()
        .copied()
        .filter(|s| s.power_limit_w.is_some_and(|l| l > stats.normal_w))
        .collect();
    let normal: Vec<&Sample> = gaming
        .iter()
        .copied()
        .filter(|s| !s.power_limit_w.is_some_and(|l| l > stats.normal_w))
        .collect();
    let mut parts = Vec::new();
    if stats.raised_w < stats.normal_w + 2.0 {
        parts.push(format!(
            "Performance mode changed nothing: the driver does not allow this card more than its current \
             {:.0} W.",
            stats.normal_w
        ));
    } else if raised.is_empty() {
        parts.push(if stats.max_temp_c.is_some_and(|t| t >= PERF_TEMP_LIMIT_C) {
            format!(
                "Performance mode kept the normal limit: the GPU was already at {PERF_TEMP_LIMIT_C:.0} °C or more."
            )
        } else {
            "Performance mode kept the normal limit: no game was presenting frames.".to_string()
        });
    } else {
        let share = 100.0 * raised.len() as f64 / gaming.len().max(1) as f64;
        parts.push(format!(
            "Performance mode raised the power limit from {:.0} W to {:.0} W (the most the driver allows for \
             this card) during {share:.0}% of the time a game was running.",
            stats.normal_w, stats.raised_w
        ));
        let avg_power = mean(raised.iter().filter_map(|s| s.power_w));
        if avg_power.is_some_and(|p| p < stats.normal_w * 0.95) {
            parts.push(format!(
                "The GPU drew {:.0} W on average, below even the normal limit, so the extra power went unused: \
                 this game is limited by something else, often the processor.",
                avg_power.unwrap_or_default()
            ));
        }
        let fps = |v: &[&Sample]| mean(v.iter().filter_map(|s| s.fps));
        if raised.len() >= 10
            && normal.len() >= 10
            && let (Some(a), Some(b)) = (fps(&raised), fps(&normal))
        {
            parts.push(format!(
                "Average frame rate: {a:.0} FPS with the raised limit, {b:.0} FPS with the normal one."
            ));
        }
    }
    if stats.thermal_restores > 0 {
        parts.push(format!(
            "The GPU reached {PERF_TEMP_LIMIT_C:.0} °C {} time{}; each time the normal limit came back at once.",
            stats.thermal_restores,
            if stats.thermal_restores == 1 { "" } else { "s" }
        ));
    }
    if let Some(t) = stats.max_temp_c {
        parts.push(format!("Highest temperature: {t:.0} °C."));
    }
    if stats.changes > 0 {
        parts.push("The normal limit was restored when the session ended.".to_string());
    }
    summary.findings.insert(
        0,
        Finding {
            severity: Severity::Info,
            code: "performance-applied".into(),
            message: parts.join(" "),
        },
    );
    summary.performance = Some(stats);
}

pub fn add_eco(summary: &mut Summary, stats: EcoStats, samples: &[Sample]) {
    let lowered: Vec<&Sample> = samples
        .iter()
        .filter(|s| s.power_limit_w.is_some())
        .collect();
    let with_fps = samples.iter().filter(|s| s.fps.is_some()).count();
    if !lowered.is_empty() && with_fps > 0 {
        let share = 100.0 * lowered.len() as f64 / with_fps as f64;
        let avg_limit =
            mean(lowered.iter().filter_map(|s| s.power_limit_w)).unwrap_or(stats.ceiling_w);
        let restores = match stats.performance_restores {
            0 => "Frame rate never fell below your target.".to_string(),
            1 => "Frame rate fell below your target once; full power was restored immediately."
                .to_string(),
            n => format!(
                "Frame rate fell below your target {n} times; each time full power was restored immediately."
            ),
        };
        summary.findings.insert(
            0,
            Finding {
                severity: Severity::Info,
                code: "eco-applied".into(),
                message: format!(
                    "Eco mode lowered the power limit during {share:.0}% of the time a game was running, to {avg_limit:.0} W on average \
                     (from {:.0} W). {restores} The original limit was restored when the session ended. With a lowered \
                     limit the GPU works at full load, so the game can respond slightly later; for fast-paced games a \
                     frame cap is usually the better trade.",
                    stats.ceiling_w
                ),
            },
        );
    } else {
        summary.findings.insert(
            0,
            Finding {
                severity: Severity::Info,
                code: "eco-applied".into(),
                message: "Eco mode was on but did not need to lower the power limit: the game never ran far \
                          enough above your target."
                    .into(),
            },
        );
    }
    summary.eco = Some(stats);
}

/// Average frame rate this far above the target makes a frame cap worth suggesting.
const FRAME_CAP_FACTOR: f64 = 1.2;
/// Extra time per frame (ms) a cap may add and still feel the same as no cap.
const SAME_FEEL_MS: f64 = 1.0;
/// Average GPU load while gaming at which frames start to queue up.
const GPU_BOUND_PCT: f64 = 95.0;

/// Two frame caps worth suggesting for a session that ran well above its target:
/// one just below the target (most saving) and, when the game ran fast enough, one
/// that adds at most [`SAME_FEEL_MS`] per frame (saves less, feels the same).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CapAdvice {
    pub max_saving_fps: f64,
    pub max_saving_w: f64,
    pub max_saving_extra_ms: f64,
    pub same_feel: Option<(f64, f64, f64)>,
}

pub fn cap_advice(
    gpu: &GpuInfo,
    with_fps: &[(f64, f64, f64)],
    target_fps: f64,
) -> Option<CapAdvice> {
    let avg_fps = mean(with_fps.iter().map(|x| x.2))?;
    if with_fps.len() < 20 || avg_fps < target_fps * FRAME_CAP_FACTOR {
        return None;
    }
    // Watts a cap at `cap` FPS would remove, averaged over the gaming samples.
    let saving = |cap: f64| {
        mean(
            with_fps
                .iter()
                .map(|&(_, p, f)| p - required_power_w(gpu, p, f, cap)),
        )
        .unwrap_or(0.0)
    };
    // A few frames below the refresh rate keeps variable refresh (G-SYNC/FreeSync) active.
    let max_cap = (target_fps - 3.0).max(30.0).round();
    let same_cap = (1000.0 / (1000.0 / avg_fps + SAME_FEEL_MS) / 5.0).ceil() * 5.0;
    let same_feel = (same_cap >= max_cap + 15.0).then(|| {
        (
            same_cap,
            saving(same_cap),
            1000.0 / same_cap - 1000.0 / avg_fps,
        )
    });
    Some(CapAdvice {
        max_saving_fps: max_cap,
        max_saving_w: saving(max_cap),
        max_saving_extra_ms: 1000.0 / max_cap - 1000.0 / avg_fps,
        same_feel,
    })
}

pub fn summarize(gpu: GpuInfo, samples: &[Sample], target_fps: f64) -> Summary {
    let power: Vec<(f64, f64)> = samples
        .iter()
        .filter_map(|s| Some((s.t, s.power_w?)))
        .collect();
    let duration_s = samples.last().map_or(0.0, |s| s.t) - samples.first().map_or(0.0, |s| s.t);

    let loaded: Vec<&Sample> = samples
        .iter()
        .filter(|s| s.gpu_util_pct.is_some_and(|u| u >= LOAD_UTIL_PCT))
        .collect();
    let with_fps: Vec<(f64, f64, f64)> = loaded
        .iter()
        .filter_map(|s| Some((s.t, s.power_w?, s.fps?)))
        .collect();

    // Savings: per sample, how many watts a power cap could have removed.
    let savings: Vec<(f64, f64)> = with_fps
        .iter()
        .map(|&(t, p, f)| (t, p - required_power_w(&gpu, p, f, target_fps)))
        .collect();
    let avg_loaded_power = mean(with_fps.iter().map(|x| x.1));
    let est_savings_w = mean(savings.iter().map(|x| x.1));
    let est_savings_pct = est_savings_w
        .zip(avg_loaded_power)
        .filter(|(_, p)| *p > 0.0)
        .map(|(s, p)| 100.0 * s / p);

    // Idle means the desktop: low load *and* no game presenting frames. Loading
    // screens and menus inside a game also have low load but are not idle.
    let idle: Vec<f64> = samples
        .iter()
        .filter(|s| s.gpu_util_pct.is_some_and(|u| u < IDLE_UTIL_PCT) && s.fps.is_none())
        .filter_map(|s| s.power_w)
        .collect();
    let idle_count = idle.len();
    let idle_median_power_w = median(idle);

    let avg_fps = mean(with_fps.iter().map(|x| x.2));
    let top_app = {
        let mut counts = std::collections::HashMap::<&str, usize>::new();
        for app in samples.iter().filter_map(|s| s.app.as_deref()) {
            *counts.entry(app).or_default() += 1;
        }
        counts
            .into_iter()
            .max_by_key(|(_, n)| *n)
            .map(|(a, _)| a.to_owned())
    };

    let avg_temp_c = mean(samples.iter().filter_map(|s| s.temp_c.map(f64::from)));
    let max_temp = samples.iter().filter_map(|s| s.temp_c).max();
    let vram_peak = samples
        .iter()
        .filter_map(|s| Some(s.vram_used_mb? as f64 / s.vram_total_mb? as f64))
        .fold(None, |a: Option<f64>, x| Some(a.map_or(x, |a| a.max(x))));

    let mut findings = Vec::new();
    let mut add = |severity, code: &str, message: String| {
        findings.push(Finding {
            severity,
            code: code.into(),
            message,
        });
    };

    let caps = cap_advice(&gpu, &with_fps, target_fps);
    if let Some(c) = caps {
        // The game ran well above the target: a frame cap saves power without the
        // extra latency of a power limit, which keeps the GPU at full load.
        let mut message = format!(
            "Your game averaged {:.0} FPS against a {target_fps:.0} FPS target, so the GPU rendered frames \
             you never see. A frame cap removes them. {:.0} FPS: up to about {:.0} W less, steadier and cooler, \
             +{:.1} ms per frame.",
            avg_fps.unwrap_or_default(),
            c.max_saving_fps,
            c.max_saving_w,
            c.max_saving_extra_ms.max(0.0)
        );
        if let Some((cap, w, ms)) = c.same_feel {
            message.push_str(&format!(
                " {cap:.0} FPS: up to about {w:.0} W less and feels the same as no cap (+{ms:.1} ms per frame)."
            ));
        }
        message.push_str(
            " Set it in NVIDIA Control Panel > Manage 3D settings > Max Frame Rate. For competitive games \
             you may prefer no cap.",
        );
        add(Severity::Opportunity, "frame-cap", message);
    } else if let (Some(w), Some(pct)) = (est_savings_w, est_savings_pct) {
        if pct >= 5.0 {
            add(
                Severity::Opportunity,
                "power-headroom",
                format!(
                    "While gaming, your GPU averaged {:.0} FPS against a {target_fps:.0} FPS target. \
                     A power limit could save about {w:.0} W ({pct:.0}%) with the same smoothness.",
                    avg_fps.unwrap_or_default()
                ),
            );
        } else {
            add(
                Severity::Info,
                "no-headroom",
                format!(
                    "Your GPU is already working close to what {target_fps:.0} FPS requires. Nothing to save."
                ),
            );
        }
    } else if !loaded.is_empty() {
        add(
            Severity::Info,
            "no-fps-data",
            "GPU load was recorded but no frame-rate data. Run with PresentMon to estimate savings.".into(),
        );
    }

    let avg_gaming_util = mean(
        loaded
            .iter()
            .filter(|s| s.fps.is_some())
            .filter_map(|s| s.gpu_util_pct.map(f64::from)),
    );
    if let (Some(u), Some(f)) = (avg_gaming_util, avg_fps)
        && caps.is_none()
        && u >= GPU_BOUND_PCT
        && f >= target_fps * 0.8
    {
        add(
            Severity::Info,
            "gpu-bound",
            format!(
                "The GPU averaged {u:.0}% load while gaming. At its limit, frames wait in a queue and the \
                     game can respond slightly later even at a good frame rate. Lowering one heavy setting a \
                     little (render distance, shadows, resolution scale) gives it headroom."
            ),
        );
    }

    for f in checkup(&gpu, samples) {
        add(f.severity, &f.code, f.message);
    }

    let uncapped = uncapped_stats(samples, target_fps);
    // Short stretches (menus, loading screens) stay worth pointing out; a session
    // that was mostly uncapped is already covered by the frame-cap advice.
    if let Some(u) = uncapped
        .as_ref()
        .filter(|u| caps.is_none() || u.share_pct < 50.0)
    {
        let cap_tip = "Capping the frame rate (NVIDIA Control Panel > Max Frame Rate, or the game's own \
                       frame limit) removes this waste without changing what you see.";
        let message = match u.rest_avg_power_w {
            // Short stretches: typically menus and loading screens.
            Some(rest) if u.share_pct < 50.0 => format!(
                "During {:.0}% of the session the frame rate went above {:.0} FPS ({:.0} FPS on average) \
                 and the GPU drew {:.0} W, against {:.0} W the rest of the time. This usually happens in \
                 menus, loading screens or very light scenes that render without a frame limit. {cap_tip}",
                u.share_pct, u.threshold_fps, u.avg_fps, u.avg_power_w, rest
            ),
            // Most of the session, but not all of it.
            Some(rest) if u.share_pct < 90.0 => format!(
                "For {:.0}% of the session the frame rate was above {:.0} FPS ({:.0} FPS on average), more \
                 than twice your target, and the GPU drew {:.0} W against {:.0} W the rest of the time. {cap_tip}",
                u.share_pct, u.threshold_fps, u.avg_fps, u.avg_power_w, rest
            ),
            _ => format!(
                "The frame rate stayed above {:.0} FPS for almost the whole session ({:.0} FPS on average, \
                 {:.0} W), more than twice your target. {cap_tip}",
                u.threshold_fps, u.avg_fps, u.avg_power_w
            ),
        };
        add(Severity::Opportunity, "uncapped-fps", message);
    }

    if let Some(p) = idle_median_power_w.filter(|p| *p > IDLE_HIGH_W && idle_count >= 5) {
        add(
            Severity::Warning,
            "high-idle-power",
            format!(
                "At idle the GPU draws {p:.0} W; around 15-25 W is typical. Common causes: \
                 several monitors at different refresh rates, 'Prefer maximum performance' \
                 in the NVIDIA Control Panel, or a browser/app holding the GPU awake."
            ),
        );
    }
    if let Some(t) = max_temp.filter(|t| *t as f64 >= HOT_TEMP_C) {
        add(
            Severity::Warning,
            "hot",
            format!("GPU peaked at {t} °C. Check airflow and dust."),
        );
    }
    if let Some(v) = vram_peak.filter(|v| *v >= 0.9) {
        add(
            Severity::Info,
            "vram-pressure",
            format!(
                "VRAM peaked at {:.0}% of capacity; lowering texture quality may reduce stutter.",
                v * 100.0
            ),
        );
    }

    Summary {
        target_fps,
        duration_s,
        samples: samples.len(),
        avg_power_w: mean(power.iter().map(|x| x.1)),
        max_power_w: power.iter().map(|x| x.1).reduce(f64::max),
        energy_wh: energy_wh(&power),
        avg_temp_c,
        avg_gpu_util_pct: mean(samples.iter().filter_map(|s| s.gpu_util_pct.map(f64::from))),
        fps_per_watt: mean(with_fps.iter().map(|x| x.2.min(target_fps)))
            .zip(avg_loaded_power)
            .filter(|(_, p)| *p > 0.0)
            .map(|(f, p)| f / p),
        avg_fps,
        est_savings_w,
        est_savings_pct,
        est_energy_saved_wh: energy_wh(&savings),
        idle_median_power_w,
        top_app,
        uncapped,
        eco: None,
        performance: None,
        pacing: None,
        findings,
        gpu,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::{DemoSource, GpuSource};

    fn gpu() -> GpuInfo {
        DemoSource::new().info()
    }

    #[test]
    fn no_savings_when_below_target() {
        assert_eq!(required_power_w(&gpu(), 200.0, 55.0, 60.0), 200.0);
    }

    /// Regression: a light game (19 W at 165 FPS on a card whose minimum limit is 100 W)
    /// used to panic inside `f64::clamp` and crash the recording thread.
    #[test]
    fn power_below_driver_minimum_does_not_panic() {
        assert_eq!(required_power_w(&gpu(), 19.0, 166.0, 165.0), 19.0);
        assert_eq!(required_power_w(&gpu(), 19.0, 500.0, 60.0), 19.0);
    }

    #[test]
    fn never_panics_and_stays_in_range() {
        let g = gpu();
        for p in [0.0, 1.0, 19.0, 99.9, 100.0, 100.1, 150.0, 225.0, 400.0] {
            for f in [0.0, 1.0, 30.0, 59.9, 60.0, 60.1, 144.0, 500.0, 5000.0] {
                for t in [10.0, 60.0, 165.0, 1000.0] {
                    let r = required_power_w(&g, p, f, t);
                    assert!(
                        r.is_finite() && r >= 0.0 && r <= p.max(0.0),
                        "p={p} f={f} t={t} r={r}"
                    );
                }
            }
        }
    }

    #[test]
    fn light_game_session_summarizes_without_savings() {
        let samples: Vec<Sample> = (0..60)
            .map(|t| Sample {
                t: t as f64,
                power_w: Some(19.0),
                gpu_util_pct: Some(30),
                fps: Some(165.0),
                app: Some("Minecraft.Windows.exe".into()),
                ..Default::default()
            })
            .collect();
        let s = summarize(gpu(), &samples, 165.0);
        assert_eq!(s.est_savings_w, Some(0.0));
    }

    /// Regression: loading screens inside a game (low load, high power, a game
    /// presenting frames) were counted as idle and raised a false warning.
    #[test]
    fn low_load_inside_a_game_is_not_idle() {
        let mut samples: Vec<Sample> = (0..20)
            .map(|t| Sample {
                t: t as f64,
                power_w: Some(19.0),
                gpu_util_pct: Some(3),
                ..Default::default()
            })
            .collect();
        samples.extend((20..60).map(|t| Sample {
            t: t as f64,
            power_w: Some(90.0),
            gpu_util_pct: Some(5),
            fps: Some(300.0),
            app: Some("Minecraft.Windows.exe".into()),
            ..Default::default()
        }));
        let s = summarize(gpu(), &samples, 165.0);
        assert_eq!(s.idle_median_power_w, Some(19.0));
        assert!(!s.findings.iter().any(|f| f.code == "high-idle-power"));
    }

    fn fps_session(parts: &[(usize, f64, f64)]) -> Vec<Sample> {
        let mut t = 0.0;
        let mut out = Vec::new();
        for &(n, fps, power) in parts {
            for _ in 0..n {
                out.push(Sample {
                    t,
                    power_w: Some(power),
                    gpu_util_pct: Some(60),
                    fps: Some(fps),
                    app: Some("game.exe".into()),
                    ..Default::default()
                });
                t += 0.5;
            }
        }
        out
    }

    /// Modelled on a real Minecraft session: ~90 FPS while playing, 330–500 FPS in menus.
    #[test]
    fn uncapped_stretches_are_measured_against_the_target() {
        let samples = fps_session(&[(200, 90.0, 110.0), (60, 400.0, 200.0), (200, 90.0, 110.0)]);
        let u = uncapped_stats(&samples, 60.0).unwrap();
        assert_eq!(u.threshold_fps, 120.0);
        assert!((u.share_pct - 13.04).abs() < 0.1, "{}", u.share_pct);
        assert_eq!(
            (u.avg_fps, u.avg_power_w, u.rest_avg_power_w),
            (400.0, 200.0, Some(110.0))
        );
        let s = summarize(gpu(), &samples, 60.0);
        let f = s
            .findings
            .iter()
            .find(|f| f.code == "uncapped-fps")
            .unwrap();
        assert!(f.message.contains("200 W, against 110 W"), "{}", f.message);
    }

    #[test]
    fn same_rule_scales_with_any_target() {
        // At a 165 FPS target, 300 FPS is not "far above"; at 60 FPS it is.
        let samples = fps_session(&[(100, 300.0, 180.0), (100, 120.0, 150.0)]);
        assert!(uncapped_stats(&samples, 165.0).is_none());
        assert!(uncapped_stats(&samples, 60.0).is_some());
    }

    #[test]
    fn brief_spikes_are_ignored() {
        let samples = fps_session(&[(5, 900.0, 200.0), (300, 70.0, 120.0)]);
        assert!(uncapped_stats(&samples, 60.0).is_none());
    }

    #[test]
    fn whole_session_uncapped_has_its_own_message() {
        // Without enough gaming samples for frame-cap advice, the uncapped finding speaks.
        let samples = fps_session(&[(15, 400.0, 210.0)]);
        let s = summarize(gpu(), &samples, 60.0);
        let f = s
            .findings
            .iter()
            .find(|f| f.code == "uncapped-fps")
            .unwrap();
        assert!(
            f.message.contains("almost the whole session"),
            "{}",
            f.message
        );
        // With them, the frame-cap advice replaces it.
        let s = summarize(gpu(), &fps_session(&[(100, 400.0, 210.0)]), 60.0);
        assert!(s.findings.iter().any(|f| f.code == "frame-cap"));
        assert!(!s.findings.iter().any(|f| f.code == "uncapped-fps"));
    }

    #[test]
    fn old_summaries_without_uncapped_still_load() {
        let mut v =
            serde_json::to_value(summarize(gpu(), &fps_session(&[(20, 70.0, 120.0)]), 60.0))
                .unwrap();
        v.as_object_mut().unwrap().remove("uncapped");
        let back: Summary = serde_json::from_value(v).unwrap();
        assert!(back.uncapped.is_none());
    }

    #[test]
    fn pacing_summary_and_stutter_finding() {
        let mut log = FrameLog::default();
        // One minute at ~165 FPS near the target, with 5 hitches...
        let mut near = vec![6.06; 9900];
        for i in 0..5 {
            near[i * 1000] = 30.0;
        }
        log.add(&near, 5, true);
        // ...and an uncapped stretch that must not hide them.
        log.add(&vec![1.0; 5000], 0, false);
        let mut s = summarize(gpu(), &[], 165.0);
        add_pacing(&mut s, &log);
        let p = s.pacing.as_ref().unwrap();
        let near = p.near_target.as_ref().unwrap();
        assert_eq!(near.stutters, 5);
        assert!(
            (near.stutters_per_min - 5.0).abs() < 0.3,
            "{}",
            near.stutters_per_min
        );
        assert!(p.all.frames == 14_900);
        assert!(s.findings.iter().any(|f| f.code == "stutter"));
    }

    #[test]
    fn smooth_sessions_raise_no_stutter_finding() {
        let mut log = FrameLog::default();
        log.add(&vec![6.0; 10_000], 0, true);
        let mut s = summarize(gpu(), &[], 165.0);
        add_pacing(&mut s, &log);
        assert!(s.pacing.is_some());
        assert!(!s.findings.iter().any(|f| f.code == "stutter"));
    }

    /// Real session: eco mode held a 3060 Ti at ~103 W (driver minimum 100 W) while
    /// Minecraft still ran at ~156 FPS against a 60 FPS target. "Nothing to save" was wrong.
    #[test]
    fn at_power_floor_points_to_a_frame_cap() {
        let s = summarize(gpu(), &fps_session(&[(120, 156.0, 103.0)]), 60.0);
        assert!(s.findings.iter().any(|f| f.code == "frame-cap"));
        assert!(!s.findings.iter().any(|f| f.code == "no-headroom"));
    }

    /// Real session: Minecraft at 250 FPS and 177 W on a 165 Hz monitor.
    #[test]
    fn frame_cap_offers_max_saving_and_same_feel() {
        let samples = fps_session(&[(120, 250.0, 177.0)]);
        let c = cap_advice(&gpu(), &fps_rows(&samples), 165.0).unwrap();
        assert_eq!(c.max_saving_fps, 162.0);
        assert!(c.max_saving_w > 20.0, "{c:?}");
        assert!((c.max_saving_extra_ms - 2.17).abs() < 0.05, "{c:?}");
        let (cap, w, ms) = c.same_feel.unwrap();
        assert_eq!(cap, 200.0);
        assert!(w > 0.0 && w < c.max_saving_w, "{c:?}");
        assert!(ms <= 1.0, "{c:?}");
        let s = summarize(gpu(), &samples, 165.0);
        let f = s.findings.iter().find(|f| f.code == "frame-cap").unwrap();
        assert!(
            f.message.contains("162 FPS") && f.message.contains("200 FPS"),
            "{}",
            f.message
        );
    }

    #[test]
    fn no_frame_cap_advice_near_the_target() {
        let samples = fps_session(&[(120, 170.0, 150.0)]);
        assert!(cap_advice(&gpu(), &fps_rows(&samples), 165.0).is_none());
    }

    /// Real session: capped at 162 FPS, the GPU still ran near full load.
    #[test]
    fn gpu_bound_near_target_is_explained() {
        let mut samples = fps_session(&[(120, 159.0, 148.0)]);
        for s in &mut samples {
            s.gpu_util_pct = Some(97);
        }
        let s = summarize(gpu(), &samples, 165.0);
        assert!(s.findings.iter().any(|f| f.code == "gpu-bound"));
    }

    #[test]
    fn efficiency_ignores_frames_beyond_the_target() {
        let fast = summarize(gpu(), &fps_session(&[(60, 250.0, 177.0)]), 165.0);
        let capped = summarize(gpu(), &fps_session(&[(60, 159.0, 148.0)]), 165.0);
        assert!(capped.fps_per_watt.unwrap() > fast.fps_per_watt.unwrap());
    }

    fn codes(gpu: &GpuInfo, samples: &[Sample]) -> Vec<String> {
        checkup(gpu, samples).into_iter().map(|f| f.code).collect()
    }

    /// Real session: Minecraft between 160 and 270 FPS with the GPU at 50-75% load.
    #[test]
    fn checkup_spots_a_processor_limited_game() {
        let mut samples = fps_session(&[(30, 180.0, 165.0), (30, 250.0, 175.0)]);
        for (i, s) in samples.iter_mut().enumerate() {
            s.gpu_util_pct = Some(55 + (i % 20) as u32);
        }
        assert!(codes(&gpu(), &samples).contains(&"cpu-bound".to_string()));
        // A frame cap also lowers the load, but pins the frame rate: not the processor.
        for s in &mut samples {
            s.fps = Some(162.0);
        }
        assert!(!codes(&gpu(), &samples).contains(&"cpu-bound".to_string()));
    }

    #[test]
    fn checkup_power_limit_heat_and_pcie() {
        let mut samples = fps_session(&[(40, 120.0, 224.0)]);
        for s in &mut samples {
            s.gpu_util_pct = Some(99);
            s.power_capped = Some(true);
            s.thermal_throttled = Some((s.t as u32).is_multiple_of(4));
            s.pcie_gen = Some(4);
            s.pcie_width = Some(8);
        }
        let c = codes(&gpu(), &samples);
        assert!(c.contains(&"power-limited".to_string()), "{c:?}");
        assert!(c.contains(&"thermal-throttle".to_string()), "{c:?}");
        assert!(c.contains(&"pcie-link".to_string()), "{c:?}");
        // Full x16 link and no heat slowdown: nothing to report there.
        for s in &mut samples {
            s.thermal_throttled = Some(false);
            s.pcie_width = Some(16);
        }
        let c = codes(&gpu(), &samples);
        assert!(
            !c.contains(&"thermal-throttle".to_string()) && !c.contains(&"pcie-link".to_string())
        );
        // Samples with a mode-changed limit do not count as held back by the normal one.
        for s in &mut samples {
            s.power_limit_w = Some(150.0);
        }
        assert!(!codes(&gpu(), &samples).contains(&"power-limited".to_string()));
    }

    fn fps_rows(samples: &[Sample]) -> Vec<(f64, f64, f64)> {
        samples
            .iter()
            .filter_map(|s| Some((s.t, s.power_w?, s.fps?)))
            .collect()
    }

    #[test]
    fn never_below_driver_minimum() {
        assert_eq!(required_power_w(&gpu(), 210.0, 500.0, 30.0), 100.0);
    }

    #[test]
    fn halving_fps_saves_power_but_keeps_margin() {
        let need = required_power_w(&gpu(), 200.0, 120.0, 60.0);
        assert!(need > 100.0 && need < 200.0, "{need}");
        // baseline 33.75 W + 166.25 W / 2 * 1.1 = 125.2 W
        assert!((need - 125.19).abs() < 0.1, "{need}");
    }

    #[test]
    fn demo_session_finds_opportunity_and_idle_warning() {
        let mut src = DemoSource::new();
        let samples: Vec<Sample> = (0..120).map(|t| src.sample(t as f64)).collect();
        let s = summarize(src.info(), &samples, 60.0);
        let codes: Vec<&str> = s.findings.iter().map(|f| f.code.as_str()).collect();
        assert!(codes.contains(&"frame-cap"), "{codes:?}");
        assert!(codes.contains(&"high-idle-power"), "{codes:?}");
        assert!(s.est_savings_pct.unwrap() > 20.0);
        assert_eq!(s.top_app.as_deref(), Some("game.exe"));
    }

    #[test]
    fn energy_integration() {
        let e = energy_wh(&[(0.0, 100.0), (3600.0, 100.0)]).unwrap();
        assert!((e - 100.0).abs() < 1e-9);
    }
}
