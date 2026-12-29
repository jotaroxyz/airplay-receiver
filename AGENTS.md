
# DOX framework

- DOX is highly performant AGENTS.md hierarchy installed here
- Agent must follow DOX instructions across any edits

## Core Contract

- AGENTS.md files are binding work contracts for their subtrees
- Work products, source materials, instructions, records, assets, and durable docs must stay understandable from the nearest applicable AGENTS.md plus every parent AGENTS.md above it

## Read Before Editing

1. Read the root AGENTS.md
2. Identify every file or folder you expect to touch
3. Walk from the repository root to each target path
4. Read every AGENTS.md found along each route
5. If a parent AGENTS.md lists a child AGENTS.md whose scope contains the path, read that child and continue from there
6. Use the nearest AGENTS.md as the local contract and parent docs for repo-wide rules
7. If docs conflict, the closer doc controls local work details, but no child doc may weaken DOX

Do not rely on memory. Re-read the applicable DOX chain in the current session before editing.

## Update After Editing

Every meaningful change requires a DOX pass before the task is done.

Update the closest owning AGENTS.md when a change affects:

- purpose, scope, ownership, or responsibilities
- durable structure, contracts, workflows, or operating rules
- required inputs, outputs, permissions, constraints, side effects, or artifacts
- user preferences about behavior, communication, process, organization, or quality
- AGENTS.md creation, deletion, move, rename, or index contents

Update parent docs when parent-level structure, ownership, workflow, or child index changes. Update child docs when parent changes alter local rules. Remove stale or contradictory text immediately. Small edits that do not change behavior or contracts may leave docs unchanged, but the DOX pass still must happen.

## Hierarchy

- Root AGENTS.md is the DOX rail: project-wide instructions, global preferences, durable workflow rules, and the top-level Child DOX Index
- Child AGENTS.md files own domain-specific instructions and their own Child DOX Index
- Each parent explains what its direct children cover and what stays owned by the parent
- The closer a doc is to the work, the more specific and practical it must be

## Child Doc Shape

- Create a child AGENTS.md when a folder becomes a durable boundary with its own purpose, rules, responsibilities, workflow, materials, or quality standards
- Work Guidance must reflect the current standards of the project or user instructions; if there are no specific standards or instructions yet, leave it empty
- Verification must reflect an existing check; if no verification framework exists yet, leave it empty and update it when one exists

Default section order:
- Purpose
- Ownership
- Local Contracts
- Work Guidance
- Verification
- Child DOX Index

## Style

- Keep docs concise, current, and operational
- Document stable contracts, not diary entries
- Put broad rules in parent docs and concrete details in child docs
- Prefer direct bullets with explicit names
- Do not duplicate rules across many files unless each scope needs a local version
- Delete stale notes instead of explaining history
- Trim obvious statements, repeated rules, misplaced detail, and warnings for risks that no longer exist

## Closeout

1. Re-check changed paths against the DOX chain
2. Update nearest owning docs and any affected parents or children
3. Refresh every affected Child DOX Index
4. Remove stale or contradictory text
5. Run existing verification when relevant
6. Report any docs intentionally left unchanged and why

## Project

- Windows x64 tray app. The receiver core is the `rust-airplay` crate (patched local copy in `vendor/rust-airplay`) with an OpenH264 H.264 decoder; video is scaled in software and painted with Win32 GDI, and discovery uses the mDNS responder inside `rust-airplay` (no Bonjour, FFmpeg, SDL, GStreamer, or VC++ redistributable).
- `main.rs` wires startup, single-instance mutex, the receiver thread, and the UI loop. Logs and the identity seed live next to the exe (`airplay-receiver.log`, `airplay-receiver.state`).
- Pairing is a six-digit code advertised through AirPlay password mode (`PinMode::Disabled` with `Config::password`); the patched `rust-airplay` calls `Config::on_password_challenge(fresh)` on password challenges, rotating the code at the start of a new pairing attempt and raising the desktop popup. The code and digest nonces are receiver-wide, so a retry on the same or a new connection works; the iPhone prompts for the current code as the receiver password. Apple's 4-digit PIN mode is disabled. The tray exposes only Quit, never the code.
- The mirror window opens on the first decoded frame of a stream, sizes itself to the picture, adapts to resolution/orientation changes, and shows video only; audio is not played.
- Release artifacts are built by `scripts/build-installer.ps1`: `dist/airplay-receiver-setup.exe` and `dist/airplay-receiver-portable.exe`.
- License is GPL-3.0-or-later; keep `LICENSE` and `THIRD_PARTY_NOTICES.md` accurate when dependencies change.
- The root owns product requirements, `Cargo.toml` (including the `[patch.crates-io]` selection of `vendor/rust-airplay`), `build.rs`, `.cargo/config.toml`, `.gitignore`, README, license/notices, `assets/` (app icon sources), and `tests/data/sample.h264` (decoder test stream).

## User Preferences

- build for Windows only: a lightweight Rust tray app with a quit action, advertise the desktop/PC name, and show a content-only mirror window after pairing. avoid Linux CI checks; prefer simple, comfortable behavior over polished UI.
- require the six-digit pairing code before mirroring. check it through the iPhone's native AirPlay password flow since the native PIN flow only supports digits. rotate the code for each new pairing attempt and show the current code only in a desktop popup opened by pairing attempts; keep the code stable across retries of that attempt; the tray only needs Quit.
- ship a single-file portable `.exe` and a per-user installer under `%LOCALAPPDATA%\jotaroxyz\airplay-receiver`. the installer asks for desktop and/or Start menu shortcuts (Start menu default on, desktop default off). uninstall removes the whole `airplay-receiver` folder and its shortcuts while preserving `%LOCALAPPDATA%\jotaroxyz` and its other contents.
- `/SOURCE/` is an ignored local reference: inspect only; do not copy, vendor, or import files from it.

## Child DOX Index

- [.github/AGENTS.md](.github/AGENTS.md): GitHub automation and workflows.
- [src/AGENTS.md](src/AGENTS.md): receiver source modules, UI/threading contracts, and tests.
- [installer/AGENTS.md](installer/AGENTS.md): Inno Setup layout, shortcut tasks, uninstall cleanup, and running-app shutdown.
- [scripts/AGENTS.md](scripts/AGENTS.md): installer/portable build script and artifact names.
- [vendor/AGENTS.md](vendor/AGENTS.md): patched vendored `rust-airplay` crate and its local API contract.