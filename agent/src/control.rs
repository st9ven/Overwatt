//! The ONLY module in Overwatt allowed to change GPU state, and only one setting:
//! the board power limit, used by eco mode. `tools/safety_audit.py` fails the
//! build if any other module calls a setter, or if this one calls anything but
//! `set_power_management_limit`.
//!
//! Layers of protection, outermost last (see SAFETY.md):
//! 1. Every value is clamped to `[driver minimum, limit active before eco]`:
//!    lower only, never above what the user already had.
//! 2. Before the first change a recovery file records the original limit.
//! 3. [`NvmlPowerControl`] restores the original limit on `restore()` and in
//!    `Drop`, which also runs while unwinding from a panic.
//! 4. A watchdog process ([`spawn_watchdog`]) restores it if Overwatt is killed:
//!    it waits on a pipe that the operating system closes when Overwatt dies.
//! 5. On the next start, [`recover`] restores anything a recovery file still lists.
//! 6. NVIDIA power limits set this way do not survive a reboot or driver reload.

use crate::eco::Limits;
use nvml_wrapper::Nvml;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};

const RECOVERY_FILE: &str = "eco-recovery.json";

/// Something that can lower and restore a GPU power limit.
pub trait PowerControl: Send {
    fn limits(&self) -> Limits;
    /// Apply a limit in watts; the value is clamped to [`PowerControl::limits`].
    fn apply_limit_w(&mut self, watts: f64) -> Result<(), String>;
    /// Put back the limit that was active before eco mode.
    fn restore(&mut self) -> Result<(), String>;
}

/// Where Overwatt keeps small state files: `%LOCALAPPDATA%\Overwatt` on Windows.
pub fn state_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_STATE_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("state")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("Overwatt")
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct RecoveryRecord {
    gpu_index: u32,
    original_mw: u32,
}

fn recovery_path(dir: &Path) -> PathBuf {
    dir.join(RECOVERY_FILE)
}

fn write_record(dir: &Path, rec: &RecoveryRecord) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let json = serde_json::to_string(rec).map_err(|e| e.to_string())?;
    fs::write(recovery_path(dir), json).map_err(|e| format!("cannot write recovery file: {e}"))
}

fn clear_record(dir: &Path) {
    let _ = fs::remove_file(recovery_path(dir));
}

fn read_record(dir: &Path) -> Option<RecoveryRecord> {
    serde_json::from_str(&fs::read_to_string(recovery_path(dir)).ok()?).ok()
}

/// Restore any limit left lowered by a session that did not end cleanly.
/// Returns the restored limit in watts, or `None` if there was nothing to do.
pub fn recover(dir: &Path) -> Result<Option<f64>, String> {
    recover_with(dir, |index, mw| {
        let nvml = Nvml::init().map_err(|e| e.to_string())?;
        let mut dev = nvml.device_by_index(index).map_err(|e| e.to_string())?;
        dev.set_power_management_limit(mw)
            .map_err(|e| e.to_string())
    })
}

fn recover_with(
    dir: &Path,
    apply: impl FnOnce(u32, u32) -> Result<(), String>,
) -> Result<Option<f64>, String> {
    let Some(rec) = read_record(dir) else {
        return Ok(None);
    };
    apply(rec.gpu_index, rec.original_mw)?;
    clear_record(dir);
    Ok(Some(rec.original_mw as f64 / 1000.0))
}

/// Eco-mode power control for a real NVIDIA GPU.
pub struct NvmlPowerControl {
    nvml: Nvml,
    index: u32,
    original_mw: u32,
    min_mw: u32,
    state_dir: PathBuf,
    lowered: bool,
}

impl NvmlPowerControl {
    pub fn new(index: u32, state_dir: PathBuf) -> Result<Self, String> {
        let nvml = Nvml::init().map_err(|e| format!("could not load NVML ({e})"))?;
        let dev = nvml
            .device_by_index(index)
            .map_err(|e| format!("GPU #{index} not found: {e}"))?;
        let original_mw = dev
            .enforced_power_limit()
            .map_err(|e| format!("cannot read the current power limit: {e}"))?;
        let min_mw = dev
            .power_management_limit_constraints()
            .map_err(|e| format!("this GPU does not report power limits: {e}"))?
            .min_limit;
        Ok(Self {
            nvml,
            index,
            original_mw,
            min_mw,
            state_dir,
            lowered: false,
        })
    }

    fn apply_mw(&self, mw: u32) -> Result<(), String> {
        let mut dev = self
            .nvml
            .device_by_index(self.index)
            .map_err(|e| e.to_string())?;
        dev.set_power_management_limit(mw).map_err(|e| {
            format!("could not change the power limit ({e}); administrator rights are required")
        })
    }
}

impl PowerControl for NvmlPowerControl {
    fn limits(&self) -> Limits {
        Limits {
            min_w: self.min_mw as f64 / 1000.0,
            ceiling_w: self.original_mw as f64 / 1000.0,
        }
    }

    fn apply_limit_w(&mut self, watts: f64) -> Result<(), String> {
        let mw = ((watts * 1000.0).round() as u32)
            .clamp(self.min_mw.min(self.original_mw), self.original_mw);
        if !self.lowered {
            // Record the original limit *before* changing anything.
            write_record(
                &self.state_dir,
                &RecoveryRecord {
                    gpu_index: self.index,
                    original_mw: self.original_mw,
                },
            )?;
        }
        self.apply_mw(mw)?;
        self.lowered = mw < self.original_mw;
        if !self.lowered {
            clear_record(&self.state_dir);
        }
        Ok(())
    }

    fn restore(&mut self) -> Result<(), String> {
        if !self.lowered {
            return Ok(());
        }
        self.apply_mw(self.original_mw)?;
        self.lowered = false;
        clear_record(&self.state_dir);
        Ok(())
    }
}

impl Drop for NvmlPowerControl {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

/// Simulated control paired with [`crate::telemetry::DemoSource`]: the demo GPU
/// then draws less power, and renders fewer frames, under a lower limit.
#[derive(Clone)]
pub struct DemoPowerControl {
    limit: Arc<Mutex<Option<f64>>>,
}

impl DemoPowerControl {
    pub const MIN_W: f64 = 100.0;
    pub const CEILING_W: f64 = 225.0;

    pub fn new(limit: Arc<Mutex<Option<f64>>>) -> Self {
        Self { limit }
    }

    /// Limit currently applied to the demo GPU; `None` means its original limit.
    pub fn current_limit(&self) -> Option<f64> {
        self.limit.lock().ok().and_then(|g| *g)
    }
}

impl PowerControl for DemoPowerControl {
    fn limits(&self) -> Limits {
        Limits {
            min_w: Self::MIN_W,
            ceiling_w: Self::CEILING_W,
        }
    }

    fn apply_limit_w(&mut self, watts: f64) -> Result<(), String> {
        let w = watts.clamp(Self::MIN_W, Self::CEILING_W);
        *self.limit.lock().map_err(|e| e.to_string())? = (w < Self::CEILING_W).then_some(w);
        Ok(())
    }

    fn restore(&mut self) -> Result<(), String> {
        *self.limit.lock().map_err(|e| e.to_string())? = None;
        Ok(())
    }
}

/// A running watchdog: dropping it (or Overwatt dying) closes the pipe.
pub struct Watchdog {
    child: Child,
    _pipe: ChildStdin,
}

impl Watchdog {
    /// Tell the watchdog that the session ended cleanly, then let it exit.
    pub fn finish(self) {
        let Watchdog { mut child, _pipe } = self;
        drop(_pipe);
        let _ = child.wait();
    }
}

/// Start `exe` with `args` as a watchdog. The child should call [`run_watchdog`]:
/// it blocks until this process closes the pipe, which the operating system does
/// automatically if Overwatt crashes or is killed, and then restores the limit
/// if a recovery file is still present.
pub fn spawn_watchdog(exe: &Path, args: &[&str]) -> Result<Watchdog, String> {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("could not start the eco watchdog: {e}"))?;
    let pipe = child.stdin.take().ok_or("watchdog has no stdin")?;
    Ok(Watchdog { child, _pipe: pipe })
}

/// Body of the watchdog process: wait for the pipe to close, then recover.
pub fn run_watchdog(dir: &Path) -> Result<Option<f64>, String> {
    let mut sink = [0u8; 64];
    let mut stdin = std::io::stdin();
    while stdin.read(&mut sink).map(|n| n > 0).unwrap_or(false) {}
    recover(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("overwatt-ctl-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn recovery_restores_and_clears_the_record() {
        let dir = tmp("recover");
        write_record(
            &dir,
            &RecoveryRecord {
                gpu_index: 0,
                original_mw: 225_000,
            },
        )
        .unwrap();
        let mut seen = None;
        let restored = recover_with(&dir, |i, mw| {
            seen = Some((i, mw));
            Ok(())
        })
        .unwrap();
        assert_eq!(restored, Some(225.0));
        assert_eq!(seen, Some((0, 225_000)));
        assert!(read_record(&dir).is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn nothing_to_recover_is_a_no_op() {
        let dir = tmp("none");
        assert_eq!(
            recover_with(&dir, |_, _| panic!("must not be called")).unwrap(),
            None
        );
    }

    #[test]
    fn failed_recovery_keeps_the_record_for_next_time() {
        let dir = tmp("fail");
        write_record(
            &dir,
            &RecoveryRecord {
                gpu_index: 1,
                original_mw: 180_000,
            },
        )
        .unwrap();
        assert!(recover_with(&dir, |_, _| Err("driver busy".into())).is_err());
        assert!(read_record(&dir).is_some());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn demo_control_is_bounded_and_restorable() {
        let shared = Arc::new(Mutex::new(None));
        let mut c = DemoPowerControl::new(shared.clone());
        c.apply_limit_w(10.0).unwrap();
        assert_eq!(*shared.lock().unwrap(), Some(DemoPowerControl::MIN_W));
        c.apply_limit_w(1000.0).unwrap();
        assert_eq!(*shared.lock().unwrap(), None);
        c.apply_limit_w(150.0).unwrap();
        c.restore().unwrap();
        assert_eq!(*shared.lock().unwrap(), None);
    }
}
