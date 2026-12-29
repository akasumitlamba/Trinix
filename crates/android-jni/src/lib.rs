//! JNI bridge: the Android app (Java) drives the same Rust core as the
//! desktop. The interface is deliberately narrow: Java polls events and sends
//! raw frames; protocol payloads are JSON / small binary headers it can parse.
//!
//! Event encoding returned by `poll` (first byte = type):
//! 1 peers JSON · 2 nearby JSON · 3 connected id · 4 disconnected id ·
//! 5 frame: `u8 id_len | id | u8 kind | data` · 6 desk JSON ·
//! 7 pair result JSON · 8 need keyframe id

use std::{
    path::PathBuf,
    sync::{mpsc, Mutex, OnceLock},
    time::Duration,
};

use jni::{
    objects::{JByteArray, JClass, JString},
    sys::{jboolean, jbyteArray, jfloat, jint, jlong, jstring, JNI_FALSE, JNI_TRUE},
    JNIEnv,
};
use txu_core::{Caps, Card, DeviceKind, Event, LocalInfo, Node, NodeConfig, Permissions, Role};

struct Core {
    node: Node,
    events: Mutex<mpsc::Receiver<Event>>,
}

static CORE: OnceLock<Core> = OnceLock::new();

fn core() -> Option<&'static Core> {
    CORE.get()
}

fn jstr(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(|s| s.into()).unwrap_or_default()
}

fn out(env: &mut JNIEnv, s: &str) -> jstring {
    env.new_string(s).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

fn bytes(env: &mut JNIEnv, b: &[u8]) -> jbyteArray {
    env.byte_array_from_slice(b).map(|a| a.into_raw()).unwrap_or(std::ptr::null_mut())
}

fn android_caps() -> Caps {
    Caps {
        screen: true,
        control: true,
        kvm_source: false,
        clipboard: true,
        files: true,
        audio_out: vec![txu_core::AudioSource::System, txu_core::AudioSource::Mic],
        audio_play: true,
        virtual_mic: false,
        virtual_display: false,
        display_modes: vec![],
    }
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativeStart(mut env: JNIEnv, _: JClass, dir: JString, name: JString, w: jint, h: jint, density: jfloat) -> jstring {
    #[cfg(target_os = "android")]
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("TrinixUltra"));
    if let Some(c) = core() {
        return out(&mut env, &c.node.id());
    }
    let dir = PathBuf::from(jstr(&mut env, &dir));
    let name = jstr(&mut env, &name);
    let mut cfg = NodeConfig::new(dir, name, DeviceKind::Android);
    cfg.info = LocalInfo { w: w as u32, h: h as u32, density, caps: android_caps() };
    match Node::start(cfg) {
        Ok((node, events)) => {
            let id = node.id();
            let _ = CORE.set(Core { node, events: Mutex::new(events) });
            out(&mut env, &id)
        }
        Err(e) => {
            log::error!("start failed: {e:#}");
            out(&mut env, &format!("error:{e:#}"))
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativePoll(mut env: JNIEnv, _: JClass, timeout_ms: jlong) -> jbyteArray {
    let Some(c) = core() else { return std::ptr::null_mut() };
    let ev = {
        let rx = c.events.lock().unwrap();
        match rx.recv_timeout(Duration::from_millis(timeout_ms.max(0) as u64)) {
            Ok(e) => e,
            Err(_) => return std::ptr::null_mut(),
        }
    };
    let mut v: Vec<u8> = Vec::new();
    match ev {
        Event::Peers(p) => {
            v.push(1);
            v.extend(serde_json::to_vec(&p).unwrap_or_default());
        }
        Event::Nearby(n) => {
            v.push(2);
            v.extend(serde_json::to_vec(&n).unwrap_or_default());
        }
        Event::Connected(id) => {
            v.push(3);
            v.extend(id.as_bytes());
        }
        Event::Disconnected(id) => {
            v.push(4);
            v.extend(id.as_bytes());
        }
        Event::Frame(id, f) => {
            v.reserve(f.data.len() + 70);
            v.push(5);
            v.push(id.len() as u8);
            v.extend(id.as_bytes());
            v.push(f.kind);
            v.extend(&f.data);
        }
        Event::Desk(d) => {
            v.push(6);
            v.extend(serde_json::to_vec(&d).unwrap_or_default());
        }
        Event::PairResult { ok, message, peer } => {
            v.push(7);
            v.extend(serde_json::to_vec(&serde_json::json!({"ok": ok, "message": message, "peer": peer})).unwrap_or_default());
        }
        Event::NeedKeyframe(id) => {
            v.push(8);
            v.extend(id.as_bytes());
        }
    }
    bytes(&mut env, &v)
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativeSend(mut env: JNIEnv, _: JClass, peer: JString, kind: jint, data: JByteArray) -> jboolean {
    let Some(c) = core() else { return JNI_FALSE };
    let peer = jstr(&mut env, &peer);
    let data = env.convert_byte_array(&data).unwrap_or_default();
    if c.node.send(&peer, txu_core::Frame { kind: kind as u8, data }) {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

/// Like nativeSend, but queued behind file chunks already waiting (for file_done).
#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativeSendOrdered(mut env: JNIEnv, _: JClass, peer: JString, kind: jint, data: JByteArray) -> jboolean {
    let Some(c) = core() else { return JNI_FALSE };
    let peer = jstr(&mut env, &peer);
    let data = env.convert_byte_array(&data).unwrap_or_default();
    if c.node.send_ordered(&peer, txu_core::Frame { kind: kind as u8, data }) {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativeId(mut env: JNIEnv, _: JClass) -> jstring {
    let id = core().map(|c| c.node.id()).unwrap_or_default();
    out(&mut env, &id)
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativePeers(mut env: JNIEnv, _: JClass) -> jstring {
    let s = core().map(|c| serde_json::to_string(&c.node.peers()).unwrap_or_default()).unwrap_or_else(|| "[]".into());
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativeDesk(mut env: JNIEnv, _: JClass) -> jstring {
    let s = core().map(|c| serde_json::to_string(&c.node.desk()).unwrap_or_default()).unwrap_or_else(|| "{}".into());
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativeNearby(mut env: JNIEnv, _: JClass) -> jstring {
    let s = core().map(|c| serde_json::to_string(&c.node.nearby()).unwrap_or_default()).unwrap_or_else(|| "[]".into());
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativeOpenPairing(mut env: JNIEnv, _: JClass) -> jstring {
    let code = core().map(|c| c.node.open_pairing()).unwrap_or_default();
    out(&mut env, &code)
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativeClosePairing(_: JNIEnv, _: JClass) {
    if let Some(c) = core() {
        c.node.close_pairing();
    }
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativePair(mut env: JNIEnv, _: JClass, addr: JString, code: JString) {
    let (addr, code) = (jstr(&mut env, &addr), jstr(&mut env, &code));
    if let Some(c) = core() {
        c.node.pair(&addr, &code);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativeForget(mut env: JNIEnv, _: JClass, id: JString) {
    let id = jstr(&mut env, &id);
    if let Some(c) = core() {
        c.node.forget(&id);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativeScan(_: JNIEnv, _: JClass) {
    if let Some(c) = core() {
        c.node.scan();
    }
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativeSetPermissions(mut env: JNIEnv, _: JClass, id: JString, json: JString) {
    let (id, json) = (jstr(&mut env, &id), jstr(&mut env, &json));
    if let (Some(c), Ok(p)) = (core(), serde_json::from_str::<Permissions>(&json)) {
        c.node.set_permissions(&id, p);
    }
}

/// Update one card (position, role, host). JSON: Card.
#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativeSetCard(mut env: JNIEnv, _: JClass, json: JString) {
    let json = jstr(&mut env, &json);
    let (Some(c), Ok(card)) = (core(), serde_json::from_str::<Card>(&json)) else { return };
    c.node.update_desk(|d| match d.card_mut(&card.id) {
        Some(old) if *old != card => {
            *old = card;
            true
        }
        _ => false,
    });
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativeSnap(mut env: JNIEnv, _: JClass, id: JString) {
    let id = jstr(&mut env, &id);
    if let Some(c) = core() {
        c.node.update_desk(|d| {
            let before = d.card(&id).cloned();
            d.snap(&id);
            d.card(&id).cloned() != before
        });
    }
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativeSetRole(mut env: JNIEnv, _: JClass, id: JString, role: JString, host: JString) {
    let (id, role, host) = (jstr(&mut env, &id), jstr(&mut env, &role), jstr(&mut env, &host));
    let role = match role.as_str() {
        "second_screen" => Role::SecondScreen,
        "mirror" => Role::Mirror,
        _ => Role::Own,
    };
    if let Some(c) = core() {
        c.node.update_desk(|d| match d.card_mut(&id) {
            Some(card) if card.role != role || card.host != host => {
                card.role = role;
                card.host = host.clone();
                true
            }
            _ => false,
        });
    }
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativeSetPaused(mut env: JNIEnv, _: JClass, id: JString, paused: jboolean) {
    let id = jstr(&mut env, &id);
    if let Some(c) = core() {
        c.node.set_paused(&id, paused != 0);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativeSetEdge(mut env: JNIEnv, _: JClass, id: JString, on: jboolean) {
    let id = jstr(&mut env, &id);
    if let Some(c) = core() {
        c.node.update_desk(|d| match d.card_mut(&id) {
            Some(card) if card.edge != (on != 0) => {
                card.edge = on != 0;
                true
            }
            _ => false,
        });
    }
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativeSetName(mut env: JNIEnv, _: JClass, name: JString) {
    let name = jstr(&mut env, &name);
    if let Some(c) = core() {
        c.node.set_name(name);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativeSetScreen(_: JNIEnv, _: JClass, w: jint, h: jint, density: jfloat) {
    if let Some(c) = core() {
        c.node.set_local_info(LocalInfo { w: w as u32, h: h as u32, density, caps: android_caps() });
        let me = c.node.id();
        let (cw, ch) = (w as f32 / density.max(0.5), h as f32 / density.max(0.5));
        c.node.update_desk(|d| match d.card_mut(&me) {
            Some(card) if (card.w - cw).abs() > 1.0 || (card.h - ch).abs() > 1.0 => {
                card.w = cw;
                card.h = ch;
                true
            }
            _ => false,
        });
    }
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativeLocalIp(mut env: JNIEnv, _: JClass) -> jstring {
    let ip = txu_core::node::local_ipv4().map(|i| i.to_string()).unwrap_or_default();
    out(&mut env, &ip)
}

#[no_mangle]
pub extern "system" fn Java_com_trinixultra_app_Core_nativeConnected(mut env: JNIEnv, _: JClass, id: JString) -> jboolean {
    let id = jstr(&mut env, &id);
    if core().is_some_and(|c| c.node.is_connected(&id)) {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}
