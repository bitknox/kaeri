//! The room: watching together with no host, over end-to-end encrypted Nostr rooms.
//!
//! - [`wire`]: the body every event seals: the sender's status and one message.
//! - [`room`]: members, statuses, the playhead register, waits and timeouts. Pure, clocked by
//!   the caller.
//! - [`link`]: what the engine sends and hears, whichever transport carries it.
//! - [`limits`]: how much one member says.
//! - [`name`]: the name a member goes by, cleaned the same way wherever it comes from.
//! - `fake` (feature `testing`): an in-process room with scripted members.
//!
//! See `docs/room-protocol.md`.

pub mod clock;
pub mod drift;
pub mod envelope;
#[cfg(any(test, feature = "testing"))]
pub mod fake;
#[cfg(any(test, feature = "testing"))]
pub mod fake_relay;
pub mod keys;
pub mod limits;
pub mod link;
pub mod name;
pub mod pool;
pub mod relay;
pub mod room;
pub mod wire;

pub use limits::SendLimits;

/// The tracing target of the cross-device session's log: each sync step, send, receipt and drop.
pub const SESSION: &str = "kaeri_room::session";

#[cfg(feature = "testing")]
static SESSION_LOG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Turn the session's log on for the rest of the process (with the release relays: the Fixtures
/// apps' cross-device session). Testing builds only.
#[cfg(feature = "testing")]
pub fn testing_session_log() {
    SESSION_LOG.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Whether the room writes the session's log ([`SESSION`]). Never in a release build.
pub fn session_log() -> bool {
    #[cfg(feature = "testing")]
    return SESSION_LOG.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(feature = "testing"))]
    false
}
pub use room::{Happening, Member, Reason, Room, Waited, Word};

/// A stable 64-bit mix of two strings (FNV-1a), for the sync answer's order.
pub(crate) fn mix(a: &str, b: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in a.bytes().chain([0]).chain(b.bytes()) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}
