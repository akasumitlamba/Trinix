# Test status (1 Dec 2026)

Hardware: Linux PC (Ubuntu 26.04, KDE Plasma 6.6 Wayland, 1920×1200 @ 115 %) + TCL 9080G tablet (Android 10, 1920×1200) on the same Wi-Fi.

## Automated
- Core: protocol encoding, outbox priorities/video dropping, desk edge geometry and LWW sync, **pairing over real TLS (wrong code rejected, right code accepted), messaging and desk convergence**: `cargo test -p txu-core`.
- Desktop: H.264 encode/decode round trip: `cargo test -p trinix-ultra`.

## Verified on the real PC + tablet
| Feature | Result |
|---|---|
| Discovery + pairing (QR/deep-link, 6-digit code), auto-reconnect | ✔ |
| File PC → tablet (3 MB, SHA-256 identical) | ✔ |
| Clipboard PC → tablet and tablet → PC (follows focus) | ✔ |
| Edge crossing PC → tablet on KDE (InputCapture), pointer back home | ✔ |
| Click, typing, Ctrl+A/Ctrl+V on the tablet from the PC | ✔ |
| PC views the tablet (Remote view), hardware encoder fallback to 1280×800 | ✔ |
| Tablet mirrors the PC (Mirror role) | ✔ 1920×1200 |
| Tablet as Second screen (KDE virtual monitor) | ✔ 1920×1080 |
| PC sound → tablet (Speaker) | ✔ stream starts; raw-PCM fix applied after the run |
| Tablet mic → PC "Trinix Ultra Microphone" | ✔ test tone measured through the virtual mic |
| New UI (tiles, icons) on both devices | ✔ screenshots |
| Feature switches with disabled reasons, connection switch in device lists (PC + tablet) | ✔ screenshots |
| Connection switch off → disconnects and refuses reconnects; on → reconnects in seconds | ✔ |
| Reconnect after app restart with no clicks | ✔ |
| Tablet views/mirrors PC without a prompt on the PC (paired = trusted) | ✔ |
| PC sound → tablet (Be its speaker): audio level measured arriving and playing | ✔ |
| Capturing PC sound while the PC speakers are muted | ✔ |
| Pairing dialogs with digit boxes (PC + tablet) | ✔ screenshots |
| Windows installer + exe with embedded icon | built (not run on Windows) |
| Display mode buttons on the PC | ✔ screenshot (two PCs' apps in a hidden KDE session) |
| Second screen only, KDE: screens restored in place after the app dies, also when the other device is gone | ✔ hidden KDE session |

## Not yet verified
- Switching Extend / Duplicate / Second screen only during a live cast, on real screens (Linux, Windows, tablet).
- Teams/OBS listing "Trinix Ultra Microphone" (device creation verified; apps not tried).
- Native multi-touch on KDE from the tablet (needs the one-time KDE remote-desktop approval).
- Cursor-teleport fix and overlap fix with a real mouse (covered by unit tests).
- Windows build runs (cross-compiled, statically linked; not run on a Windows PC yet).
- Files tablet → PC through the Android share sheet (same code path as the verified direction).
- Touch control of the PC from the tablet in Mirror/Second screen (implemented; video verified, touch not exercised).
- Long sessions, network drops mid-transfer, multi-monitor PCs, PC ↔ PC.

## Known limits
- KDE asks for *Input capture* each time the app starts (KDE does not remember it yet).
- Android 10–12 needs the Trinix Ultra keyboard to type from the PC; with the one-time adb grant (see USER_GUIDE) keyboards are switched automatically.
- Android reads its clipboard only while the Trinix Ultra keyboard is active (Android rule), so tablet → PC clipboard needs it.
- Windows shares the primary monitor without the mouse pointer drawn; Second screen *from* Windows needs a virtual display driver.
