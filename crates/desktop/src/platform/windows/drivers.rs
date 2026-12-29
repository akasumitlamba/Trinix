//! Driver setup done by Trinix Ultra itself (no third-party apps):
//! - Virtual display: the pinned, signed MttVDD driver (Virtual Display Driver
//!   project, MIT) bundled in `VirtualDisplay\`. Installed like `devcon install`:
//!   create the root device `Root\MttVDD` and bind the driver. Windows verifies
//!   the driver signature.
//! - Virtual microphone: the bundled VB-CABLE setup, run silently.
//! These run in an elevated copy of the app (`--install-drivers`), so the user
//! sees a single Windows admin prompt.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use windows::{
    core::{GUID, PCWSTR},
    Win32::{
        Devices::DeviceAndDriverInstallation::*,
        Foundation::{BOOL, HWND},
    },
};

const HWID: &str = "Root\\MttVDD";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn app_dir() -> Result<PathBuf> {
    Ok(std::env::current_exe()?.parent().ok_or_else(|| anyhow!("app folder"))?.to_path_buf())
}

/// Run this app elevated with `args` and wait (one Windows admin prompt).
pub fn run_elevated(args: &str) -> Result<()> {
    let exe = std::env::current_exe()?;
    let script = format!("$p = Start-Process -Verb RunAs -Wait -PassThru -FilePath '{}' -ArgumentList '{}'; exit $p.ExitCode", exe.display(), args);
    let status = std::process::Command::new("powershell").args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script]).status()?;
    match status.code() {
        Some(0) => Ok(()),
        Some(3) => Err(anyhow!("Windows needs a restart to finish installing the driver")),
        _ => Err(anyhow!("Installation was cancelled or failed")),
    }
}

/// Entry point of the elevated helper: `--install-drivers [all|display|mic]`.
pub fn install_drivers(which: &str) -> i32 {
    let dir = match app_dir() {
        Ok(d) => d,
        Err(_) => return 1,
    };
    let mut code = 0;
    if which == "all" || which == "display" {
        if !super::capture::virtual_display_installed() {
            match install_virtual_display_driver(&dir.join("VirtualDisplay")) {
                Ok(true) => code = 3,
                Ok(false) => {}
                Err(e) => {
                    log::warn!("virtual display: {e:#}");
                    code = 1;
                }
            }
        }
    }
    if which == "all" || which == "mic" {
        if !super::audio::virtual_mic_ready() {
            let setup = dir.join("VB-CABLE").join("VBCABLE_Setup_x64.exe");
            if setup.exists() {
                let _ = std::process::Command::new(setup).args(["-i", "-h"]).status();
            } else {
                code = 1;
            }
        }
    }
    code
}

/// Like `devcon install MttVDD.inf Root\MttVDD`. Returns whether a reboot is needed.
fn install_virtual_display_driver(dir: &Path) -> Result<bool> {
    let inf = dir.join("MttVDD.inf");
    if !inf.exists() {
        return Err(anyhow!("driver files missing in {}", dir.display()));
    }
    // The driver reads its monitor list (count, resolutions) from here.
    let settings_dir = Path::new("C:\\VirtualDisplayDriver");
    let _ = std::fs::create_dir_all(settings_dir);
    if !settings_dir.join("vdd_settings.xml").exists() {
        let _ = std::fs::copy(dir.join("vdd_settings.xml"), settings_dir.join("vdd_settings.xml"));
    }
    let inf_w = wide(&inf.display().to_string());
    unsafe {
        let mut guid = GUID::zeroed();
        let mut class = [0u16; 64];
        SetupDiGetINFClassW(PCWSTR(inf_w.as_ptr()), &mut guid, &mut class, None).context("read driver INF")?;
        let set = SetupDiCreateDeviceInfoList(Some(&guid), HWND::default()).context("device list")?;
        let result = (|| -> Result<bool> {
            let mut data = SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            SetupDiCreateDeviceInfoW(set, PCWSTR(class.as_ptr()), &guid, PCWSTR::null(), HWND::default(), DICD_GENERATE_ID, Some(&mut data)).context("create device")?;
            // REG_MULTI_SZ: "Root\MttVDD\0\0" as UTF-16 bytes.
            let mut ids: Vec<u16> = HWID.encode_utf16().collect();
            ids.extend([0, 0]);
            let bytes = std::slice::from_raw_parts(ids.as_ptr() as *const u8, ids.len() * 2);
            SetupDiSetDeviceRegistryPropertyW(set, &mut data, SPDRP_HARDWAREID, Some(bytes)).context("set hardware id")?;
            SetupDiCallClassInstaller(DIF_REGISTERDEVICE, set, Some(&data)).context("register device")?;
            let hw = wide(HWID);
            let mut reboot = BOOL(0);
            UpdateDriverForPlugAndPlayDevicesW(HWND::default(), PCWSTR(hw.as_ptr()), PCWSTR(inf_w.as_ptr()), INSTALLFLAG_FORCE, Some(&mut reboot)).context("install driver (Windows checks its signature)")?;
            Ok(reboot.as_bool())
        })();
        let _ = SetupDiDestroyDeviceInfoList(set);
        result
    }
}

/// Elevated helper for the uninstaller: remove the virtual display devices we added.
pub fn uninstall_drivers() -> i32 {
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(None, PCWSTR::null(), HWND::default(), DIGCF_ALLCLASSES) else { return 1 };
        let mut i = 0;
        loop {
            let mut data = SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInfo(set, i, &mut data).is_err() {
                break;
            }
            i += 1;
            let mut buf = [0u8; 512];
            if SetupDiGetDeviceRegistryPropertyW(set, &data, SPDRP_HARDWAREID, None, Some(&mut buf), None).is_ok() {
                let w: Vec<u16> = buf.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                let s = String::from_utf16_lossy(&w);
                if s.split('\0').any(|id| id.eq_ignore_ascii_case(HWID)) {
                    let _ = SetupDiCallClassInstaller(DIF_REMOVE, set, Some(&data));
                }
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    0
}
