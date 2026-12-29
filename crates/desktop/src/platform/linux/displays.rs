//! "Second screen only" on KDE Plasma: turn this PC's own screens off while
//! another device is its display, and always bring them back.

use std::{
    io::Read,
    process::{Child, Command, Stdio},
    time::Duration,
};

use anyhow::{anyhow, Context, Result};

/// kscreen-doctor (part of Plasma) can switch outputs off and on.
pub fn can_only_other() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_uppercase().contains("KDE")) && Command::new("kscreen-doctor").arg("--help").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// The portal creates the virtual monitor when the cast starts.
pub fn ensure_extended() -> Result<()> {
    Ok(())
}

/// Settings that switch the real screens off, and the ones that restore them
/// exactly (position and which one is primary).
#[derive(Debug, PartialEq)]
struct Plan {
    off: Vec<String>,
    on: Vec<String>,
    names: Vec<String>,
}

fn outputs() -> Result<serde_json::Value> {
    let out = Command::new("kscreen-doctor").arg("-j").stderr(Stdio::null()).output().context("kscreen-doctor")?;
    serde_json::from_slice(&out.stdout).context("read the display list")
}

fn plan(json: &serde_json::Value) -> Result<Plan> {
    let list = json["outputs"].as_array().ok_or_else(|| anyhow!("no displays listed"))?;
    let enabled = |o: &&serde_json::Value| o["enabled"].as_bool() == Some(true);
    let is_virtual = |o: &serde_json::Value| o["name"].as_str().is_some_and(|n| n.starts_with("Virtual"));
    if !list.iter().filter(enabled).any(is_virtual) {
        return Err(anyhow!("the other device is not a display of this PC yet"));
    }
    let mut p = Plan { off: vec![], on: vec![], names: vec![] };
    for o in list.iter().filter(enabled) {
        let Some(name) = o["name"].as_str() else { continue };
        // KDE moves the remaining screen to 0,0, so its place is restored too.
        if !is_virtual(o) {
            p.off.push(format!("output.{name}.disable"));
            p.on.push(format!("output.{name}.enable"));
            p.names.push(name.to_string());
        }
        if let (Some(x), Some(y)) = (o["pos"]["x"].as_i64(), o["pos"]["y"].as_i64()) {
            p.on.push(format!("output.{name}.position.{x},{y}"));
        }
        if let Some(n) = o["priority"].as_i64().filter(|n| *n > 0) {
            p.on.push(format!("output.{name}.priority.{n}"));
        }
    }
    if p.names.is_empty() {
        return Err(anyhow!("no other screen to switch off"));
    }
    Ok(p)
}

fn apply(args: &[String]) {
    let _ = Command::new("kscreen-doctor").args(args).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

fn all_enabled(names: &[String]) -> bool {
    let Ok(json) = outputs() else { return false };
    names.iter().all(|n| json["outputs"].as_array().is_some_and(|l| l.iter().any(|o| o["name"] == n.as_str() && o["enabled"].as_bool() == Some(true))))
}

fn turn_on(args: &[String]) {
    let names: Vec<String> = args.iter().filter_map(|a| a.strip_prefix("output.")?.strip_suffix(".enable").map(str::to_string)).collect();
    // The other device's monitor may be gone by now, and one unknown output makes
    // kscreen-doctor refuse everything: bring the real screens back on their own first.
    let (real, other): (Vec<String>, Vec<String>) = args.iter().cloned().partition(|a| names.iter().any(|n| a.starts_with(&format!("output.{n}."))));
    for _ in 0..5 {
        apply(&real);
        std::thread::sleep(Duration::from_millis(300));
        if all_enabled(&names) {
            if !other.is_empty() {
                apply(&other);
            }
            return;
        }
    }
    // Something in the full list was refused: getting a picture back matters most.
    apply(&names.iter().map(|n| format!("output.{n}.enable")).collect::<Vec<_>>());
}

/// This PC's screens are off while this exists; dropping it turns them back on.
pub struct ScreensOff {
    on: Vec<String>,
    guard: Option<Child>,
}

pub fn screens_off() -> Result<ScreensOff> {
    use std::os::unix::process::CommandExt;
    let p = plan(&outputs()?)?;
    // The guard turns the screens back on if this app dies: its stdin closes then.
    let guard = Command::new(std::env::current_exe()?).arg("--display-guard").args(&p.on).stdin(Stdio::piped()).stdout(Stdio::null()).process_group(0).spawn().context("start the display guard")?;
    let off = ScreensOff { on: p.on, guard: Some(guard) };
    apply(&p.off);
    Ok(off)
}

impl Drop for ScreensOff {
    fn drop(&mut self) {
        turn_on(&self.on);
        if let Some(mut g) = self.guard.take() {
            let _ = g.kill();
            let _ = g.wait();
        }
    }
}

/// `--display-guard <restore settings>`: wait for the app to go away, then restore.
pub fn guard_main(args: &[String]) {
    // Outlive whatever ends the app (logout, `killall`): restoring is the whole point.
    for s in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        unsafe { libc::signal(s, libc::SIG_IGN) };
    }
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
    turn_on(args);
}

pub fn open_settings() {
    let kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_uppercase().contains("KDE"));
    let (cmd, arg) = if kde { ("systemsettings", "kcm_kscreen") } else { ("gnome-control-center", "display") };
    let _ = Command::new(cmd).arg(arg).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn out(name: &str, enabled: bool, x: i64, priority: i64) -> serde_json::Value {
        json!({"name": name, "enabled": enabled, "connected": true, "pos": {"x": x, "y": 0}, "priority": priority})
    }

    #[test]
    fn only_real_screens_are_switched_off_and_restored_in_place() {
        let p = plan(&json!({"outputs": [out("eDP-1", true, 0, 1), out("HDMI-A-1", false, 0, 0), out("DP-2", true, 1670, 2), out("Virtual-xdp-kde-1", true, 3590, 3)]})).unwrap();
        assert_eq!(p.off, ["output.eDP-1.disable", "output.DP-2.disable"]);
        assert_eq!(p.on, ["output.eDP-1.enable", "output.eDP-1.position.0,0", "output.eDP-1.priority.1", "output.DP-2.enable", "output.DP-2.position.1670,0", "output.DP-2.priority.2", "output.Virtual-xdp-kde-1.position.3590,0", "output.Virtual-xdp-kde-1.priority.3"]);
    }

    #[test]
    fn refuses_when_nothing_would_be_left_on() {
        assert!(plan(&json!({"outputs": [out("eDP-1", true, 0, 1)]})).is_err());
        assert!(plan(&json!({"outputs": [out("eDP-1", true, 0, 1), out("Virtual-1", false, 0, 0)]})).is_err());
    }
}
