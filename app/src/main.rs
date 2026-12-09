//! Overwatt desktop app.
//!
//! A thin Tauri shell around `overwatt_core`: the window shows the GPU, records
//! sessions and renders reports. Like the command line tool it is read-only:
//! it never changes any GPU, driver or system setting.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use overwatt_core::control::{self, Direction, NvmlPowerControl, PowerControl, Watchdog};
use overwatt_core::model::{GpuInfo, Sample, Summary};
use overwatt_core::recorder::{LiveState, Recorder, RecorderConfig, SessionResult};
use overwatt_core::telemetry::{DemoSource, GpuSource, NvmlSource};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager, RunEvent, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_plugin_opener::OpenerExt;

/// Global hotkeys that switch eco mode off from anywhere, even inside a game.
/// The first one avoids function keys, which need Fn on many keyboards.
const PANIC_SHORTCUTS: [&str; 2] = ["Ctrl+Shift+Alt+E", "Ctrl+Shift+F12"];
/// Argument that turns this executable into the eco watchdog (see `control.rs`).
const WATCHDOG_ARG: &str = "--eco-watchdog";

/// Sessions are app data: they live in the app's own local data folder
/// (`%LOCALAPPDATA%\io.github.st9ven.overwatt\sessions` on Windows), which the
/// uninstaller removes when the user asks it to delete app data. Reports the user
/// wants to keep or share are saved wherever they choose, through a Save dialog.
fn sessions_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map(|d| d.join("sessions"))
        .map_err(|e| e.to_string())
}

/// Versions up to 0.4.0 kept sessions in Documents\Overwatt\sessions. Move them
/// to the app-data folder, then remove the old folders only if they are empty.
fn migrate_legacy_sessions(app: &AppHandle) {
    let Ok(docs) = app.path().document_dir() else {
        return;
    };
    let old_root = docs.join("Overwatt");
    let old = old_root.join("sessions");
    let Ok(entries) = fs::read_dir(&old) else {
        return;
    };
    let Ok(new) = sessions_dir(app) else { return };
    if fs::create_dir_all(&new).is_err() {
        return;
    }
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name();
        if valid_session_id(&name.to_string_lossy()) && !new.join(&name).exists() {
            let _ = fs::rename(entry.path(), new.join(&name));
        }
    }
    // `remove_dir` only succeeds on empty folders, so nothing else is ever deleted.
    let _ = fs::remove_dir(&old);
    let _ = fs::remove_dir(&old_root);
}

#[derive(Default)]
struct AppState {
    /// Kept open for quick idle readings on the home screen.
    probe: Mutex<Option<NvmlSource>>,
    recorder: Mutex<Option<Recorder>>,
    /// Guards a real eco session; restores the power limit if this process dies.
    watchdog: Mutex<Option<Watchdog>>,
    /// Power limit restored at start-up from an earlier session that did not end cleanly.
    recovered_w: Mutex<Option<f64>>,
}

#[derive(Serialize)]
struct Status {
    gpu: Option<GpuInfo>,
    error: Option<String>,
    presentmon: bool,
    version: &'static str,
    sessions_dir: String,
    panic_shortcut: &'static str,
    /// Set when start-up undid a power limit left by an earlier session.
    recovered_w: Option<f64>,
}

#[derive(Serialize)]
struct SessionListItem {
    id: String,
    started_ms: u64,
    gpu: String,
    demo: bool,
    target_fps: f64,
    duration_s: f64,
    avg_fps: Option<f64>,
    avg_power_w: Option<f64>,
    savings_pct: Option<f64>,
}

#[derive(Serialize)]
struct LoadedSession {
    id: String,
    summary: Summary,
    samples: Vec<Sample>,
}

fn find_bundled_presentmon(app: &AppHandle) -> Option<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(res) = app.path().resource_dir() {
        dirs.push(res.join("resources"));
        dirs.push(res);
    }
    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
    {
        dirs.push(exe_dir.join("resources"));
        dirs.push(exe_dir);
    }
    overwatt_core::find_presentmon(dirs.iter().map(PathBuf::as_path))
}

#[tauri::command]
fn status(app: AppHandle, state: State<AppState>) -> Status {
    let mut probe = state
        .probe
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (gpu, error) = match probe.as_ref() {
        Some(src) => (Some(src.info()), None),
        None => match NvmlSource::new(0) {
            Ok(src) => {
                let info = src.info();
                *probe = Some(src);
                (Some(info), None)
            }
            Err(e) => (None, Some(e)),
        },
    };
    Status {
        gpu,
        error,
        presentmon: find_bundled_presentmon(&app).is_some(),
        version: env!("CARGO_PKG_VERSION"),
        sessions_dir: sessions_dir(&app)
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        panic_shortcut: PANIC_SHORTCUTS[0],
        recovered_w: state.recovered_w.lock().ok().and_then(|mut r| r.take()),
    }
}

/// One reading for the home screen, while no session is running.
#[tauri::command]
fn idle_sample(state: State<AppState>) -> Option<Sample> {
    state.probe.lock().ok()?.as_mut().map(|src| src.sample(0.0))
}

#[tauri::command]
fn start_session(
    app: AppHandle,
    state: State<AppState>,
    target_fps: f64,
    demo: bool,
    mode: String,
) -> Result<SessionStart, String> {
    let direction = match mode.as_str() {
        "measure" => None,
        "eco" => Some(Direction::Lower),
        "performance" => Some(Direction::Raise),
        other => return Err(format!("Unknown mode: {other}")),
    };
    let mut slot = state.recorder.lock().map_err(|e| e.to_string())?;
    if slot.is_some() {
        return Err("A session is already running.".into());
    }
    if !(10.0..=1000.0).contains(&target_fps) {
        return Err("Target FPS must be between 10 and 1000.".into());
    }
    let (source, power): (Box<dyn GpuSource + Send>, Option<Box<dyn PowerControl>>) =
        match (demo, direction) {
            (true, Some(d)) => {
                let (src, ctl) = DemoSource::with_control(d);
                (Box::new(src), Some(Box::new(ctl)))
            }
            (true, None) => (Box::new(DemoSource::new()), None),
            (false, None) => (Box::new(NvmlSource::new(0)?), None),
            (false, Some(d)) => {
                // Takes the lock and undoes anything an interrupted session left behind.
                let ctl = NvmlPowerControl::new(0, control::state_dir(), d)?;
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                let dog = control::spawn_watchdog(&exe, &[WATCHDOG_ARG])?;
                *state.watchdog.lock().map_err(|e| e.to_string())? = Some(dog);
                (Box::new(NvmlSource::new(0)?), Some(Box::new(ctl)))
            }
        };
    let cfg = RecorderConfig {
        target_fps,
        interval: Duration::from_millis(500),
        // A demo replays a two-minute session in about twelve seconds.
        duration_s: demo.then_some(120.0),
        presentmon: if demo {
            None
        } else {
            find_bundled_presentmon(&app)
        },
        out_dir: sessions_dir(&app)?,
        simulated_tick: demo.then(|| Duration::from_millis(100)),
    };
    let recorder = match Recorder::start(source, cfg, power, |_| {}) {
        Ok(r) => r,
        Err(e) => {
            finish_watchdog(&state);
            return Err(e);
        }
    };
    let mut hotkey = None;
    if direction.is_some() {
        // Another app may already own a shortcut; the UI shows the one that worked,
        // or points to the button if none did.
        for key in PANIC_SHORTCUTS {
            let flag = recorder.eco_off_flag();
            let ok = app
                .global_shortcut()
                .on_shortcut(key, move |_, _, event| {
                    if event.state == ShortcutState::Pressed {
                        flag.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                })
                .is_ok();
            if ok && hotkey.is_none() {
                hotkey = Some(key);
            }
        }
    }
    *slot = Some(recorder);
    Ok(SessionStart { hotkey })
}

#[derive(Serialize)]
struct SessionStart {
    /// Escape hotkey registered for this session, if any.
    hotkey: Option<&'static str>,
}

/// Switch eco mode off at once (restores the original power limit); recording continues.
#[tauri::command]
fn disable_eco(state: State<AppState>) -> Result<(), String> {
    match state.recorder.lock().map_err(|e| e.to_string())?.as_ref() {
        Some(r) => {
            r.disable_eco();
            Ok(())
        }
        None => Err("No session is running.".into()),
    }
}

fn finish_watchdog(state: &AppState) {
    if let Some(dog) = state.watchdog.lock().ok().and_then(|mut w| w.take()) {
        dog.finish();
    }
}

#[tauri::command]
fn live(state: State<AppState>) -> Option<LiveState> {
    state.recorder.lock().ok()?.as_ref().map(Recorder::live)
}

#[tauri::command]
fn stop_session(app: AppHandle, state: State<AppState>) -> Result<LoadedSession, String> {
    let recorder = state
        .recorder
        .lock()
        .map_err(|e| e.to_string())?
        .take()
        .ok_or("No session is running.")?;
    let result = recorder.stop();
    // The recorder has restored the power limit; the watchdog can now exit.
    finish_watchdog(&state);
    for key in PANIC_SHORTCUTS {
        let _ = app.global_shortcut().unregister(key);
    }
    let SessionResult {
        dir,
        summary,
        samples,
    } = result?;
    Ok(LoadedSession {
        id: session_id(&dir),
        summary,
        samples,
    })
}

fn session_id(dir: &Path) -> String {
    dir.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Only plain `session-<digits>` names are accepted, so the UI can never point
/// the app at a path outside the sessions folder.
fn valid_session_id(id: &str) -> bool {
    id.strip_prefix("session-")
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

fn session_path(app: &AppHandle, id: &str) -> Result<PathBuf, String> {
    if !valid_session_id(id) {
        return Err("Invalid session id.".into());
    }
    Ok(sessions_dir(app)?.join(id))
}

#[tauri::command]
fn list_sessions(app: AppHandle) -> Vec<SessionListItem> {
    let Ok(root) = sessions_dir(&app) else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut items: Vec<SessionListItem> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let id = e.file_name().to_string_lossy().into_owned();
            let started_ms = id.strip_prefix("session-")?.parse::<u64>().ok()?;
            let text = fs::read_to_string(e.path().join("summary.json")).ok()?;
            let s: Summary = serde_json::from_str(&text).ok()?;
            // Folder names from older versions hold seconds, not milliseconds.
            let started_ms = if started_ms < 100_000_000_000 {
                started_ms * 1000
            } else {
                started_ms
            };
            Some(SessionListItem {
                id,
                started_ms,
                demo: s.gpu.driver == "demo",
                gpu: s.gpu.name,
                target_fps: s.target_fps,
                duration_s: s.duration_s,
                avg_fps: s.avg_fps,
                avg_power_w: s.avg_power_w,
                savings_pct: s.est_savings_pct,
            })
        })
        .collect();
    items.sort_by_key(|b| std::cmp::Reverse(b.started_ms));
    items.truncate(50);
    items
}

#[tauri::command]
fn load_session(app: AppHandle, id: String) -> Result<LoadedSession, String> {
    let dir = session_path(&app, &id)?;
    let summary: Summary = serde_json::from_str(
        &fs::read_to_string(dir.join("summary.json"))
            .map_err(|e| format!("Cannot read session: {e}"))?,
    )
    .map_err(|e| e.to_string())?;
    let samples = fs::read_to_string(dir.join("samples.jsonl"))
        .map_err(|e| format!("Cannot read session: {e}"))?
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    Ok(LoadedSession {
        id,
        summary,
        samples,
    })
}

#[tauri::command]
fn delete_session(app: AppHandle, id: String) -> Result<(), String> {
    let dir = session_path(&app, &id)?;
    fs::remove_dir_all(dir).map_err(|e| format!("Cannot delete session: {e}"))
}

/// Save a standalone HTML report (built by the UI) where the user chooses, then open it.
/// Returns `None` if the user cancels the dialog.
#[tauri::command]
async fn export_report(
    app: AppHandle,
    id: String,
    html: String,
    file_name: String,
) -> Result<Option<String>, String> {
    session_path(&app, &id)?; // validates the id
    // Suggested name from the UI, reduced to characters that are safe in any file name.
    let clean: String = file_name
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
        .take(80)
        .collect();
    let clean = clean.trim().trim_end_matches(".html").trim().to_string();
    let suggested = if clean.is_empty() {
        "Overwatt report".to_string()
    } else {
        clean
    };
    let mut dialog = app
        .dialog()
        .file()
        .set_title("Save Overwatt report")
        .set_file_name(format!("{suggested}.html"))
        .add_filter("Web page", &["html"]);
    if let Ok(docs) = app.path().document_dir() {
        dialog = dialog.set_directory(docs);
    }
    // `async` keeps this blocking dialog off the UI thread.
    let Some(choice) = dialog.blocking_save_file() else {
        return Ok(None);
    };
    let path = choice.into_path().map_err(|e| e.to_string())?;
    fs::write(&path, html).map_err(|e| format!("Cannot save report: {e}"))?;
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())?;
    Ok(Some(path.display().to_string()))
}

#[tauri::command]
fn open_sessions_folder(app: AppHandle) -> Result<(), String> {
    let dir = sessions_dir(&app)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

fn main() {
    // Watchdog mode: wait for the parent Overwatt to exit, then undo any power
    // limit it left lowered. No window is created.
    if std::env::args().any(|a| a == WATCHDOG_ARG) {
        let _ = control::run_watchdog(&control::state_dir());
        return;
    }

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .setup(|app| {
            migrate_legacy_sessions(app.handle());
            // An earlier eco session may have been cut short (crash, killed process):
            // put the original power limit back before anything else.
            if let Ok(Some(w)) = control::recover(&control::state_dir()) {
                *app.state::<AppState>()
                    .recovered_w
                    .lock()
                    .expect("fresh state") = Some(w);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            status,
            idle_sample,
            start_session,
            disable_eco,
            live,
            stop_session,
            list_sessions,
            load_session,
            delete_session,
            export_report,
            open_sessions_folder
        ])
        .build(tauri::generate_context!())
        .expect("error while building Overwatt");

    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            // Closing the window ends the session, which restores the power limit.
            let state = handle.state::<AppState>();
            let recorder = state.recorder.lock().ok().and_then(|mut r| r.take());
            if let Some(recorder) = recorder {
                let _ = recorder.stop();
            }
            finish_watchdog(&state);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::valid_session_id as ok;

    #[test]
    fn session_ids_are_validated() {
        assert!(ok("session-1796637852200"));
        assert!(!ok("session-"));
        assert!(!ok("../secret"));
        assert!(!ok("session-12/../../x"));
    }
}
