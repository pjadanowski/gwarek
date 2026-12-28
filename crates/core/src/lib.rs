pub mod bench;
pub mod dictate;
pub mod engine;
pub mod history;
pub mod mic;
pub mod models;
pub mod settings;
pub mod system;
pub mod text;
pub mod totals;
pub mod update;

// Te same moduły w dwóch wersjach: skrót, wklejanie, mikrofon i mysz każdy system robi inaczej.
#[cfg(target_os = "linux")]
#[path = "linux/desktop.rs"]
pub mod desktop;
#[cfg(target_os = "linux")]
#[path = "linux/focus.rs"]
mod focus;
#[cfg(target_os = "linux")]
#[path = "linux/keyboard.rs"]
mod keyboard;
#[cfg(target_os = "linux")]
#[path = "linux/mouse.rs"]
pub mod mouse;
#[cfg(target_os = "linux")]
#[path = "linux/recorder.rs"]
mod recorder;

#[cfg(windows)]
#[path = "windows/desktop.rs"]
pub mod desktop;
#[cfg(windows)]
#[path = "windows/hooks.rs"]
mod hooks;
#[cfg(windows)]
#[path = "windows/mouse.rs"]
pub mod mouse;
#[cfg(windows)]
#[path = "windows/recorder.rs"]
mod recorder;
