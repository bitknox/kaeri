//! A playback's seat at a watch party: what the party tells the player to do, and what the
//! player reports back. Built in every build, so the session needs no feature of its own; only
//! the party behind it is the `party` feature's (see `crate::party`).
//!
//! The party opens the [`PartyHub`] when it starts and every playback takes a seat from it, at
//! the start of each file or the moment a party opens mid-file. A seat lasts until the party
//! ends, when its cues stop and the playback goes on as a private session, or until the
//! playback does, when it says how it ended.

use std::sync::{Arc, Mutex};

use kaeri_core::ids::AnilistId;
use tokio::sync::{mpsc, watch};

/// What the party asks of the player.
#[derive(Debug, Clone, PartialEq)]
pub enum SeatCue {
    Pause(bool),
    /// Seek to this position, in seconds. `cue` names a room's wait: the player answers
    /// [`SeatReport::Ready`] with it at its first frame there.
    Seek {
        to: f64,
        cue: Option<u64>,
    },
    Speed(f64),
    /// Show this on the player, as a notice.
    Notice(String),
    /// A line someone typed, for the chat column: who said it, worded ("You" for this device),
    /// and what. `notice` is the same line as a notice, for a player that shows it as one.
    Chat {
        who: String,
        you: bool,
        text: String,
        notice: String,
    },
    /// A reaction's moment: the glyph and who, worded as for [`SeatCue::Chat`].
    Reaction {
        who: String,
        reaction: kaeri_model::room::Reaction,
    },
    /// Hide chat was turned on: what chat has on the video leaves it.
    ChatCleared,
}

/// What a playback tells the party.
#[derive(Debug, Clone, PartialEq)]
pub enum SeatReport {
    /// This file plays now: the episode, its title (the party writes the name the room sees
    /// from it and the id), and its length once known. Said again when the length becomes
    /// known.
    Playing { id: AnilistId, episode: String, name: String, duration: Option<f64> },
    /// Where the player is. `seeked` when the player went through a seek since the last
    /// sample that no cue asked for, and `pressed` when its pause changed that way: the
    /// viewer's own. Only these make a jump or a pause the viewer's; a slow decoder's bursts
    /// of positions never do.
    /// `asked`: the seek was asked for in the app's own controls, never a player's own jump.
    /// `last`: the player's last word, at its file's end (session F71): its seek is the
    /// viewer's whatever was written just before, and nothing is cued back to a player that
    /// is going.
    Sample {
        position: f64,
        paused: bool,
        speed: f64,
        seeked: bool,
        pressed: bool,
        asked: bool,
        last: bool,
    },
    /// Playback is held waiting for data mid-episode (`true`), or plays again.
    Stalled(bool),
    /// The first frame after the room's seek `cue` (see [`SeatCue::Seek`]).
    Ready { cue: Option<u64> },
    /// The playback ended. `leave` when the viewer stopped it or closed its window, which
    /// leaves the party; an episode that played to its end, or failed, stays in it.
    /// `finished` when it played to its end, which moves the room on to its next episode.
    Ended { leave: bool, finished: bool },
}

/// What reaches the party from its seats.
#[derive(Debug)]
pub enum SeatMessage {
    /// A playback took a seat: its cues go here, in place of any seat before.
    Seated(mpsc::UnboundedSender<SeatCue>),
    Report(SeatReport),
}

/// Where playbacks find the party, when there is one. Cheap to clone; every clone is the same
/// hub.
#[derive(Clone)]
pub struct PartyHub {
    party: Arc<Mutex<Option<mpsc::UnboundedSender<SeatMessage>>>>,
    /// Counts the parties opened, for a playback under way to take a seat at a new one.
    opened: Arc<watch::Sender<u64>>,
    /// Where the party's Up next will take everyone: see [`MovingOn`].
    moving_on: Arc<Mutex<Option<MovingOn>>>,
}

impl Default for PartyHub {
    fn default() -> Self {
        Self {
            party: Arc::default(),
            opened: Arc::new(watch::channel(0).0),
            moving_on: Arc::default(),
        }
    }
}

/// The party's Up next will move everyone from episode `from` to `to`: a playback of `from`
/// that plays to its end keeps its window for `to`, which the party plays in it (F119), as a
/// roll on alone does. Written by the party while it has a next episode and its Up next is not
/// cancelled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovingOn {
    pub from: (AnilistId, String),
    pub to: (AnilistId, String),
}

/// A playback of this episode takes its seat at a party that opens this late after it opens
/// (testing builds only): a slow device, its player busy a moment as the room starts. Once, and
/// only on the runtime that asked (each test's engine has its own): another test's playback of
/// the same episode in the same process never takes it.
#[cfg(feature = "testing")]
type SeatsLate = std::collections::HashMap<Option<tokio::runtime::Id>, (u32, String, u64)>;

#[cfg(feature = "testing")]
static SEAT_LATE: std::sync::LazyLock<std::sync::Mutex<SeatsLate>> =
    std::sync::LazyLock::new(Default::default);

/// The runtime this runs on, when it runs on one.
#[cfg(feature = "testing")]
fn runtime() -> Option<tokio::runtime::Id> {
    tokio::runtime::Handle::try_current().ok().map(|h| h.id())
}

/// See [`SEAT_LATE`]: for playbacks on the runtime this is called on.
#[cfg(feature = "testing")]
pub fn testing_seat_late(id: u32, episode: &str, ms: u64) {
    SEAT_LATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(runtime(), (id, episode.to_owned(), ms));
}

/// How late a playback of this episode takes its seat: see [`SEAT_LATE`].
#[cfg(feature = "testing")]
pub(crate) fn seat_late(id: u32, episode: &str) -> Option<std::time::Duration> {
    let mut late = SEAT_LATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let here = runtime();
    let (_, _, ms) = late.get(&here).filter(|(i, e, _)| *i == id && e == episode)?.clone();
    late.remove(&here);
    Some(std::time::Duration::from_millis(ms))
}

impl std::fmt::Debug for PartyHub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PartyHub").field("open", &self.is_open()).finish()
    }
}

impl PartyHub {
    /// A party starts: every playback takes a seat from now on, the one under way too. What
    /// the seats send arrives on the receiver; the party ends for them when it is dropped.
    pub fn open(&self) -> mpsc::UnboundedReceiver<SeatMessage> {
        let (tx, rx) = mpsc::unbounded_channel();
        *self.lock() = Some(tx);
        *self.moving_on_lock() = None;
        self.opened.send_modify(|count| *count += 1);
        rx
    }

    /// The party says where its Up next will take everyone, or that it won't.
    pub fn set_moving_on(&self, moving_on: Option<MovingOn>) {
        *self.moving_on_lock() = moving_on;
    }

    /// Where the party's Up next will take everyone, while a party is going.
    pub fn moving_on(&self) -> Option<MovingOn> {
        if !self.is_open() {
            return None;
        }
        self.moving_on_lock().clone()
    }

    fn moving_on_lock(&self) -> std::sync::MutexGuard<'_, Option<MovingOn>> {
        self.moving_on.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether a party is going.
    pub fn is_open(&self) -> bool {
        self.lock().as_ref().is_some_and(|tx| !tx.is_closed())
    }

    /// A seat at the party, when one is going.
    pub fn seat(&self) -> Option<Seat> {
        let party = self.lock().clone().filter(|tx| !tx.is_closed())?;
        let (cues, cue_rx) = mpsc::unbounded_channel();
        party.send(SeatMessage::Seated(cues)).ok()?;
        Some(Seat { cues: cue_rx, party })
    }

    /// Changes whenever a party opens.
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.opened.subscribe()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<mpsc::UnboundedSender<SeatMessage>>> {
        self.party.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// One playback's seat. See the module's documentation.
#[derive(Debug)]
pub struct Seat {
    cues: mpsc::UnboundedReceiver<SeatCue>,
    party: mpsc::UnboundedSender<SeatMessage>,
}

impl Seat {
    pub fn report(&self, report: SeatReport) {
        let _ = self.party.send(SeatMessage::Report(report));
    }

    /// The next cue; `None` once the party is over, or another playback took the seat.
    pub async fn cue(&mut self) -> Option<SeatCue> {
        self.cues.recv().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn seats_are_taken_only_while_a_party_is_going() {
        let hub = PartyHub::default();
        assert!(hub.seat().is_none(), "no party, no seat");
        let mut changes = hub.changes();
        let mut party = hub.open();
        assert!(changes.has_changed().unwrap(), "a playback under way hears of it");
        changes.borrow_and_update();

        let mut seat = hub.seat().expect("a party is going");
        let Some(SeatMessage::Seated(cues)) = party.recv().await else { panic!("no seat") };
        seat.report(SeatReport::Sample {
            position: 1.0,
            paused: false,
            speed: 1.0,
            seeked: false,
            pressed: false,
            asked: false,
            last: false,
        });
        assert!(matches!(
            party.recv().await,
            Some(SeatMessage::Report(SeatReport::Sample { .. }))
        ));
        cues.send(SeatCue::Pause(true)).unwrap();
        assert_eq!(seat.cue().await, Some(SeatCue::Pause(true)));

        // The party ends: its cues stop, and no seat is taken after it.
        drop(cues);
        drop(party);
        assert_eq!(seat.cue().await, None);
        assert!(!hub.is_open());
        assert!(hub.seat().is_none());
    }
}

#[cfg(all(test, feature = "testing"))]
#[path = "seat_iso_tests.rs"]
mod iso_tests;
