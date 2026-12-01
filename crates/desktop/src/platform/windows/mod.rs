//! Windows platform layer: DXGI desktop duplication, SendInput injection,
//! low-level hooks for keyboard/mouse sharing, WASAPI audio (via cpal).
//! Mirrors the API of the Linux module.

pub mod audio;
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
        Ok(Self { capture: capture::Duplication::start()?, injector: input::Injector::default() })
    }
    pub fn extend() -> Result<Self> {
        Err(anyhow!("Second screen from Windows needs a virtual display driver, which is not bundled yet. Use Cast my screen instead."))
    }
    pub fn next(&self, timeout: Duration) -> Result<Option<RawFrame>> {
        self.capture.next(timeout)
    }
    /// Absolute coordinates map onto the shared (primary) monitor.
    pub fn inject(&self, ev: InputEvent) {
        self.injector.apply(ev, Some(self.capture.monitor_rect()));
    }
}

pub fn device_name() -> String {
    std::env::var("COMPUTERNAME").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "Windows PC".into())
}
