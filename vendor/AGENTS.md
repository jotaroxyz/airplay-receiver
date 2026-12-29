# Vendored rust-airplay

## Purpose

- Modified copy of the `rust-airplay` 0.3.2 crate (crates.io), selected through `[patch.crates-io]` in the root `Cargo.toml`, adding a password-challenge callback so the receiver can rotate its pairing code on every challenge.

## Ownership

- Source, docs, and tests under `vendor/rust-airplay` are upstream `rust-airplay 0.3.2` (GPL-3.0-or-later) plus the minimal local patch.
- Root owns the Cargo patch entry, `Cargo.lock`, and user-facing pairing behavior.

## Local Contracts

- Upstream API otherwise stays call-compatible with 0.3.2; root code uses `rust_airplay::Config` and `Receiver` like an ordinary dependency.
- Local patch surface:
  - `PasswordChallengeCallback = Arc<dyn Fn(bool) -> Option<String> + Send + Sync>` re-exported from `server::pairing` and `server`; the flag is true only when a new pairing attempt (or repeated failed challenges) should rotate the password.
  - `Config::on_password_challenge: Option<PasswordChallengeCallback>`; `receiver/serve.rs` applies it through `PairingState::with_password_challenge`.
  - `PairingState::password` is `Mutex<Option<Vec<u8>>>`; `password_attempt` is a receiver-wide `PasswordAttempt` (active flag, challenge count, up to eight issued digest nonces) so a retry can arrive on another connection and nonces are consumed once.
  - `PairingState::prepare_password_challenge(new_attempt_allowed)` issues the hex nonce, calls the callback with `fresh`, installs the returned password, resets failure/lockout only on a fresh code, and records the nonce. `SETUP` passes true; `SET_PARAMETER`, `GET_PARAMETER`, and `FLUSH` pass false.
  - `PairingState::verify_password_challenge(method, authorization)` checks and consumes a matching issued nonce on any connection, verifies the digest against the current password, and ends the attempt on success. The route handlers no longer keep a per-connection digest nonce.
- Never import anything from `/SOURCE`; upstream provenance belongs in root `THIRD_PARTY_NOTICES.md` and the crate's own notices.
- Do not add dependencies to the vendored crate `Cargo.toml` beyond upstream.

## Work Guidance

- Keep the patch minimal and document new local deltas in root `THIRD_PARTY_NOTICES.md` and here.
- Keep pairing attempt state and nonces receiver-wide, not per connection, and rotate codes only at attempt boundaries or after repeated failed challenges; rotating on every 401 breaks client retries.
- Upstream docs under `vendor/rust-airplay/docs` describe upstream 0.3.2 behavior unless the patch affects them; this file and root docs control local behavior.
- Do not run upstream formatters or restructure the crate; format root code with `cargo fmt --all`.

## Verification

- Root checks build and test the patched crate: `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`.

## Child DOX Index

- None.
