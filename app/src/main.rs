//! Overwatt desktop app.
//!
//! A thin Tauri shell around `overwatt_core`: the window shows the GPU, records
//! sessions and renders reports. Like the command line tool it is read-only:
//! it never changes any GPU, driver or system setting.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use overwatt_core::model::{GpuInfo, Sample, Summary};
use overwatt_core::recorder::{LiveState, Recorder, RecorderConfig, SessionResult};
use overwatt_core::telemetry::{DemoSource, GpuSource, NvmlSource};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

/// Sessions recorded by the app live in Documents\Overwatt\sessions.
fn sessions_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let docs = app
        .path()
        .document_dir()
        .or_else(|_| app.path().app_data_dir())
        .map_err(|e| e.to_string())?;
    Ok(docs.join("Overwatt").join("sessions"))
}

#[derive(Default)]
struct AppState {
    /// Kept open for quick idle readings on the home screen.
    probe: Mutex<Option<NvmlSource>>,
    recorder: Mutex<Option<Recorder>>,
}

#[derive(Serialize)]
struct Status {
    gpu: Option<GpuInfo>,
    error: Option<String>,
    presentmon: bool,
    version: &'static str,
    sessions_dir: String,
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
) -> Result<(), String> {
    let mut slot = state.recorder.lock().map_err(|e| e.to_string())?;
    if slot.is_some() {
        return Err("A session is already running.".into());
    }
    if !(10.0..=1000.0).contains(&target_fps) {
        return Err("Target FPS must be between 10 and 1000.".into());
    }
    let source: Box<dyn GpuSource + Send> = if demo {
        Box::new(DemoSource::new())
    } else {
        Box::new(NvmlSource::new(0)?)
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
    *slot = Some(Recorder::start(source, cfg, |_| {})?);
    Ok(())
}

#[tauri::command]
fn live(state: State<AppState>) -> Option<LiveState> {
    state.recorder.lock().ok()?.as_ref().map(Recorder::live)
}

#[tauri::command]
fn stop_session(state: State<AppState>) -> Result<LoadedSession, String> {
    let recorder = state
        .recorder
        .lock()
        .map_err(|e| e.to_string())?
        .take()
        .ok_or("No session is running.")?;
    let SessionResult {
        dir,
        summary,
        samples,
    } = recorder.stop()?;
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

/// Save a standalone HTML report (built by the UI) next to the session and open it.
#[tauri::command]
fn export_report(app: AppHandle, id: String, html: String) -> Result<String, String> {
    let path = session_path(&app, &id)?.join("report.html");
    fs::write(&path, html).map_err(|e| format!("Cannot save report: {e}"))?;
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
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
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            status,
            idle_sample,
            start_session,
            live,
            stop_session,
            list_sessions,
            load_session,
            delete_session,
            export_report,
            open_sessions_folder
        ])
        .run(tauri::generate_context!())
        .expect("error while running Overwatt");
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
