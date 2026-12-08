//! Frame-rate measurement through Intel PresentMon.
//!
//! PresentMon reads Windows' ETW events, so nothing is injected into the game
//! process (no overlay, no DLL): Overwatt never touches the game process.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

/// Processes that present frames but are never "the game": the compositor,
/// Overwatt's own window (WebView2), browsers, launchers and chat apps.
const IGNORED_APPS: &[&str] = &[
    "dwm.exe",
    "<error>",
    "<unknown>",
    "msedgewebview2.exe",
    "msedge.exe",
    "chrome.exe",
    "firefox.exe",
    "opera.exe",
    "brave.exe",
    "discord.exe",
    "steamwebhelper.exe",
    "explorer.exe",
    "spotify.exe",
    "code.exe",
    "nvidia overlay.exe",
    "nvcontainer.exe",
    "epicgameslauncher.exe",
    "epicwebhelper.exe",
    "obs64.exe",
    "claude.exe",
    "ms-teams.exe",
    "teams.exe",
    "slack.exe",
    "whatsapp.exe",
    "telegram.exe",
    "notion.exe",
    "figma.exe",
    "m365copilot.exe",
    "copilot.exe",
    "steam.exe",
    "battle.net.exe",
    "riotclientux.exe",
    "riotclientservices.exe",
    "eadesktop.exe",
    "ubisoftconnect.exe",
    "gog galaxy.exe",
    "galaxyclient.exe",
    "applicationframehost.exe",
    "searchhost.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "textinputhost.exe",
    "nvidia app.exe",
];

/// True for processes whose frames must never be counted as the game's.
fn is_ignored(app: &str) -> bool {
    let app = app.to_lowercase();
    IGNORED_APPS.contains(&app.as_str()) || app.starts_with("overwatt")
}
/// Column names used by PresentMon 1.x and 2.x for the frame interval.
const FRAMETIME_COLUMNS: &[&str] = &["MsBetweenPresents", "FrameTime", "MsBetweenDisplayChange"];

/// Parses PresentMon's CSV stream line by line.
#[derive(Debug, Default)]
pub struct CsvParser {
    app_col: Option<usize>,
    ft_col: Option<usize>,
}

impl CsvParser {
    /// Returns `(application, frame_time_ms)` for data rows, `None` otherwise.
    pub fn feed(&mut self, line: &str) -> Option<(String, f64)> {
        let fields: Vec<&str> = line.trim_end().split(',').collect();
        if self.app_col.is_none() {
            if let Some(app) = fields.iter().position(|f| *f == "Application") {
                self.app_col = Some(app);
                self.ft_col = FRAMETIME_COLUMNS
                    .iter()
                    .find_map(|name| fields.iter().position(|f| f == name));
            }
            return None;
        }
        let app = fields.get(self.app_col?)?.to_string();
        let ms: f64 = fields.get(self.ft_col?)?.parse().ok()?;
        (ms > 0.0 && ms < 1000.0).then_some((app, ms))
    }
}

/// Frame-pacing statistics for a batch of consecutive frames.
#[derive(Debug, Clone, PartialEq)]
pub struct Pacing {
    pub frames: u32,
    /// 99th-percentile frame time, in ms. `1000 / p99_ms` is the "1% low" frame rate.
    pub p99_ms: f64,
    /// Frames that took more than twice the batch median, at least 4 ms longer,
    /// and longer than one frame at the target rate (so they actually fell below it).
    pub stutters: u32,
}

/// A frame counts as a stutter if it took this many times the typical frame...
const STUTTER_FACTOR: f64 = 2.0;
/// ...and at least this many milliseconds more, so tiny jitter at very high FPS is ignored.
const STUTTER_MIN_EXTRA_MS: f64 = 4.0;

/// Value at quantile `q` (0–1) of `v`, which is sorted in place.
pub fn quantile(v: &mut [f64], q: f64) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let idx = ((v.len() - 1) as f64 * q.clamp(0.0, 1.0)).round() as usize;
    Some(v[idx])
}

/// Pacing of a batch of frame times (ms). Needs a few frames to be meaningful.
///
/// A hitch only counts as a stutter if that frame also took longer than one frame
/// at `target_fps`: at 200 FPS, a frame that briefly runs at 100 FPS is not felt.
pub fn pacing(frame_times: &[f64], target_fps: f64) -> Option<Pacing> {
    if frame_times.len() < 5 {
        return None;
    }
    let mut sorted = frame_times.to_vec();
    let median = quantile(&mut sorted, 0.5)?;
    let p99_ms = quantile(&mut sorted, 0.99)?;
    let target_ms = if target_fps > 0.0 {
        1000.0 / target_fps
    } else {
        0.0
    };
    let stutters = frame_times
        .iter()
        .filter(|ft| {
            **ft > median * STUTTER_FACTOR
                && **ft - median >= STUTTER_MIN_EXTRA_MS
                && **ft > target_ms
        })
        .count() as u32;
    Some(Pacing {
        frames: frame_times.len() as u32,
        p99_ms,
        stutters,
    })
}

/// What the tracker reports for the busiest application at each sample.
#[derive(Debug, Clone)]
pub struct FrameSample {
    pub app: String,
    pub fps: f64,
    /// Frame times (ms) presented by that application since the previous sample.
    pub frame_times: Vec<f64>,
}

/// Keeps a sliding window of frame times per application, plus the frames
/// received since the last sample (for pacing statistics).
#[derive(Debug, Default)]
pub struct FrameTracker {
    frames: HashMap<String, VecDeque<(Instant, f64)>>,
    pending: HashMap<String, Vec<f64>>,
}

impl FrameTracker {
    const WINDOW: Duration = Duration::from_secs(1);

    pub fn push(&mut self, app: String, ms: f64, at: Instant) {
        self.pending.entry(app.clone()).or_default().push(ms);
        self.frames.entry(app).or_default().push_back((at, ms));
    }

    /// FPS of the busiest non-system application over the last second, and its
    /// frames since the previous call. Pending frames of other apps are dropped.
    pub fn current(&mut self, now: Instant) -> Option<FrameSample> {
        for q in self.frames.values_mut() {
            while q
                .front()
                .is_some_and(|(t, _)| now.duration_since(*t) > Self::WINDOW)
            {
                q.pop_front();
            }
        }
        self.frames.retain(|_, q| !q.is_empty());
        let busiest = self
            .frames
            .iter()
            .filter(|(app, _)| !is_ignored(app))
            .max_by_key(|(_, q)| q.len())
            .and_then(|(app, q)| {
                let total_ms: f64 = q.iter().map(|(_, ms)| ms).sum();
                (q.len() >= 3 && total_ms > 0.0)
                    .then(|| (app.clone(), q.len() as f64 * 1000.0 / total_ms))
            });
        let mut pending = std::mem::take(&mut self.pending);
        busiest.map(|(app, fps)| FrameSample {
            frame_times: pending.remove(&app).unwrap_or_default(),
            app,
            fps,
        })
    }
}

/// A running PresentMon child process feeding frame events.
pub struct PresentMon {
    child: Child,
    rx: Receiver<(String, f64, Instant)>,
    tracker: FrameTracker,
}

impl PresentMon {
    pub fn spawn(exe: &Path) -> Result<Self, String> {
        let mut cmd = Command::new(exe);
        cmd.args([
            "--output_stdout",
            "--stop_existing_session",
            "--session_name",
            "Overwatt",
        ]);
        #[cfg(windows)]
        {
            // Run PresentMon without flashing a console window from the desktop app.
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("could not start PresentMon at {}: {e}", exe.display()))?;
        let stdout = child.stdout.take().ok_or("PresentMon has no stdout")?;
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut parser = CsvParser::default();
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some((app, ms)) = parser.feed(&line)
                    && tx.send((app, ms, Instant::now())).is_err()
                {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            rx,
            tracker: FrameTracker::default(),
        })
    }

    pub fn current(&mut self) -> Option<FrameSample> {
        for (app, ms, at) in self.rx.try_iter() {
            self.tracker.push(app, ms, at);
        }
        self.tracker.current(Instant::now())
    }
}

impl Drop for PresentMon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_presentmon_v1_and_v2_headers() {
        let mut v1 = CsvParser::default();
        assert!(
            v1.feed("Application,ProcessID,SwapChainAddress,MsBetweenPresents")
                .is_none()
        );
        assert_eq!(
            v1.feed("game.exe,42,0x1,16.6").unwrap(),
            ("game.exe".into(), 16.6)
        );

        let mut v2 = CsvParser::default();
        v2.feed("Application,ProcessID,PresentMode,FrameTime,GPUBusy");
        assert_eq!(v2.feed("game.exe,42,Hardware,6.9,5.0").unwrap().1, 6.9);
    }

    #[test]
    fn smooth_frames_have_no_stutters() {
        let p = pacing(&[6.0, 6.1, 5.9, 6.0, 6.2, 6.0, 5.8, 6.1], 60.0).unwrap();
        assert_eq!(p.stutters, 0);
        assert_eq!(p.frames, 8);
        assert!(p.p99_ms < 6.3);
    }

    #[test]
    fn hitches_are_counted_but_jitter_is_not() {
        let mut ft = vec![6.0; 100];
        ft[10] = 25.0; // a visible hitch
        ft[50] = 40.0; // another one
        ft[70] = 9.0; // 1.5x: jitter, not a stutter
        let p = pacing(&ft, 60.0).unwrap();
        assert_eq!(p.stutters, 2);
        assert!(p.p99_ms >= 25.0, "p99 {}", p.p99_ms);
    }

    #[test]
    fn tiny_spikes_at_very_high_fps_are_ignored() {
        // 1 ms frames with a 2.5 ms one: more than 2x, but only 1.5 ms extra.
        let mut ft = vec![1.0; 50];
        ft[5] = 2.5;
        assert_eq!(pacing(&ft, 60.0).unwrap().stutters, 0);
    }

    #[test]
    fn too_few_frames_give_no_pacing() {
        assert!(pacing(&[6.0, 7.0], 60.0).is_none());
    }

    #[test]
    fn hitches_that_stay_above_the_target_are_not_stutters() {
        // ~195 FPS with hitches to ~80 FPS: twice as slow, yet still above a 60 FPS target.
        let mut ft = vec![5.1; 200];
        ft[20] = 12.5;
        ft[90] = 25.0; // this one falls below 60 FPS
        assert_eq!(pacing(&ft, 60.0).unwrap().stutters, 1);
        // With a 165 FPS target both are felt.
        assert_eq!(pacing(&ft, 165.0).unwrap().stutters, 2);
    }

    #[test]
    fn rejects_garbage_rows() {
        let mut p = CsvParser::default();
        p.feed("Application,MsBetweenPresents");
        assert!(p.feed("game.exe,NA").is_none());
        assert!(p.feed("game.exe,-1").is_none());
        assert!(p.feed("game.exe").is_none());
    }

    #[test]
    fn own_window_and_browsers_are_never_the_game() {
        let mut t = FrameTracker::default();
        let now = Instant::now();
        for app in [
            "msedgewebview2.exe",
            "Overwatt.exe",
            "chrome.exe",
            "Discord.exe",
        ] {
            for _ in 0..165 {
                t.push(app.into(), 1000.0 / 165.0, now);
            }
        }
        assert!(t.current(now).is_none());
        for _ in 0..90 {
            t.push("Minecraft.Windows.exe".into(), 1000.0 / 90.0, now);
        }
        assert_eq!(t.current(now).unwrap().app, "Minecraft.Windows.exe");
    }

    #[test]
    fn tracker_picks_busiest_app_and_ignores_dwm() {
        let mut t = FrameTracker::default();
        let now = Instant::now();
        for _ in 0..200 {
            t.push("dwm.exe".into(), 4.0, now);
        }
        for _ in 0..60 {
            t.push("game.exe".into(), 1000.0 / 60.0, now);
        }
        let f = t.current(now).unwrap();
        assert_eq!(f.app, "game.exe");
        assert!((f.fps - 60.0).abs() < 0.01);
        assert_eq!(f.frame_times.len(), 60);
        // Pending frames are consumed by each call.
        assert!(t.current(now).unwrap().frame_times.is_empty());
    }
}
