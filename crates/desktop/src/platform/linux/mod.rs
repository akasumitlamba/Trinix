pub mod audio;
pub mod displays;
pub mod input_capture;
pub mod pipewire;
pub mod portal;

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::Result;
pub use input_capture::EdgeCapture;
use txu_core::InputEvent;

pub use pipewire::RawFrame;

/// Lazily opened, persisted desktop session shared by screen sharing,
/// remote control and keyboard/mouse sharing targets. Closed after idling.
pub struct Desktop {
    token: PathBuf,
    session: Mutex<Option<(portal::PortalSession, Instant)>>,
    opening: std::sync::atomic::AtomicBool,
}

impl Desktop {
    pub fn new(data_dir: &std::path::Path) -> Arc<Self> {
        let d = Arc::new(Self { token: data_dir.join("portal-restore-token"), session: Mutex::new(None), opening: Default::default() });
        let weak = Arc::downgrade(&d);
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(15));
            let Some(d) = weak.upgrade() else { break };
            let mut s = d.session.lock().unwrap();
            if let Some((sess, used)) = s.as_ref() {
                if !sess.alive() || used.elapsed() > Duration::from_secs(300) {
                    sess.close();
                    *s = None;
                }
            }
        });
        d
    }

    /// Session for mirroring/control. Opens it (may show the system dialog the first time).
    pub fn session(&self) -> Result<portal::PortalSession> {
        let mut s = self.session.lock().unwrap();
        if let Some((sess, used)) = s.as_mut() {
            if sess.alive() {
                *used = Instant::now();
                return Ok(sess.clone());
            }
        }
        let sess = portal::PortalSession::open(false, Some(self.token.clone()))?;
        *s = Some((sess.clone(), Instant::now()));
        Ok(sess)
    }

    /// Inject input if a session is (or can be) open.
    pub fn inject(&self, ev: InputEvent) -> Result<()> {
        self.session()?.input(ev);
        Ok(())
    }

    /// Inject without blocking: if no session is open yet, open one in the
    /// background (first time shows the system dialog) and drop this event.
    pub fn inject_nonblocking(self: &Arc<Self>, ev: InputEvent) {
        use std::sync::atomic::Ordering;
        {
            let mut s = self.session.lock().unwrap();
            if let Some((sess, used)) = s.as_mut() {
                if sess.alive() {
                    *used = Instant::now();
                    sess.input(ev);
                    return;
                }
            }
        }
        if !self.opening.swap(true, Ordering::AcqRel) {
            let me = self.clone();
            std::thread::spawn(move || {
                if let Err(e) = me.session() {
                    log::warn!("control session: {e:#}");
                }
                me.opening.store(false, Ordering::Release);
            });
        }
    }

    /// True until the desktop has granted (and remembered) screen/control permission once.
    pub fn needs_first_permission(&self) -> bool {
        std::fs::read_to_string(&self.token).map(|t| t.trim().is_empty()).unwrap_or(true)
    }

    pub fn touch(&self) {
        if let Some((_, used)) = self.session.lock().unwrap().as_mut() {
            *used = Instant::now();
        }
    }
}

/// Screen source for a hosting session.
pub struct ScreenSource {
    capture: pipewire::Capture,
    session: portal::PortalSession,
    /// The extend session is owned (closed on drop); the mirror one is shared.
    owned: bool,
}

impl ScreenSource {
    pub fn mirror(desktop: &Desktop) -> Result<Self> {
        let session = desktop.session()?;
        Ok(Self { capture: session.capture()?, session, owned: false })
    }
    pub fn extend() -> Result<Self> {
        let session = portal::PortalSession::open(true, None)?;
        Ok(Self { capture: session.capture()?, session, owned: true })
    }
    pub fn next(&self, timeout: Duration) -> Result<Option<RawFrame>> {
        self.capture.next(timeout)
    }
    /// Input for the shown screen (absolute coordinates map onto it).
    pub fn inject(&self, ev: InputEvent) {
        self.session.input(ev);
    }
}

impl Drop for ScreenSource {
    fn drop(&mut self) {
        if self.owned {
            self.session.close();
        }
    }
}

pub fn install_virtual_display() -> Result<()> {
    Ok(())
}

/// Command-line tools the audio features use (normally installed with PipeWire).
pub fn missing_dependencies() -> Vec<String> {
    let have = |c: &str| std::process::Command::new("sh").args(["-c", &format!("command -v {c}")]).stdout(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
    let mut m = vec![];
    if !have("pw-record") || !have("pw-play") {
        m.push("pipewire-bin".to_string());
    }
    if !have("pactl") {
        m.push("pulseaudio-utils".to_string());
    }
    m
}

/// One click: install the missing packages with the system's admin prompt.
pub fn install_dependencies() -> Result<()> {
    let pkgs = missing_dependencies();
    if pkgs.is_empty() {
        return Ok(());
    }
    let (mgr, args): (&str, Vec<&str>) = if std::path::Path::new("/usr/bin/apt-get").exists() {
        ("apt-get", vec!["install", "-y"])
    } else if std::path::Path::new("/usr/bin/dnf").exists() {
        ("dnf", vec!["install", "-y"])
    } else if std::path::Path::new("/usr/bin/pacman").exists() {
        ("pacman", vec!["-S", "--noconfirm"])
    } else {
        return Err(anyhow::anyhow!("Install these packages with your package manager: {}", pkgs.join(" ")));
    };
    // Package names on Fedora/Arch: pipewire-utils / pipewire + libpulse.
    let names: Vec<String> = pkgs
        .iter()
        .map(|p| match (mgr, p.as_str()) {
            ("dnf", "pipewire-bin") => "pipewire-utils".into(),
            ("dnf", "pulseaudio-utils") => "pulseaudio-utils".into(),
            ("pacman", "pipewire-bin") => "pipewire".into(),
            ("pacman", "pulseaudio-utils") => "libpulse".into(),
            _ => p.clone(),
        })
        .collect();
    let status = std::process::Command::new("pkexec").arg(mgr).args(&args).args(&names).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(anyhow::anyhow!("Installation was cancelled"))
    }
}

/// Register a desktop entry + icon for this app (when not installed from a package),
/// so the taskbar shows the Trinix Ultra icon instead of a generic one.
pub fn register_desktop_entry(icons: &[(u32, &[u8])]) {
    if std::path::Path::new("/usr/share/applications/trinix-ultra.desktop").exists() {
        return;
    }
    let (Some(data), Ok(exe)) = (dirs::data_dir(), std::env::current_exe()) else { return };
    for (size, png) in icons {
        let dir = data.join(format!("icons/hicolor/{size}x{size}/apps"));
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("trinix-ultra.png"), png);
    }
    let apps = data.join("applications");
    let _ = std::fs::create_dir_all(&apps);
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Trinix Ultra\nComment=Share screens, keyboard, mouse, clipboard, files and sound\nExec=\"{}\"\nIcon=trinix-ultra\nTerminal=false\nCategories=Network;RemoteAccess;Utility;\nStartupWMClass=trinix-ultra\n",
        exe.display()
    );
    let path = apps.join("trinix-ultra.desktop");
    if std::fs::read_to_string(&path).ok().as_deref() != Some(entry.as_str()) {
        let _ = std::fs::write(&path, entry);
        let _ = std::process::Command::new("update-desktop-database").arg(&apps).status();
    }
}

/// KDE/GNOME create virtual monitors through the screen-cast portal.
pub fn has_virtual_display() -> bool {
    true
}

pub fn device_name() -> String {
    hostname::get().ok().and_then(|h| h.into_string().ok()).unwrap_or_else(|| "Linux PC".into())
}
