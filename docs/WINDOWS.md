# Trinix Ultra on Windows

Install with `TrinixUltra-<version>-Windows-Setup.exe` (per-user, no admin; adds Start-menu and desktop shortcuts, starts with Windows, uninstall from Settings → Apps), or run `Trinix Ultra.exe` from the portable zip. Windows 10/11 x64.

- **Firewall:** on first start, allow *Private networks* when Windows asks (TCP 38400, UDP 38401).
- **Keyboard & mouse sharing:** works through low-level hooks; push the mouse off a shared edge. Elevated windows (Task Manager, UAC prompts) can't be controlled by a normal app.
- **Screen sharing:** the primary monitor is shared (DXGI). The mouse pointer is not drawn into the stream yet.
- **Wireless mic:** install VB-CABLE (vb-audio.com/Cable), then a tablet's microphone plays into *CABLE Input* and apps can pick *CABLE Output* as their microphone.
- **Second screen from Windows** needs a virtual display driver and is not included yet; use *Cast my screen* instead.

Status: built and cross-compiled on Linux; not yet run on a real Windows PC. See TESTING.md.
