// SPDX-License-Identifier: GPL-3.0-or-later
//! One connection's pairing exchange.

use super::*;

/// Key material of a connection that finished `/pair-verify`.
///
/// A media session derives its stream keys from these values, so they are only
/// produced for a connection that completed the exchange, and only once
/// ([`PairingSession::take_session_keys`]).
pub(crate) struct SessionKeys {
    /// X25519 shared secret of the connection's key exchange.
    pub(crate) ecdh_secret: [u8; X25519_KEY_SIZE],
    /// Public key the client presented in the verified exchange.
    ///
    /// It is *claimed* rather than proven: the signature only shows that the
    /// peer holds the matching private key.
    pub(crate) client_identity: Option<[u8; ED25519_KEY_SIZE]>,
}

/// Pairing exchange of one connection, the protocol's `raop_conn_t::session`.
///
/// Temporary material — the X25519 key pair and the key the client presented —
/// belongs to the client that opened the connection and is dropped with it.
pub(crate) struct PairingSession {
    shared: Arc<PairingState>,
    pub(super) status: Status,
    pub(super) client_public_key: Option<[u8; ED25519_KEY_SIZE]>,
    ecdh_public: Option<[u8; X25519_KEY_SIZE]>,
    ecdh_client_public: Option<[u8; X25519_KEY_SIZE]>,
    ecdh_shared: Option<[u8; X25519_KEY_SIZE]>,
}

impl PairingSession {
    /// Starts a session on the shared receiver state.
    pub(crate) fn new(shared: Arc<PairingState>) -> Self {
        Self {
            shared,
            status: Status::Initial,
            client_public_key: None,
            ecdh_public: None,
            ecdh_client_public: None,
            ecdh_shared: None,
        }
    }

    /// The receiver-wide state this connection pairs against.
    pub(crate) fn shared(&self) -> &Arc<PairingState> {
        &self.shared
    }

    /// What this connection established, for a caller that has to branch on it.
    pub(crate) fn authentication(&self) -> SessionAuth {
        if self.status == Status::Finished {
            return SessionAuth::Verified;
        }
        if matches!(self.status, Status::Setup | Status::Handshake) {
            return SessionAuth::LegacySetup;
        }
        SessionAuth::None
    }

    /// Takes the key material of a connection that finished `/pair-verify`.
    ///
    /// The material is handed out at most once, and only after the second
    /// `/pair-verify` step verified the client's signature
    /// ( hands it out for any connection
    /// that started a handshake, which this crate deliberately narrows). A caller
    /// that gets `None` has no verified session on this connection and must not
    /// derive stream keys.
    pub(crate) fn take_session_keys(&mut self) -> Option<SessionKeys> {
        if self.status != Status::Finished {
            return None;
        }
        let ecdh_secret = self.ecdh_shared.take()?;
        Some(SessionKeys {
            ecdh_secret,
            client_identity: self.client_public_key,
        })
    }

    /// `/pair-setup`: `raop_handler_pairsetup`.
    ///
    /// The legacy flow carries no secret: the protocol ignores the content of the
    /// 32-byte body and answers with the receiver's public key
    ///, which is why the reply
    /// must not be treated as authentication anywhere.
    pub(crate) fn setup(&mut self, body: &[u8]) -> Result<PairingReply, PairingError> {
        if body.len() != ED25519_KEY_SIZE {
            return Ok(PairingReply::Silence);
        }
        self.status = Status::Setup;
        Ok(PairingReply::Octets(self.shared.identity_public().to_vec()))
    }

    /// `/pair-verify`: `raop_handler_pairverify`.
    pub(crate) fn verify(&mut self, body: &[u8]) -> Result<PairingReply, PairingError> {
        if !self.status.allows_handshake() {
            // The default reply without a body is the client's cue to fall
            // back to `/pair-setup`.
            return Ok(PairingReply::Silence);
        }
        if body.len() < 4 {
            return Ok(PairingReply::Silence);
        }
        match body[0] {
            1 => {
                if self.status != Status::Setup {
                    // One key exchange per connection: a second one would quietly
                    // replace the keys the first one agreed on, which is what the
                    // connection's session material is derived from.
                    return Ok(PairingReply::Silence);
                }
                self.verify_handshake(body)
            }
            0 => self.verify_finish(body),
            _ => Ok(PairingReply::Silence),
        }
    }

    /// First `/pair-verify` step: start the key exchange and sign our key.
    fn verify_handshake(&mut self, body: &[u8]) -> Result<PairingReply, PairingError> {
        if body.len() != 4 + X25519_KEY_SIZE + ED25519_KEY_SIZE {
            return Ok(PairingReply::Silence);
        }
        let client_ecdh = array::<X25519_KEY_SIZE>(&body[4..36], "pair-verify key exchange key")?;
        let client_identity = array::<ED25519_KEY_SIZE>(&body[36..68], "pair-verify client key")?;
        let mut private = [0u8; X25519_KEY_SIZE];
        self.shared.fill_random(&mut private)?;
        let public = x25519_public(&private);
        let shared = x25519_shared(&private, &client_ecdh);
        if shared.iter().all(|byte| *byte == 0) {
            // A low-order public key yields a zero secret, which would let the
            // peer derive the keystream without holding a private key.
            return Err(PairingError::AuthenticationFailed);
        }
        let signature = encrypt_pair_verify_signature(
            &self.shared.identity_seed,
            &public,
            &client_ecdh,
            &shared,
        )
        .map_err(PairingError::Crypto)?;
        self.ecdh_public = Some(public);
        self.ecdh_client_public = Some(client_ecdh);
        self.ecdh_shared = Some(shared);
        self.client_public_key = Some(client_identity);
        self.status = Status::Handshake;
        let mut reply = public.to_vec();
        reply.extend_from_slice(&signature);
        Ok(PairingReply::Octets(reply))
    }

    /// Second `/pair-verify` step: verify the client's signature.
    ///
    /// A signature that does not verify is answered with the default `200 OK`
    /// and closes the connection, which is what the protocol asks its httpd to do
    ///; that reply carries no
    /// content type, unlike the successful one below it.
    fn verify_finish(&mut self, body: &[u8]) -> Result<PairingReply, PairingError> {
        if body.len() != 4 + PAIRING_SIG_SIZE {
            return Ok(PairingReply::Silence);
        }
        let (Some(shared), Some(our_ecdh), Some(client_ecdh), Some(client_identity)) = (
            self.ecdh_shared,
            self.ecdh_public,
            self.ecdh_client_public,
            self.client_public_key,
        ) else {
            return Ok(PairingReply::Disconnect);
        };
        if self.status != Status::Handshake {
            return Ok(PairingReply::Disconnect);
        }
        let encrypted = array::<PAIRING_SIG_SIZE>(&body[4..], "pair-verify signature")?;
        let Ok(signature) = decrypt_pair_verify_signature(&encrypted, &shared) else {
            return Ok(PairingReply::Disconnect);
        };
        if !verify_pair_signature(&signature, &client_ecdh, &our_ecdh, &client_identity) {
            return Ok(PairingReply::Disconnect);
        }
        self.status = Status::Finished;
        Ok(PairingReply::Octets(Vec::new()))
    }
}

impl fmt::Debug for PairingSession {
    /// Describes the exchange without printing key material.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PairingSession")
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

impl Drop for PairingSession {
    /// Overwrites the secret this connection agreed on.
    ///
    /// The same best-effort caveat as [`PairingState`] applies; the point is that
    /// a closed connection does not leave its shared secret in a buffer that a
    /// later connection could reuse.
    fn drop(&mut self) {
        if let Some(secret) = self.ecdh_shared.as_mut() {
            secret.fill(0);
        }
    }
}

/// Fixed-size array from a slice of external input.
fn array<const N: usize>(slice: &[u8], what: &'static str) -> Result<[u8; N], PairingError> {
    slice
        .try_into()
        .map_err(|_| PairingError::InvalidLength(what))
}
