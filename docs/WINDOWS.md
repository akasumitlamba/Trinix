# Trinix Ultra on Windows

Install with `TrinixUltra-<version>-Windows-Setup.exe` (per-user, no admin; adds Start-menu and desktop shortcuts, starts with Windows, uninstall from Settings → Apps), or run `Trinix Ultra.exe` from the portable zip. Windows 10/11 x64.

- **Firewall:** on first start, allow *Private networks* when Windows asks (TCP 38400, UDP 38401).
- **Keyboard & mouse sharing:** works through low-level hooks; push the mouse off a shared edge. Elevated windows (Task Manager, UAC prompts) can't be controlled by a normal app.
- **Screen sharing:** the primary monitor is shared (DXGI). The mouse pointer is not drawn into the stream yet.
- **Microphone from another device:** the installer sets up the bundled VB-CABLE driver (one admin prompt). Apps then pick *CABLE Output (VB-Audio Virtual Cable)* as their microphone. In the portable version, the app offers a one-click install when you switch the option on.
- **Show my screen as an extra monitor:** the installer sets up a small signed virtual display driver that ships with Trinix Ultra (driver files only, pinned and hash-checked; no other apps). The other device then appears in Settings > Display with its resolution, and Trinix Ultra has buttons for **Extend**, **Duplicate** and **Second screen only** (the Win+P choices). With *Second screen only* the PC's own screen comes back on if you don't confirm within 20 seconds, stop, disconnect or close the app. Uninstalling Trinix Ultra removes it again. The portable version installs it from inside the app with one click.
- **Touch:** touches from a tablet arrive as real Windows touch input (taps, swipes, pinch, press-and-hold). The mouse pointer is drawn into the cast.

Status: built and cross-compiled on Linux; not yet run on a real Windows PC. See TESTING.md.
