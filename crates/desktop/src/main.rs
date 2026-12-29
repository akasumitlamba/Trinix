#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! Trinix Ultra desktop app (Linux and Windows).

mod engine;
mod keys;
mod kvm;
mod platform;
mod ui;
mod video;

use std::path::PathBuf;

use txu_core::{DeviceKind, Node, NodeConfig};

fn data_dir() -> PathBuf {
    if let Some(d) = arg("--data-dir") {
        return PathBuf::from(d);
    }
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("trinix-ultra")
}

fn arg(name: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

/// Start with the computer (minimized), once; the user can remove it in their
/// system's autostart settings. Paired devices then reconnect with no clicks.
fn ensure_autostart(dir: &std::path::Path) {
    let marker = dir.join("autostart-installed");
    if marker.exists() || std::env::var_os("TXU_NO_AUTOSTART").is_some() || arg("--data-dir").is_some() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    #[cfg(target_os = "linux")]
    {
        let Some(cfg) = dirs::config_dir() else { return };
        let auto = cfg.join("autostart");
        let _ = std::fs::create_dir_all(&auto);
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=Trinix Ultra\nExec=\"{}\" --minimized\nIcon=trinix-ultra\nX-GNOME-Autostart-enabled=true\nNoDisplay=false\n",
            exe.display()
        );
        if std::fs::write(auto.join("trinix-ultra.desktop"), entry).is_err() {
            return;
        }
    }
    #[cfg(windows)]
    {
        let value = format!("\"{}\" --minimized", exe.display());
        let _ = std::process::Command::new("reg").args(["add", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "TrinixUltra", "/d", &value, "/f"]).status();
    }
    let _ = std::fs::write(marker, "1");
}

pub fn save_name(name: &str) {
    let _ = std::fs::write(data_dir().join("name"), name);
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "--display-guard") {
        platform::displays::guard_main(&args[2..]);
        return Ok(());
    }
    #[cfg(windows)]
    {
        // Elevated helper runs used by the installer and the in-app install buttons.
        let args: Vec<String> = std::env::args().collect();
        if let Some(i) = args.iter().position(|a| a == "--install-drivers") {
            std::process::exit(platform::drivers::install_drivers(args.get(i + 1).map(String::as_str).unwrap_or("all")));
        }
        if args.iter().any(|a| a == "--uninstall-drivers") {
            std::process::exit(platform::drivers::uninstall_drivers());
        }
    }
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,zbus=warn,tracing=warn")).init();
    let dir = data_dir();
    std::fs::create_dir_all(&dir)?;
    ensure_autostart(&dir);
    #[cfg(target_os = "linux")]
    platform::register_desktop_entry(&[
        (48, include_bytes!("../../../assets/icon-48.png")),
        (96, include_bytes!("../../../assets/icon-96.png")),
        (256, include_bytes!("../../../assets/icon-256.png")),
        (512, include_bytes!("../../../assets/icon-512.png")),
    ]);
    let name = arg("--name").or_else(|| std::fs::read_to_string(dir.join("name")).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())).unwrap_or_else(platform::device_name);
    let mut cfg = NodeConfig::new(dir.clone(), name, DeviceKind::current());
    if let Some(p) = arg("--port").and_then(|p| p.parse().ok()) {
        cfg.port = p;
    }
    if let Some(p) = arg("--discovery-port").and_then(|p| p.parse().ok()) {
        cfg.discovery_port = p;
    }
    cfg.info = ui::local_info(1920, 1080, 1.0);
    let (node, events) = Node::start(cfg)?;
    log::info!("Trinix Ultra {} as {} ({})", env!("CARGO_PKG_VERSION"), node.name(), txu_core::short_id(&node.id()));
    // Hidden helpers for automated testing.
    if std::env::args().any(|a| a == "--debug-open-pairing") {
        let code = node.open_pairing();
        let _ = std::fs::write(dir.join("debug-pair-code"), &code);
        log::info!("pairing code {code}");
    }
    if let (Some(addr), Some(code)) = (arg("--debug-pair"), arg("--debug-code")) {
        node.pair(&addr, &code);
    }
    let engine = engine::Engine::start(node, events, &dir);
    engine.run_debug_script();
    engine.prepare_permissions();
    let closing = engine.clone();
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon-256.png")).ok();
    let mut viewport = eframe::egui::ViewportBuilder::default().with_title("Trinix Ultra").with_app_id("trinix-ultra").with_inner_size([1200.0, 760.0]).with_min_inner_size([820.0, 520.0]);
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    let ran = eframe::run_native("Trinix Ultra", eframe::NativeOptions { viewport, ..Default::default() }, Box::new(move |cc| Ok(Box::new(ui::App::new(cc, engine)))))
        .map_err(|e| anyhow::anyhow!("{e}"));
    closing.shutdown();
    ran?;
    platform::audio::cleanup();
    std::process::exit(0);
}
