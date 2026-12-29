# Receiver source

## Purpose

- Rust binary crate `airplay-receiver`: tray UI, pairing, receiver wiring, H.264 decoder, and desktop renderer.

## Ownership

- `main.rs`: startup, single-instance mutex, receiver thread, pairing challenge callback, shutdown wiring.
- `ui.rs`: Win32 tray icon and Quit menu, pairing popup window, mirror window, DIB back buffer, GDI painting, computer name, quit flow.
- `renderer.rs`: `rust_airplay::Renderer` and `VideoStream` implementation with a background decode worker and bounded compressed-frame queue.
- `decoder.rs`: OpenH264 Annex-B decoder to top-down BGRA; sequence-change detection.
- `scaler.rs`: pure BGRA scaler (area averaging for shrinking, bilinear otherwise) for painting into the mirror back buffer.
- `pairing.rs`: six-digit code generation and rotation for password challenges.
- `identity.rs`: persistent 32-byte identity seed.
- `logging.rs`: file logger.
- `state.rs`: shared state (including mutex-protected current code), UI messages, frame store, pending-frame flag.

## Local Contracts

- Windows-only Rust 2024 edition. No external runtime; only Windows system DLLs.
- `ui::UI` is initialized before any window is created because `CreateWindowExW` dispatches messages synchronously; `ui::ui()` must only be called after `ui::init` or during window message dispatch.
- Only the UI thread creates, destroys, and shows windows. Background threads communicate through `SharedState::post` using the `MSG_*` constants in `state.rs`.
- Frame notifications are coalesced with `SharedState::frame_pending`: at most one `MSG_MIRROR_FRAME` is queued at a time, and the UI clears the flag before invalidating so it always paints the newest frame in the store.
- Mirror painting is double-buffered: `paint_mirror` renders into a thread-local DIB-section-backed memory DC through `Scaler` and presents with a single `BitBlt` per paint. Do not draw directly to the window DC between erase and draw, and do not stretch with GDI (`HALFTONE` is too slow; `COLORONCOLOR` is nearest-neighbour and blocky).
- `MirrorBackBuffer::render` fills the back buffer black, letterboxes with `fit_rect`, and reuses the rendered image when the frame version and dimensions are unchanged (for example, repainting after expose). Scaling uses area averaging when both axes shrink or stay equal, bilinear otherwise.
- Initial mirror client size is the picture aspect fit to 80% of the work area, capped at 1:1 pixel scale. `adapt_mirror_window` resizes and recenters the window on `MSG_MIRROR_FRAME` when picture dimensions change; it skips maximized or minimized windows. `fit_rect` keeps painting letterboxed at any window size.
- `H264Decoder` uses OpenH264 `Flush::NoFlush` and calls `flush_remaining()` once per access unit so multi-NAL access units are not flushed between NALs. The decode worker resets the decoder when the queue generation changes or when an access unit after the first carries an SPS (NAL type 7), because iOS can switch encoder geometry mid-stream. Picture size changes are logged as `mirror stream {id} picture {width}x{height}`.
- `VideoStream::push` only enqueues compressed frames and never decodes inline: `rust-airplay` treats a slow push as backpressure and clears its own eight-frame queue on overflow, dropping frames until a keyframe. A per-stream worker thread decodes in order and publishes the newest frame to `FrameStore`.
- The compressed-frame queue is bounded to 900 frames or 64 MiB; overflow clears it and waits for the next keyframe. `flush` clears the queue, starts a new generation, and requires a keyframe, which resets the decoder. `close`/`Drop` stops and joins the worker.
- Only the active stream may publish frames or post UI messages; an old worker must not overwrite a newer stream's frame or hide its mirror.
- The mirror window is created on the first decoded frame of a stream, hidden on close, and reopened by the next stream. Closing dismisses the current stream; its remaining frames are not decoded.
- Closing an old stream must not hide a newer mirror.
- Pairing uses `PinMode::Disabled` with `Config::password = Some(code)` so iOS uses the password prompt. The code is never written to disk or logs.
- `Config::on_password_challenge` runs `pairing::rotate_code` when its `fresh` argument is true and `pairing::refresh_code` otherwise; the vendored `rust-airplay` sets `fresh` only when a new pairing attempt starts or repeated failed challenges need a new code, keeps the same code across retries and rejected digests, keeps up to eight issued nonces receiver-wide so a digest can arrive on a new connection, and resets password-failure lockout only when a fresh code is installed. `rotate_code` stores a fresh six-digit code in `SharedState` and posts `MSG_PAIRING_SHOW`; `refresh_code` re-posts the popup without changing the code.
- The pairing popup reads `SharedState::code()` when painted, so a rotated code updates in place. It hides when a mirror opens and is suppressed while a mirror is visible; closing it only hides it. Startup does not show the popup. Pairing logs `pairing   accepted`, `pairing   rejected: ...`, and `pairing   challenge (fresh code|current code)` without secrets. See `vendor/AGENTS.md` for the vendored callback contract.
- Audio is intentionally unsupported: `open_audio` returns `RenderError::Unavailable`; video continues without it. `open_video` accepts H.264 only.
- `airplay-receiver.state` (identity seed) and `airplay-receiver.log` live next to the exe.
- `tests/data/sample.h264` is 320x240 baseline H.264 with 12 AUD-separated access units (SPS at indices 0 and 10); it drives the decoder tests, the renderer burst/flush test, and the UI lifecycle/resize/paint test.

## Work Guidance

- Keep Win32 API use confined to `ui.rs`, `state.rs`, and `main.rs`.
- Keep `scaler.rs` pure Rust, independent of Win32 and crate state, so it stays benchmarkable and unit-testable.
- Keep the process lightweight: no background timers; tray, mirror, and pairing popup are the only windows.
- Prefer minimal comments; explain only non-obvious Win32 invariants.

## Verification

- `cargo fmt --all -- --check`
- `cargo clippy --locked --all-targets -- -D warnings`
- `cargo test --locked`

## Child DOX Index

- None.
