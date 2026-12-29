// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the pairing service.
use super::*;
use crate::crypto::{Aes128CtrState, ed25519_sign, ed25519_verify};
use crate::pairing::derive_pair_verify_keys;

/// Identity seed of the receiver under test.
const IDENTITY_SEED: [u8; 32] = [0x5a; 32];

/// Deterministic random source: it repeats a fixed byte sequence, so every
/// value a test sees is reproducible.
struct FixedRandom {
    next: u8,
}

impl FixedRandom {
    fn new() -> Self {
        Self { next: 1 }
    }
}

impl RandomSource for FixedRandom {
    fn fill(&mut self, output: &mut [u8]) -> Result<(), RandomError> {
        for byte in output.iter_mut() {
            *byte = self.next;
            self.next = self.next.wrapping_add(1);
        }
        Ok(())
    }
}

fn state() -> Arc<PairingState> {
    Arc::new(PairingState::with_random(
        IDENTITY_SEED,
        Box::new(FixedRandom::new()),
    ))
}

fn body_of(reply: &PairingReply) -> &[u8] {
    match reply {
        PairingReply::Octets(body) => body,
        _ => panic!("expected an opaque body"),
    }
}

#[test]
fn pair_setup_answers_the_public_key_only_for_the_right_length() {
    let shared = state();
    let mut session = PairingSession::new(Arc::clone(&shared));
    // The protocol ignores the content of the body and only checks its length.
    let reply = session.setup(&[0u8; 32]).expect("legacy setup");
    assert_eq!(body_of(&reply), shared.identity_public());
    assert_eq!(session.status, Status::Setup);

    let mut session = PairingSession::new(Arc::clone(&shared));
    assert!(matches!(
        session.setup(&[0u8; 31]),
        Ok(PairingReply::Silence)
    ));
}

/// Client side of `/pair-verify`: keys the test controls, so the harness
/// never uses the function under test to build its own input.
struct VerifyClient {
    private: [u8; 32],
    public: [u8; 32],
    identity_seed: [u8; 32],
    identity_public: [u8; 32],
}

impl VerifyClient {
    fn new() -> Self {
        let private = [0x21u8; 32];
        let identity_seed = [0x33u8; 32];
        Self {
            public: x25519_public(&private),
            private,
            identity_seed,
            identity_public: ed25519_public_key(&identity_seed),
        }
    }

    /// Step 1 body: a four-byte mode, the client key exchange key and the
    /// client's public key.
    fn handshake_body(&self) -> Vec<u8> {
        let mut body = vec![1u8, 0, 0, 0];
        body.extend_from_slice(&self.public);
        body.extend_from_slice(&self.identity_public);
        body
    }

    /// Decrypts the reply of step 1 and checks the receiver's signature.
    fn verify_server(&self, reply: &[u8], receiver_public: &[u8; 32]) -> Result<(), ()> {
        let server_ecdh: [u8; 32] = reply[..32].try_into().map_err(|_| ())?;
        let mut signature: [u8; 64] = reply[32..].try_into().map_err(|_| ())?;
        let shared = x25519_shared(&self.private, &server_ecdh);
        let keys = derive_pair_verify_keys(&shared);
        let mut cipher = Aes128CtrState::new(&keys.key, &keys.iv).map_err(|_| ())?;
        cipher.apply(&mut signature);
        let message = [server_ecdh, self.public].concat();
        ed25519_verify(receiver_public, &message, &signature)
            .then_some(())
            .ok_or(())
    }

    /// Body of step 2, signing the transcript and using the second block of
    /// the shared keystream.
    fn finish_body(&self, reply: &[u8]) -> Vec<u8> {
        let server_ecdh: [u8; 32] = reply[..32].try_into().expect("server key");
        let shared = x25519_shared(&self.private, &server_ecdh);
        let keys = derive_pair_verify_keys(&shared);
        let mut signature = ed25519_sign(&self.identity_seed, &[self.public, server_ecdh].concat());
        let mut cipher = Aes128CtrState::new(&keys.key, &keys.iv).expect("key and iv");
        let mut discarded = [0u8; 64];
        cipher.apply(&mut discarded);
        cipher.apply(&mut signature);
        let mut body = vec![0u8, 0, 0, 0];
        body.extend_from_slice(&signature);
        body
    }
}

#[test]
fn pair_verify_handshakes_and_finishes() {
    let shared = state();
    let mut session = PairingSession::new(Arc::clone(&shared));
    // Legacy setup puts the connection into the state pair-verify needs,
    // which is also how the protocol lets a client verify the receiver.
    session.setup(&[0u8; 32]).expect("setup");

    let client = VerifyClient::new();
    let reply = session.verify(&client.handshake_body()).expect("handshake");
    let body = body_of(&reply).to_vec();
    assert_eq!(body.len(), 96);
    client
        .verify_server(&body, &shared.identity_public())
        .expect("the receiver's signature must verify");
    assert_eq!(session.status, Status::Handshake);

    let finish = client.finish_body(&body);
    assert!(matches!(
        session.verify(&finish),
        Ok(PairingReply::Octets(ref body)) if body.is_empty()
    ));
    assert_eq!(session.status, Status::Finished);
}

#[test]
fn pair_verify_refuses_a_bad_signature_and_keeps_its_shape() {
    let shared = state();
    let mut session = PairingSession::new(Arc::clone(&shared));
    session.setup(&[0u8; 32]).expect("setup");
    let client = VerifyClient::new();
    let reply = session.verify(&client.handshake_body()).expect("handshake");
    let body = body_of(&reply).to_vec();

    let mut finish = client.finish_body(&body);
    finish[10] ^= 0x01;
    assert!(matches!(
        session.verify(&finish),
        Ok(PairingReply::Disconnect)
    ));

    // Wrong lengths and unknown steps answer with the default reply.
    let mut session = PairingSession::new(Arc::clone(&shared));
    session.setup(&[0u8; 32]).expect("setup");
    assert!(matches!(
        session.verify(&[1, 0, 0]),
        Ok(PairingReply::Silence)
    ));
    // A body of the wrong length and an unknown mode both fall through to
    // the default reply, which the protocol's `switch` has no default for.
    assert!(matches!(
        session.verify(&[1u8; 67]),
        Ok(PairingReply::Silence)
    ));
    assert!(matches!(
        session.verify(&[2u8; 68]),
        Ok(PairingReply::Silence)
    ));
    assert!(matches!(
        session.verify(&[3u8; 68]),
        Ok(PairingReply::Silence)
    ));
}

#[test]
fn pair_verify_without_setup_falls_back_to_the_legacy_setup() {
    let mut session = PairingSession::new(state());
    assert!(matches!(
        session.verify(&[1u8; 68]),
        Ok(PairingReply::Silence)
    ));
}

#[test]
fn a_password_lockout_is_a_window_not_a_permanent_stop() {
    let state = PairingState::new(IDENTITY_SEED)
        .with_password("secret")
        .with_password_lockout(std::time::Duration::from_millis(20));
    let authorization = |offered: &str| crate::pairing::DigestAuthorization {
        username: "client".to_owned(),
        realm: "raop".to_owned(),
        nonce: "0123456789abcdef".to_owned(),
        uri: "/stream".to_owned(),
        response: crate::pairing::digest_auth_response(
            "SETUP",
            "client",
            "raop",
            offered,
            "0123456789abcdef",
            "/stream",
            None,
            None,
            None,
        ),
        qop: None,
        nonce_count: None,
        client_nonce: None,
    };
    let wrong = authorization("wrong");
    for _ in 0..MAX_PASSWORD_FAILURES {
        assert!(state.verify_password_digest("SETUP", &wrong).is_err());
    }
    // Inside the window, even the right password is refused.
    assert!(
        state
            .verify_password_digest("SETUP", &authorization("secret"))
            .is_err()
    );
    assert_eq!(state.password_failures(), MAX_PASSWORD_FAILURES);
    std::thread::sleep(std::time::Duration::from_millis(30));
    // After the window a correct password works again and the count is cleared.
    assert!(
        state
            .verify_password_digest("SETUP", &authorization("secret"))
            .is_ok()
    );
    assert_eq!(state.password_failures(), 0);
}

#[test]
fn session_keys_are_handed_out_only_once_and_only_after_verification() {
    let shared = state();
    let mut session = PairingSession::new(Arc::clone(&shared));
    let client = VerifyClient::new();

    // Nothing on this connection, nothing to hand out.
    assert_eq!(session.authentication(), SessionAuth::None);
    assert!(session.take_session_keys().is_none());

    // The legacy setup opens the verify path but authenticates nobody, so it
    // still must not produce stream material.
    session.setup(&[0u8; 32]).expect("setup");
    assert_eq!(session.authentication(), SessionAuth::LegacySetup);
    assert!(session.take_session_keys().is_none());

    // A started key exchange is not a finished one.
    let reply = session.verify(&client.handshake_body()).expect("handshake");
    let body = body_of(&reply).to_vec();
    assert!(session.take_session_keys().is_none());

    let finish = client.finish_body(&body);
    assert!(matches!(
        session.verify(&finish),
        Ok(PairingReply::Octets(_))
    ));
    assert_eq!(session.authentication(), SessionAuth::Verified);
    let keys = session.take_session_keys().expect("verified session");
    assert_eq!(
        keys.ecdh_secret,
        airplay_core_shared_secret(&client, &body),
        "the material is the shared secret of this connection's exchange"
    );
    // Handed out once: a second media session cannot reuse it.
    assert!(session.take_session_keys().is_none());
}

/// Shared secret of the test client's exchange, computed from the client's
/// private key and the receiver's public key.
fn airplay_core_shared_secret(client: &VerifyClient, reply: &[u8]) -> [u8; X25519_KEY_SIZE] {
    let server_ecdh: [u8; X25519_KEY_SIZE] = reply[..32].try_into().expect("server key");
    x25519_shared(&client.private, &server_ecdh)
}

#[test]
fn pair_verify_starts_one_key_exchange_per_connection() {
    let shared = state();
    let mut session = PairingSession::new(Arc::clone(&shared));
    session.setup(&[0u8; 32]).expect("setup");
    let client = VerifyClient::new();
    let reply = session.verify(&client.handshake_body()).expect("handshake");
    assert_eq!(body_of(&reply).len(), 96);

    // A second key exchange would replace the keys this connection already
    // agreed on, so it is refused.
    assert!(matches!(
        session.verify(&client.handshake_body()),
        Ok(PairingReply::Silence)
    ));
    assert_eq!(session.status, Status::Handshake);
}

#[test]
fn pair_verify_refuses_a_low_order_key_exchange_key() {
    let shared = state();
    let mut session = PairingSession::new(Arc::clone(&shared));
    session.setup(&[0u8; 32]).expect("setup");
    let mut body = vec![1u8, 0, 0, 0];
    body.extend_from_slice(&[0u8; 32]);
    body.extend_from_slice(&ed25519_public_key(&[0x33; 32]));
    assert!(matches!(
        session.verify(&body),
        Err(PairingError::AuthenticationFailed)
    ));
}

#[test]
fn debug_output_carries_no_key_material() {
    let shared = state();
    let session = PairingSession::new(Arc::clone(&shared));
    let session_text = format!("{session:?}");
    let state_text = format!("{shared:?}");
    assert!(state_text.contains("identity_public"));
    assert!(!state_text.contains(&hex(&IDENTITY_SEED)));
    assert!(!session_text.contains(&hex(&IDENTITY_SEED)));
    assert!(session_text.contains("Initial"));
    let error = PairingError::AuthenticationFailed.to_string();
    assert!(!error.contains(&hex(&IDENTITY_SEED)));
}
