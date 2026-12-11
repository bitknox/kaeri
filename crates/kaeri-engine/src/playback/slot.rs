//! The player window kept between episodes.
//!
//! A playback ends at the end of one episode, but the window should not: the next episode, or
//! the one the viewer picked from the player's menu, loads into the same window, fullscreen and
//! all. So a finished playback that expects a successor *parks* its player here, showing the
//! loading card, and the next playback claims it instead of spawning a new process.
//!
//! Nothing guarantees a successor arrives — resolution can fail, or the viewer can walk away —
//! so a parked window that nobody claims within [`PARK_LIMIT`] is closed, and a playback that
//! knows it will not need it (a failed resolution) releases it at once. In a watch party the
//! window is kept for the party's Up next ([`PlayerSlot::park_for_party`]), and the party lets it
//! go at once when its Up next won't come ([`PlayerSlot::release_party`]).

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use kaeri_core::{ids::AnilistId, media::Translation};
use kaeri_playback::{PlaybackEvent, TrackPolicy, TrackPreferences};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::playback::link::{PlayerLink, PlayerTarget};

/// How long a parked window waits for the next playback.
///
/// Generous, because finding a torrent's peers for the next episode can take most of a minute,
/// and closing the window just before the stream arrives would be the worst of both.
const PARK_LIMIT: Duration = Duration::from_secs(120);

/// A live player and the events it is reporting.
pub struct Player {
    pub link: Box<dyn PlayerLink>,
    pub events: UnboundedReceiver<PlaybackEvent>,
    /// The track policy travels with the process rather than the episode: mpv carries an
    /// explicit track id and the subtitle delay from one file into the next, so whatever
    /// chooses tracks has to know what the previous file left behind.
    pub tracks: TrackPolicy,
    /// Whose memory `tracks` holds — what the next file's leftovers are stored under.
    pub tracks_for: Option<(AnilistId, Translation)>,
    /// The upscaling chain and what it has learned about this machine.
    pub picture: crate::playback::PictureState,
    /// Stats for nerds is open in this window: it stays open as the next episode loads.
    pub stats: bool,
    /// A watch party left the player faster or slower than normal: the player keeps its speed
    /// into the next file, and past the party.
    pub room_speed: bool,
    /// A file has been loaded in this window before: the next one's playback can hear the last
    /// of the one before it until its own file has loaded.
    pub used: bool,
}

impl Player {
    pub fn new(link: Box<dyn PlayerLink>, events: UnboundedReceiver<PlaybackEvent>) -> Self {
        let preferences = TrackPreferences { translation: Translation::Sub, language: None };
        Self {
            link,
            events,
            tracks: TrackPolicy::new(preferences, None),
            tracks_for: None,
            picture: Default::default(),
            stats: false,
            room_speed: false,
            used: false,
        }
    }
}

/// The shader files the renderer would not run, for as long as the app runs. The chooser
/// passes over any chain with one of them, on every tier and power source, so a new window
/// does not compile a shader this GPU has already refused, which stalls the picture for
/// seconds before it eases again (F78). Only what was refused: the governor's steps for
/// dropped frames stay the window's own.
///
/// Held in memory only. The renderer's refusal belongs to a GPU and its driver, and either can
/// change while the app runs or between runs (a driver update, another GPU or display), so
/// picking a look clears it, and the next launch tries every shader once more.
#[derive(Clone, Default)]
pub struct RendererMemory(Arc<Mutex<Vec<&'static str>>>);

impl RendererMemory {
    /// The files refused so far.
    pub fn refused(&self) -> Vec<&'static str> {
        self.lock().clone()
    }

    /// The renderer gave up on `file`.
    pub fn refuse(&self, file: &'static str) {
        let mut kept = self.lock();
        if !kept.contains(&file) {
            kept.push(file);
        }
    }

    /// Try everything again: the viewer picked a look.
    pub fn clear(&self) {
        self.lock().clear();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<&'static str>> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// A parked player: the park's token, whether a watch party's Up next keeps it, and the player.
type Parked = (u64, bool, Player);

/// At most one parked player, shared by every playback the task runner starts, and what the
/// renderer refused in any of them.
#[derive(Clone, Default)]
pub struct PlayerSlot {
    parked: Arc<Mutex<Option<Parked>>>,
    generation: Arc<AtomicU64>,
    renderer: RendererMemory,
}

impl PlayerSlot {
    /// What the renderer refused in this run, for a new window to start from.
    pub fn renderer(&self) -> RendererMemory {
        self.renderer.clone()
    }

    /// Keep a player for whichever playback comes next.
    pub fn park(&self, player: Player) {
        self.park_as(player, false);
    }

    /// Keep a player for the watch party's Up next, which plays the party's next episode in it:
    /// the party lets it go when its Up next won't come (see [`Self::release_party`]).
    pub fn park_for_party(&self, player: Player) {
        self.park_as(player, true);
    }

    fn park_as(&self, player: Player, party: bool) {
        let token = self.generation.fetch_add(1, Ordering::Relaxed);
        let replaced = self.lock().replace((token, party, player));
        if let Some((_, _, old)) = replaced {
            tokio::spawn(old.link.shutdown());
        }

        // The backstop. Matched on the token so a timer from an earlier park cannot close a
        // window parked after it.
        let slot = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(PARK_LIMIT).await;
            let expired = {
                let mut parked = slot.lock();
                if parked.as_ref().is_some_and(|(t, _, _)| *t == token) {
                    parked.take()
                } else {
                    None
                }
            };
            if let Some((_, _, player)) = expired {
                tracing::info!("no playback claimed the waiting player; closing it");
                player.link.shutdown().await;
            }
        });
    }

    /// Claim the parked player, if there is one for `target` and the viewer has not closed it
    /// meanwhile. One parked for another place is closed: a play that casts leaves no window
    /// waiting here, and one that plays here leaves no TV showing the loading screen.
    pub fn take(&self, target: &PlayerTarget) -> Option<Player> {
        let (_, _, mut player) = self.lock().take()?;
        if !player.link.is_alive() {
            return None;
        }
        if player.link.target() != *target {
            tokio::spawn(player.link.shutdown());
            return None;
        }
        // What arrived while it waited belongs to no playback: the tail of the last file, keys
        // pressed on the loading card.
        while player.events.try_recv().is_ok() {}
        Some(player)
    }

    /// Close the parked player: the playback it was waiting for is not coming.
    pub fn release(&self) {
        if let Some((_, _, player)) = self.lock().take() {
            tokio::spawn(player.link.shutdown());
        }
    }

    /// Whether a player is parked for the watch party's Up next, its window still open.
    pub fn holds_for_party(&self) -> bool {
        self.lock().as_ref().is_some_and(|(_, party, player)| *party && player.link.is_alive())
    }

    /// Close the player parked for the watch party's Up next, if one is: the party's Up next
    /// won't play in it (cancelled, another episode, the party left). Any other parked player
    /// stays for the playback it waits for.
    pub fn release_party(&self) {
        let released = {
            let mut parked = self.lock();
            if parked.as_ref().is_some_and(|(_, party, _)| *party) {
                parked.take()
            } else {
                None
            }
        };
        if let Some((_, _, player)) = released {
            tracing::info!("the party's Up next won't come; closing the waiting player");
            tokio::spawn(player.link.shutdown());
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Parked>> {
        // A poisoned lock means a panic mid-swap; the value is still a valid Option.
        self.parked.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::link::{
        PlayerOpener,
        fake::{Call, ScriptedOpener},
    };

    /// A window the scripted opener opened, and the opener, which writes down its calls.
    async fn window(scratch: &tempfile::TempDir) -> (ScriptedOpener, Player) {
        let opener = ScriptedOpener::new(scratch.path(), Vec::new());
        let (link, events) = opener.open(&Default::default()).await.unwrap();
        (opener, Player::new(link, events))
    }

    async fn settled() {
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
    }

    /// F119: the party lets go of the window it kept for its Up next, at once, and never of one
    /// kept for another playback.
    #[tokio::test]
    async fn the_party_releases_only_the_window_kept_for_its_up_next() {
        let scratch = tempfile::tempdir().unwrap();
        let slot = PlayerSlot::default();

        let (opener, player) = window(&scratch).await;
        slot.park(player);
        assert!(!slot.holds_for_party());
        slot.release_party();
        settled().await;
        assert!(!opener.calls().contains(&Call::Shutdown), "not the party's to close");
        assert!(slot.take(&PlayerTarget::Local).is_some(), "still kept for its playback");

        let (opener, player) = window(&scratch).await;
        slot.park_for_party(player);
        assert!(slot.holds_for_party());
        slot.release_party();
        settled().await;
        assert!(opener.calls().contains(&Call::Shutdown), "closed at once");
        assert!(!slot.holds_for_party());
        assert!(slot.take(&PlayerTarget::Local).is_none());
    }

    #[test]
    fn the_renderer_memory_keeps_each_refused_file_once_for_every_window_until_cleared() {
        let slot = PlayerSlot::default();
        let memory = slot.renderer();
        assert!(memory.refused().is_empty());
        memory.refuse("AniSD_ArtCNN_C4F32_i4.glsl");
        memory.refuse("AniSD_ArtCNN_C4F32_i4.glsl");
        assert_eq!(
            slot.renderer().refused(),
            ["AniSD_ArtCNN_C4F32_i4.glsl"],
            "a later window sees it"
        );
        slot.renderer().clear();
        assert!(memory.refused().is_empty(), "a look picked again tries it again");
    }
}
