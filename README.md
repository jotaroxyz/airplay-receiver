# AirPlay Receiver

Windows tray app that receives iPhone/iPad Screen Mirroring over AirPlay and shows it in a mirror window.

## Behavior

- Advertises the desktop's computer name over mDNS (`_airplay._tcp` and `_raop._tcp`); no Bonjour install needed.
- Generates a fresh six-digit pairing code each run. It also appears in the tray tooltip and menu, in a startup notification, and left-clicking the tray icon copies it to the clipboard.
- The pairing code pops up in a small desktop window when an iPhone connects or tries to pair. The iPhone asks for that code as the AirPlay password before mirroring; Apple's 4-digit PIN flow is disabled because it cannot carry six digits.
- The mirror window is created on the first decoded video frame and shows only the picture. Closing it hides it until the next connection.
- Frames are decoded on a background worker with a compressed-frame queue, so frame bursts do not stall the receiver or build up a stale backlog; the window always paints the newest decoded frame.
- Audio is not played.
- Tray menu: pairing code, Copy pairing code, Quit.

## Usage

1. Run `airplay-receiver.exe` (portable) or install with `airplay-receiver-setup.exe`.
2. If Windows Firewall asks, allow AirPlay Receiver on private networks.
3. On the iPhone open Control Center, tap Screen Mirroring, and choose the PC name. The pairing code window opens on the desktop; enter that code on the iPhone.
4. Close the mirror window to hide it; stop mirroring on the iPhone to end the session.

`airplay-receiver.state` and `airplay-receiver.log` are written next to the exe.
Keep the state file to keep the receiver identity stable between runs.
Set `AIRPLAY_RECEIVER_DEBUG=1` (or pass `--debug`) for verbose logs.

## Installer

- Installs per user to `%LOCALAPPDATA%\jotaroxyz\airplay-receiver`; no admin rights needed.
- The shortcuts page defaults to a Start menu shortcut and offers a desktop shortcut.
- Uninstall removes the `airplay-receiver` folder (including state and logs) and both shortcuts, leaving `%LOCALAPPDATA%\jotaroxyz` and its other contents intact.
- A running receiver is asked to quit before files are replaced or removed.

## Build

Needs Rust stable (MSVC, x86_64) and, for the installer, Inno Setup 6.

```powershell
cargo build --release --locked
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-installer.ps1
```

`scripts\build-installer.ps1` writes `dist\airplay-receiver-portable.exe` and `dist\airplay-receiver-setup.exe`.
The portable exe is the whole app: static CRT, OpenH264 linked in, only Windows system DLLs imported.

Checks:

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Automated tests cover code generation, request-trace prompt detection, identity persistence, H.264 decoding, background frame decoding/flush, mirror window lifecycle, and the pairing popup; the installer is smoke-tested with silent install/uninstall.
The control service, mDNS advertisement, password gate, and frame rendering were verified locally on Windows; pairing and mirroring with a physical iPhone still need a manual check on the LAN.

## License

GPL-3.0-or-later. See `LICENSE` and `THIRD_PARTY_NOTICES.md`.
Source: https://github.com/jotaroxyz/airplay-receiver
