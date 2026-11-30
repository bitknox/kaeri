//! Sub or dub chosen for one play, as after a failed start (Android review 11): it goes with
//! that play, never for the session.
#![cfg(feature = "testing")]

use std::{sync::Arc, thread, time::Duration};

use kaeri_core::{ids::AnilistId, media::Translation};
use kaeri_ffi::{FfiDirs, FfiEngine, FfiHost, FfiScene};
use kaeri_model::{command::Command, event::Event, starting::StartStep};
use kaeri_testkit::fixtures::{AIRING, FINISHED};

const PATIENCE: Duration = Duration::from_secs(60);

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

fn read_until(
    engine: &Arc<FfiEngine>,
    until: impl Fn(&Event) -> bool + Send + 'static,
) -> Vec<Event> {
    let engine = Arc::clone(engine);
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let mut read = Vec::new();
        loop {
            let batch = futures::executor::block_on(engine.next_events());
            let found = batch.iter().any(&until);
            let empty = batch.is_empty();
            read.extend(batch);
            if found || empty {
                let _ = tx.send((read, found));
                break;
            }
        }
    });
    let (read, found) = rx.recv_timeout(PATIENCE).expect("the event in time");
    assert!(found, "the engine stopped first, having said: {read:?}");
    read
}

/// The source and translation a start of `id`'s `episode` found its streams in.
fn found(
    read: &[Event],
    id: AnilistId,
    episode: &str,
) -> Option<(Option<String>, Translation)> {
    read.iter().find_map(|event| match event {
        Event::StartingStep {
            id: at,
            episode: ep,
            step: StartStep::Found { source, translation, .. },
            ..
        } if *at == id && ep == episode => Some((source.clone(), *translation)),
        _ => None,
    })
}

fn is_found(id: AnilistId, episode: &'static str) -> impl Fn(&Event) -> bool + Send + 'static {
    move |event| {
        matches!(event, Event::StartingStep { id: at, episode: ep, step: StartStep::Found { .. }, .. }
            if *at == id && ep == episode)
    }
}

/// The Switching scene, whose sources list FINISHED's episode 7 in the dub. What a start found is
/// said with the translation it looked for.
#[test]
fn dub_chosen_for_one_play_goes_with_it_and_the_next_title_plays_as_settings_have_it() {
    let root = tempfile::tempdir().expect("a temporary directory");
    let dir = |name: &str| root.path().join(name).display().to_string();
    let dirs = FfiDirs { config: dir("config"), data: dir("data"), cache: dir("cache") };
    let engine = FfiEngine::start_scene_on(
        dirs,
        Arc::new(Quiet),
        FfiScene::Switching { media: "/tmp/episode.mkv".into() },
        kaeri_engine::clock::Clock::default(),
    )
    .expect("the engine starts");

    // The start failed; the viewer chose Dub for it, and the app plays it again so.
    engine.send(Command::Play {
        id: FINISHED,
        episode: "7".into(),
        from_start: false,
        translation: Some(Translation::Dub),
    });
    let read = read_until(&engine, is_found(FINISHED, "7"));
    assert_eq!(
        found(&read, FINISHED, "7").map(|(_, t)| t),
        Some(Translation::Dub),
        "this play in the dub: {read:?}"
    );
    let session_dub = |read: &[Event]| {
        read.iter()
            .any(|e| matches!(e, Event::Settings(v) if v.translation == Translation::Dub))
    };
    assert!(!session_dub(&read), "nothing session-wide: {read:?}");

    // The next title, played as the app plays anything, goes by Settings: the sub.
    engine.send(Command::Play {
        id: AIRING,
        episode: "1".into(),
        from_start: false,
        translation: None,
    });
    let read = read_until(&engine, is_found(AIRING, "1"));
    assert_eq!(found(&read, AIRING, "1").map(|(_, t)| t), Some(Translation::Sub), "{read:?}");
    assert!(!session_dub(&read), "nothing session-wide: {read:?}");
    engine.shutdown();
}
