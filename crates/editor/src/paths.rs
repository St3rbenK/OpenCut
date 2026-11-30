//! Where the app keeps its own files: speech models, the recent projects
//! list and the autosave, in the platform's per-user app data folder.

use std::path::PathBuf;
use std::sync::OnceLock;

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Sets the app data folder, for platforms that hand one to the app
/// (Android's files dir). Call once, before anything else.
pub fn set_app_data_dir(dir: PathBuf) {
    let _ = DATA_DIR.set(dir);
}

pub fn app_data_dir() -> PathBuf {
    if let Some(dir) = DATA_DIR.get() {
        return dir.clone();
    }
    let home = || std::env::var_os("HOME").map(PathBuf::from);
    let base = if cfg!(target_os = "macos") {
        home().map(|home| home.join("Library/Application Support/OpenCut"))
    } else if cfg!(target_os = "windows") {
        std::env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join("OpenCut"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(|dir| PathBuf::from(dir).join("opencut"))
            .or_else(|| home().map(|home| home.join(".local/share/opencut")))
    };
    base.unwrap_or_else(|| std::env::temp_dir().join("OpenCut"))
}

/// Unsaved work, written every little while; offered back after a crash
/// or a close without saving.
pub fn autosave_file() -> PathBuf {
    app_data_dir().join("autosave.opencut")
}

fn recent_file() -> PathBuf {
    app_data_dir().join("recent.json")
}

const MAX_RECENT: usize = 10;

/// Recently opened or saved projects that still exist, newest first.
pub fn recent_projects() -> Vec<PathBuf> {
    std::fs::read_to_string(recent_file())
        .ok()
        .and_then(|json| serde_json::from_str::<Vec<PathBuf>>(&json).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|path| path.exists())
        .collect()
}

pub fn remember_project(path: &std::path::Path) {
    let mut recent = recent_projects();
    recent.retain(|existing| existing != path);
    recent.insert(0, path.to_path_buf());
    recent.truncate(MAX_RECENT);
    let _ = std::fs::create_dir_all(app_data_dir());
    if let Ok(json) = serde_json::to_string_pretty(&recent) {
        let _ = std::fs::write(recent_file(), json);
    }
}
