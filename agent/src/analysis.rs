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

use crate::model::{Finding, GpuInfo, Sample, Severity, Summary};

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

    if let (Some(w), Some(pct)) = (est_savings_w, est_savings_pct) {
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
        fps_per_watt: avg_fps
            .zip(avg_loaded_power)
            .filter(|(_, p)| *p > 0.0)
            .map(|(f, p)| f / p),
        avg_fps,
        est_savings_w,
        est_savings_pct,
        est_energy_saved_wh: energy_wh(&savings),
        idle_median_power_w,
        top_app,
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
            .map(|t| Sample { t: t as f64, power_w: Some(19.0), gpu_util_pct: Some(3), ..Default::default() })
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
        assert!(codes.contains(&"power-headroom"), "{codes:?}");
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
