//! The room, for a front end: the invite link a room is shared by, read and written by the
//! model's rules so every app makes and opens the same links, and, in a testing build, a room
//! with scripted members for the Fixtures apps, with one call per board frame
//! ([`FfiFakeRoom::stage`]).
//!
//! The room itself is the engine's, through `Command::Room` and the `Room*` events.

use kaeri_model::room::{RoomShare, RoomTarget};

/// What pasted text or an opened link names: a room's invite, or an older version's
/// (`old` set: "This invite is from an older version of Kaeri. Ask for a new one."). `None` for
/// anything else.
#[uniffi::export]
pub fn parse_room_target(text: String) -> Option<RoomTarget> {
    RoomTarget::parse(&text)
}

/// The `kaeri://party#…` form of an https invite, for a device with the app (the TV handoff).
/// `None` when it isn't a room's invite.
#[uniffi::export]
pub fn room_app_link(link: String) -> Option<String> {
    RoomShare::parse(&link).ok().flatten().map(|share| share.app_link())
}

/// A room name as the person types or pastes it, cleaned the engine's way for the field: no
/// control or direction characters, single spaces, none at the start, at most
/// [`kaeri_room::name::MAX`] characters. A space at the end stays while typing; Save sends the
/// field's text and the engine trims it.
#[cfg(feature = "room")]
#[uniffi::export]
pub fn room_name_clean(name: String) -> String {
    kaeri_room::name::clean_typing(&name)
}

/// The letter on a face for `name`: its first character, in capitals where the script has them.
#[cfg(feature = "room")]
#[uniffi::export]
pub fn room_name_initial(name: String) -> String {
    kaeri_room::name::initial(&name)
}

#[cfg(all(feature = "room", feature = "testing"))]
pub use fake::{FfiFakeRoom, FfiRoomScene};

/// Where the room's scenes put the playhead: inside the Fixtures apps' clip, which the app's
/// player plays to its end and on to the next episode. A seek past it ends the episode, and the
/// scene can't be shot.
#[cfg(feature = "testing")]
mod scene {
    /// The Fixtures apps' clip, in seconds.
    pub const CLIP_SECS: f64 = 60.0;
    /// Where the clip's opening mark ends: Skip opening's target.
    pub const OPENING_ENDS: f64 = 20.0;
    /// Up Next's window before the end, which a scene keeps clear of.
    const UP_NEXT_SECS: f64 = 10.0;
    /// A seek's target: after the opening, well before Up Next.
    pub const SEEK_TO: f64 = OPENING_ENDS + (CLIP_SECS - UP_NEXT_SECS - OPENING_ENDS) * 0.5;
    const _: () = assert!(SEEK_TO > OPENING_ENDS && SEEK_TO < CLIP_SECS - UP_NEXT_SECS);

    /// `fraction` of the way through the clip.
    pub fn at(fraction: f64) -> f64 {
        (CLIP_SECS * fraction).round()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn every_scene_position_is_inside_the_clip() {
            assert_eq!(SEEK_TO, 35.0);
            for f in [0.15, 0.4, 0.65] {
                assert!(at(f) < CLIP_SECS - UP_NEXT_SECS);
            }
        }
    }
}

#[cfg(all(feature = "room", feature = "testing"))]
mod fake {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::Duration,
    };

    use kaeri_model::{
        command::Command,
        room::{Reaction, RoomCommand, RoomShare},
    };
    use kaeri_room::{
        fake::{FakeRoom, YOU},
        wire::{self, Ep, StateCode},
    };
    use tokio::runtime::Handle;

    use crate::engine::FfiEngine;

    /// The title every scene's room watches: Stardust Wayfarer (fixtures 900001), whose episodes
    /// play in the Fixtures apps. The board draws another made-up title; this one plays.
    const TITLE: u32 = 900_001;
    const TITLE_NAME: &str = "Stardust Wayfarer";
    /// The board's episode, and the one after it.
    const EPISODE: &str = "9";
    const NEXT: &str = "10";
    /// An episode no device can play yet: Natsukaze Relay (fixtures 900006) has aired 8 of 12.
    const UNAIRED: (u32, &str) = (900_006, "9");
    /// The device's name in every scene.
    const DEVICE: &str = "Ada";

    /// One scene per frame family on the room board, staged by [`FfiFakeRoom::stage`]: the
    /// device is Ada, with Mika and Ren (and Sora, Kenji and Noa in the six-person ones) in a
    /// room watching Stardust Wayfarer episode 9. Menus, dialogs, Invite, Details and Edit relays
    /// are the app's own, opened over [`FfiRoomScene::Watching`].
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiRoomScene {
        /// Before play: Mika and Ada Ready, Ren Loading · 4 s; nobody pressed Play for everyone.
        BeforePlay,
        /// Before play, Play pressed, waiting for Ren: "Starting when Ren is ready", 6 s.
        BeforePlayWait,
        /// Before play at 20 s: Start without Ren.
        BeforePlayCap,
        /// Everyone is ready: "Starting in 3" (`starts_at_ms`).
        Starting,
        /// Opened from an invite, not joined yet: a `RoomGlimpse` with Mika and Ren.
        Invited,
        /// The same with ten people there: Join anyway.
        InvitedFull,
        /// Watching together: everyone Watching.
        Watching,
        /// Mika paused: Mika reads Paused it.
        Paused,
        /// Mika paused, then Ren moved the place: "Ren moved it to …" (0.6.1 E10).
        PausedMoved,
        /// Paused for Ren, loading 6 s.
        WaitLoading,
        /// Paused for Ren at 20 s: Carry on.
        WaitCap,
        /// Mika carried on without Ren, who is still loading (24 s): `carried_on`.
        CarriedOn,
        /// Ada's own player is loading (6 s): "Paused for you", Don't wait for me.
        YouLoading,
        /// Ren buffering 3 s in a room of 3: the room waits.
        Buffering,
        /// Ren buffering in a room of six: no wait, Ren's row says Buffering.
        BufferingSix,
        /// Ren is choosing a source.
        Choosing,
        /// Ren has no source.
        NoSource,
        /// Ren closed the player.
        PlayerClosed,
        /// Ren's device stopped answering.
        Reconnecting,
        /// Paused for Ren, not heard for 16 s: "Paused for Ren · Reconnecting" (0.6.1 E13).
        WaitReconnecting,
        /// Ren is 4 s behind.
        Behind,
        /// Ren is on episode 8.
        OtherEpisode,
        /// Ren left: the row stays dimmed for 4 s.
        Left,
        /// Ada is choosing a source.
        YouChoosing,
        /// None of Ada's sources has the episode.
        YouNoSource,
        /// Ada is 4 s behind.
        YouBehind,
        /// No relay answers Ada: Reconnecting to the room.
        YouReconnecting,
        /// Six people; Sora has no source.
        Six,
        /// One of three relays isn't answering.
        RelayTrouble,
        /// Up next counts for everyone: "Up next in 8 s".
        UpNext,
        /// Ada's file reached its end first: "Waiting for Ren to finish".
        UpNextWaiting,
        /// Mika skipped the opening.
        SkippedOpening,
        /// The chat: lines, reactions, and the room's own lines.
        Chat,
        /// Mika moved the room and ticked Ada: the Go along offer (`RoomMoveOffer`).
        MoveOffer,
        /// The old room afterwards, as Ada who stayed sees it: Mika moved, Ren went along
        /// (`moved`).
        MovedAway,
        /// An invite none of whose relays answer: `RoomLeft { Unreachable }`.
        Unreachable,
    }

    /// A room with members the test or the Fixtures app plays, so it can be joined, steered and
    /// left with no network. Testing builds only.
    #[derive(uniffi::Object)]
    pub struct FfiFakeRoom {
        fake: FakeRoom,
        engine: Arc<FfiEngine>,
        handle: Handle,
        /// Join with no name given: see [`FfiFakeRoom::unnamed`].
        unnamed: AtomicBool,
    }

    #[uniffi::export]
    impl FfiEngine {
        /// An empty room with scripted members on fake relays: rooms this engine starts go there
        /// too, never to a public relay. Testing builds only.
        pub fn start_fake_room(self: Arc<Self>) -> Arc<FfiFakeRoom> {
            let handle = self.runtime_handle();
            let clock: kaeri_room::fake::Clock = Arc::new(kaeri_engine::room::now_ms);
            let fake = {
                let _entered = handle.enter();
                FakeRoom::start(clock)
            };
            Arc::new(FfiFakeRoom {
                fake,
                engine: self,
                handle,
                unnamed: AtomicBool::new(false),
            })
        }
    }

    fn ep(episode: &str) -> Ep {
        Ep(TITLE, episode.to_owned())
    }

    fn reaction(r: Reaction) -> wire::Reaction {
        match r {
            Reaction::Laugh => wire::Reaction::Laugh,
            Reaction::Gasp => wire::Reaction::Gasp,
            Reaction::Clap => wire::Reaction::Clap,
            Reaction::Cry => wire::Reaction::Cry,
        }
    }

    impl FfiFakeRoom {
        fn run<T>(&self, f: impl FnOnce(&FakeRoom) -> T) -> T {
            let _entered = self.handle.enter();
            f(&self.fake)
        }

        fn pause(&self, ms: u64) {
            std::thread::sleep(Duration::from_millis(ms));
        }

        /// Wait up to `secs` for the device to be in the room.
        fn wait_joined(&self, secs: u64) -> bool {
            for _ in 0..secs * 20 {
                if self.fake.you().is_some() {
                    self.pause(200);
                    return true;
                }
                self.pause(50);
            }
            false
        }

        fn join(&self) {
            self.engine.send(Command::Room(RoomCommand::Lobby {
                invite: Some(self.invite("Mika".into())),
                // Unnamed: the settings' name, none in Fixtures, so the device's kind.
                name: (!self.unnamed.load(Ordering::Relaxed)).then(|| DEVICE.into()),
                pick: None,
                anyway: true,
            }));
        }
    }

    #[uniffi::export]
    impl FfiFakeRoom {
        /// Scenes staged after this join with no name given (`on`), as a device whose person
        /// set none: it goes by its kind ("Mac") and `RoomView.name_chosen` is false. Off, they
        /// join as Ada.
        pub fn unnamed(&self, on: bool) {
            self.unnamed.store(on, Ordering::Relaxed);
        }

        /// The room's https invite, as `by` would share it; with `by` empty, as someone with no
        /// name set shares it: no `by`, "You're invited".
        pub fn invite(&self, by: String) -> String {
            RoomShare {
                secret: self.fake.secret(),
                relays: self.fake.relays(),
                by: Some(by).filter(|b| !b.is_empty()),
                title: Some(TITLE_NAME.into()),
                episode: Some(EPISODE.into()),
            }
            .https_link()
        }

        /// The fake relays' addresses.
        pub fn relays(&self) -> Vec<String> {
            self.fake.relays()
        }

        /// `name` comes into the room.
        pub fn add_member(&self, name: String) {
            self.run(|f| f.add_member(&name));
        }

        /// `name` starts the room on `episode` of the scenes' title, playing or waiting for Play
        /// for everyone.
        pub fn member_starts(&self, name: String, episode: String, play: bool) {
            let next = episode.parse::<u32>().ok().map(|n| ep(&(n + 1).to_string()));
            self.run(|f| f.member_starts(&name, ep(&episode), next, play));
        }

        /// This device's playback of `episode` takes its seat `ms` late when a room opens: a slow
        /// device, its player busy a moment as the room starts.
        pub fn seat_late(&self, episode: String, ms: u64) {
            // On this engine's runtime: its playbacks alone take it.
            let _entered = self.handle.enter();
            kaeri_engine::playback::seat::testing_seat_late(TITLE, &episode, ms);
        }

        /// `name` comes back on its player not ready for the room's wait, and the Status that
        /// would make it ready is lost (session F20).
        pub fn member_rejoins_with_lost_status(&self, name: String) {
            self.run(|f| f.member_rejoins_with_lost_status(&name));
        }

        /// `name`'s Up next count ended: it moves the room on to `episode`.
        pub fn member_moves_on(&self, name: String, episode: String) {
            let next = episode.parse::<u32>().ok().map(|n| ep(&(n + 1).to_string()));
            self.run(|f| f.member_moves_on(&name, ep(&episode), next));
        }

        /// `name` started Up next's count at the same moment as the room's last write, and wins.
        pub fn member_ties_up_next(&self, name: String) {
            self.run(|f| f.member_ties_up_next(&name));
        }

        /// `name` pressed play (or pause) at the same moment as the room's last write, and wins.
        pub fn member_ties(&self, name: String, play: bool) {
            self.run(|f| f.member_ties(&name, play));
        }

        pub fn member_pauses(&self, name: String) {
            self.run(|f| f.member_pauses(&name));
        }

        pub fn member_plays(&self, name: String) {
            self.run(|f| f.member_plays(&name));
        }

        pub fn member_seeks(&self, name: String, to: f64) {
            self.run(|f| f.member_seeks(&name, to));
        }

        pub fn member_skips_opening(&self, name: String, to: f64) {
            self.run(|f| f.member_skips_opening(&name, to));
        }

        pub fn member_carries_on(&self, name: String) {
            self.run(|f| f.member_carries_on(&name));
        }

        /// `name` has been opening the episode for `seconds`; the room waits until
        /// [`Self::member_ready`].
        pub fn member_loads(&self, name: String, seconds: f64) {
            self.run(|f| f.member_loads(&name, seconds));
        }

        pub fn member_ready(&self, name: String) {
            self.run(|f| f.member_ready(&name));
        }

        /// `name` has stalled for `seconds`; in a room of 5 or fewer it holds the room.
        pub fn member_stalls(&self, name: String, seconds: f64) {
            self.run(|f| f.member_stalls(&name, seconds));
        }

        pub fn member_behind(&self, name: String, seconds: f64) {
            self.run(|f| f.member_behind(&name, seconds));
        }

        pub fn member_on_episode(&self, name: String, episode: String) {
            self.run(|f| f.member_on_episode(&name, ep(&episode)));
        }

        pub fn member_chooses_source(&self, name: String) {
            self.run(|f| f.member_chooses_source(&name));
        }

        pub fn member_has_no_source(&self, name: String) {
            self.run(|f| f.member_has_no_source(&name));
        }

        pub fn member_closes_player(&self, name: String) {
            self.run(|f| f.member_closes_player(&name));
        }

        pub fn member_backgrounds(&self, name: String) {
            self.run(|f| f.member_backgrounds(&name));
        }

        /// `name`'s device goes silent: Reconnecting at once, Left after 3 minutes.
        /// This device's sync answers reach the others `ms` after it sent them (0: at once).
        pub fn device_answers_late(&self, ms: u64) {
            self.run(|f| f.device_answers_late(ms));
        }

        /// This device's Hellos reach the others `ms` after it sent them (0: at once).
        pub fn device_hellos_late(&self, ms: u64) {
            self.run(|f| f.device_hellos_late(ms));
        }

        /// `name` answers no sync request from now on, and is still there (F92).
        pub fn member_answers_none(&self, name: String) {
            self.run(|f| f.member_answers_none(&name));
        }

        /// `name`'s app is launched afresh: a new member joins under the same name and kind.
        /// `old_lives`: the old one goes on too, as `{name} (before)`; else it went quiet 25 s
        /// before.
        pub fn member_relaunches_fresh(&self, name: String, old_lives: bool) {
            self.run(|f| f.member_relaunches_fresh(&name, old_lives));
        }

        /// The old members a fresh relaunch left quiet are silent past the Left timeout now.
        pub fn relaunched_go_past_left(&self) {
            self.run(|f| f.relaunched_go_past_left());
        }

        pub fn member_drops(&self, name: String) {
            self.run(|f| f.member_drops(&name));
        }

        /// A heartbeat from `name` written `secs` ago arrives only now.
        pub fn member_late_heartbeat(&self, name: String, secs: f64) {
            self.run(|f| f.member_late_heartbeat(&name, secs));
        }

        /// `name` carried on without someone this device never met.
        pub fn member_carries_on_without_a_stranger(&self, name: String) {
            self.run(|f| f.member_carries_on_without_a_stranger(&name));
        }

        /// `name`'s device went silent long enough ago to be Left now, with no word.
        pub fn member_dies(&self, name: String) {
            self.run(|f| f.member_dies(&name));
        }

        /// `name`'s device freezes: silent, ready for no wait, not yet Reconnecting.
        pub fn member_freezes(&self, name: String) {
            self.run(|f| f.member_freezes(&name));
        }

        /// `name` went quiet `secs` ago and stays so, short of Reconnecting.
        pub fn member_quiet_for(&self, name: String, secs: f64) {
            self.run(|f| f.member_quiet_for(&name, secs));
        }

        pub fn member_returns(&self, name: String) {
            self.run(|f| f.member_returns(&name));
        }

        /// `name` changes its name to `to`: the room hears "{name} is now {to}". Script it by
        /// `to` from then on.
        pub fn member_renames(&self, name: String, to: String) {
            self.run(|f| f.member_renames(&name, &to));
        }

        pub fn member_says(&self, name: String, message: String) {
            self.run(|f| f.member_says(&name, &message));
        }

        pub fn member_reacts(&self, name: String, reaction: Reaction, at: f64) {
            self.run(|f| f.member_reacts(&name, self::reaction(reaction), at));
        }

        /// `name` says `message` on the room's retired key, as just after a rekey.
        pub fn member_says_on_retired_key(&self, name: String, message: String) {
            self.run(|f| f.member_says_on_retired_key(&name, &message));
        }

        /// Someone joins by the room's old invite, on its retired key.
        pub fn newcomer_on_retired_key(&self, name: String) {
            self.run(|f| f.newcomer_on_retired_key(&name));
        }

        pub fn member_leaves(&self, name: String) {
            self.run(|f| f.member_leaves(&name));
        }

        pub fn member_new_invite(&self, name: String) {
            self.run(|f| f.member_new_invite(&name));
        }

        /// `name` moves the room, ticking `take` (names, or "you" for the device). The mover
        /// leaves first.
        pub fn member_moves(&self, name: String, take: Vec<String>) -> String {
            let take: Vec<&str> = take.iter().map(String::as_str).collect();
            self.run(|f| f.member_moves(&name, &take))
        }

        pub fn member_answers_move(&self, name: String, go: bool) {
            self.run(|f| f.member_answers_move(&name, go));
        }

        pub fn member_reaches_up_next(&self, name: String) {
            self.run(|f| f.member_reaches_up_next(&name));
        }

        pub fn member_counts_up_next(&self, name: String) {
            self.run(|f| f.member_counts_up_next(&name));
        }

        pub fn member_cancels_up_next(&self, name: String) {
            self.run(|f| f.member_cancels_up_next(&name));
        }

        /// Links opened from now on say their relays as a real pool does: none up first.
        pub fn relays_open_like_a_pool(&self) {
            self.run(|f| f.relays_open_like_a_pool());
        }

        /// Links opened from now on refresh as a real pool does: every relay down at once, then
        /// up again 400 ms on.
        pub fn relays_refresh_like_a_pool(&self) {
            self.run(|f| f.relays_refresh_like_a_pool());
        }

        /// How many times a device refreshed the room's relays.
        pub fn refreshes(&self) -> u32 {
            self.run(|f| f.refreshes())
        }

        /// Every relay of every room on the fake's network stops answering, or answers again: a
        /// room this device started is on a bus of its own.
        pub fn relays_down_everywhere(&self, down: bool) {
            self.run(|f| f.relays_down_everywhere(down));
        }

        /// Relay `index` (0 to 2) stops answering, or answers again.
        pub fn relay_down(&self, index: u32, down: bool) {
            self.run(|f| f.relay_down(index as usize, down));
        }

        /// Relay `index` refuses this device's events with `reason` (`rate-limited:`, `blocked:`).
        /// None of this room's relays answers a link opened from now on (a look or a join):
        /// "Couldn't reach this room's relays". The device already in it stays connected.
        pub fn unreachable(&self, dead: bool) {
            self.fake.unreachable(dead);
        }

        pub fn relay_refuses(&self, index: u32, reason: String) {
            self.run(|f| f.relay_refuses(index as usize, &reason));
        }

        /// The members' playhead writes don't reach the device while `on` (a seat in the
        /// background).
        pub fn writes_unheard(&self, on: bool) {
            self.run(|f| f.writes_unheard(on));
        }

        /// The members' playhead writes reach the device `ms` after they were written.
        pub fn writes_late(&self, ms: i64) {
            self.run(|f| f.writes_late(ms));
        }

        /// `name` pauses and plays again at once: the device hears both together.
        pub fn member_pauses_and_plays(&self, name: String) {
            self.run(|f| f.member_pauses_and_plays(&name));
        }

        /// The members' sync answers reach the device `ms` after they were written.
        pub fn answers_late(&self, ms: i64) {
            self.run(|f| f.answers_late(ms));
        }

        /// The members' sync answers don't reach the device while `on`.
        pub fn answers_unheard(&self, on: bool) {
            self.run(|f| f.answers_unheard(on));
        }

        /// This device's Status bodies reach the members `ms` after it sent them (0: at once).
        pub fn statuses_late(&self, ms: u64) {
            self.run(|f| f.statuses_late(ms));
        }

        /// A device coming from now on hears, replayed, `name`'s answer to someone else's
        /// sync request, written `secs` before it came, its playhead `behind` seconds back.
        pub fn replay_stale_answer(&self, name: String, secs: f64, behind: f64) {
            self.run(|f| f.replay_stale_answer(&name, secs, behind));
        }

        /// `name` answers someone else's sync request from an old view, `behind` seconds back
        /// and paused, its wait not over.
        pub fn member_answers_from_old_view(&self, name: String, behind: f64) {
            self.run(|f| f.member_answers_from_old_view(&name, behind));
        }

        /// How many sync requests the device has sent.
        /// The device that comes next looked into the room by link just before (session F74).
        pub fn replay_a_look_before_join(&self, name: String) {
            self.run(|f| f.replay_a_look_before_join(&name));
        }

        /// How many times a device answered the look replayed to it.
        pub fn look_answered(&self) -> u32 {
            self.run(|f| f.look_answered() as u32)
        }

        /// How many sync answers the devices have sent, to anyone.
        pub fn device_answers(&self) -> u32 {
            self.run(|f| f.device_answers() as u32)
        }

        pub fn sync_asks(&self) -> u32 {
            self.run(|f| f.sync_asks() as u32)
        }

        /// Where `name`'s room is now, by its own view.
        pub fn member_room_position(&self, name: String) -> Option<f64> {
            self.run(|f| f.member_room_position(&name))
        }

        /// Whether `name`'s room plays, by the last write it heard.
        pub fn member_room_playing(&self, name: String) -> Option<bool> {
            self.run(|f| f.member_room_playing(&name))
        }

        /// The device goes offline, or comes back and hears what was said meanwhile, newest
        /// first (see [`FakeRoom::devices_offline`]).
        pub fn device_offline(&self, offline: bool) {
            self.run(|f| f.devices_offline(offline));
        }

        /// `name` asks the room where it is; another member answers.
        pub fn member_asks_sync(&self, name: String) {
            self.run(|f| f.member_asks_sync(&name));
        }

        /// How many answers the devices gave `name`'s own sync requests.
        pub fn member_was_answered(&self, name: String) -> u32 {
            self.run(|f| f.member_was_answered(&name) as u32)
        }

        /// The device's member id in the room, once it said Hello.
        pub fn device_member_id(&self) -> Option<String> {
            self.run(FakeRoom::you)
        }

        /// Whether `name`'s room reads member `member_id` as Left.
        pub fn member_sees_left(&self, name: String, member_id: String) -> bool {
            self.run(|f| f.member_sees(&name, &member_id)) == Some(kaeri_room::Word::Left)
        }

        /// The name `name` knows member `member_id` by, `None` when it doesn't know them.
        pub fn member_sees_name(&self, name: String, member_id: String) -> Option<String> {
            self.run(|f| f.member_sees_name(&name, &member_id))
        }

        /// The members' clocks run `ms` from the device's.
        pub fn members_clock(&self, ms: i64) {
            self.run(|f| f.members_clock(ms));
        }

        /// `name` reads Reconnecting here at once, but keeps talking.
        pub fn member_seems_gone(&self, name: String) {
            self.run(|f| f.member_seems_gone(&name));
        }

        /// The members stop hearing this device; their waits drop it at the next tick.
        pub fn device_seems_gone(&self) {
            self.run(FakeRoom::device_seems_gone);
        }

        /// The invite was replaced a moment before the device joins by it: it hears the
        /// rekeyer's Hello and then the rekey that leaves it out.
        pub fn invite_replaced_just_now(&self, on: bool) {
            self.run(|f| f.invite_replaced_just_now(on));
        }

        /// A device coming from now on hears the room's last seconds replayed as on the R2
        /// joins (session F81): see `FakeRoom::replay_join_backlog`.
        pub fn replay_join_backlog(
            &self,
            hello: String,
            hello_secs: f64,
            answerer: String,
            answer_secs: f64,
        ) {
            self.run(|f| f.replay_join_backlog(&hello, hello_secs, &answerer, answer_secs));
        }

        /// A device coming from now on hears, in its join backlog, a newcomer's sync request
        /// written `secs` before it came (session F88).
        pub fn replay_join_ask(&self, secs: f64) {
            self.run(|f| f.replay_join_ask(secs));
        }

        /// A newcomer the room hasn't heard yet asks where it is, now.
        pub fn stranger_asks(&self) {
            self.run(FakeRoom::stranger_asks);
        }

        /// How many newcomers' requests a device answered.
        pub fn stranger_answers(&self) -> u32 {
            self.run(|f| f.stranger_answers() as u32)
        }

        /// How many sync answers the devices have sent in the room `link` invites to (one a
        /// device started, too).
        pub fn device_answers_on(&self, link: String) -> u32 {
            let Ok(Some(share)) = RoomShare::parse(&link) else { return 0 };
            FakeRoom::device_answers_in(share.secret) as u32
        }

        /// The relays replay a Hello `name` wrote `secs` ago, before the device came.
        pub fn replay_old_hello(&self, name: String, secs: f64) {
            self.run(|f| f.replay_old_hello(&name, secs));
        }

        /// The invite devices come by was replaced by a new one: no one answers a joiner by
        /// it, and it hears the rekey that replaced it.
        pub fn invite_replaced(&self, replaced: bool) {
            self.run(|f| f.invite_replaced(replaced));
        }

        /// Whether the device's last Hello said it was ready for the room's wait (`None`: no
        /// Hello yet).
        pub fn last_hello_ready(&self) -> Option<bool> {
            self.run(|f| f.last_hello().map(|st| st.rdy.is_some()))
        }

        /// The room takes chat and sends it to no one: a send is never echoed.
        /// This device's own chat and reactions come back to it `seconds` late (0: at once):
        /// past 5 s its line reads "Couldn't send", then shows when the echo comes (F59).
        pub fn own_echoes_late(&self, seconds: f64) {
            self.run(|f| f.own_echoes_late((seconds.max(0.0) * 1000.0) as u64));
        }

        /// While the device is offline its playhead writes are lost (`true`): no member hears
        /// them and no relay echoes them (session F77).
        pub fn offline_writes_lost(&self, lost: bool) {
            self.run(|f| f.offline_writes_lost(lost));
        }

        /// While the device is offline its playhead writes wait, as the pool keeps them, and go
        /// out `after_ms` after it is back (`Some`): `None`, heard at once (F77b).
        pub fn offline_writes_kept(&self, after_ms: Option<u64>) {
            self.run(|f| f.offline_writes_kept(after_ms));
        }

        pub fn swallow_chat(&self, swallow: bool) {
            self.run(|f| f.swallow_chat(swallow));
        }

        /// Stage one of the board's frames, joining the device to the room as Ada. Blocks for
        /// up to a few seconds: call it off the main thread. `false` when the device never got
        /// into the room.
        pub fn stage(&self, scene: FfiRoomScene) -> bool {
            use FfiRoomScene as S;
            let six = matches!(scene, S::BufferingSix | S::Six);
            let full = scene == S::InvitedFull;
            let mut names = vec!["Mika", "Ren"];
            if six {
                names.extend(["Sora", "Kenji", "Noa"]);
            }
            if full {
                names = vec![
                    "Mika", "Ren", "Sora", "Kenji", "Noa", "Yui", "Taro", "Hana", "Kai", "Rio",
                ];
            }
            if matches!(scene, S::MovedAway) {
                names.push("Taro");
            }
            for name in &names {
                self.run(|f| f.add_member(name));
            }
            let before_play = matches!(
                scene,
                S::BeforePlay | S::BeforePlayWait | S::BeforePlayCap | S::Starting
            );
            if before_play {
                self.run(|f| f.member_starts("Mika", ep(EPISODE), Some(ep(NEXT)), false));
            } else {
                // A room that has been watching a while: no count before play, so a pause, a
                // seek or a stall reads as one, not as "Starting when Ren is ready".
                let at = super::scene::at(0.2);
                // Your own No source: the room watches an episode that hasn't aired, so the
                // app's own play of it fails as a real one would. Choosing is held over whatever
                // the player does, so its room watches the board's episode, which plays.
                let (room_ep, next) = if matches!(scene, S::YouNoSource) {
                    (Ep(UNAIRED.0, UNAIRED.1.to_owned()), None)
                } else {
                    (ep(EPISODE), Some(ep(NEXT)))
                };
                self.run(|f| f.member_started("Mika", room_ep, next, at));
            }
            if matches!(scene, S::BeforePlay | S::BeforePlayWait | S::BeforePlayCap) {
                let secs = match scene {
                    S::BeforePlay => 4.0,
                    S::BeforePlayWait => 6.0,
                    _ => 20.0,
                };
                self.run(|f| f.member_loads("Ren", secs));
            }
            if scene == S::Unreachable {
                self.run(|f| f.unreachable(true));
                self.join();
                return true;
            }
            if matches!(scene, S::Invited | S::InvitedFull) {
                self.engine.send(Command::Room(RoomCommand::PeekInvite {
                    invite: self.invite("Mika".into()),
                }));
                return true;
            }
            self.join();
            if !self.wait_joined(8) {
                return false;
            }
            // Ada's player is ready (the app's own player takes over when it opens).
            let ready = |f: &FakeRoom| f.pose_you(StateCode::Watching, 0.0, None, None, false);
            self.run(ready);
            self.pause(200);
            match scene {
                S::BeforePlay => {}
                S::BeforePlayWait | S::BeforePlayCap => self.run(|f| f.member_plays("Mika")),
                S::Starting => self.run(|f| f.member_plays("Mika")),
                S::Invited | S::InvitedFull | S::Unreachable => {}
                S::Watching => {}
                S::Paused => self.run(|f| f.member_pauses("Mika")),
                S::PausedMoved => {
                    self.run(|f| f.member_pauses("Mika"));
                    self.pause(200);
                    self.run(|f| f.member_seeks("Ren", super::scene::SEEK_TO));
                }
                // Ren last heard 16 s ago, then the seek's wait: past the 15 s a waited device
                // goes unheard, so the wait reads Reconnecting at once.
                S::WaitReconnecting => {
                    self.run(|f| f.member_quiet_for("Ren", 16.0));
                    self.pause(200);
                    self.run(|f| f.member_seeks("Mika", super::scene::SEEK_TO));
                }
                // The loader isn't ready when the seek lands: a wait is decided at its write,
                // and a room that played past it waits for no one's later status.
                S::WaitLoading | S::WaitCap | S::CarriedOn => {
                    let secs = match scene {
                        S::WaitLoading => 6.0,
                        S::WaitCap => 20.0,
                        _ => 24.0,
                    };
                    self.run(|f| f.member_loads("Ren", secs));
                    self.pause(200);
                    self.run(|f| f.member_seeks("Mika", super::scene::SEEK_TO));
                    if scene == S::CarriedOn {
                        self.pause(200);
                        self.run(|f| f.member_carries_on("Mika"));
                    }
                }
                S::YouLoading => {
                    self.run(|f| f.hold_you(StateCode::Loading, 6.0, None, None));
                    self.pause(200);
                    self.run(|f| f.member_seeks("Mika", super::scene::SEEK_TO));
                }
                S::Buffering | S::BufferingSix => self.run(|f| f.member_stalls("Ren", 3.0)),
                S::Choosing => self.run(|f| f.member_chooses_source("Ren")),
                S::NoSource => self.run(|f| f.member_has_no_source("Ren")),
                S::PlayerClosed => self.run(|f| f.member_closes_player("Ren")),
                S::Reconnecting => self.run(|f| f.member_drops("Ren")),
                S::Behind => self.run(|f| f.member_behind("Ren", 4.0)),
                S::OtherEpisode => self.run(|f| f.member_on_episode("Ren", ep("8"))),
                S::Left => self.run(|f| f.member_leaves("Ren")),
                // Your own states are held: the app's player opening never overwrites them.
                S::YouChoosing => {
                    self.run(|f| f.hold_you(StateCode::Choosing, 0.0, None, None))
                }
                S::YouNoSource => {
                    self.run(|f| f.hold_you(StateCode::NoSource, 0.0, None, None))
                }
                S::YouBehind => {
                    self.run(|f| f.hold_you(StateCode::Behind, 4.0, None, Some(4.0)))
                }
                S::YouReconnecting => self.run(|f| {
                    for i in 0..3 {
                        f.relay_down(i, true);
                    }
                }),
                S::Six => self.run(|f| f.member_has_no_source("Sora")),
                S::RelayTrouble => self.run(|f| f.relay_down(1, true)),
                S::UpNext => self.run(|f| {
                    for name in ["Mika", "Ren"] {
                        f.member_reaches_up_next(name);
                    }
                    f.pose_you(StateCode::Watching, 0.0, None, None, true);
                    f.member_counts_up_next("Mika");
                }),
                S::UpNextWaiting => self.run(|f| {
                    f.member_reaches_up_next("Mika");
                    f.pose_you(StateCode::Watching, 0.0, None, None, true);
                }),
                S::SkippedOpening => {
                    self.run(|f| f.member_skips_opening("Mika", super::scene::OPENING_ENDS));
                }
                S::Chat => self.run(|f| {
                    f.member_says("Mika", "ok starting");
                    f.member_reacts("Sora", wire::Reaction::Clap, super::scene::at(0.15));
                    f.member_says("Ren", "the handoff in the rain, I knew it");
                    f.member_reacts("Ren", wire::Reaction::Gasp, super::scene::at(0.4));
                    f.member_says("Mika", "this part again");
                    f.member_reacts("Ren", wire::Reaction::Laugh, super::scene::at(0.65));
                }),
                S::MoveOffer => {
                    self.run(|f| f.member_moves("Mika", &[YOU, "Ren"]));
                }
                S::MovedAway => {
                    self.run(|f| f.member_moves("Mika", &["Ren"]));
                    self.pause(200);
                    self.run(|f| f.member_answers_move("Ren", true));
                }
            }
            true
        }

        /// Settle the members' rooms on the clock.
        pub fn tick(&self) {
            self.run(FakeRoom::tick);
        }
    }
}
