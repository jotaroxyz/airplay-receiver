# Vendored rust-airplay

## Purpose

- Modified copy of the `rust-airplay` 0.3.2 crate (crates.io), selected through `[patch.crates-io]` in the root `Cargo.toml`, with the PIN/SRP pairing flow removed. The receiver app runs it open with no password.

- Root owns the Cargo patch entry, `Cargo.lock`, and user-facing receiver behavior.

## Local Contracts

- Upstream API otherwise stays call-compatible with 0.3.2; root code uses `rust_airplay::Config` and `Receiver` like an ordinary dependency.
- PIN/SRP removal local patch surface:
  - `/pair-pin-start` and `/pair-setup-pin` are not routed; `PinMode`, `Config::on_pin`, `PinCallback`, `src/srp.rs`, PIN/SRP pairing state and key derivation, and the PIN-verified auth/session gate are removed.
  - `DEFAULT_FEATURES` leaves bit 27 clear; `_airplay._tcp` and `_raop._tcp` advertise `Protection::None` or `Protection::Password` only; `Protection::Pin`, `RAOP_SF_PIN`, and PIN TXT fields are removed.
  - `/pair-setup` (legacy public-key reply) and `/pair-verify` remain.
- Retained password-challenge patch (present for provenance/API compatibility, unused by the app):
  - `PasswordChallengeCallback = Arc<dyn Fn(bool) -> Option<String> + Send + Sync>` re-exported from `server::pairing` and `server`; the flag is true only when a new pairing attempt (or repeated failed challenges) should rotate the password.
  - `Config::on_password_challenge: Option<PasswordChallengeCallback>`; `receiver/serve.rs` applies it through `PairingState::with_password_challenge`.
  - `PairingState::password` is `Mutex<Option<Vec<u8>>>`; `password_attempt` is a receiver-wide `PasswordAttempt` (active flag, challenge count, up to eight issued digest nonces) so a retry can arrive on another connection and nonces are consumed once.
  - `PairingState::prepare_password_challenge(new_attempt_allowed)` issues the hex nonce, calls the callback with `fresh`, installs the returned password, resets failure/lockout only on a fresh code, and records the nonce. `SETUP` passes true; `SET_PARAMETER`, `GET_PARAMETER`, and `FLUSH` pass false.
  - `PairingState::verify_password_challenge(method, authorization)` checks and consumes a matching issued nonce on any connection, verifies the digest against the current password, and ends the attempt on success. The route handlers no longer keep a per-connection digest nonce.
- Never import anything from `/SOURCE`; upstream provenance belongs in root `THIRD_PARTY_NOTICES.md` and the crate's own notices.
- Do not add dependencies to the vendored crate `Cargo.toml` beyond upstream.

## Work Guidance

- Keep the patch minimal and document new local deltas in root `THIRD_PARTY_NOTICES.md` and here.
- Keep the root app open (no password) so clients connect without a credential prompt.
- Keep password attempt state and digest nonces receiver-wide, not per connection; do not log or persist secrets.
- Upstream docs under `vendor/rust-airplay/docs` describe upstream 0.3.2 behavior except for the removed PIN/SRP flow; this file and root docs control local behavior.
- Do not run upstream formatters or restructure the crate; format root code with `cargo fmt --all`.

## Verification

- Root checks build and test the patched crate: `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`.

## Child DOX Index

- None.
