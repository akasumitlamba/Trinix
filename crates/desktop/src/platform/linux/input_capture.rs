//! Keyboard/mouse sharing source on Wayland: the InputCapture portal places
//! pointer barriers on shared desk edges; when the pointer pushes through one,
//! the compositor hands us the raw input over libei (via `reis`) until we
//! release it.

use std::{collections::HashMap, os::unix::net::UnixStream, sync::mpsc as std_mpsc, time::Duration};

use anyhow::{anyhow, Result};
use ashpd::desktop::input_capture::{Barrier, Capabilities, InputCapture};
use futures_util::StreamExt;
use reis::{ei, event::DeviceCapability, event::EiEvent};
use tokio::sync::mpsc;
use txu_core::Edge;

use crate::kvm::{Bounds, SourceEvent};

enum Cmd {
    Barriers(Vec<(Edge, f32, f32)>),
    Release { x: f64, y: f64 },
    Stop,
}

pub struct EdgeCapture {
    tx: mpsc::UnboundedSender<Cmd>,
}

impl EdgeCapture {
    /// Start the portal session. Events (including the desktop bounds) arrive on `events`.
    pub fn start(events: std_mpsc::Sender<SourceEvent>) -> Result<Self> {
        let (tx, rx) = mpsc::unbounded_channel();
        let (ready_tx, ready_rx) = std_mpsc::sync_channel(1);
        std::thread::Builder::new().name("txu-input-capture".into()).spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
            rt.block_on(async move {
                if let Err(e) = run(rx, events.clone(), &ready_tx).await {
                    log::warn!("input capture: {e:#}");
                    let _ = ready_tx.try_send(Err(format!("{e:#}")));
                    let _ = events.send(SourceEvent::Failed(format!("{e:#}")));
                }
            });
        })?;
        match ready_rx.recv_timeout(Duration::from_secs(120)) {
            Ok(Ok(())) => Ok(Self { tx }),
            Ok(Err(e)) => Err(anyhow!(e)),
            Err(_) => Err(anyhow!("The desktop did not answer the keyboard/mouse sharing request")),
        }
    }
    pub fn set_barriers(&self, spans: Vec<(Edge, f32, f32)>) {
        let _ = self.tx.send(Cmd::Barriers(spans));
    }
    /// Give the pointer back to this desktop at logical position (x, y).
    pub fn release(&self, x: f64, y: f64) {
        let _ = self.tx.send(Cmd::Release { x, y });
    }
}

impl Drop for EdgeCapture {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Stop);
    }
}

async fn run(mut rx: mpsc::UnboundedReceiver<Cmd>, events: std_mpsc::Sender<SourceEvent>, ready: &std_mpsc::SyncSender<Result<(), String>>) -> Result<()> {
    let portal = InputCapture::new().await?;
    let (session, caps) = portal.create_session(None, Capabilities::Keyboard | Capabilities::Pointer).await?;
    if !caps.contains(Capabilities::Pointer) {
        return Err(anyhow!("The desktop refused pointer capture"));
    }
    let fd = portal.connect_to_eis(&session).await?;
    let context = ei::Context::new(UnixStream::from(fd))?;
    let (_conn, mut ei_events) = context.handshake_tokio("Trinix Ultra", ei::handshake::ContextType::Receiver).await.map_err(|e| anyhow!("libei: {e:?}"))?;
    let mut activated = portal.receive_activated().await?;
    let mut deactivated = portal.receive_deactivated().await?;
    let mut disabled = portal.receive_disabled().await?;
    let mut zones_changed = portal.receive_zones_changed().await?;

    let mut bounds = zones(&portal, &session).await?;
    let _ = events.send(SourceEvent::Bounds(bounds.0));
    let _ = ready.send(Ok(()));
    let mut spans: Vec<(Edge, f32, f32)> = vec![];
    let mut ids: HashMap<u32, Edge> = HashMap::new();
    let mut activation: Option<u32> = None;
    let mut enabled = false;

    loop {
        tokio::select! {
            cmd = rx.recv() => match cmd {
                Some(Cmd::Barriers(s)) => {
                    spans = s;
                    ids = apply_barriers(&portal, &session, &bounds, &spans).await?;
                    if !ids.is_empty() && !enabled {
                        portal.enable(&session).await?;
                        enabled = true;
                        log::info!("edge sharing: enabled");
                    }
                }
                Some(Cmd::Release { x, y }) => {
                    portal.release(&session, activation.take(), Some((x, y))).await?;
                }
                Some(Cmd::Stop) | None => break,
            },
            Some(a) = activated.next() => {
                activation = a.activation_id();
                let (cx, cy) = a.cursor_position().map(|(x, y)| (x as f64, y as f64)).unwrap_or((0.0, 0.0));
                let id = match a.barrier_id() {
                    Some(ashpd::desktop::input_capture::ActivatedBarrier::Barrier(id)) => Some(id.get()),
                    _ => None,
                };
                let edge = id.and_then(|i| ids.get(&i).copied()).unwrap_or_else(|| bounds.0.nearest_edge(cx, cy));
                let _ = events.send(SourceEvent::Activated { edge, x: cx, y: cy });
            }
            Some(_) = deactivated.next() => {
                log::info!("edge sharing: deactivated");
                activation = None;
                let _ = events.send(SourceEvent::Deactivated);
            }
            Some(_) = disabled.next() => {
                log::info!("edge sharing: desktop disabled capture, re-arming");
                // Compositor disabled us (e.g. zones changed); re-arm.
                enabled = false;
                bounds = zones(&portal, &session).await?;
                let _ = events.send(SourceEvent::Bounds(bounds.0));
                ids = apply_barriers(&portal, &session, &bounds, &spans).await?;
                if !ids.is_empty() { portal.enable(&session).await?; enabled = true; }
            }
            Some(_) = zones_changed.next() => {
                bounds = zones(&portal, &session).await?;
                let _ = events.send(SourceEvent::Bounds(bounds.0));
                ids = apply_barriers(&portal, &session, &bounds, &spans).await?;
            }
            ev = ei_events.next() => {
                let Some(ev) = ev else { return Err(anyhow!("libei connection closed")) };
                let ev = ev.map_err(|e| anyhow!("libei: {e:?}"))?;
                match ev {
                    EiEvent::DeviceAdded(d) => log::info!("edge sharing: input device {:?} {:?}", d.device.name(), d.device.device_type()),
                    EiEvent::DeviceResumed(_) => log::debug!("edge sharing: device resumed"),
                    EiEvent::SeatAdded(s) => {
                        log::info!("edge sharing: seat {:?}", s.seat.name());
                        s.seat.bind_capabilities(&[DeviceCapability::Pointer, DeviceCapability::PointerAbsolute, DeviceCapability::Keyboard, DeviceCapability::Scroll, DeviceCapability::Button]);
                        let _ = context.flush();
                    }
                    EiEvent::PointerMotion(m) => { let _ = events.send(SourceEvent::Motion { dx: m.dx as f64, dy: m.dy as f64 }); }
                    EiEvent::Button(b) => { let _ = events.send(SourceEvent::Button { code: b.button, pressed: b.state == ei::button::ButtonState::Press }); }
                    EiEvent::ScrollDiscrete(s) => { let _ = events.send(SourceEvent::Scroll { dx: s.discrete_dx as f32 / 120.0, dy: -(s.discrete_dy as f32) / 120.0, discrete: true }); }
                    EiEvent::ScrollDelta(s) => { let _ = events.send(SourceEvent::Scroll { dx: s.dx / 15.0, dy: -s.dy / 15.0, discrete: false }); }
                    EiEvent::KeyboardKey(k) => { let _ = events.send(SourceEvent::Key { code: k.key, pressed: k.state == ei::keyboard::KeyState::Press }); }
                    EiEvent::Disconnected(d) => return Err(anyhow!("libei disconnected: {}", d.explanation)),
                    _ => {}
                }
            }
        }
    }
    let _ = portal.disable(&session).await;
    let _ = session.close().await;
    Ok(())
}

struct Zones(Bounds, u32);

async fn zones(portal: &InputCapture<'_>, session: &ashpd::desktop::Session<'_, InputCapture<'_>>) -> Result<Zones> {
    let z = portal.zones(session).await?.response()?;
    let mut b: Option<Bounds> = None;
    for r in z.regions() {
        let (x, y, w, h) = (r.x_offset() as f64, r.y_offset() as f64, r.width() as f64, r.height() as f64);
        b = Some(match b {
            None => Bounds { x, y, w, h },
            Some(o) => {
                let (x0, y0) = (o.x.min(x), o.y.min(y));
                let (x1, y1) = ((o.x + o.w).max(x + w), (o.y + o.h).max(y + h));
                Bounds { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
            }
        });
    }
    Ok(Zones(b.ok_or_else(|| anyhow!("no screens reported"))?, z.zone_set()))
}

async fn apply_barriers(portal: &InputCapture<'_>, session: &ashpd::desktop::Session<'_, InputCapture<'_>>, zones: &Zones, spans: &[(Edge, f32, f32)]) -> Result<HashMap<u32, Edge>> {
    let b = &zones.0;
    let (x0, y0, x1, y1) = (b.x as i32, b.y as i32, (b.x + b.w) as i32, (b.y + b.h) as i32);
    // KWin only accepts barriers covering a whole zone edge, so use one full
    // barrier per shared edge; pushes outside the neighbour's span are handed
    // straight back by the desk logic.
    let _ = (x0, y0);
    let mut ids = HashMap::new();
    let mut list = vec![];
    let mut edges: Vec<Edge> = vec![];
    for s in spans {
        if !edges.contains(&s.0) {
            edges.push(s.0);
        }
    }
    for (i, edge) in edges.iter().enumerate() {
        let id = i as u32 + 1;
        let (bx, by, bw, bh) = (b.x as i32, b.y as i32, b.w as i32, b.h as i32);
        let pos = match edge {
            Edge::Left => (bx, by, bx, by + bh - 1),
            Edge::Right => (x1, by, x1, by + bh - 1),
            Edge::Top => (bx, by, bx + bw - 1, by),
            Edge::Bottom => (bx, y1, bx + bw - 1, y1),
        };
        if let Some(nz) = std::num::NonZeroU32::new(id) {
            list.push(Barrier::new(nz, pos));
            ids.insert(id, *edge);
        }
    }
    log::info!("edge sharing: zone {:?}, barriers {:?}", zones.0, list.iter().zip(ids.values()).map(|(_, e)| *e).collect::<Vec<_>>());
    let resp = portal.set_pointer_barriers(session, &list, zones.1).await?.response()?;
    for f in resp.failed_barriers() {
        log::warn!("barrier {f:?} rejected by the desktop");
        ids.remove(&f.get());
    }
    Ok(ids)
}
