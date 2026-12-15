//! The room as the column, the strip and the banner draw it, gathered from the engine's records:
//! [`kaeri_model::room::RoomView`] with the members of [`Event::RoomMembers`], or an invite's
//! [`RoomGlimpse`] before joining. The parts are the engine's own types; only the gathering is
//! this app's.
//!
//! [`Event::RoomMembers`]: kaeri_model::event::Event::RoomMembers

pub use kaeri_model::room::{
    MemberState, MoveCandidate, PausedFor, RelayHealth, RoomCarriedOn, RoomConnection,
    RoomGlimpse, RoomMember, RoomUpNext, WaitReason,
};
use kaeri_model::room::{RoomChatBody, RoomConversation};
#[cfg(any(test, feature = "fixtures"))]
pub use kaeri_model::room::{RoomEpisode, RoomEpisodeInfo};

/// The room before play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Before {
    /// Nobody has pressed Play for everyone yet.
    Idle,
    /// Play pressed, waiting for everyone's first frame.
    Waiting,
    /// Everyone is ready: the count before play, in seconds.
    Count(u32),
}

/// The room as this app draws it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RoomView {
    pub room_id: String,
    /// The show's title.
    pub title: String,
    /// The room's episode number.
    pub episode: String,
    /// The episode's own name, when known.
    pub episode_title: Option<String>,
    /// The episode's length in minutes, when known.
    pub minutes: Option<u32>,
    /// This device's name in the room.
    pub name: String,
    /// The name is one chosen, not the device's kind: while it isn't, the conversation offers
    /// Set a name.
    pub name_chosen: bool,
    pub connection: RoomConnection,
    pub relays: Vec<RelayHealth>,
    pub members: Vec<RoomMember>,
    pub playing: bool,
    pub paused_by: Option<String>,
    /// Who moved the paused room to its place since it paused, when not who paused it (E10).
    pub moved_by: Option<String>,
    /// You moved the paused room to its place (E10).
    pub moved_by_you: bool,
    /// The room's position in seconds, at `position_at_ms`.
    pub position: f64,
    pub position_at_ms: i64,
    pub waiting: Vec<PausedFor>,
    /// When the wait may show: a second after it began.
    pub wait_shown_at_ms: Option<i64>,
    /// When Carry on comes forward.
    pub carry_on_at_ms: Option<i64>,
    pub can_carry_on: bool,
    pub can_dont_wait: bool,
    pub carried_on: Option<RoomCarriedOn>,
    pub up_next: Option<RoomUpNext>,
    pub link: Option<String>,
    pub move_candidates: Vec<MoveCandidate>,
    /// Not started yet.
    pub before_play: bool,
    /// Everyone is ready: play starts for everyone at this time.
    pub starts_at_ms: Option<i64>,
    /// Opened from an invite, not joined yet: who invited, empty when the invite names nobody.
    pub invited_by: Option<String>,
    /// The room an invite opens has its ten already.
    pub over_cap: bool,
}

impl RoomView {
    /// The engine's room with its members.
    pub fn from_engine(view: &kaeri_model::room::RoomView, members: &[RoomMember]) -> Self {
        let room = view.room_episode.as_ref();
        Self {
            room_id: view.room_id.clone(),
            title: room.map(|r| r.title.clone()).unwrap_or_default(),
            episode: room
                .map(|r| r.episode.clone())
                .or_else(|| view.episode.as_ref().map(|e| e.episode.clone()))
                .unwrap_or_default(),
            episode_title: room.and_then(|r| r.name.clone()),
            minutes: None,
            name: view.name.clone(),
            name_chosen: view.name_chosen,
            connection: view.connection,
            relays: view.relays.clone(),
            members: members.to_vec(),
            playing: view.playing,
            paused_by: if view.paused_by_you {
                members.iter().find(|m| m.you).map(|m| m.name.clone())
            } else {
                view.paused_by.clone()
            },
            moved_by: view.moved_by.clone(),
            moved_by_you: view.moved_by_you,
            position: view.position.unwrap_or(0.0),
            position_at_ms: view.position_at_ms,
            waiting: view.waiting.clone(),
            wait_shown_at_ms: view.wait_shown_at_ms,
            carry_on_at_ms: view.carry_on_at_ms,
            can_carry_on: view.can_carry_on,
            can_dont_wait: view.can_dont_wait,
            carried_on: view.carried_on.clone(),
            up_next: view.up_next.clone(),
            link: view.link.clone(),
            move_candidates: view.move_candidates.clone(),
            before_play: view.before_play,
            starts_at_ms: view.starts_at_ms,
            invited_by: None,
            over_cap: false,
        }
    }

    /// The room an invite opens, before joining it: who invited, and who is in it.
    pub fn from_glimpse(glimpse: &RoomGlimpse) -> Self {
        let room = glimpse.room_episode.as_ref();
        // A room nobody answered for has no episode in the look: the card says the invite's
        // own title and episode, as the link carries them.
        let link = glimpse.invite.as_deref().and_then(kaeri_model::room::RoomTarget::parse);
        let link_title = link.as_ref().and_then(|l| l.title.clone());
        let link_episode = link.as_ref().and_then(|l| l.episode.clone());
        let link_by = link.and_then(|l| l.by);
        Self {
            room_id: glimpse.room_id.clone().unwrap_or_default(),
            title: room.map(|r| r.title.clone()).or(link_title).unwrap_or_default(),
            episode: room.map(|r| r.episode.clone()).or(link_episode).unwrap_or_default(),
            episode_title: room.and_then(|r| r.name.clone()),
            members: glimpse.members.iter().filter(|m| !m.you).cloned().collect(),
            playing: glimpse.playing,
            connection: RoomConnection::Connected,
            // An invite made with no name chosen carries none: "You're invited".
            invited_by: Some(glimpse.by.clone().or(link_by).unwrap_or_default()),
            over_cap: glimpse.full,
            ..Self::default()
        }
    }

    /// The room before play, at `now_ms`.
    pub fn before(&self, now_ms: i64) -> Option<Before> {
        if !self.before_play {
            return None;
        }
        if let Some(at) = self.starts_at_ms {
            let secs = ((at - now_ms) as f64 / 1000.0).ceil().max(0.0) as u32;
            return Some(Before::Count(secs));
        }
        Some(if self.waiting.is_empty() { Before::Idle } else { Before::Waiting })
    }

    /// The room's position at `now_ms`: it runs on while the room plays.
    pub fn position_at(&self, now_ms: i64) -> f64 {
        if self.playing && self.position_at_ms > 0 {
            self.position + ((now_ms - self.position_at_ms).max(0) as f64 / 1000.0)
        } else {
            self.position
        }
    }

    /// Carry on is offered at `now_ms`.
    pub fn carry_on_now(&self, now_ms: i64) -> bool {
        self.can_carry_on || self.carry_on_at_ms.is_some_and(|at| now_ms >= at)
    }

    /// The wait shows at `now_ms`: a wait under a second never does.
    pub fn wait_shows(&self, now_ms: i64) -> bool {
        !self.waiting.is_empty() && self.wait_shown_at_ms.is_none_or(|at| now_ms >= at)
    }

    pub fn you(&self) -> Option<&RoomMember> {
        self.members.iter().find(|m| m.you)
    }

    /// How many relays answer.
    pub fn relays_up(&self) -> usize {
        self.relays.iter().filter(|r| r.healthy).count()
    }
}

/// One line of the room's conversation, as the column shows it.
#[derive(Debug, Clone, PartialEq)]
pub enum ConvLine {
    /// What the room did: "Mika paused at 12:04".
    System(String),
    Said {
        who: String,
        text: String,
        you: bool,
    },
}

/// A reaction line's moment as the engine says it, or by the engine's own rule.
fn clock(line: &kaeri_model::room::RoomChatLine, at: f64) -> String {
    line.clock.clone().unwrap_or_else(|| kaeri_model::room::clock(at))
}

impl ConvLine {
    /// The engine's conversation as lines, muted people's left out.
    pub fn from_engine(conversation: &RoomConversation) -> Vec<Self> {
        conversation
            .lines
            .iter()
            .filter(|l| !l.muted)
            .map(|l| match &l.body {
                RoomChatBody::Said { text } => {
                    Self::Said { who: l.from.clone(), text: text.clone(), you: l.you }
                }
                // Your own reaction is a line of its own: "You laughed at 12:04".
                RoomChatBody::Reacted { reaction, at, .. } if l.you => {
                    Self::System(super::copy::reacted_you(*reaction, &clock(l, *at)))
                }
                // Others reacting together: "Ren and Mika laughed at 12:04".
                RoomChatBody::Reacted { reaction, at, with } => {
                    let mut names = vec![l.from.as_str()];
                    names.extend(with.iter().map(String::as_str));
                    let who = super::words::join_names(&names);
                    Self::System(super::copy::reacted(*reaction, &who, &clock(l, *at)))
                }
                RoomChatBody::Room { message } => Self::System(message.text.clone()),
            })
            .collect()
    }
}

#[cfg(test)]
mod reaction_tests {
    use kaeri_model::room::{Reaction, RoomChatBody, RoomChatLine, RoomConversation};

    use super::ConvLine;

    fn reacted(from: &str, you: bool, with: &[&str]) -> RoomChatLine {
        RoomChatLine {
            id: 1,
            from: from.into(),
            you,
            body: RoomChatBody::Reacted {
                reaction: Reaction::Laugh,
                at: 724.0,
                with: with.iter().map(|w| (*w).to_owned()).collect(),
            },
            muted: false,
            clock: Some(kaeri_model::room::clock(724.0)),
        }
    }

    fn lines(lines: Vec<RoomChatLine>) -> Vec<ConvLine> {
        ConvLine::from_engine(&RoomConversation { lines, marks: Vec::new(), failed: None })
    }

    #[test]
    fn your_own_reaction_is_yours_and_others_are_joined() {
        assert_eq!(
            lines(vec![reacted("Ada", true, &[])]),
            [ConvLine::System(kaeri_i18n::t::room_reacted_you_laugh("12:04"))]
        );
        assert_eq!(
            lines(vec![reacted("Ren", false, &["Mika"])]),
            [ConvLine::System(kaeri_i18n::t::room_reacted_laugh(
                &super::super::words::join_names(&["Ren", "Mika"]),
                "12:04"
            ))]
        );
    }

    #[test]
    fn a_reaction_s_moment_is_the_engine_s_past_an_hour_too() {
        let mut line = reacted("Ren", false, &[]);
        line.clock = Some(kaeri_model::room::clock(3727.9));
        assert_eq!(
            lines(vec![line]),
            [ConvLine::System(kaeri_i18n::t::room_reacted_laugh("Ren", "1:02:07"))]
        );
    }
}

#[cfg(test)]
mod glimpse_tests {
    use kaeri_model::room::RoomGlimpse;

    use super::RoomView;

    const LINK: &str =
        "https://kaeri.app/room#v=3&k=FrCoj4tZCTY5FHxkHY08Fg&by=Mika&n=Made-up%20Show&e=7";

    #[test]
    fn a_silent_room_s_card_says_the_invite_s_own_title_and_episode() {
        let glimpse = RoomGlimpse {
            room_id: None,
            by: None,
            members: Vec::new(),
            room_episode: None,
            playing: false,
            full: false,
            invite: Some(LINK.into()),
        };
        let view = RoomView::from_glimpse(&glimpse);
        assert_eq!(view.title, "Made-up Show");
        assert_eq!(view.episode, "7");
        assert_eq!(view.invited_by.as_deref(), Some("Mika"));
        assert!(view.members.is_empty(), "no one counted");
    }
}
