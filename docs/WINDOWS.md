# Trinix Ultra on Windows

Install with `TrinixUltra-<version>-Windows-Setup.exe` (per-user, no admin; adds Start-menu and desktop shortcuts, starts with Windows, uninstall from Settings → Apps), or run `Trinix Ultra.exe` from the portable zip. Windows 10/11 x64.

- **Firewall:** on first start, allow *Private networks* when Windows asks (TCP 38400, UDP 38401).
- **Keyboard & mouse sharing:** works through low-level hooks; push the mouse off a shared edge. Elevated windows (Task Manager, UAC prompts) can't be controlled by a normal app.
- **Screen sharing:** the primary monitor is shared (DXGI). The mouse pointer is not drawn into the stream yet.
- **Microphone from another device:** the installer sets up the bundled VB-CABLE driver (one admin prompt). Apps then pick *CABLE Output (VB-Audio Virtual Cable)* as their microphone. In the portable version, the app offers a one-click install when you switch the option on.
- **Show my screen as an extra monitor:** click *Install virtual display (one click)* in the app (free, open-source Virtual Display Driver). The other device then appears in Settings > Display with its resolution, where you choose Extend or Duplicate. Without it, the cast mirrors your main screen.
- **Touch:** touches from a tablet arrive as real Windows touch input (taps, swipes, pinch, press-and-hold). The mouse pointer is drawn into the cast.

Status: built and cross-compiled on Linux; not yet run on a real Windows PC. See TESTING.md.
