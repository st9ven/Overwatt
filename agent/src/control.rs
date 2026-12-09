//! The ONLY module in Overwatt allowed to change GPU state, and only one setting:
//! the board power limit, used by eco mode and performance mode. `tools/safety_audit.py`
//! fails the build if any other module calls a setter, or if this one calls anything
//! but `set_power_management_limit`.
//!
//! Rules enforced here (see SAFETY.md):
//! - One direction per session, fixed when the control is created:
//!   eco ([`Direction::Lower`]) clamps every value to `[driver minimum, limit active before]`;
//!   performance ([`Direction::Raise`]) clamps to `[limit active before, driver maximum]`,
//!   the highest value the manufacturer allows for the card.
//! - One owner: an OS file lock lets only one eco session run at a time.
//! - Respect others: if anything else changes the limit (another tool, a driver
//!   reset, a reboot), eco mode steps aside and never overwrites that change.
//! - Always restore, through independent layers:
//!   1. `restore()` at the end of a session and in `Drop` (also on panic unwinding);
//!   2. a watchdog process ([`spawn_watchdog`]) if Overwatt is killed;
//!   3. a recovery file applied by [`recover`] on the next start;
//!   4. the driver itself: these limits do not survive a reboot or driver reload.
//!
//! Recovery only acts if the GPU (by UUID) still has exactly the limit Overwatt
//! last applied, and never sets anything above the factory default.

use crate::eco::Limits;
use nvml_wrapper::Nvml;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};

const RECOVERY_FILE: &str = "eco-recovery.json";
const LOCK_FILE: &str = "eco.lock";

/// Which way a session may move the power limit. Fixed for the whole session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Eco mode: never above the limit that was active before.
    Lower,
    /// Performance mode: never below the limit that was active before, never above the driver maximum.
    Raise,
}

/// Something that can change and restore a GPU power limit.
pub trait PowerControl: Send {
    fn limits(&self) -> Limits;
    fn direction(&self) -> Direction;
    /// Apply a limit in watts; the value is clamped to [`PowerControl::limits`].
    fn apply_limit_w(&mut self, watts: f64) -> Result<(), String>;
    /// Put back the limit that was active before eco mode, unless something
    /// else has changed it since; then leave that change alone.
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

/// Written before every change, so any later process knows what to undo.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct RecoveryRecord {
    gpu_uuid: String,
    /// Limit active before eco mode started.
    original_mw: u32,
    /// Limit Overwatt applied last. Recovery acts only if the GPU still has it.
    last_applied_mw: u32,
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

/// What recovery needs to know about a GPU, in milliwatts.
#[derive(Debug, Clone, Copy, PartialEq)]
struct GpuPower {
    current_mw: u32,
    min_mw: u32,
    default_mw: u32,
}

/// Hardware access used by recovery; a trait so the rules can be unit-tested.
trait RecoveryBackend {
    /// `Ok(None)` when no GPU with this UUID is present.
    fn power(&self, uuid: &str) -> Result<Option<GpuPower>, String>;
    fn apply(&self, uuid: &str, mw: u32) -> Result<(), String>;
}

struct NvmlBackend(Nvml);

impl RecoveryBackend for NvmlBackend {
    fn power(&self, uuid: &str) -> Result<Option<GpuPower>, String> {
        let Ok(dev) = self.0.device_by_uuid(uuid) else {
            return Ok(None);
        };
        let c = dev
            .power_management_limit_constraints()
            .map_err(|e| e.to_string())?;
        Ok(Some(GpuPower {
            current_mw: dev.enforced_power_limit().map_err(|e| e.to_string())?,
            min_mw: c.min_limit,
            default_mw: dev
                .power_management_limit_default()
                .map_err(|e| e.to_string())?,
        }))
    }

    fn apply(&self, uuid: &str, mw: u32) -> Result<(), String> {
        let mut dev = self.0.device_by_uuid(uuid).map_err(|e| e.to_string())?;
        dev.set_power_management_limit(mw)
            .map_err(|e| e.to_string())
    }
}

/// Undo a power limit left lowered by a session that did not end cleanly.
/// Returns the restored limit in watts, or `None` if there was nothing to do.
///
/// If another eco session is running right now (it holds the lock), its limit is
/// not "left behind", so nothing is touched.
pub fn recover(dir: &Path) -> Result<Option<f64>, String> {
    if read_record(dir).is_none() {
        return Ok(None);
    }
    let Some(_lock) = try_lock(dir)? else {
        return Ok(None);
    };
    recover_unlocked(dir)
}

/// Recovery for a caller that already holds the eco lock.
fn recover_unlocked(dir: &Path) -> Result<Option<f64>, String> {
    if read_record(dir).is_none() {
        return Ok(None);
    }
    let nvml = Nvml::init().map_err(|e| e.to_string())?;
    recover_with(dir, &NvmlBackend(nvml))
}

/// The eco lock, or `None` if a live eco session holds it. The OS releases it
/// automatically when its owner exits or crashes.
fn try_lock(dir: &Path) -> Result<Option<File>, String> {
    fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let file = File::create(dir.join(LOCK_FILE))
        .map_err(|e| format!("cannot create the eco lock: {e}"))?;
    Ok(file.try_lock().is_ok().then_some(file))
}

fn recover_with(dir: &Path, hw: &dyn RecoveryBackend) -> Result<Option<f64>, String> {
    let Some(rec) = read_record(dir) else {
        return Ok(None);
    };
    let Some(gpu) = hw.power(&rec.gpu_uuid)? else {
        // That GPU is gone: there is nothing of ours to undo.
        clear_record(dir);
        return Ok(None);
    };
    if gpu.current_mw != rec.last_applied_mw {
        // Something else set the limit since (a reboot, a driver reset, another tool,
        // the user): it is not ours any more, so it is left exactly as it is.
        clear_record(dir);
        return Ok(None);
    }
    // Never above the factory default, even if the record was tampered with.
    let target = rec
        .original_mw
        .clamp(gpu.min_mw.min(gpu.default_mw), gpu.default_mw);
    hw.apply(&rec.gpu_uuid, target)?;
    clear_record(dir);
    Ok(Some(target as f64 / 1000.0))
}

/// Eco-mode power control for a real NVIDIA GPU.
pub struct NvmlPowerControl {
    nvml: Nvml,
    uuid: String,
    original_mw: u32,
    min_mw: u32,
    max_mw: u32,
    direction: Direction,
    /// Limit applied by this session; `None` while the original limit is in place.
    last_applied_mw: Option<u32>,
    state_dir: PathBuf,
    /// Held for the whole session; the OS releases it if the process dies.
    _lock: File,
}

impl NvmlPowerControl {
    pub fn new(index: u32, state_dir: PathBuf, direction: Direction) -> Result<Self, String> {
        let lock = try_lock(&state_dir)?
            .ok_or("Eco mode is already running in another Overwatt window or terminal.")?;
        // Undo anything an interrupted session left before reading the "original" limit.
        recover_unlocked(&state_dir)?;
        let nvml = Nvml::init().map_err(|e| format!("could not load NVML ({e})"))?;
        let dev = nvml
            .device_by_index(index)
            .map_err(|e| format!("GPU #{index} not found: {e}"))?;
        let uuid = dev
            .uuid()
            .map_err(|e| format!("cannot identify GPU #{index}: {e}"))?;
        let original_mw = dev
            .enforced_power_limit()
            .map_err(|e| format!("cannot read the current power limit: {e}"))?;
        let constraints = dev
            .power_management_limit_constraints()
            .map_err(|e| format!("this GPU does not support power limits: {e}"))?;
        Ok(Self {
            nvml,
            uuid,
            original_mw,
            min_mw: constraints.min_limit,
            max_mw: constraints.max_limit,
            direction,
            last_applied_mw: None,
            state_dir,
            _lock: lock,
        })
    }

    fn current_mw(&self) -> Result<u32, String> {
        let dev = self
            .nvml
            .device_by_uuid(self.uuid.as_str())
            .map_err(|e| e.to_string())?;
        dev.enforced_power_limit().map_err(|e| e.to_string())
    }

    fn apply_mw(&self, mw: u32) -> Result<(), String> {
        let mut dev = self
            .nvml
            .device_by_uuid(self.uuid.as_str())
            .map_err(|e| e.to_string())?;
        dev.set_power_management_limit(mw).map_err(|e| {
            format!("could not change the power limit ({e}); administrator rights are required")
        })
    }

    /// True if the limit is no longer the one this session applied.
    fn changed_by_someone_else(&self) -> bool {
        match (self.last_applied_mw, self.current_mw()) {
            (Some(ours), Ok(now)) => now != ours,
            _ => false,
        }
    }

    fn step_aside(&mut self) {
        self.last_applied_mw = None;
        clear_record(&self.state_dir);
    }
}

impl PowerControl for NvmlPowerControl {
    fn limits(&self) -> Limits {
        Limits {
            min_w: self.min_mw as f64 / 1000.0,
            ceiling_w: self.original_mw as f64 / 1000.0,
            max_w: self.max_mw as f64 / 1000.0,
        }
    }

    fn direction(&self) -> Direction {
        self.direction
    }

    fn apply_limit_w(&mut self, watts: f64) -> Result<(), String> {
        if self.changed_by_someone_else() {
            self.step_aside();
            return Err(
                "the power limit was changed by another program; eco mode left it as it is".into(),
            );
        }
        let (low, high) = match self.direction {
            Direction::Lower => (self.min_mw.min(self.original_mw), self.original_mw),
            Direction::Raise => (self.original_mw, self.max_mw.max(self.original_mw)),
        };
        let mw = ((watts * 1000.0).round() as u32).clamp(low, high);
        // Record what is about to happen *before* changing anything.
        write_record(
            &self.state_dir,
            &RecoveryRecord {
                gpu_uuid: self.uuid.clone(),
                original_mw: self.original_mw,
                last_applied_mw: mw,
            },
        )?;
        if let Err(e) = self.apply_mw(mw) {
            if self.last_applied_mw.is_none() {
                clear_record(&self.state_dir);
            }
            return Err(e);
        }
        if mw != self.original_mw {
            self.last_applied_mw = Some(mw);
        } else {
            self.step_aside();
        }
        Ok(())
    }

    fn restore(&mut self) -> Result<(), String> {
        if self.last_applied_mw.is_none() {
            return Ok(());
        }
        if self.changed_by_someone_else() {
            self.step_aside();
            return Ok(());
        }
        self.apply_mw(self.original_mw)?;
        self.step_aside();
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
    direction: Direction,
}

impl DemoPowerControl {
    pub const MIN_W: f64 = 100.0;
    pub const CEILING_W: f64 = 225.0;
    pub const MAX_W: f64 = 248.0;

    pub fn new(limit: Arc<Mutex<Option<f64>>>) -> Self {
        Self::with_direction(limit, Direction::Lower)
    }

    pub fn with_direction(limit: Arc<Mutex<Option<f64>>>, direction: Direction) -> Self {
        Self { limit, direction }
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
            max_w: Self::MAX_W,
        }
    }

    fn direction(&self) -> Direction {
        self.direction
    }

    fn apply_limit_w(&mut self, watts: f64) -> Result<(), String> {
        let w = match self.direction {
            Direction::Lower => watts.clamp(Self::MIN_W, Self::CEILING_W),
            Direction::Raise => watts.clamp(Self::CEILING_W, Self::MAX_W),
        };
        *self.limit.lock().map_err(|e| e.to_string())? = (w != Self::CEILING_W).then_some(w);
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
    use std::cell::RefCell;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("overwatt-ctl-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    struct FakeGpu {
        uuid: &'static str,
        power: GpuPower,
        applied: RefCell<Vec<u32>>,
        fail: bool,
    }

    impl RecoveryBackend for FakeGpu {
        fn power(&self, uuid: &str) -> Result<Option<GpuPower>, String> {
            Ok((uuid == self.uuid).then_some(self.power))
        }
        fn apply(&self, _: &str, mw: u32) -> Result<(), String> {
            if self.fail {
                return Err("driver busy".into());
            }
            self.applied.borrow_mut().push(mw);
            Ok(())
        }
    }

    fn gpu(current_mw: u32) -> FakeGpu {
        FakeGpu {
            uuid: "GPU-1",
            power: GpuPower {
                current_mw,
                min_mw: 100_000,
                default_mw: 225_000,
            },
            applied: RefCell::new(Vec::new()),
            fail: false,
        }
    }

    fn record(dir: &Path, original: u32, last: u32) {
        write_record(
            dir,
            &RecoveryRecord {
                gpu_uuid: "GPU-1".into(),
                original_mw: original,
                last_applied_mw: last,
            },
        )
        .unwrap();
    }

    /// Performance mode crashed while the limit was raised: recovery brings back
    /// the normal limit, exactly as for a lowered one.
    #[test]
    fn restores_a_raised_limit_after_a_crash() {
        let dir = tmp("raised");
        record(&dir, 225_000, 248_000);
        let hw = gpu(248_000);
        assert_eq!(recover_with(&dir, &hw).unwrap(), Some(225.0));
        assert_eq!(*hw.applied.borrow(), vec![225_000]);
        assert!(read_record(&dir).is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn demo_raise_stays_within_normal_and_driver_maximum() {
        let shared = Arc::new(Mutex::new(None));
        let mut c = DemoPowerControl::with_direction(shared.clone(), Direction::Raise);
        c.apply_limit_w(1000.0).unwrap();
        assert_eq!(*shared.lock().unwrap(), Some(DemoPowerControl::MAX_W));
        c.apply_limit_w(10.0).unwrap();
        assert_eq!(
            *shared.lock().unwrap(),
            None,
            "never below the normal limit"
        );
        c.apply_limit_w(240.0).unwrap();
        c.restore().unwrap();
        assert_eq!(*shared.lock().unwrap(), None);
    }

    #[test]
    fn restores_when_our_limit_is_still_in_place() {
        let dir = tmp("ours");
        record(&dir, 225_000, 130_000);
        let hw = gpu(130_000);
        assert_eq!(recover_with(&dir, &hw).unwrap(), Some(225.0));
        assert_eq!(*hw.applied.borrow(), vec![225_000]);
        assert!(read_record(&dir).is_none());
    }

    #[test]
    fn leaves_a_limit_someone_else_changed() {
        // After a reboot the user set 180 W in another tool: recovery must not touch it.
        let dir = tmp("theirs");
        record(&dir, 225_000, 130_000);
        let hw = gpu(180_000);
        assert_eq!(recover_with(&dir, &hw).unwrap(), None);
        assert!(hw.applied.borrow().is_empty());
        assert!(read_record(&dir).is_none());
    }

    #[test]
    fn ignores_a_different_or_missing_gpu() {
        let dir = tmp("other-gpu");
        write_record(
            &dir,
            &RecoveryRecord {
                gpu_uuid: "GPU-old".into(),
                original_mw: 225_000,
                last_applied_mw: 130_000,
            },
        )
        .unwrap();
        let hw = gpu(130_000);
        assert_eq!(recover_with(&dir, &hw).unwrap(), None);
        assert!(hw.applied.borrow().is_empty());
    }

    #[test]
    fn never_restores_above_factory_default() {
        // A tampered record asking for 248 W is capped at the 225 W default.
        let dir = tmp("tamper");
        record(&dir, 248_000, 130_000);
        let hw = gpu(130_000);
        assert_eq!(recover_with(&dir, &hw).unwrap(), Some(225.0));
        assert_eq!(*hw.applied.borrow(), vec![225_000]);
    }

    #[test]
    fn failed_recovery_keeps_the_record_for_next_time() {
        let dir = tmp("fail");
        record(&dir, 225_000, 130_000);
        let mut hw = gpu(130_000);
        hw.fail = true;
        assert!(recover_with(&dir, &hw).is_err());
        assert!(read_record(&dir).is_some());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn nothing_to_recover_is_a_no_op() {
        let dir = tmp("none");
        let hw = gpu(225_000);
        assert_eq!(recover_with(&dir, &hw).unwrap(), None);
        assert!(hw.applied.borrow().is_empty());
    }

    #[test]
    fn lock_is_exclusive_and_released_on_drop() {
        let dir = tmp("lock");
        let first = try_lock(&dir).unwrap();
        assert!(first.is_some());
        assert!(
            try_lock(&dir).unwrap().is_none(),
            "a second owner must be refused"
        );
        drop(first);
        assert!(
            try_lock(&dir).unwrap().is_some(),
            "released when the owner goes away"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn recovery_skips_a_session_that_is_still_running() {
        let dir = tmp("live");
        record(&dir, 225_000, 130_000);
        let _held = try_lock(&dir).unwrap().unwrap();
        assert_eq!(recover(&dir).unwrap(), None);
        assert!(
            read_record(&dir).is_some(),
            "the live session's record is untouched"
        );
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
