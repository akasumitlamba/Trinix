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
        Ok(Self { capture: capture::Duplication::start(false)?, injector: input::Injector::default() })
    }
    /// The virtual monitor from a virtual display driver: Windows lists it in
    /// Settings > Display like a real monitor (extend, duplicate, resolution).
    pub fn extend() -> Result<Self> {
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
    capture::has_virtual_display()
}

/// One click: download the official Virtual Display Driver release and run its
/// installer (Windows asks for admin once). Its monitor then shows in Settings > Display.
pub fn install_virtual_display() -> Result<()> {
    let script = r#"$ErrorActionPreference='Stop'
$r=Invoke-RestMethod -Headers @{'User-Agent'='TrinixUltra'} https://api.github.com/repos/VirtualDrivers/Virtual-Display-Driver/releases/latest
$a=$r.assets | Where-Object { $_.name -match '\.(exe|msi)$' -and $_.name -notmatch 'arm64' } | Select-Object -First 1
if(-not $a){ exit 2 }
$f=Join-Path $env:TEMP $a.name
Invoke-WebRequest -UseBasicParsing -Headers @{'User-Agent'='TrinixUltra'} $a.browser_download_url -OutFile $f
Start-Process -Verb RunAs -Wait -FilePath $f"#;
    let status = std::process::Command::new("powershell").args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script]).status()?;
    match status.code() {
        Some(0) => Ok(()),
        Some(2) => Err(anyhow!("No installer found in the latest driver release")),
        _ => Err(anyhow!("Installation was cancelled or failed")),
    }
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
