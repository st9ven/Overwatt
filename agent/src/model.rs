//! Data types shared across the agent. Everything here is serialisable so the
//! Python analytics layer can consume it without knowing anything about Rust.

use serde::{Deserialize, Serialize};

/// Static information about the GPU, read once at start-up.
#[derive(Debug, Clone, Serialize, Deserialize)]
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
    pub fps_per_watt: Option<f64>,
    /// Average watts that a power limit could have saved while staying at the target FPS.
    pub est_savings_w: Option<f64>,
    pub est_savings_pct: Option<f64>,
    pub est_energy_saved_wh: Option<f64>,
    pub idle_median_power_w: Option<f64>,
    pub top_app: Option<String>,
    pub findings: Vec<Finding>,
}
