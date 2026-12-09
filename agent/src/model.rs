//! Data types shared across the agent. Everything here is serialisable so the
//! Python analytics layer can consume it without knowing anything about Rust.

use serde::{Deserialize, Serialize};

/// Static information about the GPU, read once at start-up.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GpuInfo {
    pub name: String,
    pub driver: String,
    /// Lowest power limit the driver accepts, in watts.
    pub min_power_limit_w: f64,
    /// Highest power limit the driver accepts, in watts.
    pub max_power_limit_w: f64,
    /// Factory default power limit, in watts.
    pub default_power_limit_w: f64,
    /// Power limit currently enforced by the driver, in watts.
    pub enforced_power_limit_w: f64,
    /// Fastest PCIe link the card and this PC support together (generation, lanes).
    #[serde(default)]
    pub max_pcie_gen: Option<u32>,
    #[serde(default)]
    pub max_pcie_width: Option<u32>,
}

/// One telemetry sample. Fields are optional because not every driver or
/// GPU exposes every sensor; missing data is recorded as `null`, never guessed.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Sample {
    /// Seconds since the session started.
    pub t: f64,
    pub power_w: Option<f64>,
    pub gpu_util_pct: Option<u32>,
    pub mem_util_pct: Option<u32>,
    pub temp_c: Option<u32>,
    pub core_clock_mhz: Option<u32>,
    pub mem_clock_mhz: Option<u32>,
    pub vram_used_mb: Option<u64>,
    pub vram_total_mb: Option<u64>,
    /// Frames per second of the foreground application, if PresentMon is running.
    pub fps: Option<f64>,
    /// Name of the application the FPS belongs to.
    pub app: Option<String>,
    /// Estimated power cap (W) that would still reach the target FPS.
    /// Only set while the GPU is under load and FPS is known.
    pub est_cap_w: Option<f64>,
    /// Power limit applied by eco mode at this sample; `None` when eco mode is off.
    #[serde(default)]
    pub power_limit_w: Option<f64>,
    /// Frames the game presented since the previous sample.
    #[serde(default)]
    pub frames: Option<u32>,
    /// 99th-percentile frame time of those frames, in ms (`1000 / x` = 1% low FPS).
    #[serde(default)]
    pub frame_p99_ms: Option<f64>,
    /// Stutters among those frames (see `frames::pacing`).
    #[serde(default)]
    pub stutters: Option<u32>,
    /// The driver is holding clocks back to stay within the power limit.
    #[serde(default)]
    pub power_capped: Option<bool>,
    /// The card is slowing itself down because of heat (or a hardware slowdown signal).
    #[serde(default)]
    pub thermal_throttled: Option<bool>,
    /// PCIe link in use right now (it drops at idle to save power).
    #[serde(default)]
    pub pcie_gen: Option<u32>,
    #[serde(default)]
    pub pcie_width: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Info,
    Opportunity,
    Warning,
}

/// A human-readable observation produced by the analysis step.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    pub severity: Severity,
    pub code: String,
    pub message: String,
}

/// Time spent far above the target frame rate, compared with the rest of the session.
/// Game-agnostic: it is derived only from measured FPS, power and the user's target.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UncappedStats {
    /// FPS at or above this value counts as uncapped (a multiple of the target).
    pub threshold_fps: f64,
    /// Share of the samples with a known frame rate that were uncapped, 0–100.
    pub share_pct: f64,
    pub avg_fps: f64,
    pub avg_power_w: f64,
    /// Average power of the remaining samples; `None` if the whole session was uncapped.
    pub rest_avg_power_w: Option<f64>,
}

/// Smoothness of a set of frames.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PacingStats {
    pub frames: u64,
    /// Frame rate of the slowest 1% of frames.
    pub low1_fps: f64,
    pub stutters: u64,
    /// Stutters per minute of frames.
    pub stutters_per_min: f64,
}

/// Smoothness over the whole session, and over the stretches near the target
/// (below the uncapped threshold), which is where a player actually notices it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PacingSummary {
    pub all: PacingStats,
    pub near_target: Option<PacingStats>,
}

/// Aggregated result of a session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Summary {
    pub gpu: GpuInfo,
    pub target_fps: f64,
    pub duration_s: f64,
    pub samples: usize,
    pub avg_power_w: Option<f64>,
    pub max_power_w: Option<f64>,
    pub energy_wh: Option<f64>,
    pub avg_temp_c: Option<f64>,
    pub avg_gpu_util_pct: Option<f64>,
    pub avg_fps: Option<f64>,
    /// Useful frames per watt: frame rate counted only up to the target (frames
    /// beyond it are never shown), divided by the average power while gaming.
    pub fps_per_watt: Option<f64>,
    /// Average watts that a power limit could have saved while staying at the target FPS.
    pub est_savings_w: Option<f64>,
    pub est_savings_pct: Option<f64>,
    pub est_energy_saved_wh: Option<f64>,
    pub idle_median_power_w: Option<f64>,
    pub top_app: Option<String>,
    /// Stretches where the frame rate went far above the target (see `analysis`).
    /// `default` keeps sessions recorded by older versions loadable.
    #[serde(default)]
    pub uncapped: Option<UncappedStats>,
    /// Present when eco mode was on during the session.
    #[serde(default)]
    pub eco: Option<crate::eco::EcoStats>,
    /// Present when performance mode was on during the session.
    #[serde(default)]
    pub performance: Option<crate::perf::PerfStats>,
    /// Smoothness statistics, when frame times were available.
    #[serde(default)]
    pub pacing: Option<PacingSummary>,
    pub findings: Vec<Finding>,
}
