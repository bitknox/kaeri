//! Play on TV, end to end over loopback, as the apps hold it: one testing engine runs a TV's
//! remote, another is the phone. The phone's browse finds the TV, pairs with the code the TV is
//! asked to show, plays a fixture title on it and drives it from the card, and Forget unpairs it
//! on both sides. A second phone pairs from the TV's QR link without typing a code.
#![cfg(all(feature = "testing", feature = "remote"))]

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use kaeri_ffi::{
    FfiCastBrowser, FfiCastSink, FfiDirs, FfiDiscoverySink, FfiEngine, FfiFakeCast, FfiHost,
    FfiLinkPhase, FfiLinkSent, FfiRemoteCard, FfiStart, FfiTvBrowser, FfiTvCommand, FfiTvLink,
    FfiTvProblem, FfiTvRowKind, FfiTvSender,
};
use kaeri_model::{event::Event, remote::FrontIntent};
use kaeri_testkit::fixtures;

const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Keychain(Mutex<HashMap<String, String>>);

impl FfiHost for Keychain {
    fn open_url(&self, _url: String) -> bool {
        false
    }

    fn notify(&self, _title: String, _body: String) {}

    fn secret_get(&self, id: String) -> Option<String> {
        self.0.lock().unwrap().get(&id).cloned()
    }

    fn secret_set(&self, id: String, value: String) -> bool {
        self.0.lock().unwrap().insert(id, value);
        true
    }

    fn secret_delete(&self, id: String) -> bool {
        self.0.lock().unwrap().remove(&id);
        true
    }
}

struct Started {
    engine: Arc<FfiEngine>,
    events: mpsc::Receiver<Event>,
    _root: tempfile::TempDir,
}

fn start() -> Started {
    let root = tempfile::tempdir().expect("a temporary directory");
    let started = start_in(root.path());
    Started { _root: root, ..started }
}

/// A testing engine over the folders in `root`, which outlive it: what an app opened again
/// finds.
fn start_in(root: &std::path::Path) -> Started {
    let dir = |name: &str| root.join(name).display().to_string();
    let dirs = FfiDirs { config: dir("config"), data: dir("data"), cache: dir("cache") };
    let engine =
        FfiEngine::start_testing(dirs, Arc::new(Keychain::default()), FfiStart::default())
            .expect("the engine starts");
    let (tx, events) = mpsc::channel();
    let reader = Arc::clone(&engine);
    thread::spawn(move || {
        loop {
            let batch = futures::executor::block_on(reader.next_events());
            if batch.is_empty() {
                return;
            }
            for event in batch {
                if tx.send(event).is_err() {
                    return;
                }
            }
        }
    });
    Started { engine, events, _root: tempfile::tempdir().expect("a temporary directory") }
}

impl Started {
    fn intent(&self) -> FrontIntent {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.events.recv_timeout(left) {
                Ok(Event::Remote(intent)) => return intent,
                Ok(_) => {}
                Err(_) => panic!("no intent from the remote in time"),
            }
        }
    }
}

/// The platform's DNS-SD, as an app's browser reports to the sink: here the one TV, found at
/// 127.0.0.1 with its advert's TXT record, and a link-local address the sink drops.
struct Browser {
    instance: String,
    port: u16,
    txt: Vec<kaeri_ffi::FfiTxtPair>,
    stopped: Mutex<bool>,
}

impl FfiTvBrowser for Browser {
    fn start(&self, sink: Arc<FfiDiscoverySink>) {
        sink.found(
            self.instance.clone(),
            vec!["fe80::1%en0".into(), "127.0.0.1".into()],
            self.port,
            self.txt.clone(),
        );
    }

    fn stop(&self) {
        *self.stopped.lock().unwrap() = true;
    }
}

fn until<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(Instant::now() < deadline, "{what} in time");
        thread::sleep(Duration::from_millis(20));
    }
}

fn card_until(
    link: &FfiTvLink,
    what: &str,
    check: impl Fn(&FfiRemoteCard) -> bool,
) -> FfiRemoteCard {
    until(what, || Some(link.card()).filter(|card| check(card)))
}

fn block<F: std::future::Future>(future: F) -> F::Output {
    futures::executor::block_on(future)
}

#[test]
fn a_phone_finds_pairs_plays_and_forgets_a_tv() {
    let tv = start();
    let remote =
        block(tv.engine.start_remote("Living room".into(), 0)).expect("the TV listens");
    let advert = remote.advert();
    assert!(!remote.has_paired_phone(), "no Send to phone before a phone pairs");

    let phone = start();
    let sender: Arc<FfiTvSender> =
        phone.engine.tv_sender("Mika's phone".into(), "kaeri-test/0".into()).unwrap();
    assert!(sender.rows().is_empty(), "nothing before a browse");
    let browser = Arc::new(Browser {
        instance: advert.instance.clone(),
        port: advert.port,
        txt: advert.txt.clone(),
        stopped: Mutex::new(false),
    });
    sender.browse(browser.clone());
    let row = until("the TV is found", || sender.rows().into_iter().next());
    assert_eq!(row.name, "Living room");
    assert_eq!(row.kind, FfiTvRowKind::New);
    assert_eq!(row.detail, "Not paired yet");
    assert_eq!(row.address.as_deref(), Some(format!("127.0.0.1:{}", advert.port).as_str()));

    // The six digits the TV shows for this phone.
    let pairing = block(sender.pair(row.key.clone())).expect("the TV answers");
    assert_eq!(pairing.tv_name(), "Living room");
    assert!(pairing.needs_code());
    block(pairing.request_code()).expect("the TV shows a code");
    let FrontIntent::ShowPairingCode { code, phone: name } = tv.intent() else {
        panic!("no code on the TV")
    };
    assert_eq!(name, "Mika's phone");
    let wrong = if code == "000000" { "111111" } else { "000000" };
    let refused = block(pairing.pair(Some(wrong.into()))).unwrap_err();
    let kaeri_ffi::FfiTvError::Failed { problem, reason } = refused;
    assert_eq!(problem, FfiTvProblem::WrongCode);
    assert!(reason.starts_with("That code didn't match"), "{reason}");
    let spaced = format!("{} {}", &code[..3], &code[3..]);
    let paired = block(pairing.pair(Some(spaced))).expect("the right code pairs");
    assert_eq!(paired.name, "Living room");
    assert_eq!(tv.intent(), FrontIntent::HidePairingCode);
    assert_eq!(tv.intent(), FrontIntent::Paired { phone: "Mika's phone".into() });
    assert_eq!(sender.paired().len(), 1);
    let row = until("the row reads paired", || {
        sender.rows().into_iter().find(|row| row.kind == FfiTvRowKind::Paired)
    });
    assert_eq!(row.fingerprint.as_deref(), Some(paired.fingerprint.as_str()));
    sender.stop_browsing();
    assert!(*browser.stopped.lock().unwrap());
    let away = sender.rows();
    assert_eq!(away.len(), 1);
    assert_eq!(away[0].kind, FfiTvRowKind::PairedAway, "still listed at its last address");

    // Play on TV, then the card's controls.
    let link = sender.link(paired.fingerprint.clone()).expect("a link to a paired TV");
    card_until(&link, "connected", |card| card.phase == FfiLinkPhase::Connected);
    let id = fixtures::FINISHED;
    block(link.play(id, fixtures::title(id), "2".into(), Some(300.0)))
        .expect("the TV takes the episode");
    let card = card_until(&link, "the TV stages the episode", |card| card.now.is_some());
    let now = card.now.unwrap();
    assert_eq!(now.title, fixtures::title(id));
    assert_eq!(now.episode, "2");
    assert!(now.episode_line.starts_with("Episode 2"), "{}", now.episode_line);
    assert_eq!(card.tv_name, "Living room");

    block(link.send(FfiTvCommand::Volume { step: 5.0 })).unwrap();
    assert_eq!(tv.intent(), FrontIntent::Volume { step: 5.0 });
    block(link.send(FfiTvCommand::Text { text: "harbour".into(), submit: true })).unwrap();
    assert_eq!(tv.intent(), FrontIntent::Text { text: "harbour".into(), submit: true });
    remote.set_volume(35.0);
    card_until(&link, "the TV's volume", |card| {
        card.now.as_ref().and_then(|now| now.volume) == Some(35.0)
    });

    // Send to phone, from the TV's "not installed" panel: the phone is handed the page.
    assert!(remote.has_paired_phone());
    let page = "https://hikari.example/t/1?ep=4";
    assert_eq!(remote.send_link(page.into()), FfiLinkSent::Sent { phones: 1 });
    assert_eq!(block(link.next_link()).as_deref(), Some(page));
    assert_eq!(remote.send_link("http://hikari.example/t/1".into()), FfiLinkSent::Refused);
    link.hang_up();
    assert_eq!(block(link.next_link()), None, "no more links once closed");
    assert!(block(link.send(FfiTvCommand::TogglePause)).is_err(), "nothing sent once closed");

    // Forget: the TV hears it and lets the phone go.
    assert!(block(sender.forget(paired.fingerprint.clone())));
    assert!(sender.paired().is_empty());
    until("the TV forgets the phone", || remote.paired().is_empty().then_some(()));

    // A second phone, from the QR code on the TV's Pair a phone screen: no code typed.
    let opened = remote.open_pairing().expect("a code");
    let qr = remote.pair_link("127.0.0.1".into(), Some(opened)).unwrap();
    let tablet = start();
    let sender = tablet.engine.tv_sender("Ren's tablet".into(), "kaeri-test/0".into()).unwrap();
    let pairing = block(sender.pair(qr)).expect("the scanned link connects");
    assert!(!pairing.needs_code(), "the link carried the code");
    block(pairing.pair(None)).expect("pairs with the scanned code");
    assert_eq!(remote.paired().len(), 1);
    assert_eq!(sender.paired()[0].name, "Living room");

    tv.engine.shutdown();
    phone.engine.shutdown();
    tablet.engine.shutdown();
}

#[test]
fn the_fake_tv_plays_to_a_script_for_the_fixtures_apps() {
    let phone = start();
    let fake = phone.engine.start_fake_tv("Living room".into()).unwrap();
    let sender = phone.engine.tv_sender("Mika's phone".into(), "kaeri-test/0".into()).unwrap();
    let code = fake.open_code();
    let pairing = block(sender.pair(fake.pair_link(Some(code)))).unwrap();
    let paired = block(pairing.pair(None)).unwrap();
    let link = sender.link(paired.fingerprint).unwrap();
    block(link.play(fixtures::FINISHED, String::new(), "3".into(), None)).unwrap();
    let card = card_until(&link, "playing", |card| {
        card.now.as_ref().is_some_and(|now| !now.loading && !now.subtitles.is_empty())
    });
    let now = card.now.unwrap();
    assert_eq!(now.audio.len(), 2);
    assert!(!now.subtitles_off);
    assert_eq!(now.skip.as_ref().map(|s| s.label.as_str()), Some("Skip opening"));
    block(
        link.send(FfiTvCommand::Track { kind: kaeri_ffi::FfiTvTrackKind::Subtitle, id: None }),
    )
    .unwrap();
    card_until(&link, "subtitles off", |card| {
        card.now.as_ref().is_some_and(|n| n.subtitles_off)
    });
    block(link.send(FfiTvCommand::TogglePause)).unwrap();
    card_until(&link, "paused", |card| card.now.as_ref().is_some_and(|n| n.paused));
    block(link.send(FfiTvCommand::Next)).unwrap();
    card_until(&link, "the next episode", |card| {
        card.now.as_ref().is_some_and(|n| n.episode == "4")
    });
    assert!(fake.commands().iter().any(|c| c.starts_with("play")));
    let page = "https://lantern.example/watch/3";
    assert_eq!(fake.send_link(page.into()), 1);
    assert_eq!(block(link.next_link()).as_deref(), Some(page));
    fake.revoke_all();
    card_until(&link, "unpaired", |card| card.phase == FfiLinkPhase::Unpaired);
    phone.engine.shutdown();
}

/// A `_googlecast._tcp` browse, as an app's browser reports to the sink: the fake TVs' adverts.
struct CastBrowse(Vec<Arc<FfiFakeCast>>);

impl FfiCastBrowser for CastBrowse {
    fn start(&self, sink: Arc<FfiCastSink>) {
        for fake in &self.0 {
            let advert = fake.advert();
            sink.found(advert.instance, vec![fake.host()], advert.port, advert.txt);
        }
    }

    fn stop(&self) {}
}

fn fake_cast_options() -> kaeri_ffi::FfiFakeCastOptions {
    kaeri_ffi::FfiFakeCastOptions {
        fixed_volume: true,
        fetches: true,
        refuses: false,
        launch_ms: 0,
        full_statuses: false,
        answer_late_ms: None,
        remembers: false,
        own_receiver_fails: false,
    }
}

#[test]
fn a_slow_tv_wakes_the_card_while_its_start_counts_seconds() {
    let phone = start();
    let living = phone
        .engine
        .start_fake_cast(
            "Living room".into(),
            kaeri_ffi::FfiFakeCastOptions { launch_ms: 4000, ..fake_cast_options() },
        )
        .unwrap();
    let sender = phone.engine.tv_sender("Mika's laptop".into(), "kaeri-test/0".into()).unwrap();
    sender.browse_cast(Arc::new(CastBrowse(vec![living.clone()])));
    let rows =
        until("the TV listed", || Some(sender.cast_rows()).filter(|rows| rows.len() == 1));
    let cast = sender.cast(rows[0].key.clone(), fixtures::FINISHED, "3".into(), None).unwrap();
    until("the start counting", || cast.card().phase_line);
    // An app polls the next card on its own executor, outside the engine's runtime, and nothing
    // else changes while the TV opens the receiver, so only the second's tick can wake it.
    let started = std::time::Instant::now();
    let card = futures::executor::block_on(cast.next_card()).expect("a card");
    assert!(started.elapsed() < std::time::Duration::from_secs(3), "{card:?}");
    cast.stop();
    living.stop();
    phone.engine.shutdown();
}

#[test]
fn a_fixtures_cast_plays_on_a_fake_tv_and_one_that_refuses_says_why() {
    let phone = start();
    let living =
        phone.engine.start_fake_cast("Living room".into(), fake_cast_options()).unwrap();
    let kitchen = phone
        .engine
        .start_fake_cast(
            "Kitchen display".into(),
            kaeri_ffi::FfiFakeCastOptions { refuses: true, ..fake_cast_options() },
        )
        .unwrap();
    let sender = phone.engine.tv_sender("Mika's laptop".into(), "kaeri-test/0".into()).unwrap();
    sender.browse_cast(Arc::new(CastBrowse(vec![living.clone(), kitchen.clone()])));
    let rows =
        until("both TVs listed", || Some(sender.cast_rows()).filter(|rows| rows.len() == 2));
    let key = |name: &str| rows.iter().find(|r| r.name == name).unwrap().key.clone();

    let cast = sender.cast(key("Living room"), fixtures::FINISHED, "3".into(), None).unwrap();
    let card = until("the cast playing", || {
        Some(cast.card()).filter(|c| c.card.now.as_ref().is_some_and(|n| !n.loading))
    });
    // The fake TV's volume is fixed: the TV's own remote sets it, so the card offers no mute.
    assert_eq!(card.volume_control, kaeri_ffi::FfiVolumeControl::Fixed);
    assert!(!card.can_mute);
    // A play sent to a TV holds no session (the hub's rule since the session came in): the card
    // is where its volume shows. The session's sheet has nothing to offer here, mute or not.
    assert_eq!(sender.cast_state().state, kaeri_ffi::FfiCastSessionState::Idle);
    assert!(card.notice.is_none());
    cast.stop();
    until("stopped", || Some(cast.card()).filter(|c| c.card.over));

    let refused =
        sender.cast(key("Kitchen display"), fixtures::FINISHED, "3".into(), None).unwrap();
    let card = until("the refusal", || Some(refused.card()).filter(|c| c.card.over));
    assert!(
        matches!(card.notice, Some(kaeri_model::Msg::NoticeCastRefused { .. })),
        "{card:?}"
    );
    living.stop();
    kitchen.stop();
    phone.engine.shutdown();
}

/// A phone casting to a fake TV: the TV's engine, the TV, the phone's engine, its sender and
/// where the record of the cast is.
struct Casting {
    tv: Started,
    living: Arc<kaeri_ffi::FfiFakeCast>,
    phone: Started,
    sender: Arc<kaeri_ffi::FfiTvSender>,
    path: std::path::PathBuf,
}

/// A phone casting episode 3 to a fake "Living room" from an engine over `root`, once the
/// record of the cast names it.
fn casting_from(root: &std::path::Path) -> Casting {
    let tv = start();
    let living = tv
        .engine
        .start_fake_cast(
            "Living room".into(),
            kaeri_ffi::FfiFakeCastOptions { remembers: true, ..fake_cast_options() },
        )
        .unwrap();
    let phone = start_in(root);
    let sender = phone.engine.tv_sender("Mika's laptop".into(), "kaeri-test/0".into()).unwrap();
    sender.browse_cast(Arc::new(CastBrowse(vec![living.clone()])));
    let rows =
        until("the TV listed", || Some(sender.cast_rows()).filter(|rows| rows.len() == 1));
    let cast = sender.cast(rows[0].key.clone(), fixtures::FINISHED, "3".into(), None).unwrap();
    until("the cast playing", || {
        Some(cast.card()).filter(|c| c.card.now.as_ref().is_some_and(|n| !n.loading))
    });
    let path = root.join("data").join("remote").join("cast-session.json");
    // Kept with the episode on the TV once it plays.
    let record = until("the record names the episode", || {
        std::fs::read(&path).ok().filter(|bytes| {
            serde_json::from_slice::<serde_json::Value>(bytes)
                .is_ok_and(|r| r["card"] == serde_json::json!([fixtures::FINISHED.get(), "3"]))
        })
    });
    let record: serde_json::Value = serde_json::from_slice(&record).unwrap();
    assert!(record["tv"]["address"].is_string(), "{record}");
    drop(cast);
    Casting { tv, living, phone, sender, path }
}

/// The app opened again over `root` joins the TV quietly, never as connecting.
fn joined_again(root: &std::path::Path) -> Started {
    let again = start_in(root);
    let sender = again.engine.tv_sender("Mika's laptop".into(), "kaeri-test/0".into()).unwrap();
    let view = until("joined at launch", || {
        let view = sender.cast_state();
        assert_ne!(view.state, kaeri_ffi::FfiCastSessionState::Connecting, "{view:?}");
        Some(view).filter(|v| v.state == kaeri_ffi::FfiCastSessionState::Playing)
    });
    assert_eq!(view.device_name.as_deref(), Some("Living room"));
    again
}

/// The cast an app leaves running is joined again when it is opened: the testing engine keeps
/// the record in its data folder as the app's engine does, and the next launch over that folder
/// joins the TV quietly. Here the system ends the app, with no winding down.
#[test]
fn a_cast_left_running_is_joined_again_by_the_next_launch_over_the_same_folders() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let Casting { tv, living, phone, sender, .. } = casting_from(root.path());
    drop(sender);
    phone.engine.end_abruptly();
    drop(phone);

    let again = joined_again(root.path());
    living.stop();
    again.engine.shutdown();
    tv.engine.shutdown();
}

/// An engine started for a background task over the app's folders, as a scheduled refresh or a
/// notification's action starts one with every switch off, neither reaches for the TV a cast
/// was left running on nor touches its record. The app opened after it still joins the cast.
#[test]
fn a_background_engine_leaves_the_cast_and_its_record_alone() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let Casting { tv, living, phone, sender, path } = casting_from(root.path());
    drop(sender);
    phone.engine.end_abruptly();
    drop(phone);
    let record = std::fs::read(&path).unwrap();
    let connects = living.heard("CONNECT");

    let dir = |name: &str| root.path().join(name).display().to_string();
    let dirs = FfiDirs { config: dir("config"), data: dir("data"), cache: dir("cache") };
    let quiet = kaeri_ffi::FfiBackground {
        prune: false,
        update_check: false,
        digest: false,
        datasets: false,
        sync_loops: false,
        store_refresh: false,
        player_check: false,
        keep_next: false,
        rejoin_cast: false,
    };
    let background =
        FfiEngine::start_testing_in_background(dirs, Arc::new(Keychain::default()), quiet)
            .expect("the engine starts");
    thread::sleep(Duration::from_secs(2));
    background.shutdown();
    assert_eq!(living.heard("CONNECT"), connects, "the TV was not reached");
    assert_eq!(std::fs::read(&path).ok(), Some(record), "the record is untouched");

    let again = joined_again(root.path());
    living.stop();
    again.engine.shutdown();
    tv.engine.shutdown();
}

/// Quitting the app, as an iPhone swiped away or a desktop app closed with no question, leaves
/// the TV playing and its record kept: the next launch joins it.
#[test]
fn quitting_the_app_leaves_the_cast_playing_for_the_next_launch_to_join() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let Casting { tv, living, phone, sender, path } = casting_from(root.path());
    let stops = living.heard("STOP");
    drop(sender);
    phone.engine.shutdown();
    drop(phone);
    assert_eq!(living.heard("STOP"), stops, "the TV was told nothing");
    assert!(path.exists(), "the record stays");

    let again = joined_again(root.path());
    living.stop();
    again.engine.shutdown();
    tv.engine.shutdown();
}

/// Stop casting sent just ahead of the quit, as a desktop's quit question does, stops the TV
/// before the app goes, and leaves nothing for the next launch to join.
#[test]
fn stop_casting_then_quitting_stops_the_tv_before_the_app_goes() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let Casting { tv, living, phone, sender, path } = casting_from(root.path());
    let stops = living.heard("STOP");
    sender.cast_disconnect();
    phone.engine.shutdown();
    drop(sender);
    drop(phone);
    assert!(living.heard("STOP") > stops, "the TV was told to stop");
    assert!(!path.exists(), "no record is left");
    living.stop();
    tv.engine.shutdown();
}
