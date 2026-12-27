# Receiver source

## Purpose

- Rust binary crate `airplay-receiver`: tray UI, pairing, receiver wiring, H.264 decoder, and desktop renderer.

## Ownership

- `main.rs`: startup, single-instance mutex, receiver thread, shutdown wiring, request-trace file and pairing watcher lifecycle.
- `ui.rs`: Win32 tray icon/menu/balloon, pairing popup window, mirror window, GDI painting, clipboard copy, computer name, quit flow.
- `renderer.rs`: `rust_airplay::Renderer` and `VideoStream` implementation with a background decode worker and bounded compressed-frame queue.
- `decoder.rs`: OpenH264 Annex-B decoder to top-down BGRA.
- `pairing.rs`: six-digit code generation and request-trace pairing watcher.
- `identity.rs`: persistent 32-byte identity seed.
- `logging.rs`: file logger.
- `state.rs`: shared state, UI messages, frame store, pending-frame flag.

## Local Contracts

- Windows-only Rust 2024 edition. No external runtime; only Windows system DLLs.
- `ui::UI` is initialized before any window is created because `CreateWindowExW` dispatches messages synchronously; `ui::ui()` must only be called after `ui::init` or during window message dispatch.
- Only the UI thread creates, destroys, and shows windows. Background threads communicate through `SharedState::post` using the `MSG_*` constants in `state.rs`.
- Frame notifications are coalesced with `SharedState::frame_pending`: at most one `MSG_MIRROR_FRAME` is queued at a time, and the UI clears the flag before invalidating so it always paints the newest frame in the store.
- Mirror painting is double-buffered: `paint_mirror` draws into a thread-local memory DC/bitmap and presents with a single `BitBlt` per paint. Do not draw directly to the window DC between erase and draw.
- Scaling uses `COLORONCOLOR`; `HALFTONE` costs roughly 19 ms per 1080p frame and starves the UI thread.
- `VideoStream::push` only enqueues compressed frames and never decodes inline: `rust-airplay` treats a slow push as backpressure and clears its own eight-frame queue on overflow, dropping frames until a keyframe. A per-stream worker thread decodes in order and publishes the newest frame to `FrameStore`.
- The compressed-frame queue is bounded to 900 frames or 64 MiB; overflow clears it and waits for the next keyframe. `flush` clears the queue, starts a new generation, and requires a keyframe, which resets the decoder. `close`/`Drop` stops and joins the worker.
- Only the active stream may publish frames or post UI messages; an old worker must not overwrite a newer stream's frame or hide its mirror.
- The mirror window is created on the first decoded frame of a stream, hidden on close, and reopened by the next stream. Closing dismisses the current stream; its remaining frames are not decoded.
- Closing an old stream must not hide a newer mirror.
- The pairing popup shows the six-digit code when the request trace reports `OPTIONS`, `GET /info`, `/pair*`, or a `401`. It hides when a mirror opens and is suppressed while a mirror is visible; closing it only hides it.
- Audio is intentionally unsupported: `open_audio` returns `RenderError::Unavailable`; video continues without it. `open_video` accepts H.264 only.
- Pairing uses `PinMode::Disabled` with `Config::password = Some(code)` so iOS uses the password prompt. The code is never written to disk.
- `Config::trace_log` points at `%TEMP%\airplay-receiver-<pid>.trace`; a watcher thread tails it for pairing attempts and the file is removed on clean exit. Trace lines carry request metadata only, never bodies or keys.
- `airplay-receiver.state` (identity seed) and `airplay-receiver.log` live next to the exe.
- `tests/data/sample.h264` is 320x240 baseline H.264 with 12 AUD-separated access units; it drives the decoder test, the renderer burst/flush test, and the UI lifecycle/paint test.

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
