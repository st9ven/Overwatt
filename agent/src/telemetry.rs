//! GPU telemetry sources.
//!
//! SAFETY CONTRACT: this module is strictly read-only. It must never call any
//! NVML function that changes device state (`set_*`, `reset_*`, `clear_*`,
//! `nvmlDeviceSet*`, ...). This is enforced in CI by `tools/safety_audit.py`
//! and by the `read_only_contract` unit test at the bottom of this file.

use crate::control::DemoPowerControl;
use crate::model::{GpuInfo, Sample};
use nvml_wrapper::Nvml;
use nvml_wrapper::bitmasks::device::ThrottleReasons;
use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
use std::sync::{Arc, Mutex};

/// Anything that can produce GPU samples.
pub trait GpuSource {
    fn info(&self) -> GpuInfo;
    /// Read the current state of the GPU. `t` is the session time in seconds.
    fn sample(&mut self, t: f64) -> Sample;

    /// Frame times (ms) for one sample, for simulated sources only. Real GPUs
    /// get frame times from PresentMon instead.
    fn simulated_frames(&mut self, _t: f64, _fps: Option<f64>) -> Option<Vec<f64>> {
        None
    }
}

const MW_TO_W: f64 = 1000.0;
const BYTES_TO_MB: u64 = 1024 * 1024;

/// Real NVIDIA GPU, read through NVML (ships with every NVIDIA driver).
pub struct NvmlSource {
    nvml: Nvml,
    index: u32,
}

impl NvmlSource {
    pub fn new(index: u32) -> Result<Self, String> {
        let nvml = Nvml::init()
            .map_err(|e| format!("could not load NVML ({e}). Is an NVIDIA driver installed?"))?;
        nvml.device_by_index(index)
            .map_err(|e| format!("GPU #{index} not found: {e}"))?;
        Ok(Self { nvml, index })
    }
}

impl GpuSource for NvmlSource {
    fn info(&self) -> GpuInfo {
        let Ok(dev) = self.nvml.device_by_index(self.index) else {
            return GpuInfo {
                name: "NVIDIA GPU (not responding)".into(),
                driver: self.nvml.sys_driver_version().unwrap_or_default(),
                min_power_limit_w: 0.0,
                max_power_limit_w: 0.0,
                default_power_limit_w: 0.0,
                enforced_power_limit_w: 0.0,
                ..Default::default()
            };
        };
        let constraints = dev.power_management_limit_constraints().ok();
        GpuInfo {
            name: dev.name().unwrap_or_else(|_| "Unknown NVIDIA GPU".into()),
            driver: self.nvml.sys_driver_version().unwrap_or_default(),
            min_power_limit_w: constraints
                .as_ref()
                .map_or(0.0, |c| c.min_limit as f64 / MW_TO_W),
            max_power_limit_w: constraints
                .as_ref()
                .map_or(0.0, |c| c.max_limit as f64 / MW_TO_W),
            default_power_limit_w: dev
                .power_management_limit_default()
                .map_or(0.0, |v| v as f64 / MW_TO_W),
            enforced_power_limit_w: dev
                .enforced_power_limit()
                .map_or(0.0, |v| v as f64 / MW_TO_W),
            max_pcie_gen: dev.max_pcie_link_gen().ok(),
            max_pcie_width: dev.max_pcie_link_width().ok(),
        }
    }

    fn sample(&mut self, t: f64) -> Sample {
        let Ok(dev) = self.nvml.device_by_index(self.index) else {
            return Sample {
                t,
                ..Default::default()
            };
        };
        let util = dev.utilization_rates().ok();
        let mem = dev.memory_info().ok();
        // Read-only: why clocks are held back right now, as reported by the driver.
        let reasons = dev.current_throttle_reasons().ok();
        Sample {
            t,
            power_w: dev.power_usage().ok().map(|mw| mw as f64 / MW_TO_W),
            gpu_util_pct: util.as_ref().map(|u| u.gpu),
            mem_util_pct: util.as_ref().map(|u| u.memory),
            temp_c: dev.temperature(TemperatureSensor::Gpu).ok(),
            core_clock_mhz: dev.clock_info(Clock::Graphics).ok(),
            mem_clock_mhz: dev.clock_info(Clock::Memory).ok(),
            vram_used_mb: mem.as_ref().map(|m| m.used / BYTES_TO_MB),
            vram_total_mb: mem.as_ref().map(|m| m.total / BYTES_TO_MB),
            power_capped: reasons.map(|r| r.contains(ThrottleReasons::SW_POWER_CAP)),
            thermal_throttled: reasons.map(|r| {
                r.intersects(
                    ThrottleReasons::SW_THERMAL_SLOWDOWN
                        | ThrottleReasons::HW_THERMAL_SLOWDOWN
                        | ThrottleReasons::HW_SLOWDOWN,
                )
            }),
            pcie_gen: dev.current_pcie_link_gen().ok(),
            pcie_width: dev.current_pcie_link_width().ok(),
            ..Default::default()
        }
    }
}

/// Deterministic simulated GPU so the whole pipeline can be tried (and tested
/// in CI) on machines without an NVIDIA card. Modelled on an RTX 3060 Ti.
pub struct DemoSource {
    step: u64,
    /// Power limit set by a paired [`crate::control::DemoPowerControl`], if any.
    limit: Option<Arc<Mutex<Option<f64>>>>,
}

impl DemoSource {
    pub fn new() -> Self {
        Self {
            step: 0,
            limit: None,
        }
    }

    /// A demo GPU that reacts to eco mode, plus the control that drives it.
    pub fn with_eco() -> (Self, DemoPowerControl) {
        Self::with_control(crate::control::Direction::Lower)
    }

    /// Demo source paired with a demo control that moves the limit in `direction`.
    pub fn with_control(direction: crate::control::Direction) -> (Self, DemoPowerControl) {
        let shared = Arc::new(Mutex::new(None));
        let src = Self {
            step: 0,
            limit: Some(shared.clone()),
        };
        (src, DemoPowerControl::with_direction(shared, direction))
    }

    /// Small deterministic jitter in [-1, 1] so charts look like real data.
    fn jitter(&self, salt: u64) -> f64 {
        let x = (self
            .step
            .wrapping_mul(2_654_435_761)
            .wrapping_add(salt * 97))
            % 1000;
        x as f64 / 500.0 - 1.0
    }
}

impl Default for DemoSource {
    fn default() -> Self {
        Self::new()
    }
}

impl GpuSource for DemoSource {
    fn info(&self) -> GpuInfo {
        GpuInfo {
            name: "NVIDIA GeForce RTX 3060 Ti (demo)".into(),
            driver: "demo".into(),
            min_power_limit_w: 100.0,
            max_power_limit_w: 248.0,
            default_power_limit_w: 225.0,
            enforced_power_limit_w: 225.0,
            max_pcie_gen: Some(4),
            max_pcie_width: Some(16),
        }
    }

    /// One simulated second of frames: steady pacing with a little jitter and a
    /// hitch every 15 seconds, so smoothness statistics can be tried out.
    fn simulated_frames(&mut self, t: f64, fps: Option<f64>) -> Option<Vec<f64>> {
        let fps = fps.filter(|f| *f > 1.0)?;
        let base = 1000.0 / fps;
        let n = fps.round() as usize;
        let mut ft: Vec<f64> = (0..n)
            .map(|i| base * (1.0 + 0.03 * (((i * 37 + t as usize * 11) % 21) as f64 / 10.0 - 1.0)))
            .collect();
        if (t as u64) % 15 == 7 && n > 10 {
            ft[n / 2] = base * 4.0 + 8.0;
        }
        Some(ft)
    }

    fn sample(&mut self, t: f64) -> Sample {
        self.step += 1;
        // Session script: desktop -> uncapped game -> lighter game -> desktop.
        let (power, util, fps, app): (f64, u32, Option<f64>, Option<&str>) = match t as u64 {
            0..=19 => (68.0, 4, None, None),
            20..=79 => (212.0, 97, Some(141.0), Some("game.exe")),
            80..=109 => (150.0, 71, Some(74.0), Some("indie.exe")),
            _ => (22.0, 3, None, None),
        };
        // Under a lower power limit the GPU draws at most the limit and, following
        // the same linear model as the analysis, renders proportionally fewer frames.
        let limit = self
            .limit
            .as_ref()
            .and_then(|l| l.lock().ok().and_then(|g| *g));
        let (power, fps) = match limit {
            Some(l) if l < power && fps.is_some() => {
                const STATIC_W: f64 = 34.0;
                let ratio = ((l - STATIC_W) / (power - STATIC_W)).clamp(0.0, 1.0);
                (l - 2.0, fps.map(|f| f * ratio))
            }
            _ => (power, fps),
        };
        let j = self.jitter(1);
        let util = (util as f64 + 2.0 * self.jitter(2)).clamp(0.0, 100.0) as u32;
        let busy = util > 50;
        Sample {
            t,
            // A real GPU never draws more than its limit; keep the jitter under it.
            power_w: Some(limit.map_or(power + 4.0 * j, |l| (power + 4.0 * j).min(l))),
            gpu_util_pct: Some(util),
            mem_util_pct: Some(if busy { 55 } else { 3 }),
            temp_c: Some(if busy { 68 } else { 45 }),
            core_clock_mhz: Some(if busy { 1905 } else { 420 }),
            mem_clock_mhz: Some(if busy { 7000 } else { 405 }),
            vram_used_mb: Some(if busy { 6200 } else { 1800 }),
            vram_total_mb: Some(8192),
            fps: fps.map(|f| f + 3.0 * self.jitter(3)),
            app: app.map(str::to_owned),
            power_capped: Some(limit.is_some_and(|l| l < power + 4.0)),
            thermal_throttled: Some(false),
            pcie_gen: Some(if busy { 4 } else { 1 }),
            pcie_width: Some(16),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_is_deterministic() {
        let (mut a, mut b) = (DemoSource::new(), DemoSource::new());
        for i in 0..50 {
            let (sa, sb) = (a.sample(i as f64), b.sample(i as f64));
            assert_eq!(sa.power_w, sb.power_w);
            assert_eq!(sa.fps, sb.fps);
        }
    }

    /// Belt-and-braces check that complements tools/safety_audit.py.
    #[test]
    fn read_only_contract() {
        let src = include_str!("telemetry.rs");
        let code: String = src
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .filter(|l| !l.contains("forbidden"))
            .collect::<Vec<_>>()
            .join("\n");
        for forbidden in [".set_", ".reset_", ".clear_", "nvmlDeviceSet"] {
            assert!(
                !code.contains(forbidden),
                "telemetry must stay read-only: found {forbidden}"
            );
        }
    }
}
