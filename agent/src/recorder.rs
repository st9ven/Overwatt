//! Session recording loop, shared by the command line tool and the desktop app.
//!
//! A [`Recorder`] samples the GPU on a background thread, writes every sample
//! to `samples.jsonl` as it goes (so a crash never loses a session) and returns
//! the summary when stopped. It only ever *reads* the GPU.

use crate::analysis;
use crate::control::PowerControl;
use crate::eco::{Action, EcoController};
use crate::frames::{self, PresentMon};
use crate::model::{Sample, Summary};
use crate::telemetry::GpuSource;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How a session should be recorded.
#[derive(Debug, Clone)]
pub struct RecorderConfig {
    pub target_fps: f64,
    /// Time between two samples of a real session.
    pub interval: Duration,
    /// Stop automatically after this many (session) seconds; `None` runs until stopped.
    pub duration_s: Option<f64>,
    /// PresentMon executable used for frame rate; `None` records without FPS.
    pub presentmon: Option<PathBuf>,
    /// Folder in which a `session-<timestamp>` folder is created.
    pub out_dir: PathBuf,
    /// For simulated sources: real time between two samples. Each sample then
    /// counts as one session second, so a demo plays back faster than real time.
    pub simulated_tick: Option<Duration>,
}

/// What a caller can see while a session is running.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct LiveState {
    pub latest: Option<Sample>,
    pub samples: usize,
    /// Set when the loop ended by itself (duration reached or an error).
    pub finished: bool,
    /// Non-fatal problems, e.g. PresentMon could not be started.
    pub warnings: Vec<String>,
    /// Eco mode is on for this session (it can be switched off while recording).
    pub eco_active: bool,
    /// Power limit eco mode currently applies, when it is lowered.
    pub eco_limit_w: Option<f64>,
}

/// Result of a finished session.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SessionResult {
    pub dir: PathBuf,
    pub summary: Summary,
    pub samples: Vec<Sample>,
}

/// A running recording.
pub struct Recorder {
    stop: Arc<AtomicBool>,
    eco_off: Arc<AtomicBool>,
    live: Arc<Mutex<LiveState>>,
    handle: JoinHandle<Result<SessionResult, String>>,
}

impl Recorder {
    /// Create the session folder and start sampling on a background thread.
    /// `eco`, when given, enables eco mode: the recorder lowers the power limit
    /// through it and always restores the original limit when the session ends.
    pub fn start(
        mut source: Box<dyn GpuSource + Send>,
        cfg: RecorderConfig,
        eco: Option<Box<dyn PowerControl>>,
        mut on_sample: impl FnMut(&Sample) + Send + 'static,
    ) -> Result<Self, String> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let dir = cfg.out_dir.join(format!("session-{stamp}"));
        fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let mut log = BufWriter::new(
            File::create(dir.join("samples.jsonl"))
                .map_err(|e| format!("cannot write session: {e}"))?,
        );

        let live = Arc::new(Mutex::new(LiveState::default()));
        let mut presentmon = match &cfg.presentmon {
            Some(path) => match PresentMon::spawn(path) {
                Ok(pm) => Some(pm),
                Err(e) => {
                    push_warning(
                        &live,
                        format!("{e}. Recording without FPS (administrator rights are needed)."),
                    );
                    None
                }
            },
            None => None,
        };

        let stop = Arc::new(AtomicBool::new(false));
        let eco_off = Arc::new(AtomicBool::new(false));
        let (stop_t, live_t, eco_off_t) = (stop.clone(), live.clone(), eco_off.clone());
        let mut eco = eco.map(|ctl| {
            let controller = EcoController::new(cfg.target_fps, ctl.limits());
            (ctl, controller)
        });
        if let Ok(mut l) = live.lock() {
            l.eco_active = eco.is_some();
        }
        let handle = thread::spawn(move || {
            let info = source.info();
            let start = Instant::now();
            let mut samples = Vec::new();
            let mut tick: u32 = 0;
            let mut eco_stats = None;
            let mut frame_log = analysis::FrameLog::default();
            let outcome: Result<(), String> = loop {
                if stop_t.load(Ordering::SeqCst) {
                    break Ok(());
                }
                let t = match cfg.simulated_tick {
                    Some(_) => f64::from(tick),
                    None => start.elapsed().as_secs_f64(),
                };
                if cfg.duration_s.is_some_and(|d| t >= d) {
                    break Ok(());
                }
                let mut s = source.sample(t);
                let frame_times = match presentmon.as_mut().and_then(PresentMon::current) {
                    Some(f) => {
                        s.fps = Some(f.fps);
                        s.app = Some(f.app);
                        Some(f.frame_times)
                    }
                    None => source.simulated_frames(t, s.fps),
                };
                if let Some(p) = frame_times
                    .as_deref()
                    .and_then(|ft| frames::pacing(ft, cfg.target_fps))
                {
                    s.frames = Some(p.frames);
                    s.frame_p99_ms = Some(p.p99_ms);
                    s.stutters = Some(p.stutters);
                    let near = s
                        .fps
                        .is_some_and(|f| f < cfg.target_fps * analysis::UNCAPPED_FACTOR);
                    frame_log.add(frame_times.as_deref().unwrap_or_default(), p.stutters, near);
                }
                s.est_cap_w = analysis::sample_cap(&info, &s, cfg.target_fps);
                if let Some((ctl, controller)) = eco.as_mut() {
                    if eco_off_t.load(Ordering::SeqCst) {
                        restore_or_warn(ctl.as_mut(), &live_t);
                        eco_stats = Some(controller.stats().clone());
                        eco = None;
                    } else {
                        let result = match controller.update(t, s.fps, s.power_w) {
                            Action::Set(w) => ctl.apply_limit_w(w),
                            Action::Restore => ctl.restore(),
                            Action::None => Ok(()),
                        };
                        if let Err(e) = result {
                            // Never keep running in an uncertain state: restore and stop eco.
                            push_warning(&live_t, format!("Eco mode turned off: {e}"));
                            restore_or_warn(ctl.as_mut(), &live_t);
                            eco_stats = Some(controller.stats().clone());
                            eco = None;
                        } else if controller.is_lowered() {
                            s.power_limit_w = Some(controller.current_w());
                        }
                    }
                }
                if let Err(e) = serde_json::to_writer(&mut log, &s)
                    .map_err(|e| e.to_string())
                    .and_then(|()| writeln!(log).map_err(|e| e.to_string()))
                {
                    break Err(format!("cannot write session: {e}"));
                }
                on_sample(&s);
                if let Ok(mut l) = live_t.lock() {
                    l.latest = Some(s.clone());
                    l.samples += 1;
                    l.eco_active = eco.is_some();
                    l.eco_limit_w = s.power_limit_w;
                }
                samples.push(s);
                tick += 1;
                match cfg.simulated_tick {
                    Some(d) => thread::sleep(d),
                    None => {
                        let next = start + cfg.interval * tick;
                        // Sleep in short steps so a stop request is honoured quickly.
                        while !stop_t.load(Ordering::SeqCst) && Instant::now() < next {
                            thread::sleep(
                                next.saturating_duration_since(Instant::now())
                                    .min(Duration::from_millis(50)),
                            );
                        }
                    }
                }
            };
            drop(presentmon);
            // The session is over: the original power limit comes back first.
            if let Some((mut ctl, controller)) = eco.take() {
                restore_or_warn(ctl.as_mut(), &live_t);
                eco_stats = Some(controller.stats().clone());
            }
            if let Ok(mut l) = live_t.lock() {
                l.finished = true;
                l.eco_active = false;
                l.eco_limit_w = None;
            }
            outcome?;
            log.flush().map_err(|e| e.to_string())?;
            let mut summary = analysis::summarize(info, &samples, cfg.target_fps);
            analysis::add_pacing(&mut summary, &frame_log);
            if let Some(stats) = eco_stats {
                analysis::add_eco(&mut summary, stats, &samples);
            }
            let json = serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())?;
            fs::write(dir.join("summary.json"), json).map_err(|e| e.to_string())?;
            Ok(SessionResult {
                dir,
                summary,
                samples,
            })
        });
        Ok(Self {
            stop,
            eco_off,
            live,
            handle,
        })
    }

    /// Flag that stops the loop; safe to set from a Ctrl+C handler.
    pub fn stop_flag(&self) -> Arc<AtomicBool> {
        self.stop.clone()
    }

    /// Switch eco mode off immediately (restores the original limit); recording continues.
    pub fn disable_eco(&self) {
        self.eco_off.store(true, Ordering::SeqCst);
    }

    /// Flag form of [`Recorder::disable_eco`], for hotkeys and signal handlers.
    pub fn eco_off_flag(&self) -> Arc<AtomicBool> {
        self.eco_off.clone()
    }

    /// Snapshot of the running session.
    pub fn live(&self) -> LiveState {
        self.live.lock().map(|l| l.clone()).unwrap_or_default()
    }

    /// Wait until the session ends by itself or through [`Recorder::stop_flag`].
    pub fn wait(self) -> Result<SessionResult, String> {
        self.handle.join().map_err(|_| {
            "The recording stopped because of an internal error. The samples recorded so far \
             are kept in the session folder; please report this at \
             https://github.com/st9ven/Overwatt/issues"
                .to_string()
        })?
    }

    /// Stop the session and return its result.
    pub fn stop(self) -> Result<SessionResult, String> {
        self.stop.store(true, Ordering::SeqCst);
        self.wait()
    }
}

fn restore_or_warn(ctl: &mut dyn PowerControl, live: &Arc<Mutex<LiveState>>) {
    if let Err(e) = ctl.restore() {
        push_warning(
            live,
            format!(
                "Could not restore the original power limit ({e}). Restarting the PC restores it."
            ),
        );
    }
}

fn push_warning(live: &Arc<Mutex<LiveState>>, w: String) {
    if let Ok(mut l) = live.lock() {
        l.warnings.push(w);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::DemoSource;

    fn cfg(dir: &std::path::Path, duration: Option<f64>) -> RecorderConfig {
        RecorderConfig {
            target_fps: 60.0,
            interval: Duration::from_millis(500),
            duration_s: duration,
            presentmon: None,
            out_dir: dir.to_path_buf(),
            simulated_tick: Some(Duration::from_millis(1)),
        }
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("overwatt-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn demo_session_runs_to_duration_and_writes_files() {
        let dir = tmp("full");
        let rec = Recorder::start(
            Box::new(DemoSource::new()),
            cfg(&dir, Some(120.0)),
            None,
            |_| {},
        )
        .unwrap();
        let res = rec.wait().unwrap();
        assert_eq!(res.samples.len(), 120);
        assert!(res.dir.join("summary.json").exists());
        let lines = fs::read_to_string(res.dir.join("samples.jsonl"))
            .unwrap()
            .lines()
            .count();
        assert_eq!(lines, 120);
        assert!(res.summary.est_savings_pct.unwrap() > 20.0);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn eco_lowers_power_keeps_target_and_always_restores() {
        let dir = tmp("eco");
        let (src, ctl) = DemoSource::with_eco();
        let probe = ctl.clone();
        let rec = Recorder::start(
            Box::new(src),
            cfg(&dir, Some(120.0)),
            Some(Box::new(ctl)),
            |_| {},
        )
        .unwrap();
        let res = rec.wait().unwrap();
        // Restored at the end of the session.
        assert_eq!(probe.current_limit(), None);
        let eco = res.summary.eco.as_ref().expect("eco stats");
        assert!(eco.changes > 0 && eco.lowest_limit_w.unwrap() >= 100.0);
        // While gaming, the demo GPU drew clearly less than its uncapped 212 W...
        let gaming: Vec<_> = res
            .samples
            .iter()
            .filter(|s| (40.0..80.0).contains(&s.t))
            .collect();
        let avg_power = gaming.iter().filter_map(|s| s.power_w).sum::<f64>() / gaming.len() as f64;
        assert!(avg_power < 190.0, "avg power {avg_power}");
        // ...and stayed at or above the 60 FPS target.
        assert!(
            gaming
                .iter()
                .filter_map(|s| s.fps)
                .all(|f| f >= 60.0 * 1.03 - 3.0)
        );
        assert!(res.summary.findings.iter().any(|f| f.code == "eco-applied"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn disabling_eco_mid_session_restores_immediately() {
        let dir = tmp("eco-off");
        let (src, ctl) = DemoSource::with_eco();
        let shared = ctl.clone();
        let mut c = cfg(&dir, Some(120.0));
        c.simulated_tick = Some(Duration::from_millis(2));
        let rec = Recorder::start(Box::new(src), c, Some(Box::new(ctl)), |_| {}).unwrap();
        while rec.live().latest.as_ref().is_none_or(|s| s.t < 50.0) {
            thread::sleep(Duration::from_millis(1));
        }
        rec.disable_eco();
        thread::sleep(Duration::from_millis(20));
        assert!(!rec.live().eco_active);
        let res = rec.wait().unwrap();
        assert!(
            res.samples
                .iter()
                .filter(|s| s.t > 60.0)
                .all(|s| s.power_limit_w.is_none())
        );
        assert_eq!(shared.current_limit(), None);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn stop_ends_an_open_session() {
        let dir = tmp("stop");
        let rec =
            Recorder::start(Box::new(DemoSource::new()), cfg(&dir, None), None, |_| {}).unwrap();
        thread::sleep(Duration::from_millis(30));
        assert!(rec.live().samples > 0);
        let res = rec.stop().unwrap();
        assert!(!res.samples.is_empty());
        let _ = fs::remove_dir_all(dir);
    }
}
