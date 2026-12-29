// SPDX-License-Identifier: GPL-3.0-or-later
//! Pairing state of a receiver and of one control connection.
//!
//! [`PairingState`] holds the facts a receiver keeps across connections: the long-term
//! Ed25519 identity and the optional digest password. [`PairingSession`] holds the exchange
//! of one client, next to that connection's FairPlay session.
//!
//! The rules below are deliberate, and each has a test:
//!
//! * Values whose lengths the protocol does not require are validated before use, and a step
//!   whose state is missing answers `470` instead of dereferencing it.
//! * A key exchange that yields an all-zero shared secret is refused: a low-order point would
//!   let a peer derive the keystream without holding a private key.
//! * One connection starts one `/pair-verify` key exchange.

mod session;
mod state;

pub(crate) use session::PairingSession;
#[cfg(test)]
pub(crate) use state::MAX_PASSWORD_FAILURES;
pub use state::{
    OsRandom, PairingState, PasswordChallengeCallback, RandomError, RandomSource,
};

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::crypto::{CryptoError, ed25519_public_key, x25519_public, x25519_shared};
use crate::pairing::{
    ED25519_KEY_SIZE, PAIRING_SIG_SIZE, X25519_KEY_SIZE, decrypt_pair_verify_signature,
    encrypt_pair_verify_signature, verify_pair_signature,
};

/// Lower-case hexadecimal, for diagnostics that must not carry raw key bytes.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Why a pairing request was refused.
///
/// The control service answers every variant with `470 Client Authentication
/// Failure` and no body, the status the protocol uses for a failed pairing step
/// No variant carries key
/// material, so an error can be logged.
#[derive(Debug)]
pub enum PairingError {
    /// A value had a length this crate does not accept.
    InvalidLength(&'static str),
    /// No digest password is configured.
    PasswordUnavailable,
    /// A signature did not verify.
    AuthenticationFailed,
    /// The random source could not produce bytes.
    Random,
    /// A cryptographic primitive refused its input.
    Crypto(CryptoError),
}

impl PairingError {
    /// Status code the protocol answers a failed pairing step with.
    pub fn status(&self) -> u16 {
        470
    }

    /// Reason phrase that belongs to [`PairingError::status`].
    pub fn reason(&self) -> &'static str {
        "Client Authentication Failure"
    }
}

impl fmt::Display for PairingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLength(what) => write!(formatter, "invalid length of {what}"),
            Self::PasswordUnavailable => formatter.write_str("no password is configured"),
            Self::AuthenticationFailed => formatter.write_str("client authentication failed"),
            Self::Random => formatter.write_str("the random source failed"),
            Self::Crypto(error) => write!(formatter, "cryptographic primitive refused: {error}"),
        }
    }
}

impl std::error::Error for PairingError {}

/// What the control service answers a pairing request with.
pub(crate) enum PairingReply {
    /// Add nothing to the default `200 OK`: the answer the protocol gives when a
    /// step has nothing to say, for example when a client should fall back to
    /// the legacy setup (, `:447-450`,
    /// `:474-476`).
    Silence,
    /// Opaque body with `Content-Type: application/octet-stream`.
    Octets(Vec<u8>),
    /// `200 OK` with nothing added, after which the connection is closed
    Disconnect,
}

/// What one connection established before it asked for a media session.
///
/// The levels are evidence, not permissions: even [`SessionAuth::Verified`] only
/// proves that the peer holds the keys it presented, so a caller that needs an
/// access decision asks the password gate of `SETUP`.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionAuth {
    /// The connection authenticated nothing.
    None,
    /// `/pair-setup` completed; that flow authenticates neither side
    LegacySetup,
    /// The client signed the key exchange, so `/pair-verify` finished here.
    Verified,
}

/// Lifecycle of one connection's pairing exchange, the port of the status values
/// of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    /// Nothing is set up on this connection.
    Initial,
    /// A setup step completed, so `/pair-verify` may start here.
    Setup,
    /// The first `/pair-verify` step completed.
    Handshake,
    /// `/pair-verify` verified the client on this connection.
    Finished,
}

impl Status {
    /// Whether `/pair-verify` may start, the inverse of the protocol's
    /// `pairing_session_check_handshake_status`.
    fn allows_handshake(self) -> bool {
        matches!(self, Self::Setup | Self::Handshake)
    }
}

#[cfg(test)]
mod tests;
