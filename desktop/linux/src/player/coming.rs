//! The Up next card's timing. The engine hands over the card and its countdown; the app decides
//! when it shows and sends `PlayNext` at zero. The card shows from where the ending starts, or
//! near the end of the file when that is not known, and the countdown runs on the playhead.

/// How long before the file's end the player starts copying its picture for the roll, s.
const LAST_FRAME_FROM: f64 = 1.0;

/// Whether the playhead is in the file's last second, where a roll's frame is copied.
pub fn near_end(position: f64, duration: f64) -> bool {
    duration > 0.0 && duration - position <= LAST_FRAME_FROM
}

/// What the engine said about the next episode, and what has happened to the card since.
#[derive(Debug, Clone, PartialEq)]
pub struct Coming {
    pub auto: bool,
    pub ending_at: Option<f64>,
    pub countdown: u32,
    pub cancelled: bool,
    pub played: bool,
}

/// What the card shows for a playhead.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Card {
    Away,
    /// Up next, waiting for Play now or Cancel.
    Waiting,
    /// Up next with seconds still to run, and the fraction of the countdown left.
    Counting {
        left: f64,
        fraction: f64,
    },
}

impl Coming {
    pub fn new(auto: bool, ending_at: Option<f64>, countdown: u32) -> Self {
        Self { auto, ending_at, countdown, cancelled: false, played: false }
    }

    /// Where in the file the card appears, once the file has a length.
    pub fn shows_at(&self, duration: f64) -> Option<f64> {
        if let Some(at) = self.ending_at {
            return Some(at);
        }
        if duration <= 0.0 {
            return None;
        }
        Some(if duration > 120.0 {
            duration - 30.0
        } else {
            let lead = if self.countdown > 0 { f64::from(self.countdown) } else { 10.0 };
            (duration - lead).max(0.0)
        })
    }

    /// The card for the playhead at `position` in a file `duration` long.
    pub fn card(&self, position: f64, duration: f64) -> Card {
        if self.cancelled {
            return Card::Away;
        }
        let Some(start) = self.shows_at(duration) else { return Card::Away };
        if position < start {
            return Card::Away;
        }
        if !self.auto || self.countdown == 0 {
            return Card::Waiting;
        }
        let total = f64::from(self.countdown);
        let left = (total - (position - start)).clamp(0.0, total);
        Card::Counting { left, fraction: left / total }
    }

    /// Whether the next episode's start, when it comes, is this card's roll: it counts down
    /// to it, or Play now was pressed. A card cancelled, or waiting with no countdown, rolls
    /// nowhere by itself.
    pub fn rolls_on(&self) -> bool {
        self.played || (self.auto && self.countdown > 0 && !self.cancelled)
    }

    /// Whether the player copies the picture now, for the roll to keep: over the file's last
    /// second, for a card that rolls on (mpv lets the picture go as the file ends).
    pub fn copies_last_frame(&self, position: f64, duration: f64) -> bool {
        self.rolls_on() && near_end(position, duration)
    }

    /// Whether the app should send `PlayNext` now: the countdown has run out, once.
    pub fn due(&self, position: f64, duration: f64) -> bool {
        !self.played
            && matches!(self.card(position, duration), Card::Counting { left, .. } if left <= 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U1 solo: the engine stages the next episode before it says it rolled on, so a start
    /// that comes while the card counts (or after Play now) is the roll, and keeps the frame.
    #[test]
    fn a_start_while_the_card_counts_or_after_play_now_is_the_roll() {
        let counting = Coming::new(true, None, 8);
        assert!(counting.rolls_on());
        let played = Coming { played: true, ..Coming::new(false, None, 0) };
        assert!(played.rolls_on());
        let cancelled = Coming { cancelled: true, ..Coming::new(true, None, 8) };
        assert!(!cancelled.rolls_on());
        // Up next with no countdown waits for Play now: a start now is some other play.
        assert!(!Coming::new(false, None, 0).rolls_on());
        assert!(!Coming::new(true, None, 0).rolls_on());
    }

    /// U1 solo: mpv lets the finished file's picture go before the next start comes, so the
    /// frame to keep is copied over the file's last second, and only for a card that rolls.
    #[test]
    fn the_last_frame_is_copied_over_the_last_second_of_a_card_that_rolls() {
        let counting = Coming::new(true, None, 8);
        assert!(!counting.copies_last_frame(1418.5, 1420.0));
        assert!(counting.copies_last_frame(1419.2, 1420.0));
        assert!(counting.copies_last_frame(1420.0, 1420.0));
        assert!(!counting.copies_last_frame(5.0, 0.0));
        // A room's move on copies by the same second, with no card of its own.
        assert!(near_end(1419.2, 1420.0) && !near_end(1418.5, 1420.0));
        let cancelled = Coming { cancelled: true, ..counting.clone() };
        assert!(!cancelled.copies_last_frame(1419.5, 1420.0));
    }

    #[test]
    fn the_card_waits_for_the_ending_not_the_first_seconds() {
        let coming = Coming::new(true, Some(1300.0), 8);
        assert_eq!(coming.card(7.0, 1420.0), Card::Away);
        assert_eq!(coming.card(1299.0, 1420.0), Card::Away);
        assert!(matches!(coming.card(1300.0, 1420.0), Card::Counting { .. }));
    }

    #[test]
    fn without_an_ending_it_waits_for_the_last_half_minute_of_a_long_file() {
        let coming = Coming::new(true, None, 8);
        assert_eq!(coming.shows_at(1420.0), Some(1390.0));
        assert_eq!(coming.shows_at(60.0), Some(52.0));
        assert_eq!(coming.shows_at(0.0), None);
        assert_eq!(coming.card(22.0, 60.0), Card::Away);
    }

    #[test]
    fn the_countdown_runs_on_the_playhead_and_ends_once() {
        let mut coming = Coming::new(true, Some(50.0), 8);
        assert_eq!(coming.card(54.0, 60.0), Card::Counting { left: 4.0, fraction: 0.5 });
        assert!(!coming.due(57.0, 60.0));
        assert!(coming.due(58.0, 60.0));
        coming.played = true;
        assert!(!coming.due(59.0, 60.0));
    }

    #[test]
    fn cancel_puts_the_card_away_and_no_countdown_only_waits() {
        let mut coming = Coming::new(true, Some(50.0), 8);
        coming.cancelled = true;
        assert_eq!(coming.card(59.0, 60.0), Card::Away);
        assert!(!coming.due(60.0, 60.0));
        let waits = Coming::new(false, Some(50.0), 8);
        assert_eq!(waits.card(59.0, 60.0), Card::Waiting);
        assert!(!waits.due(60.0, 60.0));
    }
}
