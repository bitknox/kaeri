//! The rules of waits, playing, words and timeouts, as tables.

use super::*;
use crate::wire::{Body, Ep, Message, StateCode, Status, VERSION};

fn ep() -> Ep {
    Ep(4242, "9".into())
}

/// A room seen from `me` ("a"), with `others` said Hello at 0.
fn room(others: &[&str]) -> Room {
    let mut room = Room::new("a", "Ada", "pa", 0);
    for mid in others {
        room.hear(
            body(
                mid,
                Message::Hello {
                    name: mid.to_uppercase(),
                    app: "0.6".into(),
                    caps: vec![],
                    idpk: String::new(),
                    idsig: String::new(),
                },
                Status::default(),
            ),
            0,
        );
    }
    room
}

/// A body from `mid`, its counter above every one before it, as a sender's are.
/// Hearing in these tests: a body made with no time of its own (`t` 0) was written as it is
/// heard; one with a time keeps it (a late one).
trait Hear {
    fn hear(&mut self, body: Body, now: i64) -> Vec<Happening>;
}

impl Hear for Room {
    fn hear(&mut self, mut body: Body, now: i64) -> Vec<Happening> {
        if body.t == 0 {
            body.t = now;
        }
        self.receive(body, now)
    }
}

fn body(mid: &str, m: Message, st: Status) -> Body {
    static CTR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let ctr = CTR.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Body { v: VERSION, from: format!("p{mid}"), mid: mid.into(), ctr, t: 0, st, m }
}

/// A body with its counter given: what a member said, in the order they said it.
fn numbered(mid: &str, m: Message, st: Status, ctr: u64) -> Body {
    Body { ctr, ..body(mid, m, st) }
}

fn watching(rdy: Option<u64>) -> Status {
    Status { s: StateCode::Watching, ep: Some(ep()), rdy, play: true, ..Status::default() }
}

fn loading() -> Status {
    Status { s: StateCode::Loading, ep: Some(ep()), ..Status::default() }
}

fn status(room: &mut Room, mid: &str, st: Status, now: i64) {
    room.hear(body(mid, Message::Status, st), now);
}

/// Start the room on the episode, playing, ready here.
fn start(room: &mut Room, now: i64) -> u64 {
    let head = room
        .write(
            now,
            now,
            |h| {
                h.play = true;
                h.cause = Cause::Episode;
            },
            Some(ep()),
        )
        .unwrap();
    room.set_status(watching(Some(head.wseq)), now);
    head.wseq
}

#[test]
fn the_room_waits_for_a_loader_and_plays_when_it_is_ready() {
    let mut room = room(&["r"]);
    let wseq = start(&mut room, 0);
    status(&mut room, "r", loading(), 10);
    assert_eq!(room.waited(10).iter().map(|w| w.mid.as_str()).collect::<Vec<_>>(), ["r"]);
    assert!(!room.playing());
    status(&mut room, "r", watching(Some(wseq)), 6_000);
    assert!(room.waited(6_000).is_empty());
    // Before play, a count of 3 s.
    assert_eq!(room.starts_at(), Some(9_000));
    room.settle(9_000);
    assert!(room.playing());
    assert_eq!(room.position(11_000), Some(2.0));
    assert_eq!(room.word(room.member("r").unwrap(), 11_000), Word::Watching);
}

#[test]
fn a_peer_that_has_not_heard_the_write_is_still_waited_for() {
    let mut room = room(&["r"]);
    status(&mut room, "r", watching(Some(0)), 0);
    start(&mut room, 0);
    assert_eq!(room.waited(100).len(), 1, "Ren still answers the old wait");
}

#[test]
fn carry_on_plays_past_the_waited_and_they_join_quietly() {
    let mut room = room(&["r", "m"]);
    let wseq = start(&mut room, 0);
    status(&mut room, "m", watching(Some(wseq)), 0);
    status(&mut room, "r", loading(), 0);
    room.settle(5_000);
    let waited: Vec<Mid> = room.waited(21_000).into_iter().map(|w| w.mid).collect();
    room.write(
        21_000,
        21_000,
        |h| {
            h.play = true;
            h.cause = Cause::CarryOn;
            h.carry.extend(waited);
        },
        None,
    );
    assert!(room.waited(21_000).is_empty());
    assert!(room.playing());
    assert_eq!(room.carried_past(21_000).len(), 1);
}

#[test]
fn a_stall_holds_the_room_only_for_the_staller() {
    let mut room = room(&["r", "m"]);
    let wseq = start(&mut room, 0);
    status(&mut room, "m", watching(Some(wseq)), 0);
    status(&mut room, "r", watching(Some(wseq)), 0);
    room.settle(3_000);
    assert!(room.playing());
    // Ren writes the stall; Mika hasn't answered it, yet only Ren holds the room.
    let mut ren = room.playhead().unwrap().clone();
    ren.seq += 1;
    ren.cause = Cause::Stall;
    ren.wseq = ren.seq;
    ren.by = "r".into();
    room.hear(
        body(
            "r",
            Message::Playhead(ren),
            Status { s: StateCode::Buffering, ..watching(Some(wseq)) },
        ),
        10_000,
    );
    let waited = room.waited(10_000);
    assert_eq!(waited.len(), 1);
    assert_eq!((waited[0].mid.as_str(), waited[0].reason), ("r", Reason::Buffering));
}

#[test]
fn nobody_waits_for_a_dropped_connection() {
    let mut room = room(&["r"]);
    start(&mut room, 0);
    status(&mut room, "r", loading(), 0);
    assert!(!room.waited(39_000).is_empty());
    room.settle(41_000);
    assert!(room.waited(41_000).is_empty());
    assert_eq!(room.word(room.member("r").unwrap(), 41_000), Word::Reconnecting);
    room.settle(181_000);
    assert_eq!(room.word(room.member("r").unwrap(), 181_000), Word::Left);
}

#[test]
fn a_backgrounded_member_reads_reconnecting_later_and_left_after_ten_minutes() {
    let mut room = room(&["r"]);
    start(&mut room, 0);
    status(
        &mut room,
        "r",
        Status { s: StateCode::PlayerClosed, bg: true, hb: 30, ..Status::default() },
        0,
    );
    assert_eq!(room.word(room.member("r").unwrap(), 60_000), Word::PlayerClosed);
    assert_eq!(room.word(room.member("r").unwrap(), 76_000), Word::Reconnecting);
    room.settle(200_000);
    assert_ne!(room.word(room.member("r").unwrap(), 200_000), Word::Left);
    room.settle(601_000);
    assert_eq!(room.word(room.member("r").unwrap(), 601_000), Word::Left);
}

/// Session F5: a later launch of an app the system ended says goodbye as the same member, from a
/// new session: a "bye" Hello, then a Leave. A member still Reconnecting goes Left with one
/// "left"; one the silence already made Left hears nothing more, neither "joined" nor "left".
#[test]
fn a_goodbye_from_a_later_launch_says_left_once_and_never_joined() {
    let bye = |mid: &str, ctr: u64| {
        let hello = Message::Hello {
            name: mid.to_uppercase(),
            app: "0.6".into(),
            caps: vec![crate::wire::CAP_BYE.into()],
            idpk: String::new(),
            idsig: String::new(),
        };
        Body { from: format!("{mid}-later"), ctr, ..body(mid, hello, Status::default()) }
    };
    let leave = |mid: &str, ctr: u64| Body {
        from: format!("{mid}-later"),
        ctr,
        ..body(mid, Message::Leave, Status::default())
    };
    let said = |out: &[Happening]| -> Vec<&'static str> {
        out.iter()
            .filter_map(|h| match h {
                Happening::Joined { .. } => Some("joined"),
                Happening::Left { .. } => Some("left"),
                _ => None,
            })
            .collect()
    };
    let mut room = room(&["r", "s"]);
    start(&mut room, 0);
    // Ren went silent a minute ago: Reconnecting.
    assert_eq!(room.word(room.member("r").unwrap(), 60_000), Word::Reconnecting);
    let mut out = room.hear(bye("r", 1), 60_000);
    assert_eq!(room.word(room.member("r").unwrap(), 60_000), Word::Reconnecting, "not back");
    out.extend(room.hear(leave("r", 2), 60_000));
    assert_eq!(said(&out), ["left"]);
    assert_eq!(room.word(room.member("r").unwrap(), 60_000), Word::Left);

    // Sora went silent long ago: Left by the silence already.
    room.settle(200_000);
    assert_eq!(room.word(room.member("s").unwrap(), 200_000), Word::Left);
    let mut out = room.hear(bye("s", 1), 200_000);
    out.extend(room.hear(leave("s", 2), 200_000));
    assert!(said(&out).is_empty(), "{out:?}");
    assert_eq!(room.word(room.member("s").unwrap(), 200_000), Word::Left);
}

/// R1r (0.6.1, E14): two members went silent for good, Linux a moment before Juniper. A device
/// in the room all along and a newcomer that only knew them from a sync answer's roster said
/// "left" for them in opposite orders: the newcomer dated both from the answer, so both went
/// Left in the same settle, in member-id order. Every device says them in the order they went
/// silent, however often it settles, and as soon.
#[test]
fn members_gone_silent_go_left_in_one_order_on_every_device() {
    let hb = |mid: &str| body(mid, Message::Heartbeat, watching(None));
    // Ada, in the room all along: Linux ("l") last heard at 9.7 s, Juniper ("j") at 10 s.
    let mut ada = room(&["l", "j"]);
    start(&mut ada, 0);
    ada.hear(hb("l"), 9_700);
    ada.hear(hb("j"), 10_000);
    // Nia joins at 60 s and learns of both only from Ada's answer.
    let mut nia = Room::new("n", "Nia", "pn", 60_000);
    nia.asking_at("q", 60_000);
    let answer = ada.sync_answer("q", 60_000);
    nia.hear(body("a", answer, watching(None)), 60_000);
    assert!(nia.member("l").is_some() && nia.member("j").is_some(), "both in Nia's roster");

    // Ada settles once a second; Nia's settle comes late, once both are long gone.
    let mut ada_said = Vec::new();
    for now in (60_000..=400_000).step_by(1_000) {
        ada.settle(now);
        ada_said.extend(ada.take_expired());
    }
    nia.hear(hb("a"), 399_000);
    nia.settle(400_000);
    let nia_said = nia.take_expired();
    assert_eq!(ada_said, ["l", "j"], "Ada: in the order they went silent");
    assert_eq!(nia_said, ada_said, "Nia says them as Ada does");

    // And as soon: Nia reads both Left by 191 s, as Ada does, not 3 minutes after her join.
    let mut nia = Room::new("n", "Nia", "pn", 60_000);
    nia.asking_at("q", 60_000);
    nia.hear(body("a", ada_answer_before_they_left(), watching(None)), 60_000);
    nia.settle(191_000);
    assert_eq!(nia.take_expired(), ["l", "j"], "both Left by 191 s, as at Ada's");
}

/// Ada's answer at 60 s, with Linux last heard at 9.7 s and Juniper at 10 s.
fn ada_answer_before_they_left() -> Message {
    let mut ada = room(&["l", "j"]);
    start(&mut ada, 0);
    ada.hear(body("l", Message::Heartbeat, watching(None)), 9_700);
    ada.hear(body("j", Message::Heartbeat, watching(None)), 10_000);
    ada.sync_answer("q", 60_000)
}

/// An answer from a peer before 0.6.1 says nothing of when it last heard each member: the
/// newcomer dates them from the answer, as before.
#[test]
fn a_roster_entry_with_no_last_heard_is_dated_from_the_answer() {
    let mut answer = ada_answer_before_they_left();
    if let Message::SyncAns { roster, .. } = &mut answer {
        let mut json = serde_json::to_value(&*roster).unwrap();
        for entry in json.as_array_mut().unwrap() {
            entry.as_object_mut().unwrap().remove("heard_ms_ago");
        }
        *roster = serde_json::from_value(json).unwrap();
    }
    let mut nia = Room::new("n", "Nia", "pn", 60_000);
    nia.asking_at("q", 60_000);
    nia.hear(body("a", answer, watching(None)), 60_000);
    nia.hear(body("a", Message::Heartbeat, watching(None)), 200_000);
    nia.settle(239_000);
    assert!(nia.take_expired().is_empty(), "heard as of the answer: not Left before 240 s");
    nia.settle(241_000);
    let mut gone = nia.take_expired();
    gone.sort();
    assert_eq!(gone, ["j", "l"]);
}

#[test]
fn dont_wait_and_other_states_leave_the_wait() {
    for st in [
        Status { dw: true, ..loading() },
        Status { s: StateCode::Choosing, ..Status::default() },
        Status { s: StateCode::NoSource, ..Status::default() },
        Status { s: StateCode::PlayerClosed, ..Status::default() },
        Status { ep: Some(Ep(4242, "8".into())), ..watching(None) },
        Status { rejoin: true, ..loading() },
    ] {
        let mut room = room(&["r"]);
        start(&mut room, 0);
        status(&mut room, "r", st.clone(), 0);
        assert!(room.waited(0).is_empty(), "{st:?}");
    }
}

/// 0.6.1 E13: a member the room waits for and hasn't heard for 15 s reads Reconnecting, and is
/// still waited for, its reason Reconnecting; heard again, it is back to its own word.
#[test]
fn a_waited_member_unheard_for_fifteen_seconds_reads_reconnecting() {
    let mut room = room(&["r"]);
    let wseq = start(&mut room, 0);
    status(&mut room, "r", watching(Some(wseq)), 0);
    room.settle(3_000);
    let seek = room
        .write(
            5_000,
            5_000,
            |h| {
                h.pos = 600.0;
                h.cause = Cause::Seek;
            },
            None,
        )
        .expect("the seek");
    room.set_status(watching(Some(seek.wseq)), 5_000);
    let r = |room: &Room| room.member("r").unwrap().clone();
    // Last heard at 0: at 14 s the room waits for it seeking; past 15 s, reconnecting.
    assert_eq!(room.waited(14_000)[0].reason, Reason::Seeking);
    assert_ne!(room.word(&r(&room), 14_000), Word::Reconnecting);
    assert_eq!(room.waited(15_500)[0].reason, Reason::Reconnecting);
    assert_eq!(room.word(&r(&room), 15_500), Word::Reconnecting);
    // Heard again (not yet ready): back to seeking.
    status(&mut room, "r", watching(None), 16_000);
    assert_eq!(room.waited(16_500)[0].reason, Reason::Seeking);
    assert_ne!(room.word(&r(&room), 16_500), Word::Reconnecting);
}

/// 0.6.1 E12: a member frozen through a wait and carried past still says Watching, but not
/// ready for that wait: it is still coming (Loading, counted from the carry-on, named in the
/// carry-on line) until its status says it caught up.
#[test]
fn a_member_carried_past_without_a_live_word_is_still_coming() {
    let mut room = room(&["r"]);
    let wseq = start(&mut room, 0);
    status(&mut room, "r", watching(Some(wseq)), 0);
    room.settle(3_000);
    let seek = room
        .write(
            5_000,
            5_000,
            |h| {
                h.pos = 600.0;
                h.cause = Cause::Seek;
            },
            None,
        )
        .expect("the seek");
    // Heard lately (a heartbeat), but not ready for the seek's wait.
    status(&mut room, "r", watching(Some(wseq)), 24_000);
    room.write(
        25_000,
        25_000,
        |h| {
            h.play = true;
            h.cause = Cause::CarryOn;
            h.carry.push("r".into());
        },
        None,
    );
    let r = |room: &Room| room.member("r").unwrap().clone();
    assert_eq!(room.word(&r(&room), 26_000), Word::Loading);
    assert_eq!(room.coming_since(&r(&room)), Some(25_000));
    assert_eq!(room.carried_past(26_000).len(), 1);
    // Heard just before the carry-on: Loading between heartbeats, which come every 15 s once
    // carried past (and from 0.6.0 devices).
    assert_eq!(room.word(&r(&room), 39_500), Word::Loading);
    status(&mut room, "r", watching(Some(seek.wseq)), 27_000);
    assert_eq!(room.word(&r(&room), 27_000), Word::Watching);
    assert!(room.carried_past(27_000).is_empty());
}

/// 0.6.1 E13: someone the room waited for and couldn't hear read Reconnecting; carried past,
/// they stay Reconnecting, not Loading, until they're heard again.
#[test]
fn a_member_unheard_when_the_room_carried_on_stays_reconnecting_until_heard() {
    let mut room = room(&["r"]);
    let wseq = start(&mut room, 0);
    status(&mut room, "r", watching(Some(wseq)), 0);
    room.settle(3_000);
    room.write(
        5_000,
        5_000,
        |h| {
            h.pos = 600.0;
            h.cause = Cause::Seek;
        },
        None,
    )
    .expect("the seek");
    let r = |room: &Room| room.member("r").unwrap().clone();
    // Last heard at 0: by 16 s the wait reads Reconnecting.
    assert_eq!(room.word(&r(&room), 16_000), Word::Reconnecting);
    room.write(
        25_000,
        25_000,
        |h| {
            h.play = true;
            h.cause = Cause::CarryOn;
            h.carry.push("r".into());
        },
        None,
    );
    assert_eq!(room.word(&r(&room), 26_000), Word::Reconnecting);
    assert_eq!(room.carried_past(26_000).len(), 1, "still named as coming");
    // Heard again (a heartbeat), not yet caught up: Loading.
    status(&mut room, "r", watching(Some(wseq)), 30_000);
    assert_eq!(room.word(&r(&room), 30_000), Word::Loading);
}

/// 0.6.1 E11: right after the room moves on, a member still on the last episode is on its way
/// (its next status is a relay hop behind): Loading, and On episode once the grace is up.
#[test]
fn a_member_on_the_last_episode_reads_loading_through_a_roll() {
    let mut room = room(&["r"]);
    let wseq = start(&mut room, 0);
    status(&mut room, "r", watching(Some(wseq)), 0);
    room.settle(3_000);
    room.write(
        10_000,
        10_000,
        |h| {
            h.cause = Cause::MoveOn;
            h.pos = 0.0;
            h.play = true;
        },
        Some(Ep(4242, "10".into())),
    );
    let word = |room: &Room, now| room.word(room.member("r").unwrap(), now);
    assert_eq!(word(&room, 10_500), Word::Loading);
    assert!(room.on_the_way(room.member("r").unwrap(), 10_500));
    assert_eq!(room.rolled_at(), Some(10_000));
    assert_eq!(word(&room, 10_000 + ROLL_GRACE_MS), Word::OtherEpisode);
}

#[test]
fn words_follow_the_table() {
    let mut room = room(&["r"]);
    let wseq = start(&mut room, 0);
    status(&mut room, "r", watching(Some(wseq)), 0);
    assert_eq!(room.word(room.member("r").unwrap(), 0), Word::Ready);
    room.settle(3_000);
    room.write(
        5_000,
        5_000,
        |h| {
            h.play = false;
            h.cause = Cause::Pause;
        },
        None,
    );
    assert_eq!(room.word(room.member("r").unwrap(), 5_000), Word::Paused);
    assert!(room.paused_room(room.member("a").unwrap()));
    status(&mut room, "r", Status { ep: Some(Ep(4242, "8".into())), ..watching(None) }, 5_000);
    assert_eq!(room.word(room.member("r").unwrap(), 5_000), Word::OtherEpisode);
}

#[test]
fn concurrent_writes_agree_on_the_earlier_one() {
    let mut room = room(&["m"]);
    start(&mut room, 0);
    room.settle(3_000);
    let base = room.playhead().unwrap().clone();
    let mut pause = base.clone();
    pause.seq += 1;
    pause.t = 100;
    pause.play = false;
    pause.cause = Cause::Pause;
    pause.pk = "pa".into();
    let mut play = base;
    play.seq = pause.seq;
    play.t = 400;
    play.cause = Cause::Play;
    play.pk = "pm".into();
    room.apply(play, 4_000);
    room.apply(pause.clone(), 4_000);
    assert_eq!(room.playhead().unwrap().cause, Cause::Pause);
}

#[test]
fn names_are_made_unique() {
    let room = room(&["r"]);
    assert_eq!(room.free_name("R"), "R 2");
    assert_eq!(room.free_name("Sol"), "Sol");
}

/// Session F40: Windows, alone and paused, read "You're 1 s behind · catching up": a Behind said
/// before the pause stuck through it. A paused room has no one behind.
#[test]
fn a_paused_room_reads_paused_not_behind() {
    let mut room = room(&["r"]);
    let wseq = start(&mut room, 0);
    room.settle(3_000);
    let behind = Status { s: StateCode::Behind, ..watching(Some(wseq)) };
    status(&mut room, "r", behind.clone(), 4_000);
    let ren = |room: &Room, now| room.word(room.member("r").unwrap(), now);
    assert_eq!(ren(&room, 4_000), Word::Behind, "playing: behind");
    room.write(
        5_000,
        5_000,
        |h| {
            h.play = false;
            h.cause = Cause::Pause;
        },
        None,
    )
    .unwrap();
    status(&mut room, "r", behind, 5_100);
    assert_eq!(ren(&room, 5_100), Word::Paused, "paused: no one behind");
}

/// Session F40: alone, there is no one to be behind; with someone else in the room, there is.
#[test]
fn behind_needs_someone_else_in_the_room() {
    let mut room = room(&[]);
    let wseq = start(&mut room, 0);
    room.settle(3_000);
    room.set_status(Status { s: StateCode::Behind, ..watching(Some(wseq)) }, 4_000);
    let me = |room: &Room, now| room.word(room.member("a").unwrap(), now);
    assert_eq!(me(&room, 4_000), Word::Watching, "alone");
    let hello = Message::Hello {
        name: "Ren".into(),
        app: "0.6".into(),
        caps: vec![],
        idpk: String::new(),
        idsig: String::new(),
    };
    room.hear(body("r", hello, watching(Some(wseq))), 4_100);
    assert_eq!(me(&room, 4_100), Word::Behind, "with Ren here");
}

#[test]
fn a_late_joiner_starts_at_the_answered_place() {
    let mut mika = room(&[]);
    start(&mut mika, 0);
    mika.settle(3_000);
    let answer = mika.sync_answer("n", 13_000);
    let mut ren = Room::new("r", "Ren", "pr", 13_000);
    ren.asking("n");
    ren.hear(body("a", answer, watching(Some(1))), 13_100);
    assert!(ren.playing());
    assert_eq!(ren.position(13_100), Some(10.0));
    assert!(!ren.before_play());
    assert_eq!(ren.members().len(), 2);
}

#[test]
fn a_members_older_word_coming_late_changes_nothing_of_theirs() {
    // Their events come by several relays, each in its own time: a Status said before another
    // can arrive after it, and a receiver takes it (it wasn't seen yet).
    let n = 1_000_000;
    let mut room = room(&["m"]);
    room.hear(numbered("m", Message::Status, watching(Some(1)), n + 2), 100);
    room.hear(numbered("m", Message::Status, loading(), n + 1), 200);
    assert_eq!(room.member("m").unwrap().status.s, StateCode::Watching);
    // Gone: something said before the Leave doesn't bring them back.
    room.hear(numbered("m", Message::Leave, watching(Some(1)), n + 4), 300);
    room.hear(numbered("m", Message::Status, watching(Some(1)), n + 3), 400);
    assert!(room.member("m").unwrap().left_at.is_some());
    // Back with something newer.
    room.hear(numbered("m", Message::Status, watching(Some(1)), n + 5), 500);
    assert!(room.member("m").unwrap().left_at.is_none());
    // A restart is a new session, its counter from the start again: newer all the same.
    room.hear(
        Body { from: "pm-again".into(), ..numbered("m", Message::Status, loading(), 1) },
        600,
    );
    assert_eq!(room.member("m").unwrap().status.s, StateCode::Loading);
}

#[test]
fn an_older_answer_coming_late_keeps_the_newer_place() {
    let mut mika = room(&[]);
    start(&mut mika, 0);
    mika.settle(3_000);
    let older = mika.sync_answer("n1", 13_000);
    let newer = mika.sync_answer("n2", 23_000);
    let mut ren = Room::new("r", "Ren", "pr", 23_000);
    ren.asking("n1");
    ren.asking("n2");
    ren.hear(numbered("a", newer, watching(Some(1)), 1_000_002), 23_100);
    ren.hear(numbered("a", older, watching(Some(1)), 1_000_001), 23_200);
    let at = ren.position(23_200).unwrap();
    assert!(at > 19.0, "{at}");
}

/// Three relays, health bits per member (bit i: relay i works there).
fn relayed(others: &[&str]) -> Room {
    let mut room = room(others);
    room.set_relays(
        vec![
            "wss://one.example".into(),
            "wss://two.example".into(),
            "wss://three.example".into(),
        ],
        1,
    );
    room
}

fn health(room: &mut Room, mid: &str, ok: u8, now: i64) {
    if mid == "a" {
        let st = Status { ok, ..room.my_status().clone() };
        room.set_status(st, now);
    } else {
        status(room, mid, Status { ok, ..watching(None) }, now);
    }
}

#[test]
fn a_relay_the_majority_cant_reach_for_a_minute_is_swapped_for_a_spare() {
    let spares = ["wss://two.example".to_owned(), "wss://spare.example".to_owned()];
    let mut room = relayed(&["r", "s"]);
    // Relay 1 (two.example) fails for Ada and Ren; Sol still has it. Two of three: a majority.
    for now in [0, 30_000] {
        health(&mut room, "a", 0b101, now);
        health(&mut room, "r", 0b101, now);
        health(&mut room, "s", 0b111, now);
        assert_eq!(room.relay_change(now, &spares), None);
    }
    health(&mut room, "a", 0b101, 60_000);
    health(&mut room, "r", 0b101, 60_000);
    health(&mut room, "s", 0b111, 60_000);
    assert_eq!(
        room.relay_change(60_000, &spares),
        Some(vec![
            "wss://one.example".into(),
            "wss://spare.example".into(),
            "wss://three.example".into()
        ])
    );
}

#[test]
fn a_swap_heard_from_another_member_starts_the_minute_again() {
    // Ren swapped the dead relay first. The reports Ada holds still describe the old list, so
    // her own minute, already up, must not swap the fresh spare straight out for the next one.
    let spares = ["wss://spare.example".to_owned(), "wss://next.example".to_owned()];
    let mut room = relayed(&["r", "s"]);
    for now in [0, 59_000] {
        health(&mut room, "a", 0b011, now);
        health(&mut room, "r", 0b011, now);
        health(&mut room, "s", 0b011, now);
        assert_eq!(room.relay_change(now, &spares), None);
    }
    let swapped: Vec<String> = vec![
        "wss://one.example".into(),
        "wss://two.example".into(),
        "wss://spare.example".into(),
    ];
    room.set_relays(swapped.clone(), 2);
    assert_eq!(room.relay_change(60_000, &spares), None, "the old reports don't count");
    assert_eq!(room.relay_change(119_000, &spares), None);
    // Still unhealthy for everyone a minute after the change: then it goes too.
    let changed = room.relay_change(120_000, &spares).unwrap();
    assert_eq!(changed[2], "wss://next.example");
    // The same for adding one: a minute with too few relays before the change doesn't carry.
    let mut room = relayed(&["r", "s"]);
    health(&mut room, "a", 0b001, 0);
    health(&mut room, "r", 0b111, 0);
    health(&mut room, "s", 0b111, 0);
    assert_eq!(room.relay_change(0, &spares), None);
    room.set_relays(swapped, 2);
    assert_eq!(room.relay_change(60_000, &spares), None);
}

#[test]
fn one_members_trouble_never_evicts_a_relay_and_only_adds_one() {
    let spares = ["wss://spare.example".to_owned()];
    let mut room = relayed(&["r", "s"]);
    // Only Ada can't reach two relays: no majority, so nothing is evicted, but after a minute
    // with fewer than two healthy relays her device adds the spare.
    for now in [0, 59_000] {
        health(&mut room, "a", 0b001, now);
        health(&mut room, "r", 0b111, now);
        health(&mut room, "s", 0b111, now);
        assert_eq!(room.relay_change(now, &spares), None);
    }
    health(&mut room, "a", 0b001, 60_000);
    let changed = room.relay_change(60_000, &spares).unwrap();
    assert_eq!(changed.len(), 4);
    assert_eq!(changed[3], "wss://spare.example");
    // Members who never reported health don't count.
    let mut room = relayed(&["r"]);
    health(&mut room, "r", 0, 0);
    health(&mut room, "a", 0b111, 0);
    assert_eq!(room.relay_change(120_000, &spares), None);
}

#[test]
fn before_play_and_while_paused_the_room_waits_for_no_one() {
    // Nobody pressed Play: Ren still loading is a row, not a wait ("Not started yet").
    let mut room = room(&["r"]);
    let head = room
        .write(
            0,
            0,
            |h| {
                h.play = false;
                h.cause = Cause::Episode;
            },
            Some(ep()),
        )
        .unwrap();
    room.set_status(watching(Some(head.wseq)), 0);
    status(&mut room, "r", loading(), 10);
    assert!(room.waited(5_000).is_empty());
    assert_eq!(room.word(room.member("r").unwrap(), 5_000), Word::Loading);
    // Play for everyone: now the room waits for Ren.
    room.write(
        6_000,
        6_000,
        |h| {
            h.play = true;
            h.cause = Cause::Play;
        },
        None,
    )
    .unwrap();
    assert_eq!(room.waited(6_000).iter().map(|w| w.mid.as_str()).collect::<Vec<_>>(), ["r"]);
}

#[test]
fn a_member_loading_after_a_seek_is_waited_for_as_loading_as_its_row_says() {
    let mut room = room(&["r", "m"]);
    let wseq = start(&mut room, 0);
    status(&mut room, "m", watching(Some(wseq)), 0);
    status(&mut room, "r", watching(Some(wseq)), 0);
    room.settle(3_000);
    room.write(
        5_000,
        5_000,
        |h| {
            h.pos = 35.0;
            h.cause = Cause::Seek;
        },
        None,
    )
    .unwrap();
    // Mika seeks; Ada (here) is on it. Ren's player still seeks: Seeking.
    let wseq = room.playhead().unwrap().wseq;
    room.set_status(watching(Some(wseq)), 5_000);
    status(&mut room, "m", watching(Some(wseq)), 5_000);
    let waited = room.waited(5_500);
    assert_eq!((waited[0].mid.as_str(), waited[0].reason), ("r", Reason::Seeking));
    // Ren's player reopens the episode: Loading, in the wait and on the row alike.
    status(&mut room, "r", loading(), 6_000);
    let waited = room.waited(6_500);
    assert_eq!((waited[0].mid.as_str(), waited[0].reason), ("r", Reason::Loading));
    assert_eq!(room.word(room.member("r").unwrap(), 6_500), Word::Loading);
}

#[test]
fn a_stale_sync_answer_never_rewinds_the_room() {
    // Neon: Mika, not yet told of Ada's seek, answers a newcomer with the old playhead and its
    // clock; Ada took that answer's place and rewound by minutes.
    let mut ada = room(&[]);
    start(&mut ada, 0);
    ada.settle(3_000);
    let stale = ada.sync_answer("n", 13_000);
    ada.write(
        14_000,
        14_000,
        |h| {
            h.pos = 900.0;
            h.cause = Cause::Seek;
        },
        None,
    )
    .unwrap();
    ada.asking("n");
    ada.hear(body("m", stale, watching(Some(1))), 14_100);
    assert_eq!(ada.position(14_100), Some(900.0));
}

#[test]
fn a_sync_request_is_answered_in_turn_when_the_ones_before_stay_quiet() {
    // Neon: only rank 0 answered; one unreachable member and a newcomer heard nothing.
    let mut ada = room(&["m", "r"]);
    let nonce = (0..)
        .map(|i| format!("n{i}"))
        .find(|n| ada.rank(n, 0) == 2)
        .expect("a nonce that puts Ada last");
    ada.will_answer(&nonce, 0);
    assert!(ada.answers_due(0).is_empty());
    assert!(ada.answers_due(799).is_empty());
    assert_eq!(ada.answers_due(800), std::slice::from_ref(&nonce));
    // Someone before Ada answered: she stays quiet.
    ada.will_answer(&nonce, 1_000);
    let answer = Room::new("m", "Mika", "pm", 0).sync_answer(&nonce, 1_100);
    ada.hear(body("m", answer, watching(None)), 1_100);
    assert!(ada.answers_due(2_000).is_empty());
}

/// Session F25: a joiner whose relays were still coming up heard five answers at once, all
/// written 8 to 28 s before (others' joins, held by a relay). Each was anchored where it
/// arrived, not where it was written, and the oldest left the room 9 s behind for good.
#[test]
fn a_sync_answer_heard_late_is_placed_as_of_its_writing() {
    // Ada's room has played since 0; Kai joins and hears her answers late.
    let mut ada = room(&[]);
    start(&mut ada, 0);
    ada.settle(3_000);
    let answer = |at: i64| {
        let mut b = body("a", ada.sync_answer("n", at), watching(None));
        b.t = at;
        b
    };
    let (fresh, old, older) = (answer(37_000), answer(22_000), answer(9_000));
    let mut kai = Room::new("k", "Kai", "pk", 45_000);
    kai.asking("n");
    kai.hear(fresh, 45_000);
    kai.hear(old, 45_050);
    kai.hear(older, 45_100);
    let (want, got) = (ada.position(46_000).unwrap(), kai.position(46_000).unwrap());
    assert!((want - got).abs() < 0.2, "Kai's room at {got}, Ada's at {want}");
    // An answer whose age makes no sense (a clock far off) moves no place.
    let mut ren = Room::new("r", "Ren", "pr", 45_000);
    ren.asking("n");
    ren.hear(answer(37_000), 45_000);
    let mut wild = answer(37_000);
    wild.t = 45_000 + 120_000;
    ren.hear(wild, 45_100);
    let got = ren.position(46_000).unwrap();
    assert!((ada.position(46_000).unwrap() - got).abs() < 0.2, "Ren's room at {got}");
}

/// Ada's room plays from 0; Kai has heard her (heartbeats, each `skew` ms off by Kai's clock,
/// delivered in 50 ms), then hears her play on from 600, written at 30 s, `late` ms after.
fn heard_late(skew: i64, late: i64) -> (Room, Room) {
    let mut ada = room(&[]);
    let wseq = start(&mut ada, 0);
    ada.settle(3_000);
    let mut kai = Room::new("k", "Kai", "pk", 0);
    let mut hello = body(
        "a",
        Message::Hello {
            name: "Ada".into(),
            app: "0.6".into(),
            caps: vec![],
            idpk: String::new(),
            idsig: String::new(),
        },
        watching(Some(wseq)),
    );
    hello.t = 5_000 + skew;
    kai.hear(hello, 5_050);
    for at in [10_000, 15_000, 20_000, 25_000] {
        let mut beat = body("a", Message::Heartbeat, watching(Some(wseq)));
        beat.t = at + skew;
        kai.hear(beat, at + 50);
    }
    let head = ada
        .write(
            30_000,
            30_000,
            |h| {
                h.pos = 600.0;
                h.play = true;
                h.cause = Cause::Play;
            },
            None,
        )
        .unwrap();
    let mut b = body("a", Message::Playhead(head), watching(Some(wseq)));
    b.t = 30_000 + skew;
    kai.hear(b, 30_000 + 50 + late);
    (ada, kai)
}

/// Session F25 (iPad): frozen 29 s, it heard Ada's play-on from 600 24 s late and anchored it
/// where it heard it: its room ran 24 s behind everyone's for good.
#[test]
fn a_write_heard_late_plays_from_when_it_was_written() {
    let (ada, kai) = heard_late(0, 24_000);
    let now = 55_000;
    let (want, got) = (ada.position(now).unwrap(), kai.position(now).unwrap());
    assert!((want - got).abs() < 0.2, "Kai's room at {got}, Ada's at {want}");
}

/// Members whose clocks are a second apart still agree on the room's place, a write heard at
/// once or late: lateness is judged by each member's own delays.
#[test]
fn clocks_a_second_apart_agree_on_the_rooms_place() {
    for (skew, late) in [(1_000, 0), (-1_000, 0), (1_000, 5_000), (-1_000, 5_000)] {
        let (ada, kai) = heard_late(skew, late);
        let now = 40_000;
        let (want, got) = (ada.position(now).unwrap(), kai.position(now).unwrap());
        assert!(
            (want - got).abs() < 0.2,
            "skew {skew}, late {late}: Kai at {got}, Ada at {want}"
        );
    }
}

#[test]
fn a_sync_answer_whose_playhead_lost_the_tie_applies_no_place() {
    // Neon: Mika's seek tied Ada's pause on seq and lost on time; a sync answer carrying it
    // still moved Ada's place, because only the seq was compared.
    let mut ada = room(&[]);
    start(&mut ada, 0);
    ada.settle(3_000);
    let mut answer = ada.sync_answer("n", 13_000);
    let mine = ada
        .write(
            14_000,
            14_000,
            |h| {
                h.pos = 720.0;
                h.play = false;
                h.cause = Cause::Pause;
            },
            None,
        )
        .unwrap();
    if let Message::SyncAns { playhead: Some(h), now_pos, playing_now, .. } = &mut answer {
        (h.seq, h.t, h.by) = (mine.seq, 14_500, "m".into());
        (h.pos, h.play) = (900.0, true);
        (*now_pos, *playing_now) = (Some(900.0), true);
    }
    ada.asking("n");
    ada.hear(body("m", answer, watching(Some(1))), 14_600);
    assert_eq!(ada.position(15_600), Some(720.0));
    assert!(!ada.playing());
}

#[test]
fn a_sync_answer_never_rebinds_a_member_heard_here() {
    // Neon: Mika still held Ren's session from before his restart; her roster put it back over
    // the one Ren had just said Hello with.
    let mut ada = room(&["r"]);
    let mut mika = Room::new("m", "Mika", "pm", 0);
    mika.hear(body("r", Message::Heartbeat, Status::default()), 0);
    let mut answer = mika.sync_answer("n", 100);
    if let Message::SyncAns { roster, .. } = &mut answer {
        let ren = roster.iter_mut().find(|e| e.mid == "r");
        if let Some(ren) = ren {
            ren.pk = "old-session".into();
        } else {
            roster.push(crate::wire::RosterEntry {
                mid: "r".into(),
                name: "R".into(),
                pk: "old-session".into(),
                idpk: String::new(),
                idsig: String::new(),
                st: Status::default(),
                joined_ms_ago: 0,
                heard_ms_ago: None,
                gone: false,
                kd: String::new(),
            });
        }
    }
    ada.asking("n");
    ada.hear(body("m", answer, Status::default()), 200);
    assert_eq!(ada.member("r").unwrap().session, "pr");
}

#[test]
fn a_newcomer_takes_the_rooms_key_epoch_from_a_sync_answer() {
    // Neon: a newcomer by a new invite stayed at epoch 0, so its own New invite went out at
    // seq 1, lost to the room's, and split it.
    let mut ada = room(&[]);
    ada.take_epoch(3, 50, "pa");
    let answer = ada.sync_answer("n", 100);
    let mut ren = Room::new("r", "Ren", "pr", 0);
    ren.asking("n");
    ren.hear(body("a", answer, Status::default()), 200);
    assert_eq!(ren.epoch().0, 3);
    // Its own new invite goes past the room's, and the room takes it.
    assert!(ada.take_epoch(ren.epoch().0 + 1, 300, "pr"));
}

/// One device of a room in the seat tests: its own room view and what it says.
struct Seat {
    room: Room,
    ctr: u64,
}

impl Seat {
    fn new(mid: &str) -> Self {
        Self { room: Room::new(mid, &mid.to_uppercase(), &format!("p{mid}"), 0), ctr: 0 }
    }

    fn body(&mut self, m: Message) -> Body {
        self.ctr += 1;
        let me = self.room.me().to_owned();
        Body {
            v: VERSION,
            from: format!("p{me}"),
            mid: me,
            ctr: self.ctr,
            t: 0,
            st: self.room.my_status().clone(),
            m,
        }
    }

    fn hello(&mut self) -> Body {
        let name = self.room.me().to_uppercase();
        self.body(Message::Hello {
            name,
            app: "0.6".into(),
            caps: vec![],
            idpk: String::new(),
            idsig: String::new(),
        })
    }

    fn status(&mut self, st: Status, now: i64) -> Body {
        self.room.set_status(st, now);
        self.body(Message::Status)
    }
}

/// Deliver `body` to every seat but its sender.
fn tell(seats: &mut [Seat], body: &Body, now: i64) {
    for seat in seats.iter_mut().filter(|s| s.room.me() != body.mid) {
        seat.room.hear(body.clone(), now);
    }
}

fn views(seats: &[Seat], now: i64) -> Vec<(bool, Option<f64>)> {
    seats.iter().map(|s| (s.room.playing(), s.room.position(now))).collect()
}

/// Ada starts the room and Ren joins it; both ready and playing by 3 s.
fn two_seats_playing() -> Vec<Seat> {
    let (mut ada, mut ren) = (Seat::new("a"), Seat::new("r"));
    let hello = ada.hello();
    ren.room.hear(hello, 0);
    let hello = ren.hello();
    ada.room.hear(hello, 0);
    let head = ada
        .room
        .write(
            0,
            0,
            |h| {
                h.play = true;
                h.cause = Cause::Episode;
            },
            Some(ep()),
        )
        .unwrap();
    let mut seats = vec![ada, ren];
    let body = seats[0].body(Message::Playhead(head.clone()));
    tell(&mut seats, &body, 0);
    for i in 0..2 {
        let body = seats[i].status(watching(Some(head.wseq)), 0);
        tell(&mut seats, &body, 0);
    }
    for seat in &mut seats {
        seat.room.settle(3_000);
    }
    assert_eq!(views(&seats, 3_000), [(true, Some(0.0)); 2]);
    seats
}

#[test]
fn an_answer_to_a_request_asked_again_is_dated_from_its_own_send() {
    // F92 review: a joiner asks at 20 s and again at 25 s, each a request of its own. The answer,
    // to the second, is written at 25.1 s by a clock 950 ms behind: dated 24.15 s, before the
    // send it answers. Judged by the first (one nonce for both), the joiner ran 0.95 s ahead.
    let mut seats = two_seats_playing();
    seats.push(Seat::new("l"));
    seats[2].room.asking_at("n1", 20_000);
    seats[2].room.asking_at("n2", 25_000);
    let answer = seats[0].room.sync_answer("n2", 25_100);
    let mut answer = seats[0].body(answer);
    answer.t = 25_100 - 950;
    seats[2].room.hear(answer, 25_150);
    let ada = seats[0].room.position(30_000).unwrap();
    let joiner = seats[2].room.position(30_000).unwrap();
    assert!((joiner - ada).abs() <= 0.2, "the joiner at {joiner:.3}, Ada at {ada:.3}");
}

#[test]
fn a_member_relaunched_without_a_leave_has_joined_anew() {
    // Session F88c: Ren's app was killed, no Leave said, and relaunched 100 s on, before anyone
    // read him Left: his new session's Hello is a new join, as he counts it himself.
    let mut seats = two_seats_playing();
    let joined = seats[0].room.member("r").unwrap().joined_at;
    let mut ren = Seat::new("r");
    let mut hello = ren.hello();
    hello.from = "a new session".into();
    seats[0].room.hear(hello, 100_000);
    let now = seats[0].room.member("r").unwrap().joined_at;
    assert!(now > joined, "Ren joined at {joined}, and still reads so: {now}");
    assert_eq!(now, 100_000);
}

#[test]
fn a_rejoiner_whose_ready_status_is_lost_holds_no_one() {
    // Linux comes back to a playing room on its player, its Hello saying it isn't ready for the
    // room's wait yet; the Status that says it is never arrives. Nobody else knows of any wait:
    // nobody holds the room for it.
    let mut seats = two_seats_playing();
    seats.push(Seat::new("l"));
    let req = seats[2].body(Message::SyncReq { nonce: "n1".into(), peek: false });
    tell(&mut seats, &req, 20_000);
    let answer = seats[0].room.sync_answer("n1", 20_000);
    let answer = seats[0].body(answer);
    seats[2].room.asking("n1");
    seats[2].room.hear(answer, 20_000);
    let wseq = seats[2].room.playhead().unwrap().wseq;
    seats[2].room.set_status(watching(None), 20_000);
    let hello = seats[2].hello();
    tell(&mut seats, &hello, 20_100);
    let lost = seats[2].status(watching(Some(wseq)), 20_100);
    drop(lost);
    for seat in &mut seats {
        seat.room.settle(29_000);
        assert!(seat.room.waited(29_000).is_empty(), "{} waits", seat.room.me());
    }
    assert_eq!(views(&seats, 29_000), [(true, Some(26.0)); 3]);
    // Any later word from Linux changes nothing.
    let chat = seats[2].body(Message::Chat { id: "c".into(), text: "hi".into() });
    tell(&mut seats, &chat, 29_000);
    assert_eq!(views(&seats, 30_000), [(true, Some(27.0)); 3]);
}

#[test]
fn after_a_wait_every_seat_runs_the_same_room() {
    // Ren seeks; Ada loads a while, then is ready. Ren's Status saying it isn't ready any more
    // (an old word, late) comes after the room played: no seat holds again.
    let mut seats = two_seats_playing();
    let head = seats[1]
        .room
        .write(
            10_000,
            10_000,
            |h| {
                h.pos = 60.0;
                h.cause = Cause::Seek;
            },
            None,
        )
        .unwrap();
    let body = seats[1].body(Message::Playhead(head.clone()));
    tell(&mut seats, &body, 10_000);
    let body = seats[1].status(watching(Some(head.wseq)), 10_000);
    tell(&mut seats, &body, 10_000);
    for seat in &mut seats {
        seat.room.settle(11_000);
    }
    assert_eq!(views(&seats, 11_000), [(false, Some(60.0)); 2], "both wait for Ada");
    let body = seats[0].status(watching(Some(head.wseq)), 12_000);
    tell(&mut seats, &body, 12_000);
    assert_eq!(views(&seats, 15_000), [(true, Some(63.0)); 2]);
    let late = seats[1].status(watching(Some(1)), 15_000);
    tell(&mut seats, &late, 15_000);
    assert!(seats.iter().all(|s| s.room.waited(15_000).is_empty()));
    assert_eq!(views(&seats, 18_000), [(true, Some(66.0)); 2]);
    // The next write's wait is a wait again.
    let head = seats[0].room.write(20_000, 20_000, |h| h.cause = Cause::Seek, None).unwrap();
    let body = seats[0].body(Message::Playhead(head));
    tell(&mut seats, &body, 20_000);
    assert!(seats.iter().all(|s| !s.room.waited(20_000).is_empty()));
}

fn next_ep() -> Ep {
    Ep(4242, "10".into())
}

/// Ada changes the room's episode at 10 s, by `cause`, everyone's player still on the old one.
fn change_episode(seats: &mut [Seat], cause: Cause) -> u64 {
    let head = seats[0]
        .room
        .write(
            10_000,
            10_000,
            |h| {
                h.pos = 0.0;
                h.play = true;
                h.cause = cause;
            },
            Some(next_ep()),
        )
        .unwrap();
    let body = seats[0].body(Message::Playhead(head.clone()));
    tell(seats, &body, 10_000);
    head.wseq
}

/// Everyone's player opens the new episode at `at`, loading, then is ready at `ready`.
fn everyone_loads(seats: &mut [Seat], wseq: u64, at: i64, ready: i64) {
    let loading = Status { ep: Some(next_ep()), ..loading() };
    let watching = Status { ep: Some(next_ep()), ..watching(Some(wseq)) };
    for i in 0..seats.len() {
        let body = seats[i].status(loading.clone(), at);
        tell(seats, &body, at);
    }
    assert!(seats.iter().all(|s| !s.room.waited(at).is_empty()), "the room waits for loaders");
    // (The room may have run a moment before the first player opened it: every seat alike.)
    let held = views(seats, at + 500);
    assert!(
        held.iter().all(|v| *v == (false, held[0].1)),
        "nobody plays while loading: {held:?}"
    );
    for i in 0..seats.len() {
        let body = seats[i].status(watching.clone(), ready);
        tell(seats, &body, ready);
    }
    for seat in seats.iter_mut() {
        seat.room.settle(ready + START_COUNT);
    }
}

#[test]
fn moving_on_waits_for_everyone_loading_the_next_episode() {
    // Up next runs out: the room moves on before any player has the next episode open. Their
    // loading is still a wait, on every seat.
    let mut seats = two_seats_playing();
    let wseq = change_episode(&mut seats, Cause::MoveOn);
    everyone_loads(&mut seats, wseq, 11_000, 14_000);
    assert_eq!(views(&seats, 15_000), [(true, Some(2.0)); 2]);
}

#[test]
fn an_episode_slow_to_open_is_still_waited_for() {
    // Someone picks an episode; the sources take longer than the count to open.
    let mut seats = two_seats_playing();
    let wseq = change_episode(&mut seats, Cause::Episode);
    for seat in &mut seats {
        seat.room.settle(13_500);
    }
    everyone_loads(&mut seats, wseq, 14_000, 16_000);
    assert!(seats.iter().all(|s| s.room.waited(19_000).is_empty()));
    // The count's zero is 13 s, and the room plays from it, not from when a seat first looked
    // (13.5 s, session F76): 1 s played before the loaders held it, then 3 s since 16 s.
    assert_eq!(views(&seats, 19_000), [(true, Some(4.0)); 2]);
}

#[test]
fn a_newcomer_to_a_paused_room_holds_no_one_when_it_resumes() {
    // Linux is back with its ready status lost (nobody waits for it: the wait was over), Ada
    // pauses, Kai joins the paused room, Ada resumes: Kai plays on with everyone.
    let mut seats = two_seats_playing();
    seats.push(Seat::new("l"));
    let req = seats[2].body(Message::SyncReq { nonce: "n1".into(), peek: false });
    tell(&mut seats, &req, 20_000);
    let answer = seats[0].room.sync_answer("n1", 20_000);
    let answer = seats[0].body(answer);
    seats[2].room.asking("n1");
    seats[2].room.receive(answer, 20_000);
    seats[2].room.set_status(watching(None), 20_000);
    let hello = seats[2].hello();
    tell(&mut seats, &hello, 20_100);
    let pause = seats[0]
        .room
        .write(
            25_000,
            25_000,
            |h| {
                h.play = false;
                h.cause = Cause::Pause;
            },
            None,
        )
        .unwrap();
    let body = seats[0].body(Message::Playhead(pause));
    tell(&mut seats, &body, 25_000);
    seats.push(Seat::new("k"));
    let hello = seats[3].hello();
    tell(&mut seats, &hello, 26_000);
    let req = seats[3].body(Message::SyncReq { nonce: "n2".into(), peek: false });
    tell(&mut seats, &req, 26_000);
    let answer = seats[0].room.sync_answer("n2", 26_000);
    let answer = seats[0].body(answer);
    seats[3].room.asking("n2");
    seats[3].room.receive(answer, 26_000);
    let wseq = seats[3].room.playhead().unwrap().wseq;
    let body = seats[3].status(watching(Some(wseq)), 26_500);
    tell(&mut seats, &body, 26_500);
    let resume = seats[0]
        .room
        .write(
            28_000,
            28_000,
            |h| {
                h.play = true;
                h.cause = Cause::Play;
            },
            None,
        )
        .unwrap();
    let body = seats[0].body(Message::Playhead(resume));
    tell(&mut seats, &body, 28_000);
    for seat in &mut seats {
        seat.room.settle(29_000);
        assert!(seat.room.waited(29_000).is_empty(), "{} waits", seat.room.me());
    }
    assert_eq!(views(&seats, 29_000), [(true, Some(23.0)); 4]);
}

#[test]
fn a_relay_list_with_no_usable_relay_is_never_taken() {
    // From an older or hostile member: an empty list, or none a room could use, would cut the
    // room off. Every device keeps the list it has.
    let mut room = room(&["m"]);
    let ours = vec!["wss://one.example".to_owned(), "wss://two.example".to_owned()];
    room.set_relays(ours.clone(), 1);
    for (seq, list) in [
        (2, vec![]),
        (
            3,
            vec![
                "https://web.example".to_owned(),
                "ws://plain.example".to_owned(),
                String::new(),
            ],
        ),
    ] {
        let heard =
            room.receive(body("m", Message::Relays { seq, list }, Status::default()), 0);
        assert!(!heard.iter().any(|h| matches!(h, Happening::Relays { .. })), "seq {seq}");
        assert_eq!(room.relays(), ours, "seq {seq}");
    }
    let next = vec!["wss://three.example".to_owned()];
    let heard = room.receive(
        body("m", Message::Relays { seq: 4, list: next.clone() }, Status::default()),
        0,
    );
    assert!(heard.iter().any(|h| matches!(h, Happening::Relays { .. })));
    assert_eq!(room.relays(), next);
}

/// Session F48: a joiner whose own answer was lost heard only a replayed answer to someone
/// else's request, 8 s old, after an older heartbeat of the same member. It took the answer's
/// playhead without its place and ran from where the answerer's run had last stopped, 100 s
/// behind. An answer to another's request places nothing, and the joiner stays unplaced.
#[test]
fn a_joiner_takes_no_place_from_an_answer_to_someone_elses_request() {
    let mut mika = room(&[]);
    start(&mut mika, 0);
    mika.settle(3_000);
    let mut answer = mika.sync_answer("theirs", 120_000);
    if let Message::SyncAns { playhead: Some(h), .. } = &mut answer {
        h.pos = 17.0;
    }
    let mut ren = Room::new("r", "Ren", "pr", 128_000);
    ren.asking("mine");
    ren.unplace();
    // Replayed by the relays, oldest first.
    ren.set_replaying(true);
    let mut old = body("m", Message::Heartbeat, watching(Some(1)));
    old.t = 110_000;
    ren.hear(old, 128_000);
    let mut stale = body("m", answer, watching(Some(1)));
    stale.t = 120_000;
    ren.hear(stale, 128_000);
    ren.set_replaying(false);
    assert!(ren.playhead().is_none(), "took someone else's answer");
    assert!(!ren.placed());

    // Its own answer places it, aged from its writing.
    let answer = mika.sync_answer("mine", 129_000);
    let mut own = body("m", answer, watching(Some(1)));
    own.t = 129_000;
    ren.hear(own, 129_100);
    assert!(ren.placed());
    let (here, there) = (ren.position(129_100).unwrap(), mika.position(129_100).unwrap());
    assert!((here - there).abs() < 0.001, "{here} against {there}");
}

/// Session F48: what the relays replayed from before a joiner came judges no member's
/// lateness: their delays are how long the relays kept them.
#[test]
fn replays_judge_no_lateness() {
    let mut ren = Room::new("r", "Ren", "pr", 128_000);
    ren.set_replaying(true);
    let mut old = body("m", Message::Heartbeat, watching(Some(1)));
    old.t = 110_000;
    ren.hear(old, 128_000);
    ren.set_replaying(false);
    assert_eq!(ren.lateness("m", "pm", 300), 300);
}

/// Session F48: a seat whose room view was 100 s off read in step while every Status said
/// otherwise. Everyone watching far from where this device has the room: its own row isn't in
/// step, and it is far off.
#[test]
fn a_seat_everyone_says_is_far_off_never_reads_in_step() {
    let mut ada = room(&["m", "r"]);
    let wseq = start(&mut ada, 0);
    ada.settle(4_000);
    let here = ada.position(10_000).unwrap();
    for mid in ["m", "r"] {
        status(
            &mut ada,
            mid,
            Status { pos: Some(here + 100.0), ..watching(Some(wseq)) },
            10_000,
        );
    }
    assert!(ada.far_off(10_000));
    assert_ne!(ada.word(ada.member("a").unwrap(), 10_000), Word::Watching);

    // Where they say the room is: in step.
    for mid in ["m", "r"] {
        status(&mut ada, mid, Status { pos: Some(here + 0.5), ..watching(Some(wseq)) }, 10_000);
    }
    assert!(!ada.far_off(10_000));
    assert_eq!(ada.word(ada.member("a").unwrap(), 10_000), Word::Watching);
}

/// Session F51: a phone back from 120 s offline answered a request from its old view. A seat
/// that doesn't know where the room is answers no one until its own answer places it.
#[test]
fn an_unplaced_seat_answers_no_one() {
    let mut ada = room(&["m"]);
    start(&mut ada, 0);
    ada.unplace();
    ada.will_answer("n", 1_000);
    assert!(ada.answers_due(60_000).is_empty());
}

/// Session F51: of a write it holds, a placed seat takes neither the place nor the wait of an
/// answer to its own request: the answerer knows no more than it does.
#[test]
fn a_placed_seat_keeps_its_place_against_an_old_view_of_the_same_write() {
    let mut mika = room(&[]);
    start(&mut mika, 0);
    mika.settle(3_000);
    let mut ren = Room::new("r", "Ren", "pr", 13_000);
    ren.asking("n1");
    ren.asking("n2");
    let answer = mika.sync_answer("n1", 13_000);
    ren.hear(body("a", answer, watching(Some(1))), 13_000);
    assert!(ren.playing());
    let mut old = mika.sync_answer("n2", 20_000);
    if let Message::SyncAns { now_pos, playing_now, wait_over, .. } = &mut old {
        (*now_pos, *playing_now, *wait_over) = (Some(2.0), false, false);
    }
    ren.hear(body("a", old, watching(Some(1))), 20_000);
    assert!(ren.playing());
    let (here, there) = (ren.position(20_000).unwrap(), mika.position(20_000).unwrap());
    assert!((here - there).abs() < 0.001, "{here} against {there}");
}

/// F63: back on a relay after none, a device asks the room where it is and answers no one until
/// its own answer comes (F48, F51). Alone in its room no answer ever comes: it stayed in doubt
/// for good, and answered no newcomer's request, so nobody could join or look in. Alone, it is
/// the room: it answers. With others there it still leaves answering to them.
/// F74 review (3): a relay's replay of a member's word is heard as of its writing. Taken as
/// heard now, a member gone 30 s before stayed present 40 s more, and held a lone device's turn.
#[test]
fn a_replayed_word_keeps_a_member_present_only_from_its_writing() {
    let mut room = room(&["r"]);
    let mut word = numbered("r", Message::Heartbeat, watching(None), 5);
    word.t = 70_000;
    room.set_replaying(true);
    room.receive(word, 100_000);
    room.set_replaying(false);
    assert!(
        !room.present(115_000).iter().any(|m| m.mid == "r"),
        "present 45 s after its last word"
    );
}

#[test]
fn a_device_alone_answers_while_its_place_is_in_doubt() {
    let mut alone = Room::new("a", "Ada", "pa", 0);
    alone.unplace();
    alone.will_answer("n1", 1_000);
    assert_eq!(alone.answers_due(1_000), ["n1".to_owned()], "alone, it is the room");
    let mut with_mika = room(&["m"]);
    with_mika.unplace();
    with_mika.will_answer("n2", 1_000);
    assert!(with_mika.answers_due(60_000).is_empty(), "Mika is there to answer");
}

/// F88: a joiner seated by the relays' replay knows no one yet. That is not alone: it answers no
/// one until an answer to its own request places it, then it answers as anyone does.
#[test]
fn a_joiner_answers_no_one_until_its_own_answer_places_it() {
    let mut joiner = Room::new("a", "Ada", "pa", 0);
    joiner.joining();
    joiner.will_answer("n1", 1_000);
    assert!(joiner.answers_due(60_000).is_empty(), "knows no one: new, not alone");
    joiner.place_here();
    joiner.will_answer("n2", 2_000);
    assert_eq!(
        joiner.answers_due(2_000),
        ["n2".to_owned()],
        "placed and alone, it is the room"
    );
}

/// F90b: Kai's room, with Ada's clock `skew` ms off Kai's. Ada says Hello and keeps her
/// heartbeat up from 1 s to 29 s, heard 50 ms after, live (`judged`, so Kai has her delays) or
/// replayed by the relays (no delays to judge her by). The room plays, then Kai seeks to 600 at
/// `seek_at`: the room waits for Ada. Returns Kai's room and the seek's wait.
fn kai_waiting_for_ada(skew: i64, judged: bool, seek_at: i64) -> (Room, u64) {
    let mut kai = Room::new("k", "Kai", "pk", 0);
    kai.set_replaying(!judged);
    let mut hello = body(
        "a",
        Message::Hello {
            name: "Ada".into(),
            app: "0.6".into(),
            caps: vec![],
            idpk: String::new(),
            idsig: String::new(),
        },
        Status::default(),
    );
    hello.t = 1_000 + skew;
    kai.hear(hello, 1_050);
    let first = start(&mut kai, 1_000);
    let mut at = 5_000;
    while at < seek_at {
        let mut beat = body("a", Message::Heartbeat, watching(Some(first)));
        beat.t = at + skew;
        kai.hear(beat, at + 50);
        at += 4_000;
    }
    kai.set_replaying(false);
    kai.settle(seek_at - 500);
    assert!(kai.playing(), "the room plays before the seek");
    let head = kai
        .write(
            seek_at,
            seek_at,
            |h| {
                h.pos = 600.0;
                h.play = true;
                h.cause = Cause::Seek;
            },
            None,
        )
        .unwrap();
    kai.set_status(watching(Some(head.wseq)), seek_at);
    assert_eq!(kai.waited(seek_at).iter().map(|w| w.mid.as_str()).collect::<Vec<_>>(), ["a"]);
    (kai, head.wseq)
}

/// Ada's Ready for `wseq`, written `t` by her clock, heard by Kai at `heard`.
fn ada_ready(kai: &mut Room, wseq: u64, t: i64, heard: i64) {
    let mut ready = body("a", Message::Status, watching(Some(wseq)));
    ready.t = t;
    kai.hear(ready, heard);
}

/// When Kai's room began playing from 600, on Kai's clock.
fn run_start(kai: &Room, now: i64) -> i64 {
    assert!(kai.playing(), "the room plays");
    now - ((kai.position(now).unwrap() - 600.0) * 1000.0).round() as i64
}

/// F90b (c): Kai has Ada's delays, so a clock 950 ms off either way cancels: a Ready said at
/// 30.2 s and heard 1.5 s late starts the room at 30.2 s (F90).
#[test]
fn a_late_ready_from_a_clock_950_ms_off_with_its_delays_known_starts_the_room_when_said() {
    for skew in [950, -950] {
        let (mut kai, wseq) = kai_waiting_for_ada(skew, true, 30_000);
        ada_ready(&mut kai, wseq, 30_200 + skew, 31_750);
        let start = run_start(&kai, 40_000);
        assert!((start - 30_200).abs() <= 60, "skew {skew}: the room began at {start}");
    }
}

/// F90b (c): with none of Ada's delays to judge by (all she said came as the relays' replay),
/// her lateness can't be told from her clock's difference. Neither starts the room early or
/// late: it plays from when Kai heard the Ready, as a write without delays to judge it by.
#[test]
fn a_ready_from_a_clock_950_ms_off_with_no_delays_known_moves_the_start_by_neither() {
    for (skew, late) in [(-950, 0), (950, 1_500)] {
        let (mut kai, wseq) = kai_waiting_for_ada(skew, false, 30_000);
        let heard = 30_250 + late;
        ada_ready(&mut kai, wseq, 30_200 + skew, heard);
        let start = run_start(&kai, 40_000);
        assert_eq!(start, heard, "skew {skew}, late {late}");
    }
}

/// F90b (a): Ada's clock stepped back a second, so by her delays her Ready reads as said at
/// 29.25 s, before Kai's seek opened the wait at 30 s. The room never starts before its wait.
#[test]
fn a_ready_that_reads_as_said_before_its_wait_began_starts_the_room_no_earlier_than_the_wait() {
    let (mut kai, wseq) = kai_waiting_for_ada(0, true, 30_000);
    ada_ready(&mut kai, wseq, 30_200 - 1_000, 30_250);
    let start = run_start(&kai, 40_000);
    assert_eq!(start, 30_000, "the room began at {start}, before its wait");
}

/// F90b (b): Ren went quiet at the start; Ada's late Ready lands in the settle that marks him
/// Left. That settle's end of the wait isn't the Ready's alone: no date from it.
#[test]
fn a_late_ready_in_the_settle_that_marks_someone_left_takes_no_date() {
    let mut kai = room(&[]);
    for mid in ["r", "x"] {
        let name = if mid == "r" { "Ren" } else { "Ada" };
        let hello = Message::Hello {
            name: name.into(),
            app: "0.6".into(),
            caps: vec![],
            idpk: String::new(),
            idsig: String::new(),
        };
        kai.hear(body(mid, hello, Status::default()), 0);
    }
    let first = start(&mut kai, 1_000);
    // Ada keeps her heartbeat up; Ren says nothing after his Hello, and goes Left at 180 s.
    let mut at = 2_000;
    while at < 179_000 {
        status(&mut kai, "x", watching(Some(first)), at);
        at += 4_000;
    }
    kai.settle(178_900);
    let head = kai
        .write(
            179_000,
            179_000,
            |h| {
                h.pos = 600.0;
                h.play = true;
                h.cause = Cause::Seek;
            },
            None,
        )
        .unwrap();
    kai.set_status(watching(Some(head.wseq)), 179_000);
    assert_eq!(kai.waited(179_000).iter().map(|w| w.mid.as_str()).collect::<Vec<_>>(), ["x"]);
    assert!(kai.member("r").unwrap().left_at.is_none(), "Ren isn't Left yet");
    let mut ready = body("x", Message::Status, watching(Some(head.wseq)));
    ready.t = 179_200;
    kai.hear(ready, 180_700);
    assert!(kai.member("r").unwrap().left_at.is_some(), "Ren went Left in this settle");
    assert_eq!(run_start(&kai, 190_000), 180_700);
}

/// F90b (c), the same for a write: Ada's clock is 950 ms behind Kai's, and all Kai heard from
/// her before was the relays' replay. Her play-on from 600, written at 30 s and heard at once,
/// isn't dated back by her clock: Kai's room plays from when it heard it, not 950 ms ahead.
#[test]
fn a_write_from_a_clock_950_ms_off_with_no_delays_known_isnt_dated_by_it() {
    let mut ada = room(&[]);
    let wseq = start(&mut ada, 0);
    ada.settle(3_000);
    let mut kai = Room::new("k", "Kai", "pk", 0);
    kai.set_replaying(true);
    let hello = Message::Hello {
        name: "Ada".into(),
        app: "0.6".into(),
        caps: vec![],
        idpk: String::new(),
        idsig: String::new(),
    };
    let mut hello = body("a", hello, watching(Some(wseq)));
    hello.t = 1_000 - 950;
    kai.hear(hello, 1_050);
    for at in [5_000, 10_000, 15_000, 20_000, 25_000] {
        let mut beat = body("a", Message::Heartbeat, watching(Some(wseq)));
        beat.t = at - 950;
        kai.hear(beat, at + 50);
    }
    kai.set_replaying(false);
    let head = ada
        .write(
            30_000,
            30_000,
            |h| {
                h.pos = 600.0;
                h.play = true;
                h.cause = Cause::Play;
            },
            None,
        )
        .unwrap();
    let mut b = body("a", Message::Playhead(head), watching(Some(wseq)));
    b.t = 30_000 - 950;
    kai.hear(b, 30_050);
    assert_eq!(run_start(&kai, 40_000), 30_050);
}

/// Session F77: Android in Doze rolled on to the next episode alone; its relays were down, and
/// the room never heard the write. Back, the answer to its own ask lost to that write in
/// silence, and it played the other episode for 4 minutes. A write of its own that no relay
/// echoed gives way to the room's answer; one the room has, or one just sent, holds.
#[test]
fn an_own_write_the_room_never_had_gives_way_to_the_rooms_answer() {
    let next = Ep(4242, "10".into());
    // Ada started the room on 9, and the room has it; Mika holds it.
    let setup = || {
        let mut ada = room(&["m"]);
        start(&mut ada, 0);
        let head = ada.playhead().cloned().unwrap();
        ada.echoed(&head);
        let mut mika = Room::new("m", "Mika", "pm", 0);
        mika.apply(head, 0);
        mika.settle(3_000);
        (ada, mika)
    };
    let put_on_next = |ada: &mut Room, at: i64| {
        ada.write(at, at, |h| h.cause = Cause::Episode, Some(next.clone())).unwrap()
    };

    // Lost: written at 10 s, never echoed; the answer comes at 20 s.
    let (mut ada, mika) = setup();
    put_on_next(&mut ada, 10_000);
    ada.unplace();
    ada.asking("n");
    let said = ada.hear(body("m", mika.sync_answer("n", 20_000), watching(None)), 20_000);
    assert!(
        said.iter().any(|h| matches!(h, Happening::Retaken { lost, room }
            if lost.ep == next && room.ep == ep())),
        "{said:?}"
    );
    assert!(!said.iter().any(|h| matches!(h, Happening::Playhead { .. })), "{said:?}");
    assert_eq!(ada.playhead().map(|h| h.ep.clone()), Some(ep()));
    assert!(ada.placed());
    assert_eq!(ada.position(21_000), mika.position(21_000));

    // Echoed: the room has it, and a stale answer changes nothing.
    let (mut ada, mika) = setup();
    let head = put_on_next(&mut ada, 10_000);
    ada.hear(body("a", Message::Playhead(head), watching(None)), 10_100);
    ada.asking("n");
    let said = ada.hear(body("m", mika.sync_answer("n", 20_000), watching(None)), 20_000);
    assert!(!said.iter().any(|h| matches!(h, Happening::Retaken { .. })), "{said:?}");
    assert_eq!(ada.playhead().map(|h| h.ep.clone()), Some(next.clone()));

    // Just sent, its echo still to come: an answer written before it changes nothing.
    let (mut ada, mika) = setup();
    put_on_next(&mut ada, 19_000);
    ada.asking("n");
    let said = ada.hear(body("m", mika.sync_answer("n", 20_000), watching(None)), 20_000);
    assert!(!said.iter().any(|h| matches!(h, Happening::Retaken { .. })), "{said:?}");
    assert_eq!(ada.playhead().map(|h| h.ep.clone()), Some(next));
}

fn hello_as(mid: &str, name: &str) -> Body {
    body(
        mid,
        Message::Hello {
            name: name.into(),
            app: "0.6".into(),
            caps: vec![],
            idpk: String::new(),
            idsig: String::new(),
        },
        Status::default(),
    )
}

/// A member present who says Hello under a new name is renamed, said once, with the old name:
/// never a second "joined".
#[test]
fn a_new_name_in_a_hello_is_a_rename_not_a_join() {
    let mut room = room(&["b"]);
    let heard = room.hear(hello_as("b", "Ada"), 1_000);
    assert_eq!(heard, vec![Happening::Renamed { mid: "b".into(), from: "B".into() }]);
    assert_eq!(room.member("b").unwrap().name, "Ada");
    // The same name again says nothing.
    assert!(room.hear(hello_as("b", "Ada"), 2_000).is_empty());
}

/// Names heard are cleaned as names sent are: no direction overrides, one space, 24 at most.
#[test]
fn a_heard_name_is_cleaned() {
    let mut room = room(&[]);
    room.hear(hello_as("b", "\u{202E}  Mika \n Ren"), 1_000);
    assert_eq!(room.member("b").unwrap().name, "Mika Ren");
    room.hear(hello_as("c", &"x".repeat(40)), 1_000);
    assert_eq!(room.member("c").unwrap().name, "x".repeat(24));
}

/// Back after leaving, a member with a new name has joined anew: "joined", not "is now".
#[test]
fn a_rejoin_under_a_new_name_is_a_join() {
    let mut room = room(&["b"]);
    room.hear(body("b", Message::Leave, Status::default()), 1_000);
    let heard = room.hear(hello_as("b", "Ada"), 2_000);
    assert!(heard.iter().any(|h| matches!(h, Happening::Joined { .. })), "{heard:?}");
    assert!(!heard.iter().any(|h| matches!(h, Happening::Renamed { .. })), "{heard:?}");
}

/// A Hello from `mid` (`name`), said at `t` by its clock, in session `from`.
fn hello_from(mid: &str, name: &str, from: &str, t: i64, st: Status) -> Body {
    let hello = Message::Hello {
        name: name.into(),
        app: "0.6".into(),
        caps: vec![],
        idpk: String::new(),
        idsig: String::new(),
    };
    Body { t, from: from.into(), ..body(mid, hello, st) }
}

/// F90c: Ada and Ben are both waited for Kai's seek at 30 s. Ben's Ready, said at 31 s, is heard
/// at once; Ada's, said earlier at 30.5 s, comes by a slow relay at 32 s. The wait ended with
/// Ben's Ready, the last said: the room plays from then, not from Ada's.
#[test]
fn readys_heard_in_the_reverse_order_of_saying_start_the_room_at_the_last_said() {
    let mut kai = Room::new("k", "Kai", "pk", 0);
    for (mid, name) in [("a", "Ada"), ("b", "Ben")] {
        kai.hear(hello_from(mid, name, &format!("p{mid}"), 1_000, Status::default()), 1_050);
    }
    let first = start(&mut kai, 1_000);
    let mut at = 5_000;
    while at < 30_000 {
        for mid in ["a", "b"] {
            let mut beat = body(mid, Message::Heartbeat, watching(Some(first)));
            beat.t = at;
            kai.hear(beat, at + 50);
        }
        at += 4_000;
    }
    kai.settle(29_500);
    assert!(kai.playing(), "the room plays before the seek");
    let head = kai
        .write(
            30_000,
            30_000,
            |h| {
                h.pos = 600.0;
                h.play = true;
                h.cause = Cause::Seek;
            },
            None,
        )
        .unwrap();
    kai.set_status(watching(Some(head.wseq)), 30_000);
    let mut waited: Vec<_> = kai.waited(30_000).into_iter().map(|w| w.mid).collect();
    waited.sort();
    assert_eq!(waited, ["a", "b"]);
    let mut ben = body("b", Message::Status, watching(Some(head.wseq)));
    ben.t = 31_000;
    kai.hear(ben, 31_050);
    assert!(!kai.playing(), "Ada still holds the wait");
    let mut ada = body("a", Message::Status, watching(Some(head.wseq)));
    ada.t = 30_500;
    kai.hear(ada, 32_000);
    let start = run_start(&kai, 40_000);
    assert!((start - 31_050).abs() <= 60, "the room began at {start}, before Ben was ready");
}

/// F90c: Ada left, and came back from a new launch whose clock had stepped back 5 s. Her old
/// delays are not hers any more: her first Ready after coming back, heard at once, isn't dated
/// 5 s back by them.
#[test]
fn a_member_back_with_a_clock_stepped_back_isnt_judged_by_its_old_delays() {
    let mut kai = Room::new("k", "Kai", "pk", 0);
    kai.hear(hello_from("a", "Ada", "pa", 1_000, Status::default()), 1_050);
    let first = start(&mut kai, 1_000);
    for at in [5_000, 9_000, 13_000] {
        let mut beat = body("a", Message::Heartbeat, watching(Some(first)));
        beat.t = at;
        kai.hear(beat, at + 50);
    }
    let mut leave = body("a", Message::Leave, watching(Some(first)));
    leave.t = 20_000;
    kai.hear(leave, 20_050);
    assert!(kai.member("a").unwrap().left_at.is_some(), "Ada left");
    // Back from a new launch, her clock 5 s behind.
    let skew = -5_000;
    kai.hear(hello_from("a", "Ada", "pa2", 60_000 + skew, watching(Some(first))), 60_050);
    for at in [64_000, 68_000] {
        let mut beat = body("a", Message::Heartbeat, watching(Some(first)));
        beat.from = "pa2".into();
        beat.t = at + skew;
        kai.hear(beat, at + 50);
    }
    let head = kai
        .write(
            70_000,
            70_000,
            |h| {
                h.pos = 600.0;
                h.play = true;
                h.cause = Cause::Seek;
            },
            None,
        )
        .unwrap();
    kai.set_status(watching(Some(head.wseq)), 70_000);
    assert_eq!(kai.waited(70_000).iter().map(|w| w.mid.as_str()).collect::<Vec<_>>(), ["a"]);
    let mut ready = body("a", Message::Status, watching(Some(head.wseq)));
    ready.from = "pa2".into();
    ready.t = 75_000 + skew;
    kai.hear(ready, 75_050);
    let start = run_start(&kai, 80_000);
    assert!((start - 75_050).abs() <= 60, "the room began at {start}, by Ada's old clock");
}

/// F90c review (1): Ben stalls at 50 s, so the wait holds only him. Ada, not held, readies for it
/// at 56 s; Ben's Ready, said at 55 s, comes by a slow relay at 57 s. The wait ended with Ben's
/// Ready: the room plays from then, as on the devices that heard it in time, not from Ada's.
#[test]
fn a_ready_from_a_member_the_wait_didnt_hold_moves_no_start() {
    let mut kai = Room::new("k", "Kai", "pk", 0);
    for (mid, name) in [("a", "Ada"), ("b", "Ben")] {
        kai.hear(hello_from(mid, name, &format!("p{mid}"), 1_000, Status::default()), 1_050);
    }
    let first = start(&mut kai, 1_000);
    let mut at = 5_000;
    while at < 50_000 {
        for mid in ["a", "b"] {
            let mut beat = body(mid, Message::Heartbeat, watching(Some(first)));
            beat.t = at;
            kai.hear(beat, at + 50);
        }
        at += 4_000;
    }
    kai.settle(49_500);
    assert!(kai.playing(), "the room plays before the stall");
    let mut stall = kai.playhead().unwrap().clone();
    stall.seq += 1;
    stall.wseq = stall.seq;
    stall.cause = Cause::Stall;
    stall.by = "b".into();
    stall.pos = 600.0;
    stall.play = true;
    let wseq = stall.wseq;
    let mut b = body(
        "b",
        Message::Playhead(stall),
        Status { s: StateCode::Buffering, ..watching(Some(first)) },
    );
    b.t = 50_000;
    kai.hear(b, 50_050);
    kai.set_status(watching(Some(wseq)), 50_050);
    assert_eq!(kai.waited(50_050).iter().map(|w| w.mid.as_str()).collect::<Vec<_>>(), ["b"]);
    let mut ada = body("a", Message::Status, watching(Some(wseq)));
    ada.t = 56_000;
    kai.hear(ada, 56_050);
    assert!(!kai.playing(), "Ben still holds the wait");
    let mut ben = body("b", Message::Status, watching(Some(wseq)));
    ben.t = 55_000;
    kai.hear(ben, 57_000);
    let start = run_start(&kai, 60_000);
    assert!((start - 55_050).abs() <= 60, "the room began at {start}, by Ada's Ready");
}

/// F90c review (2): Ada relaunches quicker than she'd go Left, her new clock 5 s behind, and her
/// Ready for Kai's seek comes before her Hello. Her old launch's delays aren't her new clock's:
/// the Ready, heard at once, isn't dated 5 s back by them.
#[test]
fn a_quick_relaunchs_ready_heard_before_its_hello_isnt_judged_by_the_old_launch() {
    let mut kai = Room::new("k", "Kai", "pk", 0);
    kai.hear(hello_from("a", "Ada", "pa", 1_000, Status::default()), 1_050);
    let first = start(&mut kai, 1_000);
    for at in [5_000, 9_000, 13_000, 17_000, 21_000, 25_000, 29_000] {
        let mut beat = body("a", Message::Heartbeat, watching(Some(first)));
        beat.t = at;
        kai.hear(beat, at + 50);
    }
    let head = kai
        .write(
            32_000,
            32_000,
            |h| {
                h.pos = 600.0;
                h.play = true;
                h.cause = Cause::Seek;
            },
            None,
        )
        .unwrap();
    kai.set_status(watching(Some(head.wseq)), 32_000);
    assert_eq!(kai.waited(32_000).iter().map(|w| w.mid.as_str()).collect::<Vec<_>>(), ["a"]);
    assert!(kai.member("a").unwrap().left_at.is_none(), "Ada never went Left");
    // Relaunched, her clock 5 s behind; her Ready overtakes her Hello by a faster relay.
    let skew = -5_000;
    let mut ready = body("a", Message::Status, watching(Some(head.wseq)));
    ready.from = "pa2".into();
    ready.t = 35_000 + skew;
    kai.hear(ready, 35_050);
    kai.hear(hello_from("a", "Ada", "pa2", 34_900 + skew, watching(Some(head.wseq))), 35_100);
    let start = run_start(&kai, 40_000);
    assert!(
        (start - 35_050).abs() <= 60,
        "the room began at {start}, by Ada's old launch's clock"
    );
}

/// Session F68: a seek while paused keeps who paused the room, so the header still names them;
/// so does a new episode; a play clears it. One who comes in after hears only the last write,
/// and reads it from that.
#[test]
fn writes_while_paused_keep_who_paused_the_room() {
    let mut ada = Room::new("a", "Ada", "pa", 0);
    let mut ren = Room::new("r", "Ren", "pr", 0);
    let both = |head: Option<Playhead>, rooms: [&mut Room; 2], now: i64| {
        let head = head.expect("a write");
        for room in rooms {
            room.apply(head.clone(), now);
        }
        head
    };
    let started =
        ada.write(0, 0, |h| (h.play, h.cause) = (true, Cause::Episode), Some(ep())).unwrap();
    ren.apply(started.clone(), 0);
    assert_eq!(started.pauser(), None, "a playing room has no pauser");
    let paused = ada.write(1000, 1000, |h| (h.play, h.cause) = (false, Cause::Pause), None);
    let paused = both(paused, [&mut ada, &mut ren], 1000);
    assert_eq!(paused.pauser().map(String::as_str), Some("a"));
    // Someone else seeks: Ada still paused it.
    let seek = ren.write(2000, 2000, |h| (h.pos, h.cause) = (900.0, Cause::Seek), None);
    let seek = both(seek, [&mut ada, &mut ren], 2000);
    assert!(!seek.play);
    assert_eq!(seek.pauser().map(String::as_str), Some("a"), "after Ren's seek");
    // The one who paused seeks.
    let again = ada.write(3000, 3000, |h| (h.pos, h.cause) = (950.0, Cause::Seek), None);
    let again = both(again, [&mut ada, &mut ren], 3000);
    assert_eq!(again.pauser().map(String::as_str), Some("a"), "after Ada's seek");
    // A late joiner hears only that seek, off the wire.
    let heard: Playhead =
        serde_json::from_str(&serde_json::to_string(&again).unwrap()).expect("the write reads");
    let mut kai = Room::new("k", "Kai", "pk", 0);
    kai.apply(heard, 3000);
    assert_eq!(kai.playhead().and_then(Playhead::pauser).map(String::as_str), Some("a"));
    // A new episode while paused stays paused, by Ada.
    let next = Ep(4242, "10".into());
    let moved = ren.write(4000, 4000, |h| (h.pos, h.cause) = (0.0, Cause::Episode), Some(next));
    let moved = both(moved, [&mut ada, &mut ren], 4000);
    assert!(!moved.play);
    assert_eq!(moved.pauser().map(String::as_str), Some("a"), "after the new episode");
    // A play clears it, and a seek after that names no one.
    let played = ren.write(5000, 5000, |h| (h.play, h.cause) = (true, Cause::Play), None);
    let played = both(played, [&mut ada, &mut ren], 5000);
    assert_eq!((played.pauser(), &played.paused_by), (None, &None));
    let seek =
        ada.write(6000, 6000, |h| (h.pos, h.cause) = (100.0, Cause::Seek), None).unwrap();
    assert_eq!(seek.pauser(), None, "a seek while playing");
}

/// Session F68: a pause from a writer before 0.6.0 has no `paused_by`; its writer is the pauser,
/// and a seek after it keeps them.
#[test]
fn a_pause_without_paused_by_names_its_writer_and_a_seek_keeps_them() {
    let mut ada = Room::new("a", "Ada", "pa", 0);
    let started =
        ada.write(0, 0, |h| (h.play, h.cause) = (true, Cause::Episode), Some(ep())).unwrap();
    let mut old = started.clone();
    (old.seq, old.play, old.cause, old.by, old.pk) =
        (2, false, Cause::Pause, "m".into(), "pm".into());
    let wire = serde_json::to_value(&old).unwrap();
    assert!(wire.get("paused_by").is_none(), "left out while none: {wire}");
    ada.apply(old, 1000);
    let seek =
        ada.write(2000, 2000, |h| (h.pos, h.cause) = (900.0, Cause::Seek), None).unwrap();
    assert_eq!(seek.paused_by.as_deref(), Some("m"));
}
