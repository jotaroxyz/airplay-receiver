// SPDX-License-Identifier: GPL-3.0-or-later
//! Receiver-wide pairing state: identity and password lockout.

use super::*;

/// Refused password digests a receiver tolerates before it stops answering
/// challenges.
///
/// The protocol keeps counting and, in its random-password mode, hands out a new
/// password once the count is reached;
/// a configured password cannot be rotated like that, so the port stops
/// accepting new attempts on a connection that keeps guessing.
pub const MAX_PASSWORD_FAILURES: u32 = 5;

/// How long password attempts are refused after the failure bound is reached.
///
/// A permanent lockout would let one unauthenticated client disable password-protected
/// `SETUP` for as long as the process runs, and a password cannot be rotated the way a
/// random one can. A bounded window keeps guessing expensive without handing that lever
/// to anyone on the network.
pub const PASSWORD_LOCKOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Refused digests, and the moment this receiver is willing to answer one again.
#[derive(Debug, Default)]
struct PasswordFailures {
    count: u32,
    blocked_until: Option<std::time::Instant>,
}

/// Secret bytes a pairing exchange needs.
///
/// Every use of randomness in pairing goes through this trait — the password nonce
/// and the X25519 ephemeral key — so a test can drive the protocol deterministically.
/// An implementation must be a cryptographically secure generator.
pub trait RandomSource: Send {
    /// Fills `output` completely, or reports that it cannot.
    ///
    /// # Errors
    ///
    /// Returns [`RandomError`] when no secure bytes could be produced.
    fn fill(&mut self, output: &mut [u8]) -> Result<(), RandomError>;
}

/// Why no random bytes could be produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RandomError;

impl fmt::Display for RandomError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("the random source failed")
    }
}

impl std::error::Error for RandomError {}

/// Random source backed by the operating system.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsRandom;

impl RandomSource for OsRandom {
    fn fill(&mut self, output: &mut [u8]) -> Result<(), RandomError> {
        getrandom::getrandom(output).map_err(|_| RandomError)
    }
}

/// Draws the digest password when a protected request is challenged.
///
/// The flag is true when a new pairing attempt starts (or the current attempt used
/// up its chances), so the receiver should draw a fresh password. When false the
/// attempt is continuing: return the current password (or `None` to keep it) and
/// only refresh any prompt. Returning `None` keeps the current password.
pub type PasswordChallengeCallback = Arc<dyn Fn(bool) -> Option<String> + Send + Sync>;

/// Challenges allowed in one pairing attempt before a fresh password is drawn.
const MAX_PASSWORD_CHALLENGE_ATTEMPTS: u32 = 3;

/// Unused digest nonces kept while an attempt is in flight.
const MAX_ISSUED_NONCES: usize = 8;

/// Receiver-wide progress through one pairing attempt.
///
/// AirPlay clients may send the digest on a new connection after a challenge and
/// may retry a rejected digest, so the nonce and the code have to outlive one TCP
/// connection. Keeping several issued nonces accepts a retry that picked an earlier
/// challenge while still refusing replayed digests after they were used.
#[derive(Debug, Default)]
struct PasswordAttempt {
    active: bool,
    challenges: u32,
    nonces: std::collections::VecDeque<String>,
}

/// Receiver-wide pairing state, shared by the handlers of every connection.
///
/// A caller creates one value, shares it with the handler factory and keeps it
/// for the lifetime of the receiver: the long-term identity is what a client
/// caches, so a receiver that changes it has to be paired again
pub struct PairingState {
    pub(super) identity_seed: [u8; ED25519_KEY_SIZE],
    identity_public: [u8; ED25519_KEY_SIZE],
    password: Mutex<Option<Vec<u8>>>,
    password_challenge: Option<PasswordChallengeCallback>,
    password_attempt: Mutex<PasswordAttempt>,
    password_failures: Mutex<PasswordFailures>,
    password_lockout: std::time::Duration,
    random: Mutex<Box<dyn RandomSource>>,
}

impl PairingState {
    /// Creates receiver state for `identity_seed`, using the operating system as
    /// the random source.
    pub fn new(identity_seed: [u8; ED25519_KEY_SIZE]) -> Self {
        Self::with_random(identity_seed, Box::new(OsRandom))
    }

    /// Creates receiver state with an explicit random source.
    pub fn with_random(
        identity_seed: [u8; ED25519_KEY_SIZE],
        random: Box<dyn RandomSource>,
    ) -> Self {
        Self {
            identity_seed,
            identity_public: ed25519_public_key(&identity_seed),
            password: Mutex::new(None),
            password_challenge: None,
            password_attempt: Mutex::new(PasswordAttempt::default()),
            password_failures: Mutex::new(PasswordFailures::default()),
            password_lockout: PASSWORD_LOCKOUT,
            random: Mutex::new(random),
        }
    }

    /// Sets the password a client has to authenticate with before `SETUP`.
    ///
    /// The protocol gets the same value from its `-pw` option and asks for it with
    /// an RFC 2617 digest challenge.
    /// A receiver without a password answers `SETUP` without a challenge, which
    /// is what an AirPlay 1 client expects when nothing is protected.
    pub fn with_password(mut self, password: impl Into<Vec<u8>>) -> Self {
        self.password = Mutex::new(Some(password.into()));
        self
    }

    /// Sets the callback that draws the password when a protected request is challenged.
    ///
    /// This is how a receiver rotates a per-attempt password (for example a six-digit
    /// pairing code). The callback is told whether a new pairing attempt starts; within
    /// one attempt the same code is kept across re-challenges and digest retries so a
    /// client can resubmit it on the same or a new connection. It applies only when a
    /// password is configured.
    pub fn with_password_challenge(mut self, callback: PasswordChallengeCallback) -> Self {
        self.password_challenge = Some(callback);
        self
    }

    /// Issues a digest challenge, rotating the password only when a new attempt starts.
    ///
    /// `new_attempt_allowed` is true for `SETUP` and false for routes that only guard an
    /// existing session. The returned nonce is hex-encoded and accepted by
    /// [`Self::verify_password_challenge`] from any connection until used.
    ///
    /// # Errors
    ///
    /// Returns [`PairingError::Random`] when no nonce could be drawn.
    pub(crate) fn prepare_password_challenge(
        &self,
        new_attempt_allowed: bool,
    ) -> Result<String, PairingError> {
        let mut nonce = [0u8; 16];
        self.fill_random(&mut nonce)?;
        let nonce: String = nonce.iter().map(|byte| format!("{byte:02x}")).collect();
        let mut attempt = self.guard(&self.password_attempt);
        let failures = self.guard(&self.password_failures).count;
        let fresh = new_attempt_allowed
            && (!attempt.active
                || failures >= MAX_PASSWORD_CHALLENGE_ATTEMPTS
                || attempt.challenges >= MAX_PASSWORD_CHALLENGE_ATTEMPTS);
        log::info!(
            "pairing   challenge ({})",
            if fresh { "fresh code" } else { "current code" }
        );
        if let Some(draw) = &self.password_challenge
            && let Some(password) = draw(fresh)
        {
            let mut slot = self.guard(&self.password);
            if slot.is_some() {
                *slot = Some(password.into_bytes());
                if fresh {
                    let mut failures = self.guard(&self.password_failures);
                    failures.count = 0;
                    failures.blocked_until = None;
                }
            }
        }
        if fresh {
            attempt.challenges = 0;
            attempt.nonces.clear();
        }
        if new_attempt_allowed {
            attempt.active = true;
            attempt.challenges = attempt.challenges.saturating_add(1);
        }
        attempt.nonces.push_back(nonce.clone());
        while attempt.nonces.len() > MAX_ISSUED_NONCES {
            attempt.nonces.pop_front();
        }
        Ok(nonce)
    }

    /// Checks a digest against an issued nonce and the current password.
    ///
    /// A matching nonce is consumed whether or not the password is right, so a digest
    /// cannot be replayed. A successful check ends the attempt; the next challenge
    /// starts a fresh one.
    pub(crate) fn verify_password_challenge(
        &self,
        method: &str,
        authorization: &crate::pairing::DigestAuthorization,
    ) -> Result<(), PairingError> {
        let nonce_matches = {
            let mut attempt = self.guard(&self.password_attempt);
            let position = attempt
                .nonces
                .iter()
                .position(|issued| issued.eq_ignore_ascii_case(&authorization.nonce));
            match position {
                Some(index) => {
                    attempt.nonces.remove(index);
                    true
                }
                None => false,
            }
        };
        if !nonce_matches {
            log::info!("pairing   rejected: unknown or reused nonce");
            return Err(PairingError::AuthenticationFailed);
        }
        match self.verify_password_digest(method, authorization) {
            Ok(()) => {
                let mut attempt = self.guard(&self.password_attempt);
                attempt.active = false;
                attempt.challenges = 0;
                attempt.nonces.clear();
                log::info!("pairing   accepted");
                Ok(())
            }
            Err(error) => {
                log::info!("pairing   rejected: wrong password");
                Err(error)
            }
        }
    }

    /// Sets how long password attempts are refused after the failure bound.
    ///
    /// The default is 30 seconds. A test shortens it; a receiver on a hostile
    /// network may lengthen it, at the cost of a longer window in which a legitimate
    /// client cannot get in after an attack.
    pub fn with_password_lockout(mut self, window: std::time::Duration) -> Self {
        self.password_lockout = window;
        self
    }

    /// Whether a password was configured.
    pub fn has_password(&self) -> bool {
        self.guard(&self.password).is_some()
    }

    /// Failures a password may collect before this receiver stops answering
    /// challenges for new attempts.
    ///
    /// The protocol counts the same events; the bound and the shared counter are the
    /// port's own, so guessing a password costs attempts across all connections.
    pub fn password_failures(&self) -> u32 {
        self.guard(&self.password_failures).count
    }

    /// Checks an RFC 2617 digest against the configured password.
    ///
    /// # Errors
    ///
    /// Returns [`PairingError::PasswordUnavailable`] when no password is configured,
    /// and [`PairingError::AuthenticationFailed`] once the failure bound is
    /// reached, so a caller answers `401` in both cases. The bound is a lockout
    /// window rather than a permanent stop: when the window has passed, the next
    /// attempt is checked normally, so an attack cannot disable a password-protected
    /// receiver for the life of the process.
    pub(crate) fn verify_password_digest(
        &self,
        method: &str,
        authorization: &crate::pairing::DigestAuthorization,
    ) -> Result<(), PairingError> {
        let Some(password) = self.guard(&self.password).clone() else {
            return Err(PairingError::PasswordUnavailable);
        };
        let mut failures = self.guard(&self.password_failures);
        let now = std::time::Instant::now();
        if let Some(until) = failures.blocked_until {
            if now < until {
                return Err(PairingError::AuthenticationFailed);
            }
            failures.count = 0;
            failures.blocked_until = None;
        }
        if failures.count >= MAX_PASSWORD_FAILURES {
            failures.blocked_until = Some(now + self.password_lockout);
            return Err(PairingError::AuthenticationFailed);
        }
        let password = String::from_utf8_lossy(&password);
        let expected = crate::pairing::digest_auth_response(
            method,
            &authorization.username,
            &authorization.realm,
            &password,
            &authorization.nonce,
            &authorization.uri,
            authorization.qop.as_deref(),
            authorization.nonce_count.as_deref(),
            authorization.client_nonce.as_deref(),
        );
        if crate::pairing::constant_time_eq(expected.as_bytes(), authorization.response.as_bytes())
        {
            failures.count = 0;
            failures.blocked_until = None;
            Ok(())
        } else {
            failures.count += 1;
            if failures.count >= MAX_PASSWORD_FAILURES {
                failures.blocked_until = Some(now + self.password_lockout);
            }
            Err(PairingError::AuthenticationFailed)
        }
    }

    /// Fills `output` from the random source, for a caller that needs bytes this
    /// state owns instead of its own source.
    pub(crate) fn fill_random(&self, output: &mut [u8]) -> Result<(), PairingError> {
        self.guard(&self.random)
            .fill(output)
            .map_err(|_| PairingError::Random)
    }

    /// Public key of the receiver's long-term pairing identity.
    ///
    /// This is the `pk` of `/info` and the key every client authenticates the
    /// receiver with, so a caller has to keep it stable across restarts.
    pub fn identity_public(&self) -> [u8; ED25519_KEY_SIZE] {
        self.identity_public
    }

    /// Locks `mutex`, recovering from a poisoned lock.
    ///
    /// A panic in a handler must not turn every later request into a panic, and
    /// none of the values here can be left inconsistent: they are single
    /// integers and options.
    fn guard<'a, T>(&self, mutex: &'a Mutex<T>) -> MutexGuard<'a, T> {
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl fmt::Debug for PairingState {
    /// Describes the receiver without printing its private seed.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PairingState")
            .field("identity_public", &hex(&self.identity_public))
            .finish_non_exhaustive()
    }
}

impl Drop for PairingState {
    /// Overwrites the identity seed when the receiver goes away.
    ///
    /// Best effort by design: it clears the copy this value owns, not whatever a
    /// crashing dump or a swapped-out page may still hold.
    fn drop(&mut self) {
        self.identity_seed.fill(0);
    }
}
