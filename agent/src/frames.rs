//! Frame-rate measurement through Intel PresentMon.
//!
//! PresentMon reads Windows' ETW events, so nothing is injected into the game
//! process (no overlay, no DLL). That keeps Overwatt invisible to anti-cheat.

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

/// Keeps a sliding window of frame times per application.
#[derive(Debug, Default)]
pub struct FrameTracker {
    frames: HashMap<String, VecDeque<(Instant, f64)>>,
}

impl FrameTracker {
    const WINDOW: Duration = Duration::from_secs(1);

    pub fn push(&mut self, app: String, ms: f64, at: Instant) {
        self.frames.entry(app).or_default().push_back((at, ms));
    }

    /// FPS of the busiest non-system application over the last second.
    pub fn current(&mut self, now: Instant) -> Option<(String, f64)> {
        for q in self.frames.values_mut() {
            while q
                .front()
                .is_some_and(|(t, _)| now.duration_since(*t) > Self::WINDOW)
            {
                q.pop_front();
            }
        }
        self.frames.retain(|_, q| !q.is_empty());
        self.frames
            .iter()
            .filter(|(app, _)| !is_ignored(app))
            .max_by_key(|(_, q)| q.len())
            .and_then(|(app, q)| {
                let total_ms: f64 = q.iter().map(|(_, ms)| ms).sum();
                (q.len() >= 3 && total_ms > 0.0)
                    .then(|| (app.clone(), q.len() as f64 * 1000.0 / total_ms))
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

    pub fn current(&mut self) -> Option<(String, f64)> {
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
        assert_eq!(t.current(now).unwrap().0, "Minecraft.Windows.exe");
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
        let (app, fps) = t.current(now).unwrap();
        assert_eq!(app, "game.exe");
        assert!((fps - 60.0).abs() < 0.01);
    }
}
