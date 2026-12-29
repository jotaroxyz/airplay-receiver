// SPDX-License-Identifier: GPL-3.0-or-later
//! `/pair-setup` and `/pair-verify` handling.

use crate::control::RouteReply;
use crate::server::pairing::{PairingError, PairingReply, PairingSession};

use super::RouteHandlers;
use super::helpers::octet_stream;

impl RouteHandlers {
    /// Runs one pairing step on this connection's session.
    ///
    /// Without a [`PairingState`] the route stays unimplemented, which is what
    /// the control layer reports for a route the protocol serves and this crate does
    /// not.
    pub(super) fn pairing_reply(
        &mut self,
        step: impl FnOnce(&mut PairingSession) -> Result<PairingReply, PairingError>,
    ) -> RouteReply {
        let Some(session) = self.pairing.as_mut() else {
            return RouteReply::not_implemented();
        };
        match step(session) {
            Ok(PairingReply::Silence) => RouteReply::ok(),
            Ok(PairingReply::Octets(body)) => octet_stream(body),
            //: the default reply without a content
            // type, and the connection is closed afterwards.
            Ok(PairingReply::Disconnect) => RouteReply::ok().closing(),
            Err(error) => RouteReply::new(error.status(), error.reason()),
        }
    }

}
