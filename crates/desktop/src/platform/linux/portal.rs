//! One xdg-desktop-portal RemoteDesktop+ScreenCast session per purpose.
//!
//! The *desktop* session (mirror a monitor + inject input) is persisted with a
//! restore token, so KDE asks once and later sessions start silently. The
//! *extend* session asks the compositor for a new virtual monitor (Second
//! screen role) and cannot be persisted.

use std::{
    os::fd::OwnedFd,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc as std_mpsc, Arc,
    },
    time::Duration,
};

use anyhow::{anyhow, Result};
use ashpd::desktop::{
    remote_desktop::{Axis, DeviceType, KeyState, RemoteDesktop},
    screencast::{CursorMode, Screencast, SourceType},
    PersistMode,
};
use futures_util::StreamExt;
use tokio::sync::{mpsc, oneshot};
use txu_core::{InputEvent, MouseButton, TouchPhase};

use super::pipewire;
use crate::keys;

enum Cmd {
    Input(InputEvent),
    OpenPipeWire(oneshot::Sender<Result<OwnedFd>>),
    Close,
}

/// A live portal session. Clone to share; the session closes when [`close`] is
/// called or the user revokes it from the desktop.
#[derive(Clone)]
pub struct PortalSession {
    tx: mpsc::UnboundedSender<Cmd>,
    alive: Arc<AtomicBool>,
    pub node: u32,
    pub size: (i32, i32),
}

impl PortalSession {
    /// Blocks until the user answers the portal dialog (or a saved permission
    /// is restored). `extend` asks for a new virtual monitor.
    pub fn open(extend: bool, token_file: Option<PathBuf>) -> Result<Self> {
        let (ready_tx, ready_rx) = std_mpsc::sync_channel(1);
        let (tx, rx) = mpsc::unbounded_channel();
        let alive = Arc::new(AtomicBool::new(false));
        let alive2 = alive.clone();
        std::thread::Builder::new().name("txu-portal".into()).spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = ready_tx.send(Err(anyhow!(e)));
                    return;
                }
            };
            rt.block_on(async move {
                if let Err(e) = run(extend, token_file, rx, &ready_tx, &alive2).await {
                    log::warn!("portal session ended: {e:#}");
                    let _ = ready_tx.try_send(Err(e));
                }
                alive2.store(false, Ordering::Release);
            });
        })?;
        let (node, size) = ready_rx.recv_timeout(Duration::from_secs(120)).map_err(|_| anyhow!("The desktop did not answer the screen-sharing request"))??;
        Ok(Self { tx, alive, node, size })
    }

    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    pub fn input(&self, ev: InputEvent) {
        let _ = self.tx.send(Cmd::Input(ev));
    }

    /// Start receiving frames from this session's stream.
    pub fn capture(&self) -> Result<pipewire::Capture> {
        let (tx, rx) = oneshot::channel();
        self.tx.send(Cmd::OpenPipeWire(tx)).map_err(|_| anyhow!("screen session closed"))?;
        let fd = rx.blocking_recv().map_err(|_| anyhow!("screen session closed"))??;
        pipewire::Capture::start(fd, self.node)
    }

    pub fn close(&self) {
        let _ = self.tx.send(Cmd::Close);
    }
}

type Ready = std_mpsc::SyncSender<Result<(u32, (i32, i32))>>;

async fn run(extend: bool, token_file: Option<PathBuf>, mut rx: mpsc::UnboundedReceiver<Cmd>, ready: &Ready, alive: &AtomicBool) -> Result<()> {
    let remote = RemoteDesktop::new().await?;
    let cast = Screencast::new().await?;
    let session = remote.create_session().await?;
    let result = async {
        let closed = session.receive_closed().await?;
        let mut closed = std::pin::pin!(closed);
        let source = if extend { SourceType::Virtual } else { SourceType::Monitor };
        if !cast.available_source_types().await?.contains(source) {
            return Err(anyhow!(if extend { "This desktop cannot create a virtual monitor (needs KDE Plasma 6 or GNOME 46+ on Wayland)" } else { "This desktop does not support monitor sharing" }));
        }
        let modes = cast.available_cursor_modes().await?;
        let cursor = if modes.contains(CursorMode::Embedded) { CursorMode::Embedded } else { CursorMode::Hidden };
        cast.select_sources(&session, cursor, source.into(), false, None, PersistMode::DoNot).await?.response()?;
        let token = token_file.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).filter(|t| !t.trim().is_empty());
        let persist = if extend { PersistMode::DoNot } else { PersistMode::ExplicitlyRevoked };
        remote.select_devices(&session, DeviceType::Keyboard | DeviceType::Pointer | DeviceType::Touchscreen, token.as_deref().map(str::trim), persist).await?.response()?;
        let response = remote.start(&session, None).await?.response()?;
        if let (Some(path), Some(t)) = (&token_file, response.restore_token()) {
            let _ = std::fs::write(path, t);
        }
        let stream = response.streams().and_then(|s| s.first()).ok_or_else(|| anyhow!("The desktop returned no screen"))?;
        let node = stream.pipe_wire_node_id();
        let size = stream.size().unwrap_or((1920, 1080));
        alive.store(true, Ordering::Release);
        let _ = ready.send(Ok((node, size)));
        let mut inj = Injector { touch: response.devices().contains(DeviceType::Touchscreen), ..Default::default() };
        log::info!("control session ready (native touch: {})", inj.touch);
        loop {
            tokio::select! {
                cmd = rx.recv() => match cmd {
                    Some(Cmd::Input(ev)) => {
                        let r = tokio::time::timeout(Duration::from_secs(1), inj.apply(&remote, &session, node, size, ev)).await;
                        if let Ok(Err(e)) = r { log::debug!("inject: {e}"); }
                    }
                    Some(Cmd::OpenPipeWire(reply)) => {
                        let _ = reply.send(cast.open_pipe_wire_remote(&session).await.map_err(|e| anyhow!(e)));
                    }
                    Some(Cmd::Close) | None => break,
                },
                _ = closed.next() => return Err(anyhow!("The screen/control permission was stopped from the desktop")),
            }
        }
        let _ = inj.release_all(&remote, &session).await;
        Ok(())
    }
    .await;
    let _ = session.close().await;
    result
}

#[derive(Default)]
struct Injector {
    keys: std::collections::BTreeSet<i32>,
    buttons: std::collections::BTreeSet<i32>,
    /// The desktop granted a virtual touchscreen: send real multi-touch.
    touch: bool,
    /// Fingers down (fallback emulation): id -> last y.
    fingers: std::collections::BTreeMap<u32, f32>,
}

type Sess<'a> = ashpd::desktop::Session<'a, RemoteDesktop<'a>>;

impl Injector {
    async fn release_all(&mut self, r: &RemoteDesktop<'_>, s: &Sess<'_>) -> ashpd::Result<()> {
        for k in std::mem::take(&mut self.keys) {
            r.notify_keyboard_keycode(s, k, KeyState::Released).await?;
        }
        for b in std::mem::take(&mut self.buttons) {
            r.notify_pointer_button(s, b, KeyState::Released).await?;
        }
        Ok(())
    }
    async fn apply(&mut self, r: &RemoteDesktop<'_>, s: &Sess<'_>, node: u32, size: (i32, i32), ev: InputEvent) -> ashpd::Result<()> {
        let abs = |x: f32, y: f32| ((x.clamp(0.0, 1.0) as f64) * (size.0 - 1) as f64, (y.clamp(0.0, 1.0) as f64) * (size.1 - 1) as f64);
        match ev {
            InputEvent::Abs { x, y } => {
                let (x, y) = abs(x, y);
                r.notify_pointer_motion_absolute(s, node, x, y).await?
            }
            InputEvent::Rel { dx, dy } => r.notify_pointer_motion(s, dx as f64, dy as f64).await?,
            InputEvent::Button { b, d } => {
                let code = match b {
                    MouseButton::Left => 0x110,
                    MouseButton::Right => 0x111,
                    MouseButton::Middle => 0x112,
                    MouseButton::Back => 0x113,
                    MouseButton::Forward => 0x114,
                };
                if d {
                    self.buttons.insert(code);
                } else {
                    self.buttons.remove(&code);
                }
                r.notify_pointer_button(s, code, if d { KeyState::Pressed } else { KeyState::Released }).await?
            }
            InputEvent::Wheel { dx, dy } => {
                if dy.abs() >= 0.5 {
                    r.notify_pointer_axis_discrete(s, Axis::Vertical, -dy.round() as i32).await?;
                } else if dy != 0.0 {
                    r.notify_pointer_axis(s, 0.0, -dy as f64 * 15.0, true).await?;
                }
                if dx.abs() >= 0.5 {
                    r.notify_pointer_axis_discrete(s, Axis::Horizontal, dx.round() as i32).await?;
                } else if dx != 0.0 {
                    r.notify_pointer_axis(s, dx as f64 * 15.0, 0.0, true).await?;
                }
            }
            InputEvent::Key { c, d } => {
                let c = c as i32;
                if d {
                    self.keys.insert(c);
                } else {
                    self.keys.remove(&c);
                }
                r.notify_keyboard_keycode(s, c, if d { KeyState::Pressed } else { KeyState::Released }).await?
            }
            InputEvent::Text { s: text } => {
                for ch in text.chars() {
                    let sym = keys::keysym_for_char(ch);
                    r.notify_keyboard_keysym(s, sym, KeyState::Pressed).await?;
                    r.notify_keyboard_keysym(s, sym, KeyState::Released).await?;
                }
            }
            InputEvent::Touch { id, ph, x, y } => {
                let (px, py) = abs(x, y);
                if self.touch {
                    // Native touch: the desktop handles taps, long-press, scrolling and pinch itself.
                    let slot = id.min(9);
                    match ph {
                        TouchPhase::Down => r.notify_touch_down(s, node, slot, px, py).await?,
                        TouchPhase::Move => r.notify_touch_motion(s, node, slot, px, py).await?,
                        TouchPhase::Up | TouchPhase::Cancel => r.notify_touch_up(s, slot).await?,
                    }
                    return Ok(());
                }
                // Fallback: one finger = left-button pointer, two fingers = scroll.
                match ph {
                    TouchPhase::Down => {
                        self.fingers.insert(id, y);
                        if self.fingers.len() == 1 {
                            r.notify_pointer_motion_absolute(s, node, px, py).await?;
                            self.buttons.insert(0x110);
                            r.notify_pointer_button(s, 0x110, KeyState::Pressed).await?;
                        } else if self.buttons.remove(&0x110) {
                            r.notify_pointer_button(s, 0x110, KeyState::Released).await?;
                        }
                    }
                    TouchPhase::Move => {
                        if self.fingers.len() == 1 {
                            r.notify_pointer_motion_absolute(s, node, px, py).await?;
                        } else if let Some(last) = self.fingers.get(&id).copied() {
                            let dy = (y - last) * size.1 as f32;
                            if dy.abs() >= 1.0 {
                                r.notify_pointer_axis(s, 0.0, -dy as f64, true).await?;
                                self.fingers.insert(id, y);
                            }
                        }
                    }
                    TouchPhase::Up | TouchPhase::Cancel => {
                        self.fingers.remove(&id);
                        if self.buttons.remove(&0x110) {
                            r.notify_pointer_motion_absolute(s, node, px, py).await?;
                            r.notify_pointer_button(s, 0x110, KeyState::Released).await?;
                        }
                    }
                }
            }
            InputEvent::Action { .. } => {}
            InputEvent::ReleaseAll => self.release_all(r, s).await?,
        }
        Ok(())
    }
}
