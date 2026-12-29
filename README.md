# Trinix Ultra

**One desk for your PCs, tablets and phones.** Share screens, one keyboard and mouse, the clipboard, files, sound and microphones between Linux, Windows and Android over your local network. No account, no cloud, encrypted end to end.

Trinix Ultra merges **Trinix** (screen sharing) and **Velixa** (keyboard/mouse, clipboard, files and audio sharing) into one app built around two ideas:

- **The Desk.** Every paired device is a screen on one shared layout, arranged like your real table. Every device keeps its own synced copy, so there's no coordinator PC.
- **Focus.** Your keyboard and mouse work on one device at a time. Focus moves when you push the pointer across a screen edge, or click into a device's window. The clipboard follows focus.

See [docs/DESIGN.md](docs/DESIGN.md) for how the two apps were merged.

## What you can do

Pick a device. Every device, PC, tablet or phone, offers the same three switches and files:

| Option | What it does |
|---|---|
| **Share controls & sound** | Keyboard and mouse cross the edge you share, in both directions, and the clipboard follows. Inside: *Use its microphone*, *Lend it my microphone*, *Play my sound on it*, *Play its sound here*, and **Arrange screens**. |
| **Show my screen on ⟨device⟩** | Casts this screen to the other device, from PC to tablet or tablet to PC. With a virtual display (built into Linux/KDE; one-click driver install on Windows) the other device becomes a real monitor. Pick **Extend**, **Duplicate** or **Second screen only** right there, on either device (*Second screen only* on Linux needs KDE Plasma). Touches on a tablet arrive as real touchscreen input. |
| **Let ⟨device⟩ show its screen here** | Allow or block incoming casts. |
| **Files** | *Send files…*, *Received files*, *Accept files from it*. Android: Share → Trinix Ultra. |

Each device has a **connection switch** in the device list. Pairing is the only confirmation, everything you switch on is remembered, and paired devices reconnect by themselves.

### Everything needed is included or one click away
- **Windows:** the installer bundles the VB-CABLE virtual microphone (installs with one admin prompt). The virtual display driver installs from inside the app with one click.
- **Linux:** the .deb pulls in PipeWire tools and portals. A portable copy offers a one-click install if anything is missing.
- **Android:** everything is in the APK. **Finish setup** walks through the permissions.

## Platforms

| | Linux (Wayland/KDE, GNOME) | Windows 10/11 | Android 10+ |
|---|---|---|---|
| Share its screen | ✔ PipeWire portal | ✔ DXGI | ✔ MediaProjection |
| View / control others | ✔ | ✔ | ✔ touch |
| Second screen (virtual monitor) | ✔ host | needs a virtual display driver | ✔ as display |
| Keyboard & mouse source (edges) | ✔ InputCapture portal | ✔ low-level hooks | — |
| Be controlled | ✔ RemoteDesktop portal | ✔ SendInput | ✔ Accessibility |
| Clipboard | ✔ | ✔ | ✔ (reading needs the app's keyboard on Android ≤ 12) |
| Files | ✔ | ✔ | ✔ |
| Send sound / mic | ✔ / ✔ | ✔ / ✔ | ✔ (Android 10+ capture) / ✔ |
| Virtual mic for received mic | ✔ automatic | VB-CABLE | — |

Test status: [docs/TESTING.md](docs/TESTING.md).

## Install

- **Linux:** `sudo apt install ./trinix-ultra_1.1.1_amd64.deb`, then start *Trinix Ultra* from the menu.
- **Windows:** run `TrinixUltra-1.1.1-Windows-Setup.exe` (no admin needed), or use the portable zip (see [docs/WINDOWS.md](docs/WINDOWS.md)).
- **Android:** install `TrinixUltra-1.1.1-Android.apk`, open it and tap **Finish setup**.

Then on the PC choose **Add device** (it shows a code and a QR code), and on the tablet **Add device → Scan QR code**, or type the 6 digits. Pairing is the only confirmation: afterwards paired devices connect by themselves (both apps start with the system). Full guide: [docs/USER_GUIDE.md](docs/USER_GUIDE.md).

## Build from source

See [docs/BUILDING.md](docs/BUILDING.md). Short version on Linux:

```bash
source scripts/dev-env.sh
cargo run --release -p trinix-ultra          # desktop app
scripts/build-android.sh                     # Android APK
scripts/package.sh                           # all release artifacts into dist/
```

## Layout

```
crates/core          shared Rust core: identity, PAKE pairing, TLS sessions, discovery, desk sync, protocol
crates/desktop       Linux + Windows app (egui): engine, platform layers, UI
crates/android-jni   JNI bridge that runs the same core inside the Android app
android/             Android app (Java): viewer, screen share, accessibility input, audio, files
docs/                design, protocol, user guide, building, testing
```

## Privacy and security

- Every device has its own certificate. Pairing uses a 6-digit code with SPAKE2, bound to both certificates, so a stranger on the network can't pair or intercept.
- After pairing, devices reconnect over mutually pinned TLS 1.3.
- Screen viewing asks first by default. The OS also shows its own sharing indicator (KDE portal, Android capture prompt).
- Per-device permissions cover control, viewing, clipboard, files and sound.
- Traffic stays on your network: TCP 38400 and UDP 38401. Nothing is sent to the internet.

## License

Apache-2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
