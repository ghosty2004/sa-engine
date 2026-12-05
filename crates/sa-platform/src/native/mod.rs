//! Native implementation: `std::fs` game folder ([`NativeFs`]), a winit window/event loop
//! ([`run_windowed`]), game pads through gilrs (feature `gamepad`) and audio through cpal (feature
//! `audio`).

#[cfg(feature = "audio")]
mod audio;
mod fs;
#[cfg(feature = "gamepad")]
mod gamepad;
mod window;

#[cfg(feature = "audio")]
pub use audio::CpalAudio;
pub use fs::NativeFs;
#[cfg(feature = "gamepad")]
pub use gamepad::Pads;
pub use window::{WindowApp, WindowConfig, map_key, run_windowed, set_pointer_capture};
/// The native window type handed to [`WindowApp::init`] (implements the raw window handle
/// traits wgpu needs for a surface).
pub use winit::window::Window;
/// Full screen modes of a [`Window`] (`Window::set_fullscreen`).
pub use winit::window::Fullscreen;
/// Window sizes in physical pixels.
pub use winit::dpi::PhysicalSize;

/// The per-user folder that stands in for `My Documents` (`SHGetFolderPathA(CSIDL_PERSONAL)`):
/// `$XDG_DATA_HOME/sa-engine/documents`, else `~/.local/share/sa-engine/documents`.
pub fn documents_dir() -> std::path::PathBuf {
    xdg_dir("XDG_DATA_HOME", ".local/share").join("documents")
}

/// The engine's cache folder: `$XDG_CACHE_HOME/sa-engine`, else `~/.cache/sa-engine` (the packed executable's
/// libraries, `sa_platform::pack`).
pub fn cache_dir() -> std::path::PathBuf {
    xdg_dir("XDG_CACHE_HOME", ".cache")
}

/// `$VAR/sa-engine`, else `~/HOME_REL/sa-engine` (the temporary folder without a home).
fn xdg_dir(var: &str, home_rel: &str) -> std::path::PathBuf {
    let base = std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(home_rel)))
        .unwrap_or_else(std::env::temp_dir);
    base.join("sa-engine")
}
