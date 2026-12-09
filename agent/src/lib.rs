//! Overwatt core: read-only GPU telemetry, frame-rate capture and the savings
//! model. Used by the `overwatt` command line tool and the desktop app.

pub mod analysis;
pub mod control;
pub mod eco;
pub mod frames;
pub mod model;
pub mod perf;
pub mod recorder;
pub mod telemetry;

use std::path::{Path, PathBuf};

/// Look for a PresentMon executable (`PresentMon*.exe`) in the given folders.
pub fn find_presentmon<'a>(dirs: impl IntoIterator<Item = &'a Path>) -> Option<PathBuf> {
    dirs.into_iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| {
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                let n = n.to_lowercase();
                n.starts_with("presentmon") && n.ends_with(".exe")
            })
        })
}
