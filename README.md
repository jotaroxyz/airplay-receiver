# AirPlay Receiver

Windows tray app that receives iPhone/iPad Screen Mirroring over AirPlay and shows it in a mirror window.

## Behavior

- Advertises the desktop's computer name over mDNS (`_airplay._tcp` and `_raop._tcp`); no Bonjour install needed.
- Generates a fresh six-digit pairing code for each pairing attempt and shows the current code only in the pairing popup window. The code stays fixed while the client retries the same attempt (including a digest submitted on a new connection or a wrong code), and rotates on the next attempt or after repeated failed challenges.
- The pairing popup opens when an iPhone tries to pair and shows the current code. The iPhone asks for the code as the AirPlay password before mirroring; Apple's 4-digit PIN flow is disabled because it cannot carry six digits.
- The mirror window is created on the first decoded video frame and shows only the picture. Closing it hides it until the next connection. It is sized to the picture within the desktop work area and adapts if the stream changes resolution or orientation.
- Frames are decoded on a background worker with a compressed-frame queue, so frame bursts do not stall the receiver or build up a stale backlog; the window always paints the newest decoded frame, scaled with area averaging or bilinear filtering instead of nearest-neighbour stretching.
- Audio is not played.
- Tray menu: Quit.

## Usage

1. Run `airplay-receiver.exe` (portable) or install with `airplay-receiver-setup.exe`.
2. If Windows Firewall asks, allow AirPlay Receiver on private networks.
3. On the iPhone open Control Center, tap Screen Mirroring, and choose the PC name. The pairing code window opens on the desktop; enter that code on the iPhone. If iOS tries a saved password first, the popup still shows the code for the current attempt; enter it when prompted.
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
`vendor\rust-airplay` is a patched copy of `rust-airplay 0.3.2`, selected via `[patch.crates-io]` in `Cargo.toml`, that adds the password-challenge callback and receiver-wide digest attempt state used to rotate the pairing code per attempt.

Checks:

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Automated tests cover code generation and rotation, identity persistence, H.264 decoding and sequence changes, background frame decoding/flush, image scaling, mirror window lifecycle/resize, and the pairing popup; the installer is smoke-tested with silent install/uninstall.
The control service, mDNS advertisement, digest password gate with per-attempt code rotation and cross-connection retries, and frame painting were verified locally on Windows; pairing and mirroring with a physical iPhone still need a manual check on the LAN.

## License

GPL-3.0-or-later. See `LICENSE` and `THIRD_PARTY_NOTICES.md`.
Source: https://github.com/jotaroxyz/airplay-receiver
