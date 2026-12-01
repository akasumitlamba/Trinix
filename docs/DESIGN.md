# Trinix Ultra — Product design (draft for review)

Status: **implemented** (v1.0.0). This document records the design decisions; see TESTING.md for what is verified.

## 1. What the two apps really are

| | Trinix | Velixa |
|---|---|---|
| Core idea | *See* another device's screen (mirror / extend) and optionally control it through that view | *Reach* other devices with one keyboard and mouse by pushing the pointer across a screen edge |
| Mental model | Sessions: "share" ↔ "view" | A **desk**: physical screens laid out side by side |
| Platforms | Rust: Linux, Windows, Android | C# Windows + Java Android |
| Input | Control *inside a viewer window* (absolute coords) | Control *on the device's own screen* (edge crossing, KVM) |
| Extras | Wayland virtual monitor (tablet as 2nd screen) | Clipboard, file drop, mic/speaker routing, saved desks, edge glow |
| Trust | Private links + pinned TLS, nearby code confirm | Coordinator PC, 4-digit SRP code / QR, stored per-device creds |
| Topology | Point-to-point sessions | Star — coordinator must stay awake |
| Weak spots | No audio/clipboard/files; GStreamer system deps; link copy-paste UX | Windows-only desktop; coordinator single point of failure; no screen viewing |

They overlap in four places. A proper merge has to resolve these into one concept each, not keep two parallel versions:

1. **Pairing and trust.** Two different systems for the same job.
2. **Input.** "Control through a viewer window" and "control across an edge" both mean *my keyboard and mouse drive that device*.
3. **Screens.** Trinix's "extend" and Velixa's "desk layout" both describe where a screen sits relative to mine.
4. **Device list UI.** Trinix has share/view pages and Velixa has a desk canvas.

## 2. The merged concept: one Desk, one Focus

Trinix Ultra organizes everything around two ideas.

**The Desk.** Every paired device is a card on one canvas, arranged the way they physically sit. This keeps Velixa's desk and replaces Trinix's separate share/view pages. The desk is a shared document that is synced to every member, with no coordinator. Any desktop can act as the keyboard/mouse source, and the desk keeps working when any one device is asleep. This removes Velixa's biggest limitation.

**Focus.** At any moment, exactly one device is the one *you are working on*: the device receiving your keyboard and mouse. Focus moves in three ways, and all three use the same input pipeline:

| How focus moves | Came from | Target sees |
|---|---|---|
| Push the pointer across a desk edge | Velixa | its own screen (real cursor / Android overlay cursor) |
| Click into a viewer window of that device | Trinix | its screen streamed into your window |
| Touch on the tablet viewing your PC | Trinix | your PC screen on the tablet, touches injected into the PC |

Other features **follow focus** instead of being separate on/off silos:

- **Clipboard** syncs when focus changes, the way Synergy does. You copy on the PC, cross to the tablet and paste. This avoids constant background clipboard polling, which Android forbids anyway.
- **File drop** goes to the focused device, or to whichever card you drop onto.
- **Audio follows focus** is optional (off by default). When it's on, you hear the device you're working on.
- The **edge glow** (Velixa) and a **focus chip** in the status bar always show where your input is going. **Ctrl+Alt+Backspace** brings focus home (Velixa's shortcut).

## 3. Each device card has one *role* at a time

This is the core of resolving the "extend vs KVM vs mirror" overlap. A device beside your PC can be used in mutually exclusive ways, so the card has a role switch instead of three unrelated buttons:

| Role | What happens | Input | Merge of |
|---|---|---|---|
| **Own device** (default) | It runs its own OS and apps. Your pointer crosses the edge into it. | KVM (edge) | Velixa desk |
| **Second screen** | It becomes an extra monitor of a PC: a virtual output is streamed to it. The OS handles the edge itself, because the screen is now part of the PC desktop. Touch on it controls the PC. | native (it's your desktop) + touch | Trinix extend |
| **Mirror** | It shows a copy of a PC screen, for presenting or as a couch remote | touch → PC | Trinix view |

Separately from the role, any card can be **opened in a window** on another device. That's a Trinix view, with control inside the window and the device's audio playing alongside. This is a temporary action, not a role, because it doesn't change where the device sits.

Rules that fall out of this:
- Second screen and Own device are exclusive. You can't both extend onto the tablet and KVM into it.
- A device accepts input from **one source at a time**. If another source takes it, the first gets a notice ("Laptop took control").
- While the pointer is inside a viewer window, edge crossing is suspended (the window *is* the portal). Leaving the window returns focus.

## 4. Quick modes: presets that combine features

Users think in situations, not feature toggles. Each mode is a preset over the same building blocks, and you can still adjust everything per card.

| Mode (shown on the card and on the tablet's home) | Role | Turns on |
|---|---|---|
| **Side by side** | Own device | edge KVM + clipboard on focus + file drop |
| **Second screen** | Second screen | virtual monitor + touch control |
| **Remote view** | (window) | view + control + device audio here |
| **Cast my screen** | Mirror (reverse) | stream this screen + its audio to the other device |
| **Wireless mic** | – | this device's mic becomes the other's system microphone |
| **Speaker** | – | the other device plays this device's sound |

## 5. Audio, unified

Velixa's mic/speaker routing and Trinix's screen sharing are merged into one **audio route** model: `source device:{system|mic} → destination device:{speakers|virtual mic}`.

- Viewing or casting a screen automatically creates the matching system-audio route. You can turn that off.
- The routing graph rejects cycles (Velixa already did this). The source's local speakers are muted while its sound plays elsewhere, then restored.
- Virtual mic: on Linux, a PipeWire virtual source is created automatically with no driver. On Windows, VB-CABLE is used if installed (Velixa's approach). Android exposes its mic but can't receive one; that's an OS limitation.

## 6. One trust model

- One identity per device: a self-signed certificate. Its fingerprint is the device ID.
- **Pairing** uses a 6-digit code or QR code with a PAKE (SPAKE2), bound to both certificates. That's Velixa's SRP idea, made symmetric. Trinix's copy-paste private links are dropped: the QR code covers the same need with better UX.
- After pairing, devices reconnect automatically over mutually pinned TLS 1.3. Any device can pair with any other, with no coordinator.
- **Per-device permissions** (merging Trinix's per-share consent with Velixa's always-on desk):
  - Control me: *Always* (desk members) / *Ask* / *Never*
  - View my screen: *Ask* (default) / *Always*. The host always shows a sharing indicator.
  - Clipboard, files, audio: on/off per device.
- Discovery: UDP broadcast plus manual IP / QR as fallback (Velixa's approach). It works on Android without mDNS quirks.

## 7. One technology stack

- **One Rust core everywhere.** Identity, pairing, encrypted multiplexed connection, discovery, desk sync and the wire protocol all live in one Rust crate, used by desktop directly and by Android through a thin JNI bridge. This kills Velixa's duplicated C#/Java protocol code.
- **One connection per device pair**, multiplexed with priorities: control/input first, audio next, then video (dropped to the next keyframe when congested), then file chunks (backpressure).
- **Desktop app (Linux + Windows):** a single Rust/egui app. Velixa's Windows-only features (clipboard, files, audio, KVM) get ported to Rust, so **Linux gets them too**.
  - Linux (Wayland/KDE): ScreenCast + RemoteDesktop portals with a remembered permission token, InputCapture portal for edge sharing, PipeWire for audio. X11 fallback.
  - Windows: DXGI capture, SendInput, low-level hooks, WASAPI.
- **Video codec:** OpenH264 compiled into the desktop app, so there are no GStreamer system dependencies (a Trinix pain point). Android uses hardware MediaCodec. Hardware encoders on desktop come later.
- **Android app:** native Java UI on top of the Rust core.
  - Velixa's accessibility cursor overlay and gesture injection (KVM target)
  - Trinix's MediaProjection share and MediaCodec viewer
  - Mic and system-audio capture
  - QR scanner
  - Share-sheet "Send to device"

## 8. What gets dropped or deferred

| Item | Decision |
|---|---|
| Velixa coordinator PC | **Dropped**: replaced by peer-to-peer desk sync |
| Trinix private links | **Dropped**: replaced by pairing + QR |
| Trinix GStreamer, website, bench | **Dropped** |
| Velixa auto-updater (GitHub releases) | Later, once releases exist |
| Velixa saved desks (12 layouts) | Later (one desk first) |
| Windows precision-touchpad gesture forwarding | Later (Windows phase) |
| Drag a file *across* an edge | Later; first version: drop on card / share sheet |
| Hardware video encoding on desktop | Later |

## 9. Known platform limits (honest list)

- Android can't receive keyboard focus for typing without an IME on Android ≤12 (Velixa's keyboard is kept). Android 13+ accessibility can commit text.
- Android can't read the clipboard in the background, so clipboard from the tablet syncs when the app or its keyboard is in front.
- KDE asks once for screen/control permission; after that the restore token makes it silent.
- Windows secure desktop / UAC prompts can't be controlled by a non-elevated app.

## 10. Build order (each step is usable on its own)

1. Core: identity, pairing, connection, discovery, desk sync.
2. Desktop (Linux) + Android shell: desk canvas, pairing, device cards, permissions.
3. **Side by side**: edge KVM PC → tablet, clipboard on focus, file drop.
4. **Remote view / Cast**: screen + audio + control both directions.
5. **Second screen**: KDE virtual monitor → tablet.
6. Audio routes: speaker / wireless mic / virtual mic.
7. Windows platform layer (cross-compiled here, tested when you're on Windows).
8. Packaging (.deb, Windows installer, signed APK), then GitHub when you say so.
