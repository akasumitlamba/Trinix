//! Windows display modes (the Win+P choices) for a virtual monitor.

use std::{
    io::Read,
    process::{Child, Command, Stdio},
    time::Duration,
};

use anyhow::{anyhow, Context, Result};
use windows::Win32::Devices::Display::{SetDisplayConfig, SDC_APPLY, SDC_TOPOLOGY_EXTEND, SDC_TOPOLOGY_EXTERNAL, SET_DISPLAY_CONFIG_FLAGS};

use super::capture;

fn topology(t: SET_DISPLAY_CONFIG_FLAGS) -> Result<()> {
    match unsafe { SetDisplayConfig(None, None, t | SDC_APPLY) } {
        0 => Ok(()),
        code => Err(anyhow!("Windows refused the display change (error {code})")),
    }
}

/// Wait for the virtual monitor to be part of the desktop.
fn wait_virtual() -> bool {
    (0..12).any(|_| {
        std::thread::sleep(Duration::from_millis(250));
        capture::has_virtual_display()
    })
}

pub fn can_only_other() -> bool {
    capture::virtual_display_installed()
}

/// Make sure the virtual monitor is on (it may be off or duplicated).
pub fn ensure_extended() -> Result<()> {
    if capture::has_virtual_display() || !capture::virtual_display_installed() {
        return Ok(());
    }
    topology(SDC_TOPOLOGY_EXTEND)?;
    if wait_virtual() {
        Ok(())
    } else {
        Err(anyhow!("Windows did not switch the virtual display on. Choose Extend in Settings > Display"))
    }
}

/// This PC's screen is off while this exists; dropping it turns it back on.
pub struct ScreensOff {
    guard: Option<Child>,
}

pub fn screens_off() -> Result<ScreensOff> {
    if !capture::has_virtual_display() {
        return Err(anyhow!("the other device is not a display of this PC yet"));
    }
    // The guard turns the screen back on if this app dies: its stdin closes then.
    let guard = Command::new(std::env::current_exe()?).arg("--display-guard").stdin(Stdio::piped()).spawn().context("start the display guard")?;
    let off = ScreensOff { guard: Some(guard) };
    topology(SDC_TOPOLOGY_EXTERNAL)?;
    if !wait_virtual() {
        return Err(anyhow!("Windows picked a different screen than the other device"));
    }
    Ok(off)
}

impl Drop for ScreensOff {
    fn drop(&mut self) {
        let _ = topology(SDC_TOPOLOGY_EXTEND);
        if let Some(mut g) = self.guard.take() {
            let _ = g.kill();
            let _ = g.wait();
        }
    }
}

/// `--display-guard`: wait for the app to go away, then restore.
pub fn guard_main(_args: &[String]) {
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
    let _ = topology(SDC_TOPOLOGY_EXTEND);
}

pub fn open_settings() {
    let _ = Command::new("explorer").arg("ms-settings:display").spawn();
}
