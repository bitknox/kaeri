//! The relay pool against three relays on loopback: never a public relay.

#![cfg(feature = "testing")]

use std::time::Duration;

use kaeri_room::{
    fake_relay::FakeRelay,
    keys::{Identity, RoomKeys},
    link::{Heard, Link, Out},
    pool::{self, Options},
    wire::{Body, Message, Status, VERSION},
};
use tokio::time::timeout;

const SECRET: [u8; 16] = [3; 16];

async fn start(n: usize) -> Vec<FakeRelay> {
    let mut out = Vec::new();
    for _ in 0..n {
        out.push(FakeRelay::start().await);
    }
    out
}

fn urls(relays: &[FakeRelay]) -> Vec<String> {
    relays.iter().map(FakeRelay::url).collect()
}

fn options() -> Options {
    Options { check_clock: false, ..Options::default() }
}

async fn join(secret: [u8; 16], relays: &[FakeRelay]) -> Link {
    pool::open_with(secret, urls(relays), options()).await.expect("a relay answers")
}

struct Member {
    link: Link,
    id: Identity,
    ctr: u64,
}

impl Member {
    async fn new(secret: [u8; 16], relays: &[FakeRelay]) -> Self {
        let link = join(secret, relays).await;
        let mut m = Self { link, id: Identity::new(), ctr: 0 };
        // Wait for every relay before speaking, so all three carry it.
        m.wait_up(relays.len() as u32).await;
        m
    }

    fn body(&mut self, m: Message) -> Body {
        self.ctr += 1;
        Body {
            v: VERSION,
            from: self.link.session.pubkey(),
            mid: self.id.mid(),
            ctr: self.ctr,
            t: 0,
            st: Status::default(),
            m,
        }
    }

    fn hello(&mut self) {
        let m = Message::Hello {
            name: "Mika".into(),
            app: "0.6".into(),
            caps: vec![],
            idpk: self.id.pubkey(),
            idsig: self.id.prove(&self.link.session.pubkey(), &self.link.room_id),
        };
        let body = self.body(m);
        self.link.out.send(Out::Body(body)).unwrap();
    }

    fn say(&mut self, m: Message) {
        let body = self.body(m);
        self.link.out.send(Out::Body(body)).unwrap();
    }

    async fn next(&mut self, want: impl Fn(&Heard) -> bool) -> Option<Heard> {
        timeout(Duration::from_secs(5), async {
            loop {
                let heard = self.link.heard.recv().await?;
                if want(&heard) {
                    return Some(heard);
                }
            }
        })
        .await
        .ok()
        .flatten()
    }

    async fn wait_up(&mut self, n: u32) {
        self.next(|h| matches!(h, Heard::Up { relays_up } if *relays_up >= n))
            .await
            .expect("relays up");
    }

    /// Bodies heard in the next `ms`.
    async fn drain(&mut self, ms: u64) -> Vec<Body> {
        let mut out = Vec::new();
        let _ = timeout(Duration::from_millis(ms), async {
            while let Some(h) = self.link.heard.recv().await {
                if let Heard::Body(b) = h {
                    out.push(*b);
                }
            }
        })
        .await;
        out
    }
}

fn is_chat(text: &'static str) -> impl Fn(&Heard) -> bool {
    move |h| matches!(h, Heard::Body(b) if matches!(&b.m, Message::Chat { text: t, .. } if t == text))
}

#[tokio::test]
async fn two_members_hear_each_other_once_through_three_relays() {
    let relays = start(3).await;
    let mut ada = Member::new(SECRET, &relays).await;
    let mut ren = Member::new(SECRET, &relays).await;
    ada.hello();
    ren.next(|h| matches!(h, Heard::Body(b) if matches!(b.m, Message::Hello { .. })))
        .await
        .expect("Ren hears Ada's Hello");
    ada.say(Message::Chat { id: "c1".into(), text: "hi".into() });
    let bodies = ren.drain(800).await;
    let chats = bodies.iter().filter(|b| matches!(b.m, Message::Chat { .. })).count();
    assert_eq!(chats, 1, "first copy only: {bodies:?}");
    // Ada hears her own echo once too, and each relay measured a round trip.
    let own = ada.drain(300).await;
    assert_eq!(own.iter().filter(|b| matches!(b.m, Message::Chat { .. })).count(), 1);
    // Every relay carried the event.
    for relay in &relays {
        assert!(relay.events().len() >= 2);
    }
}

#[tokio::test]
async fn relays_see_nothing_and_outsiders_hear_nothing() {
    let relays = start(1).await;
    let mut ada = Member::new(SECRET, &relays).await;
    let mut outsider = Member::new([9; 16], &relays).await;
    ada.hello();
    ada.say(Message::Chat { id: "c1".into(), text: "the secret word".into() });
    assert!(outsider.drain(800).await.is_empty());
    for event in relays[0].events() {
        let json = serde_json::to_string(&event).unwrap();
        // A phrase with a space can't be in base64; a short name is looked for outside the
        // sealed body, which random base64 can spell by chance.
        assert!(!json.contains("secret word"), "{json}");
        let mut open = serde_json::to_value(&event).unwrap();
        open["content"] = serde_json::Value::Null;
        assert!(!open.to_string().contains("Mika"), "{open}");
        assert_eq!(event.kind.as_u16(), kaeri_room::envelope::KIND);
        let tag = RoomKeys::new(SECRET).send_tag(event.created_at.as_secs() as i64 * 1000);
        assert!(json.contains(&tag));
    }
}

#[tokio::test]
async fn a_stranger_cant_speak_as_a_member() {
    let relays = start(1).await;
    let mut ada = Member::new(SECRET, &relays).await;
    let mut ren = Member::new(SECRET, &relays).await;
    let mut stranger = Member::new(SECRET, &relays).await;
    ada.hello();
    ren.next(|h| matches!(h, Heard::Body(b) if matches!(b.m, Message::Hello { .. })))
        .await
        .unwrap();
    // The stranger holds the room key but claims Ada's mid with its own identity.
    stranger.id = Identity::new();
    let ada_mid = ada.id.mid();
    let mut fake = stranger.body(Message::Leave);
    fake.mid = ada_mid;
    stranger.link.out.send(Out::Body(fake)).unwrap();
    let heard = ren.drain(800).await;
    assert!(!heard.iter().any(|b| matches!(b.m, Message::Leave)), "{heard:?}");
}

#[tokio::test]
async fn a_rate_limited_relay_gets_no_heartbeats_and_the_room_holds_on_the_others() {
    let relays = start(3).await;
    let mut ada = Member::new(SECRET, &relays).await;
    let mut ren = Member::new(SECRET, &relays).await;
    ada.hello();
    ren.next(|h| matches!(h, Heard::Body(b) if matches!(b.m, Message::Hello { .. })))
        .await
        .unwrap();
    relays[0].refuse(Some("rate-limited: slow down"), Some(1));
    ada.say(Message::Status);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let before = relays[0].events().len();
    for _ in 0..3 {
        ada.say(Message::Heartbeat);
    }
    ada.say(Message::Chat { id: "c".into(), text: "still here".into() });
    ren.next(is_chat("still here")).await.expect("the other relays carry it");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        relays[0].events().len(),
        before,
        "no heartbeat or chat to a rate-limited relay"
    );
    // A change still goes to it.
    ada.say(Message::Status);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(relays[0].events().len(), before + 1);
}

#[tokio::test]
async fn the_send_cap_drops_heartbeats_and_holds_changes() {
    let relays = start(1).await;
    let mut ada = Member::new(SECRET, &relays).await;
    ada.hello();
    for _ in 0..pool::CAP_BURST + 4 {
        ada.say(Message::Heartbeat);
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    // A burst's worth in ten seconds: the Hello and the heartbeats that fit; the rest dropped.
    assert_eq!(relays[0].events().len(), pool::CAP_BURST);
    ada.say(Message::Status);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        relays[0].events().len(),
        pool::CAP_BURST,
        "a change waits for room under the cap"
    );
}

#[tokio::test]
async fn auth_required_is_answered_and_the_event_sent_again() {
    let relays = start(1).await;
    relays[0].require_auth(true);
    let mut ada = Member::new(SECRET, &relays).await;
    let mut ren = Member::new(SECRET, &relays).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    ada.hello();
    ren.next(|h| matches!(h, Heard::Body(b) if matches!(b.m, Message::Hello { .. })))
        .await
        .expect("the Hello went through after AUTH, on a subscription made after AUTH");
}

#[tokio::test]
async fn a_relay_that_keeps_refusing_for_its_own_reasons_is_unhealthy() {
    // Live: a spare took a new key's first few events, then refused the rest with a reason of
    // its own ("Policy violated and pubkey is not in our web of trust."), no NIP-01 prefix, and
    // went on counting as healthy, so the room never swapped it.
    let relays = start(2).await;
    let mut ada = Member::new(SECRET, &relays).await;
    relays[0].refuse(Some("Policy violated and pubkey is not in our web of trust."), None);
    for n in 0..2 {
        ada.say(Message::Chat { id: format!("c{n}"), text: "a line".into() });
    }
    assert!(
        ada.next(|h| matches!(h, Heard::Relays(list) if !list[0].healthy)).await.is_none(),
        "one or two refusals are nothing yet"
    );
    ada.say(Message::Chat { id: "c2".into(), text: "a line".into() });
    ada.next(|h| matches!(h, Heard::Relays(list) if !list[0].healthy && list[1].healthy))
        .await
        .expect("three in a row: unhealthy");
    // It takes one again: healthy again.
    relays[0].refuse(None, None);
    ada.say(Message::Chat { id: "c3".into(), text: "a line".into() });
    ada.next(|h| matches!(h, Heard::Relays(list) if list[0].healthy)).await.expect("healthy");
}

#[tokio::test]
async fn restricted_after_auth_leaves_the_relay_unusable() {
    let relays = start(2).await;
    relays[0].require_auth(true);
    relays[0].restrict(true);
    let mut ada = Member { link: join(SECRET, &relays).await, id: Identity::new(), ctr: 0 };
    ada.next(|h| matches!(h, Heard::Relays(list) if !list[0].healthy && list[1].healthy))
        .await
        .expect("relay 0 marked unhealthy");
    ada.next(|h| matches!(h, Heard::Up { relays_up: 1 })).await.expect("one relay up");
}

#[tokio::test]
async fn what_is_said_last_before_leaving_still_goes_out() {
    // CI: a Leave sent with something else just ahead of it, the room closing behind them, was
    // never sent: the pool stopped once it saw the room gone, with the Leave still unread.
    let relays = start(1).await;
    let mut ada = Member::new(SECRET, &relays).await;
    let mut ren = Member::new(SECRET, &relays).await;
    ada.hello();
    ren.next(|h| matches!(h, Heard::Body(b) if matches!(b.m, Message::Hello { .. })))
        .await
        .unwrap();
    ada.say(Message::Status);
    ada.say(Message::Leave);
    drop(ada);
    ren.next(|h| matches!(h, Heard::Body(b) if matches!(b.m, Message::Leave)))
        .await
        .expect("the Leave goes out");
}

#[tokio::test]
async fn a_leave_is_taken_by_a_relay_that_takes_events_a_moment_later() {
    // Live: on the public relays no Leave ever arrived. The pool wrote it and closed the socket
    // at once, and a relay that takes events a moment after they come drops those of a
    // connection that is gone by then.
    let relays = start(1).await;
    relays[0].ingest_after(150);
    let mut ada = Member::new(SECRET, &relays).await;
    let mut ren = Member::new(SECRET, &relays).await;
    ada.hello();
    ren.next(|h| matches!(h, Heard::Body(b) if matches!(b.m, Message::Hello { .. })))
        .await
        .unwrap();
    ada.say(Message::Leave);
    drop(ada);
    ren.next(|h| matches!(h, Heard::Body(b) if matches!(b.m, Message::Leave)))
        .await
        .expect("the Leave is taken before the socket closes");
}

#[tokio::test]
async fn a_relay_kept_through_a_swap_is_not_asked_again() {
    // Live: each swap to a spare sent the subscription to every relay again, and each kept
    // relay sent everything of the last 30 s over again.
    let relays = start(2).await;
    let mut ada = Member::new(SECRET, &relays[..1]).await;
    assert_eq!(relays[0].reqs(), 1);
    ada.link.out.send(Out::Relays(urls(&relays))).unwrap();
    ada.wait_up(2).await;
    assert_eq!(relays[1].reqs(), 1, "the new relay is asked");
    assert_eq!(relays[0].reqs(), 1, "the kept one isn't asked again");
}

#[tokio::test]
async fn a_hang_up_reconnects_and_resubscribes() {
    let relays = start(1).await;
    let mut ada = Member::new(SECRET, &relays).await;
    let mut ren = Member::new(SECRET, &relays).await;
    ada.hello();
    ren.next(|h| matches!(h, Heard::Body(b) if matches!(b.m, Message::Hello { .. })))
        .await
        .unwrap();
    relays[0].hang_up();
    ren.next(|h| matches!(h, Heard::Up { relays_up: 0 })).await.expect("down");
    ren.next(|h| matches!(h, Heard::Up { relays_up: 1 })).await.expect("back after 1 s");
    ada.wait_up(1).await;
    ada.say(Message::Chat { id: "c2".into(), text: "back".into() });
    ren.next(is_chat("back")).await.expect("subscribed again");
}

#[tokio::test]
async fn what_is_sent_right_after_a_refresh_still_goes_out() {
    // Neon: back in the foreground, the Status and SyncReq sent right after Refresh were dropped
    // as each relay reconnected.
    let relays = start(3).await;
    let mut ada = Member::new(SECRET, &relays).await;
    let mut ren = Member::new(SECRET, &relays).await;
    ada.hello();
    ren.next(|h| matches!(h, Heard::Body(b) if matches!(b.m, Message::Hello { .. })))
        .await
        .unwrap();
    ada.link.out.send(Out::Refresh).unwrap();
    ada.say(Message::Chat { id: "c3".into(), text: "foreground".into() });
    ren.next(is_chat("foreground")).await.expect("sent after the refresh");
}

#[tokio::test]
async fn what_is_said_while_no_relay_is_up_goes_out_when_one_is() {
    // Back in the foreground, a line of chat said before any socket was open again was lost.
    let relays = start(1).await;
    relays[0].retain(60);
    let mut ada = Member::new(SECRET, &relays).await;
    let mut ren = Member::new(SECRET, &relays).await;
    ada.hello();
    ren.next(|h| matches!(h, Heard::Body(b) if matches!(b.m, Message::Hello { .. })))
        .await
        .unwrap();
    relays[0].down(true);
    ada.next(|h| matches!(h, Heard::Up { relays_up: 0 })).await.expect("down");
    ada.say(Message::Chat { id: "c4".into(), text: "while away".into() });
    // A heartbeat said meanwhile is not worth keeping.
    ada.say(Message::Heartbeat);
    tokio::time::sleep(Duration::from_millis(300)).await;
    relays[0].down(false);
    timeout(Duration::from_secs(10), async {
        while ren.next(is_chat("while away")).await.is_none() {}
    })
    .await
    .expect("sent once a relay was up");
}

#[tokio::test]
async fn what_waits_under_the_cap_survives_a_refresh() {
    // Back in the foreground after a burst: the line waiting for room under the relay's cap was
    // thrown away when the refresh closed the socket.
    let relays = start(1).await;
    let mut ada = Member::new(SECRET, &relays).await;
    let mut ren = Member::new(SECRET, &relays).await;
    ada.hello();
    ren.next(|h| matches!(h, Heard::Body(b) if matches!(b.m, Message::Hello { .. })))
        .await
        .unwrap();
    // The Hello and the burst fill the cap; the burst is echoed, so the refresh doesn't send it
    // again (doing that as well would run into the minute's cap, which only frees after 60 s).
    let last = pool::CAP_BURST - 2;
    for n in 0..=last {
        ada.say(Message::Chat { id: format!("b{n}"), text: format!("burst {n}") });
    }
    let tail = format!("burst {last}");
    let is_tail = |h: &Heard| matches!(h, Heard::Body(b) if matches!(&b.m, Message::Chat { text, .. } if *text == tail));
    timeout(Duration::from_secs(10), async { while ren.next(&is_tail).await.is_none() {} })
        .await
        .expect("the burst fits under the cap");
    tokio::time::sleep(Duration::from_millis(300)).await;
    ada.say(Message::Chat { id: "over".into(), text: "over the cap".into() });
    ada.link.out.send(Out::Refresh).unwrap();
    // The line waits for room under the cap through the refresh.
    timeout(Duration::from_secs(30), async {
        while ren.next(is_chat("over the cap")).await.is_none() {}
    })
    .await
    .expect("sent once there was room");
}

#[tokio::test]
async fn no_relay_answers_and_the_join_says_so() {
    let dead = FakeRelay::start().await;
    dead.down(true);
    let started = tokio::time::Instant::now();
    let result = pool::open_with(SECRET, vec![dead.url()], options()).await;
    assert!(result.is_err());
    assert!(started.elapsed() >= Duration::from_secs(8));
}

#[tokio::test]
async fn the_spares_are_tried_when_the_links_relays_are_gone() {
    let dead = FakeRelay::start().await;
    dead.down(true);
    let spare = FakeRelay::start().await;
    let link = pool::open_with(
        SECRET,
        vec![dead.url()],
        Options { spares: vec![spare.url()], ..options() },
    )
    .await
    .expect("the spare answers");
    assert_eq!(link.relays, vec![spare.url()]);
}

#[tokio::test]
async fn the_background_flush_is_answered() {
    let relays = start(1).await;
    let mut ada = Member::new(SECRET, &relays).await;
    ada.hello();
    let body = ada.body(Message::Status);
    ada.link.out.send(Out::Flush(body)).unwrap();
    ada.next(|h| matches!(h, Heard::Flushed)).await.expect("flushed on the relay's OK");
    // A relay that never answers: flushed after 2 s anyway.
    relays[0].down(true);
    let body = ada.body(Message::Status);
    ada.link.out.send(Out::Flush(body)).unwrap();
    ada.next(|h| matches!(h, Heard::Flushed)).await.expect("flushed after the limit");
}

#[tokio::test]
async fn a_rekey_moves_everyone_present_to_the_new_tag() {
    let relays = start(1).await;
    let mut ada = Member::new(SECRET, &relays).await;
    let mut ren = Member::new(SECRET, &relays).await;
    ada.hello();
    ren.next(|h| matches!(h, Heard::Body(b) if matches!(b.m, Message::Hello { .. })))
        .await
        .unwrap();
    let next = [5; 16];
    ada.link.out.send(Out::Rekey(next)).unwrap();
    ren.link.out.send(Out::Rekey(next)).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    ada.say(Message::Chat { id: "c3".into(), text: "new key".into() });
    ren.next(is_chat("new key")).await.expect("heard under the new key");
    let last = relays[0].events().last().cloned().unwrap();
    let tag = RoomKeys::new(next).send_tag(last.created_at.as_secs() as i64 * 1000);
    assert!(serde_json::to_string(&last).unwrap().contains(&tag));
    // Someone left on the old key still hears nothing new, and isn't heard after two minutes.
    let mut late = Member::new(SECRET, &relays).await;
    ada.say(Message::Chat { id: "c4".into(), text: "after".into() });
    assert!(late.drain(500).await.is_empty());
}

#[tokio::test]
async fn what_is_heard_on_the_retired_key_is_said_apart() {
    // Session F9: an old invite's joiner was let in on the retired key. The pool says which key
    // opened an event, so the room can take a member's late word and admit no one. Ren, not yet
    // moved, says Hello only after Ada's rekey: its proof names the room id before it, which
    // must still bind (it didn't, and everything Ren said after was dropped as unbound).
    let relays = start(1).await;
    let mut ada = Member::new(SECRET, &relays).await;
    let mut ren = Member::new(SECRET, &relays).await;
    ada.link.out.send(Out::Rekey([6; 16])).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    ren.hello();
    ren.say(Message::Chat { id: "c5".into(), text: "still old".into() });
    let heard = ada
        .next(|h| matches!(h, Heard::Retired(b) | Heard::Body(b) if matches!(&b.m, Message::Chat { text, .. } if text == "still old")))
        .await
        .expect("heard on the retired key");
    assert!(matches!(heard, Heard::Retired(_)), "{heard:?}");
}

#[tokio::test]
async fn a_network_gone_without_a_word_is_noticed_and_found_again_in_seconds() {
    // Session F10: packets dropped for 30 s, sockets never closed. Nothing noticed (45 s of
    // silence, checked every 20 s), TCP's own retries delivered the heartbeats sent meanwhile
    // 12 to 42 s late, all at once, and the member was heard again 24 s after the network was
    // back. Now: no answer to what was sent within 8 s is a lost socket, attempts come about
    // every 5 s, and the expendable sends (heartbeats) aren't sent again.
    let relays = start(1).await;
    let mut ada = Member::new(SECRET, &relays).await;
    let mut ren = Member::new(SECRET, &relays).await;
    ada.hello();
    ren.next(|h| matches!(h, Heard::Body(b) if matches!(b.m, Message::Hello { .. })))
        .await
        .unwrap();
    relays[0].stall(true);
    let before = relays[0].events().len();
    ada.say(Message::Heartbeat);
    ada.say(Message::Chat { id: "c6".into(), text: "while gone".into() });
    timeout(Duration::from_secs(12), async {
        while ada.next(|h| matches!(h, Heard::Up { relays_up: 0 })).await.is_none() {}
    })
    .await
    .expect("the stalled socket noticed within the answer limit");
    tokio::time::sleep(Duration::from_secs(3)).await;
    relays[0].stall(false);
    let back = std::time::Instant::now();
    timeout(Duration::from_secs(10), async {
        while ren.next(is_chat("while gone")).await.is_none() {}
    })
    .await
    .expect("the chat goes once the network is back");
    assert!(back.elapsed() < Duration::from_secs(8), "back after {:?}", back.elapsed());
    // The chat went again on the new socket; the heartbeat didn't.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        relays[0].events().len(),
        before + 1,
        "only the chat: {:?}",
        relays[0].events().len()
    );
}

#[tokio::test]
async fn a_relay_that_echoes_without_ok_is_never_taken_for_a_lost_socket() {
    // Neon 10: an event counted as answered only on its OK; a relay that echoes our events
    // without one had the socket taken for lost every 8 s, round and round.
    let relays = start(1).await;
    relays[0].no_ok(true);
    let mut ada = Member::new(SECRET, &relays).await;
    ada.hello();
    ada.say(Message::Chat { id: "c7".into(), text: "echoed".into() });
    let down = timeout(Duration::from_secs(12), async {
        while ada.next(|h| matches!(h, Heard::Up { relays_up: 0 })).await.is_none() {}
    })
    .await;
    assert!(down.is_err(), "the socket was taken for lost");
}

/// F57: a public relay that never says OK to our room events, nor echoes them, had its live
/// socket closed and opened again every 10 s ("1 of 3 relays isn't answering", sends lost in
/// each gap). Its socket answers (the room's other events come on it): it stays.
#[tokio::test]
async fn a_relay_that_never_acknowledges_our_events_is_kept_while_its_socket_answers() {
    let relays = start(1).await;
    relays[0].no_ok(true);
    relays[0].no_echo(true);
    let mut ada = Member::new(SECRET, &relays).await;
    let mut ren = Member::new(SECRET, &relays).await;
    ada.hello();
    ren.hello();
    let talk = tokio::spawn(async move {
        for n in 0..10 {
            ren.say(Message::Chat { id: format!("r{n}"), text: "still here".into() });
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        ren
    });
    ada.say(Message::Chat { id: "a1".into(), text: "unacknowledged".into() });
    let down = timeout(Duration::from_secs(16), async {
        while ada.next(|h| matches!(h, Heard::Up { relays_up: 0 })).await.is_none() {}
    })
    .await;
    assert!(down.is_err(), "the live socket was taken for lost");
    // What Ada said went on: Ren heard it.
    let mut ren = talk.await.unwrap();
    assert!(
        timeout(Duration::from_secs(3), async {
            while ren.next(is_chat("unacknowledged")).await.is_none() {}
        })
        .await
        .is_ok(),
        "Ren never heard Ada's chat"
    );
}

/// F57, a quiet room: nothing else comes on the socket, so the watchdog asks for a frame (a
/// ping) half way to the limit; the pong is the socket's answer, and it stays.
#[tokio::test]
async fn a_quiet_socket_that_answers_a_ping_is_kept_when_our_events_go_unacknowledged() {
    let relays = start(1).await;
    relays[0].no_ok(true);
    relays[0].no_echo(true);
    let mut ada = Member::new(SECRET, &relays).await;
    ada.hello();
    ada.say(Message::Chat { id: "q1".into(), text: "into the quiet".into() });
    let down = timeout(Duration::from_secs(16), async {
        while ada.next(|h| matches!(h, Heard::Up { relays_up: 0 })).await.is_none() {}
    })
    .await;
    assert!(down.is_err(), "the quiet live socket was taken for lost");
}

/// F57, as t1d's trace has it: a public relay held our events back (no OK, no echo, nothing on
/// the socket at all) for over 8 s, then answered them late. We took the socket for lost at 8 s,
/// and what it held from the closed socket was never sent on. Its socket still answers a ping:
/// it stays, and the room hears what was held.
#[tokio::test]
async fn a_relay_that_holds_our_events_back_a_while_is_kept_and_passes_them_on() {
    let relays = start(1).await;
    let mut ada = Member::new(SECRET, &relays).await;
    let mut ren = Member::new(SECRET, &relays).await;
    ada.hello();
    ren.next(|h| matches!(h, Heard::Body(b) if matches!(b.m, Message::Hello { .. })))
        .await
        .unwrap();
    relays[0].ingest_after(10_000);
    ada.say(Message::Chat { id: "h1".into(), text: "held back".into() });
    let down = timeout(Duration::from_secs(14), async {
        while ada.next(|h| matches!(h, Heard::Up { relays_up: 0 })).await.is_none() {}
    })
    .await;
    assert!(down.is_err(), "the held-back socket was taken for lost");
    assert!(ren.next(is_chat("held back")).await.is_some(), "what the relay held never came");
}

#[tokio::test]
async fn the_clock_moves_only_when_two_relays_agree() {
    let relays = start(3).await;
    relays[0].date(-90, None);
    relays[1].date(-85, Some(0));
    let link = pool::open_with(SECRET, urls(&relays), Options::default()).await.unwrap();
    timeout(Duration::from_secs(5), async {
        while link.offset.load(std::sync::atomic::Ordering::Relaxed) == 0 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("corrected");
    let off = link.offset.load(std::sync::atomic::Ordering::Relaxed);
    assert!((-92_000..=-83_000).contains(&off), "{off}");

    let lone = start(3).await;
    lone[0].date(-3600, None);
    let link = pool::open_with(SECRET, urls(&lone), Options::default()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(link.offset.load(std::sync::atomic::Ordering::Relaxed), 0);
}

#[tokio::test]
async fn two_bodies_said_in_the_same_millisecond_both_arrive() {
    // A rejoiner's Hello and Status go out together, with the same t and created_at: each is
    // its own event, and both are heard.
    let relays = start(3).await;
    let mut ada = Member::new(SECRET, &relays).await;
    let mut ren = Member::new(SECRET, &relays).await;
    ren.hello();
    ren.say(Message::Status);
    let bodies = ada.drain(800).await;
    let hello = bodies.iter().filter(|b| matches!(b.m, Message::Hello { .. })).count();
    let status = bodies.iter().filter(|b| matches!(b.m, Message::Status)).count();
    assert_eq!((hello, status), (1, 1), "{bodies:?}");
    assert_eq!(bodies[0].t, bodies[1].t);
}
