# Trinix Ultra – user guide

## 1. First start

**PC (Linux):** start *Trinix Ultra*. The first time you use a feature that needs it, KDE (or GNOME) asks:

- **Share screen / remote control.** Allow it and choose your screen. This is remembered.
- **Input capture** (keyboard & mouse sharing). KDE asks once each time the app starts, while another device sits beside this screen on the desk.

**Tablet / phone:** install the APK, open *Trinix Ultra* and tap **Finish setup**. It walks you through:

1. *Trinix Ultra control* in Accessibility, so your PC's mouse and keyboard can work on the tablet.
2. *Trinix Ultra keyboard* (Android 10–12 only), so the PC can type on the tablet. Your normal keyboard stays the default.
3. Microphone access, for Wireless mic and sending the tablet's sound.

Tip: if you set the tablet up over USB debugging, this command lets **Finish setup** switch everything on by itself, and swap keyboards automatically while the PC types:

```bash
adb shell pm grant com.trinixultra.app android.permission.WRITE_SECURE_SETTINGS
```

## 2. Pair

1. On the PC: **Add device → Show pairing code**. A 6-digit code and a QR code appear.
2. On the tablet: **Add device → Scan QR code**, or pick the PC from the list and type the code.

Devices on the same Wi-Fi find each other automatically. On guest or isolated Wi-Fi, type the PC's address instead. After pairing, they reconnect by themselves whenever both are on.

## 3. Arrange your desk

**Arrange screens** shows every device as a screen. Drag them to match your table, for example the tablet to the right of the PC. Screens snap together. Your mouse crosses where two screens touch (the glowing edge).

## 4. Use a device

Click a device in the list on the left (PC) or tap it (tablet). The six tiles are the ways to use it; a lit tile with **ON** is active.

| Tile | |
|---|---|
| Side by side | Move the mouse off the shared edge and it appears on the tablet. Click, scroll, type. Move back, or press **Ctrl+Alt+Backspace**. Text you copied comes along. |
| Second screen | The tablet becomes an extra monitor of the PC. Drag windows onto it; touch to click and drag. Tap the tile again to stop. |
| Remote view | Opens the other device's screen in a tab on the PC. Hover it to control, with sound. **Full screen** button; Shift+Esc leaves. |
| Cast my screen / Mirror | Shows the PC's screen on the tablet; touching it controls the PC. |
| Wireless mic | The tablet's mic appears on the PC as **Trinix Ultra Microphone**; pick it in your call app. |
| Speaker | The PC's sound plays on the tablet. |

**Send files…** sends to the selected device. On Android, use the share sheet and pick **Trinix Ultra**. Files arrive in `Downloads/Trinix Ultra`.

**More options** (PC) and the bottom of the device screen (tablet) hold extra sound routes, permissions (control / view / clipboard / files / sound) and **Forget this device**.

## Touch controls when the tablet shows a PC screen

- Tap: click
- Drag: drag
- Hold: right click
- Two-finger swipe: scroll
- Keyboard button (top right): type on the PC
- ◁: Escape / back

## Troubleshooting

- **Device offline:** both must be on the same network, with TCP 38400 / UDP 38401 not blocked. On Linux with ufw: `sudo ufw allow 38400/tcp && sudo ufw allow 38401/udp`.
- **Mouse doesn't cross:** check Arrange screens, since the screens must touch. On KDE, allow *Input capture* when asked; Settings shows its status and has **Retry keyboard & mouse sharing**.
- **Tablet doesn't type:** run Finish setup again (Android 10–12 needs the Trinix Ultra keyboard).
- **No picture from the tablet:** tap **Start now** on Android's capture prompt.

## Extend, Duplicate, Second screen only
Under **Show my screen on ⟨device⟩** on the PC, or **Let ⟨PC⟩ show its screen here** on the other device, pick:

- **Extend**: the other device is an extra monitor. On Windows this needs the virtual display (one-click install in the app).
- **Duplicate**: the same picture on both screens.
- **Second screen only**: the PC's own screen turns off. Both devices ask whether to keep this; without an answer in 20 seconds the PC's screen comes back on. It also comes back when you stop, disconnect or close the app. On Linux this needs KDE Plasma.

**Display settings** opens your system's own page for resolution, position and scale.
