//! Keeping one player with the room: what the player did that the room has to hear (a seek of
//! the viewer's own), what to ask of the player to stay with the room's position, and whether
//! this device is Behind. Pure and clocked by the caller, in milliseconds, like [`crate::room`].
//!
//! The thresholds are ours, no longer the Syncplay client's (which left a player up to 1.5 s
//! ahead and 5 s behind alone). A player more than 0.3 s from the room plays 5 % faster or
//! slower until it is within 0.1 s; it is moved only past 5 s either side (landing a quarter
//! second on when behind). Each correction is held at most as long as the gap it saw takes to
//! close at that rate, so a player that takes the new rate late, or reports its place late,
//! stops short instead of running past the room; after one it rests 3 s at normal speed, and it
//! never goes from faster straight to slower. No correction for 2 s after any seek, and a seek
//! puts the player back to normal speed.
//! Behind: more than 3 s behind the room for 4 s; it ends within 1 s of the room for 2 s.

/// A position that moved this much more than playing explains was moved on purpose, seconds.
pub const SEEK_THRESHOLD: f64 = 1.0;
/// A player within this of a place it was told, or of the room's, landed there, seconds.
pub const LANDED: f64 = SEEK_THRESHOLD + 0.5;
/// Further than this from the room either way, the player is moved to it, seconds.
pub const JUMP_THRESHOLD: f64 = 5.0;
/// How far past the room a player that fell behind is moved.
pub const FASTFORWARD_EXTRA: f64 = 0.25;
/// Further than this from the room, the player plays faster or slower until it is back, seconds:
/// the session's bar (F1, a median within ±0.3 s of the room). At 0.5 a player sat 0.37 s off for
/// minutes untouched, and two viewers could rest up to a second apart (F69). A player steady at
/// 0.25 with its samples' ±0.03 of jitter stays under it, and one nudged ends at 0.1, so it never
/// flips between correcting and resting.
pub const NUDGE_THRESHOLD: f64 = 0.3;
/// How many samples running a gap under a second must hold past [`NUDGE_THRESHOLD`] before a
/// correction starts: their mean, so neither one outlier sample (players' reports spike up to
/// ~0.27 s) nor reports wobbling either side of the room ever starts one. A gap of a second or
/// more is no sample's jitter, and starts one at once.
pub const NUDGE_CONFIRM: usize = 5;
/// Within this of the room (or past it), a sped-up or slowed player goes back to normal speed.
pub const NUDGE_RESET: f64 = 0.1;
/// How much faster or slower a player that drifted plays: 5 %, hardly heard with the players'
/// pitch correction, and a 1.5 s gap closes in under 30 s.
pub const NUDGE_STEP: f64 = 0.05;
/// The speed of a player that fell behind.
pub const SPEEDUP_RATE: f64 = 1.0 + NUDGE_STEP;
/// The speed of a player that ran ahead.
pub const SLOWDOWN_RATE: f64 = 1.0 - NUDGE_STEP;
/// After a correction ends, the player plays at normal speed this long before another starts, ms:
/// the samples still in flight show the old speed.
pub const NUDGE_REST_MS: i64 = 3_000;
/// No correction this long after a seek, ms.
pub const SETTLE_MS: i64 = 2_000;
/// A seek this side asked for is looked for in the samples this long, ms.
pub const EXPECT_SEEK_MS: i64 = 5_000;
/// How many of the room's last places a player may still report as its own, late: a slow load
/// applies the room's cues long after they were sent, and a player whose frame froze can say an
/// old place again.
pub const TOLD_KEPT: usize = 4;
/// A jump is the viewer's only this soon after the player said the viewer seeked, ms.
pub const VIEWER_SEEK_MS: i64 = 5_000;
/// A cued seek while the room plays has landed once two samples near its place agree with
/// playing, within this many seconds of each other's time.
pub const LANDING_STEADY: f64 = 0.1;
/// A cued seek's landing is a jump to at most this past its place, seconds: a player says where
/// it is a few times a second, so its first word after a seek is the place and a moment's play.
/// A later jump near it is something else (session F108: a player that went 1.5 s off 3 s after
/// a cue it needed no jump for was taken for that cue's landing, and moved, not nudged).
pub const LANDING_NEAR: f64 = 0.5;
/// The most a seat's seeks are led by, seconds: a measured landing later than this is no seek's
/// own latency.
pub const MAX_LEAD: f64 = 1.5;
/// A gap under [`NUDGE_THRESHOLD`] is trimmed once it has held this long, ms: session F108 (R1r)
/// saw players sit 0.07 to 0.12 s off for the rest of a run (a landing, a correction that ended
/// at [`NUDGE_RESET`], a player that gave up 50 ms), and two such seats can be a quarter second
/// apart.
pub const TRIM_FOR_MS: i64 = 5_000;
/// A gap held within this is left alone, seconds: what samples taken between frames show.
pub const TRIM_FLOOR: f64 = 0.05;
/// A gap is held only while its samples stay within this of each other, seconds: a mean of
/// samples that wobble is no gap (F69), and one outlier waits out a fresh hold.
pub const TRIM_SPREAD: f64 = 0.1;
/// After a trim, none again for this long, ms: what is left of the gap meanwhile is noise.
pub const TRIM_REST_MS: i64 = 30_000;
/// The most samples a held gap is judged by.
const TRIM_KEPT: usize = 25;
/// Behind past this many seconds...
pub const BEHIND_SECONDS: f64 = 3.0;
/// ...for this long, ms.
pub const BEHIND_FOR_MS: i64 = 4_000;
/// Behind ends within this many seconds of the room...
pub const CAUGHT_UP_SECONDS: f64 = 1.0;
/// ...for this long, ms.
pub const CAUGHT_UP_FOR_MS: i64 = 2_000;

/// What the drift asks for after a sample.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    /// The viewer moved the player to here: a seek for the room.
    ViewerSeek(f64),
    /// Move the player to here, to stay with the room.
    Seek(f64),
    /// Play at this speed.
    Speed(f64),
    /// This device is Behind now (`true`), or caught up.
    Behind(bool),
}

/// A correction under way: the speed asked for, and until when it holds at most.
#[derive(Debug, Clone, Copy)]
struct Nudge {
    rate: f64,
    until: i64,
    /// Closing a landing's measured gap (session F108): held until it is closed, not just
    /// within [`NUDGE_RESET`], as the gap is known, not one sample's.
    landing: bool,
}

#[derive(Debug, Clone, Copy)]
struct Last {
    pos: f64,
    paused: bool,
    speed: f64,
    at: i64,
}

/// One player kept with one room.
#[derive(Debug, Default)]
pub struct Drift {
    last: Option<Last>,
    /// A place the room told the player to go to, until when, and where the player was then.
    expect_seek: Option<(f64, i64, Option<f64>)>,
    /// A sample since the last cued seek reported the player where it was told: the seek is
    /// done, whatever its window says (session F113b).
    seek_landed: bool,
    /// The room's last places for this file, newest last: a player reporting one of them is
    /// late or stale, never the viewer.
    told: Vec<f64>,
    /// When the player said the viewer seeked (a seek no cue asked for): a jump is the
    /// viewer's only then, never a slow decoder's burst or a catch-up.
    viewer_seek_at: Option<i64>,
    /// When the app's own controls asked for a seek (never the player's own jump): the jump
    /// after it is the viewer's, wherever it lands, even on a place the room was lately (F43).
    /// A cue from the room after it takes its place.
    asked_at: Option<i64>,
    settle_until: i64,
    nudged: Option<Nudge>,
    /// No new correction before this, ms.
    rest_until: i64,
    /// The player was left at another speed by a reset: normal speed is owed on the next sample.
    speed_owed: bool,
    /// The last gaps judged for a correction, newest last (at most [`NUDGE_CONFIRM`]); emptied
    /// whenever nothing is judged (paused, settling, a seek awaited).
    recent: Vec<f64>,
    /// The gaps at normal speed since `steady_since`, newest last (at most [`TRIM_KEPT`]), for a
    /// trim; emptied with `recent`, and by any correction.
    steady: Vec<f64>,
    steady_since: Option<i64>,
    /// No trim before this, ms.
    trim_rest_until: i64,
    /// The engine slept (its tick came late): the player was put to normal speed, and nothing
    /// is corrected until the room is heard again.
    held: bool,
    behind: bool,
    behind_since: Option<i64>,
    near_since: Option<i64>,
    /// How long this seat's player takes from a seek's cue to playing at its place, seconds,
    /// learned from its landings (session F108): a cue while the room plays aims this far ahead,
    /// so the player lands on the room's place, not that far behind it. Kept for the seat, past
    /// a new file or room.
    lead: f64,
    /// A cued seek while the room plays, until its landing is measured.
    landing: Option<Landing>,
}

/// A seek cued while the room plays, until where it landed is known.
#[derive(Debug, Clone)]
struct Landing {
    /// The place the player was told.
    to: f64,
    /// How far ahead of the room's place `to` was aimed.
    lead: f64,
    /// Whether its landing teaches the seat's lead: a seek from playing, not from a pause at
    /// the place.
    learn: bool,
    /// The first sample at the place, while it plays.
    first: Option<(f64, i64)>,
    /// Whether this is already a second seek for the same landing.
    again: bool,
    /// The last [`NUDGE_CONFIRM`] gaps to the room meanwhile, newest last: a seek too small to
    /// show its landing as a jump is measured by them once its window is over.
    gaps: Vec<f64>,
}

impl Drift {
    /// A new file, or a new room: start over. A player left faster or slower is put back to
    /// normal speed on the next sample.
    pub fn reset(&mut self) {
        let owed = self.speed_owed || self.nudged.is_some();
        let lead = self.lead;
        *self = Self::default();
        self.speed_owed = owed;
        self.lead = lead;
    }

    /// How far ahead of the room's place this seat's seeks aim while the room plays, seconds.
    pub fn lead(&self) -> f64 {
        self.lead
    }

    /// The room, playing, told the player to go to its place `place`: aimed [`Drift::lead`] ahead
    /// so the player lands on the room, and measured once it lands (session F108: Linux's seek
    /// and first frame took 0.4 s while the room played on, and the player stayed 0.4 s behind
    /// for good, under every threshold). Returns the place to tell the player.
    ///
    /// A player paused at the place (a wait's end, a resume, a carry-on) is cued to the place
    /// itself: its seek takes no time the room plays on through (session F108, R1r step 7:
    /// Android, paused at the room's place, was cued 0.445 s past it and played on that far
    /// ahead). Its landing is still measured and closed, but says nothing of the seat's lead.
    pub fn cued_seek_playing(&mut self, place: f64, now: i64) -> f64 {
        let resting = self.last.is_some_and(|l| l.paused && (l.pos - place).abs() <= LANDED);
        let lead = if resting { 0.0 } else { self.lead };
        let to = place + lead;
        self.cued_seek(to, now);
        self.landing = Some(Landing {
            to,
            lead,
            learn: !resting,
            first: None,
            again: false,
            gaps: Vec::new(),
        });
        to
    }

    /// A cued seek while the room plays, measured where it landed: once two samples at its place
    /// agree with playing, the gap to the room is what the seek took that its aim didn't lead
    /// by. The seat's lead is learned from it, and the gap is closed now, not left under the
    /// thresholds: a correction of a gap under [`SEEK_THRESHOLD`] (a second seek would be a
    /// second jump on screen), else the place again, aimed with the new lead. Returns whether
    /// it acted.
    fn landed(
        &mut self,
        pos: f64,
        speed: f64,
        now: i64,
        fresh: bool,
        room_pos: f64,
        out: &mut Vec<Act>,
    ) -> bool {
        let Some(mut landing) = self.landing.take() else { return false };
        landing.gaps.push(pos - room_pos);
        if landing.gaps.len() > NUDGE_CONFIRM {
            landing.gaps.remove(0);
        }
        // The seek's window ran out with no jump to show where it landed: a seek too small for
        // one (an episode's start: from 0 to 0.14, then to 1.0, session F108's roll). Its last
        // samples, all landed by now, say where: their mean, if they hold together. A player
        // that never got there, or reports all over, is left to drift.
        if self.expect_seek.is_none() {
            let (lo, hi) =
                landing.gaps.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), g| {
                    (lo.min(*g), hi.max(*g))
                });
            if landing.gaps.len() < NUDGE_CONFIRM || hi - lo > NUDGE_THRESHOLD {
                return false;
            }
            let ahead = landing.gaps.iter().sum::<f64>() / landing.gaps.len() as f64;
            return self.close_landing(&landing, ahead, true, room_pos, now, out);
        }
        let near = (-LANDING_STEADY..=LANDING_NEAR).contains(&(pos - landing.to));
        // A jump anywhere else is not this seek's: something else moved the player (the viewer, a
        // stall), and this landing will never be measured. Drift judges the player as it is.
        if fresh && !near {
            return false;
        }
        // Only a jump there is the seek's landing: a sample from before it, near already, would
        // measure where the player was, not where the seek took it.
        let Some((first, at)) = landing.first else {
            if near && fresh {
                landing.first = Some((pos, now));
            }
            self.landing = Some(landing);
            return false;
        };
        let played = (now - at) as f64 / 1000.0 * speed;
        if (pos - (first + played)).abs() > LANDING_STEADY {
            // Not playing on from there yet (its frame still to come, or it landed only now).
            landing.first = near.then_some((pos, now));
            self.landing = Some(landing);
            return false;
        }
        self.close_landing(&landing, pos - room_pos, false, room_pos, now, out)
    }

    /// A landing measured `ahead` of the room: the seat's lead learned from it, and the gap
    /// closed now. Measured at the window's `end` (no jump showed where it landed), only nudged.
    /// Returns whether it acted.
    fn close_landing(
        &mut self,
        landing: &Landing,
        ahead: f64,
        end: bool,
        room_pos: f64,
        now: i64,
        out: &mut Vec<Act>,
    ) -> bool {
        if landing.learn {
            self.lead = (landing.lead - ahead).clamp(0.0, MAX_LEAD);
        }
        // Landed: drift judges this player from here, with no seek still awaited.
        self.expect_seek = None;
        self.settle_until = now;
        self.recent.clear();
        self.steady.clear();
        self.steady_since = None;
        if ahead.abs() <= NUDGE_RESET || ahead.abs() > JUMP_THRESHOLD {
            return false;
        }
        // Measured at the window's end, the gap may be the player's drift since it landed, not
        // the seek's miss (the gh runner's order of F1's band: a player a second off after a seek
        // that moved it by nothing was moved again). A second or so is nudged, as F1's band has
        // it; more is left to drift as for any player.
        if end && ahead.abs() > LANDED {
            return false;
        }
        if ahead.abs() < SEEK_THRESHOLD || landing.again || end {
            let rate = if ahead > 0.0 { SLOWDOWN_RATE } else { SPEEDUP_RATE };
            self.nudged =
                Some(Nudge { rate, until: now + Self::hold_ms(ahead.abs()), landing: true });
            self.rest_until = now;
            out.push(Act::Speed(rate));
            return true;
        }
        let to = room_pos + self.lead;
        self.cued_seek(to, now);
        self.landing = Some(Landing {
            to,
            lead: self.lead,
            learn: true,
            first: None,
            again: true,
            gaps: Vec::new(),
        });
        out.push(Act::Seek(to));
        true
    }

    /// How long a correction of `gap` seconds holds at most, ms: the time it takes to close at
    /// [`NUDGE_STEP`]. A player that took the speed late stops short of the room, never past it.
    fn hold_ms(gap: f64) -> i64 {
        (gap / NUDGE_STEP * 1000.0).round() as i64
    }

    /// Ends a correction under way, if any: normal speed, then a rest.
    fn unnudge(&mut self, now: i64, out: &mut Vec<Act>) {
        if self.nudged.take().is_some() {
            self.rest_until = now + NUDGE_REST_MS;
            out.push(Act::Speed(1.0));
        }
    }

    /// The engine was asleep until `now` (its tick came late: Android's Doze, a laptop's
    /// sleep), while the player played on. A correction under way ran on unwatched, so the
    /// player goes to normal speed at once; and what it knows of the room may be old, so
    /// nothing is corrected, and nothing jumped, until [`Drift::heard`].
    pub fn slept(&mut self, now: i64) -> Vec<Act> {
        let off = self.nudged.take().is_some()
            || std::mem::take(&mut self.speed_owed)
            || self.last.is_some_and(|l| l.speed != 1.0);
        self.recent.clear();
        self.steady.clear();
        self.steady_since = None;
        self.held = true;
        // Samples from before the sleep say nothing of now.
        self.last = None;
        self.expect_seek = None;
        self.landing = None;
        self.viewer_seek_at = None;
        self.asked_at = None;
        self.behind_since = None;
        self.near_since = None;
        self.rest_until = now + NUDGE_REST_MS;
        if off { vec![Act::Speed(1.0)] } else { Vec::new() }
    }

    /// The room was heard at `now`, fresh, since [`Drift::slept`]: corrections go on, from the
    /// next samples.
    pub fn heard(&mut self, now: i64) {
        if std::mem::take(&mut self.held) {
            self.last = None;
            self.settle_until = now + SETTLE_MS;
        }
    }

    /// The gap a correction would close: this sample's when it is a second or more, else the
    /// one the last [`NUDGE_CONFIRM`] agree on (see [`Self::held_gap`]).
    fn gap_to_close(&self, ahead: f64) -> Option<f64> {
        if ahead.abs() >= SEEK_THRESHOLD { Some(ahead) } else { self.held_gap() }
    }

    /// The gap the last [`NUDGE_CONFIRM`] samples hold, their mean; `None` until there are that
    /// many.
    fn held_gap(&self) -> Option<f64> {
        if self.recent.len() < NUDGE_CONFIRM {
            return None;
        }
        Some(self.recent.iter().sum::<f64>() / self.recent.len() as f64)
    }

    /// The small gap the samples at normal speed have held for [`TRIM_FOR_MS`], steady within
    /// [`TRIM_SPREAD`], past [`TRIM_FLOOR`]: their mean.
    fn held_small_gap(&self, now: i64) -> Option<f64> {
        let since = self.steady_since?;
        if now - since < TRIM_FOR_MS || self.steady.len() < NUDGE_CONFIRM {
            return None;
        }
        let (lo, hi) = self
            .steady
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), g| (lo.min(*g), hi.max(*g)));
        let gap = self.steady.iter().sum::<f64>() / self.steady.len() as f64;
        (hi - lo <= TRIM_SPREAD && gap.abs() > TRIM_FLOOR).then_some(gap)
    }

    pub fn behind(&self) -> bool {
        self.behind
    }

    /// The room paused (session F40): nobody is behind a paused room. Behind ends, with no
    /// [`Act::Behind`] (the caller sets the status), and its counts start again after the resume;
    /// a correction under way is kept, so the resume finishes or undoes it.
    pub fn room_paused(&mut self) {
        self.behind = false;
        self.behind_since = None;
        self.near_since = None;
    }

    /// The room told the player to seek to `to`: the jump that follows is the room's.
    /// It moves the player to the room's place, so a correction under way has nothing left to
    /// close: normal speed on the next sample, however small the seek.
    pub fn cued_seek(&mut self, to: f64, now: i64) {
        self.recent.clear();
        self.steady.clear();
        self.steady_since = None;
        self.landing = None;
        if self.nudged.take().is_some() {
            self.rest_until = now + NUDGE_REST_MS;
            self.speed_owed = true;
        }
        self.placed(to);
        self.asked_at = None;
        let from = self.last.as_ref().map(|l| l.pos);
        self.expect_seek = Some((to, now + EXPECT_SEEK_MS, from));
        self.seek_landed = false;
        self.settle_until = now + SETTLE_MS;
    }

    /// The player says the viewer seeked, at `now`: the jump that follows may be the viewer's.
    pub fn viewer_seeked(&mut self, now: i64) {
        self.viewer_seek_at = Some(now);
    }

    /// The app's own controls asked for a seek at `now`: see `asked_at`.
    pub fn viewer_asked(&mut self, now: i64) {
        self.asked_at = Some(now);
    }

    /// The room was at `pos` for this file: its playhead landed there, or the player was opened
    /// there.
    pub fn placed(&mut self, pos: f64) {
        self.told.retain(|&p| (p - pos).abs() > LANDED);
        self.told.push(pos);
        if self.told.len() > TOLD_KEPT {
            self.told.remove(0);
        }
    }

    /// A sample from the player, with the room's position and whether the room plays now.
    pub fn sample(
        &mut self,
        pos: f64,
        paused: bool,
        speed: f64,
        now: i64,
        room: Option<(f64, bool)>,
    ) -> Vec<Act> {
        let mut out = Vec::new();
        if std::mem::take(&mut self.speed_owed) {
            out.push(Act::Speed(1.0));
        }
        let last = self.last.replace(Last { pos, paused, speed, at: now });
        if self.held {
            return out;
        }
        if let Some((_, until, _)) = self.expect_seek
            && now >= until
        {
            self.expect_seek = None;
        }
        if self.expect_seek.is_some_and(|(to, _, _)| (pos - to).abs() <= LANDED) {
            self.seek_landed = true;
        }
        // A jump playing doesn't explain: the room's own seek, or the viewer's.
        let mut jumped = false;
        if let Some(last) = last {
            let played =
                if last.paused { 0.0 } else { (now - last.at) as f64 / 1000.0 * last.speed };
            jumped = (pos - (last.pos + played)).abs() > SEEK_THRESHOLD;
            if jumped {
                // The gap a correction was sized for is gone: normal speed again.
                self.unnudge(now, &mut out);
                // Never the viewer's: a place the room told the player to go to, or a stale
                // report of where it was before (both looked for the whole window, as a player
                // can report late and out of order), or the room's own place, where a seek would
                // move nothing (a late report of a cue, or the player opening at the room's place).
                let told = self.expect_seek.is_some_and(|(to, _, from)| {
                    (pos - to).abs() <= LANDED
                        || from.is_some_and(|f| (pos - f).abs() <= LANDED)
                }) || self.told.iter().any(|&p| (pos - p).abs() <= LANDED);
                let rooms = room.is_some_and(|(room_pos, _)| (pos - room_pos).abs() <= LANDED);
                // A player that lagged (a slow guest, a long gap between its samples) moved on
                // from where it was by less than the time says: behind, never a seek.
                let lagged =
                    !last.paused && pos >= last.pos - LANDED && pos <= last.pos + played;
                // Toward the room's place is catching up, whoever moved it, when it lands there.
                // A jump that stops far short of it, or far past it, went somewhere of its own
                // (session F121: a scrub let go at 700 before the player took the room's seek to
                // 600 jumped from 13 toward 600, and was lost as catching up).
                let toward = room.is_some_and(|(room_pos, _)| {
                    (pos - room_pos).abs() + LANDED < (last.pos + played - room_pos).abs()
                        && (pos - room_pos).abs() <= JUMP_THRESHOLD
                });
                let viewers = self.viewer_seek_at.is_some_and(|at| now - at <= VIEWER_SEEK_MS);
                // Asked for in the app's controls: the viewer's, never an echo of a told place.
                let asked = self.asked_at.is_some_and(|at| now - at <= VIEWER_SEEK_MS);
                // A jump something explains settles before it is judged (a seek landing, a
                // stale or lagging report). One nothing explains, away from the room, is the
                // player running off (session F47: an A/V desync raced it 476 s ahead in 31 s):
                // settling on each of its jumps put off every correction while it ran.
                if told || rooms || lagged || toward || viewers {
                    self.settle_until = now + SETTLE_MS;
                }
                if viewers && (asked || (!told && !rooms && !lagged && !toward)) {
                    self.landing = None;
                    self.viewer_seek_at = None;
                    self.asked_at = None;
                    out.push(Act::ViewerSeek(pos));
                    return out;
                }
            }
        }
        let Some((room_pos, room_playing)) = room else { return out };
        if !room_playing || paused {
            self.landing = None;
        } else if self.landed(pos, speed, now, jumped, room_pos, &mut out) {
            return out;
        }
        let ahead = pos - room_pos;
        // Behind, judged whatever the speed, while the room plays.
        if room_playing && !paused {
            if ahead < -BEHIND_SECONDS {
                self.near_since = None;
                let since = *self.behind_since.get_or_insert(now);
                if !self.behind && now - since >= BEHIND_FOR_MS {
                    self.behind = true;
                    out.push(Act::Behind(true));
                }
            } else {
                self.behind_since = None;
                if ahead.abs() <= CAUGHT_UP_SECONDS {
                    let since = *self.near_since.get_or_insert(now);
                    if self.behind && now - since >= CAUGHT_UP_FOR_MS {
                        self.behind = false;
                        out.push(Act::Behind(false));
                    }
                } else {
                    self.near_since = None;
                }
            }
        }
        // A cued seek that landed where it was told, a jump from the playing room: the place it
        // was told is stale, and its window would keep the gap for 5 s (session F113b).
        let landed_far = ahead.abs() > JUMP_THRESHOLD && self.seek_landed;
        if !room_playing
            || paused
            || now < self.settle_until
            || (self.expect_seek.is_some() && !landed_far)
        {
            self.recent.clear();
            self.steady.clear();
            self.steady_since = None;
            return out;
        }
        self.recent.push(ahead);
        if self.recent.len() > NUDGE_CONFIRM {
            self.recent.remove(0);
        }
        if speed == 1.0 && self.nudged.is_none() {
            self.steady_since.get_or_insert(now);
            self.steady.push(ahead);
            if self.steady.len() > TRIM_KEPT {
                self.steady.remove(0);
            }
        } else {
            self.steady.clear();
            self.steady_since = None;
        }
        if ahead.abs() > JUMP_THRESHOLD {
            let to = if ahead > 0.0 { room_pos } else { room_pos + FASTFORWARD_EXTRA };
            self.unnudge(now, &mut out);
            self.cued_seek(to, now);
            out.push(Act::Seek(to));
            return out;
        }
        match self.nudged {
            Some(Nudge { rate, until, landing }) => {
                // What is left of the gap in the direction this correction closes it.
                let left = if rate < 1.0 { ahead } else { -ahead };
                if left <= if landing { 0.0 } else { NUDGE_RESET } {
                    self.unnudge(now, &mut out);
                } else if now >= until {
                    if left > NUDGE_THRESHOLD {
                        // Took the speed late or lost ground meanwhile: carry on, sized afresh.
                        self.nudged =
                            Some(Nudge { rate, until: now + Self::hold_ms(left), landing });
                    } else {
                        self.unnudge(now, &mut out);
                    }
                }
            }
            // Started only on a gap that held: the mean of the last few samples, unless the gap
            // is past any sample's jitter (F69).
            None if now >= self.rest_until
                && self.gap_to_close(ahead).is_some_and(|gap| gap.abs() > NUDGE_THRESHOLD) =>
            {
                let gap = self.gap_to_close(ahead).unwrap_or(ahead);
                let rate = if gap > 0.0 { SLOWDOWN_RATE } else { SPEEDUP_RATE };
                self.nudged =
                    Some(Nudge { rate, until: now + Self::hold_ms(gap.abs()), landing: false });
                out.push(Act::Speed(rate));
            }
            // A small gap that held: trimmed once, closed to the room like a landing's.
            None if now >= self.rest_until && now >= self.trim_rest_until => {
                if let Some(gap) = self.held_small_gap(now) {
                    let rate = if gap > 0.0 { SLOWDOWN_RATE } else { SPEEDUP_RATE };
                    self.nudged = Some(Nudge {
                        rate,
                        until: now + Self::hold_ms(gap.abs()),
                        landing: true,
                    });
                    self.trim_rest_until = now + TRIM_REST_MS;
                    out.push(Act::Speed(rate));
                }
            }
            None => {}
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Samples once a second from `from` ms, the player at `pos(t)` and the room at `room(t)`.
    fn run(
        drift: &mut Drift,
        from: i64,
        to: i64,
        pos: impl Fn(i64) -> f64,
        room: impl Fn(i64) -> f64,
    ) -> Vec<(i64, Act)> {
        let mut out = Vec::new();
        let mut t = from;
        while t <= to {
            for act in drift.sample(pos(t), false, 1.0, t, Some((room(t), true))) {
                out.push((t, act));
            }
            t += 1_000;
        }
        out
    }

    /// D1: a player sped up to catch up played on at 1.05x for 59 s while the engine slept
    /// (Android's Doze), and came back 2.2 s ahead. On waking it goes to normal speed and waits
    /// for the room, whatever the stale samples say; then the room's place brings it into the
    /// band, never with a jump.
    #[test]
    fn a_sped_up_seat_whose_engine_slept_drops_to_normal_speed_and_waits_for_the_room() {
        let mut drift = Drift::default();
        let room = |t: i64| Some((100.0 + t as f64 / 1000.0, true));
        assert_eq!(drift.sample(99.0, false, 1.0, 0, room(0)), vec![Act::Speed(SPEEDUP_RATE)]);
        assert!(
            drift
                .sample(99.0 + SPEEDUP_RATE, false, SPEEDUP_RATE, 1_000, room(1_000))
                .is_empty()
        );
        // Asleep 59 s, the player on at 1.05x: 2 s ahead of the room on waking.
        let mut t = 60_000;
        let mut pos = 99.0 + 60.0 * SPEEDUP_RATE;
        assert_eq!(drift.slept(t), vec![Act::Speed(1.0)]);
        // A report queued from before the sleep, then fresh ones: nothing until the room is heard.
        assert!(drift.sample(99.0 + SPEEDUP_RATE, false, SPEEDUP_RATE, t, room(t)).is_empty());
        for _ in 0..20 {
            t += 500;
            pos += 0.5;
            let acts = drift.sample(pos, false, 1.0, t, room(t));
            assert!(acts.is_empty(), "before the room is heard, at {t}: {acts:?}");
        }
        drift.heard(t);
        let mut rate = 1.0;
        for _ in 0..240 {
            t += 500;
            pos += 0.5 * rate;
            for act in drift.sample(pos, false, rate, t, room(t)) {
                match act {
                    Act::Speed(r) => rate = r,
                    Act::Seek(to) => panic!("a jump to {to} at {t}"),
                    _ => {}
                }
            }
        }
        let ahead = pos - room(t).unwrap().0;
        assert!(ahead.abs() <= NUDGE_THRESHOLD, "{ahead} s from the room");
        assert_eq!(rate, 1.0);
    }

    /// Session F113b: a seek cued to a place the room had left 7.6 s behind (a wait's seek,
    /// held through a catch-up) landed there at once, and the gap sat uncorrected for the
    /// rest of the 5 s window of the seat's own seek. Landed, a gap past the jump threshold
    /// is corrected as soon as the landing settles.
    #[test]
    fn a_cued_seek_that_landed_far_from_the_room_jumps_before_its_window_ends() {
        let mut drift = Drift::default();
        let room = |t: i64| Some((107.6 + t as f64 / 1000.0, true));
        drift.heard(-250);
        assert!(drift.sample(98.0, false, 1.0, -250, room(-250)).is_empty());
        drift.cued_seek(100.0, 0);
        let mut seek = None;
        for t in (250..EXPECT_SEEK_MS).step_by(250) {
            let acts = drift.sample(100.0 + (t - 250) as f64 / 1000.0, false, 1.0, t, room(t));
            if let Some(Act::Seek(to)) = acts.iter().find(|a| matches!(a, Act::Seek(_))) {
                seek = Some((t, *to));
                break;
            }
        }
        let (at, to) = seek.expect("a jump to the room inside the seek's window");
        assert!(at <= 250 + SETTLE_MS + 250, "jumped at {at} ms");
        assert!(
            (to - room(at).unwrap().0).abs() < 2.0,
            "to {to} with the room at {:?}",
            room(at)
        );
    }

    /// The gh runner's order of F1's band test (cf8cf9ee2, run 2 of 3): a seek cued while the
    /// room plays moved a player already on the room by nothing, so no jump showed where it
    /// landed, and at its window's end the last samples were taken for where it landed. The
    /// player had drifted a second off after landing; the window's end took that for the seek's
    /// miss, and moved a player a second off the room instead of nudging it.
    #[test]
    fn a_player_off_after_a_seek_that_showed_no_jump_is_nudged_not_moved() {
        let mut drift = Drift::default();
        let room = |t: i64| Some((13.0 + t as f64 / 1000.0, true));
        drift.heard(-250);
        assert!(drift.sample(12.75, false, 1.0, -250, room(-250)).is_empty());
        assert_eq!(drift.cued_seek_playing(13.0, 0), 13.0);
        let mut acts = Vec::new();
        for t in (250..8_000).step_by(250) {
            // On the room for 1 s, then drifting ahead with no jump, to 1.2 s by 3 s.
            let off = ((t - 1_000).max(0) as f64 * 0.0006).min(1.2);
            for act in drift.sample(13.0 + t as f64 / 1000.0 + off, false, 1.0, t, room(t)) {
                acts.push((t, act));
            }
        }
        assert!(!acts.iter().any(|(_, a)| matches!(a, Act::Seek(_))), "{acts:?}");
        assert!(acts.iter().any(|(_, a)| *a == Act::Speed(SLOWDOWN_RATE)), "{acts:?}");
    }

    /// With the room is within the trim's floor: a steadier gap under the bar is trimmed once
    /// (`a_player_a_little_off_is_trimmed_once`).
    #[test]
    fn a_player_with_the_room_is_left_alone() {
        let mut drift = Drift::default();
        let acts = run(
            &mut drift,
            0,
            20_000,
            |t| 10.0 + t as f64 / 1000.0,
            |t| 10.04 + t as f64 / 1000.0,
        );
        assert!(acts.is_empty(), "{acts:?}");
    }

    #[test]
    fn the_viewers_own_seek_is_heard_and_the_rooms_is_not() {
        let mut drift = Drift::default();
        assert!(drift.sample(10.0, false, 1.0, 0, None).is_empty());
        // The player said the viewer seeked (a seek no cue asked for).
        drift.viewer_seeked(1_000);
        assert_eq!(drift.sample(60.0, false, 1.0, 1_000, None), vec![Act::ViewerSeek(60.0)]);
        // The room's seek, cued here, isn't the viewer's.
        drift.cued_seek(120.0, 2_000);
        assert!(drift.sample(120.2, false, 1.0, 2_500, None).is_empty());
        // Paused, the position doesn't move: no seek.
        assert!(drift.sample(120.2, true, 1.0, 3_500, None).is_empty());
        assert!(drift.sample(120.2, true, 1.0, 6_500, None).is_empty());
    }

    /// F43 (R1): paused at 0:01, Ada had gone to 0:05 and then sought back to 0:00 with the
    /// controls. 0:01 was still among the room's last places, so the seek read as an echo of
    /// it (seeked, no act) and Ada stayed out of step with no sign. A seek asked for in the
    /// app's own controls is the viewer's, even onto a place the room was lately.
    #[test]
    fn a_seek_asked_for_in_the_controls_is_never_taken_for_an_echo() {
        let mut drift = Drift::default();
        let room_at = |pos| Some((pos, false));
        drift.cued_seek(1.0, 0);
        assert!(drift.sample(1.0, true, 1.0, 500, room_at(1.0)).is_empty());
        // The controls' seek to 0:05: the viewer's.
        drift.viewer_seeked(6_000);
        drift.viewer_asked(6_000);
        assert_eq!(
            drift.sample(5.0, true, 1.0, 6_100, room_at(1.0)),
            vec![Act::ViewerSeek(5.0)]
        );
        // And back to 0:00, a place within reach of 0:01, still a told one: the viewer's.
        drift.viewer_seeked(8_000);
        drift.viewer_asked(8_000);
        assert_eq!(
            drift.sample(0.0, true, 1.0, 8_100, room_at(5.0)),
            vec![Act::ViewerSeek(0.0)]
        );
        // A release's seek to a place the room was at minutes ago (600), asked: the viewer's.
        drift.placed(600.0);
        drift.viewer_seeked(20_000);
        drift.viewer_asked(20_000);
        assert_eq!(
            drift.sample(600.0, true, 1.0, 20_100, room_at(0.0)),
            vec![Act::ViewerSeek(600.0)]
        );
        // A cue from the room after the ask takes its place: landing there is the room's.
        drift.viewer_seeked(30_000);
        drift.viewer_asked(30_000);
        drift.cued_seek(42.0, 30_050);
        assert!(drift.sample(42.0, true, 1.0, 30_200, room_at(42.0)).is_empty());
    }

    #[test]
    fn a_told_place_reported_late_or_twice_is_never_the_viewers_seek() {
        let mut drift = Drift::default();
        let paused_at = |pos| Some((pos, false));
        // Paused for Ren at 0:12; the room seeks to 0:35. The player reports a stale 0:12 between
        // its reports of 0:35, the last of them long after the cue.
        assert!(drift.sample(12.0, true, 1.0, 0, paused_at(12.0)).is_empty());
        drift.cued_seek(35.0, 100);
        for (pos, at) in [(12.0, 600), (35.0, 1_500), (12.0, 2_000), (35.0, 3_000)] {
            assert!(
                drift.sample(pos, true, 1.0, at, paused_at(35.0)).is_empty(),
                "{pos} at {at}"
            );
        }
        // Past the window, going back to 0:12 is the viewer's own seek, and the room's place
        // after it is not.
        drift.viewer_seeked(9_000);
        assert_eq!(
            drift.sample(12.0, true, 1.0, 9_000, paused_at(35.0)),
            vec![Act::ViewerSeek(12.0)]
        );
        assert!(drift.sample(35.0, true, 1.0, 9_500, paused_at(35.0)).is_empty());
        // A player opening at the room's place (0:00, then 0:12.3) moved nothing.
        let mut drift = Drift::default();
        assert!(drift.sample(0.0, true, 1.0, 0, paused_at(12.3)).is_empty());
        assert!(drift.sample(12.3, true, 1.0, 400, paused_at(12.3)).is_empty());
        // The viewer's own seek away from the room's place still counts.
        drift.viewer_seeked(900);
        assert_eq!(
            drift.sample(40.0, true, 1.0, 900, paused_at(12.3)),
            vec![Act::ViewerSeek(40.0)]
        );
    }

    /// A player at `off` seconds from the room, sampled each second for `secs`, playing at
    /// whatever speed the drift asks for, with `jitter` added to each reported place. The acts,
    /// and how far off it ended.
    fn converge(off: f64, secs: i64, jitter: f64) -> (Vec<(i64, Act)>, f64) {
        let mut drift = Drift::default();
        let (mut pos, mut speed) = (100.0 + off, 1.0);
        let mut acts = Vec::new();
        for s in 0..=secs {
            let at = s * 1_000;
            let room = 100.0 + s as f64;
            let said = pos + if s % 2 == 0 { jitter } else { -jitter };
            for act in drift.sample(said, false, speed, at, Some((room, true))) {
                if let Act::Speed(rate) = act {
                    speed = rate;
                }
                acts.push((at, act));
            }
            pos += speed;
        }
        (acts, pos - (100.0 + (secs + 1) as f64))
    }

    #[test]
    fn a_player_a_second_or_two_off_is_nudged_back_without_a_seek() {
        // Session F1: players sat 1.1 to 1.5 s off the room for six minutes; nothing corrected
        // inside the jumps' 4 to 5 s.
        for off in [-1.5, 1.0] {
            let (acts, left) = converge(off, 30, 0.0);
            assert!(!acts.iter().any(|(_, a)| matches!(a, Act::Seek(_))), "{off}: {acts:?}");
            assert!(left.abs() <= 0.15, "{off}: still {left:.2} off: {acts:?}");
            let rate = if off < 0.0 { SPEEDUP_RATE } else { SLOWDOWN_RATE };
            assert!(acts.iter().all(|(_, a)| matches!(a, Act::Speed(_))), "{off}: {acts:?}");
            corrected_once(&acts, rate, &format!("{off}: one nudge and back: {acts:?}"));
        }
    }

    #[test]
    fn a_player_close_to_the_room_is_never_nudged_back_and_forth() {
        // Reports a few tenths either side of the room, as players' samples wobble: no act.
        let (acts, _) = converge(0.2, 120, 0.25);
        assert!(acts.is_empty(), "{acts:?}");
        // Nudged back from 0.8 s behind, then wobbling: only ever sped up, never slowed (a
        // wobbling sample can end the first correction short, and with the bar at 0.3 a second
        // finishes it, F69), and then left alone.
        let (acts, _) = converge(-0.8, 120, 0.2);
        let speeds: Vec<f64> = acts
            .iter()
            .filter_map(|(_, a)| if let Act::Speed(r) = a { Some(*r) } else { None })
            .collect();
        assert!(speeds.iter().all(|r| *r != SLOWDOWN_RATE), "back and forth: {acts:?}");
        assert!(speeds.len() <= 4, "{acts:?}");
        assert_eq!(speeds.last(), Some(&1.0), "{acts:?}");
        let last = acts.last().map_or(0, |(at, _)| *at);
        assert!(last < 60_000, "still acting after a minute: {acts:?}");
    }

    #[test]
    fn a_slowed_player_that_fell_behind_goes_back_to_normal_speed() {
        // Neon: slowed at +1.7 s, then a short stall put it 0.2 s behind; it stayed at 0.95x.
        let mut drift = Drift::default();
        let room = |at: i64| Some((10.0 + at as f64 / 1000.0, true));
        let mut acts = drift.sample(11.7, false, 1.0, 0, room(0));
        assert_eq!(acts, [Act::Speed(SLOWDOWN_RATE)]);
        let mut pos = 10.8;
        let mut rate = SLOWDOWN_RATE;
        for at in (1_000..=6_000).step_by(1_000) {
            for act in drift.sample(pos, false, rate, at, room(at)) {
                if let Act::Speed(r) = act {
                    rate = r;
                }
                acts.push(act);
            }
            pos += rate;
        }
        assert_eq!(acts.last(), Some(&Act::Speed(1.0)), "{acts:?}");
        assert_eq!(rate, 1.0, "back at normal speed: {acts:?}");
    }

    #[test]
    fn a_seek_toward_the_rooms_place_is_never_the_viewers() {
        // Even when the player says a seek began: closer to where the room is, it caught up.
        let mut drift = Drift::default();
        let room = Some((35.0, false));
        drift.sample(4.0, true, 1.0, 0, room);
        drift.viewer_seeked(500);
        let acts = drift.sample(30.0, true, 1.0, 1_000, room);
        assert!(!acts.iter().any(|a| matches!(a, Act::ViewerSeek(_))), "{acts:?}");
        // Away from it, it is the viewer's.
        drift.viewer_seeked(1_500);
        let acts = drift.sample(4.0, true, 1.0, 2_000, room);
        assert!(acts.contains(&Act::ViewerSeek(4.0)), "{acts:?}");
    }

    /// Session F121: the viewer let go of a scrub at 700 before the player took the room's seek
    /// to 600, so the player jumped from 13 toward the room's place but stopped 100 s past it.
    /// That is no catching up: it is the viewer's.
    #[test]
    fn a_viewers_seek_far_past_the_rooms_place_is_the_viewers() {
        let mut drift = Drift::default();
        let room = Some((600.0, false));
        drift.sample(13.0, true, 1.0, 0, room);
        drift.cued_seek(600.0, 100);
        drift.viewer_seeked(500);
        let acts = drift.sample(700.0, true, 1.0, 1_000, room);
        assert!(acts.contains(&Act::ViewerSeek(700.0)), "{acts:?}");
    }

    #[test]
    fn a_slow_decoders_bursts_and_catch_up_are_never_the_viewers_seek() {
        // Android, a phone emulator decoding in software: time-pos arrives in bursts, and the
        // player climbs to the room's place in 2-6 s steps as it is moved up. Every step was
        // said as "You jumped". Without the player saying the viewer seeked, none is.
        let mut drift = Drift::default();
        let room_at = |at: i64| Some((25.0 + at as f64 / 1000.0, true));
        let mut acts = Vec::new();
        // Opening at 0:00 while the room is at 0:25, then bursts: nothing, then 3 s at once.
        for (pos, at) in [
            (0.0, 0),
            (2.0, 400),
            (2.1, 2_400),
            (3.0, 3_000),
            (7.0, 3_200),
            (10.0, 5_800),
            (19.0, 6_000),
            (23.0, 9_000),
            (26.0, 9_100),
            (29.0, 12_500),
            (31.0, 12_600),
            (36.0, 13_000),
            (38.5, 13_500),
            // Then it plays evenly, still 6 s behind.
            (35.0, 16_000),
            (37.0, 18_000),
        ] {
            acts.extend(drift.sample(pos, false, 1.0, at, room_at(at)));
        }
        assert!(!acts.iter().any(|a| matches!(a, Act::ViewerSeek(_))), "{acts:?}");
        // Once it plays evenly it is moved up to the room; the room never follows it.
        assert!(acts.iter().any(|a| matches!(a, Act::Seek(_))), "{acts:?}");
        // The same steps while the room waits, paused at 0:35 (wait-loading, carried-on).
        let mut drift = Drift::default();
        drift.placed(35.0);
        drift.cued_seek(35.0, 0);
        let mut acts = Vec::new();
        for (pos, at) in
            [(17.0, 6_000), (23.0, 9_000), (26.0, 12_000), (29.0, 15_000), (31.0, 18_000)]
        {
            acts.extend(drift.sample(pos, false, 1.0, at, Some((35.0, false))));
        }
        assert!(!acts.iter().any(|a| matches!(a, Act::ViewerSeek(_))), "{acts:?}");
        // The viewer's own seek, said by the player, still counts in the middle of it.
        drift.viewer_seeked(18_500);
        assert_eq!(
            drift.sample(80.0, false, 1.0, 18_600, Some((35.0, false))),
            vec![Act::ViewerSeek(80.0)]
        );
        // Once: the next jump without a new word from the player is not.
        assert!(drift.sample(10.0, false, 1.0, 19_000, Some((35.0, false))).is_empty());
    }

    #[test]
    fn a_lagging_player_after_a_carry_on_is_behind_not_the_viewers_seek() {
        // Windows, a slow guest: Mika carried on at 0:35 and the room plays on. The player takes
        // the carry-on, then its samples stall for 46 s and it reports 0:36 with the room at
        // 1:22: "You jumped from 1:22 to 0:36" was said.
        let mut drift = Drift::default();
        let room_at = |at: i64| Some((35.0 + at as f64 / 1000.0, true));
        drift.placed(35.0);
        drift.cued_seek(35.0, 0);
        assert!(drift.sample(35.0, false, 1.0, 200, room_at(200)).is_empty());
        assert!(drift.sample(35.8, false, 1.0, 1_000, room_at(1_000)).is_empty());
        let mut acts = drift.sample(36.4, false, 1.0, 47_000, room_at(47_000));
        acts.extend(drift.sample(36.9, false, 1.0, 47_500, room_at(47_500)));
        assert!(!acts.iter().any(|a| matches!(a, Act::ViewerSeek(_))), "{acts:?}");
        // Playing again, it is moved up to the room instead, once settled.
        let acts = drift.sample(39.4, false, 1.0, 50_000, room_at(50_000));
        assert!(acts.iter().any(|a| matches!(a, Act::Seek(_))), "{acts:?}");
        // A viewer's own seek back past where the player was still counts.
        let mut drift = Drift::default();
        assert!(drift.sample(80.0, false, 1.0, 0, None).is_empty());
        drift.viewer_seeked(1_000);
        assert_eq!(drift.sample(20.0, false, 1.0, 1_000, None), vec![Act::ViewerSeek(20.0)]);
    }

    #[test]
    fn the_rooms_old_places_reported_after_the_window_are_never_the_viewers_seek() {
        // After play: the room was written at 0:12 and plays on. The player opens slowly, past
        // the cue's window: its file start, then the place it was opened at, then a frozen frame
        // saying 0:12 again.
        let mut drift = Drift::default();
        let playing_from_12 = |at: i64| Some((12.0 + at as f64 / 1000.0, true));
        drift.placed(12.0);
        drift.cued_seek(12.1, 100);
        for (pos, at) in [(0.0, 6_500), (12.0, 6_700), (19.0, 7_000), (12.0, 7_500)] {
            let acts = drift.sample(pos, false, 1.0, at, playing_from_12(at));
            assert!(
                !acts.iter().any(|a| matches!(a, Act::ViewerSeek(_))),
                "{pos} at {at}: {acts:?}"
            );
        }
        // Waiting: paused at 0:12, Mika sought to 0:35. Long after, the player says 0:12 again,
        // then 0:35 where it is.
        let mut drift = Drift::default();
        let paused_at = |pos| Some((pos, false));
        drift.placed(12.0);
        drift.placed(35.0);
        drift.cued_seek(35.0, 0);
        for (pos, at) in [(35.0, 1_000), (35.0, 7_000), (12.0, 8_000), (35.0, 8_500)] {
            assert!(
                drift.sample(pos, true, 1.0, at, paused_at(35.0)).is_empty(),
                "{pos} at {at}"
            );
        }
        // The viewer's own seek somewhere new still counts.
        drift.viewer_seeked(9_000);
        assert_eq!(
            drift.sample(50.0, true, 1.0, 9_000, paused_at(35.0)),
            vec![Act::ViewerSeek(50.0)]
        );
    }

    #[test]
    fn only_the_last_few_places_are_kept() {
        let mut drift = Drift::default();
        for pos in [10.0, 20.0, 30.0, 40.0, 50.0, 20.0] {
            drift.placed(pos);
        }
        assert_eq!(drift.told, vec![30.0, 40.0, 50.0, 20.0]);
    }

    /// Session F40: Behind stood through a pause ("4 s behind" in a paused room). The pause ends
    /// it; a nudge under way is kept and undone after the resume, and Behind comes back only
    /// once the player is still more than 3 s behind for 4 s of play again.
    #[test]
    fn a_paused_room_ends_behind_and_keeps_the_nudge_for_the_resume() {
        let mut drift = Drift::default();
        // 3.5 s behind: sped up, and Behind after 4 s.
        let acts = run(
            &mut drift,
            0,
            5_000,
            |t| 10.0 + t as f64 / 1000.0,
            |t| 13.5 + t as f64 / 1000.0,
        );
        assert!(acts.contains(&(0, Act::Speed(SPEEDUP_RATE))), "{acts:?}");
        assert!(acts.contains(&(4_000, Act::Behind(true))), "{acts:?}");
        assert!(drift.behind());
        drift.room_paused();
        assert!(!drift.behind());
        // Paused a while: nothing to say.
        for t in [6_000, 8_000, 10_000] {
            assert!(drift.sample(15.0, true, SPEEDUP_RATE, t, Some((18.5, false))).is_empty());
        }
        // Played again, still 3.5 s behind: the nudge goes on (no Speed again), and Behind comes
        // back after 4 s of play, not at once.
        let acts = run(
            &mut drift,
            11_000,
            16_000,
            |t| 15.0 + (t - 11_000) as f64 / 1000.0,
            |t| 18.5 + (t - 11_000) as f64 / 1000.0,
        );
        assert!(!acts.iter().any(|(_, a)| matches!(a, Act::Speed(_))), "{acts:?}");
        assert_eq!(
            acts.iter()
                .filter(|(_, a)| *a == Act::Behind(true))
                .map(|(t, _)| *t)
                .collect::<Vec<_>>(),
            [15_000]
        );
        // Caught up: the nudge is undone.
        let acts = run(
            &mut drift,
            17_000,
            30_000,
            |t| 18.5 + (t - 11_000) as f64 / 1000.0,
            |t| 18.5 + (t - 11_000) as f64 / 1000.0,
        );
        assert!(acts.iter().any(|(_, a)| *a == Act::Speed(1.0)), "{acts:?}");
    }

    /// Session F47: Linux's player raced ahead after an A/V desync, 602 s to 1078 s in 31 s,
    /// sampled every 200 ms. Each sample jumped more than playing explains, and each jump
    /// settled for 2 s, so no correction came until the race slowed. A runaway is moved back to
    /// the room at once, and again after each cued seek's window while it keeps running.
    #[test]
    fn a_player_racing_away_from_the_room_is_moved_back_at_once() {
        let mut drift = Drift::default();
        let room = |t: i64| Some((600.0 + t as f64 / 1000.0, true));
        // With the room, then racing: 8x from 1 s on.
        let pos = |t: i64| {
            if t < 1_000 {
                600.0 + t as f64 / 1000.0
            } else {
                601.0 + (t - 1_000) as f64 / 125.0
            }
        };
        let mut seeks = Vec::new();
        let mut t = 0;
        while t <= 12_000 {
            for act in drift.sample(pos(t), false, 1.0, t, room(t)) {
                if let Act::Seek(to) = act {
                    seeks.push((t, to));
                }
            }
            t += 200;
        }
        // Its first jump lands near the room's place and settles; after that it is moved back
        // as soon as the settle ends (about 2 s into the race), not when the race ends at 12 s.
        let first = seeks.first().expect("a seek while it raced");
        assert!(first.0 <= 3_500, "first seek at {} ms: {seeks:?}", first.0);
        assert!((first.1 - (600.0 + first.0 as f64 / 1000.0)).abs() < 0.5, "{seeks:?}");
        // Still running off: moved back again after each seek's window, not left for 10 s.
        assert!(seeks.len() >= 2, "{seeks:?}");
    }

    #[test]
    fn far_behind_moves_on_and_reads_behind_until_caught_up() {
        let behind = |acts: Vec<(i64, Act)>| -> Vec<(i64, Act)> {
            acts.into_iter().filter(|(_, a)| matches!(a, Act::Behind(_))).collect()
        };
        let mut drift = Drift::default();
        // 6 s behind from the start: moved on once (after the settle), and Behind after 4 s.
        let acts =
            run(&mut drift, 0, 5_000, |t| t as f64 / 1000.0, |t| 6.0 + t as f64 / 1000.0);
        assert!(acts.contains(&(0, Act::Seek(6.25))), "{acts:?}");
        let mut drift = Drift::default();
        // 3.5 s behind: no seek (under 5 s), sped up, and Behind after 4 s whatever the speed.
        let acts =
            run(&mut drift, 0, 6_000, |t| t as f64 / 1000.0, |t| 3.5 + t as f64 / 1000.0);
        assert_eq!(acts.first(), Some(&(0, Act::Speed(SPEEDUP_RATE))), "{acts:?}");
        assert!(!acts.iter().any(|(_, a)| matches!(a, Act::Seek(_))), "{acts:?}");
        assert_eq!(behind(acts), vec![(4_000, Act::Behind(true))]);
        // Caught up within 1 s for 2 s: Behind ends.
        let acts = run(
            &mut drift,
            7_000,
            11_000,
            |t| 0.5 + t as f64 / 1000.0,
            |t| 1.0 + t as f64 / 1000.0,
        );
        assert_eq!(behind(acts), vec![(9_000, Act::Behind(false))]);
    }

    #[test]
    fn ahead_slows_down_and_far_ahead_moves_back() {
        let mut drift = Drift::default();
        let acts =
            run(&mut drift, 0, 3_000, |t| 2.0 + t as f64 / 1000.0, |t| t as f64 / 1000.0);
        assert_eq!(acts.first(), Some(&(0, Act::Speed(SLOWDOWN_RATE))));
        // 4.5 s ahead is still slowed, not moved.
        let mut drift = Drift::default();
        let acts =
            run(&mut drift, 0, 3_000, |t| 4.5 + t as f64 / 1000.0, |t| t as f64 / 1000.0);
        assert_eq!(acts, vec![(0, Act::Speed(SLOWDOWN_RATE))]);
        let mut drift = Drift::default();
        let acts =
            run(&mut drift, 0, 3_000, |t| 5.5 + t as f64 / 1000.0, |t| t as f64 / 1000.0);
        assert_eq!(acts.first(), Some(&(0, Act::Seek(0.0))));
    }

    /// The gap between a player and the room at each sample: (ms, seconds ahead).
    type Gaps = Vec<(i64, f64)>;

    /// A player that takes what the drift asks `lag` ms late, sampled once a second for `secs`
    /// seconds, starting `gap` seconds ahead of a room that plays from 100 s. Returns the acts
    /// and the gap at every sample.
    fn follow(gap: f64, lag: i64, secs: i64) -> (Vec<(i64, Act)>, Gaps) {
        let mut drift = Drift::default();
        let (mut pos, mut rate) = (100.0 + gap, 1.0);
        let mut pending: Vec<(i64, Act)> = Vec::new();
        let (mut acts, mut gaps) = (Vec::new(), Vec::new());
        let step = 100;
        for t in (0..=secs * 1_000).step_by(step as usize) {
            for (_, act) in pending.extract_if(.., |(at, _)| *at <= t) {
                match act {
                    Act::Speed(r) => rate = r,
                    Act::Seek(to) => pos = to,
                    _ => {}
                }
            }
            let room = 100.0 + t as f64 / 1000.0;
            if t % 1_000 == 0 {
                gaps.push((t, pos - room));
                for act in drift.sample(pos, false, rate, t, Some((room, true))) {
                    acts.push((t, act));
                    pending.push((t + lag, act));
                }
            }
            pos += rate * step as f64 / 1000.0;
        }
        (acts, gaps)
    }

    /// The speeds asked for, in order.
    fn speeds(acts: &[(i64, Act)]) -> Vec<f64> {
        acts.iter()
            .filter_map(|(_, a)| if let Act::Speed(r) = a { Some(*r) } else { None })
            .collect()
    }

    /// One correction at `rate` and back to normal speed, then at most one trim of what it left
    /// (a correction ends [`NUDGE_RESET`] short, session F108): never more, so never back and
    /// forth.
    fn corrected_once(acts: &[(i64, Act)], rate: f64, said: &str) {
        let speeds = speeds(acts);
        assert!(speeds.len() >= 2 && speeds[..2] == [rate, 1.0], "{said}");
        assert!(speeds.len() == 2 || (speeds.len() == 4 && speeds[3] == 1.0), "{said}");
    }

    #[test]
    fn a_player_off_by_a_second_or_two_is_brought_back_by_speed_alone() {
        // Real players sat 1.4 s behind for 6 minutes under the old thresholds.
        for (gap, rate) in
            [(-1.5_f64, SPEEDUP_RATE), (1.0, SLOWDOWN_RATE), (-4.8, SPEEDUP_RATE)]
        {
            for lag in [0, 2_000, 4_000] {
                let secs = if gap.abs() > 2.0 { 120 } else { 45 };
                let (acts, gaps) = follow(gap, lag, secs);
                let said = format!("gap {gap} lag {lag}: {acts:?}");
                assert!(!acts.iter().any(|(_, a)| matches!(a, Act::Seek(_))), "{said}");
                // One correction, one way, then normal speed: no flipping between rates.
                corrected_once(&acts, rate, &said);
                // Within about 30 s for a gap of 1.5 s or less, even a player 2 s late.
                let back = gaps.iter().find(|(_, g)| g.abs() <= 0.25).map(|(t, _)| *t);
                if gap.abs() <= 1.5 && lag <= 2_000 {
                    assert!(back.is_some_and(|t| t <= 31_000), "{back:?} {said}");
                }
                // It never ran past the room into the other band, and ends close to it.
                assert!(
                    gaps.iter().all(|(_, g)| g * gap.signum() > -NUDGE_THRESHOLD),
                    "{gaps:?}"
                );
                let end = gaps.last().unwrap().1;
                assert!(end.abs() <= 0.3, "ends {end:.3} {said}");
            }
        }
    }

    #[test]
    fn a_player_a_little_off_is_trimmed_once() {
        // Linux sat steady at -0.25 for 12 minutes (R1, all-12), under the bar: left alone until
        // 0.6.1, now trimmed once to the room by speed (session F108).
        for gap in [0.25, -0.25, 0.28, -0.28] {
            let (acts, gaps) = follow(gap, 0, 60);
            let rate = if gap < 0.0 { SPEEDUP_RATE } else { SLOWDOWN_RATE };
            assert_eq!(speeds(&acts), vec![rate, 1.0], "{gap}: {acts:?}");
            let end = gaps.last().unwrap().1;
            assert!(end.abs() <= TRIM_FLOOR + 0.01, "{gap} ends {end:.3}: {acts:?}");
        }
    }

    /// Session F69: after a carry-on restart Android sat 0.33 to 0.37 s behind the room for
    /// minutes, never nudged, outside the session's ±0.3 s bar. A gap that holds is brought back
    /// inside 0.1 s, by speed alone, in one correction.
    #[test]
    fn a_player_steadily_a_third_of_a_second_off_is_brought_back() {
        for gap in [-0.37_f64, 0.37] {
            let (acts, gaps) = follow(gap, 0, 60);
            let rate = if gap < 0.0 { SPEEDUP_RATE } else { SLOWDOWN_RATE };
            corrected_once(&acts, rate, &format!("{gap}: {acts:?}"));
            assert!(!acts.iter().any(|(_, a)| matches!(a, Act::Seek(_))), "{acts:?}");
            let end = gaps.last().unwrap().1;
            assert!(end.abs() <= NUDGE_RESET, "{gap} ends {end:.3}: {gaps:?}");
        }
    }

    /// F69: one sample's spike past the bar (players' reports jump up to ~0.27 s) starts no
    /// correction: only a gap the last few samples hold does. (The steady gap is within the
    /// trim's floor, so nothing else corrects it either.)
    #[test]
    fn one_outlier_sample_past_the_bar_starts_no_nudge() {
        let mut drift = Drift::default();
        let mut acts = Vec::new();
        for s in 0..60_i64 {
            let room = 100.0 + s as f64;
            let off = if s == 30 { -0.4 } else { -0.04 };
            acts.extend(drift.sample(room + off, false, 1.0, s * 1_000, Some((room, true))));
        }
        assert!(acts.is_empty(), "{acts:?}");
    }

    /// A jump lands [`FASTFORWARD_EXTRA`] ahead, at normal speed. A player that took no time to
    /// load keeps that extra; once it has held, one trim closes it to the room.
    #[test]
    fn far_off_jumps_and_normal_speed_follows_the_seek() {
        let (acts, gaps) = follow(-6.0, 0, 30);
        assert_eq!(acts.first(), Some(&(0, Act::Seek(100.25))), "{acts:?}");
        assert_eq!(
            acts.iter().filter(|(_, a)| matches!(a, Act::Seek(_))).count(),
            1,
            "{acts:?}"
        );
        assert!(
            acts.iter().all(|(t, a)| !matches!(a, Act::Speed(_)) || *t >= TRIM_FOR_MS),
            "{acts:?}"
        );
        assert_eq!(speeds(&acts), vec![SLOWDOWN_RATE, 1.0], "{acts:?}");
        assert!(gaps.last().unwrap().1.abs() <= TRIM_FLOOR + 0.01, "{gaps:?}");
    }

    #[test]
    fn a_seek_puts_a_corrected_player_back_to_normal_speed() {
        let room = |at: i64| Some((100.0 + at as f64 / 1000.0, true));
        // Sped up, 2 s behind; then the room seeks it and the player lands there.
        let mut drift = Drift::default();
        assert_eq!(drift.sample(98.0, false, 1.0, 0, room(0)), [Act::Speed(SPEEDUP_RATE)]);
        assert!(drift.sample(99.05, false, SPEEDUP_RATE, 1_000, room(1_000)).is_empty());
        drift.cued_seek(150.0, 1_500);
        assert_eq!(
            drift.sample(150.0, false, SPEEDUP_RATE, 2_000, room(2_000)),
            [Act::Speed(1.0)]
        );
        // Slowed, then the viewer seeks: normal speed with the viewer's seek.
        let mut drift = Drift::default();
        assert_eq!(drift.sample(102.0, false, 1.0, 0, room(0)), [Act::Speed(SLOWDOWN_RATE)]);
        drift.viewer_seeked(900);
        assert_eq!(
            drift.sample(40.0, false, SLOWDOWN_RATE, 1_000, room(1_000)),
            [Act::Speed(1.0), Act::ViewerSeek(40.0)]
        );
        // Sped up when a new file comes: normal speed on its first sample.
        let mut drift = Drift::default();
        assert_eq!(drift.sample(98.0, false, 1.0, 0, room(0)), [Act::Speed(SPEEDUP_RATE)]);
        drift.reset();
        assert_eq!(drift.sample(0.0, false, SPEEDUP_RATE, 1_000, None), [Act::Speed(1.0)]);
        assert!(drift.sample(1.0, false, 1.0, 2_000, None).is_empty());
    }

    /// Neon 6a: a paused room that plays again moves a player 0.6 s off to its place, a seek
    /// too small to read as a jump. The gap is gone, so is the speed sized for it.
    #[test]
    fn a_small_cued_seek_puts_a_corrected_player_back_to_normal_speed() {
        let room = |at: i64| Some((100.0 + at as f64 / 1000.0, true));
        let mut drift = Drift::default();
        assert_eq!(drift.sample(98.0, false, 1.0, 0, room(0)), [Act::Speed(SPEEDUP_RATE)]);
        assert!(drift.sample(99.05, false, SPEEDUP_RATE, 1_000, room(1_000)).is_empty());
        // The room pauses at 101.6 with the player at 101.0, then plays from 101.6.
        assert!(
            drift.sample(101.0, true, SPEEDUP_RATE, 2_000, Some((101.6, false))).is_empty()
        );
        drift.cued_seek(101.6, 3_000);
        assert_eq!(
            drift.sample(101.6, false, SPEEDUP_RATE, 3_500, Some((101.6, true))),
            [Act::Speed(1.0)]
        );
        assert!(drift.sample(102.1, false, 1.0, 4_000, Some((102.1, true))).is_empty());
    }

    #[test]
    fn nothing_is_corrected_while_the_room_waits_or_the_player_is_paused() {
        let mut drift = Drift::default();
        assert!(drift.sample(10.0, false, 1.0, 0, Some((30.0, false))).is_empty());
        assert!(drift.sample(10.0, true, 1.0, 1_000, Some((30.0, true))).is_empty());
    }

    /// A seat's gaps to the room (ms, s) and drift's acts (ms, act).
    type Run = (Vec<(i64, f64)>, Vec<(i64, Act)>);

    /// A player at `from` that takes every seek `seek_ms` after it is told, sampled every 200 ms
    /// from `cue_at` with a room playing from 100 s at 0: told the room's place at `cue_at`, as
    /// the engine tells it (`cue`), and doing what drift asks after. Returns its gaps to the room
    /// (ms, s) and drift's acts.
    fn slow_seeker(
        drift: &mut Drift,
        seek_ms: i64,
        from: f64,
        cue_at: i64,
        until: i64,
        cue: impl Fn(&mut Drift, f64, i64) -> f64,
    ) -> Run {
        let room = |t: i64| 100.0 + t as f64 / 1000.0;
        let (mut pos, mut rate, mut pending) = (from, 1.0, None::<(f64, i64)>);
        let (mut gaps, mut acts) = (Vec::new(), Vec::new());
        let mut t = cue_at;
        while t <= until {
            if t == cue_at {
                pending = Some((cue(drift, room(t), t), t + seek_ms));
            }
            if let Some((to, at)) = pending
                && t >= at
            {
                pos = to + (t - at) as f64 / 1000.0 * rate;
                pending = None;
            }
            for act in drift.sample(pos, false, rate, t, Some((room(t), true))) {
                match act {
                    Act::Speed(r) => rate = r,
                    Act::Seek(to) => pending = Some((to, t + seek_ms)),
                    _ => {}
                }
                acts.push((t, act));
            }
            gaps.push((t, pos - room(t)));
            t += 200;
            pos += 0.2 * rate;
        }
        (gaps, acts)
    }

    /// F108 (b): a seek cued while the room plays that takes 400 ms lands 0.4 s behind. Its
    /// landing is measured: a correction closes the gap, never a second jump, the seat's lead is
    /// learned, and the next cue aims ahead by it and lands on the room with nothing to correct.
    #[test]
    fn a_slow_seeks_landing_is_closed_and_the_next_cue_leads_by_it() {
        let mut drift = Drift::default();
        let (gaps, acts) = slow_seeker(&mut drift, 400, 0.0, 1_000, 12_000, |d, place, t| {
            d.cued_seek_playing(place, t)
        });
        assert!(!acts.iter().any(|(_, a)| matches!(a, Act::Seek(_))), "{acts:?}");
        assert!(acts.iter().any(|(_, a)| *a == Act::Speed(SPEEDUP_RATE)), "{acts:?}");
        for &(t, gap) in gaps.iter().filter(|(t, _)| *t >= 10_000) {
            assert!(gap.abs() <= 0.05, "{gap:+.3} s off at {t}: {acts:?}");
        }
        assert!((drift.lead() - 0.4).abs() <= 0.05, "lead {}", drift.lead());
        // A new file: the seat's lead stays.
        drift.reset();
        let (gaps, acts) = slow_seeker(&mut drift, 400, 0.0, 1_000, 6_000, |d, place, t| {
            d.cued_seek_playing(place, t)
        });
        let landed: Vec<_> = gaps.iter().filter(|(t, _)| *t >= 2_000).collect();
        assert!(landed.iter().all(|(_, gap)| gap.abs() <= 0.05), "{landed:?}");
        let corrected = acts.iter().filter(|(_, a)| !matches!(a, Act::Speed(r) if *r == 1.0));
        assert_eq!(corrected.count(), 0, "{acts:?}");
    }

    /// F108 (b): a landing more than a second off (a seek that took 1.5 s) is aimed again with
    /// the lead learned from it, once; what is left of that is corrected, never a third jump.
    #[test]
    fn a_landing_a_second_or_more_off_is_aimed_again_once_with_the_lead() {
        let mut drift = Drift::default();
        let (gaps, acts) = slow_seeker(&mut drift, 1_400, 0.0, 1_000, 20_000, |d, place, t| {
            d.cued_seek_playing(place, t)
        });
        let seeks = acts.iter().filter(|(_, a)| matches!(a, Act::Seek(_))).count();
        assert_eq!(seeks, 1, "{acts:?}");
        let (_, last) = gaps.last().unwrap();
        assert!(last.abs() <= 0.1, "{last:+.3} s off at the end: {acts:?}");
    }

    /// F108 (b): a seek cued with the plain [`Drift::cued_seek`] (the room paused or waiting)
    /// isn't measured, and a small seek with no jump to show its landing teaches nothing while
    /// its window lasts (its samples then could be from before it landed).
    #[test]
    fn only_a_landing_seen_to_jump_while_the_room_plays_is_measured() {
        let mut drift = Drift::default();
        let (_, acts) = slow_seeker(&mut drift, 400, 0.0, 1_000, 3_000, |d, place, t| {
            d.cued_seek(place, t);
            place
        });
        assert!(acts.is_empty(), "{acts:?}");
        assert_eq!(drift.lead(), 0.0);
        // 0.6 s behind at the cue: the seek moves it less than a jump.
        let mut drift = Drift::default();
        let (_, acts) = slow_seeker(&mut drift, 400, 100.4, 1_000, 3_000, |d, place, t| {
            d.cued_seek_playing(place, t)
        });
        assert!(acts.is_empty(), "{acts:?}");
        assert_eq!(drift.lead(), 0.0);
    }

    /// An episode's start while the room plays (session F108, Android's roll to episode 8): the
    /// room at 0 when the player opens at 0, and its two Playing reports cue the room's place,
    /// at 0.141 and at 1.035, each taking `seek_ms` to land. Samples every 200 ms to `until`.
    fn roll(drift: &mut Drift, seek_ms: i64, until: i64) -> Run {
        let room = |t: i64| t as f64 / 1000.0;
        let (mut pos, mut rate, mut pending) = (0.0, 1.0, None::<(f64, i64)>);
        let (mut gaps, mut acts) = (Vec::new(), Vec::new());
        let mut t = 0;
        while t <= until {
            for cue_at in [141, 1_035] {
                if (t..t + 200).contains(&cue_at) {
                    pending =
                        Some((drift.cued_seek_playing(room(cue_at), cue_at), cue_at + seek_ms));
                }
            }
            if let Some((to, at)) = pending
                && t >= at
            {
                pos = to + (t - at) as f64 / 1000.0 * rate;
                pending = None;
            }
            for act in drift.sample(pos, false, rate, t, Some((room(t), true))) {
                match act {
                    Act::Speed(r) => rate = r,
                    Act::Seek(to) => pending = Some((to, t + seek_ms)),
                    _ => {}
                }
                acts.push((t, act));
            }
            gaps.push((t, pos - room(t)));
            t += 200;
            pos += 0.2 * rate;
        }
        (gaps, acts)
    }

    /// F108 (Android's roll): an episode start's seeks are too small to show their landing as a
    /// jump, and the player sat 0.356 s behind for minutes. Once the seek's window is over, its
    /// steady gap is measured: closed with a correction, the lead learned, and the next episode
    /// starts on the room.
    #[test]
    fn an_episode_starts_small_seeks_are_measured_and_the_next_start_lands_on_the_room() {
        let mut drift = Drift::default();
        let (gaps, acts) = roll(&mut drift, 400, 16_000);
        assert!(!acts.iter().any(|(_, a)| matches!(a, Act::Seek(_))), "{acts:?}");
        assert!(acts.iter().any(|(_, a)| *a == Act::Speed(SPEEDUP_RATE)), "{acts:?}");
        for &(t, gap) in gaps.iter().filter(|(t, _)| *t >= 15_000) {
            assert!(gap.abs() <= 0.05, "{gap:+.3} s off at {t}: {acts:?}");
        }
        assert!((drift.lead() - 0.4).abs() <= 0.05, "lead {}", drift.lead());
        // The next episode: led by it, on the room from its landing, nothing to correct.
        drift.reset();
        let (gaps, acts) = roll(&mut drift, 400, 8_000);
        let landed: Vec<_> = gaps.iter().filter(|(t, _)| *t >= 1_600).collect();
        assert!(landed.iter().all(|(_, gap)| gap.abs() <= 0.05), "{landed:?}");
        let corrected = acts.iter().filter(|(_, a)| !matches!(a, Act::Speed(r) if *r == 1.0));
        assert_eq!(corrected.count(), 0, "{acts:?}");
    }

    /// Session F108, R1r step 7 (Android): at the carry-on the player rested paused right at the
    /// room's place, and was cued there plus the seat's lead (0.445 s, learned from a reopen's
    /// slow seek). From a pause at the place the seek took no time, so it played on 0.445 s ahead
    /// for 6 s before one correction. A paused player is cued to the room's place itself, and
    /// what it does there teaches nothing of how long its seeks take while playing.
    #[test]
    fn a_paused_player_is_cued_to_the_playing_rooms_place_without_the_seats_lead() {
        let mut drift = Drift::default();
        slow_seeker(&mut drift, 400, 0.0, 1_000, 12_000, |d, place, t| {
            d.cued_seek_playing(place, t)
        });
        let lead = drift.lead();
        assert!((lead - 0.4).abs() <= 0.05, "lead {lead}");
        // The room waits at 300: the player rests there, paused.
        let mut t = 20_000;
        for _ in 0..5 {
            drift.sample(300.0, true, 1.0, t, Some((300.0, false)));
            t += 200;
        }
        // The room carries on from 300 at `t0`; the cue comes 14 ms later.
        let t0 = t;
        let room = |t: i64| 300.0 + (t - t0) as f64 / 1000.0;
        let to = drift.cued_seek_playing(room(t0 + 14), t0 + 14);
        assert!(
            (to - room(t0 + 14)).abs() <= 0.001,
            "aimed {:+.3} past the room",
            to - room(t0)
        );
        // It seeks at once and plays 30 ms after the cue.
        let mut acts = Vec::new();
        let mut t = t0 + 200;
        while t <= t0 + 20_000 {
            let pos = to + (t - t0 - 44) as f64 / 1000.0;
            acts.extend(drift.sample(pos, false, 1.0, t, Some((room(t), true))));
            t += 200;
        }
        assert!(acts.is_empty(), "{acts:?}");
        assert_eq!(drift.lead(), lead, "the seat's lead");
    }

    /// Samples every 200 ms of a player at `off(t)` from a room playing from 100 s, for `secs`,
    /// doing what drift asks at once: its gaps to the room (ms, s) and drift's acts.
    fn trimmed(secs: i64, off: impl Fn(i64) -> f64) -> Run {
        let mut drift = Drift::default();
        let (mut extra, mut rate) = (0.0, 1.0);
        let (mut gaps, mut acts) = (Vec::new(), Vec::new());
        for t in (0..=secs * 1_000).step_by(200) {
            let room = 100.0 + t as f64 / 1000.0;
            let pos = room + off(t) + extra;
            gaps.push((t, pos - room));
            for act in drift.sample(pos, false, rate, t, Some((room, true))) {
                if let Act::Speed(r) = act {
                    rate = r;
                }
                acts.push((t, act));
            }
            extra += (rate - 1.0) * 0.2;
        }
        (gaps, acts)
    }

    /// Session F108 (R1r): offsets under the bar stayed for good, by design: Android -0.067
    /// after its player gave up 50 ms at +190 s, the iPad -0.08 where a correction stopped and
    /// -0.116 after a 35 ms drop, Linux -0.07 after a reopen's landing. One that holds steady
    /// past a small floor is trimmed once, by speed, to the room.
    #[test]
    fn a_steady_offset_under_the_bar_is_trimmed_once_to_the_room() {
        for (base, drop) in [(-0.017, -0.05), (0.0, -0.116), (0.0, 0.25), (0.0, -0.28)] {
            let (gaps, acts) = trimmed(60, |t| if t >= 10_000 { base + drop } else { base });
            let said = format!("{base:+.3} then {:+.3}: {acts:?}", base + drop);
            let rate = if drop < 0.0 { SPEEDUP_RATE } else { SLOWDOWN_RATE };
            assert_eq!(speeds(&acts), vec![rate, 1.0], "{said}");
            assert!(!acts.iter().any(|(_, a)| matches!(a, Act::Seek(_))), "{said}");
            for &(t, gap) in gaps.iter().filter(|(t, _)| *t >= 30_000) {
                assert!(gap.abs() <= 0.03, "{gap:+.3} at {t}: {said}");
            }
        }
    }

    /// The trim never brings back F69's flap: samples that wobble, however steady their mean,
    /// a mean within the floor, and a gap already trimmed are left alone.
    #[test]
    fn a_trim_never_corrects_wobble_or_a_gap_within_the_floor() {
        for (base, wobble) in [(0.0, 0.03), (-0.04, 0.02), (0.15, 0.12), (-0.2, 0.25)] {
            let (_, acts) =
                trimmed(120, |t| base + if t % 400 == 0 { wobble } else { -wobble });
            assert!(acts.is_empty(), "{base:+.3} ±{wobble}: {acts:?}");
        }
        // Trimmed once, the same player is left alone for the next two minutes.
        let (_, acts) = trimmed(150, |t| 0.12 + if t % 400 == 0 { 0.02 } else { -0.02 });
        assert_eq!(speeds(&acts), vec![SLOWDOWN_RATE, 1.0], "{acts:?}");
    }
}
