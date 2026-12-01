//! Platform layer. Each OS module provides the same names:
//! `Desktop` (input injection session), `ScreenSource` (capture + input for a
//! shared screen), `RawFrame`, `EdgeCapture` (keyboard/mouse sharing source),
//! `audio::{AudioCapture, AudioPlayer}` and `device_name()`.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;
