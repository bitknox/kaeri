//! The room as one device sees it: its members and their statuses, the playhead register, the
//! waits, and the timeouts. Pure and clocked by the caller, in milliseconds on this device's clock,
//! so every rule here is a table test.
//!
//! Waits aren't messages: every device works them out from the same statuses (`docs/room-protocol.md`,
//! "Waits"). The room plays when its intent is play and nobody it waits for is still loading.

use std::collections::BTreeMap;

use crate::wire::{
    Body, Cause, Ep, Message, Mid, Playhead, RosterEntry, StateCode, Status, Up,
};

/// Silence before someone reads Reconnecting, ms (2.5 heartbeats and 2.5 s).
pub const RECONNECTING_AFTER: i64 = 40_000;
/// The same for a device whose heartbeat is 30 s (in the background).
pub const RECONNECTING_AFTER_SLOW: i64 = 75_000;
/// Silence before someone reads Left, ms.
pub const LEFT_AFTER: i64 = 180_000;
/// The same when their last status said the app was in the background.
pub const LEFT_AFTER_BACKGROUND: i64 = 600_000;
/// How long a Left row stays before it goes.
pub const LEFT_SHOWN: i64 = 4_000;
/// How long past its heartbeat a member a fresh relaunch of itself joined after has to be quiet
/// to be taken for replaced ([`Room`]'s `replaced`, 0.6.1 E17).
pub const REPLACED_QUIET_MS: i64 = 5_000;
/// How long after the room moves to another episode a member still on the last one reads
/// Loading, on its way: its next status is a relay hop behind the room's write (0.6.1 E11), ms.
pub const ROLL_GRACE_MS: i64 = 5_000;
/// A wait shows once it passes this.
pub const WAIT_SHOWN_AFTER: i64 = 1_000;
/// Carry on comes forward at this.
pub const CARRY_ON_AFTER: i64 = 20_000;
/// The count before the room's first play of an episode, once everyone is ready.
pub const START_COUNT: i64 = 3_000;
/// Up next counts this long, in room seconds.
pub const UP_NEXT_SECONDS: f64 = 10.0;
/// Each place in a sync request's order answers this much later than the one before.
pub const ANSWER_STEP_MS: i64 = 400;
/// A seq this far above the current one is dropped.
pub const SEQ_JUMP_LIMIT: u64 = 1000;
/// Mid-episode stalls wait only in rooms this size or smaller.
pub const STALL_WAIT_LIMIT: usize = 5;
/// Silence before someone the room waits for reads Reconnecting, ms. A device the room waits for
/// beats every 5 s (the engine's `HEARTBEAT_WAITED_MS`): 2.5 of those and 2.5 s, as
/// [`RECONNECTING_AFTER`] is for 15 s beats. A device seeking sends nothing else until it lands,
/// so a missed answer alone says nothing (0.6.1 E13).
pub const WAITED_SILENT_AFTER: i64 = 15_000;

/// This device's own playhead write with no echo this long after it was sent never reached the
/// room (its relays were down): ms. An echo comes within a second.
pub const UNHEARD_AFTER_MS: i64 = 5_000;

/// One person in the room, this device included.
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub mid: Mid,
    pub name: String,
    /// Their session key, hex.
    pub session: String,
    pub status: Status,
    /// When their status arrived here.
    pub status_at: i64,
    /// When anything last arrived from them.
    pub heard_at: i64,
    pub joined_at: i64,
    /// Sent Leave, or silent past the Left timeout, at this moment.
    pub left_at: Option<i64>,
    /// Their identity key and its proof for `session`, passed on in sync answers.
    pub idpk: String,
    pub idsig: String,
    /// The session and counter of the last of their own events taken as their word of
    /// themselves; one from that session at or below it came late (see [`Room::receive`]).
    said: (String, u64),
    /// Their kind of device, as their Hello says ([`crate::wire::CAP_KIND`]); empty when unknown.
    pub kind: String,
    /// Left as one replaced by a fresh relaunch of itself: never said, never shown (0.6.1 E17).
    quiet: bool,
}

impl Member {
    /// When their current state began, on this device's clock.
    pub fn since(&self) -> i64 {
        self.status_at - i64::from(self.status.age)
    }
}

/// Why the room waits for someone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Loading,
    Seeking,
    Buffering,
    /// Not heard for [`WAITED_SILENT_AFTER`]: its device may be offline.
    Reconnecting,
}

/// A member the room waits for.
#[derive(Debug, Clone, PartialEq)]
pub struct Waited {
    pub mid: Mid,
    pub reason: Reason,
    pub since: i64,
}

/// What a person's row says, before the app's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Word {
    Watching,
    Ready,
    Paused,
    Loading,
    Buffering,
    Behind,
    OtherEpisode,
    Choosing,
    NoSource,
    PlayerClosed,
    Reconnecting,
    Left,
}

/// Something that happened, for the engine to say.
#[derive(Debug, Clone, PartialEq)]
pub enum Happening {
    Joined {
        mid: Mid,
    },
    Left {
        mid: Mid,
    },
    /// A member present already said Hello again under another name: `from` is the one before.
    Renamed {
        mid: Mid,
        from: String,
    },
    Playhead {
        old: Option<Box<Playhead>>,
        new: Box<Playhead>,
    },
    /// This device's own write never reached the room (session F77: Android in Doze rolled on
    /// to the next episode alone, its relays down): the room's playhead, in the answer to this
    /// device's own ask, took its place. `lost` is the write given up.
    Retaken {
        lost: Box<Playhead>,
        room: Box<Playhead>,
    },
    Chat {
        mid: Mid,
        id: String,
        text: String,
    },
    React {
        mid: Mid,
        id: String,
        reaction: crate::wire::Reaction,
        at: f64,
    },
    SyncRequested {
        from: Mid,
        nonce: String,
        peek: bool,
    },
    Move {
        by: Mid,
        id: String,
        to: Vec<crate::wire::MoveTo>,
    },
    Relays {
        list: Vec<String>,
    },
    /// A rekey: `to` holds the new secret sealed to each member present at the press.
    Rekey {
        by: Mid,
        seq: u64,
        t: i64,
        session: String,
        to: Vec<(String, String)>,
    },
}

/// The room clock: running from `from` seconds at `start`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Run {
    start: i64,
    from: f64,
}

#[derive(Debug, Clone)]
pub struct Room {
    me: Mid,
    members: BTreeMap<Mid, Member>,
    playhead: Option<Playhead>,
    /// When the playhead took effect here.
    effect_at: i64,
    run: Option<Run>,
    /// Since when nothing holds a play intent; the start of the count before the first play.
    clear_at: Option<i64>,
    /// The room hasn't played this episode yet.
    before_play: bool,
    /// The cause and writer of the write that started the current wait.
    wait_cause: Option<(Cause, Mid)>,
    /// The room has played since the write that started the current wait: the wait is over here,
    /// and only the next such write starts another. A member's status alone never brings a wait
    /// back (a rejoiner's or a lost Status): the others couldn't know, and would play on.
    /// It is over only once nobody is still on the episode the write left (see `wait_from`).
    wait_over: bool,
    /// The episode the room left with the write that started the current wait. Players still
    /// on it are on their way to the new one: their loading is still part of the wait.
    wait_from: Option<Ep>,
    /// The episode the room last moved on from, and when it was heard here (0.6.1 E11).
    rolled: Option<(Ep, i64)>,
    /// When (on this device's clock) the sync answer whose place this room took was written: an
    /// older one heard after it moves no place.
    answer_at: Option<i64>,
    /// Per member, how long its last few bodies took to arrive by the clocks (now − `t`): the
    /// least is the delivery plus the two clocks' difference, so a body's lateness is its own
    /// delay less that, whatever the clocks ([`Room::lateness`]).
    /// Kept with the session they came from, and begun afresh by any body from another (a new
    /// launch's clock may not be the old one's), and forgotten when the member goes Left (F90c).
    delays: std::collections::HashMap<Mid, (String, std::collections::VecDeque<i64>)>,
    /// Per member the wait held, the wait its Ready was last for and when it was said, on this
    /// device's clock: a late Ready ends a wait no earlier than any other held member's Ready
    /// for it (F90c).
    readied: std::collections::HashMap<Mid, (u64, i64)>,
    /// A write heard late that plays: when it took effect, on this device's clock, for the run
    /// to start from rather than from when it was heard.
    run_from: Option<i64>,
    /// A Ready for the current wait heard late: when it was said, on this device's clock. Should
    /// it end the wait, the room plays from then, as the device that said it does (session F90:
    /// a Ready heard 1.5 s late left a listener 1.5 s behind). Taken at the next settle.
    ready_from: Option<i64>,
    /// The zero of the start count the room last played from, until the device has released its
    /// player for it (see [`Room::take_count_zero`]).
    count_zero: Option<i64>,
    /// Members gone Left by silence, not yet taken ([`Room::take_expired`]).
    expired: Vec<Mid>,
    relays: Vec<String>,
    relays_seq: u64,
    /// Sync requests this device answers when their time comes (`rank × 400 ms`), unless an
    /// answer is heard first.
    answers: Vec<(String, i64)>,
    /// The key epoch register: the winning rekey's `(seq, t, session)`.
    epoch: (u64, i64, String),
    /// Per room relay, since when more than half the present members have reported it unhealthy.
    relay_bad_since: Vec<Option<i64>>,
    /// Since when this device has had fewer than two healthy room relays.
    few_relays_since: Option<i64>,
    /// The relay list the two timers above were started for. Any change to the list, this
    /// device's or a member's, starts them again.
    relays_judged: Vec<String>,
    /// The nonces of this device's last few sync requests: only an answer to one of them is
    /// taken (session F48: a joiner took a replayed answer to someone else's request).
    /// With when each was sent, on this device's clock, where known (session F92).
    asked: std::collections::VecDeque<(String, Option<i64>)>,
    /// The room's place here came from an answer to this device's own request (or this device
    /// is the room). A joiner isn't placed until its own answer comes: it asks again, and its
    /// own row never reads in step.
    placed: bool,
    /// Unplaced only to ask again on a return to the app ([`Room::ask_again`]): the answer
    /// still moves this device's place, but its own row reads as it did meanwhile.
    asking_again: bool,
    /// Joining, and not yet placed by an answer to its own request (session F88): it knows no
    /// one yet, so it is never the room alone, and answers no one.
    joining: bool,
    /// Taking what the relays replayed from before this device came: their delays are how long
    /// the relays kept them, not how long they took, and judge no member's lateness.
    replaying: bool,
    /// This device's last own playhead write not echoed yet: its `(seq, t)` and when it was
    /// written, on this device's clock ([`Room::echoed`], [`UNHEARD_AFTER_MS`]).
    unheard: Option<(u64, i64, i64)>,
}

/// A relay reported unhealthy by a majority this long is swapped out, ms.
pub const RELAY_SWAP_AFTER: i64 = 60_000;
/// A write heard later than this says nothing of the room's place now (relays drop events
/// after 60 s): it isn't aged, and an answer's place is ignored, ms.
pub const LATE_LIMIT_MS: i64 = 60_000;
/// A body may seem this early (its member's delays still settling), ms.
pub const LATE_SLACK_MS: i64 = 2_000;
/// How many of a member's last delays its lateness is judged against.
pub const DELAYS_KEPT: usize = 8;
/// The most relays a room uses after minority adds.
pub const RELAYS_MOST: usize = 4;
/// How many of this device's own sync requests an answer may still answer.
const ASKED_KEPT: usize = 8;
/// Members watching with the room this far from where this device has it, s: its place is
/// wrong, and it asks the room again.
pub const FAR_OFF_S: f64 = 10.0;
/// A member's status older than this says nothing of where it is now, ms.
const FAR_OFF_FRESH_MS: i64 = 30_000;

impl Room {
    /// A room with only this device in it.
    pub fn new(me: &str, name: &str, session: &str, now: i64) -> Self {
        let mut members = BTreeMap::new();
        members.insert(
            me.to_owned(),
            Member {
                mid: me.to_owned(),
                name: name.to_owned(),
                session: session.to_owned(),
                status: Status::default(),
                status_at: now,
                heard_at: now,
                joined_at: now,
                left_at: None,
                idpk: String::new(),
                idsig: String::new(),
                said: (String::new(), 0),
                kind: String::new(),
                quiet: false,
            },
        );
        Self {
            me: me.to_owned(),
            members,
            playhead: None,
            effect_at: now,
            run: None,
            clear_at: None,
            before_play: false,
            wait_cause: None,
            wait_over: false,
            wait_from: None,
            rolled: None,
            answer_at: None,
            delays: std::collections::HashMap::new(),
            readied: std::collections::HashMap::new(),
            run_from: None,
            ready_from: None,
            count_zero: None,
            expired: Vec::new(),
            relays: Vec::new(),
            relays_seq: 0,
            answers: Vec::new(),
            epoch: (0, 0, String::new()),
            relay_bad_since: Vec::new(),
            few_relays_since: None,
            relays_judged: Vec::new(),
            asked: std::collections::VecDeque::new(),
            placed: true,
            asking_again: false,
            joining: false,
            replaying: false,
            unheard: None,
        }
    }

    /// The room's relays as they should be after the health reports, when they should change:
    /// a relay more than half the present members (this device included) have reported
    /// unhealthy for 60 s is replaced by the first spare not in the list. A device with fewer
    /// than two healthy room relays for 60 s may add the first spare, up to four, removing
    /// nothing. Members who haven't reported health yet (`ok == 0`) aren't counted. `None`:
    /// leave the list. The minute starts again whenever the list changes: until then the reports
    /// still describe the old list, and another member's swap is not a reason to swap again.
    pub fn relay_change(&mut self, now: i64, spares: &[String]) -> Option<Vec<String>> {
        let list = self.relays.clone();
        if list.is_empty() {
            return None;
        }
        if self.relays_judged != list {
            self.relays_judged.clone_from(&list);
            self.relay_bad_since.clear();
            self.few_relays_since = None;
        }
        self.relay_bad_since.resize(list.len(), None);
        let reports: Vec<u8> =
            self.present(now).into_iter().map(|m| m.status.ok).filter(|ok| *ok != 0).collect();
        let spare = spares.iter().find(|s| !list.contains(s)).cloned();
        for (i, since) in self.relay_bad_since.iter_mut().enumerate().take(8) {
            let bad = reports.iter().filter(|ok| *ok & (1 << i) == 0).count();
            if !reports.is_empty() && bad * 2 > reports.len() {
                let since = *since.get_or_insert(now);
                if now - since >= RELAY_SWAP_AFTER
                    && let Some(spare) = spare.clone()
                {
                    let mut swapped = list.clone();
                    swapped[i] = spare;
                    self.relay_bad_since.clear();
                    return Some(swapped);
                }
            } else {
                *since = None;
            }
        }
        let mine = self.my_status().ok;
        let healthy = (0..list.len().min(8)).filter(|i| mine & (1 << i) != 0).count();
        if mine != 0 && healthy < 2 && list.len() < RELAYS_MOST {
            let since = *self.few_relays_since.get_or_insert(now);
            if now - since >= RELAY_SWAP_AFTER
                && let Some(spare) = spare
            {
                self.few_relays_since = None;
                let mut added = list;
                added.push(spare);
                return Some(added);
            }
        } else {
            self.few_relays_since = None;
        }
        None
    }

    /// The key epoch: the winning rekey's `(seq, t, session)`.
    pub fn epoch(&self) -> &(u64, i64, String) {
        &self.epoch
    }

    /// A rekey `(seq, t, session)`, this device's or someone's: `true` when it wins the epoch
    /// register (a higher seq, then the lower `t`, then the lower key), and is now the epoch.
    pub fn take_epoch(&mut self, seq: u64, t: i64, session: &str) -> bool {
        use std::cmp::Reverse;
        let (cur_seq, cur_t, cur_pk) = &self.epoch;
        let wins = (seq, Reverse(t), Reverse(session))
            > (*cur_seq, Reverse(*cur_t), Reverse(cur_pk.as_str()))
            && seq <= cur_seq + SEQ_JUMP_LIMIT;
        if wins {
            self.epoch = (seq, t, session.to_owned());
        }
        wins
    }

    pub fn me(&self) -> &str {
        &self.me
    }

    pub fn member(&self, mid: &str) -> Option<&Member> {
        self.members.get(mid)
    }

    /// Everyone, in the order they joined, this device first.
    pub fn members(&self) -> Vec<&Member> {
        let mut list: Vec<&Member> = self.members.values().collect();
        list.sort_by_key(|m| (m.mid != self.me, m.joined_at, m.mid.clone()));
        list
    }

    pub fn playhead(&self) -> Option<&Playhead> {
        self.playhead.as_ref()
    }

    pub fn before_play(&self) -> bool {
        self.before_play
    }

    pub fn relays(&self) -> &[String] {
        &self.relays
    }

    /// The highest seq seen.
    pub fn seq(&self) -> u64 {
        self.playhead.as_ref().map_or(0, |p| p.seq)
    }

    /// A name nobody present has: `want`, or `want 2`, the lowest free number.
    pub fn free_name(&self, want: &str) -> String {
        let taken = |name: &str| {
            self.members
                .values()
                .any(|m| m.mid != self.me && m.left_at.is_none() && m.name == name)
        };
        if !taken(want) {
            return want.to_owned();
        }
        (2..).map(|n| format!("{want} {n}")).find(|n| !taken(n)).unwrap_or_default()
    }

    /// This device's identity proof, for the sync answers it gives.
    pub fn set_my_proof(&mut self, idpk: &str, idsig: &str) {
        if let Some(me) = self.members.get_mut(&self.me) {
            me.idpk = idpk.to_owned();
            me.idsig = idsig.to_owned();
        }
    }

    /// This device's name in the room, as its members are listed.
    pub fn rename_me(&mut self, name: &str) {
        if let Some(me) = self.members.get_mut(&self.me) {
            me.name = name.to_owned();
        }
    }

    /// Members present now: not Left and not Reconnecting.
    pub fn present(&self, now: i64) -> Vec<&Member> {
        self.members().into_iter().filter(|m| self.is_present(m, now)).collect()
    }

    fn is_present(&self, m: &Member, now: i64) -> bool {
        m.left_at.is_none()
            && (m.mid == self.me || !self.silent(m, now))
            && !self.replaced(m, now)
    }

    /// `m` was launched afresh as another member, under the same name and on the same kind of
    /// device, and has gone quiet: it is that member now, with no row of its own and no "left"
    /// (0.6.1 E17: a fresh home's relaunch read as two rows for 3 minutes, then "Linux left"
    /// while Linux was there). Quiet: nothing from it for a heartbeat and [`REPLACED_QUIET_MS`]
    /// over, and nothing since the other joined. Two people with one name both keep speaking,
    /// so both keep their rows; heard again, a replaced member is back.
    fn replaced(&self, m: &Member, now: i64) -> bool {
        if m.mid == self.me || m.kind.is_empty() || m.left_at.is_some() {
            return false;
        }
        let beat = i64::from(m.status.hb.max(1)) * 1_000;
        if now - m.heard_at <= beat + REPLACED_QUIET_MS {
            return false;
        }
        self.members.values().any(|n| {
            n.mid != m.mid
                && n.left_at.is_none()
                && n.name == m.name
                && n.kind == m.kind
                && n.joined_at > m.heard_at
                && (n.mid == self.me || !self.silent(n, now))
        })
    }

    /// This device's own kind, which its Hello says and its answers pass on.
    pub fn set_my_kind(&mut self, kind: &str) {
        if let Some(me) = self.members.get_mut(&self.me) {
            kind.clone_into(&mut me.kind);
        }
    }

    /// No word from them long enough to read Reconnecting.
    fn silent(&self, m: &Member, now: i64) -> bool {
        let limit =
            if m.status.hb >= 30 { RECONNECTING_AFTER_SLOW } else { RECONNECTING_AFTER };
        now - m.heard_at > limit
    }

    /// This device's own status changed.
    pub fn set_status(&mut self, status: Status, now: i64) {
        let wseq = self.playhead.as_ref().map(|h| h.wseq);
        if let Some(wseq) = wseq.filter(|w| status.rdy == Some(*w))
            && self.members.get(&self.me).is_some_and(|me| me.status.rdy != Some(wseq))
            && self.waited(now).iter().any(|w| w.mid == self.me)
        {
            self.readied.insert(self.me.clone(), (wseq, now));
        }
        if let Some(me) = self.members.get_mut(&self.me) {
            me.status = status;
            me.status_at = now;
            me.heard_at = now;
        }
        self.settle(now);
    }

    /// This device's own status, begun `ms_ago`.
    pub fn set_status_since(&mut self, status: Status, now: i64, ms_ago: i64) {
        self.set_status(status, now);
        if let Some(me) = self.members.get_mut(&self.me) {
            me.status_at = now - ms_ago;
        }
        self.settle(now);
    }

    pub fn my_status(&self) -> &Status {
        &self.members[&self.me].status
    }

    /// Whether a member takes part in waits.
    fn taking_part(&self, m: &Member, now: i64) -> bool {
        let Some(head) = &self.playhead else { return false };
        self.is_present(m, now)
            && m.status.s.player_open()
            && m.status.ep.as_ref() == Some(&head.ep)
            && !m.status.rejoin
            && !m.status.dw
    }

    /// Who the room waits for now, the first to start first.
    pub fn waited(&self, now: i64) -> Vec<Waited> {
        let seeking = matches!(self.wait_cause, Some((Cause::Seek | Cause::SkipOpening, _)));
        let mut out: Vec<Waited> = self
            .members()
            .into_iter()
            .filter(|m| self.waits_for(m, now))
            .map(|m| {
                // The member's own state first, as its row says it: someone opening the
                // episode after a seek is loading, not seeking. One not heard for a while says
                // nothing of its own state.
                let reason = match m.status.s {
                    _ if self.waited_silent(m, now) => Reason::Reconnecting,
                    StateCode::Buffering => Reason::Buffering,
                    StateCode::Loading => Reason::Loading,
                    _ if seeking => Reason::Seeking,
                    _ => Reason::Loading,
                };
                let since =
                    if m.status.s == StateCode::Loading || m.status.s == StateCode::Buffering {
                        m.since()
                    } else {
                        self.effect_at
                    };
                Waited { mid: m.mid.clone(), reason, since }
            })
            .collect();
        out.sort_by_key(|w| w.since);
        out
    }

    /// The room waits for `m` now: see [`Room::waited`].
    fn waits_for(&self, m: &Member, now: i64) -> bool {
        let Some(head) = &self.playhead else { return false };
        // A room nobody asked to play waits for no one: before Play it is Not started yet, and
        // a paused room is someone's pause. The wait starts with Play.
        if head.wseq == 0 || !head.play || self.wait_over {
            return false;
        }
        let stall_by = match &self.wait_cause {
            Some((Cause::Stall, by)) => Some(by),
            _ => None,
        };
        self.taking_part(m, now)
            && m.status.rdy != Some(head.wseq)
            && !head.carry.contains(&m.mid)
            && stall_by.is_none_or(|by| *by == m.mid)
    }

    /// The room waits for `m`, another device, and hasn't heard it for
    /// [`WAITED_SILENT_AFTER`]: Reconnecting, though short of [`RECONNECTING_AFTER`] (0.6.1 E13).
    fn waited_silent(&self, m: &Member, now: i64) -> bool {
        m.mid != self.me && now - m.heard_at > WAITED_SILENT_AFTER && self.waits_for(m, now)
    }

    /// `m`, another device, read Reconnecting when the room carried on past it, and hasn't been
    /// heard since: it stays Reconnecting, not Loading. Heard again, it is still coming (Loading)
    /// as usual; a carried device beats every 15 s, so the 15 s rule doesn't apply afresh.
    fn carried_silent(&self, m: &Member) -> bool {
        m.mid != self.me
            && m.heard_at <= self.effect_at
            && self.effect_at - m.heard_at > WAITED_SILENT_AFTER
            && self.still_coming(m)
    }

    /// The room plays now.
    pub fn playing(&self) -> bool {
        self.run.is_some()
    }

    /// Before play, the moment play starts once everyone is ready: "Starting in 3".
    /// The zero of the start count the room just played from, once: the device releasing its
    /// player then knows how late it is (session F76).
    pub fn take_count_zero(&mut self) -> Option<i64> {
        self.count_zero.take()
    }

    pub fn starts_at(&self) -> Option<i64> {
        (self.before_play && self.run.is_none())
            .then_some(self.clear_at?)
            .map(|at| at + START_COUNT)
    }

    /// The room's position at `now`, in seconds.
    pub fn position(&self, now: i64) -> Option<f64> {
        let head = self.playhead.as_ref()?;
        Some(match self.run {
            Some(run) => run.from + (now - run.start).max(0) as f64 / 1000.0,
            None => head.pos,
        })
    }

    /// Work out whether the room plays, after any change and on every tick.
    pub fn settle(&mut self, now: i64) {
        let expired = self.expired.len();
        self.expire(now);
        // A Ready's date stands only if it is what ended the wait: not when someone went Left
        // in this same settle (F90b).
        let ready_from = self.ready_from.take().filter(|_| self.expired.len() == expired);
        let Some(head) = &self.playhead else { return };
        let clear = head.play && self.waited(now).is_empty();
        if !clear {
            if self.run.is_some() {
                let pos = self.position(now);
                if let (Some(pos), Some(head)) = (pos, self.playhead.as_mut()) {
                    head.pos = pos;
                }
            }
            self.run = None;
            self.clear_at = None;
            self.run_from = None;
            return;
        }
        let late_from = self.run_from.max(ready_from).map(|at| at.min(now));
        let clear_at = *self.clear_at.get_or_insert(late_from.unwrap_or(now));
        if self.run.is_none() {
            let start = if self.before_play { clear_at + START_COUNT } else { clear_at };
            if now >= start {
                let from = head.pos;
                // A write heard late plays from when it took effect, a wait ended by a Ready
                // heard late from when it was said (session F90), and a start count from its
                // zero, however late this device looked (session F76): every device's room
                // starts at the same moment.
                let counted = self.before_play;
                let late_write = self.run_from.take().is_some();
                let begun =
                    if late_write || ready_from.is_some() || counted { start } else { now };
                self.run = Some(Run { start: begun, from });
                self.before_play = false;
                if counted {
                    self.count_zero = Some(start);
                }
            }
        }
        if self.run.is_some() && !self.wait_over && !self.arriving(now) {
            self.wait_over = true;
        }
    }

    /// Someone here is still on the episode the room left with the current wait's write: the
    /// room may play before their player opens the new one (nobody takes part yet), but the
    /// wait isn't over until they have come.
    fn arriving(&self, now: i64) -> bool {
        let Some(from) = &self.wait_from else { return false };
        self.members.values().any(|m| {
            self.is_present(m, now)
                && !m.status.rejoin
                && !m.status.dw
                && m.status.ep.as_ref() == Some(from)
        })
    }

    /// How late a body from `mid` that took `delay` (now − its `t`) to arrive is: `delay` less
    /// the least of the member's last few, so a steady clock difference cancels. Below zero:
    /// faster than any of them (a little: a better estimate; far: the member's clock jumped).
    /// The first heard from a member, or from its new session (`from`), with nothing to judge
    /// it by, goes by the clocks.
    pub fn lateness(&self, mid: &str, from: &str, delay: i64) -> i64 {
        self.delays
            .get(mid)
            .filter(|(session, _)| session == from)
            .and_then(|(_, w)| w.iter().copied().min())
            .map_or(delay, |least| delay - least)
    }

    /// Take a body's delay from `mid` into its window: done on every body heard, and by the
    /// engine for one it drops before the room hears it (a late heartbeat), so a member whose
    /// first word reads late still gets a history to be judged by. A body from another session
    /// (`from`) than the window's begins a new window: a new launch's clock may not be the
    /// old one's, whichever of its bodies comes first (F90c).
    pub fn heard_delay(&mut self, mid: &str, from: &str, delay: i64) {
        if self.replaying {
            return;
        }
        let (session, window) = self.delays.entry(mid.to_owned()).or_default();
        if session != from {
            from.clone_into(session);
            window.clear();
        }
        window.push_back(delay);
        if window.len() > DELAYS_KEPT {
            window.pop_front();
        }
    }

    /// This device sent a sync request with `nonce`: an answer to it is taken.
    pub fn asking(&mut self, nonce: &str) {
        self.asked.push_back((nonce.to_owned(), None));
        if self.asked.len() > ASKED_KEPT {
            self.asked.pop_front();
        }
    }

    /// [`Room::asking`], sent at `now`: an answer to it was written after then, whatever the
    /// answerer's clock says (session F92).
    pub fn asking_at(&mut self, nonce: &str, now: i64) {
        self.asking(nonce);
        if let Some(last) = self.asked.back_mut() {
            last.1 = Some(now);
        }
    }

    /// This device's place in the room is unknown until an answer to its own request comes:
    /// a join, or a place the others say is far off ([`Room::far_off`]).
    pub fn unplace(&mut self) {
        self.placed = false;
        self.asking_again = false;
    }

    /// Back in the app, this device asks where the room is again: the answer places it as a
    /// join's does (a place kept through a sleep may be stale), but its own row doesn't read
    /// Reconnecting meanwhile, as nothing went wrong (0.6.1 A4).
    pub fn ask_again(&mut self) {
        let was = self.placed;
        self.unplace();
        self.asking_again = was;
    }

    /// Joining, and not yet placed (session F88).
    pub fn is_joining(&self) -> bool {
        self.joining
    }

    /// A join begins: unplaced, and silent until an answer to its own request places it
    /// ([`Room::will_answer`]).
    pub fn joining(&mut self) {
        self.placed = false;
        self.asking_again = false;
        self.joining = true;
    }

    /// No one answered and no one else is here: this device is the room, and its place is the
    /// room's.
    pub fn place_here(&mut self) {
        self.placed = true;
        self.joining = false;
    }

    /// The room's place here came from an answer to this device's own request, or this device
    /// is the room.
    pub fn placed(&self) -> bool {
        self.placed
    }

    /// Taking what the relays replayed from before this device came, while `on`: their delays
    /// judge no member's lateness ([`Room::heard_delay`]).
    pub fn replaying(&self) -> bool {
        self.replaying
    }

    pub fn set_replaying(&mut self, on: bool) {
        self.replaying = on;
    }

    /// The room plays, and everyone else watching with it on its episode (two or more) says
    /// they are more than [`FAR_OFF_S`] from where this device has the room: this device's place is wrong
    /// (session F48: a seat 100 s behind read in step while every Status said otherwise).
    pub fn far_off(&self, now: i64) -> bool {
        let (Some(head), Some(here)) = (&self.playhead, self.position(now)) else {
            return false;
        };
        if !self.playing() {
            return false;
        }
        let theirs: Vec<f64> = self
            .present(now)
            .into_iter()
            .filter(|m| {
                m.mid != self.me
                    && m.status.s == StateCode::Watching
                    && m.status.play
                    && m.status.ep.as_ref() == Some(&head.ep)
                    && now - m.status_at < FAR_OFF_FRESH_MS
            })
            .filter_map(|m| m.status.pos.map(|pos| pos + (now - m.status_at) as f64 / 1000.0))
            .collect();
        // Two at least: one member far off may be the one who is wrong, and asking would take
        // its place.
        theirs.len() >= 2 && theirs.iter().all(|there| (there - here).abs() > FAR_OFF_S)
    }

    /// Members gone Left by silence since the last call: a member who died, or a ghost, is
    /// said to have left like one who said so.
    pub fn take_expired(&mut self) -> Vec<Mid> {
        std::mem::take(&mut self.expired)
    }

    /// Mark the silent as Left: those gone together in the order they went silent, then by
    /// member id, the same on every device however often it settles (R1r, E14).
    fn expire(&mut self, now: i64) {
        let replaced: Vec<Mid> = self
            .members
            .values()
            .filter(|m| self.replaced(m, now))
            .map(|m| m.mid.clone())
            .collect();
        let mut gone = Vec::new();
        for m in self.members.values_mut() {
            if m.mid == self.me || m.left_at.is_some() {
                continue;
            }
            let limit = if m.status.bg { LEFT_AFTER_BACKGROUND } else { LEFT_AFTER };
            if now - m.heard_at > limit {
                let at = m.heard_at + limit;
                m.left_at = Some(at);
                self.delays.remove(&m.mid);
                // Replaced by its own relaunch: it never left (0.6.1 E17).
                if replaced.contains(&m.mid) {
                    m.quiet = true;
                } else {
                    gone.push((at, m.mid.clone()));
                }
            }
        }
        gone.sort();
        self.expired.extend(gone.into_iter().map(|(_, mid)| mid));
    }

    /// Members who went Left more than [`LEFT_SHOWN`] ago, to drop from the rows.
    pub fn shown(&self, m: &Member, now: i64) -> bool {
        !m.quiet && !self.replaced(m, now) && m.left_at.is_none_or(|at| now - at < LEFT_SHOWN)
    }

    /// What `m`'s row says.
    pub fn word(&self, m: &Member, now: i64) -> Word {
        if m.left_at.is_some() {
            return Word::Left;
        }
        if m.mid != self.me
            && (self.silent(m, now) || self.waited_silent(m, now) || self.carried_silent(m))
        {
            return Word::Reconnecting;
        }
        let head = self.playhead.as_ref();
        match m.status.s {
            StateCode::Loading => Word::Loading,
            StateCode::Buffering => Word::Buffering,
            StateCode::Choosing => Word::Choosing,
            StateCode::NoSource => Word::NoSource,
            StateCode::PlayerClosed => Word::PlayerClosed,
            StateCode::Watching | StateCode::Behind => {
                // Behind only while the room plays and someone else is in it: a paused room has
                // no one behind (a Behind said before the pause stuck through it, with the
                // pause's own gap as its seconds), and alone there is no one to be behind.
                let behind = m.status.s == StateCode::Behind
                    && self.playing()
                    && self.present(now).iter().any(|o| o.mid != m.mid);
                // This device's own row never reads in step while it doesn't know where the
                // room is: it is still finding it.
                // Not while it only asks again on a return (0.6.1 A4).
                let unsure = !self.placed && !self.asking_again;
                let lost = m.mid == self.me && (unsure || self.far_off(now));
                if lost {
                    Word::Reconnecting
                } else if self.still_coming(m) {
                    // Carried past and not there yet: its last word isn't a live one (E12).
                    Word::Loading
                } else if head.is_some_and(|h| m.status.ep.as_ref() != Some(&h.ep)) {
                    if self.on_the_way(m, now) { Word::Loading } else { Word::OtherEpisode }
                } else if behind {
                    Word::Behind
                } else if self.before_play {
                    Word::Ready
                } else if head.is_some_and(|h| !h.play) {
                    Word::Paused
                } else {
                    Word::Watching
                }
            }
        }
    }

    /// `m` is still on the episode the room just moved on from: its next status, a relay hop
    /// behind, will say it loads the new one (0.6.1 E11).
    pub fn on_the_way(&self, m: &Member, now: i64) -> bool {
        self.rolled.as_ref().is_some_and(|(from, at)| {
            m.status.ep.as_ref() == Some(from) && now - at < ROLL_GRACE_MS
        })
    }

    /// When the room last moved on to another episode, heard here.
    pub fn rolled_at(&self) -> Option<i64> {
        self.rolled.as_ref().map(|(_, at)| *at)
    }

    /// The member paused the room: Paused it.
    pub fn paused_room(&self, m: &Member) -> bool {
        self.playhead
            .as_ref()
            .is_some_and(|h| !h.play && h.cause == Cause::Pause && h.by == m.mid)
    }

    /// Those carried on past who are still loading.
    pub fn carried_past(&self, now: i64) -> Vec<&Member> {
        let Some(head) = &self.playhead else { return Vec::new() };
        if head.cause != Cause::CarryOn {
            return Vec::new();
        }
        head.carry
            .iter()
            .filter_map(|mid| self.members.get(mid))
            .filter(|m| self.is_present(m, now) && self.still_coming(m))
            .collect()
    }

    /// Since when a member carried past without a live state of its own is still coming: the
    /// carry-on (0.6.1 E12). `None` for anyone else, loading and stalled ones included (their
    /// own count goes on).
    pub fn coming_since(&self, m: &Member) -> Option<i64> {
        (self.still_coming(m) && matches!(m.status.s, StateCode::Watching | StateCode::Behind))
            .then_some(self.effect_at)
    }

    /// `m` was carried past and hasn't come yet: loading or stalled, or its last status not
    /// ready for the wait it was carried past (frozen, or not heard since: 0.6.1 E12).
    fn still_coming(&self, m: &Member) -> bool {
        let Some(head) = &self.playhead else { return false };
        head.cause == Cause::CarryOn
            && head.carry.contains(&m.mid)
            && match m.status.s {
                StateCode::Loading | StateCode::Buffering => true,
                StateCode::Watching | StateCode::Behind => m.status.rdy != Some(head.wseq),
                _ => false,
            }
    }

    /// Who hasn't reached their own Up next point, while some have.
    pub fn up_next_waiting_for(&self, now: i64) -> Vec<&Member> {
        let taking: Vec<&Member> =
            self.members().into_iter().filter(|m| self.taking_part(m, now)).collect();
        if !taking.iter().any(|m| m.status.ue) {
            return Vec::new();
        }
        taking.into_iter().filter(|m| !m.status.ue).collect()
    }

    /// When Up next's count ends, while it counts and the room plays.
    pub fn up_next_ends_at(&self, now: i64) -> Option<i64> {
        let head = self.playhead.as_ref()?;
        let Up::Counting { from_pos } = head.up else { return None };
        let pos = self.position(now)?;
        let left = (from_pos + UP_NEXT_SECONDS - pos).max(0.0);
        Some(now + (left * 1000.0) as i64)
    }

    /// How many are in the room for the cap: everyone not Left.
    pub fn count(&self) -> usize {
        self.members.values().filter(|m| m.left_at.is_none()).count()
    }

    /// A new playhead from this device, applied here and returned to send. `t` is the corrected
    /// clock.
    pub fn write(
        &mut self,
        now: i64,
        t: i64,
        change: impl FnOnce(&mut Playhead),
        ep: Option<Ep>,
    ) -> Option<Playhead> {
        let session = self.members[&self.me].session.clone();
        let pos = self.position(now).unwrap_or(0.0);
        let mut head = match (&self.playhead, ep) {
            (Some(head), None) => head.clone(),
            (old, Some(ep)) => Playhead {
                seq: 0,
                t,
                pk: session.clone(),
                ep,
                next: None,
                pos: 0.0,
                play: old.as_ref().is_some_and(|h| h.play),
                cause: Cause::Episode,
                by: self.me.clone(),
                wseq: 0,
                carry: Vec::new(),
                up: Up::None,
                paused_by: old.as_ref().and_then(Playhead::pauser).cloned(),
            },
            (None, None) => return None,
        };
        let pauser = head.pauser().cloned();
        head.pos = pos;
        head.seq = self.seq() + 1;
        head.t = t;
        head.pk = session;
        head.by = self.me.clone();
        change(&mut head);
        // A pause is this device's; a play clears it; anything else while paused keeps it.
        head.paused_by = match (head.play, head.cause) {
            (true, _) => None,
            (false, Cause::Pause) => Some(self.me.clone()),
            (false, _) => pauser,
        };
        if head.cause.starts_wait() {
            head.wseq = head.seq;
            head.carry.clear();
        }
        self.apply(head.clone(), now);
        self.unheard = Some((head.seq, head.t, now));
        Some(head)
    }

    /// The relays are back after none since `down_since`: what this device wrote meanwhile was
    /// kept for a relay (the pool's [`crate::pool::UNSENT_FOR_MS`]) and leaves now, so its echo
    /// is due from now, not from its writing (F77b: a pause made 20 s offline was given up for
    /// an answer the room had written before it got the pause, and the room took the pause
    /// without this device). One kept too long was dropped: still unheard as written.
    pub fn writes_left(&mut self, now: i64, down_since: i64) {
        if let Some((seq, t, at)) = self.unheard
            && at >= down_since
            && now - at < crate::pool::UNSENT_FOR_MS
        {
            self.unheard = Some((seq, t, now));
        }
    }

    /// This device's own playhead write came back from a relay: the room has it.
    pub fn echoed(&mut self, head: &Playhead) {
        if self.unheard.is_some_and(|(seq, t, _)| head.seq == seq && head.t == t) {
            self.unheard = None;
        }
    }

    /// The playhead held here is this device's own write that no relay echoed in
    /// [`UNHEARD_AFTER_MS`]: the room never had it.
    fn lost_write(&self, now: i64) -> bool {
        self.unheard.is_some_and(|(seq, t, at)| {
            now - at >= UNHEARD_AFTER_MS
                && self
                    .playhead
                    .as_ref()
                    .is_some_and(|h| h.seq == seq && h.t == t && h.by == self.me)
        })
    }

    /// Apply a playhead from anyone. Returns the one it replaced, when it won.
    pub fn apply(&mut self, head: Playhead, now: i64) -> Option<Option<Playhead>> {
        self.apply_at(head, now, now)
    }

    /// [`Room::apply`] for a write that took effect at `at` (on this device's clock), before it
    /// was heard: a room that plays on from it plays from then, not from its hearing.
    pub fn apply_at(&mut self, head: Playhead, now: i64, at: i64) -> Option<Option<Playhead>> {
        if let Some(old) = &self.playhead
            && (head.seq > old.seq + SEQ_JUMP_LIMIT || !head.beats(old))
        {
            return None;
        }
        Some(self.take(head, now, at))
    }

    /// `head` is the room's playhead from now, whatever was held here: the one it replaced.
    fn take(&mut self, head: Playhead, now: i64, at: i64) -> Option<Playhead> {
        let pos_now = self.position(now);
        let old = self.playhead.replace(head.clone());
        self.effect_at = at;
        if let Some(o) = old.as_ref().filter(|o| o.ep != head.ep) {
            self.rolled = Some((o.ep.clone(), now));
        }
        if old.as_ref().is_none_or(|o| o.wseq != head.wseq) {
            self.wait_over = false;
            self.wait_from = old.as_ref().filter(|o| o.ep != head.ep).map(|o| o.ep.clone());
            if head.cause.starts_wait() {
                self.wait_cause = Some((head.cause, head.by.clone()));
            }
        }
        if head.cause == Cause::Episode
            && old.as_ref().is_none_or(|o| o.ep != head.ep || o.wseq != head.wseq)
        {
            self.before_play = true;
        }
        if head.cause == Cause::CarryOn {
            // Start without them: no count.
            self.before_play = false;
        }
        let steady = matches!(head.cause, Cause::UpNext | Cause::UpNextCancel)
            && old.as_ref().is_some_and(|o| o.ep == head.ep && o.play == head.play);
        if steady {
            // The count changes nothing the room does: its clock runs on.
            if let (Some(pos), Some(h)) = (pos_now, self.playhead.as_mut()) {
                h.pos = pos;
            }
            if let Some(run) = self.run.as_mut() {
                run.start = now;
                run.from = pos_now.unwrap_or(run.from);
            }
        } else {
            self.run = None;
            self.clear_at = None;
            self.run_from = (at < now).then_some(at);
        }
        self.settle(now);
        old
    }

    /// An event from someone else (or this device's own echo, which changes nothing).
    pub fn receive(&mut self, body: Body, now: i64) -> Vec<Happening> {
        let mut out = Vec::new();
        if body.mid == self.me {
            if let Message::Playhead(head) = &body.m {
                self.echoed(head);
            }
            return out;
        }
        // A member's events come by several relays, each in its own time, so one said before
        // another can arrive after it (the gate takes a counter it hasn't seen). Late, it still
        // says what has an order of its own (a playhead write, the relay list, the key epoch)
        // and what is an event in itself (a line, a request), but nothing of how they are or
        // were: their state, coming or going, or an answer's roster and place.
        let late = self
            .members
            .get(&body.mid)
            .is_some_and(|m| m.said.0 == body.from && body.ctr <= m.said.1);
        // When it was written, on this device's clock: its hearing less its lateness, judged
        // by the member's own delays so the two clocks' difference cancels. A lateness no
        // relay explains ages nothing.
        // A member back from a new launch has none: its old delays judge a clock it may no
        // longer have (F90c: one stepped back 5 s while away read its first Ready as said 5 s
        // early), whether its Hello or its Ready comes first.
        let delay = now - body.t;
        let lateness = self.lateness(&body.mid, &body.from, delay);
        // With none of the member's delays to judge by, its lateness is the clocks' difference
        // as much as any relay's (F90b: a member's clock 950 ms behind read as a Ready said a
        // second early): a write or a Ready isn't dated back by it.
        let judged = self
            .delays
            .get(&body.mid)
            .is_some_and(|(session, w)| *session == body.from && !w.is_empty());
        self.heard_delay(&body.mid, &body.from, delay);
        let plausible = (-LATE_SLACK_MS..=LATE_LIMIT_MS).contains(&lateness);
        let at = if plausible { now - lateness.max(0) } else { now };
        let dated = if judged { at } else { now };
        if let Message::SyncAns { nonce, .. } = &body.m {
            self.answers.retain(|(n, _)| n != nonce);
        }
        // Only an answer to this device's own request is about this device: one to someone
        // else's, above all one the relays replay from before it came, says nothing of where
        // the room is now (session F48: its playhead without its place ran 100 s behind).
        let asked = match &body.m {
            Message::SyncAns { nonce, .. } => self.asked.iter().find(|(n, _)| n == nonce),
            _ => None,
        };
        let ours = asked.is_some();
        // An answer to this device's own request was written after the request went (session
        // F92: an answerer's clock 950 ms behind read as an answer 950 ms old, and the joiner
        // started that far ahead of the room for good). Dated before it, the clocks are off by
        // at least that, and it is dated at the request: written a transit after it, within the
        // round trip of a quick answer, and of one a relay held through an outage too (dated at
        // the midpoint instead, a 30 s hold put it 15 s off). Dated after, as dated.
        let at = match asked.and_then(|(_, sent)| *sent) {
            Some(sent) if at < sent => sent,
            _ => at,
        };
        if let Message::SyncAns {
            playhead,
            roster,
            now_pos,
            playing_now,
            started,
            wait_over,
            wait_from,
            relays,
            relays_seq,
            epoch,
            ..
        } = &body.m
        {
            // A newcomer by a new invite takes the room's key epoch, so a New invite of its own
            // goes past it. Any rekey heard at that seq wins over this word of it.
            if *epoch > self.epoch.0 && *epoch <= self.epoch.0 + SEQ_JUMP_LIMIT {
                self.epoch = (*epoch, i64::MAX, String::new());
            }
            for entry in roster.iter().filter(|_| ours && !late) {
                self.take_roster(entry, now, &mut out);
            }
            if ours && playhead.is_none() {
                self.placed = true;
                self.joining = false;
            }
            if let Some(head) = playhead.clone().filter(|_| ours) {
                let (seq, t, by) = (head.seq, head.t, head.by.clone());
                // Of a write held here already, a seat that knows where the room is knows as much
                // as the answerer: the answer moves neither its place nor its wait (session F51:
                // an answer from a phone back from 120 s offline reopened a wait the room had
                // cleared, from its own place 77 s back, and the Carry on rewound everyone).
                let doubt = !self.placed;
                // Lost to nothing but this device's own write that never reached the room
                // (session F77): the room never moved there, and this device follows the room.
                let retake = !late
                    && self.lost_write(now)
                    && self.playhead.as_ref().is_some_and(|h| h.beats(&head));
                // The answer says the playhead held here back: the room has it.
                if self.playhead.as_ref().is_some_and(|h| h.seq == seq && h.t == t) {
                    self.unheard = None;
                }
                // Said as Retaken, not as a playhead that won: no line for a write the room
                // never moved by. `took` below holds, the answer's playhead now the room's.
                let won = if retake {
                    self.unheard = None;
                    let lost = self.take(head, now, at);
                    if let (Some(lost), Some(room)) = (lost, self.playhead.clone()) {
                        out.push(Happening::Retaken {
                            lost: Box::new(lost),
                            room: Box::new(room),
                        });
                    }
                    None
                } else {
                    self.apply_at(head, now, at)
                };
                let fresh = won.is_some() || doubt || retake;
                // Stale: the answer's playhead lost to a write this device holds, a later one or
                // one that won a tie. The same write as held here counts.
                let took = won.is_some()
                    || self
                        .playhead
                        .as_ref()
                        .is_some_and(|h| h.seq == seq && h.t == t && h.by == by);
                if let (Some(old), Some(new)) = (won, self.playhead.clone()) {
                    out.push(Happening::Playhead {
                        old: old.map(Box::new),
                        new: Box::new(new),
                    });
                }
                let took = took && !late;
                if *started && took {
                    self.before_play = false;
                }
                // Whether the wait is over is the answerer's, not this seat's guess: a paused
                // room joined here resumes holding for the same members as there.
                if took && fresh {
                    self.wait_over = *wait_over;
                    self.wait_from.clone_from(wait_from);
                }
                // The answer's place counts only with its playhead: one that lost to what this
                // device holds is from before a write it hasn't heard of yet.
                // Placed as of its writing, not its hearing: an answer a relay held (a joiner's
                // relays still coming up) is seconds old. One older than the answer already
                // taken, or of a lateness no relay explains, moves nothing.
                let newest = self.answer_at.is_none_or(|a| at >= a);
                let pos = now_pos.filter(|_| took && fresh && plausible && newest);
                if pos.is_some() {
                    self.answer_at = Some(at);
                }
                // Placed only with the answer's place: a playing room's playhead alone is where
                // the answerer's run last stopped, maybe minutes back.
                if took && (pos.is_some() || !*playing_now) {
                    self.placed = true;
                    self.joining = false;
                }
                if let Some(pos) = pos {
                    if let Some(h) = self.playhead.as_mut() {
                        h.pos = pos;
                    }
                    if *playing_now {
                        self.before_play = false;
                        self.clear_at = Some(now);
                        self.run = Some(Run { start: at, from: pos });
                    }
                }
            }
            if *relays_seq > self.relays_seq {
                self.relays_seq = *relays_seq;
                self.relays.clone_from(relays);
            }
        }
        let known = self.members.contains_key(&body.mid);
        // A goodbye's Hello: its session is bound at the gate for the Leave after it, and here it
        // changes nothing: not who is present, not when they were heard, and no "joined".
        if let Message::Hello { caps, .. } = &body.m
            && caps.iter().any(|c| c == crate::wire::CAP_BYE)
        {
            return out;
        }
        match &body.m {
            Message::Hello { name, idpk, idsig, caps, .. } if !late => {
                let name = crate::name::clean(name);
                let kind = caps.iter().find_map(|c| c.strip_prefix(crate::wire::CAP_KIND));
                let back = self.members.get(&body.mid).is_some_and(|m| m.left_at.is_some());
                // A new session is a relaunch, with or without a Leave before it: a new join, as
                // the device counts it itself (session F88c: killed and back within 180 s, it
                // counted itself a joiner and the others didn't, and both took a place).
                let relaunched = self
                    .members
                    .get(&body.mid)
                    .is_some_and(|m| !m.session.is_empty() && m.session != body.from);
                let member = self.members.entry(body.mid.clone()).or_insert_with(|| Member {
                    mid: body.mid.clone(),
                    name: name.clone(),
                    session: body.from.clone(),
                    status: body.st.clone(),
                    status_at: now,
                    heard_at: now,
                    joined_at: now,
                    left_at: None,
                    idpk: String::new(),
                    idsig: String::new(),
                    said: (String::new(), 0),
                    kind: String::new(),
                    quiet: false,
                });
                if let Some(kind) = kind {
                    kind.clone_into(&mut member.kind);
                }
                let from = std::mem::replace(&mut member.name, name);
                member.session.clone_from(&body.from);
                member.idpk.clone_from(idpk);
                member.idsig.clone_from(idsig);
                // Back after leaving, or relaunched, they have joined anew: in the turns, a
                // rejoiner is new (sessions F88b, F88c).
                if back || relaunched {
                    member.joined_at = now;
                }
                member.left_at = None;
                member.quiet = false;
                if !known || back {
                    out.push(Happening::Joined { mid: body.mid.clone() });
                } else if from != member.name {
                    out.push(Happening::Renamed { mid: body.mid.clone(), from });
                }
            }
            _ if !known => {
                // Not bound yet: a SyncReq from a newcomer is still answered.
                if let Message::SyncReq { nonce, peek } = &body.m {
                    out.push(Happening::SyncRequested {
                        from: body.mid.clone(),
                        nonce: nonce.clone(),
                        peek: *peek,
                    });
                }
                return out;
            }
            _ => {}
        }
        let wseq = self.playhead.as_ref().map(|h| h.wseq);
        // Whether this member alone holds the wait, as of when it spoke and now: only then can
        // its Ready be what ends it (F90b: not one from a member marked left, nor one said
        // while others still held the wait).
        let alone_waited = |w: Vec<Waited>| w.len() == 1 && w[0].mid == body.mid;
        let last_waited = wseq.is_some()
            && self.members.get(&body.mid).is_some_and(|m| m.left_at.is_none())
            && alone_waited(self.waited(dated))
            && alone_waited(self.waited(now));
        // Whether the wait held this member when it spoke: only a held member's Ready can be
        // what ended it (F90c: an unheld one readying later dated the start after the room's).
        let held = wseq.is_some() && self.waited(dated).iter().any(|w| w.mid == body.mid);
        let wait_began = self.effect_at;
        let Some(member) = self.members.get_mut(&body.mid) else { return out };
        // A relay's replay of what the member said before is heard as of its writing: a member
        // gone since stays present no longer than its last word allows (F74 review: stored
        // heartbeats of a member who left kept it present 40 to 75 s, and stalled the turns).
        member.heard_at =
            if self.replaying { member.heard_at.max(body.t.min(now)) } else { now };
        if !late {
            member.said = (body.from.clone(), body.ctr);
            // A Ready for the current wait, heard late: when it was said (session F90), never
            // before the wait's own write took effect here (F90b), nor before another held
            // member's Ready for it was said (F90c: one heard first but said later ended it).
            let readied = wseq.is_some() && body.st.rdy == wseq && member.status.rdy != wseq;
            if let Some(wseq) = wseq.filter(|_| readied) {
                let said = dated.max(wait_began);
                let others = self
                    .readied
                    .iter()
                    .filter(|(mid, (w, _))| **mid != body.mid && *w == wseq)
                    .map(|(_, (_, at))| *at)
                    .max();
                let said_last = others.map_or(said, |at| said.max(at));
                if last_waited && said_last < now {
                    self.ready_from = Some(said_last);
                }
                if held {
                    self.readied.insert(body.mid.clone(), (wseq, said));
                }
            }
            if member.status != body.st {
                member.status = body.st.clone();
                member.status_at = now;
            }
            if member.left_at.is_some() && !matches!(body.m, Message::Leave) {
                member.left_at = None;
                out.push(Happening::Joined { mid: body.mid.clone() });
            }
        }
        match body.m {
            Message::Leave if !late => {
                // Gone already (a goodbye from a later launch after the silence said Left): no
                // second "left".
                let was_left = self.members.get(&body.mid).is_some_and(|m| m.left_at.is_some());
                if let Some(m) = self.members.get_mut(&body.mid) {
                    m.left_at.get_or_insert(now);
                }
                self.delays.remove(&body.mid);
                if !was_left {
                    out.push(Happening::Left { mid: body.mid });
                }
            }
            Message::Playhead(mut head) => {
                head.pk = body.from;
                if let Some(old) = self.apply_at(head, now, dated) {
                    let new = self.playhead.clone().expect("just applied");
                    out.push(Happening::Playhead {
                        old: old.map(Box::new),
                        new: Box::new(new),
                    });
                }
            }
            Message::Chat { id, text } => out.push(Happening::Chat { mid: body.mid, id, text }),
            Message::React { id, reaction, at } => {
                out.push(Happening::React { mid: body.mid, id, reaction, at });
            }
            Message::SyncReq { nonce, peek } => {
                out.push(Happening::SyncRequested { from: body.mid, nonce, peek });
            }
            Message::Move { id, to } => out.push(Happening::Move { by: body.mid, id, to }),
            Message::Rekey { seq, to } => out.push(Happening::Rekey {
                by: body.mid,
                seq,
                t: body.t,
                session: body.from,
                to,
            }),
            // A list with no relay a room can use (an older or hostile member's) would cut the
            // room off: every device keeps the one it has.
            Message::Relays { seq, list }
                if seq > self.relays_seq && list.iter().any(|r| crate::relay::usable(r)) =>
            {
                self.relays_seq = seq;
                self.relays.clone_from(&list);
                out.push(Happening::Relays { list });
            }
            _ => {}
        }
        self.settle(now);
        out
    }

    fn take_roster(&mut self, entry: &RosterEntry, now: i64, out: &mut Vec<Happening>) {
        if entry.mid == self.me || entry.gone {
            return;
        }
        let joined = now - entry.joined_ms_ago as i64;
        // As of when the answerer last heard them (R1r, E14): a ghost the room heard last long
        // ago goes Left here when it does everywhere, in the same order.
        let heard = now
            - entry.heard_ms_ago.map_or(0, |ago| ago.min(LEFT_AFTER_BACKGROUND as u64) as i64);
        let known = self.members.contains_key(&entry.mid);
        let member = self.members.entry(entry.mid.clone()).or_insert_with(|| Member {
            mid: entry.mid.clone(),
            name: crate::name::clean(&entry.name),
            session: entry.pk.clone(),
            status: entry.st.clone(),
            status_at: now,
            heard_at: heard,
            joined_at: joined,
            left_at: None,
            idpk: entry.idpk.clone(),
            idsig: entry.idsig.clone(),
            said: (String::new(), 0),
            kind: entry.kd.clone(),
            quiet: false,
        });
        if member.kind.is_empty() {
            member.kind.clone_from(&entry.kd);
        }
        if member.session.is_empty() && !entry.pk.is_empty() {
            member.session.clone_from(&entry.pk);
            member.idpk.clone_from(&entry.idpk);
            member.idsig.clone_from(&entry.idsig);
        }
        // Someone heard here already speaks for themselves: another's word of them may be older,
        // their session and proof as much as their status.
        if !known {
            member.status = entry.st.clone();
            member.status_at = now;
            member.heard_at = heard;
            out.push(Happening::Joined { mid: entry.mid.clone() });
        }
    }

    /// The answer to a sync request, from this device.
    pub fn sync_answer(&self, nonce: &str, now: i64) -> Message {
        let roster = self
            .members()
            .into_iter()
            .filter(|m| m.left_at.is_none() && !self.replaced(m, now))
            .map(|m| RosterEntry {
                mid: m.mid.clone(),
                name: m.name.clone(),
                pk: m.session.clone(),
                idpk: m.idpk.clone(),
                idsig: m.idsig.clone(),
                st: Status { age: (now - m.since()).max(0) as u32, ..m.status.clone() },
                joined_ms_ago: (now - m.joined_at).max(0) as u64,
                heard_ms_ago: Some(if m.mid == self.me {
                    0
                } else {
                    (now - m.heard_at).max(0) as u64
                }),
                gone: false,
                kd: m.kind.clone(),
            })
            .collect();
        Message::SyncAns {
            nonce: nonce.to_owned(),
            playhead: self.playhead.clone(),
            relays: self.relays.clone(),
            relays_seq: self.relays_seq,
            epoch: self.epoch.0,
            now_pos: self.position(now),
            playing_now: self.playing(),
            started: !self.before_play,
            wait_over: self.wait_over,
            wait_from: self.wait_from.clone(),
            roster,
        }
    }

    /// Where this device falls among those who answer a sync request: it answers after
    /// `rank × 400 ms`, unless an answer came first.
    pub fn rank(&self, nonce: &str, now: i64) -> usize {
        // Those in the background answer last: only when no one on screen has (session F88b).
        let mut order: Vec<(bool, u64, &str)> = self
            .present(now)
            .into_iter()
            .map(|m| (m.status.bg, crate::mix(nonce, &m.mid), m.mid.as_str()))
            .collect();
        order.sort();
        order.iter().position(|(_, _, mid)| *mid == self.me).unwrap_or(order.len())
    }

    /// A sync request heard: this device answers it after `rank × 400 ms`, unless someone
    /// earlier in the order answers first. A member who can't answer leaves it to the next.
    pub fn will_answer(&mut self, nonce: &str, now: i64) {
        self.will_answer_from(None, nonce, now);
    }

    /// [`Room::will_answer`], for a request from `from`, who doesn't make this device less
    /// alone for answering it (F74 review: a newcomer's own request stopped a returning device
    /// that was alone in its room from answering it).
    pub fn will_answer_from(&mut self, from: Option<&str>, nonce: &str, now: i64) {
        // In the background, this device answers last, once no one on screen has (session
        // F88b: a newcomer whose only company was a phone in the background asked for ever). One
        // that doesn't know where the room is leaves answering to the others (session F51: a
        // phone back from 120 s offline answered with its old view, and reopened a wait the room
        // had cleared). Alone, it is the room:
        // nobody else can answer, and its own ask never gets an answer (F63: a room's only
        // member back on a relay after none answered no newcomer, and nobody could join).
        // A joiner that knows no one yet is not alone, only new (session F88: seated by the
        // relays' replay before any answer of its own, Linux answered another joiner at once
        // with no place, and the members who knew the room held their answers back).
        let alone =
            self.present(now).iter().all(|m| m.mid == self.me || Some(m.mid.as_str()) == from);
        if !self.placed && (self.joining || !alone) {
            return;
        }
        let due = now + self.rank(nonce, now) as i64 * ANSWER_STEP_MS;
        self.answers.push((nonce.to_owned(), due));
    }

    /// A request this device held back while unsure, answered now that it has taken the room's
    /// place itself: at once, not in the order, so the one who asked takes this place before its
    /// own turn comes (session F88b).
    pub fn answer_now(&mut self, nonce: &str, now: i64) {
        if self.placed && !self.answers.iter().any(|(n, _)| n == nonce) {
            self.answers.push((nonce.to_owned(), now));
        }
    }

    /// The sync requests whose turn to answer has come here, taken.
    pub fn answers_due(&mut self, now: i64) -> Vec<String> {
        let (due, later) =
            std::mem::take(&mut self.answers).into_iter().partition(|(_, at)| *at <= now);
        self.answers = later;
        due.into_iter().map(|(n, _)| n).collect()
    }

    /// Whether a stall here may start a wait: rooms of 5 or fewer.
    pub fn stall_may_wait(&self, now: i64) -> bool {
        self.present(now).len() <= STALL_WAIT_LIMIT
    }

    /// Treat `mid` as heard from `ms` earlier (the fake room's Reconnecting, for scenes).
    pub fn backdate(&mut self, mid: &str, ms: i64) {
        if let Some(m) = self.members.get_mut(mid) {
            m.heard_at -= ms;
        }
    }

    pub fn set_relays(&mut self, list: Vec<String>, seq: u64) {
        self.relays = list;
        self.relays_seq = seq;
    }

    pub fn relays_seq(&self) -> u64 {
        self.relays_seq
    }
}

#[cfg(test)]
mod tests;
