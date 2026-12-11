//! The room's conversation, kept in memory for the room and nowhere else: lines, reactions,
//! the room's own lines ("Mika paused at 12:04"), who is muted here, what this device may send,
//! and a send no relay echoed. Pure and clocked by the caller, in epoch milliseconds.
//!
//! Nothing here is written to disk, put in a bug report or logged.

use std::collections::{BTreeSet, VecDeque};

use kaeri_model::{
    room::{
        CHAT_MAX_LENGTH, Reaction, RoomChatBody, RoomChatLine, RoomChatRefusal, RoomChatState,
        RoomConversation, RoomMessage, RoomReactionMark, clock,
    },
    room::{CONVERSATION_LINES, ECHO_WAIT_SECONDS, REACTION_MARKS},
};
use kaeri_room::SendLimits;

struct Pending {
    id: String,
    text: String,
    at: i64,
    /// A reaction, and where in the episode: your own, shown once a relay has it.
    reaction: Option<(Reaction, f64)>,
    /// Try again of a send that went unechoed, by its id: whichever of the two echoes first
    /// shows the line, and the other adds nothing (F59).
    retry_of: Option<String>,
}

/// How long a send no relay echoed in time is kept for a late echo, ms: its line goes in then.
const LATE_ECHO_KEPT_MS: i64 = 120_000;

pub(crate) struct Chat {
    limits: SendLimits,
    lines: VecDeque<(String, RoomChatLine)>,
    marks: VecDeque<(String, RoomReactionMark)>,
    muted: BTreeSet<String>,
    pending: Vec<Pending>,
    /// Sends no relay echoed within [`ECHO_WAIT_SECONDS`]: a late echo still shows them (F59).
    late: Vec<Pending>,
    /// Lost sends whose late echo showed them: a Try again of one adds nothing (newest last).
    late_shown: VecDeque<String>,
    failed: Option<String>,
    next_id: u64,
    next_send: u64,
    told: (u32, u32),
    hidden: bool,
}

impl Chat {
    pub fn new(hidden: bool) -> Self {
        Self {
            limits: SendLimits::default(),
            lines: VecDeque::new(),
            marks: VecDeque::new(),
            muted: BTreeSet::new(),
            pending: Vec::new(),
            late: Vec::new(),
            late_shown: VecDeque::new(),
            failed: None,
            next_id: 1,
            next_send: 1,
            told: (0, 0),
            hidden,
        }
    }

    pub fn set_hidden(&mut self, hidden: bool) {
        self.hidden = hidden;
    }

    /// A new episode: the reaction marks were the last one's. Whether there were any to clear.
    pub fn new_episode(&mut self) -> bool {
        let had = !self.marks.is_empty();
        self.marks.clear();
        had
    }

    fn secs(now: i64) -> f64 {
        now as f64 / 1000.0
    }

    fn push(&mut self, mid: &str, from: &str, you: bool, body: RoomChatBody) {
        let clock = match &body {
            RoomChatBody::Reacted { at, .. } => Some(clock(*at)),
            _ => None,
        };
        let line = RoomChatLine {
            clock,
            id: self.next_id,
            from: from.to_owned(),
            you,
            body,
            muted: self.muted.contains(mid),
        };
        self.next_id += 1;
        self.lines.push_back((mid.to_owned(), line));
        while self.lines.len() > CONVERSATION_LINES {
            self.lines.pop_front();
        }
    }

    /// A line the room says.
    pub fn room_line(&mut self, message: RoomMessage) {
        self.push("", "", false, RoomChatBody::Room { message });
    }

    /// An id and the text to send, or why not. `Ok(None)` for nothing to send.
    pub fn say(
        &mut self,
        text: &str,
        now: i64,
    ) -> Result<Option<(String, String)>, RoomChatRefusal> {
        let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let text: String = text.chars().take(CHAT_MAX_LENGTH as usize).collect();
        if text.is_empty() {
            return Ok(None);
        }
        self.limits.take_message(Self::secs(now)).map_err(refusal)?;
        // Try again: the failed line, sent again.
        let retry_of = (self.failed.as_deref() == Some(text.as_str()))
            .then(|| self.late.iter().rev().find(|l| l.reaction.is_none() && l.text == text))
            .flatten()
            .map(|l| l.id.clone());
        self.failed = None;
        let id = format!("s{}", self.next_send);
        self.next_send += 1;
        self.pending.push(Pending {
            id: id.clone(),
            text: text.clone(),
            at: now,
            reaction: None,
            retry_of,
        });
        Ok(Some((id, text)))
    }

    /// An id for a reaction at `at`, or why not.
    pub fn react(
        &mut self,
        reaction: Reaction,
        at: Option<f64>,
        now: i64,
    ) -> Result<(String, f64), RoomChatRefusal> {
        let Some(at) = at else { return Err(RoomChatRefusal::NotPlaying) };
        self.limits.take_reaction(Self::secs(now)).map_err(refusal)?;
        let id = format!("s{}", self.next_send);
        self.next_send += 1;
        self.pending.push(Pending {
            id: id.clone(),
            text: String::new(),
            at: now,
            reaction: Some((reaction, at)),
            retry_of: None,
        });
        Ok((id, at))
    }

    /// This device's own send came back from a relay: show it. Late (after it was taken for
    /// lost) too: its line goes in then, and "Couldn't send" goes if it was that line (F59).
    pub fn echoed(&mut self, id: &str, me: &str) {
        let pending = if let Some(at) = self.pending.iter().position(|p| p.id == id) {
            self.pending.remove(at)
        } else if let Some(at) = self.late.iter().position(|l| l.id == id) {
            let late = self.late.remove(at);
            if late.reaction.is_none() && self.failed.as_deref() == Some(late.text.as_str()) {
                self.failed = None;
            }
            self.late_shown.push_back(late.id.clone());
            while self.late_shown.len() > 16 {
                self.late_shown.pop_front();
            }
            late
        } else {
            return;
        };
        // A Try again whose first send came back first: shown already. Else the first send's
        // own echo, whenever it comes, shows nothing more.
        if let Some(first) = &pending.retry_of {
            if self.late_shown.contains(first) {
                return;
            }
            self.late.retain(|l| &l.id != first);
        }
        match pending.reaction {
            None => self.push("", me, true, RoomChatBody::Said { text: pending.text }),
            // Your own reaction shows to you too: "You laughed at 12:04", and its tick.
            Some((reaction, at)) => {
                self.push(
                    "",
                    me,
                    true,
                    RoomChatBody::Reacted { reaction, at, with: Vec::new() },
                );
                self.mark("", me, true, reaction, at);
            }
        }
    }

    pub fn heard_said(&mut self, mid: &str, _id: &str, from: &str, text: &str, _muted: bool) {
        let text: String = text.chars().take(CHAT_MAX_LENGTH as usize).collect();
        self.push(mid, from, false, RoomChatBody::Said { text });
    }

    pub fn heard_reaction(
        &mut self,
        mid: &str,
        _id: &str,
        from: &str,
        reaction: Reaction,
        at: f64,
        muted: bool,
    ) {
        // Each reaction is a line of its own here; the conversation joins them (see there).
        self.push(mid, from, false, RoomChatBody::Reacted { reaction, at, with: Vec::new() });
        if !muted {
            self.mark(mid, from, false, reaction, at);
        }
    }

    fn mark(&mut self, mid: &str, from: &str, you: bool, reaction: Reaction, at: f64) {
        self.marks.push_back((
            mid.to_owned(),
            RoomReactionMark { at, from: from.to_owned(), reaction, clock: clock(at), you },
        ));
        while self.marks.len() > REACTION_MARKS {
            self.marks.pop_front();
        }
    }

    pub fn mute(&mut self, mid: &str, muted: bool) {
        if muted {
            self.muted.insert(mid.to_owned());
        } else {
            self.muted.remove(mid);
        }
        for (who, line) in &mut self.lines {
            if who == mid {
                line.muted = muted;
            }
        }
    }

    /// Lost sends and running waits. `true` when the conversation changed.
    pub fn tick(&mut self, now: i64) -> bool {
        let limit = i64::from(ECHO_WAIT_SECONDS) * 1000;
        let mut changed = false;
        let (lost, waiting): (Vec<Pending>, Vec<Pending>) =
            std::mem::take(&mut self.pending).into_iter().partition(|p| now - p.at > limit);
        self.pending = waiting;
        for p in lost {
            // A Try again unechoed in its turn: the first send is still the one a late echo
            // shows, and the retry's own late echo too.
            if p.reaction.is_none() {
                self.failed = Some(p.text.clone());
                changed = true;
            }
            self.late.push(p);
        }
        self.late.retain(|l| now - l.at <= LATE_ECHO_KEPT_MS);
        changed
    }

    /// The conversation as the apps show it: the same reaction in the same second, by people
    /// not yet named on the line before, joins that line. Never a muted person's (in or into),
    /// never your own, and worked out each time, so muting someone later takes them out again.
    pub fn conversation(&self) -> RoomConversation {
        let mut lines: Vec<RoomChatLine> = Vec::with_capacity(self.lines.len());
        // Who the last line names, by mid.
        let mut named: Vec<&str> = Vec::new();
        for (mid, line) in &self.lines {
            if let RoomChatBody::Reacted { reaction, at, .. } = &line.body
                && let Some(last) = lines.last_mut()
                && let RoomChatBody::Reacted { reaction: before, at: when, with } =
                    &mut last.body
                && !line.muted
                && !last.muted
                && !line.you
                && !last.you
                && reaction == before
                && at.floor() == when.floor()
                && !mid.is_empty()
                && !named.contains(&mid.as_str())
            {
                with.push(line.from.clone());
                named.push(mid);
                continue;
            }
            named.clear();
            named.push(mid);
            lines.push(line.clone());
        }
        RoomConversation {
            lines,
            marks: self
                .marks
                .iter()
                .filter(|(mid, _)| !self.muted.contains(mid))
                .map(|(_, m)| m.clone())
                .collect(),
            failed: self.failed.clone(),
        }
    }

    pub fn state(&mut self, now: i64) -> RoomChatState {
        let now = Self::secs(now);
        let waits = (
            self.limits.message_wait(now).ceil() as u32,
            self.limits.reaction_wait(now).ceil() as u32,
        );
        self.told = waits;
        RoomChatState {
            max_length: CHAT_MAX_LENGTH,
            muted: self.muted.iter().cloned().collect(),
            wait_seconds: waits.0,
            react_wait_seconds: waits.1,
            hidden: self.hidden,
        }
    }
}

fn refusal(wait: f64) -> RoomChatRefusal {
    RoomChatRefusal::Wait { seconds: wait.ceil().max(1.0) as u32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reacted(c: &RoomConversation) -> Vec<(String, Vec<String>, bool)> {
        c.lines
            .iter()
            .filter_map(|l| match &l.body {
                RoomChatBody::Reacted { with, .. } => {
                    Some((l.from.clone(), with.clone(), l.muted))
                }
                _ => None,
            })
            .collect()
    }

    fn line(from: &str, with: &[&str], muted: bool) -> (String, Vec<String>, bool) {
        (from.to_owned(), with.iter().map(|w| (*w).to_owned()).collect(), muted)
    }

    #[test]
    fn a_muted_persons_reaction_never_joins_another_line() {
        let mut chat = Chat::new(false);
        chat.mute("r", true);
        chat.heard_reaction("m", "1", "Mika", Reaction::Laugh, 12.2, false);
        chat.heard_reaction("r", "2", "Ren", Reaction::Laugh, 12.7, true);
        assert_eq!(
            reacted(&chat.conversation()),
            [line("Mika", &[], false), line("Ren", &[], true)]
        );
    }

    #[test]
    fn a_reaction_never_joins_a_muted_persons_line() {
        let mut chat = Chat::new(false);
        chat.mute("r", true);
        chat.heard_reaction("r", "1", "Ren", Reaction::Laugh, 12.2, true);
        chat.heard_reaction("m", "2", "Mika", Reaction::Laugh, 12.7, false);
        assert_eq!(
            reacted(&chat.conversation()),
            [line("Ren", &[], true), line("Mika", &[], false)]
        );
    }

    #[test]
    fn nobody_is_named_twice_in_one_reaction_line() {
        let mut chat = Chat::new(false);
        chat.heard_reaction("m", "1", "Mika", Reaction::Laugh, 12.1, false);
        chat.heard_reaction("r", "2", "Ren", Reaction::Laugh, 12.4, false);
        chat.heard_reaction("r", "3", "Ren", Reaction::Laugh, 12.8, false);
        chat.heard_reaction("m", "4", "Mika", Reaction::Laugh, 12.9, false);
        let lines = reacted(&chat.conversation());
        assert!(
            lines.iter().all(|(from, with, _)| !with.contains(from)
                && with.iter().enumerate().all(|(i, w)| !with[..i].contains(w))),
            "{lines:?}"
        );
        assert_eq!(lines[0], line("Mika", &["Ren"], false));
    }

    #[test]
    fn your_own_reaction_is_a_line_and_a_mark_once_a_relay_echoes_it() {
        let mut chat = Chat::new(false);
        let (id, at) = chat.react(Reaction::Laugh, Some(12.4), 0).unwrap();
        assert!(reacted(&chat.conversation()).is_empty(), "not before a relay has it");
        chat.echoed(&id, "Ada");
        let conversation = chat.conversation();
        let last = conversation.lines.last().unwrap();
        assert!(last.you && last.from == "Ada", "{last:?}");
        assert!(
            matches!(last.body, RoomChatBody::Reacted { reaction: Reaction::Laugh, at: a, .. } if a == at),
            "{last:?}"
        );
        assert_eq!(
            conversation.marks,
            [RoomReactionMark {
                at,
                from: "Ada".into(),
                reaction: Reaction::Laugh,
                clock: clock(at),
                you: true
            }]
        );
        // Someone else's same reaction in that second is a line of its own.
        chat.heard_reaction("m", "1", "Mika", Reaction::Laugh, 12.6, false);
        assert_eq!(
            reacted(&chat.conversation()),
            [line("Ada", &[], false), line("Mika", &[], false)]
        );
    }

    #[test]
    fn a_reactions_moment_reads_the_same_on_every_platform() {
        // F34: 670.9 s read 11:10 on one device and 11:11 on another, each rounding its own
        // way. The engine says it, floored to the whole second, h:mm:ss past an hour.
        let mut chat = Chat::new(false);
        chat.heard_reaction("m", "1", "Mika", Reaction::Laugh, 670.9, false);
        chat.heard_reaction("r", "2", "Ren", Reaction::Gasp, 3725.5, false);
        let (id, _) = chat.react(Reaction::Clap, Some(59.99), 0).unwrap();
        chat.echoed(&id, "Ada");
        let conversation = chat.conversation();
        let clocks: Vec<Option<&str>> =
            conversation.lines.iter().map(|l| l.clock.as_deref()).collect();
        assert_eq!(clocks, [Some("11:10"), Some("1:02:05"), Some("0:59")]);
        let marks: Vec<&str> = conversation.marks.iter().map(|m| m.clock.as_str()).collect();
        assert_eq!(marks, ["11:10", "1:02:05", "0:59"]);
        // Said lines have no moment.
        let (id, _) = chat.say("hi", 10_000).unwrap().unwrap();
        chat.echoed(&id, "Ada");
        assert_eq!(chat.conversation().lines.last().unwrap().clock, None);
    }

    #[test]
    fn your_own_reaction_mark_is_flagged_yours_and_no_one_elses() {
        // Call 19: your own tick reads "You laughed", so the mark says it is yours.
        let mut chat = Chat::new(false);
        chat.heard_reaction("m", "1", "Mika", Reaction::Laugh, 12.2, false);
        let (id, _) = chat.react(Reaction::Laugh, Some(12.4), 0).unwrap();
        chat.echoed(&id, "Ada");
        chat.heard_reaction("r", "2", "Ren", Reaction::Gasp, 30.0, false);
        let conversation = chat.conversation();
        let marks: Vec<(&str, bool)> =
            conversation.marks.iter().map(|m| (m.from.as_str(), m.you)).collect();
        assert_eq!(marks, [("Mika", false), ("Ada", true), ("Ren", false)]);
    }

    fn said(chat: &Chat, text: &str) -> usize {
        chat.conversation()
            .lines
            .iter()
            .filter(|l| l.you && matches!(&l.body, RoomChatBody::Said { text: t } if t == text))
            .count()
    }

    /// F59: a send no relay echoed within 5 s was let go and said as "Couldn't send"; its echo
    /// arriving later found nothing waiting, and the line was lost from the sender's own
    /// conversation. A late echo puts the line in, and "Couldn't send" goes.
    #[test]
    fn a_late_echo_puts_the_line_in_and_clears_couldnt_send() {
        let mut chat = Chat::new(false);
        let (id, _) = chat.say("on my way", 0).unwrap().unwrap();
        assert!(chat.tick(6_000));
        assert_eq!(chat.conversation().failed.as_deref(), Some("on my way"));
        assert_eq!(said(&chat, "on my way"), 0);
        chat.echoed(&id, "Ada");
        assert_eq!(said(&chat, "on my way"), 1);
        assert_eq!(chat.conversation().failed, None);
    }

    /// Try again went out, and the first send's late echo came too: the line shows once,
    /// whichever echo comes first.
    #[test]
    fn a_try_again_and_the_first_sends_late_echo_show_the_line_once() {
        for first_echo_first in [true, false] {
            let mut chat = Chat::new(false);
            let (first, _) = chat.say("on my way", 0).unwrap().unwrap();
            chat.tick(6_000);
            let (again, _) = chat.say("on my way", 7_000).unwrap().unwrap();
            assert_eq!(chat.conversation().failed, None, "Try again clears it");
            let order = if first_echo_first { [&first, &again] } else { [&again, &first] };
            for id in order {
                chat.echoed(id, "Ada");
                assert_eq!(said(&chat, "on my way"), 1, "first echo first: {first_echo_first}");
            }
        }
    }

    /// Try again unechoed in its turn as well, then both echoes late: once.
    #[test]
    fn a_try_again_also_late_shows_the_line_once() {
        let mut chat = Chat::new(false);
        let (first, _) = chat.say("on my way", 0).unwrap().unwrap();
        chat.tick(6_000);
        let (again, _) = chat.say("on my way", 7_000).unwrap().unwrap();
        chat.tick(13_000);
        assert_eq!(chat.conversation().failed.as_deref(), Some("on my way"));
        chat.echoed(&first, "Ada");
        chat.echoed(&again, "Ada");
        assert_eq!(said(&chat, "on my way"), 1);
        assert_eq!(chat.conversation().failed, None);
    }

    /// The same text said again on purpose, not as Try again, is a line of its own.
    #[test]
    fn the_same_words_said_twice_are_two_lines() {
        let mut chat = Chat::new(false);
        let (one, _) = chat.say("ha", 0).unwrap().unwrap();
        chat.echoed(&one, "Ada");
        let (two, _) = chat.say("ha", 3_000).unwrap().unwrap();
        chat.echoed(&two, "Ada");
        assert_eq!(said(&chat, "ha"), 2);
    }

    /// A reaction echoed late still shows, with its tick.
    #[test]
    fn a_late_reactions_echo_still_shows_it() {
        let mut chat = Chat::new(false);
        let (id, _) = chat.react(Reaction::Laugh, Some(42.0), 0).unwrap();
        chat.tick(6_000);
        chat.echoed(&id, "Ada");
        let conversation = chat.conversation();
        assert!(
            conversation
                .lines
                .iter()
                .any(|l| l.you && matches!(l.body, RoomChatBody::Reacted { .. }))
        );
        assert_eq!(conversation.marks.len(), 1);
    }

    #[test]
    fn muting_someone_later_takes_them_out_of_a_shared_line() {
        let mut chat = Chat::new(false);
        chat.heard_reaction("m", "1", "Mika", Reaction::Laugh, 12.2, false);
        chat.heard_reaction("r", "2", "Ren", Reaction::Laugh, 12.7, false);
        assert_eq!(reacted(&chat.conversation()), [line("Mika", &["Ren"], false)]);
        chat.mute("r", true);
        assert_eq!(
            reacted(&chat.conversation()),
            [line("Mika", &[], false), line("Ren", &[], true)]
        );
        let first = chat.conversation().lines[0].id;
        chat.mute("r", false);
        assert_eq!(chat.conversation().lines[0].id, first, "the same line in every snapshot");
    }
}
