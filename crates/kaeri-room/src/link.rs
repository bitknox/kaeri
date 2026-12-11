//! What the engine sends to a room and hears from it, whichever transport carries it: the relay
//! pool over Nostr, or the in-process fake (feature `testing`). Bodies go out whole; sealing,
//! padding, relays and dedupe are the transport's.

use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};

use tokio::sync::mpsc;

use crate::wire::{Body, Mid};

/// One relay as this device finds it.
#[derive(Debug, Clone, PartialEq)]
pub struct RelayState {
    pub url: String,
    pub healthy: bool,
    pub rtt_ms: Option<u32>,
}

/// What the transport hears.
#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// An event from anyone, this device's own echo included (the first copy only).
    Body(Box<Body>),
    /// An event sealed with the room's retired key, still heard for a while after a rekey so
    /// what members said before they switched isn't lost. It admits no one: the engine takes it
    /// only from a member present here, and never a Hello or a sync ask or answer (an old
    /// invite's joiner would be let in, answered on a key it can't read, and waited for).
    Retired(Box<Body>),
    /// Someone this device never met moved the room to a new key, not given to this device: a
    /// joiner by an old invite hears the rekey that replaced it.
    KeyReplaced,
    /// How many relays are up, after any change.
    Up { relays_up: u32 },
    /// Each relay's health, after any change.
    Relays(Vec<RelayState>),
    /// The background status reached a relay, or the wait for it ran out.
    Flushed,
    /// Testing only: treat `mid` as heard from `ms` earlier than it was, so a scene can show
    /// Reconnecting without waiting 40 s.
    Backdate { mid: Mid, ms: i64 },
    /// Testing only: this device's own player is in `s`, begun `ms_ago`, on `ep` (the room's
    /// when `None`), `behind` seconds behind the room. For scenes of the device's own states.
    /// With `hold`, the pose stands against the device's own player's reports until the next
    /// pose: the scene shows the state it poses whatever the app's player does.
    Pose {
        s: crate::wire::StateCode,
        ms_ago: i64,
        ep: Option<crate::wire::Ep>,
        behind: Option<f64>,
        ue: bool,
        hold: bool,
    },
}

/// What the engine sends.
#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    Body(Body),
    /// Move to a new key epoch: new tag, new keys, same relays.
    Rekey([u8; 16]),
    /// Send the background status and say [`Heard::Flushed`].
    Flush(Body),
    /// Close and open every socket again (foreground, a network change).
    Refresh,
    /// Use these relays.
    Relays(Vec<String>),
}

/// A room's connection.
pub struct Link {
    pub out: mpsc::UnboundedSender<Out>,
    pub heard: mpsc::UnboundedReceiver<Heard>,
    /// The relays in use.
    pub relays: Vec<String>,
    /// This join's session key: it signs every event, and seals and opens pairwise payloads.
    pub session: Arc<crate::keys::Session>,
    /// The room id the link opened with, which identity proofs name.
    pub room_id: [u8; 16],
    /// The clock correction from the relays, ms.
    pub offset: Arc<AtomicI64>,
}

impl Link {
    /// This device's corrected clock, from its local `now`.
    pub fn corrected(&self, now: i64) -> i64 {
        now + self.offset.load(Ordering::Relaxed)
    }
}

/// Why a room can't be reached.
#[derive(Debug, Clone, PartialEq)]
pub enum Unreachable {
    /// None of the relays answered.
    NoRelay,
}

/// The relays a new room uses: the settings' list, or the built-in defaults. A testing build's
/// fake room puts its own in front of both, so nothing reaches a public relay.
pub fn relays_for_new_room(chosen: &[String], defaults: &[&str]) -> Vec<String> {
    #[cfg(any(test, feature = "testing"))]
    if let Some(fake) = crate::fake::relays() {
        return fake;
    }
    if chosen.is_empty() {
        defaults.iter().map(|r| (*r).to_owned()).collect()
    } else {
        chosen.to_vec()
    }
}

/// Connect to the room with `secret` on `relays`, or on `spares` when none of those answers.
pub async fn open(
    secret: [u8; 16],
    relays: Vec<String>,
    spares: Vec<String>,
) -> Result<Link, Unreachable> {
    #[cfg(any(test, feature = "testing"))]
    if let Some(link) = crate::fake::open(secret, &relays) {
        return link;
    }
    crate::pool::open_with(
        secret,
        relays,
        crate::pool::Options { spares, ..Default::default() },
    )
    .await
}
