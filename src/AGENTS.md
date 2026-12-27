# Receiver source

## Purpose

- Rust binary crate `airplay-receiver`: tray UI, pairing, receiver wiring, H.264 decoder, and desktop renderer.

## Ownership

- `main.rs`: startup, single-instance mutex, receiver thread, shutdown wiring.
- `ui.rs`: Win32 tray icon/menu/balloon, mirror window, GDI painting, clipboard copy, computer name, quit flow.
- `renderer.rs`: `rust_airplay::Renderer` and `VideoStream` implementation bridging decoded frames to the UI message queue.
- `decoder.rs`: OpenH264 Annex-B decoder to top-down BGRA.
- `pairing.rs`: six-letter uppercase code generation.
- `identity.rs`: persistent 32-byte identity seed.
- `logging.rs`: file logger.
- `state.rs`: shared state, UI messages, frame store.

## Local Contracts

- Windows-only Rust 2024 edition. No external runtime; only Windows system DLLs.
- `ui::UI` is initialized before any window is created because `CreateWindowExW` dispatches messages synchronously; `ui::ui()` must only be called after `ui::init` or during window message dispatch.
- Only the UI thread creates, destroys, and shows windows. Background threads communicate through `SharedState::post` using the `MSG_*` constants in `state.rs`.
- The mirror window is created on the first decoded frame of a stream, hidden on close, and reopened by the next stream. Closing dismisses the current stream; its remaining frames are not decoded.
- Closing an old stream must not hide a newer mirror.
- Audio is intentionally unsupported: `open_audio` returns `RenderError::Unavailable`; video continues without it. `open_video` accepts H.264 only.
- Pairing uses `PinMode::Disabled` with `Config::password = Some(code)` so iOS uses the password prompt. The code is never written to disk.
- `airplay-receiver.state` (identity seed) and `airplay-receiver.log` live next to the exe.
- `tests/data/sample.h264` is 320x240 baseline H.264 with 12 AUD-separated access units; it drives the decoder and UI lifecycle tests.

## Work Guidance

- Keep Win32 API use confined to `ui.rs`, `state.rs`, and `main.rs`.
- Keep the process lightweight: no background timers beyond receiver threads; tray and mirror windows are the only windows.
- Prefer minimal comments; explain only non-obvious Win32 invariants.

## Verification

- `cargo fmt --all -- --check`
- `cargo clippy --locked --all-targets -- -D warnings`
- `cargo test --locked`

## Child DOX Index

- None.
