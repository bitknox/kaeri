//! The room as the bindings drive it: an invite read, and the board's scenes staged on the fake
//! room, each reaching the state its frame draws, with no network.
#![cfg(all(feature = "testing", feature = "room"))]

use std::{
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

use kaeri_ffi::{
    FfiDirs, FfiEngine, FfiHost, FfiPlatform, FfiRoomScene, FfiStart, parse_room_target,
};
use kaeri_model::{
    command::{Command, PlayerCommand},
    event::Event,
    group::SyncCommand,
    hosted::{MpvValue, PlayerChoice, PlayerOp, PlayerReport},
    room::{
        MemberState, OldInvite, RoomCommand, RoomConnection, RoomEpisode, RoomLeftWhy,
        RoomMember, RoomMessageKind, RoomNameView, RoomShare, RoomStartKind, RoomView,
        WaitReason,
    },
};

const PATIENCE: Duration = Duration::from_secs(30);

struct Quiet;

impl FfiHost for Quiet {
    fn open_url(&self, _url: String) -> bool {
        false
    }
    fn notify(&self, _title: String, _body: String) {}
    fn secret_get(&self, _id: String) -> Option<String> {
        None
    }
    fn secret_set(&self, _id: String, _value: String) -> bool {
        false
    }
    fn secret_delete(&self, _id: String) -> bool {
        true
    }
}

fn engine(root: &tempfile::TempDir) -> Arc<FfiEngine> {
    let dir = |name: &str| root.path().join(name).display().to_string();
    let dirs = FfiDirs { config: dir("config"), data: dir("data"), cache: dir("cache") };
    FfiEngine::start_testing(dirs, Arc::new(Quiet), FfiStart::default())
        .expect("the engine starts")
}

/// The room's view and members once `until` holds on them.
fn until(
    engine: &Arc<FfiEngine>,
    until: impl Fn(&RoomView, &[RoomMember], &[Event]) -> bool + Send + 'static,
) -> (RoomView, Vec<RoomMember>, Vec<Event>) {
    until_from(engine, (None, Vec::new()), until)
}

/// [`until`], starting from the view and members an earlier wait saw: a state that doesn't
/// change sends no new event.
fn until_from(
    engine: &Arc<FfiEngine>,
    (view, members): (Option<RoomView>, Vec<RoomMember>),
    until: impl Fn(&RoomView, &[RoomMember], &[Event]) -> bool + Send + 'static,
) -> (RoomView, Vec<RoomMember>, Vec<Event>) {
    let engine = Arc::clone(engine);
    let (tx, rx) = mpsc::channel();
    let seen = Arc::new(std::sync::Mutex::new(Seen::default()));
    let seen_here = Arc::clone(&seen);
    thread::spawn(move || {
        let (mut view, mut members, mut read) = (view, members, Vec::new());
        loop {
            let batch = futures::executor::block_on(engine.next_events());
            if batch.is_empty() {
                let _ = tx.send(None);
                return;
            }
            for event in batch {
                match &event {
                    Event::RoomJoined(v) | Event::RoomState(v) => view = Some(v.clone()),
                    Event::RoomMembers(m) => members.clone_from(m),
                    _ => {}
                }
                seen_here.lock().unwrap().saw(&event);
                read.push(event);
            }
            if let Some(v) = &view
                && until(v, &members, &read)
            {
                let _ = tx.send(Some((v.clone(), members, read)));
                return;
            }
        }
    });
    match rx.recv_timeout(PATIENCE) {
        Ok(got) => got.expect("the engine went on"),
        Err(_) => panic!("the state in time: {}", seen.lock().unwrap()),
    }
}

/// What a wait read, for its timeout to say: the last view and the latest events.
#[derive(Default)]
struct Seen {
    view: Option<String>,
    last: std::collections::VecDeque<String>,
}

impl Seen {
    fn saw(&mut self, event: &Event) {
        if let Event::RoomJoined(v) | Event::RoomState(v) = event {
            self.view = Some(format!(
                "playing={} before_play={} connection={:?} episode={:?} waiting={:?} up_next={:?}",
                v.playing,
                v.before_play,
                v.connection,
                v.room_episode.as_ref().map(|e| &e.episode),
                v.waiting.iter().map(|w| &w.name).collect::<Vec<_>>(),
                v.up_next.as_ref().map(|u| (&u.waiting_for, u.ends_at_ms.is_some())),
            ));
        }
        let mut line = format!("{event:?}");
        line.truncate(300);
        self.last.push_back(line);
        if self.last.len() > 12 {
            self.last.pop_front();
        }
    }
}

impl std::fmt::Display for Seen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "timed out; last view: {:?}", self.view)?;
        for line in &self.last {
            writeln!(f, "  {line}")?;
        }
        Ok(())
    }
}

fn state(members: &[RoomMember], name: &str) -> Option<MemberState> {
    members.iter().find(|m| m.name == name).map(|m| m.state)
}

fn staged(scene: FfiRoomScene) -> (tempfile::TempDir, Arc<FfiEngine>) {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(scene), "{scene:?} staged");
    // The fake goes with the test; its rooms stay registered for the engine.
    std::mem::forget(room);
    (root, engine)
}

#[test]
fn old_invites_and_codes_say_what_they_are() {
    let old = parse_room_target(
        "https://kaeri.app/party#v=2&s=a.example:8999&r=kite-7qm4-xr9d".into(),
    );
    assert_eq!(old.unwrap().old, Some(OldInvite::SyncplayLink));
    assert_eq!(parse_room_target("kite 7qm4 xr9d".into()).unwrap().old, Some(OldInvite::Code));
    assert_eq!(parse_room_target("hello".into()), None);
}

#[test]
fn before_play_everyone_reads_ready_and_ren_loads() {
    let (_root, engine) = staged(FfiRoomScene::BeforePlay);
    let (view, members, _) = until(&engine, |v, m, _| {
        v.before_play
            && state(m, "Ren") == Some(MemberState::Loading)
            && state(m, "Ada") == Some(MemberState::Ready)
    });
    assert!(!view.playing);
    assert_eq!(state(&members, "Mika"), Some(MemberState::Ready));
    assert!(members[0].you, "the device first");
    engine.shutdown();
}

#[test]
fn starting_counts_three_once_everyone_is_ready() {
    let (_root, engine) = staged(FfiRoomScene::Starting);
    let (view, _, _) = until(&engine, |v, _, _| v.starts_at_ms.is_some() || v.playing);
    assert!(view.starts_at_ms.is_some() || view.playing);
    until(&engine, |v, _, _| v.playing && !v.before_play);
    engine.shutdown();
}

#[test]
fn the_room_waits_for_ren_and_carry_on_comes_at_twenty_seconds() {
    let (_root, engine) = staged(FfiRoomScene::WaitCap);
    // The members list comes in its own event: wait for both to say Ren is waited for. Mika's
    // seek and her own word of being ready there are two events: a view between them (under
    // load) waits for her too, so wait for the room settled on Ren alone.
    let (view, members, _) = until(&engine, |v, m, _| {
        v.can_carry_on && v.waiting.len() == 1 && m.iter().any(|m| m.name == "Ren" && m.waited)
    });
    assert!(!view.playing);
    assert_eq!(view.waiting.len(), 1, "{:?}", view.waiting);
    assert_eq!(view.waiting[0].name, "Ren");
    assert!(members.iter().find(|m| m.name == "Ren").unwrap().waited);
    engine.send(Command::Room(RoomCommand::CarryOn));
    let (view, _, read) = until(&engine, |v, _, _| v.playing && v.carried_on.is_some());
    assert_eq!(view.carried_on.unwrap().past, ["Ren"]);
    assert!(read.iter().any(|e| matches!(e, Event::RoomMessage(m) if matches!(m.kind, RoomMessageKind::CarriedOn { .. }))));
    engine.shutdown();
}

#[test]
fn carried_on_shows_who_is_still_coming() {
    let (_root, engine) = staged(FfiRoomScene::CarriedOn);
    let (view, _, _) = until(&engine, |v, _, _| v.carried_on.is_some());
    assert!(view.playing);
    assert_eq!(view.carried_on.unwrap().by, "Mika");
    engine.shutdown();
}

#[test]
fn every_reason_on_ren_s_row() {
    for (scene, word) in [
        (FfiRoomScene::Choosing, MemberState::Choosing),
        (FfiRoomScene::NoSource, MemberState::NoSource),
        (FfiRoomScene::PlayerClosed, MemberState::PlayerClosed),
        (FfiRoomScene::Reconnecting, MemberState::Reconnecting),
        (FfiRoomScene::Behind, MemberState::Behind),
        (FfiRoomScene::OtherEpisode, MemberState::OtherEpisode),
        (FfiRoomScene::Left, MemberState::Left),
        (FfiRoomScene::BufferingSix, MemberState::Buffering),
    ] {
        let (_root, engine) = staged(scene);
        let (view, _, _) = until(&engine, move |v, m, _| {
            state(m, "Ren") == Some(word) && v.waiting.is_empty() && v.playing
        });
        assert!(view.playing, "{scene:?}: none of these pauses the room");
        engine.shutdown();
    }
}

#[test]
fn a_stall_in_a_small_room_waits() {
    let (_root, engine) = staged(FfiRoomScene::Buffering);
    let (view, _, _) = until(&engine, |v, m, _| {
        state(m, "Ren") == Some(MemberState::Buffering) && !v.waiting.is_empty()
    });
    assert!(!view.playing);
    engine.shutdown();
}

#[test]
fn your_own_states() {
    let (_root, engine) = staged(FfiRoomScene::YouLoading);
    let (view, _, _) = until(&engine, |v, _, _| v.can_dont_wait);
    assert!(view.waiting.iter().any(|w| w.you));
    engine.shutdown();
    let (_root, engine) = staged(FfiRoomScene::YouReconnecting);
    until(&engine, |v, _, _| matches!(v.connection, RoomConnection::Reconnecting { .. }));
    engine.shutdown();
    let (_root, engine) = staged(FfiRoomScene::RelayTrouble);
    until(&engine, |v, _, _| v.relays.iter().filter(|r| r.healthy).count() == 2);
    engine.shutdown();
}

#[test]
fn up_next_counts_for_everyone() {
    let (_root, engine) = staged(FfiRoomScene::UpNext);
    let (view, _, _) =
        until(&engine, |v, _, _| v.up_next.as_ref().is_some_and(|u| u.ends_at_ms.is_some()));
    assert_eq!(view.up_next.unwrap().episode.episode, "10");
    engine.shutdown();
    let (_root, engine) = staged(FfiRoomScene::UpNextWaiting);
    let (view, _, _) =
        until(&engine, |v, _, _| v.up_next.as_ref().is_some_and(|u| !u.waiting_for.is_empty()));
    assert_eq!(view.up_next.unwrap().waiting_for, ["Ren"]);
    engine.shutdown();
}

#[test]
fn move_to_a_new_room_offers_and_the_old_room_says_who_went() {
    let (_root, engine) = staged(FfiRoomScene::MoveOffer);
    let (_, _, read) =
        until(&engine, |_, _, r| r.iter().any(|e| matches!(e, Event::RoomMoveOffer(_))));
    let offer = read
        .iter()
        .find_map(|e| match e {
            Event::RoomMoveOffer(o) => Some(o.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(offer.by, "Mika");
    assert_eq!(offer.names, ["Ren"]);
    engine.send(Command::Room(RoomCommand::AnswerMove { offer: offer.id, go: true }));
    // One wait for both: the new room's RoomJoined can come in the same batch as the old
    // room's RoomLeft, and a second wait would never see it.
    let (view, _, _) = until(&engine, |v, _, r| {
        let left =
            r.iter().position(|e| matches!(e, Event::RoomLeft { why: RoomLeftWhy::Moved }));
        let joined = r.iter().rposition(|e| matches!(e, Event::RoomJoined(_)));
        matches!((left, joined), (Some(l), Some(j)) if j > l)
            && !v.looking
            && v.room_episode.is_some()
    });
    assert!(view.moved.is_none());
    engine.shutdown();

    let (_root, engine) = staged(FfiRoomScene::MovedAway);
    let (view, _, _) =
        until(&engine, |v, _, _| v.moved.as_ref().is_some_and(|m| !m.went.is_empty()));
    let moved = view.moved.unwrap();
    assert_eq!((moved.by.as_str(), moved.went.as_slice()), ("Mika", &["Ren".to_owned()][..]));
    engine.shutdown();
}

#[test]
fn an_invite_is_looked_into_before_joining() {
    let (_root, engine) = staged(FfiRoomScene::InvitedFull);
    let engine2 = Arc::clone(&engine);
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        loop {
            let batch = futures::executor::block_on(engine2.next_events());
            if let Some(g) = batch.iter().find_map(|e| match e {
                Event::RoomGlimpse(g) => Some(g.clone()),
                _ => None,
            }) {
                let _ = tx.send(g);
                return;
            }
        }
    });
    let glimpse = rx.recv_timeout(PATIENCE).unwrap();
    assert!(glimpse.full);
    assert_eq!(glimpse.members.len(), 10);
    assert_eq!(glimpse.by.as_deref(), Some("Mika"));
    engine.shutdown();
}

#[test]
fn an_invite_nobody_answers_says_so() {
    let (_root, engine) = staged(FfiRoomScene::Unreachable);
    let engine2 = Arc::clone(&engine);
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        loop {
            let batch = futures::executor::block_on(engine2.next_events());
            if batch
                .iter()
                .any(|e| matches!(e, Event::RoomLeft { why: RoomLeftWhy::Unreachable }))
            {
                let _ = tx.send(());
                return;
            }
        }
    });
    rx.recv_timeout(PATIENCE).unwrap();
    engine.shutdown();
}

/// The scenes of a room past its start: each must be past "Starting when Ren is ready", in the
/// state the board draws.
fn after_play(
    scene: FfiRoomScene,
    drawn: impl Fn(&RoomView, &[RoomMember]) -> bool + Send + 'static,
) {
    let (_root, engine) = staged(scene);
    let (view, members, _) = until(&engine, move |v, m, _| !v.before_play && drawn(v, m));
    assert!(!view.before_play, "{scene:?}: {view:?} {members:?}");
    engine.shutdown();
}

#[test]
fn a_paused_room_was_watching_before_mika_paused_it() {
    after_play(FfiRoomScene::Paused, |v, _| {
        !v.playing && v.paused_by.as_deref() == Some("Mika")
    });
}

#[test]
fn a_wait_after_a_seek_is_a_wait_not_the_start() {
    for scene in [FfiRoomScene::WaitLoading, FfiRoomScene::WaitCap] {
        after_play(scene, |v, _| !v.playing && v.waiting.iter().any(|w| w.name == "Ren"));
    }
    after_play(FfiRoomScene::CarriedOn, |v, _| v.playing && v.carried_on.is_some());
    after_play(FfiRoomScene::YouLoading, |v, _| v.waiting.iter().any(|w| w.you));
}

#[test]
fn a_stall_and_your_own_behind_happen_in_a_room_already_watching() {
    after_play(FfiRoomScene::Buffering, |v, m| {
        !v.playing && state(m, "Ren") == Some(MemberState::Buffering)
    });
    after_play(FfiRoomScene::YouBehind, |_, m| state(m, "Ada") == Some(MemberState::Behind));
}

#[test]
fn you_in_a_list_of_names_is_lowercase_mid_sentence() {
    let (_root, engine) = staged(FfiRoomScene::YouLoading);
    let (_, _, read) = until(&engine, |_, _, r| {
        r.iter().any(|e| {
            matches!(e, Event::RoomMessage(m) if matches!(m.kind, RoomMessageKind::WaitingFor { .. }))
        })
    });
    let line = read
        .iter()
        .find_map(|e| match e {
            Event::RoomMessage(m) if matches!(m.kind, RoomMessageKind::WaitingFor { .. }) => {
                Some(m.text.clone())
            }
            _ => None,
        })
        .unwrap();
    assert!(line.contains("you") && !line.contains("You"), "{line}");
    engine.shutdown();
}

#[test]
fn behind_counts_the_seconds_from_a_room_well_into_the_episode() {
    let (_root, engine) = staged(FfiRoomScene::Behind);
    let (_, members, _) =
        until(&engine, |_, m, _| state(m, "Ren") == Some(MemberState::Behind));
    let ren = members.iter().find(|m| m.name == "Ren").unwrap();
    let behind = ren.behind_s.unwrap_or_default();
    assert!((3.0..=5.0).contains(&behind), "{behind}");
    engine.shutdown();
}

#[test]
fn up_next_shows_the_next_episodes_art() {
    let (_root, engine) = staged(FfiRoomScene::UpNext);
    let (view, _, _) = until(&engine, |v, _, _| {
        v.up_next.as_ref().is_some_and(|u| u.episode.cover_url.is_some())
    });
    let next = view.up_next.unwrap().episode;
    assert_eq!(next.episode, "10");
    assert!(next.banner_url.is_some(), "{next:?}");
    engine.shutdown();
}

/// What the app does on RoomStarted: play the room's episode from this device's own sources.
fn play_like_the_app(engine: &Arc<FfiEngine>, read: &[Event]) {
    let (id, episode) = read
        .iter()
        .find_map(|e| match e {
            Event::RoomStarted { id, episode, .. } => Some((*id, episode.clone())),
            _ => None,
        })
        .expect("the room started here");
    engine.send(Command::Play { id, episode, from_start: false, translation: None });
}

#[test]
fn an_episode_with_no_source_here_reads_no_source_in_the_room() {
    let (_root, engine) = staged(FfiRoomScene::YouNoSource);
    let (view, members, read) =
        until(&engine, |_, _, r| r.iter().any(|e| matches!(e, Event::RoomStarted { .. })));
    play_like_the_app(&engine, &read);
    let (_, members, read) = until_from(&engine, (Some(view), members), |_, m, r| {
        state(m, "Ada") == Some(MemberState::NoSource)
            && r.iter().any(|e| matches!(e, Event::RoomNoSource { .. }))
    });
    assert_eq!(state(&members, "Ada"), Some(MemberState::NoSource));
    assert!(
        !read.iter().any(|e| matches!(e, Event::Toast(_))),
        "the dialog says it, not a toast"
    );
    engine.shutdown();

    // With the picker open for it (Android's you-choosing), the play leaves you Choosing and
    // says no "No source" over the picker. Its episode is one the fixtures have aired, so the
    // player above the picker plays rather than reading "Couldn't play episode 9".
    let (_root, engine) = staged(FfiRoomScene::YouChoosing);
    let (view, members, read) =
        until(&engine, |_, _, r| r.iter().any(|e| matches!(e, Event::RoomStarted { .. })));
    let started = read.iter().find_map(|e| match e {
        Event::RoomStarted { id, episode, .. } => Some((id.get(), episode.clone())),
        _ => None,
    });
    assert_eq!(started, Some((900_001, "9".to_owned())), "an aired episode");
    play_like_the_app(&engine, &read);
    thread::sleep(Duration::from_millis(3_000));
    engine.send(Command::Room(RoomCommand::Say { text: "hi".into() }));
    let (_, members, read) = until_from(&engine, (Some(view), members), |_, m, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_))) && state(m, "Ada").is_some()
    });
    assert_eq!(state(&members, "Ada"), Some(MemberState::Choosing));
    assert!(!read.iter().any(|e| matches!(e, Event::RoomNoSource { .. })), "{read:?}");
    engine.shutdown();
}

#[test]
fn closing_the_empty_player_or_the_picker_leaves_you_no_source_not_player_closed() {
    let (_root, engine) = staged(FfiRoomScene::YouNoSource);
    let (view, members, _) =
        until(&engine, |_, m, _| state(m, "Ada") == Some(MemberState::NoSource));
    // The app closes the player it opened for the failed play: still No source.
    engine.send(Command::Room(RoomCommand::ClosePlayer));
    // The picker opens over it, and closes without a pick: back to No source.
    engine.send(Command::Room(RoomCommand::ChoosingSource { open: true }));
    let (view, members, _) = until_from(&engine, (Some(view), members), |_, m, _| {
        state(m, "Ada") == Some(MemberState::Choosing)
    });
    engine.send(Command::Room(RoomCommand::ClosePlayer));
    engine.send(Command::Room(RoomCommand::ChoosingSource { open: false }));
    let (_, members, read) = until_from(&engine, (Some(view), members), |_, m, _| {
        state(m, "Ada") != Some(MemberState::Choosing)
    });
    assert_eq!(state(&members, "Ada"), Some(MemberState::NoSource), "{read:?}");
    engine.shutdown();

    // Choosing stays Choosing when the player closes under the picker.
    let (_root, engine) = staged(FfiRoomScene::YouChoosing);
    let (view, members, _) =
        until(&engine, |_, m, _| state(m, "Ada") == Some(MemberState::Choosing));
    engine.send(Command::Room(RoomCommand::ClosePlayer));
    engine.send(Command::Room(RoomCommand::Say { text: "hi".into() }));
    let (_, members, _) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    assert_eq!(state(&members, "Ada"), Some(MemberState::Choosing));
    engine.shutdown();
}

#[test]
fn paused_waiting_and_before_play_scenes_open_the_player() {
    // Android's fixture played from 0:00 while the room was at 0:12: each of these scenes must
    // tell the app to open the player, and a paused or waiting room says where.
    for scene in [
        FfiRoomScene::Paused,
        FfiRoomScene::WaitLoading,
        FfiRoomScene::WaitCap,
        FfiRoomScene::BeforePlay,
        FfiRoomScene::BeforePlayWait,
    ] {
        let (_root, engine) = staged(scene);
        let (view, _, read) =
            until(&engine, |_, _, r| r.iter().any(|e| matches!(e, Event::RoomStarted { .. })));
        let at = read.iter().find_map(|e| match e {
            Event::RoomStarted { at, .. } => Some(*at),
            _ => None,
        });
        if view.before_play {
            assert!(at.is_some(), "{scene:?}: {read:?}");
        } else {
            assert!(matches!(at, Some(Some(pos)) if pos > 0.5), "{scene:?}: {at:?}");
        }
        engine.shutdown();
    }
}

#[test]
fn play_pressed_before_the_room_ever_played_is_no_resume() {
    // Windows' before-cap frame said "Mika resumed": a room that hasn't started can't resume.
    let (_root, engine) = staged(FfiRoomScene::BeforePlayCap);
    let (view, _, read) = until(&engine, |v, _, _| v.before_play && !v.waiting.is_empty());
    let resumed: Vec<_> = read
        .iter()
        .filter(|e| {
            matches!(e, Event::RoomMessage(m) if matches!(m.kind, RoomMessageKind::Resumed { .. }))
        })
        .collect();
    assert!(resumed.is_empty(), "{resumed:?} {view:?}");
    engine.shutdown();
}

#[test]
fn a_room_started_from_a_playing_player_keeps_playing_and_says_no_resume() {
    start_a_room_from_a_playing_player("9", None);
}

/// The flaky run of the test above: the room waited 300 ms for the player's seat and, on a
/// starved CPU, wrote first: a room before play, and the player paused for its start. A slow
/// device's player takes its seat late; the room waits for it.
#[test]
fn a_room_started_from_a_slow_devices_player_waits_for_it_and_keeps_it_playing() {
    start_a_room_from_a_playing_player("5", Some(1_500));
}

/// The morph: the player becomes the room. It must never be paused for the room's start, and
/// the room's start is no one's Resume. `late`: the player takes its seat that long after the
/// room opens.
fn start_a_room_from_a_playing_player(episode: &str, late: Option<u64>) {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    let id = kaeri_core::ids::AnilistId::new(900_001);
    engine.send(Command::Play {
        id,
        episode: episode.into(),
        from_start: false,
        translation: None,
    });
    let read = before_the_room(&engine, |e| loads(e).is_some());
    let playback = read.iter().find_map(loads).unwrap();
    let report = {
        let engine = Arc::clone(&engine);
        move |report| assert_eq!(engine.send(Command::PlayerReport { playback, report }), None)
    };
    let property = move |name: &str, json: String| {
        report(PlayerReport::Property { name: name.into(), json })
    };
    assert_eq!(
        engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded }),
        None
    );
    property("duration", "1440.0".into());
    property("pause", "false".into());
    let ticking = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let ticker = {
        let ticking = Arc::clone(&ticking);
        thread::spawn(move || {
            let mut pos = 30.0;
            while ticking.load(std::sync::atomic::Ordering::Relaxed) {
                property("time-pos", format!("{pos:.2}"));
                pos += 0.25;
                thread::sleep(Duration::from_millis(250));
            }
        })
    };
    thread::sleep(Duration::from_millis(600));
    if let Some(ms) = late {
        room.seat_late(episode.into(), ms);
    }
    engine.send(Command::Room(RoomCommand::Lobby {
        invite: None,
        name: Some("Ada".into()),
        pick: Some(RoomEpisode { id, episode: episode.into() }),
        anyway: false,
    }));
    let (view, members, mut read) = until(&engine, |v, _, _| v.room_episode.is_some());
    thread::sleep(Duration::from_secs(3));
    engine.send(Command::Room(RoomCommand::Say { text: "hi".into() }));
    let (view, _, later) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    read.extend(later);
    ticking.store(false, std::sync::atomic::Ordering::Relaxed);
    ticker.join().unwrap();
    assert!(view.playing, "{view:?}");
    let said: Vec<_> = read
        .iter()
        .filter(|e| {
            matches!(e, Event::RoomMessage(m) if matches!(
                m.kind,
                RoomMessageKind::Resumed { .. } | RoomMessageKind::Paused { .. }
            ))
        })
        .collect();
    assert!(said.is_empty(), "{said:?}");
    let paused = read.iter().any(|e| {
        matches!(e, Event::PlayerOps { ops, .. } if ops.iter().any(|op| matches!(
            op,
            PlayerOp::Set { property, value: MpvValue::Flag(true) } if property == "pause"
        )))
    });
    assert!(!paused, "the player was paused for the room's start");
    std::mem::forget(room);
    engine.shutdown();
}

/// Events until one holds, before any room: [`until`] waits for a room's view.
fn before_the_room(
    engine: &Arc<FfiEngine>,
    want: impl Fn(&Event) -> bool + Send + 'static,
) -> Vec<Event> {
    let engine = Arc::clone(engine);
    let (tx, rx) = mpsc::channel();
    let seen = Arc::new(std::sync::Mutex::new(Seen::default()));
    let seen_here = Arc::clone(&seen);
    thread::spawn(move || {
        let mut read = Vec::new();
        loop {
            let batch = futures::executor::block_on(engine.next_events());
            if batch.is_empty() {
                return;
            }
            for event in &batch {
                seen_here.lock().unwrap().saw(event);
            }
            let found = batch.iter().any(&want);
            read.extend(batch);
            if found {
                let _ = tx.send(read);
                return;
            }
        }
    });
    rx.recv_timeout(PATIENCE)
        .unwrap_or_else(|_| panic!("the event in time: {}", seen.lock().unwrap()))
}

fn loads(event: &Event) -> Option<kaeri_model::playback::PlaybackId> {
    match event {
        Event::PlayerOps { playback, ops }
            if ops.iter().any(|op| matches!(op, PlayerOp::Load { .. })) =>
        {
            Some(*playback)
        }
        _ => None,
    }
}

#[test]
fn a_player_reporting_the_rooms_places_late_or_stale_never_seeks() {
    // Seen on a Windows VM, where mpv's frame freezes after a resize: the player opens at the
    // room's place, reports it late and again long after, and the chat said "You jumped from
    // 0:12 to 0:12" or "from 0:35 to 0:12". Neither is a seek.
    for scene in [FfiRoomScene::WaitLoading, FfiRoomScene::Watching] {
        let (_root, engine) = staged(scene);
        let (view, members, read) = until(&engine, |_, _, r| {
            r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
        });
        let at = read
            .iter()
            .find_map(|e| match e {
                Event::RoomStarted { at, .. } => *at,
                _ => None,
            })
            .unwrap();
        play_like_the_app(&engine, &read);
        let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
            r.iter().any(|e| loads(e).is_some())
        });
        let playback = read.iter().find_map(loads).unwrap();
        let property = |name: &str, json: String| {
            let report = PlayerReport::Property { name: name.into(), json };
            assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
        };
        assert_eq!(
            engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded }),
            None
        );
        property("duration", "1440.0".into());
        let paused = !view.playing;
        property("pause", paused.to_string());
        // The file's own start, then the place it was opened at.
        property("time-pos", "0.0".into());
        thread::sleep(Duration::from_millis(300));
        property("time-pos", format!("{at:.2}"));
        // Where the room is now, a while (past the cue's window), then the frozen frame's old
        // place, then the right one again.
        let started = std::time::Instant::now();
        let room_now = |view: &RoomView| {
            let moved = if view.playing { started.elapsed().as_secs_f64() + 0.3 } else { 0.0 };
            view.position.unwrap_or(at) + moved
        };
        for _ in 0..24 {
            thread::sleep(Duration::from_millis(250));
            property("time-pos", format!("{:.2}", room_now(&view)));
        }
        property("time-pos", format!("{at:.2}"));
        thread::sleep(Duration::from_millis(300));
        property("time-pos", format!("{:.2}", room_now(&view)));
        thread::sleep(Duration::from_millis(500));
        engine.send(Command::Room(RoomCommand::Say { text: "hi".into() }));
        let (_, _, later) = until_from(&engine, (Some(view), members), |_, _, r| {
            r.iter().any(|e| matches!(e, Event::RoomChat(_)))
        });
        let seeks: Vec<_> = read
            .iter()
            .chain(&later)
            // Mika's seek is the scene's own, staged once Ren is loading.
            .filter(|e| {
                matches!(e, Event::RoomMessage(m) if matches!(&m.kind, RoomMessageKind::Seeked { by, .. } if by != "Mika"))
            })
            .collect();
        assert!(seeks.is_empty(), "{scene:?}: {seeks:?}");
        engine.shutdown();
    }
}

/// Session F42: Ada paused, then about 100 ms later seeked back to the start. The seek's place
/// fell inside the seat's 200 ms between reports, after the pause's own, and a paused player
/// says nothing more: no Playhead went out, and the others came in at the pause's place while
/// Ada sat at the start.
#[test]
fn a_seek_just_after_a_pause_moves_the_room() {
    let (_root, engine) = staged(FfiRoomScene::Watching);
    let (view, members, read) = until(&engine, |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
    });
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    let property = |name: &str, json: String| {
        let report = PlayerReport::Property { name: name.into(), json };
        assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    };
    assert_eq!(
        engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded }),
        None
    );
    property("duration", "1440.0".into());
    property("pause", "false".into());
    let started = std::time::Instant::now();
    let base = view.position.unwrap_or(0.0);
    let room_now = || base + started.elapsed().as_secs_f64();
    // Past the player's opening, so a seek is the viewer's.
    for _ in 0..16 {
        property("time-pos", format!("{:.2}", room_now()));
        thread::sleep(Duration::from_millis(250));
    }
    let paused_at = room_now();
    property("time-pos", format!("{paused_at:.2}"));
    property("pause", "true".into());
    // The viewer drags the app's timeline back to the start.
    thread::sleep(Duration::from_millis(50));
    engine.send(Command::Control {
        playback,
        command: kaeri_model::command::PlayerCommand::SeekTo(0.0),
    });
    thread::sleep(Duration::from_millis(50));
    property("seeking", "true".into());
    property("time-pos", "0.00".into());
    property("seeking", "false".into());
    // Nothing more from a paused player.
    let (view, _, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        !v.playing && v.position.is_some_and(|at| at < 1.0)
    });
    assert!(view.position.is_some_and(|at| at < 1.0), "paused at {paused_at:.2}: {view:?}");
    engine.shutdown();
}

/// Session F1: a paused room resumed from each player's own place. Ada's player had stopped
/// 1.6 s short of the room's pause (a stall), played on from there, and sat that far behind for
/// the whole run, as nothing corrects under 1.5 s. The resume moves it to the room's place first.
#[test]
fn a_paused_room_resumes_from_its_own_place_on_every_seat() {
    let (_root, engine) = staged(FfiRoomScene::Watching);
    let (view, members, read) = until(&engine, |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
    });
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    let property = |name: &str, json: String| {
        let report = PlayerReport::Property { name: name.into(), json };
        assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    };
    assert_eq!(
        engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded }),
        None
    );
    property("duration", "1440.0".into());
    property("pause", "false".into());
    let started = std::time::Instant::now();
    let base = view.position.unwrap_or(0.0);
    let room_now = || base + started.elapsed().as_secs_f64();
    for _ in 0..8 {
        property("time-pos", format!("{:.2}", room_now()));
        thread::sleep(Duration::from_millis(250));
    }
    // The room pauses twice: this player stops 1.6 s short of the room's place, then at it.
    // Its place goes before its pause, which the seat says at once with its place (a place
    // alone waits out the seat's 200 ms between reports, and a paused player says no more).
    let mut state = (Some(view), members);
    for off in [-1.6, 0.0] {
        engine.send(Command::Room(RoomCommand::Play { play: false }));
        let (view, members, _) = until_from(&engine, state, |v, _, _| !v.playing);
        let paused_at = view.position.expect("a paused room has a place");
        property("time-pos", format!("{:.2}", paused_at + off));
        property("pause", "true".into());
        // The seat's report reaching the room: one hop between the engine's tasks.
        thread::sleep(Duration::from_millis(600));
        // Play again, from this seat.
        engine.send(Command::Room(RoomCommand::Play { play: true }));
        let (view, members, read) = until_from(&engine, (Some(view), members), |v, _, r| {
            v.playing
                && r.iter().any(|e| {
                    // The resume's own unpause: the pause's Set may still be on its way here.
                    matches!(e, Event::PlayerOps { ops, .. }
                        if ops.iter().any(|op| matches!(op, PlayerOp::Set { property, value: MpvValue::Flag(false) } if property == "pause")))
                })
        });
        // The room cues its seek before its unpause, so by the unpause any seek is here.
        let seek = read.iter().find_map(|e| match e {
            Event::PlayerOps { ops, .. } => ops.iter().find_map(|op| match op {
                PlayerOp::Seek { seconds, absolute: true } => Some(*seconds),
                _ => None,
            }),
            _ => None,
        });
        if off == 0.0 {
            assert_eq!(seek, None, "a player at the room's place stays put: {read:?}");
        } else {
            let seek = seek.unwrap_or_else(|| panic!("no seek to the room's place: {read:?}"));
            assert!(
                (seek - paused_at).abs() < 0.3,
                "seeked to {seek}, the room paused at {paused_at}"
            );
            property("time-pos", format!("{seek:.2}"));
        }
        property("pause", "false".into());
        state = (Some(view), members);
    }
    engine.shutdown();
}

/// Session F1 (Johan's band): a player a second or two off the room is nudged, 5 % faster
/// behind or slower ahead, never moved. Converging is in `kaeri_room::drift`'s tests.
/// A scripted player that follows the engine's seeks: where it is, and whether a seek came once
/// it had gone off the room.
#[derive(Default)]
struct Follow {
    /// The last seek it took and when.
    at: Option<(f64, std::time::Instant)>,
    /// When it was first seated, by the open's own cue.
    seated: Option<std::time::Instant>,
    moved_when_off: bool,
    /// Events already looked at.
    read: usize,
}

impl Follow {
    /// Seated this long, it goes off the room.
    const SEATED_FOR: Duration = Duration::from_secs(3);

    fn off(&self) -> bool {
        self.seated.is_some_and(|at| at.elapsed() >= Self::SEATED_FOR)
    }

    fn seek(&mut self, to: f64) {
        self.moved_when_off |= self.off();
        self.seated.get_or_insert_with(std::time::Instant::now);
        self.at = Some((to, std::time::Instant::now()));
    }

    /// Where it plays now: from its last seek on, `off` more once it has gone off.
    fn place(&self, off: f64) -> Option<f64> {
        let (to, at) = self.at?;
        Some(to + at.elapsed().as_secs_f64() + if self.off() { off } else { 0.0 })
    }
}

#[test]
fn a_player_a_second_or_so_off_the_room_is_nudged_not_moved() {
    for (off, rate) in [(-1.5, 1.05), (1.0, 0.95)] {
        let (_root, engine) = staged(FfiRoomScene::Watching);
        let (view, members, read) = until(&engine, |_, _, r| {
            r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
        });
        play_like_the_app(&engine, &read);
        let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
            r.iter().any(|e| loads(e).is_some())
        });
        let playback = read.iter().find_map(loads).unwrap();
        let property = |name: &str, json: String| {
            let report = PlayerReport::Property { name: name.into(), json };
            assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
        };
        assert_eq!(
            engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded }),
            None
        );
        property("duration", "1440.0".into());
        property("pause", "false".into());
        // The player follows every seek the engine asks for and plays on from there, as a real
        // one does: the open's own cues seat it at the room's place. A place read before the
        // player loaded is stale by however long opening took, seconds on a loaded machine,
        // and put a player meant to be 1 s ahead inside the band (t1b's 8x load run).
        // Seated for 3 s, it goes off by `off` and plays on until the nudge comes.
        let follow = Arc::new(std::sync::Mutex::new(Follow::default()));
        let ticking = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let ticker = {
            let (engine, follow, ticking) =
                (Arc::clone(&engine), Arc::clone(&follow), Arc::clone(&ticking));
            thread::spawn(move || {
                while ticking.load(std::sync::atomic::Ordering::Relaxed) {
                    let place = follow.lock().unwrap().place(off);
                    if let Some(pos) = place {
                        let report = PlayerReport::Property {
                            name: "time-pos".into(),
                            json: format!("{pos:.2}"),
                        };
                        engine.send(Command::PlayerReport { playback, report });
                    }
                    thread::sleep(Duration::from_millis(250));
                }
            })
        };
        let heard = Arc::clone(&follow);
        let (_, _, later) = until_from(&engine, (Some(view), members), move |_, _, r| {
            let mut follow = heard.lock().unwrap();
            for e in &r[follow.read..] {
                if let Event::PlayerOps { ops, .. } = e {
                    for op in ops {
                        if let PlayerOp::Seek { seconds, .. } = op {
                            follow.seek(*seconds);
                        }
                    }
                }
            }
            follow.read = r.len();
            r.iter().any(|e| match e {
                Event::PlayerOps { ops, .. } => ops.iter().any(|op| {
                    matches!(op, PlayerOp::Set { property, value }
                        if property == "speed" && format!("{value:?}").contains(&rate.to_string()))
                }),
                _ => false,
            })
        });
        ticking.store(false, std::sync::atomic::Ordering::Relaxed);
        ticker.join().unwrap();
        let ops: Vec<&PlayerOp> = read
            .iter()
            .chain(&later)
            .filter_map(|e| match e {
                Event::PlayerOps { ops, .. } => Some(ops.iter()),
                _ => None,
            })
            .flatten()
            .collect();
        // Nudged, never moved: no seek once the player went off.
        let follow = follow.lock().unwrap();
        assert!(follow.seated.is_some(), "{off}: never seated: {ops:?}");
        assert!(!follow.moved_when_off, "{off}: moved: {ops:?}");
        engine.shutdown();
    }
}

/// Session F25b (iPad back from a 26 s freeze): the writes heard together were each cued in
/// turn (pause, play, pause, play within 170 ms), and the resume's seek went to the play's own
/// place, which the room had left 10 s before. A burst cues the player once, where it ends: the
/// room's place now.
#[test]
fn writes_heard_together_late_cue_the_player_once_at_the_rooms_place() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, read) = until(&engine, |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
    });
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    let property = |name: &str, json: String| {
        let report = PlayerReport::Property { name: name.into(), json };
        assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    };
    assert_eq!(
        engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded }),
        None
    );
    property("duration", "1440.0".into());
    property("pause", "false".into());
    let started = std::time::Instant::now();
    let base = view.position.unwrap_or(0.0);
    let room_now = || base + started.elapsed().as_secs_f64();
    for _ in 0..8 {
        property("time-pos", format!("{:.2}", room_now()));
        thread::sleep(Duration::from_millis(250));
    }
    // The opening's own cues out of the way first.
    engine.send(Command::Room(RoomCommand::Say { text: "before".into() }));
    let (view, members, _) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    // Mika paused and played again 10 s ago; this device hears both only now.
    room.writes_late(10_000);
    let played_from = room_now();
    room.member_pauses_and_plays("Mika".into());
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomMessage(m) if matches!(m.kind, RoomMessageKind::Resumed { .. })))
    });
    thread::sleep(Duration::from_millis(800));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (_, _, later) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let ops: Vec<&PlayerOp> = read
        .iter()
        .chain(&later)
        .filter_map(|e| match e {
            Event::PlayerOps { ops, .. } => Some(ops.iter()),
            _ => None,
        })
        .flatten()
        .collect();
    let pauses = ops
        .iter()
        .filter(|op| matches!(op, PlayerOp::Set { property, .. } if property == "pause"))
        .count();
    assert!(pauses <= 1, "the player was told each step in turn: {ops:?}");
    let seek = ops.iter().rev().find_map(|op| match op {
        PlayerOp::Seek { seconds, .. } => Some(*seconds),
        _ => None,
    });
    let seek = seek.unwrap_or_else(|| panic!("no seek to the room's place: {ops:?}"));
    assert!(
        seek > played_from + 8.0,
        "seeked to {seek}, the write's own place {played_from}, the room near {}",
        played_from + 10.0
    );
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F25c (t1j): relays can hand a seat's late writes over in two deliveries, not one: a
/// pause heard 100 ms before its play. Each went to the player in turn, which then paused and
/// played. Late writes heard within a moment of each other cue the player once, where they end.
#[test]
fn late_writes_heard_a_moment_apart_cue_the_player_once() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, read) = until(&engine, |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
    });
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    let property = |name: &str, json: String| {
        let report = PlayerReport::Property { name: name.into(), json };
        assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    };
    assert_eq!(
        engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded }),
        None
    );
    property("duration", "1440.0".into());
    property("pause", "false".into());
    let started = std::time::Instant::now();
    let base = view.position.unwrap_or(0.0);
    let room_now = || base + started.elapsed().as_secs_f64();
    for _ in 0..8 {
        property("time-pos", format!("{:.2}", room_now()));
        thread::sleep(Duration::from_millis(250));
    }
    engine.send(Command::Room(RoomCommand::Say { text: "before".into() }));
    let (view, members, _) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    // Mika paused and played again 10 s ago; this device hears the two 100 ms apart.
    room.writes_late(10_000);
    room.member_pauses("Mika".into());
    thread::sleep(Duration::from_millis(100));
    room.member_plays("Mika".into());
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomMessage(m) if matches!(m.kind, RoomMessageKind::Resumed { .. })))
    });
    thread::sleep(Duration::from_millis(800));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (_, _, later) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let ops: Vec<&PlayerOp> = read
        .iter()
        .chain(&later)
        .filter_map(|e| match e {
            Event::PlayerOps { ops, .. } => Some(ops.iter()),
            _ => None,
        })
        .flatten()
        .collect();
    let paused = ops.iter().any(|op| {
        matches!(op, PlayerOp::Set { property, value: MpvValue::Flag(true) } if property == "pause")
    });
    assert!(!paused, "the player was told to pause, then to play: {ops:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// A fake room watching together with this device's player in it, playing at the room's place
/// for 4 s, past its opening (a seek in its first 3 s is the player's own): the room, the view,
/// the members and the player's playback.
fn watching_with_a_player(
    engine: &Arc<FfiEngine>,
) -> (Arc<kaeri_ffi::FfiFakeRoom>, RoomView, Vec<RoomMember>, kaeri_model::playback::PlaybackId)
{
    watching_with_a_player_of(engine, Some("1440.0"))
}

/// [`watching_with_a_player`] with a file whose length the player says (`None`: never says).
fn watching_with_a_player_of(
    engine: &Arc<FfiEngine>,
    duration: Option<&str>,
) -> (Arc<kaeri_ffi::FfiFakeRoom>, RoomView, Vec<RoomMember>, kaeri_model::playback::PlaybackId)
{
    let room = Arc::clone(engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, read) = until(engine, |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
    });
    play_like_the_app(engine, &read);
    let (view, members, read) = until_from(engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    player_says(engine, playback, PlayerReport::FileLoaded);
    if let Some(duration) = duration {
        player_has(engine, playback, "duration", duration);
    }
    player_has(engine, playback, "pause", "false");
    let started = std::time::Instant::now();
    let base = view.position.unwrap_or(0.0);
    for _ in 0..16 {
        let at = base + started.elapsed().as_secs_f64();
        player_has(engine, playback, "time-pos", &format!("{at:.2}"));
        thread::sleep(Duration::from_millis(250));
    }
    (room, view, members, playback)
}

fn player_says(
    engine: &Arc<FfiEngine>,
    playback: kaeri_model::playback::PlaybackId,
    report: PlayerReport,
) {
    assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
}

fn player_has(
    engine: &Arc<FfiEngine>,
    playback: kaeri_model::playback::PlaybackId,
    name: &str,
    json: &str,
) {
    player_says(
        engine,
        playback,
        PlayerReport::Property { name: name.into(), json: json.into() },
    );
}

/// The player reaches its file's end and says so.
fn player_ends(engine: &Arc<FfiEngine>, playback: kaeri_model::playback::PlaybackId) {
    player_says(
        engine,
        playback,
        PlayerReport::Ended { reason: kaeri_model::hosted::PlayerEnd::Eof },
    );
}

/// Session F71 (R1): the iPad seeked to the file's end (25:00) in a room. Its mpv went from
/// seeking straight to end-file, so the sample that would have carried the seek never went: the
/// room played on at 5:00 with the iPad reading Watching. A seek to the end is the room's: the
/// room goes there, and Up next counts for everyone.
#[test]
fn a_seek_to_the_end_in_a_room_takes_the_room_there_and_up_next_counts_for_everyone() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let (room, view, members, playback) = watching_with_a_player(&engine);
    // The viewer drags the player's own bar to the end: seeking, then the file ends, with no
    // place said in between, as the iPad's mpv did.
    player_has(&engine, playback, "seeking", "true");
    player_ends(&engine, playback);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.position.is_some_and(|p| p >= 1430.0)
    });
    assert_ne!(state(&members, "Ada"), Some(MemberState::PlayerClosed), "{members:?}");
    // The others reach the end there too.
    room.member_reaches_up_next("Mika".into());
    room.member_reaches_up_next("Ren".into());
    let (_, _, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { episode, .. } if episode == "10"))
    });
    assert!(
        read.iter()
            .any(|e| matches!(e, Event::RoomStarted { kind: RoomStartKind::MoveOn, .. })),
        "{read:?}"
    );
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F71: someone seeks the room to the very end. A player that goes there ends at once,
/// with no frame there to say Ready by: the room's wait takes its end for Ready, and Up next
/// counts.
#[test]
fn a_room_seek_to_the_very_end_is_answered_by_a_player_that_ends_there_at_once() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let (room, view, members, playback) = watching_with_a_player(&engine);
    room.member_seeks("Mika".into(), 1440.0);
    let (view, members, _) = until_from(&engine, (Some(view), members), move |_, _, r| {
        r.iter().any(|e| match e {
            Event::PlayerOps { playback: p, ops } if *p == playback => {
                ops.iter().any(|op| matches!(op, PlayerOp::Seek { .. }))
            }
            _ => false,
        })
    });
    player_has(&engine, playback, "seeking", "true");
    player_has(&engine, playback, "time-pos", "1440.0");
    player_ends(&engine, playback);
    room.member_reaches_up_next("Mika".into());
    room.member_reaches_up_next("Ren".into());
    let (_, _, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { episode, .. } if episode == "10"))
    });
    assert!(
        read.iter()
            .any(|e| matches!(e, Event::RoomStarted { kind: RoomStartKind::MoveOn, .. })),
        "{read:?}"
    );
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F71: a player that ends while the room is far from the end has closed: the seat
/// reads Player closed, not Watching, and still gets the room's next episode.
#[test]
fn a_player_that_ends_away_from_the_room_reads_player_closed_and_still_moves_on() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let (room, view, members, playback) = watching_with_a_player(&engine);
    // The player runs off to its end by itself, nobody's seek, and ends.
    player_has(&engine, playback, "time-pos", "1439.9");
    player_ends(&engine, playback);
    let (view, members, _) = until_from(&engine, (Some(view), members), |_, m, _| {
        state(m, "Ada") == Some(MemberState::PlayerClosed)
    });
    assert!(view.position.is_some_and(|p| p < 1000.0), "the room stays where it was: {view:?}");
    assert!(view.up_next.is_none(), "{view:?}");
    room.member_moves_on("Mika".into(), "10".into());
    let _ = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { episode, .. } if episode == "10"))
    });
    std::mem::forget(room);
    engine.shutdown();
}

/// t26's review of F71: a seek with the player's own keys or bar says no `asked`, and one
/// within 1 s of a room write was taken for the player settling on that write and dropped. At
/// the file's end the seat then closed short of the room: the seek was lost and it read Player
/// closed. A seek to the end is the room's whenever it comes.
#[test]
fn a_seek_to_the_end_just_after_a_room_write_still_takes_the_room_there() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let (room, view, members, playback) = watching_with_a_player(&engine);
    room.member_pauses("Mika".into());
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| !v.playing);
    // At once, within the second a player settles in, the viewer drags the bar to the end.
    player_has(&engine, playback, "seeking", "true");
    player_ends(&engine, playback);
    let (_, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.position.is_some_and(|p| p >= 1430.0)
    });
    assert_ne!(state(&members, "Ada"), Some(MemberState::PlayerClosed), "{members:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// t26's review of F71: a player opened at the room's very end ends at once, having said only
/// the place it opened at. It ended where the room is: it waits there for Up next. (One that
/// never says a place never loaded its file, and reads Player closed: t1c on F71's follow-up.)
#[test]
fn a_player_opened_at_the_rooms_end_that_ends_at_once_waits_for_up_next() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, read) = until(&engine, |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
    });
    // The room is at its very end before this device's player opens.
    room.member_seeks("Mika".into(), 1439.0);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.position.is_some_and(|p| p >= 1430.0)
    });
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    player_says(&engine, playback, PlayerReport::FileLoaded);
    player_has(&engine, playback, "duration", "1440.0");
    // It says the place it opened at as the file loads, and ends at once.
    player_has(&engine, playback, "time-pos", "1439.50");
    player_ends(&engine, playback);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, m, _| {
        v.up_next.as_ref().is_some_and(|u| !u.waiting_for.is_empty())
            || state(m, "Ada") == Some(MemberState::PlayerClosed)
    });
    assert_ne!(state(&members, "Ada"), Some(MemberState::PlayerClosed), "{members:?}");
    assert!(view.up_next.is_some(), "{view:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// t1c's review of F71's follow-up: a file whose length the player never says ends mid-episode,
/// near the room's place. An end counts only near a known length: this one closed, and Up next
/// doesn't come mid-episode.
#[test]
fn an_end_with_no_known_length_mid_episode_reads_player_closed_not_up_next() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let (room, view, members, playback) = watching_with_a_player_of(&engine, None);
    player_ends(&engine, playback);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, m, _| {
        v.up_next.is_some() || state(m, "Ada") == Some(MemberState::PlayerClosed)
    });
    assert_eq!(state(&members, "Ada"), Some(MemberState::PlayerClosed), "{members:?}");
    assert!(view.up_next.is_none(), "{view:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// t1c's review of F71's follow-up: a player that ends before its first frame with the room
/// mid-episode (its last stream failed) didn't end where the room is: Player closed, never
/// ready for Up next.
#[test]
fn a_player_that_ends_before_a_frame_mid_episode_reads_player_closed() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, read) = until(&engine, |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
    });
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    player_says(&engine, playback, PlayerReport::FileLoaded);
    player_has(&engine, playback, "duration", "1440.0");
    player_ends(&engine, playback);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, m, _| {
        v.up_next.is_some() || state(m, "Ada") == Some(MemberState::PlayerClosed)
    });
    assert_eq!(state(&members, "Ada"), Some(MemberState::PlayerClosed), "{members:?}");
    assert!(view.up_next.is_none(), "{view:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// t1c's review of F71's follow-up: two members reach the end at once. This player ends at the
/// end, and Mika's seek to the end comes just after: the ended seat is ready for it, so the room
/// doesn't wait at the end for a player that is gone, and Up next moves everyone on.
#[test]
fn a_seat_that_ended_at_the_end_is_ready_for_anothers_seek_there() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let (room, view, members, playback) = watching_with_a_player(&engine);
    room.member_seeks("Mika".into(), 1436.0);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.position.is_some_and(|p| p >= 1436.0)
    });
    player_has(&engine, playback, "time-pos", "1436.00");
    thread::sleep(Duration::from_millis(300));
    player_has(&engine, playback, "time-pos", "1439.50");
    player_ends(&engine, playback);
    let (view, members, _) =
        until_from(&engine, (Some(view), members), |v, _, _| v.up_next.is_some());
    thread::sleep(Duration::from_millis(200));
    room.member_seeks("Mika".into(), 1440.0);
    room.member_reaches_up_next("Mika".into());
    room.member_reaches_up_next("Ren".into());
    let (_, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { episode, .. } if episode == "10"))
    });
    assert!(
        read.iter()
            .any(|e| matches!(e, Event::RoomStarted { kind: RoomStartKind::MoveOn, .. })),
        "{read:?} {members:?}"
    );
    std::mem::forget(room);
    engine.shutdown();
}

/// A fake room watching together, past its start, and the view once it plays.
fn watching_room(
    engine: &Arc<FfiEngine>,
) -> (Arc<kaeri_ffi::FfiFakeRoom>, RoomView, Vec<RoomMember>) {
    let room = Arc::clone(engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = until(engine, |v, _, _| v.playing && !v.before_play);
    (room, view, members)
}

/// The view once the room's place is `at`, paused.
fn paused_at(
    engine: &Arc<FfiEngine>,
    seen: (Option<RoomView>, Vec<RoomMember>),
    at: f64,
) -> (RoomView, Vec<RoomMember>) {
    let (view, members, _) = until_from(engine, seen, move |v, _, _| {
        !v.playing && v.position.is_some_and(|p| (p - at).abs() < 1.0)
    });
    (view, members)
}

/// Session F68 (R1 step 4): Ada paused, then Linux seeked to 15:00 while paused, and every
/// client's header fell from "Ada paused" to "Watching together", the room still paused. A seek
/// while paused keeps who paused the room; a play clears it.
#[test]
fn a_seek_while_paused_keeps_who_paused_the_room() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let (room, view, members) = watching_room(&engine);
    room.member_pauses("Mika".into());
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        !v.playing && v.paused_by.as_deref() == Some("Mika")
    });
    // Someone else seeks.
    room.member_seeks("Ren".into(), 900.0);
    let (view, members) = paused_at(&engine, (Some(view), members), 900.0);
    assert_eq!(view.paused_by.as_deref(), Some("Mika"), "after Ren's seek: {view:?}");
    assert!(!view.paused_by_you);
    // The one who paused seeks.
    room.member_seeks("Mika".into(), 950.0);
    let (view, members) = paused_at(&engine, (Some(view), members), 950.0);
    assert_eq!(view.paused_by.as_deref(), Some("Mika"), "after Mika's seek: {view:?}");
    // A play clears it.
    room.member_plays("Ren".into());
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| v.playing);
    assert_eq!(view.paused_by, None, "{view:?}");
    // Paused here, then a seek by someone else: still paused by you.
    engine.send(Command::Room(RoomCommand::Play { play: false }));
    let (view, members, _) =
        until_from(&engine, (Some(view), members), |v, _, _| !v.playing && v.paused_by_you);
    room.member_seeks("Ren".into(), 600.0);
    let (view, _) = paused_at(&engine, (Some(view), members), 600.0);
    assert!(view.paused_by_you, "after Ren's seek of your pause: {view:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// 0.6.1 E13 (R1r step 8b): Android went offline, the iPad sought, and for the 37 s Android was
/// gone its row and the heading read "Seeking · N s" / "still loading": the room's Reconnecting
/// limit (40 s) was never reached. A member the room waits for beats every 5 s; one not heard
/// for 15 s reads Reconnecting, its row and the wait's reason alike, and the room still waits.
#[test]
fn a_member_the_room_waits_for_and_cannot_hear_reads_reconnecting() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let (room, view, members) = watching_room(&engine);
    // Ren went quiet 12 s ago: under both limits.
    room.member_quiet_for("Ren".into(), 12.0);
    room.member_seeks("Mika".into(), 600.0);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, m, _| {
        v.waiting.iter().any(|w| w.name == "Ren")
            && state(m, "Ren") == Some(MemberState::Loading)
    });
    let ren = view.waiting.iter().find(|w| w.name == "Ren").unwrap();
    assert_eq!(ren.reason, WaitReason::Seeking, "{view:?}");
    // Past 15 s without a word: still waited for, and Reconnecting.
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, m, _| {
        state(m, "Ren") == Some(MemberState::Reconnecting)
            && v.waiting.iter().any(|w| w.name == "Ren" && w.reason == WaitReason::Reconnecting)
    });
    assert!(!view.playing, "{view:?}");
    // Back and ready: Watching, and the room plays.
    room.member_returns("Ren".into());
    room.member_ready("Ren".into());
    let _ = until_from(&engine, (Some(view), members), |v, m, _| {
        v.playing && state(m, "Ren") == Some(MemberState::Watching)
    });
    std::mem::forget(room);
    engine.shutdown();
}

/// 0.6.1 E12 (R1f, F109c): the iPhone froze, the room waited for it, and after Carry on its
/// row read Watching until it thawed: its last status, though it never reached the room's place.
/// A member carried past and not yet ready for that wait is still coming, named in "carried on
/// · Ren joins when ready", until its device says it caught up; one not heard for 15 s, as this
/// frozen one, reads Reconnecting there as it did in the wait (E13).
#[test]
fn a_frozen_member_carried_past_reads_loading_until_it_catches_up() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let (room, view, members) = watching_room(&engine);
    room.member_freezes("Ren".into());
    room.member_seeks("Mika".into(), 600.0);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.can_carry_on && v.waiting.iter().any(|w| w.name == "Ren")
    });
    engine.send(Command::Room(RoomCommand::CarryOn));
    let (view, members, read) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.playing && v.carried_on.is_some()
    });
    thread::sleep(Duration::from_secs(2));
    room.member_says("Mika".into(), "marker".into());
    let (view, members, later) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let rows: Vec<_> = read
        .iter()
        .chain(&later)
        .filter_map(|e| match e {
            Event::RoomMembers(m) => Some(m),
            _ => None,
        })
        .collect();
    assert!(
        rows.iter().all(|m| state(m, "Ren") != Some(MemberState::Watching)),
        "Ren read Watching while frozen: {rows:?}"
    );
    assert_eq!(state(&members, "Ren"), Some(MemberState::Reconnecting), "{members:?}");
    let carried = view.carried_on.as_ref().expect("the carry-on line");
    assert_eq!(carried.past, ["Ren"], "{carried:?}");
    // Thawed, it catches up: Watching.
    room.member_returns("Ren".into());
    room.member_ready("Ren".into());
    let _ = until_from(&engine, (Some(view), members), |_, m, _| {
        state(m, "Ren") == Some(MemberState::Watching)
    });
    std::mem::forget(room);
    engine.shutdown();
}

/// 0.6.1 E11 (R1r step 12): in ep 8's first second, Android's row read 'On episode 7' on
/// Linux: its last status named the room's last episode until its next one came, a relay hop
/// later. Right after a roll, a member still on the room's last episode is on its way: Loading,
/// counted from the roll. One still there once the grace is up reads On episode as before.
#[test]
fn a_roll_reads_the_others_loading_not_on_the_last_episode() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let (room, view, members) = watching_room(&engine);
    room.add_member("Sora".into());
    let (view, members, _) =
        until_from(&engine, (Some(view), members), |_, m, _| state(m, "Sora").is_some());
    // Sora's next status is slow to come: still on episode 9 as far as the room knows (the
    // fake's members otherwise answer a roll at once).
    room.member_freezes("Sora".into());
    room.member_moves_on("Mika".into(), "10".into());
    let rolled = std::time::Instant::now();
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { episode, .. } if episode == "10"))
    });
    // Ren's next status comes a relay hop later: Loading the new episode.
    thread::sleep(Duration::from_millis(600));
    room.member_loads("Ren".into(), 0.0);
    let (view, members, later) = until_from(&engine, (Some(view), members), |_, m, _| {
        state(m, "Ren") == Some(MemberState::Loading)
    });
    let rows: Vec<_> = read
        .iter()
        .chain(&later)
        .filter_map(|e| match e {
            Event::RoomMembers(m) => Some(m),
            _ => None,
        })
        .collect();
    for who in ["Ren", "Sora"] {
        assert!(
            rows.iter().all(|m| state(m, who) != Some(MemberState::OtherEpisode)),
            "{who} read On episode 9 in the roll's first second: {rows:?}"
        );
    }
    let sora = members.iter().find(|m| m.name == "Sora").expect("Sora's row");
    assert_eq!(sora.state, MemberState::Loading, "{sora:?}");
    // Counted from the roll, not from Sora's time on the last episode.
    let now =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()
            as i64;
    let since = now - sora.since_ms.unwrap_or_default();
    assert!(since < 3_000, "Sora's Loading counts from {since} ms ago");
    // Sora never moves: once the grace is up, the row says where Sora is.
    let (_, members, _) = until_from(&engine, (Some(view), members), |_, m, _| {
        state(m, "Sora") == Some(MemberState::OtherEpisode)
    });
    assert!(rolled.elapsed() >= Duration::from_secs(4), "{members:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// 0.6.1 E10: Ada paused, Linux moved the room to 25:00 while paused, and the heading read
/// "Ada paused · at 25:00", crediting Ada with the place. The view says who moved the place
/// while paused when that isn't who paused it; a play, or the pauser's own move, clears it.
#[test]
fn a_seek_while_paused_credits_the_place_to_whoever_moved_it() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let (room, view, members) = watching_room(&engine);
    room.member_pauses("Mika".into());
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        !v.playing && v.paused_by.as_deref() == Some("Mika")
    });
    assert_eq!(view.moved_by, None, "paused, nobody moved it: {view:?}");
    // Someone else moves the place.
    room.member_seeks("Ren".into(), 900.0);
    let (view, members) = paused_at(&engine, (Some(view), members), 900.0);
    assert_eq!(view.paused_by.as_deref(), Some("Mika"), "{view:?}");
    assert_eq!(view.moved_by.as_deref(), Some("Ren"), "after Ren's seek: {view:?}");
    assert!(!view.moved_by_you);
    // The one who paused moves it again: the place is theirs.
    room.member_seeks("Mika".into(), 950.0);
    let (view, members) = paused_at(&engine, (Some(view), members), 950.0);
    assert_eq!(view.moved_by, None, "after Mika's own seek: {view:?}");
    // You move it (Skip opening writes the place as a seek does).
    engine.send(Command::Room(RoomCommand::SkipOpening { to: 1_000.0 }));
    let (view, members) = paused_at(&engine, (Some(view), members), 1_000.0);
    assert!(view.moved_by_you, "after your skip: {view:?}");
    assert_eq!(view.moved_by, None, "you are the app's word: {view:?}");
    // A play clears it.
    room.member_plays("Ren".into());
    let (view, _, _) = until_from(&engine, (Some(view), members), |v, _, _| v.playing);
    assert_eq!((view.moved_by, view.moved_by_you), (None, false));
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F4b (R1 step 3, public relays): Ada paused at 1414.000. The others heard it 0.7 to
/// 1 s late, played on until it came, and only paused: Linux rested 0.58 s past Ada, Android
/// 0.38 s. A pause heard late lands every seat on the pauser's place, as the room's own seek:
/// no jump said, one "paused" line.
#[test]
fn a_pause_heard_late_lands_on_the_pausers_place() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, read) = until(&engine, |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
    });
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    let property = |name: &str, json: String| {
        let report = PlayerReport::Property { name: name.into(), json };
        assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    };
    assert_eq!(
        engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded }),
        None
    );
    property("duration", "1440.0".into());
    property("pause", "false".into());
    let started = std::time::Instant::now();
    let base = view.position.unwrap_or(0.0);
    let room_now = || base + started.elapsed().as_secs_f64();
    for _ in 0..16 {
        property("time-pos", format!("{:.2}", room_now()));
        thread::sleep(Duration::from_millis(250));
    }
    // The pause reaches this seat late: its player has played on 0.8 s past where Mika is.
    for _ in 0..4 {
        property("time-pos", format!("{:.2}", room_now() + 0.8));
        thread::sleep(Duration::from_millis(250));
    }
    room.member_pauses("Mika".into());
    let (view, members, read) = until_from(&engine, (Some(view), members), |v, _, r| {
        !v.playing
            && r.iter().any(|e| {
                matches!(e, Event::PlayerOps { ops, .. }
                    if ops.iter().any(|op| matches!(op, PlayerOp::Set { property, value: MpvValue::Flag(true) } if property == "pause")))
            })
    });
    let paused_at = view.position.expect("a paused room has a place");
    // The last seek told: the seat's own opening cue came before.
    let seek = read.iter().rev().find_map(|e| match e {
        Event::PlayerOps { ops, .. } => ops.iter().rev().find_map(|op| match op {
            PlayerOp::Seek { seconds, absolute: true } => Some(*seconds),
            _ => None,
        }),
        _ => None,
    });
    let seek = seek.unwrap_or_else(|| panic!("rested 0.8 s past Mika's pause: {read:?}"));
    assert!((seek - paused_at).abs() < 0.01, "sought {seek}, Mika paused at {paused_at}");
    // The player does as told: it lands there, paused.
    property("pause", "true".into());
    property("seeking", "true".into());
    property("time-pos", format!("{seek:.3}"));
    property("seeking", "false".into());
    thread::sleep(Duration::from_millis(1_500));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (_, _, later) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let said: Vec<_> = lines(&read).into_iter().chain(lines(&later)).collect();
    let paused = said.iter().filter(|k| matches!(k, RoomMessageKind::Paused { .. })).count();
    assert_eq!(paused, 1, "{said:?}");
    assert!(!said.iter().any(|k| matches!(k, RoomMessageKind::Seeked { .. })), "{said:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F108, R1r step 3: the iPad's player sat 0.12 s behind the room, under every bar, and
/// the viewer paused it there. The pause was written at the room's place, 0.27 s past where the
/// player stopped (the room played on while the press reached the engine), so the others were
/// moved there and the pauser rested 0.27 s off its own room. A pause pressed on the player is the
/// room's at the player's place: the pauser stays where the viewer stopped it, with no jump, and
/// the room rests there too.
#[test]
fn a_pause_pressed_on_the_player_rests_the_room_where_the_player_stopped() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let (room, view, members, playback) = watching_with_a_player(&engine);
    // The player plays on 0.2 s behind the room, inside the band, for a second and a half.
    let started = std::time::Instant::now();
    let base = view_position(&view).expect("the room's place");
    let mut said = base;
    for _ in 0..6 {
        said = base + started.elapsed().as_secs_f64() - 0.2;
        player_has(&engine, playback, "time-pos", &format!("{said:.3}"));
        thread::sleep(Duration::from_millis(250));
    }
    // The viewer pauses the player where it is.
    player_has(&engine, playback, "pause", "true");
    let (view, _, read) =
        until_from(&engine, (Some(view), members), |v, _, _| !v.playing && v.paused_by_you);
    let rests = view.position.expect("a paused room has a place");
    assert!(
        (rests - said).abs() <= 0.02,
        "the room rests at {rests:.3}, the player stopped at {said:.3}"
    );
    // Mika's room rests there too, once the pause reaches her.
    let patience = std::time::Instant::now() + Duration::from_secs(5);
    while room.member_room_playing("Mika".into()) != Some(false)
        && std::time::Instant::now() < patience
    {
        thread::sleep(Duration::from_millis(20));
    }
    let mika = room.member_room_position("Mika".into()).expect("Mika's room");
    assert!((mika - said).abs() <= 0.02, "Mika's room at {mika:.3}, the pauser at {said:.3}");
    // No seek to where the room had played on to, or anywhere else near the pause. The seat's
    // own cues from when its file opened, read in the same backlog, went to the room's place
    // then, more than a second before where the player stopped.
    let sought: Vec<_> = read
        .iter()
        .filter_map(|e| match e {
            Event::PlayerOps { ops, .. } => ops.iter().find_map(|op| match op {
                PlayerOp::Seek { seconds, .. } => Some(*seconds),
                _ => None,
            }),
            _ => None,
        })
        .filter(|to| *to > said - 0.5)
        .collect();
    assert!(sought.is_empty(), "the pauser was moved: {sought:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F68: a new episode while paused stays paused, and keeps who paused it.
#[test]
fn an_episode_changed_while_paused_keeps_who_paused_the_room() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let (room, view, members) = watching_room(&engine);
    room.member_pauses("Mika".into());
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        !v.playing && v.paused_by.as_deref() == Some("Mika")
    });
    let next = view.next_episode.clone().expect("the room's next episode");
    let episode = next.episode.clone();
    engine.send(Command::Room(RoomCommand::ChangeEpisode { id: next.id, episode }));
    let (view, _, _) = until_from(&engine, (Some(view), members), move |v, _, _| {
        v.room_episode.as_ref().is_some_and(|e| e.episode == next.episode)
    });
    assert!(!view.playing, "{view:?}");
    assert_eq!(view.paused_by.as_deref(), Some("Mika"), "after the new episode: {view:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F68: one who comes in after a seek while paused hears only that seek, and reads who
/// paused the room all the same.
#[test]
fn a_late_joiner_after_a_seek_while_paused_reads_who_paused_the_room() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let (room, view, members) = watching_room(&engine);
    engine.send(Command::Room(RoomCommand::Leave));
    let _ = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomLeft { .. }))
    });
    room.member_pauses("Mika".into());
    room.member_seeks("Ren".into(), 900.0);
    engine.send(Command::Room(RoomCommand::LoadRecent));
    let read = before_the_room(&engine, |e| matches!(e, Event::RoomRecent(r) if !r.is_empty()));
    let kept = read
        .iter()
        .find_map(|e| match e {
            Event::RoomRecent(rooms) => rooms.first().cloned(),
            _ => None,
        })
        .unwrap();
    engine.send(Command::Room(RoomCommand::Rejoin { room_id: kept.room_id }));
    let (view, _) = paused_at(&engine, (None, Vec::new()), 900.0);
    assert_eq!(view.paused_by.as_deref(), Some("Mika"), "the late joiner's view: {view:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F30: Linux's player jumped 2.25 s within 0.2 s of applying Ada's resume (a player
/// bug), said `seeking` for it, and the engine took it for the viewer's seek: a Playhead moved
/// the whole room. A jump that soon after a room write is the player settling: no seek written.
#[test]
fn a_jump_just_after_a_room_write_is_the_player_settling_not_a_seek() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, read) = until(&engine, |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
    });
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    let property = |name: &str, json: String| {
        let report = PlayerReport::Property { name: name.into(), json };
        assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    };
    assert_eq!(
        engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded }),
        None
    );
    property("duration", "1440.0".into());
    property("pause", "false".into());
    let started = std::time::Instant::now();
    let base = view.position.unwrap_or(0.0);
    let room_now = || base + started.elapsed().as_secs_f64();
    for _ in 0..16 {
        property("time-pos", format!("{:.2}", room_now()));
        thread::sleep(Duration::from_millis(250));
    }
    // Mika pauses; the player follows.
    room.member_pauses("Mika".into());
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| !v.playing);
    let at = view.position.unwrap();
    property("pause", "true".into());
    // Exactly where the room paused, as Linux's player was (900.000 against 900.013): the
    // resume cues no seek of its own.
    property("time-pos", format!("{at:.3}"));
    thread::sleep(Duration::from_millis(1_500));
    // Mika plays again; 200 ms on, the player says it seeked and lands 2 s on.
    room.member_plays("Mika".into());
    let (view, members, early) =
        until_from(&engine, (Some(view), members), |v, _, _| v.playing);
    // Whatever the resume cued, the player does as a real one: lands where it was told.
    let cued = early.iter().rev().find_map(|e| match e {
        Event::PlayerOps { ops, .. } => ops.iter().find_map(|op| match op {
            PlayerOp::Seek { seconds, .. } => Some(*seconds),
            _ => None,
        }),
        _ => None,
    });
    let landed = cued.unwrap_or(at);
    if cued.is_some() {
        property("seeking", "true".into());
        property("time-pos", format!("{landed:.3}"));
        property("seeking", "false".into());
    }
    property("pause", "false".into());
    property("time-pos", format!("{landed:.3}"));
    thread::sleep(Duration::from_millis(200));
    property("seeking", "true".into());
    property("time-pos", format!("{:.2}", landed + 2.25));
    property("seeking", "false".into());
    for i in 1..8 {
        thread::sleep(Duration::from_millis(250));
        property("time-pos", format!("{:.2}", landed + 2.25 + f64::from(i) * 0.25));
    }
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (_, _, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let seeks: Vec<_> = lines(&read)
        .into_iter()
        .filter(|k| matches!(k, RoomMessageKind::Seeked { .. }))
        .collect();
    assert!(seeks.is_empty(), "the player's settling was written as a seek: {seeks:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F52: Linux's player, paused at 700.08 in a room's wait, jumped 2 s 204 ms after the
/// room played again and said it seeked: "Linux jumped from 11:40 to 11:42" moved the room. The
/// room played because its wait was over, not by anyone's write, so F30's window after a write
/// never opened. A jump that soon after the room plays again is the player settling.
#[test]
fn a_jump_just_after_a_wait_ends_is_the_player_settling_not_a_seek() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, read) = until(&engine, |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
    });
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    let property = |name: &str, json: String| {
        let report = PlayerReport::Property { name: name.into(), json };
        assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    };
    assert_eq!(
        engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded }),
        None
    );
    property("duration", "1440.0".into());
    property("pause", "false".into());
    let started = std::time::Instant::now();
    let base = view.position.unwrap_or(0.0);
    let room_now = || base + started.elapsed().as_secs_f64();
    for _ in 0..16 {
        property("time-pos", format!("{:.2}", room_now()));
        thread::sleep(Duration::from_millis(250));
    }
    // Mika jumps to 11:40: the room waits for this player, which pauses there.
    room.member_seeks("Mika".into(), 700.0);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, r| {
        !v.playing
            && r.iter().any(|e| {
                matches!(e, Event::PlayerOps { ops, .. }
                    if ops.iter().any(|op| matches!(op, PlayerOp::Seek { .. })))
            })
    });
    property("pause", "true".into());
    // It lands only well past F30's window after Mika's write.
    thread::sleep(Duration::from_millis(1_500));
    property("seeking", "true".into());
    property("time-pos", "700.080".into());
    property("seeking", "false".into());
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| v.playing);
    // The wait is over and the room plays; 204 ms on, the player says it seeked 2 s on.
    property("pause", "false".into());
    property("time-pos", "700.080".into());
    thread::sleep(Duration::from_millis(204));
    property("seeking", "true".into());
    property("time-pos", "702.250".into());
    property("seeking", "false".into());
    for i in 1..8 {
        thread::sleep(Duration::from_millis(250));
        property("time-pos", format!("{:.2}", 702.25 + f64::from(i) * 0.25));
    }
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (_, _, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let seeks: Vec<_> = lines(&read)
        .into_iter()
        .filter(|k| matches!(k, RoomMessageKind::Seeked { to, .. } if *to > 701.0))
        .collect();
    assert!(seeks.is_empty(), "the player's settling was written as a seek: {seeks:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// F30's other side (t2y): a seek the viewer asks for in the app's own controls within 1 s of
/// this seat applying someone's write is still the viewer's, written for the room.
#[test]
fn a_seek_from_the_controls_just_after_a_room_write_is_still_the_viewers() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, read) = until(&engine, |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
    });
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    let property = |name: &str, json: String| {
        let report = PlayerReport::Property { name: name.into(), json };
        assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    };
    assert_eq!(
        engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded }),
        None
    );
    property("duration", "1440.0".into());
    property("pause", "false".into());
    let started = std::time::Instant::now();
    let base = view.position.unwrap_or(0.0);
    let room_now = || base + started.elapsed().as_secs_f64();
    for _ in 0..16 {
        property("time-pos", format!("{:.2}", room_now()));
        thread::sleep(Duration::from_millis(250));
    }
    // Mika pauses; the player follows.
    room.member_pauses("Mika".into());
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| !v.playing);
    let at = view.position.unwrap();
    property("pause", "true".into());
    // Exactly where the room paused, as Linux's player was (900.000 against 900.013): the
    // resume cues no seek of its own.
    property("time-pos", format!("{at:.3}"));
    thread::sleep(Duration::from_millis(1_500));
    // Mika plays again; 200 ms on, the viewer seeks 2 s on with the controls.
    room.member_plays("Mika".into());
    let (view, members, early) =
        until_from(&engine, (Some(view), members), |v, _, _| v.playing);
    // Whatever the resume cued, the player does as a real one: lands where it was told.
    let cued = early.iter().rev().find_map(|e| match e {
        Event::PlayerOps { ops, .. } => ops.iter().find_map(|op| match op {
            PlayerOp::Seek { seconds, .. } => Some(*seconds),
            _ => None,
        }),
        _ => None,
    });
    let landed = cued.unwrap_or(at);
    if cued.is_some() {
        property("seeking", "true".into());
        property("time-pos", format!("{landed:.3}"));
        property("seeking", "false".into());
    }
    property("pause", "false".into());
    property("time-pos", format!("{landed:.3}"));
    thread::sleep(Duration::from_millis(200));
    engine.send(Command::Control {
        playback,
        command: kaeri_model::command::PlayerCommand::SeekTo(landed + 2.25),
    });
    thread::sleep(Duration::from_millis(50));
    property("seeking", "true".into());
    property("time-pos", format!("{:.2}", landed + 2.25));
    property("seeking", "false".into());
    for i in 1..8 {
        thread::sleep(Duration::from_millis(250));
        property("time-pos", format!("{:.2}", landed + 2.25 + f64::from(i) * 0.25));
    }
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (_, _, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let seeks: Vec<_> = lines(&read)
        .into_iter()
        .filter(|k| matches!(k, RoomMessageKind::Seeked { .. }))
        .collect();
    assert_eq!(seeks.len(), 1, "the viewer's seek wasn't written: {seeks:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F30b: Linux sought with the app's seek bar while paused, resumed itself 4.4 s later,
/// and 200 ms on its player jumped 2.58 s by itself: taken for the viewer's seek (the controls'
/// seek still counted), every seat moved 2.58 s after each resume. A jump that soon after this
/// seat's own write is the player settling; only a controls seek made after the write is the
/// viewer's.
#[test]
fn a_jump_just_after_your_own_resume_is_the_player_settling_not_a_seek() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, read) = until(&engine, |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
    });
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    let property = |name: &str, json: String| {
        let report = PlayerReport::Property { name: name.into(), json };
        assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    };
    assert_eq!(
        engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded }),
        None
    );
    property("duration", "1440.0".into());
    property("pause", "false".into());
    let started = std::time::Instant::now();
    let base = view.position.unwrap_or(0.0);
    let room_now = || base + started.elapsed().as_secs_f64();
    for _ in 0..16 {
        property("time-pos", format!("{:.2}", room_now()));
        thread::sleep(Duration::from_millis(250));
    }
    // Mika pauses; the player follows.
    room.member_pauses("Mika".into());
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| !v.playing);
    let at = view.position.unwrap();
    property("pause", "true".into());
    // Exactly where the room paused, as Linux's player was (900.000 against 900.013): the
    // resume cues no seek of its own.
    property("time-pos", format!("{at:.3}"));
    thread::sleep(Duration::from_millis(1_500));
    // As the Linux session did: a seek from the app's seek bar while paused (the room's, a
    // Playhead), 4.4 s of nothing, then this seat resumes: its sample says the press and no
    // seek, and 200 ms on the player jumps 2.58 s by itself.
    let sought = at + 30.0;
    engine.send(Command::Control {
        playback,
        command: kaeri_model::command::PlayerCommand::SeekTo(sought),
    });
    // The player lands at once, and only then says `seeking` for it, in a sample of its own
    // (Linux: ViewerSeek at …068862, then seeked=true again at …068863): one seek said twice.
    thread::sleep(Duration::from_millis(50));
    property("time-pos", format!("{sought:.3}"));
    thread::sleep(Duration::from_millis(300));
    property("seeking", "true".into());
    property("seeking", "false".into());
    property("time-pos", format!("{sought:.3}"));
    let (view, members, _) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomMessage(m) if matches!(m.kind, RoomMessageKind::Seeked { .. })))
    });
    thread::sleep(Duration::from_millis(4_400));
    engine.send(Command::Room(RoomCommand::Play { play: true }));
    let (view, members, early) =
        until_from(&engine, (Some(view), members), |v, _, _| v.playing);
    // Whatever the resume cued, the player does as a real one: lands where it was told.
    let cued = early.iter().rev().find_map(|e| match e {
        Event::PlayerOps { ops, .. } => ops.iter().find_map(|op| match op {
            PlayerOp::Seek { seconds, .. } => Some(*seconds),
            _ => None,
        }),
        _ => None,
    });
    let landed = cued.unwrap_or(sought);
    if cued.is_some() {
        property("seeking", "true".into());
        property("time-pos", format!("{landed:.3}"));
        property("seeking", "false".into());
    }
    property("pause", "false".into());
    thread::sleep(Duration::from_millis(200));
    property("time-pos", format!("{:.2}", landed + 2.58));
    for i in 1..8 {
        thread::sleep(Duration::from_millis(250));
        property("time-pos", format!("{:.2}", landed + 2.58 + f64::from(i) * 0.25));
    }
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (_, _, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let seeks: Vec<_> = lines(&read)
        .into_iter()
        .filter(|k| matches!(k, RoomMessageKind::Seeked { .. }))
        .collect();
    assert!(seeks.is_empty(), "the player's settling was written as a seek: {seeks:?}");
    std::mem::forget(room);
    engine.shutdown();
}

#[test]
fn your_own_loading_scene_holds_against_your_players_reports() {
    // Apple's ownwait: the app's real player opened and reported Watching, or followed Mika's
    // seek, and the scene showed "Watching together" or your row Seeking. The scene's pose holds.
    let (_root, engine) = staged(FfiRoomScene::YouLoading);
    let (view, members, read) =
        until(&engine, |_, _, r| r.iter().any(|e| matches!(e, Event::RoomStarted { .. })));
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    let property = |name: &str, json: String| {
        let report = PlayerReport::Property { name: name.into(), json };
        assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    };
    assert_eq!(
        engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded }),
        None
    );
    property("duration", "1440.0".into());
    property("pause", "true".into());
    let at = view.position.unwrap_or(0.0);
    for _ in 0..8 {
        property("time-pos", format!("{at:.2}"));
        thread::sleep(Duration::from_millis(250));
    }
    engine.send(Command::Room(RoomCommand::Say { text: "hi".into() }));
    let (view, members, _) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let you = view.waiting.iter().find(|w| w.you);
    assert!(you.is_some_and(|w| w.reason == WaitReason::Loading), "{view:?}");
    assert_eq!(state(&members, "Ada"), Some(MemberState::Loading), "{members:?}");
    engine.shutdown();
}

#[test]
fn your_held_behind_scene_keeps_its_posed_amount() {
    // Linux's self-behind read "You're 15 s behind" and "Behind · 15 s" where the pose says 4 s:
    // the amount came from the app's just-opened player and the room playing on, not the pose.
    let (_root, engine) = staged(FfiRoomScene::YouBehind);
    let (view, members, read) =
        until(&engine, |_, _, r| r.iter().any(|e| matches!(e, Event::RoomStarted { .. })));
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    let property = |name: &str, json: String| {
        let report = PlayerReport::Property { name: name.into(), json };
        assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    };
    assert_eq!(
        engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded }),
        None
    );
    property("duration", "1440.0".into());
    property("pause", "false".into());
    // Android: a player that really plays, changes state and closes its picker as it opens.
    engine.send(Command::Room(RoomCommand::ChoosingSource { open: false }));
    engine.send(Command::Room(RoomCommand::OpenPlayer));
    for i in 0..24 {
        property("time-pos", format!("{:.2}", i as f64 * 0.25));
        match i {
            6 => property("pause", "true".into()),
            8 => property("pause", "false".into()),
            12 => property("seeking", "true".into()),
            13 => property("seeking", "false".into()),
            16 => property("paused-for-cache", "true".into()),
            17 => property("paused-for-cache", "false".into()),
            _ => {}
        }
        thread::sleep(Duration::from_millis(250));
    }
    engine.send(Command::Room(RoomCommand::Say { text: "hi".into() }));
    let (_, members, _) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let you = members.iter().find(|m| m.you).unwrap();
    assert_eq!(you.state, MemberState::Behind, "{members:?}");
    assert_eq!(you.behind_s, Some(4.0), "{members:?}");
    engine.shutdown();
}

#[test]
fn before_play_the_chat_says_no_wait() {
    // Apple's beforewait: "Paused for Ren · loading" before the room ever played. The board
    // has the header say it and no line in the chat.
    let (_root, engine) = staged(FfiRoomScene::BeforePlayWait);
    let (view, members, read) =
        until(&engine, |v, _, _| v.before_play && v.waiting.iter().any(|w| w.name == "Ren"));
    thread::sleep(Duration::from_millis(1_500));
    engine.send(Command::Room(RoomCommand::Say { text: "hi".into() }));
    let (_, _, later) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let waits: Vec<_> = read
        .iter()
        .chain(&later)
        .filter(|e| {
            matches!(e, Event::RoomMessage(m) if matches!(m.kind, RoomMessageKind::WaitingFor { .. }))
        })
        .collect();
    assert!(waits.is_empty(), "{waits:?}");
    engine.shutdown();
}

#[test]
fn a_waiters_new_start_reaches_the_line_and_the_row_together() {
    // Apple's iPad beforecap read "waited 22 s" over Ren's "Loading · 23 s". When a waiter's
    // start moves, the view and the rows are told it again, with the same start.
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::BeforePlayCap));
    let (view, members, _) =
        until(&engine, |v, _, _| v.waiting.iter().any(|w| w.name == "Ren"));
    let before = view.waiting.iter().find(|w| w.name == "Ren").unwrap().since_ms;
    room.member_loads("Ren".into(), 30.0);
    let (view, members, _) = until_from(&engine, (Some(view), members), move |v, m, _| {
        let line = v.waiting.iter().find(|w| w.name == "Ren").map(|w| w.since_ms);
        let row = m.iter().find(|m| m.name == "Ren").and_then(|m| m.since_ms);
        line.is_some_and(|l| before - l > 5_000) && row == line
    });
    let line = view.waiting.iter().find(|w| w.name == "Ren").unwrap().since_ms;
    let row = members.iter().find(|m| m.name == "Ren").unwrap().since_ms;
    assert_eq!(Some(line), row);
    assert_eq!(view.carry_on_at_ms, Some(line + 20_000));
    std::mem::forget(room);
    engine.shutdown();
}

#[test]
fn a_slow_decoders_bursty_positions_are_never_your_seek_or_pause() {
    // Android at ca1fa1638, a phone emulator decoding in software: time-pos came in bursts and
    // climbed to the room's place in steps, and each was "You jumped"; the watching scene also
    // got "You paused" and "You resumed". Only the player's own seek or pause is the viewer's.
    let (_root, engine) = staged(FfiRoomScene::Watching);
    let (view, members, read) =
        until(&engine, |_, _, r| r.iter().any(|e| matches!(e, Event::RoomStarted { .. })));
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    let property = |name: &str, json: String| {
        let report = PlayerReport::Property { name: name.into(), json };
        assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    };
    assert_eq!(
        engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded }),
        None
    );
    property("duration", "1440.0".into());
    property("pause", "false".into());
    // Bursts: nothing for a while, then seconds at once, climbing in steps; the room's cues
    // land late and the stale pause state with them.
    for (pos, wait_ms) in [
        (0.0, 300),
        (2.0, 1_800),
        (3.0, 200),
        (7.0, 2_400),
        (10.0, 200),
        (19.0, 2_800),
        (23.0, 300),
        (26.0, 3_000),
        (29.0, 300),
        (31.0, 2_000),
    ] {
        property("time-pos", format!("{pos:.2}"));
        thread::sleep(Duration::from_millis(wait_ms));
    }
    engine.send(Command::Room(RoomCommand::Say { text: "hi".into() }));
    let (view, members, later) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let yours = |events: &mut dyn Iterator<Item = &Event>| -> Vec<RoomMessageKind> {
        events
            .filter_map(|e| match e {
                Event::RoomMessage(m) => Some(m.kind.clone()),
                _ => None,
            })
            .filter(|k| {
                matches!(
                    k,
                    RoomMessageKind::Seeked { .. }
                        | RoomMessageKind::Paused { .. }
                        | RoomMessageKind::Resumed { .. }
                )
            })
            .collect()
    };
    let said = yours(&mut read.iter().chain(&later));
    assert!(said.is_empty(), "{said:?}");
    // The room's catch-up seek lands as mpv says it (`seeking`); then the viewer's own seek,
    // which the player says the same way, is still the room's.
    property("seeking", "true".into());
    property("seeking", "false".into());
    thread::sleep(Duration::from_millis(300));
    property("seeking", "true".into());
    property("time-pos", "600.00".into());
    property("seeking", "false".into());
    property("time-pos", "600.30".into());
    let (_, _, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| {
            matches!(e, Event::RoomMessage(m) if matches!(m.kind, RoomMessageKind::Seeked { .. }))
        })
    });
    assert!(
        yours(&mut read.iter())
            .iter()
            .any(|k| matches!(k, RoomMessageKind::Seeked { to, .. } if *to > 590.0)),
        "{read:?}"
    );
    engine.shutdown();
}

#[test]
fn a_player_opening_mid_wait_never_seeks_for_you() {
    // Android's wait-loading: "You jumped from 0:35 to 0:04" between two wait lines. The player
    // opened near 0:04 (where the room started) and the room's cue put it at 0:35; its opening
    // seeks, before or just after the cue, are never yours.
    let (_root, engine) = staged(FfiRoomScene::WaitLoading);
    let (view, members, read) =
        until(&engine, |_, _, r| r.iter().any(|e| matches!(e, Event::RoomStarted { .. })));
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    let property = |name: &str, json: String| {
        let report = PlayerReport::Property { name: name.into(), json };
        assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    };
    assert_eq!(
        engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded }),
        None
    );
    property("duration", "1440.0".into());
    property("pause", "true".into());
    // Its own start: a seek to near 0:04 before the room's cue.
    property("seeking", "true".into());
    property("time-pos", "4.20".into());
    property("seeking", "false".into());
    for _ in 0..3 {
        property("time-pos", "4.20".into());
        thread::sleep(Duration::from_millis(250));
    }
    // The room's cue lands at 0:35, then a late seek back to the start it opened with.
    property("seeking", "true".into());
    property("time-pos", "35.00".into());
    property("seeking", "false".into());
    thread::sleep(Duration::from_millis(400));
    property("seeking", "true".into());
    property("time-pos", "4.20".into());
    property("seeking", "false".into());
    for _ in 0..8 {
        property("time-pos", "4.20".into());
        thread::sleep(Duration::from_millis(250));
    }
    engine.send(Command::Room(RoomCommand::Say { text: "hi".into() }));
    let (_, _, later) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let seeks: Vec<_> = read
        .iter()
        .chain(&later)
        .filter(|e| {
            matches!(e, Event::RoomMessage(m) if matches!(m.kind, RoomMessageKind::Seeked { to, .. } if to < 10.0))
        })
        .collect();
    assert!(seeks.is_empty(), "{seeks:?}");
    engine.shutdown();
}

#[test]
fn the_wait_line_and_the_row_count_from_one_start() {
    let (_root, engine) = staged(FfiRoomScene::WaitLoading);
    let (view, members, _) = until(&engine, |v, m, _| {
        v.waiting.iter().any(|w| w.name == "Ren")
            && state(m, "Ren") == Some(MemberState::Loading)
    });
    let wait = view.waiting.iter().find(|w| w.name == "Ren").unwrap();
    let row = members.iter().find(|m| m.name == "Ren").unwrap();
    assert_eq!(Some(wait.since_ms), row.since_ms);
    assert_eq!(view.waiting[0].since_ms, wait.since_ms, "Ren is the first waited");
    engine.shutdown();
}

#[test]
fn carry_on_never_carries_on_without_yourself() {
    // The room waits for you alone: Carry on is your own Don't wait, and names nobody.
    let (_root, engine) = staged(FfiRoomScene::YouLoading);
    until(&engine, |v, _, _| v.waiting.iter().any(|w| w.you));
    engine.send(Command::Room(RoomCommand::CarryOn));
    let (_, _, read) = until(&engine, |v, _, _| !v.waiting.iter().any(|w| w.you));
    assert!(
        !read.iter().any(|e| matches!(e, Event::RoomMessage(m) if matches!(m.kind, RoomMessageKind::CarriedOn { .. }))),
        "{read:?}"
    );
    engine.shutdown();
}

/// Session F24 (run D): the player's own Up next, its countdown's Play now, played the next
/// episode on this device alone; the room never heard of it, and Play next now then took the
/// room one past it. It is this device's Up next point, as a play from the app is.
#[test]
fn your_players_own_play_next_is_the_rooms_up_next_never_a_play_alone() {
    let (_root, engine) = staged(FfiRoomScene::Watching);
    let (view, members, playback) = seat_a_player(&engine);
    let room_episode = view.room_episode.clone().unwrap();
    assert_eq!(room_episode.episode, "9");
    // The app's Up next countdown ran out in the player.
    engine.send(Command::Player(PlayerCommand::PlayNext));
    let (view, members, read) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.up_next.as_ref().is_some_and(|u| !u.waiting_for.is_empty())
    });
    let alone = |e: &Event| {
        matches!(e, Event::PlaybackStaged { episode, .. } if episode != "9")
            || loads(e).is_some_and(|p| p != playback)
    };
    assert!(!read.iter().any(alone), "played on alone: {read:?}");
    assert_eq!(view.room_episode.as_ref().unwrap().episode, "9", "{view:?}");
    // Play next now from the room's Up next goes to the room's next, not one past it.
    engine.send(Command::Room(RoomCommand::PlayNextNow));
    let (view, _, read) = until_from(&engine, (Some(view), members), |v, _, r| {
        v.room_episode.as_ref().is_some_and(|e| e.episode != "9")
            && r.iter().any(|e| matches!(e, Event::RoomStarted { .. }))
    });
    assert_eq!(view.room_episode.as_ref().unwrap().episode, "10", "{view:?}");
    assert!(
        read.iter().any(|e| matches!(e, Event::RoomStarted { episode, .. } if episode == "10")),
        "{read:?}"
    );
    engine.shutdown();
}

/// A player of the room's episode, opened as an app opens it on RoomStarted and playing at the
/// room's place: the room as it was then, and the playback.
fn seat_a_player(
    engine: &Arc<FfiEngine>,
) -> (RoomView, Vec<RoomMember>, kaeri_model::playback::PlaybackId) {
    let (view, members, read) = until(engine, |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
    });
    play_like_the_app(engine, &read);
    // The player's episode list too: its own Up next (PlayNext) is nothing until it has the
    // next episode, which comes just after the title's table.
    let (view, members, read) = until_from(engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
            && r.iter().any(|e| matches!(e, Event::Episodes { .. }))
    });
    let playback = read.iter().find_map(loads).unwrap();
    let property = |name: &str, json: String| {
        let report = PlayerReport::Property { name: name.into(), json };
        assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    };
    assert_eq!(
        engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded }),
        None
    );
    property("duration", "1440.0".into());
    property("pause", "false".into());
    property("time-pos", format!("{:.2}", view.position.unwrap_or(0.0)));
    // The player knows the episode after this one, as an app's does before it offers Play now
    // or counts down to it: the session learns it with the title's episodes, after starting,
    // and a Play next before that has nothing to play. Its episode menu lists it then.
    let next = view.next_episode.as_ref().map(|e| e.episode.clone());
    let (view, members) = match next {
        Some(next) if !read.iter().any(|e| lists(e, &next)) => {
            let (view, members, _) =
                until_from(engine, (Some(view), members), move |_, _, r| {
                    r.iter().any(|e| lists(e, &next))
                });
            (view, members)
        }
        _ => (view, members),
    };
    (view, members, playback)
}

/// The player's episode menu lists `episode`.
fn lists(event: &Event, episode: &str) -> bool {
    matches!(
        event,
        Event::PlayerUi { ui: kaeri_model::hosted::PlayerUi::Menus { episodes, .. }, .. }
            if episodes.iter().any(|e| e.number == episode)
    )
}

/// Session F26 (run D1): mid-episode, Ada picked the room's next episode from Episodes. It was
/// taken for her Up next point: nothing moved, and minutes later, as the last other member left
/// and she alone was the room's wait, it counted everyone on to it. A pick is a play for
/// everyone, at once; only the player rolling on (Up next's Play now, its file's end) is its Up
/// next point. `pick` is the play, given the room's title.
fn a_pick_of_the_rooms_next_episode_moves_the_room(
    pick: impl FnOnce(kaeri_core::ids::AnilistId) -> Command,
) {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = seat_a_player(&engine);
    let room_episode = view.room_episode.clone().unwrap();
    assert_eq!(room_episode.episode, "9");
    engine.send(pick(room_episode.id));
    // The others leave straight after: nothing of the pick may wait for them to go.
    room.member_leaves("Mika".into());
    room.member_leaves("Ren".into());
    let (view, _, read) = until_from(&engine, (Some(view), members), |v, _, r| {
        v.room_episode.as_ref().is_some_and(|e| e.episode == "10")
            && r.iter()
                .any(|e| matches!(e, Event::RoomStarted { episode, .. } if episode == "10"))
    });
    let counted = |v: &RoomView| v.up_next.as_ref().is_some_and(|u| u.ends_at_ms.is_some());
    assert!(
        !read.iter().any(|e| matches!(e, Event::RoomState(v) if counted(v))) && !counted(&view),
        "an Up next count: {read:?}"
    );
    assert!(
        read.iter().any(|e| matches!(e,
            Event::RoomStarted { episode, kind: RoomStartKind::Start, .. } if episode == "10")),
        "put on, not moved on to: {read:?}"
    );
    std::mem::forget(room);
    engine.shutdown();
}

#[test]
fn your_pick_of_the_rooms_next_episode_from_episodes_puts_it_on_for_everyone() {
    a_pick_of_the_rooms_next_episode_moves_the_room(|id| Command::Play {
        id,
        episode: "10".into(),
        from_start: false,
        translation: None,
    });
}

#[test]
fn your_pick_of_the_rooms_next_episode_in_the_player_puts_it_on_for_everyone() {
    a_pick_of_the_rooms_next_episode_moves_the_room(|_| {
        Command::Player(PlayerCommand::Choose(PlayerChoice::Episode("10".into())))
    });
}

/// Session F24: the end of the file rolls on to nothing here either; the room's Up next waits
/// for the others. This player reaches the end a moment before the room does (session F71: one
/// that ends far from the room's place has closed, and reads Player closed).
#[test]
fn your_players_end_of_file_is_the_rooms_up_next_never_a_play_alone() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, read) = until(&engine, |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
    });
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    let report =
        |report| assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    let property = |name: &str, json: String| {
        report(PlayerReport::Property { name: name.into(), json });
    };
    report(PlayerReport::FileLoaded);
    property("duration", "1440.0".into());
    property("pause", "false".into());
    property("time-pos", format!("{:.2}", view.position.unwrap_or(0.0)));
    // The room goes to just before the end; this player follows, and gets there a moment early.
    room.member_seeks("Mika".into(), 1436.0);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.position.is_some_and(|p| p >= 1436.0)
    });
    property("time-pos", "1436.00".into());
    thread::sleep(Duration::from_millis(300));
    property("time-pos", "1439.50".into());
    report(PlayerReport::Ended { reason: kaeri_model::hosted::PlayerEnd::Eof });
    let (view, members, mut read) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.up_next.as_ref().is_some_and(|u| !u.waiting_for.is_empty())
    });
    // Anything a roll-on would start has been said by the time the room answers chat.
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (view, _, later) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    read.extend(later);
    let alone = |e: &Event| {
        matches!(e, Event::PlaybackStaged { episode, .. } if episode != "9")
            || loads(e).is_some_and(|p| p != playback)
    };
    assert!(!read.iter().any(alone), "played on alone: {read:?}");
    assert_eq!(view.room_episode.as_ref().unwrap().episode, "9", "{view:?}");
    std::mem::forget(room);
    engine.shutdown();
}

#[test]
fn your_player_never_rolls_on_alone_and_the_rooms_up_next_moves_everyone() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = seat_a_player(&engine);
    // The player's own Up next asks for the next episode (its Play now, or its countdown ran
    // out).
    engine.send(Command::Player(PlayerCommand::PlayNext));
    let (view, members, read) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.up_next.as_ref().is_some_and(|u| !u.waiting_for.is_empty())
    });
    assert!(
        !read
            .iter()
            .any(|e| matches!(e, Event::RoomStarted { episode, .. } if episode == "10")),
        "{read:?}"
    );
    assert_eq!(view.room_episode.as_ref().unwrap().episode, "9");
    // Once everyone's file has reached its own Up next point, the room counts and moves on.
    room.member_reaches_up_next("Mika".into());
    room.member_reaches_up_next("Ren".into());
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.up_next.as_ref().is_some_and(|u| u.ends_at_ms.is_some())
    });
    let (view, _, read) = until_from(&engine, (Some(view), members), |v, _, r| {
        v.room_episode.as_ref().is_some_and(|e| e.episode == "10")
            && r.iter()
                .any(|e| matches!(e, Event::RoomStarted { episode, .. } if episode == "10"))
    });
    assert!(view.up_next.is_none(), "{view:?}");
    assert!(
        read.iter()
            .any(|e| matches!(e, Event::RoomStarted { kind: RoomStartKind::MoveOn, .. }))
    );
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F8: Play next now from a queued Up next, and the app answering the room's new
/// episode with a play at once (as every app does on RoomStarted). That play was read against
/// the room's episodes from before the move, taken for the new episode's Up next point, and the
/// room counted on to the episode after it, which every seat then played.
#[test]
fn play_next_now_from_a_queued_up_next_plays_exactly_that_episode() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = seat_a_player(&engine);
    let id = view.room_episode.clone().unwrap().id;
    // Up next is queued: this player rolled on to 10, the others aren't there yet.
    engine.send(Command::Player(PlayerCommand::PlayNext));
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.up_next.as_ref().is_some_and(|u| !u.waiting_for.is_empty())
    });
    // Play next now, and the app's play of the room's new episode straight after.
    engine.send(Command::Room(RoomCommand::PlayNextNow));
    engine.send(Command::Play {
        id,
        episode: "10".into(),
        from_start: false,
        translation: None,
    });
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.room_episode.as_ref().is_some_and(|e| e.episode == "10")
    });
    // Long enough for a count to have started; then a pause, heard after everything before it.
    thread::sleep(Duration::from_secs(2));
    engine.send(Command::Room(RoomCommand::Play { play: false }));
    let (view, _, read) = until_from(&engine, (Some(view), members), |v, _, _| !v.playing);
    assert_eq!(view.room_episode.as_ref().unwrap().episode, "10", "{view:?}");
    assert!(view.up_next.is_none(), "no Up next on the episode just put on: {view:?}");
    assert!(
        !read
            .iter()
            .any(|e| matches!(e, Event::RoomStarted { episode, .. } if episode == "11")),
        "{read:?}"
    );
    std::mem::forget(room);
    engine.shutdown();
}

/// A player of the room's episode 9 that plays to its file's end a moment before the room
/// does: the room as it was at the end's PlaybackEnded, the playback, what was read from its
/// start, and where in that the player's last second begins. `before` runs as the player gets
/// to the end, just before its file ends.
fn a_player_ends_at_the_rooms_end(
    engine: &Arc<FfiEngine>,
    room: &kaeri_ffi::FfiFakeRoom,
    before: impl FnOnce(),
) -> (RoomView, Vec<RoomMember>, kaeri_model::playback::PlaybackId, Vec<Event>, usize) {
    let (view, members, read) = until(engine, |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
    });
    play_like_the_app(engine, &read);
    let (view, members, mut read) = until_from(engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    player_says(engine, playback, PlayerReport::FileLoaded);
    player_has(engine, playback, "duration", "1440.0");
    player_has(engine, playback, "pause", "false");
    player_has(engine, playback, "time-pos", &format!("{:.2}", view.position.unwrap_or(0.0)));
    // The room goes to just before the end; this player follows, and gets there a moment early.
    room.member_seeks("Mika".into(), 1436.0);
    let (view, members, later) = until_from(engine, (Some(view), members), |v, _, _| {
        v.position.is_some_and(|p| p >= 1436.0)
    });
    read.extend(later);
    player_has(engine, playback, "time-pos", "1436.00");
    before();
    thread::sleep(Duration::from_millis(300));
    player_has(engine, playback, "time-pos", "1439.50");
    player_ends(engine, playback);
    let (view, members, later) = until_from(engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::PlaybackEnded { .. }))
    });
    let last_second = read.len();
    read.extend(later);
    (view, members, playback, read, last_second)
}

/// Whether `event` closes the window `playback` drives.
fn closes(event: &Event, playback: kaeri_model::playback::PlaybackId) -> bool {
    matches!(event, Event::PlayerOps { playback: p, ops }
        if *p == playback && ops.contains(&PlayerOp::Close))
}

/// Session F119: in a room, the player closed at an episode's end and opened again for the
/// room's Up next, a close and an open. The window is kept: the end says it rolls on, and the
/// room's move on plays the next episode in the same window, staged as a roll on alone is.
#[test]
fn the_rooms_up_next_plays_in_the_window_the_episode_ended_in() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, playback, read, last_second) =
        a_player_ends_at_the_rooms_end(&engine, &room, || {});
    assert!(
        read.iter().any(|e| matches!(e, Event::PlaybackEnded { rolling_on: true, .. })),
        "the end rolls on: {read:?}"
    );
    // Everyone else gets there: the room counts over the last frame, and moves on.
    room.member_reaches_up_next("Mika".into());
    room.member_reaches_up_next("Ren".into());
    let (view, members, moved) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| {
            matches!(e, Event::RoomStarted { episode, kind: RoomStartKind::MoveOn, .. }
                if episode == "10")
        })
    });
    // No starting screen through the count: nothing is found for the next episode until the
    // room's play of it.
    let starting = |e: &&Event| {
        matches!(e, Event::PlayerUi { playback: p, ui: kaeri_model::hosted::PlayerUi::Starting { .. } }
            if *p == playback)
    };
    let counted: Vec<&Event> = read[last_second..].iter().chain(&moved).collect();
    assert!(!counted.iter().any(starting), "a starting screen in the count: {counted:?}");
    let started = moved.iter().position(|e| matches!(e, Event::RoomStarted { .. })).unwrap();
    play_like_the_app(&engine, &moved[started..]);
    let (_, _, played) = until_from(&engine, (Some(view), members), move |_, _, r| {
        r.iter().any(|e| loads(e).is_some_and(|p| p != playback))
    });
    let next = played.iter().find_map(loads).filter(|p| *p != playback).unwrap();
    assert!(
        played
            .iter()
            .any(|e| matches!(e, Event::PlaybackStaged { episode, .. } if episode == "10")),
        "staged as a roll on: {played:?}"
    );
    let all: Vec<&Event> = read.iter().chain(&moved).chain(&played).collect();
    assert!(!all.iter().any(|e| closes(e, playback)), "the window closed: {all:?}");
    let opens = |e: &&Event| {
        matches!(e, Event::PlayerOps { playback: p, ops }
            if *p == next && ops.iter().any(|op| matches!(op, PlayerOp::Open { .. })))
    };
    assert!(!played.iter().any(|e| opens(&e)), "a new window: {played:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// F119: an Up next cancelled before the end keeps nothing: the end doesn't roll on, and the
/// window closes as it always has.
#[test]
fn an_episode_ending_after_the_rooms_up_next_was_cancelled_closes_its_window() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let cancel = || {
        engine.send(Command::Room(RoomCommand::CancelUpNext));
    };
    let (_, _, playback, read, _) = a_player_ends_at_the_rooms_end(&engine, &room, cancel);
    assert!(
        read.iter().any(|e| matches!(e, Event::PlaybackEnded { rolling_on: false, .. })),
        "{read:?}"
    );
    assert!(read.iter().any(|e| closes(e, playback)), "the window stays: {read:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// F119: a window kept for the room's Up next that the room then cancels closes at once, not
/// after the two minutes a kept window waits at most.
#[test]
fn a_window_kept_for_the_rooms_up_next_closes_when_it_is_cancelled() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, playback, read, _) =
        a_player_ends_at_the_rooms_end(&engine, &room, || {});
    assert!(
        read.iter().any(|e| matches!(e, Event::PlaybackEnded { rolling_on: true, .. })),
        "{read:?}"
    );
    engine.send(Command::Room(RoomCommand::CancelUpNext));
    let _ = until_from(&engine, (Some(view), members), move |_, _, r| {
        r.iter().any(|e| closes(e, playback))
    });
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F9: after a new invite, someone joined by the old one. Their sync ask on the
/// retired key let them in here ("Kai joined", the room paused for Kai loading), answered on a
/// key they can't read, and left a ghost. The retired key admits no one; a member still on it
/// is still heard.
#[test]
fn the_retired_key_admits_no_one_but_still_carries_the_members() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) =
        until(&engine, |v, m, _| v.playing && m.iter().any(|m| m.name == "Ren"));
    room.newcomer_on_retired_key("Kai".into());
    room.member_says_on_retired_key("Ren".into(), "still on the old key".into());
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| {
            matches!(e, Event::RoomChat(c) if c.lines.iter().any(|l| format!("{l:?}").contains("still on the old key")))
        })
    });
    // Past anything Kai's ask could have started.
    thread::sleep(Duration::from_millis(1_500));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (view, members, later) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(c) if c.lines.iter().any(|l| format!("{l:?}").contains("marker"))))
    });
    assert!(!members.iter().any(|m| m.name == "Kai"), "{members:?}");
    assert!(view.playing && view.waiting.is_empty(), "{view:?}");
    let said = |e: &Event| format!("{e:?}").contains("Kai");
    assert!(
        !read.iter().chain(&later).any(|e| matches!(e, Event::RoomMessage(_)) && said(e)),
        "{read:?} {later:?}"
    );
    std::mem::forget(room);
    engine.shutdown();
}

/// The feed's lines for the room's playhead, in order.
fn lines(read: &[Event]) -> Vec<RoomMessageKind> {
    read.iter()
        .filter_map(|e| match e {
            Event::RoomMessage(m) => Some(m.kind.clone()),
            _ => None,
        })
        .collect()
}

/// Wait until `name`'s room has heard the room play (or pause), as `playing` says.
fn member_hears(room: &kaeri_ffi::FfiFakeRoom, name: &str, playing: bool) {
    let deadline = std::time::Instant::now() + PATIENCE;
    while room.member_room_playing(name.into()) != Some(playing) {
        assert!(std::time::Instant::now() < deadline, "{name} never heard play={playing}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// Session F14: "Ada already paused" with nobody pressing pause, and lines said twice ("You
/// paused at 11:04" twice, "carried on" twice). Two writes at the same seq said both: the line
/// raised for any play that won a tie, and the same change from a second device was said again.
#[test]
fn a_tie_says_already_paused_only_for_a_play_that_lost_to_a_pause() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = until(&engine, |v, _, _| v.playing);
    // Paused, then played here and by Mika at once: one resume, no "already paused".
    engine.send(Command::Room(RoomCommand::Play { play: false }));
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| !v.playing);
    engine.send(Command::Room(RoomCommand::Play { play: true }));
    let (view, members, mut read) =
        until_from(&engine, (Some(view), members), |v, _, _| v.playing);
    // A tie is with the last write Mika heard: this play, which reaches Mika a moment after
    // this device shows it.
    member_hears(&room, "Mika", true);
    room.member_ties("Mika".into(), true);
    thread::sleep(Duration::from_millis(500));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (view, members, later) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    read.extend(later);
    let said = lines(&read);
    assert_eq!(
        said.iter().filter(|k| matches!(k, RoomMessageKind::Resumed { .. })).count(),
        1,
        "the same play from Mika says nothing again: {said:?}"
    );
    assert!(
        !said.iter().any(|k| matches!(k, RoomMessageKind::AlreadyPaused { .. })),
        "{said:?}"
    );
    // Then played here while Mika paused at the same moment: Mika already paused, once.
    engine.send(Command::Room(RoomCommand::Play { play: false }));
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| !v.playing);
    engine.send(Command::Room(RoomCommand::Play { play: true }));
    let (view, members, mut read) =
        until_from(&engine, (Some(view), members), |v, _, _| v.playing);
    member_hears(&room, "Mika", true);
    room.member_ties("Mika".into(), false);
    let (_, _, later) = until_from(&engine, (Some(view), members), |v, _, _| !v.playing);
    read.extend(later);
    let said = lines(&read);
    let already: Vec<_> =
        said.iter().filter(|k| matches!(k, RoomMessageKind::AlreadyPaused { .. })).collect();
    assert_eq!(already.len(), 1, "{said:?}");
    assert!(
        matches!(already[0], RoomMessageKind::AlreadyPaused { by } if by == "Mika"),
        "{said:?}"
    );
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F14: a joiner arriving while the room plays raises no line but its join on any seat.
#[test]
fn a_joiner_while_the_room_plays_says_only_that_it_joined() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = until(&engine, |v, _, _| v.playing);
    room.add_member("Kai".into());
    let (view, members, _) =
        until_from(&engine, (Some(view), members), |_, m, _| m.iter().any(|m| m.name == "Kai"));
    thread::sleep(Duration::from_millis(1_000));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (_, _, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let said = lines(&read);
    assert!(
        said.iter().all(|k| matches!(
            k,
            RoomMessageKind::Joined { .. } | RoomMessageKind::JoinedAt { .. }
        )),
        "{said:?}"
    );
    std::mem::forget(room);
    engine.shutdown();
}

/// A line saying someone joined.
fn joined(kind: &RoomMessageKind) -> bool {
    matches!(kind, RoomMessageKind::Joined { .. } | RoomMessageKind::JoinedAt { .. })
}

/// Session F81 (R2, Linux's join): the relays replayed the room's last seconds as the device
/// came. A second-old answer to someone else ended its wait, and what came behind it said
/// "iPad iPad joined" (a Hello written 8 s before the device came) and "Ada joined" (the starter,
/// who never said Hello, first seen in the answer to the device's own request). Only a Hello
/// written since the device came says joined; a real join after it still does.
#[test]
fn a_joiner_says_no_one_joined_from_what_the_relays_replay() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    room.replay_join_backlog("Ren".into(), 8.0, "Mika".into(), 13.0);
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, read) = until(&engine, |_, m, _| {
        m.iter().any(|m| m.name == "Ren") && m.iter().any(|m| m.name == "Mika")
    });
    thread::sleep(Duration::from_millis(1_000));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (view, members, more) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let said: Vec<_> = lines(&read).into_iter().chain(lines(&more)).collect();
    assert!(!said.iter().any(joined), "{said:?}");
    // Someone who joins after this device still says so.
    room.add_member("Kai".into());
    until_from(&engine, (Some(view), members), |_, _, r| {
        lines(r).iter().any(|k| matches!(k, RoomMessageKind::Joined { name } if name == "Kai"))
    });
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F88 (R2): seated by the relays' replay before any answer of its own, a joiner knew
/// no one and took itself for the room alone. It answered another joiner's request, 0.77 s old,
/// at once and with no place, so the members who knew the room held their answers back; and it
/// answered requests long since answered, 13 s old. A joiner answers no one until its own answer
/// places it, and never a request from before it came; placed, it answers a newcomer as before.
#[test]
fn a_joiner_answers_no_one_until_its_own_answer_places_it() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    room.replay_join_backlog("Ren".into(), 8.0, "Mika".into(), 13.0);
    // Another joiner a moment before this device, and one from long before it came.
    room.replay_join_ask(0.8);
    room.replay_join_ask(13.0);
    assert!(room.stage(FfiRoomScene::Watching));
    until(&engine, |v, m, _| {
        v.playing && m.iter().any(|m| m.name == "Ren") && m.iter().any(|m| m.name == "Mika")
    });
    thread::sleep(Duration::from_millis(2_000));
    assert_eq!(room.stranger_answers(), 0, "answered a request it had no place to answer");
    // Placed, it answers a newcomer who asks now.
    room.stranger_asks();
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    while room.stranger_answers() == 0 && std::time::Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(room.stranger_answers(), 1, "placed, it answered no newcomer");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F81 (R2, the iPad's rejoin): picked up again from Recent rooms, the device said
/// "Linux joined" from Linux's Hello the relays replayed (written 3.3 s before it came) and
/// "Ada joined" from the starter's answer. A rejoin too says joined only for a Hello written
/// since it came.
#[test]
fn a_rejoin_says_no_one_joined_from_what_the_relays_replay() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = until(&engine, |v, m, _| {
        v.room_episode.as_ref().is_some_and(|e| !e.title.is_empty()) && m.iter().any(|m| m.you)
    });
    engine.send(Command::Room(RoomCommand::Leave));
    let (view, members, _) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomLeft { why: RoomLeftWhy::Left }))
    });
    engine.send(Command::Room(RoomCommand::LoadRecent));
    let room_id = view.room_id.clone();
    let (view, members, read) = until_from(&engine, (Some(view), members), move |_, _, r| {
        r.iter().any(|e| {
            matches!(e, Event::RoomRecent(rooms) if rooms.iter().any(|x| x.room_id == room_id))
        })
    });
    let kept = read
        .iter()
        .find_map(|e| match e {
            Event::RoomRecent(rooms) => rooms.first().cloned(),
            _ => None,
        })
        .unwrap();
    room.replay_join_backlog("Ren".into(), 3.3, "Mika".into(), 5.0);
    engine.send(Command::Room(RoomCommand::Rejoin { room_id: kept.room_id }));
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, m, r| {
        r.iter().any(|e| matches!(e, Event::RoomJoined(_)))
            && m.iter().any(|m| m.name == "Ren")
            && m.iter().any(|m| m.name == "Mika")
    });
    thread::sleep(Duration::from_millis(1_000));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (_, _, more) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let said: Vec<_> = lines(&read).into_iter().chain(lines(&more)).collect();
    assert!(!said.iter().any(joined), "{said:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F10: after a network gap, a socket's own retries delivered heartbeats 12 to 42 s
/// late, all at once. One a heartbeat late is dropped: a silent member stays Reconnecting.
#[test]
fn a_heartbeat_arriving_long_after_it_was_written_brings_no_one_back() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) =
        until(&engine, |v, m, _| v.playing && state(m, "Ren") == Some(MemberState::Watching));
    room.member_drops("Ren".into());
    let (view, members, _) = until_from(&engine, (Some(view), members), |_, m, _| {
        state(m, "Ren") == Some(MemberState::Reconnecting)
    });
    room.member_late_heartbeat("Ren".into(), 30.0);
    thread::sleep(Duration::from_millis(1_200));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (_, members, _) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    assert_eq!(state(&members, "Ren"), Some(MemberState::Reconnecting), "{members:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F11: a joiner's replayed history said "Ada carried on without Someone": the one
/// carried on without had left before the joiner came. Unknown names aren't said; with none
/// known, there is no line.
#[test]
fn a_carry_on_without_someone_never_met_says_no_someone() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = until(&engine, |v, _, _| v.playing);
    room.member_carries_on_without_a_stranger("Mika".into());
    thread::sleep(Duration::from_millis(800));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (_, _, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let said = lines(&read);
    assert!(!said.iter().any(|k| matches!(k, RoomMessageKind::CarriedOn { .. })), "{said:?}");
    assert!(!format!("{read:?}").contains("Someone"), "{said:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F12: "Ada jumped from 10:05 to 11:40" on a viewer when Ada seeked from 10:31: the
/// room had resumed at 10:05 and played on. A seek heard is said from the room's running place.
#[test]
fn a_seek_heard_is_said_from_where_the_room_had_played_to() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = until(&engine, |v, _, _| v.playing && v.position.is_some());
    // Resumed a while ago: the room's last playhead is a pause and a play, then it played on.
    engine.send(Command::Room(RoomCommand::Play { play: false }));
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| !v.playing);
    engine.send(Command::Room(RoomCommand::Play { play: true }));
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| v.playing);
    let resumed_at = view.position.unwrap();
    thread::sleep(Duration::from_secs(4));
    room.member_seeks("Mika".into(), resumed_at + 300.0);
    let (_, _, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomMessage(m) if matches!(m.kind, RoomMessageKind::Seeked { .. })))
    });
    let from = lines(&read)
        .into_iter()
        .find_map(|k| match k {
            RoomMessageKind::Seeked { from, .. } => Some(from),
            _ => None,
        })
        .unwrap();
    assert!(
        (from - (resumed_at + 4.0)).abs() < 1.0,
        "said from {from}, the room was at about {} (resumed at {resumed_at})",
        resumed_at + 4.0
    );
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F20 (t1b): a rejoin with the player already up sent its Hello before it set
/// itself ready, so the Hello said "not ready" and the others waited for it, loading, until a
/// later Status came (and one was lost). The Hello says ready.
#[test]
fn a_rejoin_with_the_player_up_says_ready_in_its_hello() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, read) = until(&engine, |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
    });
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    let property = |name: &str, json: String| {
        let report = PlayerReport::Property { name: name.into(), json };
        assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    };
    assert_eq!(
        engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded }),
        None
    );
    property("duration", "1440.0".into());
    property("pause", "false".into());
    let base = view.position.unwrap_or(0.0);
    for i in 0..6 {
        property("time-pos", format!("{:.2}", base + f64::from(i) * 0.25));
        thread::sleep(Duration::from_millis(250));
    }
    let (view, members, _) = until_from(&engine, (Some(view), members), |_, m, _| {
        m.iter().any(|m| m.you && m.state == MemberState::Watching)
    });
    engine.send(Command::Room(RoomCommand::Leave));
    let (_, _, _) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomLeft { .. }))
    });
    // The player plays on; back into the room.
    property("time-pos", format!("{:.2}", base + 2.0));
    engine.send(Command::Room(RoomCommand::LoadRecent));
    let read = before_the_room(&engine, |e| matches!(e, Event::RoomRecent(r) if !r.is_empty()));
    let kept = read
        .iter()
        .find_map(|e| match e {
            Event::RoomRecent(rooms) => rooms.first().cloned(),
            _ => None,
        })
        .unwrap();
    engine.send(Command::Room(RoomCommand::Rejoin { room_id: kept.room_id }));
    before_the_room(&engine, |e| matches!(e, Event::RoomJoined(_)));
    // The fake relay hears the rejoin's Hello a moment after the engine says it joined; till
    // then its last Hello is the first join's, from before the player was up.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while room.last_hello_ready() != Some(true) && std::time::Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(room.last_hello_ready(), Some(true));
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F9b: a joiner by an old invite sat alone in an empty room ("Watching together", only
/// itself) with no word, its log saying "dropped Rekey why=Unbound". The rekey that replaced
/// its key ends the join at once with why; no answer at all ends it after 20 s.
#[test]
fn a_joiner_by_a_replaced_invite_is_told_so_and_never_sits_in_an_empty_room() {
    let left = |engine: &Arc<FfiEngine>| {
        let read = before_the_room(engine, |e| matches!(e, Event::RoomLeft { .. }));
        read.into_iter()
            .find_map(|e| match e {
                Event::RoomLeft { why } => Some(why),
                _ => None,
            })
            .unwrap()
    };
    let join = |engine: &Arc<FfiEngine>, room: &kaeri_ffi::FfiFakeRoom| {
        engine.send(Command::Room(RoomCommand::Lobby {
            invite: Some(room.invite("Mika".into())),
            name: Some("Ada".into()),
            pick: None,
            anyway: true,
        }));
    };
    // The rekey that replaced the invite is heard: told within the sync wait.
    {
        let root = tempfile::tempdir().expect("a temporary directory");
        let engine = engine(&root);
        let room = Arc::clone(&engine).start_fake_room();
        room.invite_replaced(true);
        let started = std::time::Instant::now();
        join(&engine, &room);
        let why = left(&engine);
        assert_eq!(why, RoomLeftWhy::Failed { reason: kaeri_model::Msg::RoomLookReplaced });
        assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
        std::mem::forget(room);
        engine.shutdown();
    }
    // No one answers at all: told within about 20 s, never seated in the empty room meanwhile.
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    let started = std::time::Instant::now();
    join(&engine, &room);
    let read = before_the_room(&engine, |e| matches!(e, Event::RoomLeft { .. }));
    assert!(
        !read.iter().any(|e| matches!(e, Event::RoomJoined(_))),
        "seated in an empty room before being told: {read:?}"
    );
    let why = read
        .into_iter()
        .find_map(|e| match e {
            Event::RoomLeft { why } => Some(why),
            _ => None,
        })
        .unwrap();
    assert_eq!(why, RoomLeftWhy::Failed { reason: kaeri_model::Msg::RoomLookNoAnswer });
    assert!(started.elapsed() < Duration::from_secs(25), "{:?}", started.elapsed());
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F9b (t25): while a joiner by a replaced invite waited to be told, its room listed
/// Ada, who had left: a Hello the relays replayed from before the joiner came. Until the room
/// answers, what was written before the join is held, not shown.
#[test]
fn an_unanswered_joiner_lists_no_one_from_before_it_came() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    engine.send(Command::Room(RoomCommand::Lobby {
        invite: Some(room.invite("Mika".into())),
        name: Some("Ren".into()),
        pick: None,
        anyway: true,
    }));
    thread::sleep(Duration::from_millis(300));
    room.replay_old_hello("Ada".into(), 10.0);
    // Never seated, and never a list with Ada in it, until told no one answered.
    let read = before_the_room(&engine, |e| matches!(e, Event::RoomLeft { .. }));
    let listed = read
        .iter()
        .any(|e| matches!(e, Event::RoomMembers(m) if m.iter().any(|m| m.name == "Ada")));
    assert!(!listed, "{read:?}");
    assert!(
        read.iter().any(|e| matches!(e, Event::RoomLeft { why: RoomLeftWhy::Failed { .. } }))
    );
    std::mem::forget(room);
    engine.shutdown();
}

/// Neon 3b: picking up a recent room no one else is in yet (the starter back first) is the
/// room, not a join no one answered: never ended after 20 s.
#[test]
fn a_rejoin_of_an_empty_recent_room_keeps_the_starter_in_it() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = until(&engine, |v, m, _| {
        v.room_episode.as_ref().is_some_and(|e| !e.title.is_empty()) && m.iter().any(|m| m.you)
    });
    engine.send(Command::Room(RoomCommand::Leave));
    let (view, members, _) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomLeft { why: RoomLeftWhy::Left }))
    });
    // Everyone else goes too: the room is empty when this device picks it up again.
    room.member_leaves("Mika".into());
    room.member_leaves("Ren".into());
    engine.send(Command::Room(RoomCommand::LoadRecent));
    let room_id = view.room_id.clone();
    let (_, _, read) = until_from(&engine, (Some(view), members), move |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomRecent(rooms) if rooms.iter().any(|x| x.room_id == room_id)))
    });
    let kept = read
        .iter()
        .find_map(|e| match e {
            Event::RoomRecent(rooms) => rooms.first().cloned(),
            _ => None,
        })
        .unwrap();
    engine.send(Command::Room(RoomCommand::Rejoin { room_id: kept.room_id }));
    let ended = |e: &Event| matches!(e, Event::RoomLeft { why } if *why != RoomLeftWhy::Left);
    let read = before_the_room(&engine, |e| matches!(e, Event::RoomJoined(_)));
    assert!(!read.iter().any(ended), "{read:?}");
    thread::sleep(Duration::from_secs(23));
    engine.send(Command::Room(RoomCommand::Say { text: "still here".into() }));
    let read =
        before_the_room(&engine, |e| matches!(e, Event::RoomChat(_) | Event::RoomLeft { .. }));
    assert!(!read.iter().any(ended), "{read:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// Neon 4: a join a moment after the new invite was pressed hears the rekeyer's Hello (which
/// answers the join) and then the rekey that leaves this device out: it was seated for good on
/// a dead key with a ghost. A rekey not sealed to a device the room never synced is the invite
/// replaced.
#[test]
fn a_join_just_after_a_new_invite_is_told_the_invite_was_replaced() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    room.invite_replaced_just_now(true);
    let started = std::time::Instant::now();
    engine.send(Command::Room(RoomCommand::Lobby {
        invite: Some(room.invite("Ada".into())),
        name: Some("Kai".into()),
        pick: None,
        anyway: true,
    }));
    let read = before_the_room(&engine, |e| matches!(e, Event::RoomLeft { .. }));
    assert!(
        read.iter().any(|e| matches!(
            e,
            Event::RoomLeft {
                why: RoomLeftWhy::Failed { reason: kaeri_model::Msg::RoomLookReplaced }
            }
        )),
        "{read:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
    std::mem::forget(room);
    engine.shutdown();
}

/// Neon 2: heartbeat freshness compared a sender's clock with this device's. With the others'
/// clocks 16 s behind (under the 30 s the relays' clock check corrects), every heartbeat read
/// as late and was dropped: a member read Reconnecting, then Left, while talking all along.
#[test]
fn heartbeats_from_a_member_whose_clock_differs_still_count() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    room.members_clock(-16_000);
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) =
        until(&engine, |_, m, _| state(m, "Ren") == Some(MemberState::Watching));
    room.member_seems_gone("Ren".into());
    let (view, members, _) = until_from(&engine, (Some(view), members), |_, m, _| {
        state(m, "Ren") == Some(MemberState::Reconnecting)
    });
    // Ren's next heartbeat (every 10 s here) brings Ren back.
    let (_, members, _) = until_from(&engine, (Some(view), members), |_, m, _| {
        state(m, "Ren") == Some(MemberState::Watching)
    });
    assert_eq!(state(&members, "Ren"), Some(MemberState::Watching));
    std::mem::forget(room);
    engine.shutdown();
}

/// Neon 7: two devices starting Up next's count at once differ in their place by a tick, and
/// the tie's "same change" compared the count's place exactly: "Up next" said twice.
#[test]
fn up_next_started_on_two_devices_at_once_is_said_once() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    // This player rolls on by itself (a pick of 10 would put it on at once: F26).
    let (view, members, _) = seat_a_player(&engine);
    engine.send(Command::Player(PlayerCommand::PlayNext));
    room.member_reaches_up_next("Mika".into());
    room.member_reaches_up_next("Ren".into());
    let (view, members, mut read) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.up_next.as_ref().is_some_and(|u| u.ends_at_ms.is_some())
    });
    room.member_ties_up_next("Mika".into());
    thread::sleep(Duration::from_millis(600));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (_, _, later) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    read.extend(later);
    let said = lines(&read);
    let up_next = said.iter().filter(|k| matches!(k, RoomMessageKind::UpNext { .. })).count();
    assert_eq!(up_next, 1, "{said:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F25: a joiner whose relays were still coming up heard the room's answers 8 to 28 s
/// after they were written, anchored them where it heard them, and ran 9 s behind everyone.
#[test]
fn a_joiner_hearing_old_answers_is_placed_where_the_room_is() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    room.answers_late(20_000);
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, _, _) = until(&engine, |v, _, _| v.playing && v.position.is_some());
    let now_ms =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()
            as i64;
    let here = view.position.unwrap() + (now_ms - view.position_at_ms) as f64 / 1000.0;
    let there = room.member_room_position("Mika".into()).unwrap();
    assert!((here - there).abs() < 0.5, "this room at {here}, Mika's at {there}");
    std::mem::forget(room);
    engine.shutdown();
}

/// Where this device's room is now, by its view.
fn view_position(view: &RoomView) -> Option<f64> {
    let now_ms =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()
            as i64;
    let pos = view.position?;
    Some(if view.playing { pos + (now_ms - view.position_at_ms) as f64 / 1000.0 } else { pos })
}

/// Session F48: a joiner whose relays dropped as the room answered it heard only a replayed,
/// 8 s old answer to someone else's sync request. It took that answer's playhead without its
/// place, ran about 100 s behind everyone, and its own row read in step. Only an answer to its
/// own request places it: until one comes it asks again, and never reads in step.
#[test]
fn a_joiner_hearing_only_someone_elses_old_answer_asks_again() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    room.answers_unheard(true);
    room.replay_stale_answer("Mika".into(), 8.0, 100.0);
    assert!(room.stage(FfiRoomScene::Watching));
    // A live word from Ren ends the join's wait, though no answer of its own came.
    room.member_ready("Ren".into());
    let (view, members, _) =
        until(&engine, |_, _, read| read.iter().any(|e| matches!(e, Event::RoomJoined(_))));
    thread::sleep(Duration::from_millis(500));
    let there = room.member_room_position("Mika".into()).unwrap();
    if let Some(here) = view_position(&view) {
        assert!(
            (here - there).abs() < 2.0,
            "unanswered, this room at {here}, Mika's at {there}"
        );
    }
    let you = members.iter().find(|m| m.you).map(|m| m.state);
    assert_ne!(you, Some(MemberState::Watching), "in step with no answer of its own");

    // Unanswered, it asks the room again.
    let asked = room.sync_asks();
    let deadline = std::time::Instant::now() + Duration::from_secs(8);
    while room.sync_asks() <= asked && std::time::Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
    }
    assert!(room.sync_asks() > asked, "never asked again");

    // Heard at last, its own answer places it where the room is.
    room.answers_unheard(false);
    let fake = Arc::clone(&room);
    until_from(&engine, (Some(view), members), move |v, _, _| {
        let there = fake.member_room_position("Mika".into());
        v.playing
            && view_position(v)
                .zip(there)
                .is_some_and(|(here, there)| (here - there).abs() < 0.5)
    });
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F74 (R1): the iPad rejoined by link. The look it made just before (its own request,
/// from a throwaway member) and heartbeats 5 to 26 s old came to its join from a relay coming
/// up after the join was answered. It answered the look's request itself, and the stored
/// heartbeats set the members' least delays: the room's fresh answer read 4.6 s early, its
/// place was dropped, and the iPad played from 0:00, Reconnecting, until it asked again 5 s on.
#[test]
fn a_join_after_a_look_takes_the_rooms_place_from_its_first_answer() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    room.replay_a_look_before_join("Mika".into());
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) =
        until(&engine, |_, _, read| read.iter().any(|e| matches!(e, Event::RoomJoined(_))));
    let joined = std::time::Instant::now();
    // Before the next ask (5 s on): placed by the first answer.
    let fake = Arc::clone(&room);
    let (view, members, _) = until_from(&engine, (Some(view), members), move |v, m, _| {
        let there = fake.member_room_position("Mika".into());
        your_row(m).is_some_and(|s| s != MemberState::Reconnecting)
            && view_position(v)
                .zip(there)
                .is_some_and(|(here, there)| (here - there).abs() < 1.0)
    });
    let _ = (view, members);
    assert!(
        joined.elapsed() < Duration::from_secs(4),
        "placed only {:?} after joining: by a later ask",
        joined.elapsed()
    );
    assert_eq!(room.look_answered(), 0, "it answered the look's own request");
    std::mem::forget(room);
    engine.shutdown();
}

/// An engine of its own on `root`'s data, joined to `room` by Mika's invite as `name`, and its
/// member id.
fn join_as(
    root: &tempfile::TempDir,
    room: &kaeri_ffi::FfiFakeRoom,
    name: &str,
) -> (Arc<FfiEngine>, String) {
    let device = engine(root);
    device.send(Command::Room(RoomCommand::Lobby {
        invite: Some(room.invite("Mika".into())),
        name: Some(name.into()),
        pick: None,
        anyway: true,
    }));
    let (_, members, _) = until(&device, |_, m, r| {
        r.iter().any(|e| matches!(e, Event::RoomJoined(_))) && m.iter().any(|m| m.you)
    });
    let id = members.into_iter().find(|m| m.you).map(|m| m.id).unwrap();
    (device, id)
}

/// Session F74's risk: a device unsure of its place answers no one while anyone else is around,
/// so a room where every device lost its place (its starter gone, the rest back from an outage
/// together) would wait for ever, each asking. Everyone else asking too, the first by member id
/// takes its own place after 10 s, and answers the rest: the room settles on one place.
#[test]
fn a_room_whose_devices_all_lost_their_place_settles_on_one() {
    let host_root = tempfile::tempdir().expect("a temporary directory");
    let host = engine(&host_root);
    let room = Arc::clone(&host).start_fake_room();
    room.add_member("Mika".into());
    room.member_starts("Mika".into(), "9".into(), true);
    let (ada_root, ben_root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (ada, _) = join_as(&ada_root, &room, "Ada");
    let (ben, _) = join_as(&ben_root, &room, "Ben");
    // The starter goes, and every relay drops and comes back: both ask, and no one placed is
    // left to answer.
    room.member_leaves("Mika".into());
    thread::sleep(Duration::from_secs(1));
    room.relays_down_everywhere(true);
    thread::sleep(Duration::from_millis(500));
    room.relays_down_everywhere(false);
    // 10 s for the first, 6 s more for the second, and an ask's 5 s: settled by 25 s, and
    // asking no more.
    thread::sleep(Duration::from_secs(25));
    let asked = room.sync_asks();
    thread::sleep(Duration::from_secs(8));
    assert_eq!(room.sync_asks(), asked, "still asking where the room is");
    // On one place: the first's, which the second took from its answer. The room waits before
    // play (Mika's start waits for everyone's player, and neither has one), so its place stands.
    let (a, _, _) = until(&ada, |v, _, _| v.position.is_some());
    let (b, _, _) = until(&ben, |v, _, _| v.position.is_some());
    let (here, there) = (view_position(&a).unwrap(), view_position(&b).unwrap());
    assert!((here - there).abs() < 1.0, "Ada at {here}, Ben at {there}");
    std::mem::forget(room);
    ben.shutdown();
    ada.shutdown();
    host.shutdown();
}

/// F74 review (1), F63's case: the one device left in a room, back from an outage and unsure of
/// its place, answers a newcomer at once. The newcomer's own request doesn't make it less alone:
/// counted so, it answered no one, the turns decided, and a newcomer earlier by member id could
/// take its empty place and hand it to the device.
#[test]
fn a_device_alone_and_unsure_still_answers_a_newcomer() {
    let host_root = tempfile::tempdir().expect("a temporary directory");
    let host = engine(&host_root);
    let room = Arc::clone(&host).start_fake_room();
    room.add_member("Mika".into());
    room.member_starts("Mika".into(), "9".into(), true);
    let ada_root = tempfile::tempdir().unwrap();
    let (ada, _) = join_as(&ada_root, &room, "Ada");
    room.member_leaves("Mika".into());
    thread::sleep(Duration::from_secs(1));
    room.relays_down_everywhere(true);
    thread::sleep(Duration::from_millis(500));
    room.relays_down_everywhere(false);
    thread::sleep(Duration::from_millis(500));
    // Within the 5 s an unsure device alone waits before taking its own place.
    let answered = room.device_answers();
    room.add_member("Sora".into());
    room.member_asks_sync("Sora".into());
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while room.device_answers() <= answered && std::time::Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
    }
    assert!(room.device_answers() > answered, "Sora's ask went unanswered");
    std::mem::forget(room);
    ada.shutdown();
    host.shutdown();
}

/// Session F96 (R2): a device's look at a room speaks as a throwaway member, and the device's
/// room heard that look's request as "Someone" asking, PlayerClosed. Counted as someone around,
/// it kept a device alone and unsure from answering for 40 s. Its own look is its own: a newcomer
/// asking just after is answered at once.
#[test]
fn a_devices_own_look_is_no_one_around_it() {
    let host_root = tempfile::tempdir().expect("a temporary directory");
    let host = engine(&host_root);
    let room = Arc::clone(&host).start_fake_room();
    room.add_member("Mika".into());
    room.member_starts("Mika".into(), "9".into(), true);
    let ada_root = tempfile::tempdir().unwrap();
    let (ada, _) = join_as(&ada_root, &room, "Ada");
    room.member_leaves("Mika".into());
    thread::sleep(Duration::from_secs(1));
    room.relays_down_everywhere(true);
    thread::sleep(Duration::from_millis(500));
    room.relays_down_everywhere(false);
    // Past the catch-up after the outage, so the look is heard live.
    thread::sleep(Duration::from_millis(1_200));
    // Alone and unsure, Ada looks at the room she is in, and the look comes back.
    ada.send(Command::Room(RoomCommand::PeekInvite { invite: room.invite("Mika".into()) }));
    until(&ada, |_, _, r| {
        r.iter().any(|e| {
            matches!(e, Event::RoomGlimpse(_) | Event::RoomLookFailed { invite: Some(_), .. })
        })
    });
    room.add_member("Sora".into());
    room.member_asks_sync("Sora".into());
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while room.member_was_answered("Sora".into()) == 0 && std::time::Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
    }
    assert!(
        room.member_was_answered("Sora".into()) > 0,
        "Sora's ask went unanswered after Ada's look"
    );
    std::mem::forget(room);
    ada.shutdown();
    host.shutdown();
}

/// F74 review (2): the first in turn takes its own place, and the next takes it from its answer,
/// never one of its own. Both go to the background (where a device answers no one); the second
/// comes back and loses its place 7 s before the first. Its turn comes while the first's last ask
/// is still fresh, just after the first took its own place without answering. Once it settles,
/// at most one device took a place of its own (session F88b: the count of answers couldn't
/// tell one from two).
#[test]
fn the_next_in_turn_takes_the_firsts_place_not_its_own() {
    use kaeri_model::command::AppState;
    let host_root = tempfile::tempdir().expect("a temporary directory");
    let host = engine(&host_root);
    let room = Arc::clone(&host).start_fake_room();
    room.add_member("Mika".into());
    room.member_starts("Mika".into(), "9".into(), true);
    let (ada_root, ben_root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (ada, ada_id) = join_as(&ada_root, &room, "Ada");
    let (ben, ben_id) = join_as(&ben_root, &room, "Ben");
    let (first, second) = if ada_id < ben_id { (&ada, &ben) } else { (&ben, &ada) };
    room.member_leaves("Mika".into());
    thread::sleep(Duration::from_secs(2));
    // Both away, then back: each asks where the room is, the second 7 s before the first, and
    // neither, away or unsure, answers the other.
    for device in [first, second] {
        device.send(Command::AppPhase { phase: AppState::Background { playing: false } });
    }
    thread::sleep(Duration::from_millis(500));
    second.send(Command::AppPhase { phase: AppState::Foreground });
    thread::sleep(Duration::from_secs(7));
    first.send(Command::AppPhase { phase: AppState::Foreground });
    // The turns are over by 30 s.
    thread::sleep(Duration::from_secs(30));
    // A device in the background answers last, so the first may have answered the second
    // already: no turn at all. Either way, never two places of their own.
    let own = kaeri_engine::room::testing_self_placings(&ada_id)
        + kaeri_engine::room::testing_self_placings(&ben_id);
    assert!(own <= 1, "{own} devices took a place of their own");
    let asked = room.sync_asks();
    thread::sleep(Duration::from_secs(6));
    assert_eq!(room.sync_asks(), asked, "still asking where the room is");
    std::mem::forget(room);
    ben.shutdown();
    ada.shutdown();
    host.shutdown();
}

/// Session F74's risk, a room with nothing playing: two newcomers come by the same link at once,
/// after the one who made it left. Each hears the other ask, so neither is alone, and neither
/// knows the room: no one answers. In turn, the first takes its own place and answers the other,
/// and the asking stops.
#[test]
fn two_newcomers_at_once_in_an_empty_room_settle() {
    let host_root = tempfile::tempdir().expect("a temporary directory");
    let host = engine(&host_root);
    let room = Arc::clone(&host).start_fake_room();
    room.add_member("Mika".into());
    let invite = room.invite("Mika".into());
    room.member_leaves("Mika".into());
    let (ada_root, ben_root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (ada, ben) = (engine(&ada_root), engine(&ben_root));
    for (device, name) in [(&ada, "Ada"), (&ben, "Ben")] {
        device.send(Command::Room(RoomCommand::Lobby {
            invite: Some(invite.clone()),
            name: Some(name.into()),
            pick: None,
            anyway: true,
        }));
    }
    until(&ada, |_, _, r| r.iter().any(|e| matches!(e, Event::RoomJoined(_))));
    until(&ben, |_, _, r| r.iter().any(|e| matches!(e, Event::RoomJoined(_))));
    // 10 s for the first, 6 s more for the second, and an ask's 5 s: settled by 25 s.
    thread::sleep(Duration::from_secs(25));
    let asked = room.sync_asks();
    thread::sleep(Duration::from_secs(8));
    assert_eq!(room.sync_asks(), asked, "still asking where the room is");
    std::mem::forget(room);
    ben.shutdown();
    ada.shutdown();
    host.shutdown();
}

/// Session F51: a phone back from 120 s offline answered someone else's request from its old
/// view: paused, 77 s back, the wait not over. A seat that knew where the room was took it,
/// paused for a wait it would never clear, and Carry on rewound everyone 77 s. A seat placed
/// already takes nothing from such an answer: it plays on, at the room's place, waiting for no
/// one.
///
/// This device's Ready reaches the others late here, as from a loaded engine (1 run in 317 at
/// load 25): its own room plays on before Mika's wait is over, and Ren must not rejoin into it.
#[test]
fn a_stale_answer_to_someone_else_moves_no_seat() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = until(&engine, |v, _, _| v.playing && v.position.is_some());
    // A seek's wait, over once everyone is ready and the room plays on: here and at Mika's.
    room.statuses_late(500);
    room.member_seeks("Mika".into(), 600.0);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.playing && v.position.is_some_and(|p| p >= 600.0)
    });
    room.statuses_late(0);
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !room.member_room_position("Mika".into()).is_some_and(|p| p > 600.0) {
        assert!(std::time::Instant::now() < deadline, "Mika's room never played on past 600");
        thread::sleep(Duration::from_millis(20));
    }
    // Ren is back, its Ready for that wait lost: the wait stays over.
    room.member_rejoins_with_lost_status("Ren".into());
    thread::sleep(Duration::from_millis(300));
    room.member_answers_from_old_view("Mika".into(), 77.0);
    thread::sleep(Duration::from_millis(800));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (view, _, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    assert!(view.playing, "paused by a stale answer");
    assert!(view.waiting.is_empty(), "waiting on {:?}", view.waiting);
    let here = view_position(&view).unwrap();
    let there = room.member_room_position("Mika".into()).unwrap();
    assert!((here - there).abs() < 1.0, "this room at {here}, Mika's at {there}");
    let said = lines(&read);
    assert!(!said.iter().any(|k| matches!(k, RoomMessageKind::WaitingFor { .. })), "{said:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F90: this device's Ready for a seek's wait reached the others 1.5 s late, and Mika's
/// room, dating the wait's end from when it heard that Ready, played 1.5 s behind this device's
/// for good. A Ready heard late ends the wait from when it was said: every room plays alike.
#[test]
fn a_ready_heard_late_ends_the_wait_from_when_it_was_said() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = until(&engine, |v, _, _| v.playing && v.position.is_some());
    room.statuses_late(1_500);
    room.member_seeks("Mika".into(), 600.0);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.playing && v.position.is_some_and(|p| p >= 600.0)
    });
    room.statuses_late(0);
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !room.member_room_position("Mika".into()).is_some_and(|p| p > 600.0) {
        assert!(std::time::Instant::now() < deadline, "Mika's room never played on past 600");
        thread::sleep(Duration::from_millis(20));
    }
    // Both rooms by their start: this device's from its view, Mika's from her place now.
    let (view, _, _) = until_from(&engine, (Some(view), members), |v, _, _| v.playing);
    let here = view.position_at_ms - (view.position.unwrap() * 1000.0).round() as i64;
    let there = epoch_ms()
        - (room.member_room_position("Mika".into()).unwrap() * 1000.0).round() as i64;
    let gap = there - here;
    assert!(gap.abs() <= 50, "Mika's room began {gap} ms after this device's");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F88b: a device joins by `invite` as `name`.
fn join_by_link(engine: &Arc<FfiEngine>, invite: &str, name: &str) {
    engine.send(Command::Room(RoomCommand::Lobby {
        invite: Some(invite.to_owned()),
        name: Some(name.into()),
        pick: None,
        anyway: true,
    }));
}

/// Session F88b: wait up to `secs` until a device has answered someone's request (one placed,
/// and the rest placed by it, never each placing itself) and each engine sees Ada and Ben.
fn placed_together(
    answers: impl Fn() -> u32,
    answered_before: u32,
    engines: &[&Arc<FfiEngine>],
    secs: u64,
) {
    let started = std::time::Instant::now();
    let mut rows = Vec::new();
    let mut ids = Vec::new();
    for engine in engines {
        let (_, members, _) = until(engine, |_, m, _| {
            m.iter().any(|m| m.name == "Ada") && m.iter().any(|m| m.name == "Ben")
        });
        let you = members.into_iter().find(|m| m.you);
        ids.extend(you.as_ref().map(|m| m.id.clone()));
        rows.push(you.map(|m| (m.name, m.state)));
    }
    let own = || -> usize {
        ids.iter().map(|id| kaeri_engine::room::testing_self_placings(id)).sum()
    };
    while answers() == answered_before {
        assert!(own() <= 1, "{} devices took a place of their own", own());
        assert!(
            started.elapsed() < Duration::from_secs(secs),
            "nobody answered anyone in {secs} s: no device is placed (own rows: {rows:?})"
        );
        thread::sleep(Duration::from_millis(100));
    }
    assert!(started.elapsed() < Duration::from_secs(secs), "{:?}", started.elapsed());
    // One took its own place at most, and the rest took it from its answer.
    thread::sleep(Duration::from_secs(3));
    assert!(own() <= 1, "{} devices took a place of their own", own());
}

/// Session F88b: two devices join a room no placed member is in, together (two people opening
/// the link, or two devices relaunching into a recent room). Each hears the other's request, so
/// neither is alone, and a joiner answers no one until it is placed: neither answered, and both
/// read Reconnecting for good. The first of them in a fixed order places itself, and answers.
#[test]
fn two_devices_joining_an_empty_room_together_find_a_place() {
    let (root_a, root_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (ada, ben) = (engine(&root_a), engine(&root_b));
    let room = Arc::clone(&ada).start_fake_room();
    let invite = room.invite("Mika".into());
    join_by_link(&ada, &invite, "Ada");
    join_by_link(&ben, &invite, "Ben");
    placed_together(|| room.device_answers(), 0, &[&ada, &ben], 12);
    std::mem::forget(room);
    ada.shutdown();
    ben.shutdown();
}

/// Session F88b: Ada started the room and is in it alone, in the background, when Ben joins; back, Ada asks where
/// the room is again. Ada, unplaced with Ben there, isn't alone, and Ben is joining: neither
/// answered the other.
#[test]
fn a_member_back_from_the_background_and_a_joiner_find_a_place() {
    let (root_a, root_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (ada, ben) = (engine(&root_a), engine(&root_b));
    let room = Arc::clone(&ada).start_fake_room();
    // Ada starts the room, alone: placed, the room's place her own.
    ada.send(Command::Room(RoomCommand::Lobby {
        invite: None,
        name: Some("Ada".into()),
        pick: Some(RoomEpisode {
            id: kaeri_core::ids::AnilistId::new(900_001),
            episode: "1".into(),
        }),
        anyway: false,
    }));
    let (view, _, _) = until(&ada, |v, _, _| v.link.is_some());
    let invite = view.link.unwrap();
    thread::sleep(Duration::from_millis(2_000));
    ada.send(Command::AppPhase {
        phase: kaeri_model::command::AppState::Background { playing: false },
    });
    thread::sleep(Duration::from_millis(500));
    join_by_link(&ben, &invite, "Ben");
    until(&ben, |_, m, _| m.iter().any(|m| m.you));
    thread::sleep(Duration::from_millis(1_000));
    let answered = room.device_answers_on(invite.clone());
    ada.send(Command::AppPhase { phase: kaeri_model::command::AppState::Foreground });
    placed_together(|| room.device_answers_on(invite.clone()), answered, &[&ada, &ben], 12);
    std::mem::forget(room);
    ada.shutdown();
    ben.shutdown();
}

/// F74b review: Ada's phone is in the background, playing, the room's only member, when Ben
/// joins by her link. In the background a device answered no one, and an unsure one answers no
/// one while anyone else is around: Ben asked every 5 s for as long as Ada stayed away. In the
/// background, a placed device answers last, when no one on screen has: Ben takes Ada's place.
#[test]
fn a_newcomer_whose_only_company_is_a_phone_in_the_background_takes_its_place() {
    let (root_a, root_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (ada, ben) = (engine(&root_a), engine(&root_b));
    let room = Arc::clone(&ada).start_fake_room();
    ada.send(Command::Room(RoomCommand::Lobby {
        invite: None,
        name: Some("Ada".into()),
        pick: Some(RoomEpisode {
            id: kaeri_core::ids::AnilistId::new(900_001),
            episode: "1".into(),
        }),
        anyway: false,
    }));
    let (view, _, _) = until(&ada, |v, _, _| v.link.is_some());
    let invite = view.link.unwrap();
    thread::sleep(Duration::from_millis(2_000));
    ada.send(Command::AppPhase {
        phase: kaeri_model::command::AppState::Background { playing: true },
    });
    thread::sleep(Duration::from_millis(500));
    let started = std::time::Instant::now();
    join_by_link(&ben, &invite, "Ben");
    while room.device_answers_on(invite.clone()) == 0 {
        assert!(started.elapsed() < Duration::from_secs(30), "no one answered Ben in 30 s");
        thread::sleep(Duration::from_millis(100));
    }
    // Ben's room is Ada's: her episode.
    let (view, _, _) = until(&ben, |v, _, _| v.room_episode.is_some());
    assert_eq!(view.room_episode.map(|e| e.episode), Some("1".into()));
    std::mem::forget(room);
    ada.shutdown();
    ben.shutdown();
}

/// F74b review: a device placed before goes ahead of joiners in the turns. Three were in a room
/// playing episode 9; the one last by member id comes back from the background, unsure, just as
/// the other two come back by the link, each a joiner with no place. By member id alone a joiner
/// took its own empty place first, and kept it. The returning device takes its own place first,
/// and everyone ends on episode 9, one place of their own at most.
#[test]
fn a_returning_device_goes_before_joiners_in_the_turns() {
    use kaeri_model::command::AppState;
    let host_root = tempfile::tempdir().expect("a temporary directory");
    let host = engine(&host_root);
    let room = Arc::clone(&host).start_fake_room();
    room.add_member("Mika".into());
    room.member_starts("Mika".into(), "9".into(), true);
    let roots: Vec<_> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
    let mut devices: Vec<_> = ["Ada", "Ben", "Kai"]
        .iter()
        .zip(&roots)
        .map(|(name, root)| {
            let (device, id) = join_as(root, &room, name);
            (device, id, *name)
        })
        .collect();
    room.member_leaves("Mika".into());
    thread::sleep(Duration::from_secs(2));
    devices.sort_by(|a, b| a.1.cmp(&b.1));
    let back = devices.pop().unwrap();
    for (device, _, _) in &devices {
        device.send(Command::Room(RoomCommand::Leave));
    }
    thread::sleep(Duration::from_secs(2));
    back.0.send(Command::AppPhase { phase: AppState::Background { playing: false } });
    thread::sleep(Duration::from_millis(500));
    let invite = room.invite("Mika".into());
    back.0.send(Command::AppPhase { phase: AppState::Foreground });
    for (device, _, name) in &devices {
        join_by_link(device, &invite, name);
    }
    for (device, _, _) in devices.iter().chain([&back]) {
        until(device, |v, _, _| v.room_episode.as_ref().is_some_and(|e| e.episode == "9"));
    }
    thread::sleep(Duration::from_secs(3));
    let own: usize = devices
        .iter()
        .chain([&back])
        .map(|(_, id, _)| kaeri_engine::room::testing_self_placings(id))
        .sum();
    assert!(own <= 1, "{own} devices took a place of their own");
    std::mem::forget(room);
    for (device, _, _) in devices.iter().chain([&back]) {
        device.shutdown();
    }
    host.shutdown();
}

/// Session F92: a joiner took its place from an answer dated by the answerer's clock. An
/// answerer's clock 950 ms behind read as an answer 950 ms old, and the joiner started that far
/// ahead of the room, and stayed there. An answer to its own request is never older than the
/// request: the joiner is in step, within the round trip, whichever way the clocks are off.
fn a_joiner_off_the_answerers_clock_by(ms: i64) {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    // The members' clocks run `ms` from this device's.
    room.members_clock(ms);
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = until(&engine, |v, _, _| v.playing && v.position.is_some());
    let gap = |view: &RoomView| {
        let here = view_position(view).unwrap();
        let there = room.member_room_position("Mika".into()).unwrap();
        ((here - there) * 1000.0).round() as i64
    };
    let settled = gap(&view);
    thread::sleep(Duration::from_secs(15));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (view, _, _) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let later = gap(&view);
    assert!(
        settled.abs() <= 100 && later.abs() <= 100,
        "the answerer's clock {ms:+} ms off: this room {settled:+} ms from Mika's, {later:+} ms 15 s on"
    );
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F92: an answer to this device's ask, held by a relay through a 30 s outage and
/// heard on the way back, dated by an answerer's clock that stepped back meanwhile: before the
/// ask. Dated at the midpoint of the ask and its hearing it put this room 15 s off the others';
/// dated at the ask, it lands within the round trip. (Held past this device's last 8 asks,
/// about 40 s, it is no answer to this device at all.)
#[test]
fn an_answer_a_relay_held_through_an_outage_is_dated_from_the_ask() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = until(&engine, |v, _, _| v.playing && v.position.is_some());
    // The members' delays as this device has them, before the outage.
    thread::sleep(Duration::from_secs(2));
    // Ren is here all along but answers no one: only Mika's answer comes, 30 s on.
    room.member_answers_none("Ren".into());
    room.answers_late(30_000);
    engine.send(Command::AppPhase {
        phase: kaeri_model::command::AppState::Background { playing: false },
    });
    thread::sleep(Duration::from_millis(300));
    // The answerer's clock steps back 950 ms while the relays hold its answer.
    room.members_clock(-950);
    // Back, this device asks where the room is. Mika's link drops just after she answers:
    // nothing she says later comes before her answer (a body after a later one from the same
    // member gives no place).
    engine.send(Command::AppPhase { phase: kaeri_model::command::AppState::Foreground });
    thread::sleep(Duration::from_millis(300));
    room.member_drops("Mika".into());
    thread::sleep(Duration::from_millis(32_000));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (view, _, _) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let here = view_position(&view).unwrap();
    let there = room.member_room_position("Mika".into()).unwrap();
    let gap = ((here - there) * 1000.0).round() as i64;
    assert!(gap.abs() <= 100, "this room {gap:+} ms from Mika's");
    std::mem::forget(room);
    engine.shutdown();
}

#[test]
fn a_joiner_whose_answerers_clock_is_behind_starts_in_step() {
    a_joiner_off_the_answerers_clock_by(-950);
}

#[test]
fn a_joiner_whose_answerers_clock_is_ahead_starts_in_step() {
    a_joiner_off_the_answerers_clock_by(950);
}

/// Session F88b (t1c's review): the turns counted from each device's own doubt. Ada and Ben
/// joined an empty room together, and Ren came just after, answering no one: both unsure of
/// their place for 12 s with Ren there and not asking, so no turns. The moment Ren left, each
/// was past its turn, and both took a place of their own at once. The turns count from when the room became all
/// unsure: one takes its own place, and the other takes it from its answer.
#[test]
fn devices_long_unsure_take_their_turns_from_when_the_room_became_all_unsure() {
    let host_root = tempfile::tempdir().expect("a temporary directory");
    let host = engine(&host_root);
    let room = Arc::clone(&host).start_fake_room();
    room.add_member("Mika".into());
    let invite = room.invite("Mika".into());
    room.member_leaves("Mika".into());
    let (ada_root, ben_root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (ada, ben) = (engine(&ada_root), engine(&ben_root));
    join_by_link(&ada, &invite, "Ada");
    join_by_link(&ben, &invite, "Ben");
    let mut ids = Vec::new();
    for device in [&ada, &ben] {
        let (_, members, _) = until(device, |_, m, _| {
            m.iter().any(|m| m.name == "Ada") && m.iter().any(|m| m.name == "Ben")
        });
        ids.extend(members.into_iter().find(|m| m.you).map(|m| m.id));
    }
    // Ren comes, before any turn, and answers no one.
    room.add_member("Ren".into());
    room.member_answers_none("Ren".into());
    thread::sleep(Duration::from_secs(12));
    let own = || -> usize {
        ids.iter().map(|id| kaeri_engine::room::testing_self_placings(id)).sum()
    };
    assert_eq!(own(), 0, "a place of their own while Ren was there");
    // Answers between the devices take 1.5 s: two taking their turns at once can't place each
    // other before their own 3 s are up.
    room.device_answers_late(1_500);
    // Ren goes: everyone here is unsure, from now.
    room.member_leaves("Ren".into());
    thread::sleep(Duration::from_secs(20));
    assert_eq!(own(), 1, "{} devices took a place of their own", own());
    std::mem::forget(room);
    ben.shutdown();
    ada.shutdown();
    host.shutdown();
}

/// Session F88c (t1g's review): devices killed, no Leave said, and relaunched within 180 s,
/// counted themselves joiners; the one that stayed, who never read them Left, didn't. Unsure
/// together (three, so none alone answers another), the one that stayed and the first relaunched
/// each put the other first, and both took a place of their own. A joiner says so in its Status:
/// everyone puts the one that stayed first, and only it takes its own place.
#[test]
fn devices_relaunched_without_a_leave_are_joiners_to_everyone() {
    use kaeri_model::command::AppState;
    let host_root = tempfile::tempdir().expect("a temporary directory");
    let host = engine(&host_root);
    let room = Arc::clone(&host).start_fake_room();
    room.add_member("Mika".into());
    room.member_starts("Mika".into(), "9".into(), true);
    let invite = room.invite("Mika".into());
    let roots: Vec<_> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
    let mut devices: Vec<_> = ["Ada", "Ben", "Kai"]
        .iter()
        .zip(&roots)
        .map(|(name, root)| {
            let (device, id) = join_as(root, &room, name);
            (device, id, *name, root)
        })
        .collect();
    room.member_leaves("Mika".into());
    thread::sleep(Duration::from_secs(2));
    // The one that stays is the middle by member id; the first and the last are relaunched.
    devices.sort_by(|a, b| a.1.cmp(&b.1));
    let last = devices.pop().unwrap();
    let stays = devices.pop().unwrap();
    let first = devices.pop().unwrap();
    // Answers between the devices take 1.5 s: two taking their turns at once can't place each
    // other before their own 3 s are up.
    room.device_answers_late(1_500);
    let (asks, answers) = (room.sync_asks(), room.device_answers());
    // Both killed, no Leave said; the one that stays, back from the background, is unsure.
    first.0.end_abruptly();
    last.0.end_abruptly();
    thread::sleep(Duration::from_millis(300));
    stays.0.send(Command::AppPhase { phase: AppState::Background { playing: false } });
    thread::sleep(Duration::from_millis(300));
    stays.0.send(Command::AppPhase { phase: AppState::Foreground });
    // Both relaunched on their data, back by the link: new sessions of the same members.
    let relaunched: Vec<_> = [&first, &last]
        .iter()
        .map(|(_, _, name, root)| {
            let device = engine(root);
            join_by_link(&device, &invite, name);
            device
        })
        .collect();
    let mut ids = vec![stays.1.clone()];
    for device in &relaunched {
        let (_, members, _) = until(device, |_, m, _| m.iter().any(|m| m.you));
        ids.extend(members.into_iter().find(|m| m.you).map(|m| m.id));
    }
    thread::sleep(Duration::from_secs(25));
    let own: usize = ids.iter().map(|id| kaeri_engine::room::testing_self_placings(id)).sum();
    assert_eq!(
        own,
        1,
        "{own} devices took a place of their own ({} asks, {} device answers since)",
        room.sync_asks() - asks,
        room.device_answers() - answers
    );
    std::mem::forget(room);
    for device in relaunched {
        device.shutdown();
    }
    stays.0.shutdown();
    host.shutdown();
}

/// Session F88c (t1c's review), a guard: a joiner was one for 30 s after its Hello, by its own
/// clock and by the others' hearing of it, so two devices could read that mark apart (here a
/// Hello heard 3 s late, as clocks 3 s off would read it). A joiner now says so in its Status,
/// with no time in the rule, and the room settles with one place of its own at most. It can't fail
/// for sure on the time rule: two devices hold no round (one alone with the asker answers it),
/// and with three the mark must fall in a window of a few seconds against each one's tick.
#[test]
fn devices_reading_a_joiners_30_s_mark_apart_take_one_place() {
    use kaeri_model::command::AppState;
    let host_root = tempfile::tempdir().expect("a temporary directory");
    let host = engine(&host_root);
    let room = Arc::clone(&host).start_fake_room();
    room.add_member("Mika".into());
    room.add_member("Ren".into());
    room.member_starts("Mika".into(), "9".into(), true);
    let invite = room.invite("Mika".into());
    let (a_root, b_root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (a, a_id) = join_as(&a_root, &room, "Ada");
    let (b, b_id) = join_as(&b_root, &room, "Ben");
    // The joiner is first by member id.
    let ((j, j_id, j_name), (r, r_id)) =
        if a_id < b_id { ((a, a_id, "Ada"), (b, b_id)) } else { ((b, b_id, "Ben"), (a, a_id)) };
    room.member_answers_none("Ren".into());
    room.member_leaves("Mika".into());
    j.send(Command::Room(RoomCommand::Leave));
    thread::sleep(Duration::from_secs(2));
    // R unsure of its place, with Ren there and not asking: no turns yet.
    r.send(Command::AppPhase { phase: AppState::Background { playing: false } });
    thread::sleep(Duration::from_millis(300));
    r.send(Command::AppPhase { phase: AppState::Foreground });
    thread::sleep(Duration::from_millis(500));
    // J comes back, its Hello heard 3 s after it said it.
    room.device_hellos_late(3_000);
    room.device_answers_late(2_500);
    let (asks, answers) = (room.sync_asks(), room.device_answers());
    join_by_link(&j, &invite, j_name);
    let (_, members, _) = until(&j, |_, m, _| m.iter().any(|m| m.you));
    // J said its Hello just now: its own 30 s mark is 30 s on, R's 33 s on.
    let joined = std::time::Instant::now();
    let j_id = members.into_iter().find(|m| m.you).map(|m| m.id).unwrap_or(j_id);
    // Ren says Hello again, so J knows him too: still no turns.
    room.member_rejoins_with_lost_status("Ren".into());
    // Ren goes 25.5 s after J's Hello: the first turns fall about 31.5 s after it, between J's
    // own 30 s mark and R's.
    thread::sleep(Duration::from_millis(25_500).saturating_sub(joined.elapsed()));
    room.member_leaves("Ren".into());
    thread::sleep(Duration::from_secs(25));
    // Two devices: one takes its own place in its turn, or, alone but for the asker, the one
    // that stayed answers the joiner first and each takes its place from the other's answer
    // (none of its own). Never two, and nobody left asking.
    let own = kaeri_engine::room::testing_self_placings(&j_id)
        + kaeri_engine::room::testing_self_placings(&r_id);
    assert!(
        own <= 1,
        "{own} devices took a place of their own ({} asks, {} device answers since)",
        room.sync_asks() - asks,
        room.device_answers() - answers
    );
    let asked = room.sync_asks();
    thread::sleep(Duration::from_secs(6));
    assert_eq!(room.sync_asks(), asked, "still asking where the room is");
    std::mem::forget(room);
    j.shutdown();
    r.shutdown();
    host.shutdown();
}

/// The absolute seeks the engine sent the player, in order.
fn seeks(read: &[Event]) -> Vec<f64> {
    read.iter()
        .filter_map(|e| match e {
            Event::PlayerOps { ops, .. } => Some(ops),
            _ => None,
        })
        .flatten()
        .filter_map(|op| match op {
            PlayerOp::Seek { seconds, absolute: true } => Some(*seconds),
            _ => None,
        })
        .collect()
}

/// Session F51 (t26): the iPad sought to 700; Android's player stopped paused at 704 and, a
/// paused player, sent no frame there or anywhere: its seat never said Ready, and the room
/// waited 153 s for it. A paused seat off the seek's place is cued there again, and its landing
/// says Ready.
#[test]
fn a_paused_seat_off_a_seeks_place_is_cued_there_and_says_ready() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, read) = until(&engine, |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
    });
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    let property = |name: &str, json: String| {
        let report = PlayerReport::Property { name: name.into(), json };
        assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    };
    assert_eq!(
        engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded }),
        None
    );
    property("duration", "1440.0".into());
    property("pause", "false".into());
    let started = std::time::Instant::now();
    let base = view.position.unwrap_or(0.0);
    let room_now = || base + started.elapsed().as_secs_f64();
    for _ in 0..8 {
        property("time-pos", format!("{:.2}", room_now()));
        thread::sleep(Duration::from_millis(250));
    }
    room.member_seeks("Mika".into(), 700.0);
    let near = |to: f64| (to - 700.0).abs() < 0.5;
    let (view, members, read) = until_from(&engine, (Some(view), members), move |_, _, r| {
        seeks(r).into_iter().any(near)
    });
    // The player stops 4 s past it, paused, and sends nothing more.
    property("time-pos", "704.00".into());
    property("pause", "true".into());
    let first = seeks(&read).len();
    let (view, members, again) = until_from(&engine, (Some(view), members), move |_, _, r| {
        seeks(r).into_iter().any(near)
    });
    assert!(!seeks(&again).is_empty(), "cued once only ({first})");
    assert!(!view.playing, "the room waits for this seat");
    // It lands there, and the room plays on.
    property("seeking", "true".into());
    property("time-pos", "700.00".into());
    property("seeking", "false".into());
    until_from(&engine, (Some(view), members), |v, _, _| {
        v.playing && v.position.is_some_and(|p| (699.0..704.0).contains(&p))
    });
    engine.shutdown();
}

/// F51's review: a paused player cued to a seek's place says that place while it is still
/// seeking, before any frame there. The room's wait isn't over until the seek lands.
#[test]
fn a_paused_seat_still_seeking_to_the_place_is_not_ready_yet() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, read) = until(&engine, |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
    });
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    let property = |name: &str, json: String| {
        let report = PlayerReport::Property { name: name.into(), json };
        assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    };
    assert_eq!(
        engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded }),
        None
    );
    property("duration", "1440.0".into());
    property("pause", "false".into());
    let started = std::time::Instant::now();
    let base = view.position.unwrap_or(0.0);
    let room_now = || base + started.elapsed().as_secs_f64();
    for _ in 0..8 {
        property("time-pos", format!("{:.2}", room_now()));
        thread::sleep(Duration::from_millis(250));
    }
    room.member_seeks("Mika".into(), 700.0);
    let (view, members, _) = until_from(&engine, (Some(view), members), |_, _, r| {
        seeks(r).into_iter().any(|to| (to - 700.0).abs() < 0.5)
    });
    // Paused, it seeks there: its place reads 700 while `seeking` holds, for 2.5 s.
    property("pause", "true".into());
    thread::sleep(Duration::from_millis(300));
    property("seeking", "true".into());
    property("time-pos", "700.00".into());
    thread::sleep(Duration::from_millis(2_500));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (view, members, _) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    assert!(!view.playing, "ready before its first frame at the place");
    // It lands: ready, and the room plays on.
    property("seeking", "false".into());
    until_from(&engine, (Some(view), members), |v, _, _| v.playing);
    engine.shutdown();
}

/// Session F2: "Ada paused at 11:04" twice in every feed, "carried on" twice (the second on a
/// SyncAns 8 s later). A second write of the same change (a pause while paused, a carry-on of
/// a wait already carried on) is said once: only a change of the room's state is a line.
#[test]
fn the_same_change_written_twice_is_said_once() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::CarriedOn));
    let (view, members, _) = until(&engine, |v, _, _| v.playing);
    // Carried on already; Mika carries on again (another device's word of the same).
    room.member_carries_on("Mika".into());
    thread::sleep(Duration::from_millis(500));
    // Mika pauses, then a second pause comes while paused.
    room.member_pauses("Mika".into());
    let (view, members, mut read) =
        until_from(&engine, (Some(view), members), |v, _, _| !v.playing);
    room.member_pauses("Mika".into());
    thread::sleep(Duration::from_millis(800));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (_, _, later) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    read.extend(later);
    let said = lines(&read);
    let paused = said.iter().filter(|k| matches!(k, RoomMessageKind::Paused { .. })).count();
    assert_eq!(paused, 1, "{said:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F12: a seat back from the background said "Ada jumped from 10:05" (the pause before
/// a resume it never heard) where Ada sought from 10:31. A seat that missed writes before a seek
/// doesn't know where it came from: it says no "from" it can't stand behind.
#[test]
fn a_seek_after_writes_this_seat_missed_never_names_a_stale_from() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = until(&engine, |v, _, _| v.playing);
    room.member_pauses("Mika".into());
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| !v.playing);
    let paused_at = view.position.unwrap();
    // In the background: Mika's resume never reaches this seat.
    room.writes_unheard(true);
    room.member_plays("Mika".into());
    thread::sleep(Duration::from_millis(300));
    room.writes_unheard(false);
    thread::sleep(Duration::from_secs(3));
    room.member_seeks("Mika".into(), paused_at + 100.0);
    thread::sleep(Duration::from_millis(800));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (_, _, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let stale: Vec<_> = lines(&read)
        .into_iter()
        .filter(|k| matches!(k, RoomMessageKind::Seeked { from, .. } if (from - paused_at).abs() < 1.0))
        .collect();
    assert!(stale.is_empty(), "said from the pause it last knew: {stale:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F21: a countdown nobody pressed read "Linux put on episode 8" (the device whose count
/// ran out wrote the move); the "Up next: episode 8 for everyone" line already said it.
#[test]
fn up_next_running_out_puts_no_ones_name_on_the_next_episode() {
    let (_root, engine) = staged(FfiRoomScene::UpNext);
    let (_, _, read) = until(&engine, |v, _, r| {
        v.room_episode.as_ref().is_some_and(|e| e.episode == "10")
            && r.iter()
                .any(|e| matches!(e, Event::RoomStarted { episode, .. } if episode == "10"))
    });
    let said = lines(&read);
    assert!(
        !said.iter().any(|k| matches!(k, RoomMessageKind::EpisodeChanged { .. })),
        "a count nobody pressed was said as someone's: {said:?}"
    );
    engine.shutdown();
}

/// Session F21: a member who died (or a ghost) left the list with no line.
#[test]
fn a_member_gone_silent_until_left_is_said_to_have_left() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) =
        until(&engine, |_, m, _| state(m, "Ren") == Some(MemberState::Watching));
    room.member_dies("Ren".into());
    let (_, _, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomMessage(m) if matches!(&m.kind, RoomMessageKind::Left { name } if name == "Ren")))
    });
    assert!(!read.is_empty());
    std::mem::forget(room);
    engine.shutdown();
}

#[test]
fn a_room_is_kept_and_rejoin_comes_back_as_the_same_person() {
    let (_root, engine) = staged(FfiRoomScene::Watching);
    let (view, members, _) = until(&engine, |v, m, _| {
        v.room_episode.as_ref().is_some_and(|e| !e.title.is_empty()) && m.iter().any(|m| m.you)
    });
    let me = members.iter().find(|m| m.you).unwrap().id.clone();
    engine.send(Command::Room(RoomCommand::Leave));
    engine.send(Command::Room(RoomCommand::LoadRecent));
    let room_id = view.room_id.clone();
    let (_, _, read) = until_from(&engine, (Some(view), members), move |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomRecent(rooms) if rooms.iter().any(|x| x.room_id == room_id)))
    });
    let kept = read
        .iter()
        .find_map(|e| match e {
            Event::RoomRecent(rooms) => rooms.first().cloned(),
            _ => None,
        })
        .unwrap();
    assert_eq!(kept.title, "Stardust Wayfarer");
    assert_eq!(kept.names, ["Mika", "Ren"]);
    engine.send(Command::Room(RoomCommand::Rejoin { room_id: kept.room_id.clone() }));
    let (_, members, _) = until(&engine, |_, m, r| {
        r.iter().any(|e| matches!(e, Event::RoomJoined(_))) && m.iter().any(|m| m.you)
    });
    assert_eq!(members.iter().find(|m| m.you).unwrap().id, me, "the same identity key");
    engine.send(Command::Room(RoomCommand::ForgetRoom { room_id: kept.room_id }));
    engine.shutdown();
}

#[test]
fn the_background_says_player_closed_once_and_the_foreground_comes_back() {
    use kaeri_model::command::AppState;
    let (_root, engine) = staged(FfiRoomScene::Watching);
    let (view, members, _) =
        until(&engine, |v, m, _| v.playing && state(m, "Ada") == Some(MemberState::Watching));
    engine.send(Command::AppPhase { phase: AppState::Background { playing: false } });
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, m, r| {
        r.iter().any(|e| matches!(e, Event::RoomFlushed))
            && m.iter().any(|m| m.you && m.state == MemberState::PlayerClosed && m.background)
    });
    assert!(read.iter().any(|e| matches!(e, Event::RoomFlushed)));
    engine.send(Command::AppPhase { phase: AppState::Foreground });
    let (_, members, _) = until_from(&engine, (Some(view), members), |_, m, _| {
        m.iter().any(|m| m.you && !m.background && m.state != MemberState::PlayerClosed)
    });
    assert_ne!(state(&members, "Ada"), Some(MemberState::PlayerClosed));
    engine.shutdown();
}

#[test]
fn a_look_that_fails_never_leaves_the_room_youre_in() {
    // Linux: a failed PeekInvite sent RoomLeft(Unreachable), and the apps tore down the room
    // this device was in. A look fails as a look.
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = until(&engine, |v, _, _| v.link.is_some());
    let link = view.link.clone().unwrap();

    // Text that is no invite.
    engine.send(Command::Room(RoomCommand::PeekInvite { invite: "hello".into() }));
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomLookFailed { .. }))
    });
    let failed = read.iter().find_map(|e| match e {
        Event::RoomLookFailed { invite, why, .. } => Some((invite.clone(), why.clone())),
        _ => None,
    });
    assert!(
        matches!(&failed, Some((Some(i), Some(RoomLeftWhy::Failed { .. }))) if i == "hello"),
        "{failed:?}"
    );

    // An invite whose relays don't answer.
    room.unreachable(true);
    engine.send(Command::Room(RoomCommand::PeekInvite { invite: link.clone() }));
    let (_, _, later) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomLookFailed { .. }))
    });
    let failed = later.iter().find_map(|e| match e {
        Event::RoomLookFailed { invite, why, room_id, .. } => {
            Some((invite.clone(), why.clone(), room_id.clone()))
        }
        _ => None,
    });
    assert!(
        matches!(&failed, Some((Some(i), Some(RoomLeftWhy::Unreachable), id)) if *i == link && !id.is_empty()),
        "{failed:?}"
    );
    let left: Vec<_> =
        read.iter().chain(&later).filter(|e| matches!(e, Event::RoomLeft { .. })).collect();
    assert!(left.is_empty(), "{left:?}");
    // Its relays answer again: in one process, the fake network outlives this test.
    room.unreachable(false);
    engine.shutdown();
}

#[test]
fn a_glimpse_names_the_invite_it_answers() {
    // Android's review: a slow answer for invite A must not stand in for invite B's, so the
    // glimpse carries the invite it was asked for, as the look's failure does.
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    let invite = room.invite("Mika".into());
    engine.send(Command::Room(RoomCommand::PeekInvite { invite: invite.clone() }));
    // No room joined here: no view to wait from.
    let (_, _, read) =
        until_from(&engine, (Some(RoomView::default()), Vec::new()), |_, _, r| {
            r.iter().any(|e| matches!(e, Event::RoomGlimpse(_)))
        });
    let glimpse = read.iter().find_map(|e| match e {
        Event::RoomGlimpse(g) => Some(g.clone()),
        _ => None,
    });
    assert_eq!(glimpse.and_then(|g| g.invite), Some(invite));
    engine.shutdown();
}

#[test]
fn settings_edit_the_spare_relays_and_show_made_up_hosts_in_testing_builds() {
    // Apple's Settings ▸ Relays: the board draws × on the spares, and shots never show real
    // relay hosts.
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let relays = |engine: &Arc<FfiEngine>, command: RoomCommand| {
        engine.send(Command::Room(command));
        let (_, _, read) =
            until_from(engine, (Some(RoomView::default()), Vec::new()), |_, _, r| {
                r.iter().any(|e| matches!(e, Event::RoomRelays(_)))
            });
        read.into_iter()
            .find_map(|e| match e {
                Event::RoomRelays(r) => Some(r),
                _ => None,
            })
            .unwrap()
    };
    let shown = relays(&engine, RoomCommand::LoadRelays);
    let all = shown.defaults.iter().chain(&shown.spares).chain(&shown.default_spares);
    assert!(all.clone().all(|r| r.ends_with(".example")), "{shown:?}");
    assert_eq!(shown.spares, shown.default_spares);
    assert_eq!(shown.spares.len(), 3);

    // × on the first spare: the rest stay, in order.
    let rest = shown.spares[1..].to_vec();
    let edited = relays(&engine, RoomCommand::SetSpareRelays { relays: rest.clone() });
    assert_eq!(edited.spares, rest);
    let file =
        std::fs::read_to_string(root.path().join("config/config.toml")).unwrap_or_default();
    assert!(
        file.contains("spare_relays") && file.contains(&rest[0]),
        "kept in the file: {file}"
    );
    // None left, then the built-in ones put back.
    let none = relays(&engine, RoomCommand::SetSpareRelays { relays: Vec::new() });
    assert!(none.spares.is_empty(), "{none:?}");
    let back =
        relays(&engine, RoomCommand::SetSpareRelays { relays: none.default_spares.clone() });
    assert_eq!(back.spares, back.default_spares);
    engine.shutdown();
}

#[test]
fn a_room_with_no_episode_says_so_in_your_language() {
    // Neon: the reason was English text, outside the catalogue.
    let root = tempfile::tempdir().unwrap();
    let engine = engine(&root);
    engine.send(Command::Room(RoomCommand::Lobby {
        invite: None,
        name: Some("Ada".into()),
        pick: None,
        anyway: false,
    }));
    let started = std::time::Instant::now();
    let reason = loop {
        assert!(started.elapsed() < PATIENCE, "no RoomLeft");
        let batch = futures::executor::block_on(engine.next_events());
        if let Some(Event::RoomLeft { why: RoomLeftWhy::Failed { reason } }) =
            batch.into_iter().find(|e| matches!(e, Event::RoomLeft { .. }))
        {
            break reason;
        }
    };
    assert_eq!(reason, kaeri_model::Msg::RoomNeedsEpisode);
    engine.shutdown();
}

/// The `start` a play's file was loaded with, from the events read.
fn load_start(read: &[Event]) -> Option<Option<String>> {
    read.iter().find_map(|e| match e {
        Event::PlayerOps { ops, .. } => ops.iter().find_map(|op| match op {
            PlayerOp::Load { options, .. } => {
                Some(options.iter().find(|o| o.name == "start").map(|o| o.value.clone()))
            }
            _ => None,
        }),
        _ => None,
    })
}

#[test]
fn in_a_room_a_play_opens_at_the_rooms_place_never_your_own() {
    // Linux: a source chosen in a room opened at this device's private resume point. In a room,
    // every play opens at the room's place, or at the start before play.
    for scene in [FfiRoomScene::BeforePlay, FfiRoomScene::Paused] {
        let root = tempfile::tempdir().expect("a temporary directory");
        {
            std::fs::create_dir_all(root.path().join("data")).unwrap();
            let store = kaeri_store::Store::open(root.path().join("data/kaeri.db")).unwrap();
            let left = kaeri_store::WatchEvent {
                duration_secs: Some(1_440.0),
                watched_secs: 600.0,
                ..kaeri_store::WatchEvent::new(
                    kaeri_core::ids::AnilistId::new(900_001),
                    "9",
                    600.0,
                )
            };
            store.record_event(&left).unwrap();
        }
        let engine = engine(&root);
        let room = Arc::clone(&engine).start_fake_room();
        assert!(room.stage(scene), "{scene:?} staged");
        std::mem::forget(room);
        let (view, members, read) = until(&engine, |v, _, r| {
            v.room_episode.is_some() && r.iter().any(|e| matches!(e, Event::RoomStarted { .. }))
        });
        let place = view.position.filter(|p| *p > 0.5);
        assert_eq!(place.is_some(), scene == FfiRoomScene::Paused, "{view:?}");
        play_like_the_app(&engine, &read);
        let (_, _, read) =
            until_from(&engine, (Some(view), members), |_, _, r| load_start(r).is_some());
        let start = load_start(&read).unwrap();
        match place {
            None => assert_eq!(start, None, "{scene:?}: from the start"),
            Some(place) => {
                let at: f64 = start.expect("at the room's place").parse().unwrap();
                assert!((at - place).abs() < 1.0, "{scene:?}: {at} for {place}");
            }
        }
        engine.shutdown();
    }
}

/// Linux review: Edit relays with nothing a room can use would send the room an empty list and
/// cut it off. It changes nothing, and the app is told the room as it stands.
#[test]
fn edit_relays_with_no_usable_relay_changes_nothing() {
    let (_root, engine) = staged(FfiRoomScene::Watching);
    let (view, members, _) = until(&engine, |v, _, _| v.playing && v.link.is_some());
    let before = view.link.clone();
    let mut seen = (Some(view), members);
    for (i, relays) in
        [vec![], vec!["https://web.example".to_owned(), " ".to_owned()]].into_iter().enumerate()
    {
        engine.send(Command::Room(RoomCommand::EditRelays { relays }));
        // A line after it, then the room told again: whatever the edit did is in that view.
        let mark = format!("after {i}");
        engine.send(Command::Room(RoomCommand::Say { text: mark.clone() }));
        let (view, members, _) = until_from(&engine, seen, move |_, _, events| {
            let said = events.iter().position(|e| {
                matches!(e, Event::RoomChat(c) if c.lines.iter().any(|l| matches!(
                    &l.body,
                    kaeri_model::room::RoomChatBody::Said { text } if *text == mark
                )))
            });
            said.is_some_and(|at| events[at..].iter().any(|e| matches!(e, Event::RoomState(_))))
        });
        assert_eq!(view.link, before, "edit {i} changed the room's relays");
        seen = (Some(view), members);
    }
    engine.shutdown();
}

/// Session D2 (F28): several Up next counts ended together, and each device's move on was a
/// line in the feed: "You put on episode 10", then "Mika put on episode 10". A write that only
/// repeats the move says nothing; a pick of another episode still does.
#[test]
fn counts_ending_together_put_the_next_episode_on_once() {
    fn put_on(events: &[Event], episode: &str) -> Option<usize> {
        events.iter().rev().find_map(|e| match e {
            Event::RoomChat(c) => Some(
                c.lines
                    .iter()
                    .filter(|l| matches!(
                        &l.body,
                        kaeri_model::room::RoomChatBody::Room { message }
                            if matches!(&message.kind, RoomMessageKind::EpisodeChanged { episode: e, .. } if e == episode)
                    ))
                    .count(),
            ),
            _ => None,
        })
    }
    fn said(events: &[Event], text: &str) -> bool {
        events.iter().any(|e| {
            matches!(e, Event::RoomChat(c) if c.lines.iter().any(|l| matches!(
                &l.body,
                kaeri_model::room::RoomChatBody::Said { text: t } if t == text
            )))
        })
    }
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::UpNext));
    // The count ends here: this device moves the room on.
    let (view, members, _) = until(&engine, |_, _, events| {
        events
            .iter()
            .any(|e| matches!(e, Event::RoomStarted { episode, .. } if episode == "10"))
    });
    // Mika's count ended too, a moment later: the same move again, a seq on.
    room.member_moves_on("Mika".into(), "10".into());
    room.member_says("Mika".into(), "after the move".into());
    let (view, members, events) = until_from(&engine, (Some(view), members), |_, _, events| {
        said(events, "after the move")
    });
    // Neither move is a line: the count ran out, nobody put the episode on (F21), and "Up
    // next: episode 10 for everyone" said it. Only once (F28) either way.
    assert_eq!(put_on(&events, "10"), Some(0), "no one's name on a count that ran out");
    // Picking another episode is a line of its own.
    room.member_starts("Mika".into(), "11".into(), true);
    let (_, _, events) = until_from(&engine, (Some(view), members), |_, _, events| {
        put_on(events, "11") == Some(1)
    });
    assert_eq!(put_on(&events, "10"), Some(0));
    engine.shutdown();
}

/// Session F5's setup: a fake room on an idle engine of its own (so it outlives the device's
/// launches), Mika in it watching, and Ada joined from a first engine on `root`'s data, the room
/// kept and stamped alive there. The host engine, the room, the first engine.
fn ada_in_a_kept_room(
    root: &tempfile::TempDir,
) -> (Arc<FfiEngine>, Arc<kaeri_ffi::FfiFakeRoom>, Arc<FfiEngine>) {
    let host_root = tempfile::tempdir().expect("a temporary directory");
    let host = engine(&host_root);
    std::mem::forget(host_root);
    let room = Arc::clone(&host).start_fake_room();
    room.add_member("Mika".into());
    room.member_starts("Mika".into(), "9".into(), true);
    let first = engine(root);
    first.send(Command::Room(RoomCommand::Lobby {
        invite: Some(room.invite("Mika".into())),
        name: Some("Ada".into()),
        pick: None,
        anyway: true,
    }));
    until(&first, |_, _, r| r.iter().any(|e| matches!(e, Event::RoomJoined(_))));
    assert!(wait_for(|| marked(root).len() == 1), "the room is kept as one Ada is in");
    (host, room, first)
}

/// The kept rooms marked as this device's, by id, as the data on `root` has them.
fn marked(root: &tempfile::TempDir) -> Vec<String> {
    kept(root).seated_rooms().unwrap().into_iter().map(|(r, _)| r.room_id).collect()
}

fn kept(root: &tempfile::TempDir) -> kaeri_store::Store {
    kaeri_store::Store::open(root.path().join("data").join("kaeri.db")).expect("the store")
}

/// Whether `holds` comes true within 15 s.
fn wait_for(holds: impl Fn() -> bool) -> bool {
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while !holds() {
        if std::time::Instant::now() > deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(100));
    }
    true
}

/// Session F5: a launch the system ended (killed from the switcher) stayed in the room as a
/// ghost, Reconnecting for minutes. Launched again and not back in the room, the device tells
/// the room it left once the room's stamp has lapsed: the others see it Left.
#[test]
fn a_seat_the_system_ended_reads_left_for_the_others_at_the_next_launch() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let (host, room, first) = ada_in_a_kept_room(&root);
    let ada = room.device_member_id().expect("Ada is in the room");
    // The system ends the app: no Leave.
    first.end_abruptly();
    assert!(!room.member_sees_left("Mika".into(), ada.clone()), "nothing said yet");
    // Launched again, and not back in the room.
    let second = engine(&root);
    assert!(
        wait_for(|| room.member_sees_left("Mika".into(), ada.clone())),
        "Mika still sees Ada in the room"
    );
    assert!(wait_for(|| marked(&root).is_empty()), "the room is kept as left");
    second.shutdown();
    std::mem::forget(room);
    host.shutdown();
}

/// Session F62: the engine going without a quit (the system ending the app) closed the room
/// task's channels, and the task took that for a quit: it said Leave and cleared the mark, so
/// F5's farewell never ran. Racing the runtime's end, it did so only sometimes. Channels that
/// close are a crash's: the mark stays and nothing is said.
#[test]
fn a_room_task_whose_engine_is_gone_keeps_its_mark_and_says_nothing() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let (host, room, first) = ada_in_a_kept_room(&root);
    let ada = room.device_member_id().expect("Ada is in the room");
    first.lose_room();
    let until = std::time::Instant::now() + Duration::from_secs(3);
    while std::time::Instant::now() < until {
        assert!(!room.member_sees_left("Mika".into(), ada.clone()), "Ada said Leave");
        assert_eq!(marked(&root).len(), 1, "the mark went");
        thread::sleep(Duration::from_millis(100));
    }
    first.end_abruptly();
    std::mem::forget(room);
    host.shutdown();
}

/// Session F62: a quit says Leave itself, before the runtime goes, and the mark goes with it.
#[test]
fn a_quit_tells_the_room_this_device_left() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let (host, room, first) = ada_in_a_kept_room(&root);
    let ada = room.device_member_id().expect("Ada is in the room");
    first.shutdown();
    assert!(marked(&root).is_empty(), "the room is kept as left");
    assert!(
        wait_for(|| room.member_sees_left("Mika".into(), ada.clone())),
        "Mika still sees Ada in the room"
    );
    std::mem::forget(room);
    host.shutdown();
}

/// F5's review: another launch on the same data (the terminal app beside the desktop one, a
/// second Fixtures build) while this one is in the room says nothing: the room is alive here.
#[test]
fn another_launch_on_the_same_data_leaves_a_live_seat_alone() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let (host, room, first) = ada_in_a_kept_room(&root);
    let ada = room.device_member_id().expect("Ada is in the room");
    let second = engine(&root);
    // Twice the time a lapsed stamp takes to be told, and more, watched all along: a Leave sent
    // would read Left until the live member's next word brings it back.
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while std::time::Instant::now() < until {
        assert!(
            !room.member_sees_left("Mika".into(), ada.clone()),
            "a live member read as Left"
        );
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(marked(&root).len(), 1, "still in it");
    second.shutdown();
    first.shutdown();
    std::mem::forget(room);
    host.shutdown();
}

/// F5's review: a stamp older than the backstop (10 minutes) is a room whose others read Left
/// already: the mark just goes, and nothing is said to the room.
#[test]
fn a_room_left_past_the_backstop_is_let_go_without_a_word() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let (host, room, first) = ada_in_a_kept_room(&root);
    let ada = room.device_member_id().expect("Ada is in the room");
    first.end_abruptly();
    let id = marked(&root).pop().unwrap();
    let now =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()
            as i64;
    kept(&root).room_alive(&id, now - 11 * 60_000).unwrap();
    let second = engine(&root);
    assert!(wait_for(|| marked(&root).is_empty()), "the mark goes");
    thread::sleep(Duration::from_secs(3));
    assert!(!room.member_sees_left("Mika".into(), ada), "the room was told");
    second.shutdown();
    std::mem::forget(room);
    host.shutdown();
}

/// F5's review: a new invite rekeys the room, and the kept row goes by the key's room id: the old
/// row isn't left marked beside the new one.
#[test]
fn a_rekeyed_room_is_marked_once() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let (host, room, first) = ada_in_a_kept_room(&root);
    let old = marked(&root).pop().unwrap();
    first.send(Command::Room(RoomCommand::NewInvite));
    assert!(
        wait_for(|| marked(&root).iter().any(|id| *id != old)),
        "the rekeyed room is kept: {:?}",
        marked(&root)
    );
    thread::sleep(Duration::from_secs(2));
    assert_eq!(marked(&root).len(), 1, "{:?}", marked(&root));
    first.shutdown();
    std::mem::forget(room);
    host.shutdown();
}

/// F5's review: the app rejoins its kept room straight after launch, while the farewell waits:
/// the goodbye is called off and stamped over, and the others never read Ada as Left.
#[test]
fn a_rejoin_at_launch_calls_the_goodbye_off() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let (host, room, first) = ada_in_a_kept_room(&root);
    let ada = room.device_member_id().expect("Ada is in the room");
    let id = marked(&root).pop().unwrap();
    first.end_abruptly();
    let second = engine(&root);
    second.send(Command::Room(RoomCommand::Rejoin { room_id: id }));
    // Past the time a lapsed stamp takes to be told, watched all along.
    let until = std::time::Instant::now() + Duration::from_secs(8);
    while std::time::Instant::now() < until {
        assert!(!room.member_sees_left("Mika".into(), ada.clone()), "Ada read as Left");
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(marked(&root).len(), 1, "back in it");
    second.shutdown();
    std::mem::forget(room);
    host.shutdown();
}

/// Session F40: a player that fell behind read "Behind, 4 s behind" all through a pause, where
/// nobody is behind. The pause ends it; after the resume it comes back only if the player is
/// still more than 3 s behind, once it has been for a while of play again.
#[test]
fn behind_ends_in_a_paused_room_and_comes_back_after_the_resume_if_still_behind() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, playback) = seat_a_player(&engine);
    let ada = |m: &[RoomMember]| m.iter().find(|m| m.you).cloned().expect("your row");

    // The player plays 3.5 s behind the room's place, as Mika's room has it (under the 5 s that
    // moves a player on), and stands still while it is paused.
    let paused = Arc::new(AtomicBool::new(false));
    let stop = Arc::new(AtomicBool::new(false));
    let reporter = {
        let (engine, room) = (Arc::clone(&engine), Arc::clone(&room));
        let (paused, stop) = (Arc::clone(&paused), Arc::clone(&stop));
        thread::spawn(move || {
            let report = |name: &str, json: String| {
                let report = PlayerReport::Property { name: name.into(), json };
                engine.send(Command::PlayerReport { playback, report });
            };
            let mut was_paused = false;
            while !stop.load(Ordering::SeqCst) {
                let now_paused = paused.load(Ordering::SeqCst);
                if now_paused != was_paused {
                    report("pause", now_paused.to_string());
                    was_paused = now_paused;
                }
                if let Some(place) = room.member_room_position("Mika".into()) {
                    report("time-pos", format!("{:.2}", (place - 3.5).max(0.0)));
                }
                thread::sleep(Duration::from_millis(250));
            }
        })
    };

    let (view, members, _) = until_from(&engine, (Some(view), members), |_, m, _| {
        let you = m.iter().find(|m| m.you);
        you.is_some_and(|y| y.state == MemberState::Behind && y.behind_s.is_some())
    });

    // The room pauses: nobody is behind a paused room.
    paused.store(true, Ordering::SeqCst);
    room.member_pauses("Mika".into());
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, m, _| {
        !v.playing && m.iter().any(|m| m.you && m.state != MemberState::Behind)
    });
    let you = ada(&members);
    assert_eq!(you.state, MemberState::Paused, "{you:?}");
    assert_eq!(you.behind_s, None, "{you:?}");
    thread::sleep(Duration::from_secs(2));

    // Played again, still 3.5 s behind: Behind again, after a while of play, not at once (nor
    // already back while paused, which would end this wait at once).
    paused.store(false, Ordering::SeqCst);
    let resumed = std::time::Instant::now();
    room.member_plays("Mika".into());
    let (_, members, _) = until_from(&engine, (Some(view), members), |v, m, _| {
        v.playing && m.iter().any(|m| m.you && m.state == MemberState::Behind)
    });
    assert!(
        resumed.elapsed() >= Duration::from_secs(3),
        "Behind at once: {:?}",
        resumed.elapsed()
    );
    assert!(ada(&members).behind_s.is_some());

    stop.store(true, Ordering::SeqCst);
    reporter.join().unwrap();
    std::mem::forget(room);
    engine.shutdown();
}

/// t16's lead (b): at an episode's end the starter sat on the last frame with no Up next. Read
/// with session F20: after a wait (Mika's seek), Ren came back on his player not ready, and the
/// Status that would have made him ready was lost. This seat held the room for Ren, alone, and
/// a held room never counts Up next. The wait was over: the room plays on, counts and rolls on.
#[test]
fn a_rejoiner_whose_ready_status_is_lost_never_stops_up_next() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, read) = until(&engine, |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
    });
    // A wait: Mika seeks. No player is seated here yet, so this device is ready at once; Ren
    // readies by himself. The room plays again: the wait is over.
    room.member_seeks("Mika".into(), 1425.0);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.playing && v.waiting.is_empty() && v.position.is_some_and(|p| p >= 1425.0)
    });
    // Ren comes back not ready, and the Status that would make him ready never arrives.
    room.member_rejoins_with_lost_status("Ren".into());
    thread::sleep(Duration::from_millis(500));
    // The app opens its player at the room's place, as on RoomStarted.
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    let report =
        |report| assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    report(PlayerReport::FileLoaded);
    let property = |name: &str, json: &str| {
        report(PlayerReport::Property { name: name.into(), json: json.into() })
    };
    property("duration", "1440.0");
    property("pause", "false");
    let (view, members) = if read.iter().any(|e| lists(e, "10")) {
        (view, members)
    } else {
        let (view, members, _) = until_from(&engine, (Some(view), members), |_, _, r| {
            r.iter().any(|e| lists(e, "10"))
        });
        (view, members)
    };
    // The episode's end: everyone's Up next point, this device's at its file's end, played to.
    room.member_reaches_up_next("Mika".into());
    room.member_reaches_up_next("Ren".into());
    play_to_the_end(&engine, playback, &view);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.up_next.as_ref().is_some_and(|u| u.ends_at_ms.is_some())
    });
    assert!(view.waiting.is_empty(), "held for {:?}", view.waiting);
    let (_, _, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { episode, .. } if episode == "10"))
    });
    assert!(
        read.iter()
            .any(|e| matches!(e, Event::RoomStarted { kind: RoomStartKind::MoveOn, .. })),
        "{read:?}"
    );
    std::mem::forget(room);
    engine.shutdown();
}

/// Start a room alone from a playing player on episode 9, and wait for it to play.
fn a_room_of_your_own(
    engine: &Arc<FfiEngine>,
) -> (RoomView, Vec<RoomMember>, kaeri_model::playback::PlaybackId) {
    let id = kaeri_core::ids::AnilistId::new(900_001);
    engine.send(Command::Play {
        id,
        episode: "9".into(),
        from_start: false,
        translation: None,
    });
    let read = before_the_room(engine, |e| loads(e).is_some());
    let playback = read.iter().find_map(loads).unwrap();
    let report =
        |report| assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    report(PlayerReport::FileLoaded);
    let property = |name: &str, json: &str| {
        report(PlayerReport::Property { name: name.into(), json: json.into() })
    };
    property("duration", "1440.0");
    property("pause", "false");
    property("time-pos", "620.0");
    engine.send(Command::Room(RoomCommand::Lobby {
        invite: None,
        name: Some("Ada".into()),
        pick: Some(RoomEpisode { id, episode: "9".into() }),
        anyway: false,
    }));
    let (view, members, _) = until(engine, |v, _, _| v.playing);
    (view, members, playback)
}

/// This device's own row, as `members` has it.
fn your_row(members: &[RoomMember]) -> Option<MemberState> {
    members.iter().find(|m| m.you).map(|m| m.state)
}

/// Session F67: Android started a room alone, all three relays up, and read "You, Reconnecting"
/// the whole time, asking the room where it was every 5 s. Its relays said none up after its
/// Hello (a pool's first word while its sockets open), then all three: taken for a return after
/// an outage, the place went in doubt, and no one was there to answer.
#[test]
fn a_room_started_alone_as_the_relays_open_is_in_step_from_the_start() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    room.relays_open_like_a_pool();
    let (view, members, _) = a_room_of_your_own(&engine);
    // Past the 5 s between asks, watched all along: the room's view comes every moment.
    let started = std::time::Instant::now();
    let (_, members, read) = until_from(&engine, (Some(view), members), move |_, m, _| {
        your_row(m) == Some(MemberState::Reconnecting)
            || started.elapsed() > Duration::from_secs(7)
    });
    let lost = read.iter().any(|e| {
        matches!(e, Event::RoomMembers(m) if your_row(m) == Some(MemberState::Reconnecting))
    });
    assert!(!lost, "alone, and lost, {:?} in", started.elapsed());
    assert_ne!(your_row(&members), Some(MemberState::Reconnecting));
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F67's other side: a device alone back on a relay after none asks where the room is,
/// and nobody else can say. Its ask unanswered, it is the room: in step again, not Reconnecting
/// for good.
#[test]
fn a_device_alone_back_on_a_relay_finds_its_place_itself() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    let (view, members, _) = a_room_of_your_own(&engine);
    room.relays_down_everywhere(true);
    thread::sleep(Duration::from_millis(500));
    room.relays_down_everywhere(false);
    let (view, members, _) = until_from(&engine, (Some(view), members), |_, m, _| {
        your_row(m) == Some(MemberState::Reconnecting)
    });
    // Its own ask goes unanswered: within the next ask's time it is the room again.
    let (_, members, _) = until_from(&engine, (Some(view), members), |_, m, _| {
        your_row(m).is_some_and(|s| s != MemberState::Reconnecting)
    });
    assert_eq!(your_row(&members), Some(MemberState::Watching));
    std::mem::forget(room);
    engine.shutdown();
}

/// t16's lead (b), plain: this device starts the room from its playing player, alone, and its
/// file plays to the end. Up next counts and the room rolls on, never the last frame for good.
#[test]
fn a_room_started_alone_rolls_on_at_the_episodes_end() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    let id = kaeri_core::ids::AnilistId::new(900_001);
    engine.send(Command::Play {
        id,
        episode: "9".into(),
        from_start: false,
        translation: None,
    });
    let read = before_the_room(&engine, |e| loads(e).is_some());
    let playback = read.iter().find_map(loads).unwrap();
    let report =
        |report| assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    report(PlayerReport::FileLoaded);
    let property = |name: &str, json: &str| {
        report(PlayerReport::Property { name: name.into(), json: json.into() })
    };
    property("duration", "1440.0");
    property("pause", "false");
    property("time-pos", "1428.0");
    // The player knows the episode after this one (its menu lists it) before the room starts.
    if !read.iter().any(|e| lists(e, "10")) {
        before_the_room(&engine, |e| lists(e, "10"));
    }
    engine.send(Command::Room(RoomCommand::Lobby {
        invite: None,
        name: Some("Ada".into()),
        pick: Some(RoomEpisode { id, episode: "9".into() }),
        anyway: false,
    }));
    let (view, members, _) = until(&engine, |v, _, _| v.playing);
    play_to_the_end(&engine, playback, &view);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.up_next.as_ref().is_some_and(|u| u.ends_at_ms.is_some())
    });
    let (_, _, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { episode, .. } if episode == "10"))
    });
    assert!(
        read.iter()
            .any(|e| matches!(e, Event::RoomStarted { kind: RoomStartKind::MoveOn, .. })),
        "{read:?}"
    );
    std::mem::forget(room);
    engine.shutdown();
}

/// The player plays from the room's place in `view` to its file's end (1440 s) as a real one
/// does, its place following the clock, and says `end-file`.
fn play_to_the_end(
    engine: &Arc<FfiEngine>,
    playback: kaeri_model::playback::PlaybackId,
    view: &RoomView,
) {
    let now_ms =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()
            as i64;
    let from =
        view.position.unwrap_or(0.0) + (now_ms - view.position_at_ms).max(0) as f64 / 1000.0;
    let started = std::time::Instant::now();
    loop {
        let pos = (from + started.elapsed().as_secs_f64()).min(1439.9);
        let report =
            PlayerReport::Property { name: "time-pos".into(), json: format!("{pos:.2}") };
        assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
        if pos >= 1439.9 {
            break;
        }
        thread::sleep(Duration::from_millis(250));
    }
    let report = PlayerReport::Ended { reason: kaeri_model::hosted::PlayerEnd::Eof };
    assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
}

/// F56 (R1 step 12): the room rolled on to the next episode, and as its playback started each
/// engine offered the player its own Up next card ("auto, from near the end, 10 s"). The
/// player still held the last episode's place near its end, counted down at once and pressed
/// Play next: the room counted Up next and skipped the new episode for everyone. In a room the
/// player's own card never shows, and the new episode counts down only near its own end.
#[test]
fn a_rolled_on_episode_is_never_counted_down_from_the_last_ones_end() {
    // An Up next card for `to`: a player outside a room had its own before the room started.
    fn card(e: &Event, to: kaeri_model::playback::PlaybackId) -> bool {
        matches!(e, Event::PlayerUi { playback, ui: kaeri_model::hosted::PlayerUi::UpNext { .. } }
            if *playback == to)
    }
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    let id = kaeri_core::ids::AnilistId::new(900_001);
    engine.send(Command::Play {
        id,
        episode: "9".into(),
        from_start: false,
        translation: None,
    });
    let read = before_the_room(&engine, |e| loads(e).is_some());
    let playback = read.iter().find_map(loads).unwrap();
    let report =
        |report| assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    report(PlayerReport::FileLoaded);
    report(PlayerReport::Property { name: "duration".into(), json: "1440.0".into() });
    report(PlayerReport::Property { name: "pause".into(), json: "false".into() });
    report(PlayerReport::Property { name: "time-pos".into(), json: "1428.0".into() });
    if !read.iter().any(|e| lists(e, "10")) {
        before_the_room(&engine, |e| lists(e, "10"));
    }
    engine.send(Command::Room(RoomCommand::Lobby {
        invite: None,
        name: Some("Ada".into()),
        pick: Some(RoomEpisode { id, episode: "9".into() }),
        anyway: false,
    }));
    let (view, members, mut all) = until(&engine, |v, _, _| v.playing);
    play_to_the_end(&engine, playback, &view);
    // The room rolls everyone on to 10; the app opens it, as on RoomStarted.
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { episode, .. } if episode == "10"))
    });
    play_like_the_app(&engine, &read);
    all.extend(read);
    let (view, members, read) = until_from(&engine, (Some(view), members), move |_, _, r| {
        r.iter().any(|e| loads(e).is_some_and(|p| p != playback))
    });
    let next = read.iter().filter_map(loads).find(|p| *p != playback).unwrap();
    let started = std::time::Instant::now();
    // Up to 6 s for an Up next card; a player still at the last episode's end that gets one
    // presses Play next when its countdown runs out at once.
    let (view, members, early) = until_from(&engine, (Some(view), members), move |_, _, r| {
        r.iter().any(|e| card(e, next)) || started.elapsed() > Duration::from_secs(6)
    });
    let offered = read.iter().chain(&early).any(|e| card(e, next));
    all.extend(read);
    all.extend(early);
    if offered {
        engine.send(Command::Player(PlayerCommand::PlayNext));
    }
    let report = |report| {
        assert_eq!(engine.send(Command::PlayerReport { playback: next, report }), None)
    };
    report(PlayerReport::FileLoaded);
    report(PlayerReport::Property { name: "duration".into(), json: "1440.0".into() });
    report(PlayerReport::Property { name: "pause".into(), json: "false".into() });
    report(PlayerReport::Property { name: "time-pos".into(), json: "6.0".into() });
    // Long enough for a count to start and run out: the room stays on 10, counting nothing.
    let watched = std::time::Instant::now();
    let (view, _, later) = until_from(&engine, (Some(view), members), move |v, _, _| {
        v.up_next.is_some() || watched.elapsed() > Duration::from_secs(14)
    });
    let skipped = later
        .iter()
        .any(|e| matches!(e, Event::RoomStarted { episode, .. } if episode == "11"));
    all.extend(later);
    // Up next's count put the next episode on, not a person (F21); and nobody put on another.
    let said = lines(&all);
    assert!(
        !said.iter().any(|k| matches!(k, RoomMessageKind::EpisodeChanged { .. })),
        "an episode put on by a person: {said:?}"
    );
    assert!(
        !said
            .iter()
            .any(|k| matches!(k, RoomMessageKind::UpNext { episode } if episode == "11")),
        "Up next counted for episode 11: {said:?}"
    );
    assert!(view.up_next.is_none(), "Up next counted at the new episode's start: {view:?}");
    assert!(!skipped, "the room skipped episode 10");
    assert!(!offered, "the player was offered its own Up next in a room");
    std::mem::forget(room);
    engine.shutdown();
}

/// F43 (R1): paused, Ada sought 4 s on with the controls and then back to where the room had
/// paused. That place was among the room's last places, so the seek back read as an echo of
/// it: nothing written, and Ada out of step with no sign. A seek asked for in the app's own
/// controls is the viewer's, wherever it lands.
#[test]
fn a_controls_seek_back_to_a_recent_room_place_is_still_the_viewers() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, playback) = seat_a_player(&engine);
    let property = |name: &str, json: String| {
        let report = PlayerReport::Property { name: name.into(), json };
        assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    };
    let started = std::time::Instant::now();
    let base = view.position.unwrap_or(0.0);
    for _ in 0..8 {
        property("time-pos", format!("{:.2}", base + started.elapsed().as_secs_f64()));
        thread::sleep(Duration::from_millis(250));
    }
    // Mika pauses; the player follows, exactly where the room paused.
    room.member_pauses("Mika".into());
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| !v.playing);
    let at = view.position.unwrap();
    property("pause", "true".into());
    property("time-pos", format!("{at:.3}"));
    thread::sleep(Duration::from_millis(1_500));
    // The viewer seeks 4 s on with the controls, then back to where the room paused.
    let seek = |to: f64| {
        engine.send(Command::Control {
            playback,
            command: kaeri_model::command::PlayerCommand::SeekTo(to),
        });
        thread::sleep(Duration::from_millis(50));
        property("seeking", "true".into());
        property("time-pos", format!("{to:.3}"));
        property("seeking", "false".into());
        thread::sleep(Duration::from_millis(1_500));
    };
    seek(at + 4.0);
    seek(at);
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (view, _, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let seeks: Vec<_> = lines(&read)
        .into_iter()
        .filter(|k| matches!(k, RoomMessageKind::Seeked { .. }))
        .collect();
    assert_eq!(seeks.len(), 2, "both of the viewer's seeks are the room's: {seeks:?}");
    let here = view.position.unwrap();
    assert!((here - at).abs() < 0.5, "the room is where the viewer is: {here} against {at}");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F47: Linux's player raced ahead after an A/V desync, 476 s in 31 s, and the room
/// moved it back only once the race slowed: each 200 ms report jumped, and each jump put off
/// the correction by 2 s. A player running away from the room is moved back while it runs.
#[test]
fn a_player_racing_away_from_the_room_is_moved_back_while_it_runs() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, playback) = seat_a_player(&engine);

    // With the room for 6 s (past the seat's own opening seek and its 5 s window), then 8x for
    // twelve, reported every 200 ms as a seat does.
    const RACE: f64 = 6.0;
    let stop = Arc::new(AtomicBool::new(false));
    let started = std::time::Instant::now();
    let reporter = {
        let (engine, room, stop) = (Arc::clone(&engine), Arc::clone(&room), Arc::clone(&stop));
        thread::spawn(move || {
            let from = room.member_room_position("Mika".into()).unwrap_or(0.0);
            while !stop.load(Ordering::SeqCst) && started.elapsed() < Duration::from_secs(18) {
                let t = started.elapsed().as_secs_f64();
                let pos = if t < RACE { from + t } else { from + RACE + (t - RACE) * 8.0 };
                let report = PlayerReport::Property {
                    name: "time-pos".into(),
                    json: format!("{pos:.2}"),
                };
                engine.send(Command::PlayerReport { playback, report });
                thread::sleep(Duration::from_millis(200));
            }
        })
    };
    // A seek from once it races, read from then on: not the seat's own opening seek.
    let (view, members, _) = until_from(&engine, (Some(view), members), move |_, _, _| {
        started.elapsed() > Duration::from_secs_f64(RACE + 0.2)
    });
    until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| {
            matches!(e, Event::PlayerOps { ops, .. }
                if ops.iter().any(|op| matches!(op, PlayerOp::Seek { absolute: true, .. })))
        })
    });
    let moved_after = started.elapsed() - Duration::from_secs_f64(RACE);
    stop.store(true, Ordering::SeqCst);
    reporter.join().unwrap();
    // 5 s ahead after about 0.7 s of racing, and the settle of its first jump: well before the
    // race ends 12 s on.
    assert!(moved_after < Duration::from_secs(4), "moved back {moved_after:?} into the race");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F54: Android came back from two minutes offline and its feed said nothing of the gap:
/// no seek, pause or play. The relays handed it their stored events newest first, a few ms
/// apart, and two sync answers written for another member's ask came before the writes; each
/// carried the room's newest playhead, which won, and every older write lost to it in silence.
/// Back from an outage, what was said meanwhile is taken in the order it was written.
#[test]
fn a_seat_back_from_an_outage_says_what_the_room_did_meanwhile() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = until(&engine, |v, _, _| v.playing);

    room.device_offline(true);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        matches!(v.connection, RoomConnection::Reconnecting { .. })
    });
    // Meanwhile: Mika seeks, Ren pauses and plays, and Ren asks the room where it is, which
    // Mika answers with the room's newest playhead.
    let pause = || thread::sleep(Duration::from_millis(300));
    let from = room.member_room_position("Mika".into()).unwrap_or(0.0);
    room.member_seeks("Mika".into(), from + 120.0);
    pause();
    room.member_pauses("Ren".into());
    pause();
    room.member_plays("Ren".into());
    pause();
    room.member_asks_sync("Ren".into());
    pause();

    room.device_offline(false);
    let (_, _, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        lines(r).iter().any(|k| matches!(k, RoomMessageKind::Resumed { .. }))
    });
    let said: Vec<&'static str> = lines(&read)
        .iter()
        .filter_map(|k| match k {
            RoomMessageKind::Seeked { .. } => Some("seeked"),
            RoomMessageKind::Paused { .. } => Some("paused"),
            RoomMessageKind::Resumed { .. } => Some("resumed"),
            _ => None,
        })
        .collect();
    assert_eq!(said, ["seeked", "paused", "resumed"], "{:?}", lines(&read));
    std::mem::forget(room);
    engine.shutdown();
}

/// F54's review (t1c): during the hold after an outage the room's place here is from before it.
/// A player that stalled while offline, and so fell behind that stale place, was moved to it
/// within the hold, then moved again once the held writes applied: two jumps on reconnecting.
/// It is moved once, to where the room is.
#[test]
fn a_seat_back_from_an_outage_is_moved_once_to_where_the_room_is() {
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    };

    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, playback) = seat_a_player(&engine);
    // Past the seat's own opening seek and its window.
    thread::sleep(Duration::from_secs(6));

    // The player plays with the room, until it stalls (no network for its stream): then its
    // place stands, reported every 200 ms, no jump.
    let base = room.member_room_position("Mika".into()).expect("the room's place");
    let started = std::time::Instant::now();
    let stalled_at: Arc<Mutex<Option<f64>>> = Arc::default();
    let stop = Arc::new(AtomicBool::new(false));
    let reporter = {
        let (engine, stalled_at, stop) =
            (Arc::clone(&engine), Arc::clone(&stalled_at), Arc::clone(&stop));
        thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let t = started.elapsed().as_secs_f64();
                let pos = base + stalled_at.lock().unwrap().map_or(t, |at| at.min(t));
                let report = PlayerReport::Property {
                    name: "time-pos".into(),
                    json: format!("{pos:.2}"),
                };
                engine.send(Command::PlayerReport { playback, report });
                thread::sleep(Duration::from_millis(200));
            }
        })
    };

    room.device_offline(true);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        matches!(v.connection, RoomConnection::Reconnecting { .. })
    });
    // Meanwhile Mika moves the room on 120 s.
    let to = room.member_room_position("Mika".into()).unwrap() + 120.0;
    room.member_seeks("Mika".into(), to);
    // The player stalls 4.7 s before the network is back: 5 s behind the stale place just after.
    *stalled_at.lock().unwrap() = Some(started.elapsed().as_secs_f64());
    thread::sleep(Duration::from_millis(4_700));
    room.device_offline(false);

    // Every seek from here on, until the one to where the room is and a while after it.
    let (view, members, read) = until_from(&engine, (Some(view), members), move |_, _, r| {
        r.iter().any(|e| {
            matches!(e, Event::PlayerOps { ops, .. }
                if ops.iter().any(|op| matches!(op, PlayerOp::Seek { seconds, absolute: true } if *seconds > to - 30.0)))
        })
    });
    thread::sleep(Duration::from_secs(2));
    let seeks = |read: &[Event]| -> Vec<f64> {
        read.iter()
            .filter_map(|e| match e {
                Event::PlayerOps { ops, .. } => Some(ops.clone()),
                _ => None,
            })
            .flatten()
            .filter_map(|op| match op {
                PlayerOp::Seek { seconds, absolute: true } => Some(seconds),
                _ => None,
            })
            .collect()
    };
    let mut all = seeks(&read);
    let (_, _, later) = until_from(&engine, (Some(view), members), |_, _, _| true);
    all.extend(seeks(&later));
    stop.store(true, Ordering::SeqCst);
    reporter.join().unwrap();
    let stale: Vec<f64> = all.iter().copied().filter(|s| *s < to - 30.0).collect();
    assert!(stale.is_empty(), "moved to the stale place first: {all:?} (the room is at {to})");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F54c (t1c's catch): back from an outage, the relays' stored events are held for the
/// catch-up and then taken; how long the relays kept them was taken as each member's delay, and
/// a member who said more than the window holds had no other. The answer to this seat's own
/// ask, seconds fresher, then read seconds early: its place was dropped, and the seat,
/// unplaced, had to ask again. What the relays kept judges no lateness:
/// the one ask after the outage places it.
#[test]
fn a_seat_back_from_an_outage_is_placed_by_its_one_ask() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = until(&engine, |v, _, _| v.playing);

    room.device_offline(true);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        matches!(v.connection, RoomConnection::Reconnecting { .. })
    });
    // Meanwhile both say more than a member's window of delays holds, and the relays keep it
    // for 5 s: every delay this seat has of them is then how long the relays kept it.
    for i in 0..10 {
        room.member_says("Mika".into(), format!("line {i}"));
        room.member_says("Ren".into(), format!("line {i}"));
    }
    thread::sleep(Duration::from_secs(5));

    let asked = room.sync_asks();
    room.device_offline(false);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        matches!(v.connection, RoomConnection::Connected) && v.playing
    });
    // Past the 5 s after which an unplaced seat asks again.
    thread::sleep(Duration::from_millis(6_500));
    assert_eq!(room.sync_asks() - asked, 1, "asked again after its own answer");
    let here = view_position(&view).unwrap();
    let there = room.member_room_position("Mika".into()).unwrap();
    let _ = members;
    assert!((here - there).abs() < 1.0, "this room at {here}, Mika's at {there}");
    std::mem::forget(room);
    engine.shutdown();
}

/// F59: a line no relay echoed within 5 s read "Couldn't send"; its echo coming later found
/// nothing waiting, and the line was lost from the sender's own conversation. Through the engine,
/// with this device's own echoes held 7 s: "Couldn't send", then the line in, once, and the
/// failure gone.
#[test]
fn a_line_echoed_late_shows_after_couldnt_send() {
    fn chat(events: &[Event]) -> Option<&kaeri_model::room::RoomConversation> {
        events.iter().rev().find_map(|e| match e {
            Event::RoomChat(c) => Some(c),
            _ => None,
        })
    }
    fn lines(c: &kaeri_model::room::RoomConversation, text: &str) -> usize {
        c.lines
            .iter()
            .filter(|l| {
                l.you
                    && matches!(&l.body, kaeri_model::room::RoomChatBody::Said { text: t } if t == text)
            })
            .count()
    }
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = until(&engine, |v, _, _| v.playing);
    room.own_echoes_late(7.0);
    engine.send(Command::Room(RoomCommand::Say { text: "late hello".into() }));
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        chat(r).is_some_and(|c| c.failed.as_deref() == Some("late hello"))
    });
    assert_eq!(lines(chat(&read).unwrap(), "late hello"), 0, "not shown while it waits");
    let (_, _, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        chat(r).is_some_and(|c| c.failed.is_none() && lines(c, "late hello") > 0)
    });
    assert_eq!(lines(chat(&read).unwrap(), "late hello"), 1);
    std::mem::forget(room);
    engine.shutdown();
}

fn epoch_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()
        as i64
}

/// The player an app opens on `RoomStarted` (the last in `read`), loaded and showing its first
/// frame at 0:00, paused as a room before play has it.
fn open_and_load(
    engine: &Arc<FfiEngine>,
    state: (Option<RoomView>, Vec<RoomMember>),
    read: &[Event],
) -> (RoomView, Vec<RoomMember>, kaeri_model::playback::PlaybackId) {
    let (id, episode) = read
        .iter()
        .rev()
        .find_map(|e| match e {
            Event::RoomStarted { id, episode, .. } => Some((*id, episode.clone())),
            _ => None,
        })
        .expect("the room started here");
    engine.send(Command::Play { id, episode, from_start: false, translation: None });
    let (view, members, read) =
        until_from(engine, state, |_, _, r| r.iter().any(|e| loads(e).is_some()));
    let playback = read.iter().find_map(loads).unwrap();
    let property = |name: &str, json: String| {
        let report = PlayerReport::Property { name: name.into(), json };
        engine.send(Command::PlayerReport { playback, report });
    };
    engine.send(Command::PlayerReport { playback, report: PlayerReport::FileLoaded });
    property("duration", "1440.0".into());
    property("pause", "true".into());
    property("time-pos", "0.00".into());
    (view, members, playback)
}

/// Session F76: after a start count each Apple player was let go 0.19 to 0.44 s after the room's
/// zero, and stayed that far behind: the release waited for the engine's next 500 ms tick. The
/// player is let go at the zero.
#[test]
fn a_start_counts_release_lands_on_the_rooms_zero() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::BeforePlay));
    let (view, members, read) =
        until(&engine, |_, _, r| r.iter().any(|e| matches!(e, Event::RoomStarted { .. })));
    let (view, members, _) = open_and_load(&engine, (Some(view), members), &read);
    // Mika presses Play for everyone while Ren still loads: the room waits for Ren alone, this
    // device's player ready. Ren is ready a moment later, as another device's word comes, at no
    // particular point of this engine's clock: the count starts then.
    room.member_plays("Mika".into());
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.waiting.len() == 1 && v.waiting[0].name == "Ren"
    });
    thread::sleep(Duration::from_millis(1_230));
    room.member_ready("Ren".into());
    let (view, members, _) =
        until_from(&engine, (Some(view), members), |v, _, _| v.starts_at_ms.is_some());
    let zero = view.starts_at_ms.unwrap();
    let released = Arc::new(std::sync::Mutex::new(None));
    let seen = Arc::clone(&released);
    until_from(&engine, (Some(view), members), move |_, _, r| {
        let unpaused = r.iter().any(|e| {
            matches!(e, Event::PlayerOps { ops, .. } if ops.iter().any(|op| matches!(op,
                PlayerOp::Set { property, value: MpvValue::Flag(false) } if property == "pause")))
        });
        if unpaused {
            seen.lock().unwrap().get_or_insert(epoch_ms());
        }
        unpaused
    });
    let late = released.lock().unwrap().unwrap() - zero;
    assert!((-20..=50).contains(&late), "let go {late} ms after the zero");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F76: the setter of an episode (the iPhone's pick of episode 10) put its zero 0.25 s
/// later than its listeners and played that far behind them: its own write, heard by no one late,
/// started its room at the next 500 ms tick, while listeners dated theirs to the count's zero.
/// Every room plays from the zero, the setter's and a listener's alike.
#[test]
fn the_setter_and_its_listeners_agree_on_a_picks_zero() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = seat_a_player(&engine);
    let ep = view.room_episode.clone().unwrap();
    // This device picks the next episode for everyone, and its player opens it.
    engine.send(Command::Play {
        id: ep.id,
        episode: "10".into(),
        from_start: false,
        translation: None,
    });
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { episode, .. } if episode == "10"))
    });
    let (view, members, _) = open_and_load(&engine, (Some(view), members), &read);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        v.starts_at_ms.is_some() && v.room_episode.as_ref().is_some_and(|e| e.episode == "10")
    });
    let zero = view.starts_at_ms.unwrap();
    let (view, _, _) = until_from(&engine, (Some(view), members), |v, _, _| v.playing);
    // When each room began to play, by its place now: the setter's, from its view, and Mika's,
    // a listener's, once her room has looked at its clock.
    let began = view.position_at_ms - (view.position.unwrap_or(0.0) * 1000.0).round() as i64;
    assert!(
        (began - zero).abs() <= 5,
        "the setter's room began {} ms after the zero",
        began - zero
    );
    room.tick();
    let there = room.member_room_position("Mika".into()).unwrap();
    let mika_began = epoch_ms() - (there * 1000.0).round() as i64;
    assert!(
        (mika_began - zero).abs() <= 10,
        "Mika's room began {} ms after the zero",
        mika_began - zero
    );
    std::mem::forget(room);
    engine.shutdown();
}

/// F79: an engine on `platform`, with `config` as its config file.
fn engine_on(
    root: &tempfile::TempDir,
    platform: Option<FfiPlatform>,
    config: &str,
) -> Arc<FfiEngine> {
    let dir = |name: &str| root.path().join(name).display().to_string();
    std::fs::create_dir_all(root.path().join("config")).unwrap();
    std::fs::write(root.path().join("config/config.toml"), config).unwrap();
    let dirs = FfiDirs { config: dir("config"), data: dir("data"), cache: dir("cache") };
    FfiEngine::start_testing(
        dirs,
        Arc::new(Quiet),
        FfiStart { platform, ..FfiStart::default() },
    )
    .expect("the engine starts")
}

/// F79: the name this device joins a new room under, given no name: a room started from a
/// playing episode, as [`a_room_of_your_own`] starts one, so it is kept in Recent rooms.
fn joined_without_a_name(engine: &Arc<FfiEngine>) -> RoomView {
    joined_as(engine, None)
}

/// [`joined_without_a_name`], with `name` given to the Lobby when there is one.
fn joined_as(engine: &Arc<FfiEngine>, name: Option<&str>) -> RoomView {
    let id = kaeri_core::ids::AnilistId::new(900_001);
    engine.send(Command::Play {
        id,
        episode: "9".into(),
        from_start: false,
        translation: None,
    });
    let read = before_the_room(engine, |e| loads(e).is_some());
    let playback = read.iter().find_map(loads).unwrap();
    let report =
        |report| assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
    report(PlayerReport::FileLoaded);
    for (name, json) in [("duration", "1440.0"), ("pause", "false"), ("time-pos", "620.0")] {
        report(PlayerReport::Property { name: name.into(), json: json.into() });
    }
    engine.send(Command::Room(RoomCommand::Lobby {
        invite: None,
        name: name.map(str::to_owned),
        pick: Some(RoomEpisode { id, episode: "9".into() }),
        anyway: false,
    }));
    until(engine, |v, _, _| v.playing && !v.name.is_empty()).0
}

/// F79: a member who never set a name showed as "kaeri", the app's name as a person: the default
/// earlier versions wrote into the config file. Now the room names them by the kind of device,
/// and that word is never kept as their name.
#[test]
fn a_member_who_never_set_a_name_is_named_by_their_device_kind() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine_on(&root, Some(FfiPlatform::MacOs), "[room]\nname = \"kaeri\"\n");
    let room = Arc::clone(&engine).start_fake_room();
    let view = joined_without_a_name(&engine);
    assert_eq!(view.name, "Mac");
    // Not kept as the person's name: a name they choose later, or another language, still
    // applies.
    assert_eq!(room_name_in_the_file(&engine, &root), "kaeri");
    std::mem::forget(room);
    engine.shutdown();
}

/// F79: a room's names go out over public relays, so a device's own name, which often carries
/// its owner's, is never one: not even the one this device goes by in sync.
#[test]
fn a_device_s_own_name_never_names_it_in_a_room() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine_on(&root, Some(FfiPlatform::MacOs), "");
    let room = Arc::clone(&engine).start_fake_room();
    let personal = "Someone's MacBook Pro";
    engine.send(Command::SyncGroup(SyncCommand::RenameDevice { name: personal.into() }));
    before_the_room(
        &engine,
        move |e| matches!(e, Event::SyncStatus(s) if s.device_name.as_deref() == Some(personal)),
    );
    let view = joined_without_a_name(&engine);
    assert_eq!(view.name, "Mac");
    assert!(!view.name.contains("Someone"), "{view:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// F79: an app that doesn't say what it runs on names a nameless member with the guest word,
/// never the app's name.
#[test]
fn a_member_on_an_unknown_device_is_a_guest_never_the_app() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine_on(&root, None, "");
    let room = Arc::clone(&engine).start_fake_room();
    let view = joined_without_a_name(&engine);
    assert_eq!(view.name, "Guest");
    assert!(!view.name.eq_ignore_ascii_case("kaeri"));
    std::mem::forget(room);
    engine.shutdown();
}

/// F79: the room name the config file holds once the engine has done with what it was told
/// before: a setting changed now is written after anything the joined event wrote, and said
/// with `Event::Settings`, so the file is read after both.
fn room_name_in_the_file(engine: &Arc<FfiEngine>, root: &tempfile::TempDir) -> String {
    use kaeri_core::settings::SettingValue;
    use kaeri_model::settings::SettingKey;
    let after = Command::SetSetting {
        key: SettingKey::Titles,
        value: SettingValue::Str("romaji".into()),
    };
    assert_eq!(engine.send(after), None);
    before_the_room(engine, |e| matches!(e, Event::Settings(_)));
    let text = std::fs::read_to_string(root.path().join("config/config.toml")).unwrap();
    kaeri_core::config::Config::parse(&text).unwrap().room.name
}

/// F79: leave the room and join it again from Recent rooms, its stored name first made
/// `stored`. The view the rejoin joined with.
fn rejoined_as(engine: &Arc<FfiEngine>, root: &tempfile::TempDir, stored: &str) -> RoomView {
    // The room is kept in Recent rooms once its episode's title is known, a moment after it
    // starts: asked until it is listed.
    let deadline = std::time::Instant::now() + PATIENCE;
    loop {
        engine.send(Command::Room(RoomCommand::LoadRecent));
        let read = before_the_room(engine, |e| matches!(e, Event::RoomRecent(_)));
        if read.iter().any(|e| matches!(e, Event::RoomRecent(r) if !r.is_empty())) {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "the room was never kept");
        thread::sleep(Duration::from_millis(200));
    }
    engine.send(Command::Room(RoomCommand::Leave));
    before_the_room(engine, |e| matches!(e, Event::RoomLeft { .. }));
    let store = kaeri_store::Store::open(root.path().join("data/kaeri.db")).unwrap();
    let mut kept = store.recent_rooms().unwrap().into_iter().next().expect("a recent room");
    kept.name = stored.into();
    store.remember_room(&kept).unwrap();
    engine.send(Command::Room(RoomCommand::Rejoin { room_id: kept.room_id }));
    let read = before_the_room(engine, |e| matches!(e, Event::RoomJoined(_)));
    read.iter()
        .find_map(|e| match e {
            Event::RoomJoined(view) => Some(view.clone()),
            _ => None,
        })
        .unwrap()
}

/// F79, the review's Rejoin: a room from before F79 kept "kaeri" as the name it was joined
/// under, and a rejoin gave it back. It joins under the device's kind.
#[test]
fn a_rejoin_of_a_room_kept_as_kaeri_joins_under_the_device_kind() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine_on(&root, Some(FfiPlatform::MacOs), "");
    let room = Arc::clone(&engine).start_fake_room();
    joined_without_a_name(&engine);
    let view = rejoined_as(&engine, &root, "kaeri");
    assert_eq!(view.name, "Mac");
    std::mem::forget(room);
    engine.shutdown();
}

/// F79, the review's Rejoin: a room joined as "Mac" gave "Mac" back on a rejoin, as if the
/// person had chosen it, and the engine kept it in the config as their name.
#[test]
fn a_rejoin_of_a_room_joined_as_the_device_kind_keeps_no_name() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine_on(&root, Some(FfiPlatform::MacOs), "");
    let room = Arc::clone(&engine).start_fake_room();
    joined_without_a_name(&engine);
    let view = rejoined_as(&engine, &root, "Mac");
    assert_eq!(view.name, "Mac");
    assert_eq!(room_name_in_the_file(&engine, &root), "");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F77: Android went into Doze as the episode ended, its relays dropped, and it put on
/// the next episode alone. The write never reached the room, which stayed where it was. Back,
/// the answer to its ask lost to that write in silence, and its player played on the other
/// episode for 4 minutes, out of step with everyone. A write the room never had gives way to
/// the room: back on its episode and at its place.
#[test]
fn a_device_whose_write_never_left_follows_the_room_back() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = seat_a_player(&engine);
    let on = view.room_episode.clone().expect("the room's episode");
    let next = view.next_episode.clone().expect("the episode after it").episode;

    room.offline_writes_lost(true);
    room.device_offline(true);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        matches!(v.connection, RoomConnection::Reconnecting { .. })
    });
    // Alone, this device puts on the next episode, and its player opens it.
    engine.send(Command::Play {
        id: on.id,
        episode: next.clone(),
        from_start: false,
        translation: None,
    });
    let want = next.clone();
    let (view, members, read) = until_from(&engine, (Some(view), members), move |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { episode, .. } if *episode == want))
    });
    play_like_the_app(&engine, &read);
    let (view, members, _) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    // Past the time an echo takes: no relay had it.
    thread::sleep(Duration::from_secs(6));
    room.device_offline(false);

    let want = on.episode.clone();
    let (view, members, read) = until_from(&engine, (Some(view), members), move |v, _, r| {
        v.room_episode.as_ref().is_some_and(|e| e.episode == want)
            && r.iter()
                .any(|e| matches!(e, Event::RoomStarted { episode, .. } if *episode == want))
    });
    // No line for a change the room never made.
    let said: Vec<RoomMessageKind> = lines(&read)
        .into_iter()
        .filter(|k| {
            matches!(k, RoomMessageKind::EpisodeChanged { .. } | RoomMessageKind::Seeked { .. })
        })
        .collect();
    assert!(said.is_empty(), "{said:?}");
    play_like_the_app(&engine, &read);
    let (view, _, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        matches!(v.connection, RoomConnection::Connected) && v.position.is_some()
    });
    let here = view_position(&view).expect("this room's place");
    let there = room.member_room_position("Mika".into()).expect("Mika's place");
    assert!((here - there).abs() < 1.5, "this room at {here}, Mika's at {there}");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F77: back from Doze, a seat whose player is still on another episode than the room's
/// read nothing for minutes: follow returned in silence, and the RoomStarted said while the app
/// slept was never said again. A while after the room's episode changed, it is said again,
/// once.
#[test]
fn a_player_left_on_another_episode_after_an_outage_is_told_the_rooms_again() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, playback) = seat_a_player(&engine);
    let next = view.next_episode.clone().expect("the episode after it").episode;
    // The player plays on, reporting every 200 ms.
    let base = view.position.unwrap_or(0.0);
    let started = std::time::Instant::now();
    let stop = Arc::new(AtomicBool::new(false));
    let reporter = {
        let (engine, stop) = (Arc::clone(&engine), Arc::clone(&stop));
        thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let pos = base + started.elapsed().as_secs_f64();
                let report = PlayerReport::Property {
                    name: "time-pos".into(),
                    json: format!("{pos:.2}"),
                };
                engine.send(Command::PlayerReport { playback, report });
                thread::sleep(Duration::from_millis(200));
            }
        })
    };

    room.device_offline(true);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        matches!(v.connection, RoomConnection::Reconnecting { .. })
    });
    room.member_moves_on("Mika".into(), next.clone());
    room.device_offline(false);
    // The app, asleep, misses it.
    let want = next.clone();
    let (view, members, _) = until_from(&engine, (Some(view), members), move |v, _, r| {
        v.room_episode.as_ref().is_some_and(|e| e.episode == want)
            && r.iter()
                .any(|e| matches!(e, Event::RoomStarted { episode, .. } if *episode == want))
    });
    let want = next.clone();
    let (view, members, _) = until_from(&engine, (Some(view), members), move |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { episode, .. } if *episode == want))
    });
    // Once: missed again, it isn't said a third time while the player stays where it is.
    thread::sleep(Duration::from_secs(12));
    let (_, _, later) = until_from(&engine, (Some(view), members), |_, _, _| true);
    stop.store(true, Ordering::SeqCst);
    reporter.join().unwrap();
    let again = later.iter().filter(|e| matches!(e, Event::RoomStarted { .. })).count();
    assert_eq!(again, 0, "said again: {later:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// F77b: the same place twice, a second apart: whether a room plays.
fn mika_plays(room: &kaeri_ffi::FfiFakeRoom) -> bool {
    let before = room.member_room_position("Mika".into());
    thread::sleep(Duration::from_millis(1_000));
    room.member_room_position("Mika".into()) != before
}

/// F77b: a pause made with no relay up waits in the pool and goes out when a relay is back,
/// 20 s later. The room's answer to this device's ask, written before the room had the pause,
/// came first: F77 took 20 s without an echo for a write that never left, gave the pause up
/// and played on, while the room took the pause. It is kept: everyone ends paused.
#[test]
fn a_pause_made_offline_and_sent_on_return_is_kept_over_an_older_answer() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = seat_a_player(&engine);
    room.offline_writes_kept(Some(1_500));
    room.device_offline(true);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        matches!(v.connection, RoomConnection::Reconnecting { .. })
    });
    engine.send(Command::Room(RoomCommand::Play { play: false }));
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| !v.playing);
    thread::sleep(Duration::from_secs(20));
    room.device_offline(false);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        matches!(v.connection, RoomConnection::Connected)
    });
    // Past the kept pause's going out and its echo, and an ask or two after.
    thread::sleep(Duration::from_secs(8));
    let (view, _, _) = until_from(&engine, (Some(view), members), |_, _, _| true);
    assert!(!mika_plays(&room), "Mika's room never took the pause");
    assert!(!view.playing, "this device gave its own pause up and plays on");
    std::mem::forget(room);
    engine.shutdown();
}

/// F77b: the player opens the room's episode from `read` (its RoomStarted), as the app does,
/// and plays from 0.
fn seat_on_start(engine: &Arc<FfiEngine>, read: &[Event]) {
    play_like_the_app(engine, read);
    let (_, _, read) = until(engine, |_, _, r| r.iter().any(|e| loads(e).is_some()));
    let playback = read.iter().find_map(loads).unwrap();
    let report = |report| engine.send(Command::PlayerReport { playback, report });
    report(PlayerReport::FileLoaded);
    for (name, json) in [("duration", "1440.0"), ("pause", "false"), ("time-pos", "0.0")] {
        report(PlayerReport::Property { name: name.into(), json: json.into() });
    }
}

/// F77b: an engine of its own on `root`'s data, joined to `room` by Mika's invite as `name`,
/// its player on the room's episode.
fn device_joined_as(
    root: &tempfile::TempDir,
    room: &kaeri_ffi::FfiFakeRoom,
    name: &str,
) -> (Arc<FfiEngine>, RoomView, Vec<RoomMember>) {
    let device = engine(root);
    device.send(Command::Room(RoomCommand::Lobby {
        invite: Some(room.invite("Mika".into())),
        name: Some(name.into()),
        pick: None,
        anyway: true,
    }));
    let (view, members, read) = until(&device, |_, m, r| {
        r.iter().any(|e| matches!(e, Event::RoomJoined(_)))
            && r.iter().any(|e| matches!(e, Event::RoomStarted { .. }))
            && m.iter().any(|m| m.you)
    });
    seat_on_start(&device, &read);
    (device, view, members)
}

/// F77b: Ada and Ben both offline, each pauses, 2 s apart; their pauses wait in the pool and go
/// out once they are back, after Mika has answered their asks with the room playing. F77 gave
/// both pauses up for that answer, then each took the other's when it came: Ada on Ben's
/// pause, Ben on Ada's, until Mika's place (two others) moved one back; in a room of the two
/// alone, nothing would. Neither is given up: as soon as the pauses are out, one pause.
#[test]
fn two_devices_offline_both_pausing_end_on_one_pause() {
    let host_root = tempfile::tempdir().expect("a temporary directory");
    let host = engine(&host_root);
    let room = Arc::clone(&host).start_fake_room();
    room.add_member("Mika".into());
    room.member_starts("Mika".into(), "9".into(), true);
    let (ada_root, ben_root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    // Both join, and their players open the room's episode: the room plays, and their pauses
    // fall 2 s apart.
    let (ada, _, _) = device_joined_as(&ada_root, &room, "Ada");
    let (ben, _, _) = device_joined_as(&ben_root, &room, "Ben");
    let playing = |v: &RoomView, _: &[RoomMember], _: &[Event]| v.playing;
    let (ada_view, ada_members, _) = until(&ada, playing);
    let (ben_view, ben_members, _) = until(&ben, playing);
    thread::sleep(Duration::from_secs(2));
    room.offline_writes_kept(Some(1_500));
    room.device_offline(true);
    let offline = |v: &RoomView, _: &[RoomMember], _: &[Event]| {
        matches!(v.connection, RoomConnection::Reconnecting { .. })
    };
    let (ada_view, ada_members, _) = until_from(&ada, (Some(ada_view), ada_members), offline);
    let (ben_view, ben_members, _) = until_from(&ben, (Some(ben_view), ben_members), offline);
    ada.send(Command::Room(RoomCommand::Play { play: false }));
    thread::sleep(Duration::from_secs(2));
    ben.send(Command::Room(RoomCommand::Play { play: false }));
    thread::sleep(Duration::from_secs(15));
    room.device_offline(false);
    // The pauses out at 1.5 s; before far_off's ask moves anyone back.
    thread::sleep(Duration::from_secs(4));
    let (ada_view, _, _) = until_from(&ada, (Some(ada_view), ada_members), |_, _, _| true);
    let (ben_view, _, _) = until_from(&ben, (Some(ben_view), ben_members), |_, _, _| true);
    let (a, b) = (view_position(&ada_view).unwrap(), view_position(&ben_view).unwrap());
    let mika = room.member_room_position("Mika".into()).unwrap();
    assert!(!ada_view.playing && !ben_view.playing, "a pause given up");
    assert!((a - b).abs() < 0.5, "Ada paused at {a}, Ben at {b}");
    assert!((a - mika).abs() < 0.5, "Ada at {a}, Mika at {mika}");
    std::mem::forget(room);
    ben.shutdown();
    ada.shutdown();
    host.shutdown();
}

/// F77b: in the background, the room moved on and its RoomStarted came while the app couldn't
/// act on it. Back in the foreground with the player still on the old episode, F77 said it
/// again only 10 s after the room's episode changed; it is said again at once.
#[test]
fn a_tell_missed_in_the_background_is_said_again_in_the_foreground() {
    use kaeri_model::command::AppState;
    use std::sync::atomic::{AtomicBool, Ordering};

    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, playback) = seat_a_player(&engine);
    let next = view.next_episode.clone().expect("the episode after it").episode;
    let base = view.position.unwrap_or(0.0);
    let started = std::time::Instant::now();
    let stop = Arc::new(AtomicBool::new(false));
    let reporter = {
        let (engine, stop) = (Arc::clone(&engine), Arc::clone(&stop));
        thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let pos = base + started.elapsed().as_secs_f64();
                let report = PlayerReport::Property {
                    name: "time-pos".into(),
                    json: format!("{pos:.2}"),
                };
                engine.send(Command::PlayerReport { playback, report });
                thread::sleep(Duration::from_millis(200));
            }
        })
    };
    engine.send(Command::AppPhase { phase: AppState::Background { playing: true } });
    room.member_moves_on("Mika".into(), next.clone());
    // Said, and missed: the app in the background.
    let want = next.clone();
    let (view, members, _) = until_from(&engine, (Some(view), members), move |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { episode, .. } if *episode == want))
    });
    thread::sleep(Duration::from_secs(1));
    let (view, members, _) = until_from(&engine, (Some(view), members), |_, _, _| true);
    engine.send(Command::AppPhase { phase: AppState::Foreground });
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let (mut view, mut members) = (view, members);
    let mut again = false;
    while !again && std::time::Instant::now() < deadline {
        let (v, m, read) = until_from(&engine, (Some(view), members), |_, _, _| true);
        again = read
            .iter()
            .any(|e| matches!(e, Event::RoomStarted { episode, .. } if *episode == next));
        (view, members) = (v, m);
        thread::sleep(Duration::from_millis(200));
    }
    stop.store(true, Ordering::SeqCst);
    reporter.join().unwrap();
    assert!(again, "not said again back in the foreground");
    std::mem::forget(room);
    engine.shutdown();
}

/// The `RoomName` events read until `done` holds for one.
fn name_events(
    engine: &Arc<FfiEngine>,
    done: impl Fn(&RoomNameView) -> bool + Send + 'static,
) -> RoomNameView {
    let read = before_the_room(engine, move |e| matches!(e, Event::RoomName(v) if done(v)));
    read.iter()
        .rev()
        .find_map(|e| match e {
            Event::RoomName(v) => Some(v.clone()),
            _ => None,
        })
        .unwrap()
}

/// Room name: Settings reads the name with the device's word beside it, a name set is cleaned
/// and kept in the file, and clearing it gives the device's word back.
#[test]
fn the_room_name_is_set_cleaned_kept_and_cleared() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine_on(&root, Some(FfiPlatform::MacOs), "");
    engine.send(Command::Room(RoomCommand::LoadName));
    let view = name_events(&engine, |_| true);
    assert_eq!(view, RoomNameView { chosen: None, device: "Mac".into(), max: 24 });

    engine
        .send(Command::Room(RoomCommand::Rename { name: " \u{202E}Ada \n Lovelace ".into() }));
    let view = name_events(&engine, |v| v.chosen.is_some());
    assert_eq!(view.chosen.as_deref(), Some("Ada Lovelace"));
    assert_eq!(room_name_in_the_file(&engine, &root), "Ada Lovelace");

    engine.send(Command::Room(RoomCommand::Rename { name: "   ".into() }));
    let view = name_events(&engine, |v| v.chosen.is_none());
    assert_eq!(view.device, "Mac");
    assert_eq!(room_name_in_the_file(&engine, &root), "");
    engine.shutdown();
}

/// Room name: a name given to one room is for that room. Before, the first name given in a room
/// was kept as the person's, behind their back; only Settings and the editor keep one now.
#[test]
fn a_name_given_to_one_room_is_not_kept() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine_on(&root, Some(FfiPlatform::MacOs), "");
    let room = Arc::clone(&engine).start_fake_room();
    let view = joined_as(&engine, Some("Ren"));
    assert_eq!(view.name, "Ren");
    assert!(view.name_chosen);
    assert_eq!(room_name_in_the_file(&engine, &root), "");
    std::mem::forget(room);
    engine.shutdown();
}

/// Room name: with no name set the room says so on this device only, and the invite this
/// device shares carries no name ("You're invited", never "Mac invited you").
#[test]
fn with_no_name_set_the_invite_carries_none() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine_on(&root, Some(FfiPlatform::MacOs), "");
    let room = Arc::clone(&engine).start_fake_room();
    let view = joined_without_a_name(&engine);
    assert!(!view.name_chosen);
    let (view, _, _) =
        until_from(&engine, (Some(view), Vec::new()), |v, _, _| v.link.is_some());
    let share = RoomShare::parse(view.link.as_deref().unwrap()).unwrap().unwrap();
    assert_eq!(share.by, None);

    engine.send(Command::Room(RoomCommand::Rename { name: "Ada".into() }));
    let (view, _, _) = until_from(&engine, (Some(view), Vec::new()), |v, _, _| v.name_chosen);
    let share = RoomShare::parse(view.link.as_deref().unwrap()).unwrap().unwrap();
    assert_eq!(share.by.as_deref(), Some("Ada"));
    std::mem::forget(room);
    engine.shutdown();
}

/// Room name: Mika starts the room and this device joins by Mika's invite with no name given,
/// as the suite's members come: the view, the rows, and this device's member id.
fn in_mikas_room(
    engine: &Arc<FfiEngine>,
    room: &kaeri_ffi::FfiFakeRoom,
) -> (RoomView, Vec<RoomMember>, String) {
    room.add_member("Mika".into());
    room.member_starts("Mika".into(), "9".into(), true);
    engine.send(Command::Room(RoomCommand::Lobby {
        invite: Some(room.invite("Mika".into())),
        name: None,
        pick: None,
        anyway: true,
    }));
    let (view, members, _) = until(engine, |_, m, r| {
        r.iter().any(|e| matches!(e, Event::RoomJoined(_)))
            && m.iter().any(|m| m.you)
            && m.iter().any(|m| m.name == "Mika")
    });
    let me = members.iter().find(|m| m.you).map(|m| m.id.clone()).unwrap();
    (view, members, me)
}

/// Room name: renamed in a room, this device goes by the new name at once, says "You're now
/// Ada" here, and the others hear it with no rejoin.
#[test]
fn a_rename_in_a_room_reaches_the_others_at_once() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine_on(&root, Some(FfiPlatform::MacOs), "");
    let room = Arc::clone(&engine).start_fake_room();
    let (view, _, me) = in_mikas_room(&engine, &room);
    assert_eq!(view.name, "Mac");

    engine.send(Command::Room(RoomCommand::Rename { name: "Ada".into() }));
    let (view, _, read) = until_from(&engine, (Some(view), Vec::new()), |v, _, r| {
        v.name == "Ada"
            && r.iter().any(|e| matches!(e, Event::RoomMessage(m) if matches!(m.kind, RoomMessageKind::YouRenamed { .. })))
    });
    assert!(view.name_chosen);
    let said = read.iter().find_map(|e| match e {
        Event::RoomMessage(m) if matches!(m.kind, RoomMessageKind::YouRenamed { .. }) => {
            Some(m.text.clone())
        }
        _ => None,
    });
    assert_eq!(said.as_deref(), Some("You're now Ada"));
    assert!(
        wait_for(|| room.member_sees_name("Mika".into(), me.clone()).as_deref() == Some("Ada")),
        "Mika still sees {:?}",
        room.member_sees_name("Mika".into(), me.clone())
    );
    std::mem::forget(room);
    engine.shutdown();
}

/// Room name: renames faster than the send limit are never refused; the last one wins, here
/// and for the others.
#[test]
fn renames_in_a_row_end_on_the_last_name() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine_on(&root, Some(FfiPlatform::MacOs), "");
    let room = Arc::clone(&engine).start_fake_room();
    let (view, _, me) = in_mikas_room(&engine, &room);
    for name in ["Ad", "Ada", "Adam", "Ada L", "Ada Lo"] {
        engine.send(Command::Room(RoomCommand::Rename { name: name.into() }));
    }
    until_from(&engine, (Some(view), Vec::new()), |v, _, _| v.name == "Ada Lo");
    assert!(
        wait_for(
            || room.member_sees_name("Mika".into(), me.clone()).as_deref() == Some("Ada Lo")
        ),
        "Mika sees {:?}",
        room.member_sees_name("Mika".into(), me.clone())
    );
    std::mem::forget(room);
    engine.shutdown();
}

/// Room name: someone else's new name is said once, "Mika is now Ada", and their row takes it.
#[test]
fn someone_else_s_new_name_is_said_and_shown() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine_on(&root, Some(FfiPlatform::MacOs), "");
    let room = Arc::clone(&engine).start_fake_room();
    let (view, members, _) = in_mikas_room(&engine, &room);
    room.member_renames("Mika".into(), "Ada".into());
    let (_, members, read) =
        until_from(&engine, (Some(view), members), |_, m, _| m.iter().any(|m| m.name == "Ada"));
    assert!(!members.iter().any(|m| m.name == "Mika"), "{members:?}");
    let lines: Vec<(RoomMessageKind, String)> = read
        .iter()
        .filter_map(|e| match e {
            Event::RoomMessage(m) if matches!(m.kind, RoomMessageKind::NameChanged { .. }) => {
                Some((m.kind.clone(), m.text.clone()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        lines,
        vec![(
            RoomMessageKind::NameChanged { old: "Mika".into(), name: "Ada".into() },
            "Mika is now Ada".into()
        )]
    );
    std::mem::forget(room);
    engine.shutdown();
}

/// A player whose place runs with the clock: it opens at `from` and plays at its speed, and
/// takes every seek `seek_ms` after it is told, as a slow decoder does (its first frame there).
struct ClockPlayer {
    from: f64,
    since: std::time::Instant,
    speed: f64,
    seek_ms: u64,
    pending: Option<(f64, std::time::Instant)>,
    paused: bool,
}

impl ClockPlayer {
    fn new(from: f64, seek_ms: u64) -> Self {
        Self {
            from,
            since: std::time::Instant::now(),
            speed: 1.0,
            seek_ms,
            pending: None,
            paused: false,
        }
    }

    /// Its place now, taking a seek whose time has come.
    fn place(&mut self) -> f64 {
        if let Some((to, at)) = self.pending
            && std::time::Instant::now() >= at
        {
            (self.from, self.since, self.pending) = (to, at, None);
        }
        if self.paused {
            return self.from;
        }
        self.from + self.since.elapsed().as_secs_f64() * self.speed
    }

    /// Goes to `to` now, as the viewer's own seek.
    fn jump(&mut self, to: f64) {
        (self.from, self.since, self.pending) = (to, std::time::Instant::now(), None);
    }

    /// Does what the room told it: a seek after its time, a speed at once. Whether it was told
    /// to seek.
    fn obey(&mut self, ops: &[PlayerOp]) -> bool {
        let mut sought = false;
        for op in ops {
            match op {
                PlayerOp::Seek { seconds, absolute: true } => {
                    let at = std::time::Instant::now() + Duration::from_millis(self.seek_ms);
                    self.pending = Some((*seconds, at));
                    sought = true;
                }
                PlayerOp::Set { property, value } if property == "speed" => {
                    let rate = match value {
                        MpvValue::Double(r) => *r,
                        MpvValue::Int(r) => *r as f64,
                        _ => continue,
                    };
                    let here = self.place();
                    (self.from, self.since, self.speed) =
                        (here, std::time::Instant::now(), rate);
                }
                PlayerOp::Set { property, value: MpvValue::Flag(paused) }
                    if property == "pause" =>
                {
                    let here = self.place();
                    (self.from, self.since, self.paused) =
                        (here, std::time::Instant::now(), *paused);
                }
                _ => {}
            }
        }
        sought
    }
}

/// Session F108 (b), R1f: Linux joined a playing room. Its seek to the room's place and the
/// first frame there took 0.4 s (software decode) while the room played on, so it landed 0.4 s
/// behind; drift took it as landed and left it there, under every threshold, for the whole
/// step. A player whose seeks take 400 ms is on the room's place within a few seconds of its
/// join, and stays there.
#[test]
fn a_player_whose_seek_takes_400_ms_lands_on_the_playing_room() {
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    };

    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, read) = until(&engine, |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { at: Some(_), .. }))
    });
    play_like_the_app(&engine, &read);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    // It opens the file at its start, as Linux did (pos=0.000), and the room moves it on.
    let player = Arc::new(Mutex::new(ClockPlayer::new(0.0, 400)));
    for e in &read {
        if let Event::PlayerOps { playback: p, ops } = e
            && *p == playback
        {
            player.lock().unwrap().obey(ops);
        }
    }
    let send = {
        let engine = Arc::clone(&engine);
        move |report| assert_eq!(engine.send(Command::PlayerReport { playback, report }), None)
    };
    send(PlayerReport::FileLoaded);
    send(PlayerReport::Property { name: "duration".into(), json: "1440.0".into() });
    send(PlayerReport::Property { name: "pause".into(), json: "false".into() });
    let stop = Arc::new(AtomicBool::new(false));
    let reporter = {
        let (player, stop, send) = (Arc::clone(&player), Arc::clone(&stop), send.clone());
        thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let at = player.lock().unwrap().place();
                send(PlayerReport::Property {
                    name: "time-pos".into(),
                    json: format!("{at:.3}"),
                });
                thread::sleep(Duration::from_millis(200));
            }
        })
    };
    // The player does as told, from the events as they come, until 10 s after its join's seek.
    let joined: Arc<Mutex<Option<std::time::Instant>>> = Arc::default();
    // Each wait reads its own events from the first: a fresh count of those obeyed.
    let obeying = |player: Arc<Mutex<ClockPlayer>>,
                   joined: Arc<Mutex<Option<std::time::Instant>>>| {
        let mut done = 0;
        move |r: &[Event]| {
            for e in &r[done..] {
                if let Event::PlayerOps { playback: p, ops } = e
                    && *p == playback
                    && player.lock().unwrap().obey(ops)
                {
                    joined.lock().unwrap().get_or_insert_with(std::time::Instant::now);
                }
            }
            done = r.len();
        }
    };
    let off = || {
        let here = player.lock().unwrap().place();
        here - room.member_room_position("Mika".into()).expect("the room's place")
    };
    let mut offs = Vec::new();
    let mut seen = (Some(view), members);
    for wait in [10, 12] {
        let obey = Mutex::new(obeying(Arc::clone(&player), Arc::clone(&joined)));
        let joined = Arc::clone(&joined);
        let (view, members, _) = until_from(&engine, seen, move |_, _, r| {
            obey.lock().unwrap()(r);
            joined.lock().unwrap().is_some_and(|at| at.elapsed() >= Duration::from_secs(wait))
        });
        offs.push(off());
        seen = (Some(view), members);
    }
    stop.store(true, Ordering::SeqCst);
    reporter.join().unwrap();
    for (wait, off) in [10, 12].iter().zip(&offs) {
        assert!(off.abs() <= 0.1, "{off:+.3} s off the room {wait} s after its join: {offs:?}");
    }
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F108 (a), R1f: the iPad started a room from its playing player and sat +0.2 s ahead
/// of its own room from the start. The room's first place was the player's last sample, taken
/// a while before, with the time it started: a player that played on since was ahead of it by
/// the sample's age. A starter whose last sample is old starts the room on its place now.
#[test]
fn a_room_started_from_a_player_whose_last_sample_is_old_starts_on_its_place_now() {
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    };

    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    let id = kaeri_core::ids::AnilistId::new(900_001);
    engine.send(Command::Play {
        id,
        episode: "9".into(),
        from_start: false,
        translation: None,
    });
    let read = before_the_room(&engine, |e| loads(e).is_some());
    let playback = read.iter().find_map(loads).unwrap();
    let send = {
        let engine = Arc::clone(&engine);
        move |report| assert_eq!(engine.send(Command::PlayerReport { playback, report }), None)
    };
    send(PlayerReport::FileLoaded);
    send(PlayerReport::Property { name: "duration".into(), json: "1440.0".into() });
    send(PlayerReport::Property { name: "pause".into(), json: "false".into() });
    // Plays on from 30 s, its place said every 250 ms, but for a quiet spell around the start:
    // its last sample by then is 0.8 s old, while it plays on.
    let player = Arc::new(Mutex::new(ClockPlayer::new(30.0, 0)));
    let quiet = Arc::new(AtomicBool::new(false));
    let stop = Arc::new(AtomicBool::new(false));
    let reporter = {
        let (player, quiet, stop, send) =
            (Arc::clone(&player), Arc::clone(&quiet), Arc::clone(&stop), send.clone());
        thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let at = player.lock().unwrap().place();
                if !quiet.load(Ordering::SeqCst) {
                    send(PlayerReport::Property {
                        name: "time-pos".into(),
                        json: format!("{at:.3}"),
                    });
                }
                thread::sleep(Duration::from_millis(250));
            }
        })
    };
    thread::sleep(Duration::from_millis(1_500));
    quiet.store(true, Ordering::SeqCst);
    thread::sleep(Duration::from_millis(800));
    engine.send(Command::Room(RoomCommand::Lobby {
        invite: None,
        name: Some("Ada".into()),
        pick: Some(RoomEpisode { id, episode: "9".into() }),
        anyway: false,
    }));
    let (view, _, _) = until(&engine, |v, _, _| v.room_episode.is_some() && v.playing);
    let off = player.lock().unwrap().place() - view_position(&view).expect("the room's place");
    quiet.store(false, Ordering::SeqCst);
    stop.store(true, Ordering::SeqCst);
    reporter.join().unwrap();
    assert!(off.abs() <= 0.1, "the starter's player {off:+.3} s off its own room");
    std::mem::forget(room);
    engine.shutdown();
}

/// What a test's player says to the engine: a property and its JSON value.
type Says = Arc<dyn Fn(&str, String) + Send + Sync>;

/// t1's ask on F109 (R1f step 5): the iPhone scrubbed during the room's wait and seeked on
/// release; the pause and play the room cued around it came back as the viewer's presses, each a
/// Playhead, from every seat, and the room split. A scrub released during a wait is one seek:
/// one line, no pause or play said for anyone's echo, and every seat ends on its place.
#[test]
fn a_scrub_released_during_a_rooms_wait_is_one_seek_and_every_seat_ends_on_its_place() {
    scrub_during_a_wait(Scrub::AfterTheCue);
}

/// The same, on a slow machine (t1's GitHub runner, befb71dda): the room's wait and its place
/// were read before the player was told to seek there, and the test's player took that seek only
/// after the viewer's scrub, which then read as the room's own. The viewer scrubs only once the
/// player has done what the room told it.
#[test]
fn a_scrub_released_during_a_rooms_wait_waits_for_the_rooms_seek_to_be_done() {
    scrub_during_a_wait(Scrub::AfterASlowCue);
}

/// Session F121 (the race behind the slow variant, bcc40a480): the viewer let go of a scrub in
/// the moment between the room's seek being sent and the player starting it. The scrub's
/// `seeking` came first and was taken for the room's seek, the room's own seek then for the
/// viewer's, which landed on the room's place, and the scrub was lost: the room stayed at 600.
/// The later move wins: the room goes to 700, once, and the player ends there.
#[test]
fn a_scrub_released_before_the_player_starts_the_rooms_seek_is_the_viewers() {
    scrub_during_a_wait(Scrub::BeforeTheCue);
}

/// When the viewer's scrub comes, against the room's seek to its place.
#[derive(Clone, Copy, PartialEq)]
enum Scrub {
    /// The player has done what the room told it.
    AfterTheCue,
    /// The same, with what the room told the player read only after the room's state.
    AfterASlowCue,
    /// The player starts the room's seek only after the viewer's scrub.
    BeforeTheCue,
}

fn scrub_during_a_wait(scrub: Scrub) {
    let slow = scrub != Scrub::AfterTheCue;
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    };

    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let (room, view, members, playback) = watching_with_a_player(&engine);
    let player =
        Arc::new(Mutex::new(ClockPlayer::new(view_position(&view).expect("a place"), 0)));
    let send = {
        let engine = Arc::clone(&engine);
        move |name: &str, json: String| {
            let report = PlayerReport::Property { name: name.into(), json };
            assert_eq!(engine.send(Command::PlayerReport { playback, report }), None);
        }
    };
    let stop = Arc::new(AtomicBool::new(false));
    let reporter = {
        let (player, stop, send) = (Arc::clone(&player), Arc::clone(&stop), send.clone());
        thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let at = player.lock().unwrap().place();
                send("time-pos", format!("{at:.3}"));
                thread::sleep(Duration::from_millis(200));
            }
        })
    };
    // The player does as told and says so: a seek lands at once, a pause is echoed.
    let obeying = |player: Arc<Mutex<ClockPlayer>>, send: Says| {
        let mut done = 0;
        move |r: &[Event]| {
            for e in &r[done..] {
                let Event::PlayerOps { playback: p, ops } = e else { continue };
                if *p != playback {
                    continue;
                }
                player.lock().unwrap().obey(ops);
                for op in ops {
                    match op {
                        PlayerOp::Seek { seconds, absolute: true } => {
                            player.lock().unwrap().jump(*seconds);
                            send("seeking", "true".into());
                            send("time-pos", format!("{seconds:.3}"));
                            send("seeking", "false".into());
                        }
                        PlayerOp::Set { property, value: MpvValue::Flag(paused) }
                            if property == "pause" =>
                        {
                            send("pause", paused.to_string());
                        }
                        _ => {}
                    }
                }
            }
            done = r.len();
        }
    };
    let send: Says = Arc::new(send);
    // Ren is still opening: Mika's seek waits for him, with this seat landed and Ready.
    room.member_loads("Ren".into(), 0.0);
    room.member_seeks("Mika".into(), 600.0);
    let obey = Mutex::new(obeying(Arc::clone(&player), Arc::clone(&send)));
    let (view, members, before) = until_from(&engine, (Some(view), members), move |v, _, r| {
        // Slow: what the room told the player is read only after the room's state.
        if !slow {
            obey.lock().unwrap()(r);
        }
        !v.playing
            && !v.waiting.is_empty()
            && v.position.is_some_and(|p| (p - 600.0).abs() < 1.0)
    });
    // The player does what it was told before the viewer touches it: what was read with the
    // room's state, then what comes after it, until it is there.
    if scrub == Scrub::AfterASlowCue {
        obeying(Arc::clone(&player), Arc::clone(&send))(&before);
    }
    let landed =
        |player: &Mutex<ClockPlayer>| (player.lock().unwrap().place() - 600.0).abs() < 1.0;
    let (view, members, before_too) = if scrub == Scrub::BeforeTheCue || landed(&player) {
        (view, members, Vec::new())
    } else {
        let (at, obey) =
            (Arc::clone(&player), Mutex::new(obeying(Arc::clone(&player), Arc::clone(&send))));
        until_from(&engine, (Some(view), members), move |_, _, r| {
            obey.lock().unwrap()(r);
            landed(&at)
        })
    };
    if scrub != Scrub::BeforeTheCue {
        thread::sleep(Duration::from_millis(1_500));
    }
    // The viewer scrubs and lets go at 700, the room still waiting for Ren.
    player.lock().unwrap().jump(700.0);
    send("seeking", "true".into());
    send("time-pos", "700.000".into());
    send("seeking", "false".into());
    // Only now does the player start the room's seek.
    if scrub == Scrub::BeforeTheCue {
        obeying(Arc::clone(&player), Arc::clone(&send))(&before);
    }
    let obey = Mutex::new(obeying(Arc::clone(&player), Arc::clone(&send)));
    let (view, members, during) = until_from(&engine, (Some(view), members), move |v, _, r| {
        obey.lock().unwrap()(r);
        v.position.is_some_and(|p| (p - 700.0).abs() < 1.0)
    });
    thread::sleep(Duration::from_millis(1_000));
    room.member_ready("Ren".into());
    let started = std::time::Instant::now();
    let obey = Mutex::new(obeying(Arc::clone(&player), Arc::clone(&send)));
    let (view, _, after) = until_from(&engine, (Some(view), members), move |v, _, r| {
        obey.lock().unwrap()(r);
        v.playing && started.elapsed() > Duration::from_secs(5)
    });
    let here = view_position(&view).expect("the room's place");
    let player_at = player.lock().unwrap().place();
    let theirs: Vec<_> = ["Mika", "Ren"]
        .iter()
        .map(|name| room.member_room_position((*name).into()).expect("a place"))
        .collect();
    stop.store(true, Ordering::SeqCst);
    reporter.join().unwrap();
    let said: Vec<_> =
        [before, before_too, during, after].iter().flat_map(|r| lines(r)).collect();
    let seeks: Vec<_> = said
        .iter()
        .filter_map(|k| match k {
            RoomMessageKind::Seeked { to, .. } => Some(*to),
            _ => None,
        })
        .collect();
    assert_eq!(seeks.iter().filter(|to| (**to - 700.0).abs() < 1.0).count(), 1, "{said:?}");
    assert!(
        !said.iter().any(|k| matches!(
            k,
            RoomMessageKind::Paused { .. } | RoomMessageKind::Resumed { .. }
        )),
        "a pause or play said: {said:?}"
    );
    assert!(here > 700.0 && here < 720.0, "the room at {here}");
    for (name, there) in ["Mika", "Ren"].iter().zip(&theirs) {
        assert!((there - here).abs() < 0.5, "{name}'s room at {there}, this one at {here}");
    }
    assert!((player_at - here).abs() < 0.5, "the player at {player_at}, the room at {here}");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F108, Android's roll to episode 8: the room moved on and played, and this player
/// opened at the room's place; its seat's two Playing reports cued the room's place twice, seeks
/// too small to show as jumps, each landing 0.4 s late. It sat 0.356 s behind for minutes. A
/// player whose seeks take 250 ms (a gap under any threshold, which nothing else would ever
/// close) is on the room within seconds of the new episode's start.
#[test]
fn a_player_whose_seek_takes_250_ms_starts_the_next_episode_on_the_playing_room() {
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    };

    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let (room, view, members, _) = watching_with_a_player(&engine);
    // Mika moves the room on; it plays the new episode without this seat, still opening.
    room.member_moves_on("Mika".into(), "10".into());
    let (view, members, read) = until_from(&engine, (Some(view), members), |v, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { episode, .. } if episode == "10"))
            && (v.playing || !v.waiting.is_empty())
    });
    let (view, members) = if view.playing {
        (view, members)
    } else {
        room.member_carries_on("Mika".into());
        let (view, members, _) =
            until_from(&engine, (Some(view), members), |v, _, _| v.playing);
        (view, members)
    };
    let started = read
        .iter()
        .position(|e| matches!(e, Event::RoomStarted { episode, .. } if episode == "10"))
        .expect("episode 10 started");
    play_like_the_app(&engine, &read[started..]);
    let (view, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| loads(e).is_some())
    });
    let playback = read.iter().find_map(loads).unwrap();
    // It opens where the room is, and takes each seek 250 ms.
    let at = view_position(&view).expect("the room's place");
    let player = Arc::new(Mutex::new(ClockPlayer::new(at, 250)));
    let send = {
        let engine = Arc::clone(&engine);
        move |report| assert_eq!(engine.send(Command::PlayerReport { playback, report }), None)
    };
    send(PlayerReport::FileLoaded);
    send(PlayerReport::Property { name: "pause".into(), json: "false".into() });
    let stop = Arc::new(AtomicBool::new(false));
    let reporter = {
        let (player, stop, send) = (Arc::clone(&player), Arc::clone(&stop), send.clone());
        thread::spawn(move || {
            let mut said_length = false;
            while !stop.load(Ordering::SeqCst) {
                let at = player.lock().unwrap().place();
                send(PlayerReport::Property {
                    name: "time-pos".into(),
                    json: format!("{at:.3}"),
                });
                // Its length comes a moment after its first frame: the second Playing report.
                if !said_length {
                    thread::sleep(Duration::from_millis(900));
                    send(PlayerReport::Property {
                        name: "duration".into(),
                        json: "1440.0".into(),
                    });
                    said_length = true;
                }
                thread::sleep(Duration::from_millis(200));
            }
        })
    };
    let opened = std::time::Instant::now();
    let obeying = |player: Arc<Mutex<ClockPlayer>>| {
        let mut done = 0;
        move |r: &[Event]| {
            for e in &r[done..] {
                if let Event::PlayerOps { playback: p, ops } = e
                    && *p == playback
                {
                    player.lock().unwrap().obey(ops);
                }
            }
            done = r.len();
        }
    };
    let off = || {
        let here = player.lock().unwrap().place();
        here - room.member_room_position("Mika".into()).expect("the room's place")
    };
    let mut offs = Vec::new();
    let mut seen = (Some(view), members);
    for wait in [15, 17] {
        let obey = Mutex::new(obeying(Arc::clone(&player)));
        let (view, members, _) = until_from(&engine, seen, move |_, _, r| {
            obey.lock().unwrap()(r);
            opened.elapsed() >= Duration::from_secs(wait)
        });
        offs.push(off());
        seen = (Some(view), members);
    }
    stop.store(true, Ordering::SeqCst);
    reporter.join().unwrap();
    for (wait, off) in [15, 17].iter().zip(&offs) {
        assert!(
            off.abs() <= 0.1,
            "{off:+.3} s off the room {wait} s into the episode: {offs:?}"
        );
    }
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F113: Mika seeks while this device is offline, and the others, no longer hearing it,
/// play on from the seek without it. Back, the seek and the answer placing the room playing
/// come in one catch-up; the seek's cue, held for it, kept the write's place, and the player
/// landed the outage behind the room (7.6 s in the log). Its wait is over: the room's place.
#[test]
fn back_from_an_outage_a_seek_whose_wait_ended_goes_to_the_playing_room() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let (room, view, members, _) = watching_with_a_player(&engine);
    room.device_offline(true);
    let (view, members, _) = until_from(&engine, (Some(view), members), |v, _, _| {
        matches!(v.connection, RoomConnection::Reconnecting { .. })
    });
    room.member_seeks("Mika".into(), 900.0);
    thread::sleep(Duration::from_millis(300));
    room.device_seems_gone();
    room.tick();
    thread::sleep(Duration::from_secs(3));
    let ahead = room.member_room_position("Mika".into()).expect("Mika's room has a place");
    assert!(ahead > 902.0, "the others play on without this seat: Mika at {ahead}");
    room.device_offline(false);
    let (_, _, read) =
        until_from(&engine, (Some(view), members), |_, _, r| !seeks(r).is_empty());
    let mika = room.member_room_position("Mika".into()).unwrap();
    let seek = *seeks(&read).last().unwrap();
    assert!(
        seek > mika - 0.5 && seek < mika + 2.0,
        "sought {seek} with the room at {mika}: {:?}",
        seeks(&read)
    );
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F116: a fresh joiner's feed read "Ada jumped from 0:00 to 12:11" in a room playing at
/// 24:11. Something a member wrote while the join waited (another answer, a line) ended the
/// wait, and the answer to this seat's own ask came after it, heard as any write: the first
/// playhead this seat learned, said as a seek from 0:00 to where the answerer had it. What a
/// seat learns of the room first is where the room is, not something that just happened.
fn a_joiner_hearing_a_member_before_its_answer(write: impl FnOnce(&kaeri_ffi::FfiFakeRoom)) {
    let host_root = tempfile::tempdir().expect("a temporary directory");
    let host = engine(&host_root);
    let room = Arc::clone(&host).start_fake_room();
    room.add_member("Mika".into());
    room.member_starts("Mika".into(), "9".into(), true);
    thread::sleep(Duration::from_millis(500));
    write(&room);
    thread::sleep(Duration::from_millis(500));
    room.answers_late(1_500);
    let asks = room.sync_asks();
    let root = tempfile::tempdir().expect("a temporary directory");
    let device = engine(&root);
    device.send(Command::Room(RoomCommand::Lobby {
        invite: Some(room.invite("Mika".into())),
        name: Some("Ada".into()),
        pick: None,
        anyway: true,
    }));
    // The join's own ask is out: Mika says something before its answer.
    let deadline = std::time::Instant::now() + PATIENCE;
    while room.sync_asks() < asks + 1 {
        assert!(std::time::Instant::now() < deadline, "no join ask");
        thread::sleep(Duration::from_millis(20));
    }
    room.member_says("Mika".into(), "hi".into());
    let (view, members, joined) = until(&device, |v, m, r| {
        r.iter().any(|e| matches!(e, Event::RoomJoined(_)))
            && m.iter().any(|m| m.you)
            && v.position.is_some_and(|p| p > 890.0)
    });
    thread::sleep(Duration::from_millis(1_500));
    device.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (_, _, later) = until_from(&device, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let said: Vec<_> = lines(&joined).into_iter().chain(lines(&later)).collect();
    assert!(
        !said.iter().any(|k| matches!(
            k,
            RoomMessageKind::Seeked { .. }
                | RoomMessageKind::Paused { .. }
                | RoomMessageKind::SkippedOpening { .. }
        )),
        "{said:?}"
    );
    std::mem::forget(room);
    device.shutdown();
    host.shutdown();
}

#[test]
fn a_joiner_answered_after_a_members_line_reads_no_jump() {
    a_joiner_hearing_a_member_before_its_answer(|room| room.member_seeks("Mika".into(), 900.0));
}

#[test]
fn a_joiner_answered_after_a_members_line_reads_no_pause() {
    a_joiner_hearing_a_member_before_its_answer(|room| {
        room.member_pauses("Mika".into());
        room.member_seeks("Mika".into(), 900.0);
    });
}

/// Johan's review build (f790e5604): a room rejoined from Recent rooms with no one else in it
/// and nothing kept on the relays never got a playhead. Its card read "Player closed" under
/// the member's own name, with no episode and no art, and Open the player did nothing. Alone,
/// the room starts again on the episode this device kept for it, at 0, written as a new room's
/// starter writes it; and the card names the show and episode from the start.
#[test]
fn a_room_rejoined_alone_starts_again_on_its_kept_episode() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = until(&engine, |v, m, _| {
        v.room_episode.as_ref().is_some_and(|e| !e.title.is_empty()) && m.iter().any(|m| m.you)
    });
    engine.send(Command::Room(RoomCommand::Leave));
    let (view, members, _) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomLeft { why: RoomLeftWhy::Left }))
    });
    // Everyone else is gone: no answer, and nothing on the relays.
    room.member_drops("Mika".into());
    room.member_drops("Ren".into());
    engine.send(Command::Room(RoomCommand::LoadRecent));
    let room_id = view.room_id.clone();
    let (_, _, read) = until_from(&engine, (Some(view), members), move |_, _, r| {
        r.iter().any(|e| {
            matches!(e, Event::RoomRecent(rooms) if rooms.iter().any(|x| x.room_id == room_id))
        })
    });
    let kept = read
        .iter()
        .find_map(|e| match e {
            Event::RoomRecent(rooms) => rooms.first().cloned(),
            _ => None,
        })
        .unwrap();
    engine.send(Command::Room(RoomCommand::Rejoin { room_id: kept.room_id.clone() }));
    let (view, members, joined) =
        until(&engine, |_, _, r| r.iter().any(|e| matches!(e, Event::RoomJoined(_))));
    // The card names the show and the episode, never the member in their place.
    let first = joined
        .iter()
        .find_map(|e| match e {
            Event::RoomJoined(v) => Some(v.clone()),
            _ => None,
        })
        .unwrap();
    let shown = first.room_episode.as_ref().expect("the kept room's episode on its card");
    assert_eq!((shown.id, shown.title.as_str()), (kept.id, kept.title.as_str()), "{first:?}");
    assert_eq!(shown.episode, kept.episode, "{first:?}");
    // The room starts again on that episode: said to the app, at 0, before play. It is said
    // inside the join, before RoomJoined, so it is in the join's read.
    let (id, episode) = (kept.id, kept.episode.clone());
    let started = move |r: &[Event]| {
        r.iter().any(|e| {
            matches!(e, Event::RoomStarted { id: i, episode: n, .. }
                if *i == id && *n == episode)
        })
    };
    assert!(started(&joined), "{joined:?}");
    // The feed says the room was picked up again, not started: it was this room all along.
    let said: Vec<_> = joined
        .iter()
        .filter_map(|e| match e {
            Event::RoomMessage(m) => Some(m.kind.clone()),
            _ => None,
        })
        .collect();
    assert!(
        said.iter().any(|k| matches!(k, RoomMessageKind::PickedUp { episode, .. }
            if *episode == kept.episode)),
        "{said:?}"
    );
    assert!(!said.iter().any(|k| matches!(k, RoomMessageKind::Started { .. })), "{said:?}");
    // The starter head is in place before RoomJoined: read from the join's view, not waited
    // for (a wait reads only events after it, and none need follow).
    assert!(view.before_play, "{view:?}");
    assert!(view.position.is_some_and(|p| p.abs() < 0.5), "{view:?}");
    assert_eq!(view.room_episode.as_ref().map(|e| e.episode.as_str()), Some(&*kept.episode));
    // Open the player opens it.
    engine.send(Command::Room(RoomCommand::OpenPlayer));
    let _ = until_from(&engine, (Some(view), members), move |_, _, r| started(r));
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F107: the invite shared from the room carried no title when the room's lookup had
/// not landed yet, and an invitee whose own lookup failed read "Title 900001". The link is
/// built again when the title lands and comes in a fresh view: the app reads the latest.
#[test]
fn the_invite_carries_the_title_once_it_lands() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    engine.send(Command::Room(RoomCommand::Lobby {
        invite: None,
        name: Some("Ada".into()),
        pick: Some(RoomEpisode {
            id: kaeri_core::ids::AnilistId::new(900_001),
            episode: "1".into(),
        }),
        anyway: false,
    }));
    let titled = |v: &RoomView| {
        let shown = v.room_episode.as_ref().map(|e| e.title.clone()).unwrap_or_default();
        let share = v.link.as_deref().and_then(|l| RoomShare::parse(l).ok().flatten());
        !shown.is_empty() && share.and_then(|s| s.title) == Some(shown)
    };
    let (view, _, _) = until(&engine, move |v, _, _| titled(v));
    let share = RoomShare::parse(view.link.as_deref().unwrap()).unwrap().unwrap();
    assert_eq!(share.title.as_deref(), Some("Stardust Wayfarer"), "{view:?}");
    assert_eq!(share.episode.as_deref(), Some("1"), "{view:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// Session F107: a title this device couldn't look up is no title. The room's card reads a
/// stand-in, but the invite carries none rather than "Title <id>" for the invitee to show.
#[test]
fn an_invite_never_carries_a_stand_in_title() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    let id = kaeri_core::ids::AnilistId::new(987_654);
    engine.send(Command::Room(RoomCommand::Lobby {
        invite: None,
        name: Some("Ada".into()),
        pick: Some(RoomEpisode { id, episode: "2".into() }),
        anyway: false,
    }));
    // The lookup failed: the card's stand-in is in.
    let (view, _, _) = until(&engine, |v, _, _| {
        v.room_episode.as_ref().is_some_and(|e| !e.title.is_empty()) && v.link.is_some()
    });
    let share = RoomShare::parse(view.link.as_deref().unwrap()).unwrap().unwrap();
    assert_eq!(share.title, None, "{view:?}");
    assert_eq!(share.episode.as_deref(), Some("2"), "{view:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// E20 (0.6.1): a reaction's tick on the timeline belongs to the episode it was made in. After
/// an Up next roll the room said its roll's line with the old marks and nothing after the
/// marks were cleared, so the ticks stayed on the next episode's timeline.
#[test]
fn reaction_marks_leave_the_timeline_with_their_episode() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) =
        until(&engine, |v, m, _| v.room_episode.is_some() && m.iter().any(|m| m.you));
    room.member_reacts("Mika".into(), kaeri_model::room::Reaction::Laugh, 120.0);
    let (view, members, _) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(c) if !c.marks.is_empty()))
    });
    room.member_moves_on("Mika".into(), "10".into());
    // The conversation the roll leaves is the last said by the time it starts the new episode:
    // the roll's own line goes out first, with the marks, and without them after.
    let (_, _, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomStarted { episode, .. } if episode == "10"))
    });
    let last = read
        .iter()
        .rev()
        .find_map(|e| match e {
            Event::RoomChat(c) => Some(c.clone()),
            _ => None,
        })
        .unwrap();
    assert!(last.marks.is_empty(), "{:?}", last.marks);
    std::mem::forget(room);
    engine.shutdown();
}

/// What a refresh of the relays showed here, in the events `read`: every drop to Reconnecting,
/// every relay read down, and every time this device's own row read Reconnecting.
fn a_refresh_showed(read: &[Event]) -> Vec<String> {
    let mut shown = Vec::new();
    for event in read {
        match event {
            Event::RoomJoined(v) | Event::RoomState(v) => {
                if matches!(v.connection, RoomConnection::Reconnecting { .. }) {
                    shown.push(format!("connection {:?}", v.connection));
                }
                let down = v.relays.iter().filter(|r| !r.healthy).count();
                if down > 0 {
                    shown.push(format!("{down} of {} relays down", v.relays.len()));
                }
            }
            Event::RoomMembers(m) if your_row(m) == Some(MemberState::Reconnecting) => {
                shown.push("your row Reconnecting".to_owned());
            }
            _ => {}
        }
    }
    shown
}

/// Watching in a room whose relays refresh as a real pool does, the answers to this device's
/// asks 1.5 s late, settled: the view, members, and Mika's fake.
fn watching_with_refreshing_relays(
    engine: &Arc<FfiEngine>,
) -> (Arc<kaeri_ffi::FfiFakeRoom>, Option<RoomView>, Vec<RoomMember>) {
    let room = Arc::clone(engine).start_fake_room();
    room.relays_refresh_like_a_pool();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) = until(engine, |v, m, _| {
        v.playing
            && v.position.is_some()
            && your_row(m).is_some_and(|s| s != MemberState::Reconnecting)
    });
    thread::sleep(Duration::from_secs(2));
    room.answers_late(1_500);
    (room, Some(view), members)
}

/// 0.6.1 A4: back in the foreground, the app's sockets open again (a refresh closes them all at
/// once), and this device asked the room where it was afresh. The room read Reconnecting for
/// the reopen, and this device's own row read Reconnecting until the answer came, though
/// nothing had gone wrong.
#[test]
fn coming_back_to_the_app_reads_as_nothing_happened() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let (room, view, members) = watching_with_refreshing_relays(&engine);
    engine.send(Command::AppPhase {
        phase: kaeri_model::command::AppState::Background { playing: true },
    });
    thread::sleep(Duration::from_millis(300));
    engine.send(Command::AppPhase { phase: kaeri_model::command::AppState::Foreground });
    thread::sleep(Duration::from_secs(3));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (view, _, read) = until_from(&engine, (view, members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let shown = a_refresh_showed(&read);
    assert!(shown.is_empty(), "the return showed {shown:?}");
    // It still asked, and took the room's place.
    let here = view_position(&view).unwrap();
    let there = room.member_room_position("Mika".into()).unwrap();
    assert!((here - there).abs() < 1.0, "this room {here:.3} against Mika's {there:.3}");
    std::mem::forget(room);
    engine.shutdown();
}

/// 0.6.1 E22 (R1r step 8b): 4.3 s after Android's network came back, all three relays dropped
/// together and were back within 0.47 s. The phone reported a second path change (another
/// transport took over), and every path change refreshes the relays: the room showed "2 of 3
/// relays aren't answering" and Reconnecting for a reopen it made itself.
#[test]
fn a_network_change_reopens_the_relays_without_showing_a_drop() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let (room, view, members) = watching_with_refreshing_relays(&engine);
    engine.send(Command::NetworkPath { cellular: true, constrained: false, offline: false });
    thread::sleep(Duration::from_secs(3));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (view, _, read) = until_from(&engine, (view, members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let shown = a_refresh_showed(&read);
    assert!(shown.is_empty(), "the path change showed {shown:?}");
    assert_eq!(view.connection, RoomConnection::Connected);
    assert!(view.relays.iter().all(|r| r.healthy), "{:?}", view.relays);
    std::mem::forget(room);
    engine.shutdown();
}

/// The rows named `name`.
fn rows_named<'a>(members: &'a [RoomMember], name: &str) -> Vec<&'a RoomMember> {
    members.iter().filter(|m| m.name == name).collect()
}

/// 0.6.1 E17 (R1r step 9c): Linux and Juniper relaunched on fresh homes, so each came back as a
/// new member under its old name. The old ones went quiet: two Linux rows and two Juniper rows
/// for 3 minutes, then "Linux left" and "Juniper left" while both were still in the room. A new
/// member with the same name and kind replaces its quiet self: one row, no "left" line.
#[test]
fn a_member_relaunched_afresh_replaces_its_quiet_self() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) =
        until(&engine, |v, m, _| v.playing && rows_named(m, "Ren").len() == 1);
    let old = rows_named(&members, "Ren")[0].id.clone();
    room.member_relaunches_fresh("Ren".into(), false);
    let (view, members, _) = until_from(&engine, (Some(view), members), move |_, m, _| {
        let ren = rows_named(m, "Ren");
        ren.len() == 1 && ren[0].id != old && ren[0].state != MemberState::Reconnecting
    });
    room.relaunched_go_past_left();
    thread::sleep(Duration::from_secs(2));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (_, members, read) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let left = read.iter().any(|e| {
        matches!(e, Event::RoomMessage(m)
            if matches!(&m.kind, RoomMessageKind::Left { name } if name == "Ren"))
    });
    assert!(!left, "said Ren left while Ren is here");
    assert_eq!(rows_named(&members, "Ren").len(), 1, "{members:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// 0.6.1 E17, the other side: two people with one name, both there, are two rows throughout.
#[test]
fn two_live_members_with_one_name_keep_two_rows() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let (view, members, _) =
        until(&engine, |v, m, _| v.playing && rows_named(m, "Ren").len() == 1);
    room.member_relaunches_fresh("Ren".into(), true);
    let (view, members, _) =
        until_from(&engine, (Some(view), members), |_, m, _| rows_named(m, "Ren").len() == 2);
    // Past a heartbeat and the quiet allowance: both still speak, so both stay.
    thread::sleep(Duration::from_secs(25));
    engine.send(Command::Room(RoomCommand::Say { text: "marker".into() }));
    let (_, members, _) = until_from(&engine, (Some(view), members), |_, _, r| {
        r.iter().any(|e| matches!(e, Event::RoomChat(_)))
    });
    let ren = rows_named(&members, "Ren");
    assert_eq!(ren.len(), 2, "{members:?}");
    assert!(ren.iter().all(|m| m.state != MemberState::Reconnecting), "{ren:?}");
    std::mem::forget(room);
    engine.shutdown();
}

/// 0.6.1 E22, the lead's follow-up: a path report that moves no socket (Low Data Mode turned on
/// or off, the same transport, still online) leaves the relays open. One that changes the
/// transport still reopens them: the old one's sockets are going.
#[test]
fn low_data_mode_alone_leaves_the_relays_open() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let engine = engine(&root);
    let room = Arc::clone(&engine).start_fake_room();
    assert!(room.stage(FfiRoomScene::Watching));
    let _ = until(&engine, |v, _, _| v.playing && v.position.is_some());
    let before = room.refreshes();
    engine.send(Command::NetworkPath { cellular: false, constrained: true, offline: false });
    thread::sleep(Duration::from_secs(1));
    assert_eq!(room.refreshes(), before, "Low Data Mode reopened the relays");
    engine.send(Command::NetworkPath { cellular: true, constrained: true, offline: false });
    thread::sleep(Duration::from_secs(1));
    assert_eq!(room.refreshes(), before + 1, "a new transport didn't reopen them");
    std::mem::forget(room);
    engine.shutdown();
}
