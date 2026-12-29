//! Windows platform layer: DXGI desktop duplication, SendInput injection,
//! low-level hooks for keyboard/mouse sharing, WASAPI audio (via cpal).
//! Mirrors the API of the Linux module.

pub mod audio;
pub mod displays;
pub mod drivers;
mod capture;
mod hooks;
mod input;

use std::{path::Path, sync::Arc, time::Duration};

use anyhow::{anyhow, Result};
use txu_core::InputEvent;

pub use capture::RawFrame;
pub use hooks::EdgeCapture;

/// Windows needs no portal session: input is injected directly.
pub struct Desktop {
    injector: input::Injector,
}

/// Stand-in for the Linux portal session (same `input` call shape).
pub struct Session<'a>(&'a Desktop);

impl Session<'_> {
    pub fn input(&self, ev: InputEvent) {
        self.0.injector.apply(ev, None);
    }
}

impl Desktop {
    pub fn new(_data_dir: &Path) -> Arc<Self> {
        Arc::new(Self { injector: input::Injector::default() })
    }
    pub fn session(&self) -> Result<Session<'_>> {
        Ok(Session(self))
    }
    pub fn inject_nonblocking(self: &Arc<Self>, ev: InputEvent) {
        self.injector.apply(ev, None);
    }
    pub fn needs_first_permission(&self) -> bool {
        false
    }
    pub fn touch(&self) {}
}

/// Screen source for a hosting session (primary monitor).
pub struct ScreenSource {
    capture: capture::Duplication,
    injector: input::Injector,
}

impl ScreenSource {
    pub fn mirror(_desktop: &Desktop) -> Result<Self> {
        Ok(Self { capture: capture::Duplication::start(false)?, injector: input::Injector::default() })
    }
    /// The virtual monitor from a virtual display driver: Windows lists it in
    /// Settings > Display like a real monitor (extend, duplicate, resolution).
    pub fn extend() -> Result<Self> {
        displays::ensure_extended()?;
        if !capture::has_virtual_display() {
            return Err(anyhow!("No virtual display on this PC. Install the free Virtual Display Driver to use the other device as a real extra monitor."));
        }
        Ok(Self { capture: capture::Duplication::start(true)?, injector: input::Injector::default() })
    }
    pub fn next(&self, timeout: Duration) -> Result<Option<RawFrame>> {
        self.capture.next(timeout)
    }
    /// Absolute coordinates map onto the shared (primary) monitor.
    pub fn inject(&self, ev: InputEvent) {
        self.injector.apply(ev, Some(self.capture.monitor_rect()));
    }
}

pub fn has_virtual_display() -> bool {
    capture::virtual_display_installed()
}

/// One click: install the bundled, pinned virtual display driver (one admin prompt).
/// No third-party app is installed; the monitor then shows in Settings > Display.
pub fn install_virtual_display() -> Result<()> {
    drivers::run_elevated("--install-drivers display")
}

/// Everything this app needs on Windows is bundled or installable in-app.
pub fn missing_dependencies() -> Vec<String> {
    vec![]
}

pub fn install_dependencies() -> Result<()> {
    Ok(())
}

pub fn device_name() -> String {
    std::env::var("COMPUTERNAME").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "Windows PC".into())
}
