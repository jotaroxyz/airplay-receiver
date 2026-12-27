# Vendored rust-airplay

## Purpose

- Modified copy of the `rust-airplay` 0.3.2 crate (crates.io), selected through `[patch.crates-io]` in the root `Cargo.toml`, adding a password-challenge callback so the receiver can rotate its pairing code on every challenge.

## Ownership

- Source, docs, and tests under `vendor/rust-airplay` are upstream `rust-airplay 0.3.2` (GPL-3.0-or-later) plus the minimal local patch.
- Root owns the Cargo patch entry, `Cargo.lock`, and user-facing pairing behavior.

## Local Contracts

- Upstream API otherwise stays call-compatible with 0.3.2; root code uses `rust_airplay::Config` and `Receiver` like an ordinary dependency.
- Local patch surface:
  - `PasswordChallengeCallback = Arc<dyn Fn() -> Option<String> + Send + Sync>` re-exported from `server::pairing` and `server`.
  - `Config::on_password_challenge: Option<PasswordChallengeCallback>`; `receiver/serve.rs` applies it through `PairingState::with_password_challenge`.
  - `PairingState::password` is `Mutex<Option<Vec<u8>>>`; `rotate_password()` invokes the callback, swaps in a new password, and clears password-failure count and lockout.
  - `server/handlers/routes/setup.rs` calls `rotate_password()` in the password gate before issuing a nonce on every 401 challenge, including rejected digests.
- Never import anything from `/SOURCE`; upstream provenance belongs in root `THIRD_PARTY_NOTICES.md` and the crate's own notices.
- Do not add dependencies to the vendored crate `Cargo.toml` beyond upstream.

## Work Guidance

- Keep the patch minimal and document new local deltas in root `THIRD_PARTY_NOTICES.md` and here.
- Upstream docs under `vendor/rust-airplay/docs` describe upstream 0.3.2 behavior unless the patch affects them; this file and root docs control local behavior.
- Do not run upstream formatters or restructure the crate; format root code with `cargo fmt --all`.

## Verification

- Root checks build and test the patched crate: `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`.

## Child DOX Index

- None.
