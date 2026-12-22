//! The OpenCut editing engine, shared by the desktop and Android apps:
//! the timeline model, undo, project files, the audio mixer and time
//! stretch, the frame compositor, caption drawing, export, and automatic
//! captions. No UI here.

use std::sync::OnceLock;

pub mod autocaption;
pub mod caption_render;
pub mod captions;
pub mod export;
pub mod history;
pub mod look;
pub mod mixer;
#[cfg(target_os = "linux")]
pub mod openh264;
pub mod paths;
pub mod project_file;
pub mod render;
pub mod stretch;
pub mod video_track;

static APP_VERSION: OnceLock<String> = OnceLock::new();

/// Tells the engine which app version it runs in (written into project
/// files). Defaults to the engine's own version.
pub fn set_app_version(version: &str) {
    let _ = APP_VERSION.set(version.to_string());
}

pub fn app_version() -> &'static str {
    APP_VERSION.get().map_or(env!("CARGO_PKG_VERSION"), String::as_str)
}
