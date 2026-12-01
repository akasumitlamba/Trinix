# Trinix Ultra

**One desk for your PCs, tablets and phones.** Share screens, one keyboard and mouse, the clipboard, files, sound and microphones between Linux, Windows and Android over your local network. No account, no cloud, encrypted end to end.

Trinix Ultra merges **Trinix** (screen sharing) and **Velixa** (keyboard/mouse, clipboard, files and audio sharing) into one app built around two ideas:

- **The Desk.** Every paired device is a screen on one shared layout, arranged like your real table. Every device keeps its own synced copy, so there's no coordinator PC.
- **Focus.** Your keyboard and mouse work on one device at a time. Focus moves when you push the pointer across a screen edge, or click into a device's window. The clipboard follows focus.

See [docs/DESIGN.md](docs/DESIGN.md) for how the two apps were merged.

## What you can do

Pick a device, then pick how to use it:

| Mode | What happens |
|---|---|
| **Side by side** | Push your PC's mouse across the shared screen edge to use the other device. Typing goes with it, and the clipboard follows. Ctrl+Alt+Backspace brings the mouse home. |
| **Second screen** | A tablet (or another PC) becomes an extra monitor of your PC, through a KDE/GNOME virtual monitor. Touch it to control. |
| **Remote view** | See and control another device's screen in a window, with its sound. |
| **Cast my screen / Mirror** | Show your PC's screen on the tablet. Touch controls the PC. |
| **Wireless mic** | The tablet's microphone becomes a microphone on your PC ("Trinix Ultra Microphone"). |
| **Speaker** | Your PC's sound plays on the tablet. |

Files: **Send files…** on the PC, or **Share → Trinix Ultra** on Android. Received files go to `Downloads/Trinix Ultra`.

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

- **Linux:** `sudo apt install ./trinix-ultra_1.0.0_amd64.deb`, then start *Trinix Ultra* from the menu.
- **Windows:** unzip `TrinixUltra-1.0.0-Windows-Portable.zip` and run `Trinix Ultra.exe` (see [docs/WINDOWS.md](docs/WINDOWS.md)).
- **Android:** install `TrinixUltra-1.0.0-Android.apk`, open it and tap **Finish setup**.

Then on the PC choose **Add device → Show pairing code**, and on the tablet **Add device → Scan QR code** (or type the 6-digit code). Full guide: [docs/USER_GUIDE.md](docs/USER_GUIDE.md).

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
