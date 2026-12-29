# Third-party notices

AirPlay Receiver is licensed under GPL-3.0-or-later (see `LICENSE`).
Source: https://github.com/jotaroxyz/airplay-receiver

## rust-airplay 0.3.2

License: GPL-3.0-or-later. https://crates.io/crates/rust-airplay

This repository vendors a modified copy at `vendor/rust-airplay` from the 0.3.2 crate
(`[patch.crates-io]` in `Cargo.toml`). Local changes remove the PIN/SRP pairing flow and its
public configuration (`/pair-pin-start`, `/pair-setup-pin`, `src/srp.rs`, `PinMode`,
`Config::on_pin`, `PairingState` PIN state and callbacks) and its unused `sha1`, `num-bigint`,
and `num-traits` dependencies, leaving the receiver open by default. The password-challenge
callback and receiver-wide digest attempt state patch remains present but is unused
(`Config::on_password_challenge`, `PairingState::with_password_challenge`,
`prepare_password_challenge`, `verify_password_challenge` in `src/receiver/config.rs`,
`src/receiver/serve.rs`, `src/server/pairing/state.rs`,
`src/server/handlers/routes/setup.rs`, and `src/server/handlers/routes/mod.rs`); the rest is
upstream 0.3.2, including its notices below.

rust-airplay includes translations of earlier free-software sources; the original notices are
retained:

- FairPlay framing constants, PlayFair table assets and FairPlay transforms are translations
  from `modified_md5.c`, `playfair.c`, `sap_hash.c`, `omg_hax.h` and `hand_garble.c` in
  `lib/playfair` of UxPlay: EstebanKubata, PlayFair, GPL-3.0.
- `src/fairplay.rs` and `src/fairplay_tables.rs` translate `lib/fairplay_playfair.c` of
  UxPlay: Juho Vähä-Herttua, 2018, LGPL-2.1-or-later. They are distributed under
  GPL-3.0-or-later, which LGPL-2.1-or-later section 3 permits.
- The receiver's wire behaviour was established from an existing GPL AirPlay receiver; that
  reference checkout is not part of the repository history or the published crate.

Other Rust dependencies (tokio, plist, getrandom, mdns-sd, log, and transitive crates) are
MIT and/or Apache-2.0; versions are pinned in `Cargo.lock`.

## OpenH264

openh264 0.9.10 / openh264-sys2 0.9.10 bundle Cisco OpenH264 under BSD-2-Clause:

```text
Copyright (c) 2013, Cisco Systems
All rights reserved.

Redistribution and use in source and binary forms, with or without modification,
are permitted provided that the following conditions are met:

* Redistributions of source code must retain the above copyright notice, this
  list of conditions and the following disclaimer.

* Redistributions in binary form must reproduce the above copyright notice, this
  list of conditions and the following disclaimer in the documentation and/or
  other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR
ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES
(INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES;
LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON
ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```
