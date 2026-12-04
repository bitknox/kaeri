//! The player window kept between episodes.
//!
//! A playback ends at the end of one episode, but the window should not: the next episode, or
//! the one the viewer picked from the player's menu, loads into the same window, fullscreen and
//! all. So a finished playback that expects a successor *parks* its player here, showing the
//! loading card, and the next playback claims it instead of spawning a new process.
//!
//! Nothing guarantees a successor arrives — resolution can fail, or the viewer can walk away —
//! so a parked window that nobody claims within [`PARK_LIMIT`] is closed, and a playback that
//! knows it will not need it (a failed resolution, a watch party) releases it at once.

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

use crate::playback::{
    link::{PlayerLink, PlayerTarget},
    shaders::Look,
};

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
        }
    }
}

/// What the renderer would not run, for as long as the app runs: per look, the chain steps a
/// hook it disabled took. A new window starts there rather than compile a chain this GPU has
/// already refused, which stalls the picture for seconds before it eases again (F78).
///
/// Held in memory only. The renderer's refusal belongs to a GPU and its driver, and either can
/// change between runs (a driver update, an external display, another device restoring the
/// data), so the next launch tries the full chain once more.
#[derive(Clone, Default)]
pub struct RendererMemory(Arc<Mutex<Vec<(Look, u8)>>>);

impl RendererMemory {
    /// The steps a window starts `look` at.
    pub fn eased(&self, look: Look) -> u8 {
        self.lock().iter().find(|(l, _)| *l == look).map_or(0, |(_, steps)| *steps)
    }

    /// The renderer disabled a hook of `look`'s chain and the window stepped to `steps`.
    pub fn note(&self, look: Look, steps: u8) {
        let mut kept = self.lock();
        match kept.iter_mut().find(|(l, _)| *l == look) {
            Some((_, was)) => *was = (*was).max(steps),
            None => kept.push((look, steps)),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<(Look, u8)>> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// At most one parked player, shared by every playback the task runner starts, and what the
/// renderer refused in any of them.
#[derive(Clone, Default)]
pub struct PlayerSlot {
    parked: Arc<Mutex<Option<(u64, Player)>>>,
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
        let token = self.generation.fetch_add(1, Ordering::Relaxed);
        let replaced = self.lock().replace((token, player));
        if let Some((_, old)) = replaced {
            tokio::spawn(old.link.shutdown());
        }

        // The backstop. Matched on the token so a timer from an earlier park cannot close a
        // window parked after it.
        let slot = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(PARK_LIMIT).await;
            let expired = {
                let mut parked = slot.lock();
                if parked.as_ref().is_some_and(|(t, _)| *t == token) {
                    parked.take()
                } else {
                    None
                }
            };
            if let Some((_, player)) = expired {
                tracing::info!("no playback claimed the waiting player; closing it");
                player.link.shutdown().await;
            }
        });
    }

    /// Claim the parked player, if there is one for `target` and the viewer has not closed it
    /// meanwhile. One parked for another place is closed: a play that casts leaves no window
    /// waiting here, and one that plays here leaves no TV showing the loading screen.
    pub fn take(&self, target: &PlayerTarget) -> Option<Player> {
        let (_, mut player) = self.lock().take()?;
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
        if let Some((_, player)) = self.lock().take() {
            tokio::spawn(player.link.shutdown());
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<(u64, Player)>> {
        // A poisoned lock means a panic mid-swap; the value is still a valid Option.
        self.parked.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_renderer_memory_is_per_look_keeps_the_most_and_is_shared_by_clones() {
        let slot = PlayerSlot::default();
        let memory = slot.renderer();
        assert_eq!(memory.eased(Look::Natural), 0);
        memory.note(Look::Natural, 1);
        memory.note(Look::Natural, 0);
        assert_eq!(slot.renderer().eased(Look::Natural), 1, "a later window sees it");
        assert_eq!(slot.renderer().eased(Look::Sharp), 0, "another look is its own");
    }
}
