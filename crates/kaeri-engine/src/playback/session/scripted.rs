//! Playbacks against a scripted player, in any build: the session behind its link, with no mpv
//! and no `desktop` feature needed, as a front end's own player will drive it.

use std::sync::{Arc, Mutex};

use kaeri_core::{
    ids::AnilistId,
    media::Translation,
    stream::{Stream, StreamKind, Subtitle},
};
use kaeri_model::{
    command::PlayerCommand,
    event::Event,
    playback::{Ending, SkipEdge},
};
use kaeri_net::HttpClient;
use kaeri_playback::{PlaybackEvent, ScriptEvent, SkipKind, companion};
use kaeri_store::{ServerFailure, ServerHealth, ServerKey, Store};
use serde_json::json;
use tokio::sync::mpsc;

use super::{Machine, PlaySettings, play};
use crate::{
    host::Host,
    playback::{
        EpisodeEntry, NextEpisode, PlaybackContext,
        link::{
            Overlay,
            fake::{Call, ScriptedOpener},
        },
        power::{PowerSource, ReportedPower},
        shaders::{self, Budget, Display, Look, Source},
        slot::PlayerSlot,
        starting::Swarm,
    },
};

/// A host that writes down the links it is asked to open, and opens them.
#[derive(Default)]
struct Links(Mutex<Vec<String>>);

impl Host for Links {
    fn open_url(&self, url: &str) -> Result<(), String> {
        self.0.lock().unwrap().push(url.to_owned());
        Ok(())
    }

    fn notify(&self, _: &str, _: &str) {}
}

const RUNTIME: f64 = 120.0;

/// A file opening as a player reports it: loaded with English audio picked ahead of the
/// Japanese, its own chapters, and the display it plays on.
fn opening(chapters: &[(&str, f64)]) -> Vec<PlaybackEvent> {
    vec![
        PlaybackEvent::Loaded,
        PlaybackEvent::TrackList(json!([
            { "type": "video", "id": 1, "selected": true },
            { "type": "audio", "id": 1, "lang": "eng", "selected": true },
            { "type": "audio", "id": 2, "lang": "jpn" },
            { "type": "sub", "id": 1, "lang": "eng", "title": "Full" },
        ])),
        PlaybackEvent::Chapters(chapters.iter().map(|(t, s)| ((*t).to_owned(), *s)).collect()),
        PlaybackEvent::Display {
            width: 1920,
            height: 1080,
            compute: true,
            refresh_hz: None,
            edr_headroom: None,
            software: false,
            older_renderer: false,
        },
    ]
}

/// The rest of the file: the picture, `source` wide and high, a playhead from start to end,
/// and the end.
fn playing(source: (u64, u64)) -> Vec<PlaybackEvent> {
    let mut events = vec![PlaybackEvent::VideoParams(json!({
        "w": source.0, "h": source.1, "dw": source.0, "dh": source.1,
        "primaries": "bt.709", "gamma": "bt.1886",
    }))];
    let mut second = 0.0;
    while second < RUNTIME {
        events.push(PlaybackEvent::Progress { position: second, duration: Some(RUNTIME) });
        second += 1.0;
    }
    events.push(PlaybackEvent::Ended { complete: true });
    events
}

/// One whole file as a player reports it.
fn file(chapters: &[(&str, f64)], source: (u64, u64)) -> Vec<PlaybackEvent> {
    [opening(chapters), playing(source)].concat()
}

fn context(episode: &str, next: Option<&str>) -> PlaybackContext {
    PlaybackContext {
        anilist_id: AnilistId::new(900_001),
        mal_id: None,
        episode: episode.into(),
        title: "Stardust Wayfarer".into(),
        translation: Translation::Sub,
        resume_at: None,
        runtime_secs: None,
        speed: None,
        volume: None,
        next: next.map(|n| NextEpisode { number: n.into(), title: None, thumbnail: None }),
        episodes: (1..=12)
            .map(|n| EpisodeEntry {
                number: n.to_string(),
                title: None,
                watched: false,
                filler: false,
            })
            .collect(),
        cover_url: None,
        banner_url: None,
        episode_total: None,
    }
}

fn stream(kind: StreamKind) -> Stream {
    Stream {
        provider_id: "yamabiko".into(),
        subtitles: vec![Subtitle {
            language: "en".into(),
            url: "file:///fixtures/stardust-wayfarer.en.ass".into(),
            hard: false,
            format: None,
        }],
        ..Stream::new("https://cdn.example/stardust-wayfarer/1.mp4", kind)
            .with_header("Referer", "https://player.example/")
    }
}

pub(super) fn settings() -> PlaySettings {
    PlaySettings {
        threshold: 0.85,
        auto_skip: false,
        auto_skip_recap: false,
        ask_was_opening: false,
        find_skip_times: false,
        share_skip_times: Some(false),
        mark_chapters: false,
        skip_button: true,
        fullscreen: true,
        subtitle_language: Some("eng".into()),
        auto_next: true,
        night_mode: false,
        remember_tracks: false,
        look: Look::Natural,
        shader_dir: None,
        tone_mapping: "auto".into(),
        tracker_ids: Vec::new(),
        presence: Default::default(),
        reports: Default::default(),
        party: Default::default(),
        up_next_countdown: 10,
        mpv_options: Vec::new(),
        untracked: false,
        privacy: Default::default(),
        further: Default::default(),
        switches: Default::default(),
        swarm: Default::default(),
        begin: Default::default(),
        ahead: Default::default(),
    }
}

/// What a test plays on: the scripted opener, a slot, the host and the power source.
struct Rig {
    opener: Arc<ScriptedOpener>,
    slot: PlayerSlot,
    links: Arc<Links>,
    power: Arc<dyn PowerSource>,
    store: Store,
    _scratch: tempfile::TempDir,
}

impl Rig {
    fn new(files: Vec<Vec<PlaybackEvent>>) -> Self {
        let scratch = tempfile::tempdir().unwrap();
        Self::with(Arc::new(ScriptedOpener::new(scratch.path(), files)), scratch)
    }

    fn with(opener: Arc<ScriptedOpener>, scratch: tempfile::TempDir) -> Self {
        Self {
            opener,
            slot: PlayerSlot::default(),
            links: Arc::default(),
            power: Arc::new(ReportedPower::default()),
            store: Store::open_in_memory().unwrap(),
            _scratch: scratch,
        }
    }

    /// Play `stream` as `episode`, to its end, and return what the playback said.
    async fn play(
        &self,
        stream: Stream,
        context: PlaybackContext,
        settings: PlaySettings,
    ) -> Vec<Event> {
        self.play_all(vec![stream], context, settings).await
    }

    /// Play `streams`, best first, as resolution hands them over, and return what was said.
    async fn play_all(
        &self,
        streams: Vec<Stream>,
        context: PlaybackContext,
        settings: PlaySettings,
    ) -> Vec<Event> {
        let (_controls, commands) = mpsc::unbounded_channel::<PlayerCommand>();
        self.play_steered(streams, context, settings, commands).await
    }

    /// Play `streams` steered by `commands`, which the test sends, and return what was said.
    async fn play_steered(
        &self,
        streams: Vec<Stream>,
        context: PlaybackContext,
        settings: PlaySettings,
        commands: mpsc::UnboundedReceiver<PlayerCommand>,
    ) -> Vec<Event> {
        let (tx, mut rx) = mpsc::unbounded_channel();
        self.play_heard(streams, context, settings, commands, tx).await;
        let mut events = Vec::new();
        while let Ok(event) = rx.try_recv() {
            events.push(event);
        }
        events
    }

    /// Play `streams` steered by `commands`, saying what the playback says on `tx` as it says
    /// it, for a test that waits on it.
    async fn play_heard(
        &self,
        streams: Vec<Stream>,
        context: PlaybackContext,
        settings: PlaySettings,
        commands: mpsc::UnboundedReceiver<PlayerCommand>,
        tx: mpsc::UnboundedSender<Event>,
    ) {
        let http = HttpClient::offline(&kaeri_core::config::NetworkConfig::default()).unwrap();
        let machine = Machine {
            opener: self.opener.clone(),
            slot: self.slot.clone(),
            host: self.links.clone(),
            power: self.power.clone(),
            offline: Default::default(),
            sources: None,
        };
        let playing = play(
            streams,
            context,
            self.store.clone(),
            http,
            machine,
            settings,
            tx.into(),
            commands,
        );
        tokio::time::timeout(std::time::Duration::from_secs(30), playing)
            .await
            .expect("the playback ends");
    }
}

fn ending(events: &[Event]) -> Option<Ending> {
    events.iter().rev().find_map(|event| match event {
        Event::PlaybackEnded { ending, .. } => Some(ending.clone()),
        _ => None,
    })
}

fn toasts(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Toast(notice) => Some(notice.text.clone()),
            _ => None,
        })
        .collect()
}

/// Where in `calls` the first call `matches` accepts is, if anywhere.
fn position(calls: &[Call], matches: impl Fn(&Call) -> bool) -> Option<usize> {
    calls.iter().position(matches)
}

#[tokio::test]
async fn a_playback_opens_a_window_loads_the_file_and_plays_it_to_its_end() {
    let rig = Rig::new(vec![file(&[("Opening", 0.0), ("Part A", 30.0)], (1920, 1080))]);
    let events = rig.play(stream(StreamKind::Mp4), context("1", None), settings()).await;
    let calls = rig.opener.calls();

    assert_eq!(calls.first(), Some(&Call::Open { fullscreen: true }));
    // What the window shows while the file opens, then the file with its own options: the
    // stream's headers, its title, and the sub watcher's languages.
    let opening = position(
        &calls,
        |c| matches!(c, Call::Overlay(Overlay::Starting { card, .. }) if card.phase == companion::Phase::Loading),
    );
    let load = position(&calls, |c| matches!(c, Call::Load { .. })).expect("the file loads");
    assert!(opening.is_some_and(|opening| opening < load), "{calls:#?}");
    let Call::Load { url, options } = &calls[load] else { unreachable!() };
    assert_eq!(url, "https://cdn.example/stardust-wayfarer/1.mp4");
    let option = |key: &str| options.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
    assert_eq!(option("http-header-fields"), Some("Referer: https://player.example/"));
    assert_eq!(option("force-media-title"), Some("Stardust Wayfarer · Episode 1"));
    assert_eq!(option("alang"), Some("ja,jpn,jp"));
    assert_eq!(calls.get(load - 1), Some(&Call::Overlay(Overlay::ThumbnailUrl(None))));
    // Once loaded: the external subtitles, then the Japanese audio in place of mpv's pick.
    assert!(calls.contains(&Call::AddSubtitle {
        url: "file:///fixtures/stardust-wayfarer.en.ass".into(),
        title: Some("en".into()),
        language: Some("en".into()),
    }));
    assert!(calls.contains(&Call::Set { property: "aid", value: json!(2) }));
    // The opening is offered as a skip from the file's own chapters, and cleared once past.
    assert!(
        calls
            .contains(&Call::Overlay(Overlay::SkipOffer { kind: SkipKind::Opening, to: 30.0 }))
    );
    assert!(calls.contains(&Call::Overlay(Overlay::SkipCleared)));
    // Nothing follows the episode, so the window closes.
    assert_eq!(calls.last(), Some(&Call::Shutdown));
    assert_eq!(ending(&events), Some(Ending::Complete { next: None }));
    // And what was watched is written down.
    let completed = rig.store.completed_episodes(AnilistId::new(900_001)).unwrap();
    assert_eq!(completed, ["1"], "episode 1 is recorded as watched");
}

#[tokio::test]
async fn a_resume_point_opens_the_file_there_unless_the_viewer_asked_to_begin_at_nought() {
    let start_of = |rig: &Rig| {
        rig.opener.calls().into_iter().find_map(|c| match c {
            Call::Load { options, .. } => {
                Some(options.iter().find(|(k, _)| k == "start").map(|(_, v)| v.clone()))
            }
            _ => None,
        })
    };
    let resuming = || PlaybackContext { resume_at: Some(606.0), ..context("1", None) };

    let rig = Rig::new(vec![file(&[("Opening", 0.0)], (1920, 1080))]);
    let events = rig.play(stream(StreamKind::Mp4), resuming(), settings()).await;
    assert!(start_of(&rig).flatten().is_some(), "it resumes");
    assert!(events.iter().any(|e| matches!(e, Event::Resumed { .. })));

    let rig = Rig::new(vec![file(&[("Opening", 0.0)], (1920, 1080))]);
    let asked = settings();
    asked.begin.store(true, std::sync::atomic::Ordering::SeqCst);
    let events = rig.play(stream(StreamKind::Mp4), resuming(), asked).await;
    assert_eq!(start_of(&rig), Some(None), "it opens at nought");
    assert!(!events.iter().any(|e| matches!(e, Event::Resumed { .. })), "nothing resumed");
    let id = AnilistId::new(900_001);
    assert_eq!(rig.store.resume_position(id, "1").unwrap(), None, "no position was kept");
}

#[tokio::test]
async fn a_file_that_ends_before_it_plays_keeps_where_the_episode_was_left() {
    // A cast stopped on the TV while its file loaded: the player says it ended, never having
    // said a position. Where the episode was left stays the resume point.
    let id = AnilistId::new(900_001);
    let rig = Rig::new(vec![vec![PlaybackEvent::Ended { complete: false }]]);
    let kept = kaeri_store::WatchEvent {
        duration_secs: Some(1_435.0),
        ..kaeri_store::WatchEvent::new(id, "1", 606.0)
    };
    rig.store.record_event(&kept).unwrap();
    let resuming = PlaybackContext { resume_at: Some(606.0), ..context("1", None) };
    let events = rig.play(stream(StreamKind::Mp4), resuming, settings()).await;
    assert_eq!(ending(&events), Some(Ending::Failed), "{events:?}");
    assert_eq!(rig.store.resume_position(id, "1").unwrap(), Some(606.0));
    assert!(rig.store.completed_episodes(id).unwrap().is_empty());
}

#[tokio::test]
async fn a_playback_without_tracking_plays_to_its_end_and_writes_nothing_down() {
    let rig = Rig::new(vec![file(&[("Opening", 0.0), ("Part A", 30.0)], (1920, 1080))]);
    let settings =
        PlaySettings { tracker_ids: vec!["anilist".into()], ..settings() }.untracked();
    assert!(
        settings.tracker_ids.is_empty() && !settings.remember_tracks && !settings.auto_next
    );
    let events = rig.play(stream(StreamKind::Mp4), context("1", None), settings).await;

    assert!(rig.opener.calls().iter().any(|c| matches!(c, Call::Load { .. })), "it plays");
    assert_eq!(ending(&events), Some(Ending::Complete { next: None }));
    let id = AnilistId::new(900_001);
    assert!(rig.store.completed_episodes(id).unwrap().is_empty(), "no history");
    assert_eq!(rig.store.resume_position(id, "1").unwrap(), None, "no resume point");
}

#[tokio::test]
async fn the_seek_bar_is_told_its_marks_and_what_is_held_but_nothing_held_while_paused() {
    let cached = |end: f64| PlaybackEvent::Cached(vec![(0.0, end)]);
    let events = [
        opening(&[("Opening", 0.0), ("Part A", 30.0)]),
        vec![
            cached(10.0),
            PlaybackEvent::Paused(true),
            cached(50.0),
            cached(60.0),
            PlaybackEvent::Paused(false),
        ],
        playing((1920, 1080)),
    ]
    .concat();
    let rig = Rig::new(vec![events]);
    rig.play(stream(StreamKind::Mp4), context("1", None), settings()).await;
    let calls = rig.opener.calls();

    let marks: Vec<_> = calls
        .iter()
        .filter_map(|call| match call {
            Call::Overlay(Overlay::Timeline(marks)) => Some(marks.clone()),
            _ => None,
        })
        .collect();
    assert!(
        marks.last().is_some_and(|marks| marks.len() == 1
            && marks[0].kind == SkipKind::Opening
            && marks[0].start == 0.0
            && marks[0].end == 30.0),
        "the file's opening, once its chapters are in: {marks:#?}"
    );
    let held: Vec<_> = calls
        .iter()
        .filter_map(|call| match call {
            Call::Overlay(Overlay::Buffered(ranges)) => Some(ranges.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(held, [vec![(0.0, 10.0)], vec![(0.0, 60.0)]], "the latest once play carries on");
}

#[tokio::test]
async fn your_own_mark_is_skipped_and_marked_on_a_file_of_its_length() {
    let rig = Rig::new(vec![file(&[], (1920, 1080))]);
    let mark = |kind: &str, start_ms, length_ms| kaeri_store::SkipMark {
        anilist_id: AnilistId::new(900_001),
        episode: "1".into(),
        kind: kind.into(),
        start_ms,
        end_ms: start_ms + 30_000,
        length_ms,
        marked_at: 1,
        skip_id: None,
    };
    rig.store.put_skip_mark(&mark("op", 5_000, 125_000)).unwrap();
    // Marked on a file twice as long: another cut, not used here.
    rig.store.put_skip_mark(&mark("ed", 80_000, 240_000)).unwrap();
    rig.play(stream(StreamKind::Mp4), context("1", None), settings()).await;

    let marks: Vec<_> = rig
        .opener
        .calls()
        .iter()
        .filter_map(|call| match call {
            Call::Overlay(Overlay::Timeline(marks)) => Some(marks.clone()),
            _ => None,
        })
        .collect();
    let last = marks.last().expect("the seek bar is told");
    assert_eq!(last.len(), 1, "{last:#?}");
    assert_eq!((last[0].kind, last[0].start, last[0].end), (SkipKind::Opening, 5.0, 35.0));
    assert_eq!(last[0].origin, kaeri_playback::SkipOrigin::Yours);
}

#[tokio::test]
async fn the_next_episode_plays_in_the_window_the_last_one_left() {
    let rig = Rig::new(vec![file(&[], (1920, 1080)), file(&[], (1920, 1080))]);
    let first = rig.play(stream(StreamKind::Mp4), context("1", Some("2")), settings()).await;
    assert_eq!(ending(&first), Some(Ending::Complete { next: Some("2".into()) }));
    let parked = rig.opener.calls();
    assert!(!parked.contains(&Call::Shutdown), "the window waits for the next episode");
    assert!(matches!(
        parked.last(),
        Some(Call::Overlay(Overlay::Starting { card, episode, .. }))
            if card.text == "Up next · Episode 2" && episode == "2"
    ));

    let second = rig.play(stream(StreamKind::Mp4), context("2", None), settings()).await;
    assert_eq!(ending(&second), Some(Ending::Complete { next: None }));
    let calls = rig.opener.calls();
    let opened = calls.iter().filter(|c| matches!(c, Call::Open { .. })).count();
    assert_eq!(opened, 1, "one window for both episodes");
    assert_eq!(calls.iter().filter(|c| matches!(c, Call::Load { .. })).count(), 2);
    assert_eq!(calls.last(), Some(&Call::Shutdown));
}

/// An ending early in the episode, such as an ending theme over a first episode's cold open,
/// is only a segment to skip. Up Next waits for the ending in the last part of the episode, and
/// so does the look-ahead for the next one, here and on a TV, which takes the same card.
#[tokio::test]
async fn an_early_ending_neither_starts_up_next_nor_finds_the_next_episode() {
    const LENGTH: f64 = 1541.0;
    // The early interval as aniskip's types would say it, and the closing one as the other.
    for (early, late) in [("ed", "mixed-ed"), ("mixed-ed", "ed")] {
        let mut events = opening(&[]);
        events.extend((0..=300).map(|s| PlaybackEvent::Progress {
            position: f64::from(s),
            duration: Some(LENGTH),
        }));
        events.push(PlaybackEvent::Ended { complete: false });
        let rig = Rig::new(vec![events]);
        let mark = |kind: &str, start_ms, end_ms| kaeri_store::SkipMark {
            anilist_id: AnilistId::new(900_001),
            episode: "1".into(),
            kind: kind.into(),
            start_ms,
            end_ms,
            length_ms: 1_541_000,
            marked_at: 1,
            skip_id: None,
        };
        for (kind, start_ms, end_ms) in [
            ("recap", 0, 20_000),
            ("op", 20_800, 137_400),
            (early, 24_000, 137_000),
            (late, 1_400_000, 1_490_000),
        ] {
            rig.store.put_skip_mark(&mark(kind, start_ms, end_ms)).unwrap();
        }
        let said = rig.play(stream(StreamKind::Mp4), context("1", Some("2")), settings()).await;

        let placed: Vec<Option<f64>> = rig
            .opener
            .calls()
            .iter()
            .filter_map(|call| match call {
                Call::Overlay(Overlay::Next { card: Some(card), .. }) => Some(card.at),
                _ => None,
            })
            .collect();
        assert!(
            placed.iter().flatten().all(|at| *at == 1400.0),
            "{early}: Up Next only at the closing ending: {placed:?}"
        );
        assert_eq!(placed.last(), Some(&Some(1400.0)), "{early}: {placed:?}");
        assert!(
            !said.iter().any(|event| matches!(event, Event::PrefetchNext { .. })),
            "{early}: nothing found ahead 300 s into a 1541 s episode"
        );
    }
}

#[tokio::test]
async fn a_licensed_stream_is_handed_to_the_host_and_no_window_opens() {
    let rig = Rig::new(Vec::new());
    let link =
        Stream::new("https://hikari.example/watch/G2XU04E88", StreamKind::ExternalDeepLink);
    let events = rig.play(link, context("1", None), settings()).await;

    assert_eq!(*rig.links.0.lock().unwrap(), ["https://hikari.example/watch/G2XU04E88"]);
    assert!(rig.opener.calls().is_empty(), "{:?}", rig.opener.calls());
    assert_eq!(toasts(&events), ["Opened in your browser."]);
    assert_eq!(ending(&events), Some(Ending::Elsewhere));
}

#[tokio::test]
async fn a_link_that_is_not_a_web_address_is_never_handed_to_the_host() {
    for url in [
        "file:///System/Applications/Calculator.app",
        "smb://share.example/films",
        "watchapp://episode/1",
    ] {
        let rig = Rig::new(Vec::new());
        let link = Stream::new(url, StreamKind::ExternalDeepLink);
        let events = rig.play(link, context("1", None), settings()).await;

        assert!(rig.links.0.lock().unwrap().is_empty(), "{url} was opened");
        assert!(rig.opener.calls().is_empty(), "{:?}", rig.opener.calls());
        assert_eq!(toasts(&events).len(), 1, "{url}");
        assert!(toasts(&events)[0].starts_with("Couldn't open that."), "{:?}", toasts(&events));
        assert_eq!(ending(&events), Some(Ending::Failed));
    }
}

#[tokio::test]
async fn a_player_that_will_not_open_fails_the_playback_in_words() {
    let scratch = tempfile::tempdir().unwrap();
    let rig = Rig::with(Arc::new(ScriptedOpener::refusing(scratch.path())), scratch);
    let events = rig.play(stream(StreamKind::Mp4), context("1", None), settings()).await;

    assert_eq!(rig.opener.calls(), [Call::Open { fullscreen: true }]);
    assert_eq!(
        toasts(&events),
        ["Couldn't start mpv. Check that it runs on its own. (not installed)"]
    );
    assert_eq!(ending(&events), Some(Ending::Failed));
}

/// The chain the session should settle on for a 720p source on a 1080p display.
fn chain_for(on_battery: bool, dir: &std::path::Path) -> Vec<String> {
    let source = Source { width: 1280, height: 720, hdr: None, planar: true };
    let display = Display {
        width: 1920,
        height: 1080,
        compute: true,
        software: false,
        older_renderer: false,
    };
    let chain =
        shaders::choose(Look::Natural, &source, Some(display), Budget { on_battery, eased: 0 });
    shaders::paths(&chain, dir)
}

/// The last chain the window was told to run.
fn last_shaders(calls: &[Call]) -> Option<Vec<String>> {
    calls.iter().rev().find_map(|call| match call {
        Call::Shaders(paths) => Some(paths.clone()),
        _ => None,
    })
}

/// A power source that says `battery`, and tells the test it was asked.
struct Asked {
    battery: bool,
    asked: tokio::sync::Notify,
}

impl PowerSource for Asked {
    fn on_battery(&self) -> Option<bool> {
        self.asked.notify_one();
        Some(self.battery)
    }
}

/// The last chain a window on `battery` power settles on, for a 720p source on a 1080p display.
///
/// The picture is reported only once the battery has been asked, as a real file's is reported
/// some time into it: with every event waiting at once, the session would never wait, and the
/// timer that asks the battery could go unserved until the file had ended.
async fn settled_on(battery: bool, dir: &std::path::Path) -> Option<Vec<String>> {
    let mut rig = Rig::new(vec![opening(&[])]);
    let power = Arc::new(Asked { battery, asked: tokio::sync::Notify::new() });
    rig.power = power.clone();
    let settings = PlaySettings { shader_dir: Some(dir.to_owned()), ..settings() };
    let report = async {
        power.asked.notified().await;
        let window = rig.opener.window().expect("a window is open");
        for event in playing((1280, 720)) {
            let _ = window.send(event);
        }
    };
    tokio::join!(rig.play(stream(StreamKind::Mp4), context("1", None), settings), report);
    last_shaders(&rig.opener.calls())
}

#[tokio::test]
async fn the_chain_goes_by_what_the_power_source_says() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(settled_on(false, dir.path()).await, Some(chain_for(false, dir.path())));
    assert_eq!(settled_on(true, dir.path()).await, Some(chain_for(true, dir.path())));
    assert_ne!(
        chain_for(true, dir.path()),
        chain_for(false, dir.path()),
        "the battery lightens it"
    );
}

/// The last chain a window settles on for a file whose picture reports `events` once it has
/// opened on `display`.
async fn chain_after(
    display: PlaybackEvent,
    events: Vec<PlaybackEvent>,
    dir: &std::path::Path,
) -> Option<Vec<String>> {
    let mut file = opening(&[]);
    *file.last_mut().expect("the opening ends on the display") = display;
    file.extend(events);
    file.push(PlaybackEvent::Ended { complete: true });
    let rig = Rig::new(vec![file]);
    let settings = PlaySettings { shader_dir: Some(dir.to_owned()), ..settings() };
    rig.play(stream(StreamKind::Mp4), context("1", None), settings).await;
    last_shaders(&rig.opener.calls())
}

/// `video-params` for a picture `size` wide and high, in `pixelformat`.
fn params(size: (u32, u32), pixelformat: &str) -> PlaybackEvent {
    PlaybackEvent::VideoParams(json!({
        "w": size.0, "h": size.1, "dw": size.0, "dh": size.1, "pixelformat": pixelformat,
        "primaries": "bt.709", "gamma": "bt.1886",
    }))
}

const P720: (u32, u32) = (1280, 720);
const P480: (u32, u32) = (854, 480);

/// The chain for a source `size` wide and high on a 1080p display, as `choose` gives it.
fn chosen(
    size: (u32, u32),
    planar: bool,
    compute: bool,
    eased: u8,
    dir: &std::path::Path,
) -> Vec<String> {
    let source = Source { width: size.0, height: size.1, hdr: None, planar };
    let display =
        Display { width: 1920, height: 1080, compute, software: false, older_renderer: false };
    let budget = Budget { on_battery: false, eased };
    shaders::paths(&shaders::choose(Look::Natural, &source, Some(display), budget), dir)
}

/// A 1080p display, its renderer with compute shaders or without.
fn display(compute: bool) -> PlaybackEvent {
    PlaybackEvent::Display {
        width: 1920,
        height: 1080,
        compute,
        refresh_hz: None,
        edr_headroom: None,
        software: false,
        older_renderer: false,
    }
}

#[tokio::test]
async fn a_renderer_without_compute_gets_no_artcnn() {
    let dir = tempfile::tempdir().unwrap();
    let settled = chain_after(display(false), vec![params(P720, "yuv420p")], dir.path()).await;
    assert_eq!(settled, Some(chosen(P720, true, false, 0, dir.path())));
    assert_ne!(settled, Some(chosen(P720, true, true, 0, dir.path())), "ArtCNN is left out");
}

#[tokio::test]
async fn a_software_renderer_gets_no_shaders_at_all() {
    // F27: a VM's WARP, told by the app. A 480p picture would have AniSD and KrigBilateral.
    let dir = tempfile::tempdir().unwrap();
    let warp = match display(true) {
        PlaybackEvent::Display { width, height, compute, refresh_hz, edr_headroom, .. } => {
            PlaybackEvent::Display {
                width,
                height,
                compute,
                refresh_hz,
                edr_headroom,
                software: true,
                older_renderer: false,
            }
        }
        _ => unreachable!(),
    };
    let settled = chain_after(warp, vec![params(P480, "yuv420p")], dir.path()).await;
    // No chain is ever set: nothing, or an empty one.
    assert!(settled.unwrap_or_default().is_empty(), "no chain on a software renderer");
    let gpu = chain_after(display(true), vec![params(P480, "yuv420p")], dir.path()).await;
    assert!(!gpu.unwrap_or_default().is_empty(), "the same picture with a GPU runs one");
}

#[tokio::test]
async fn a_picture_that_turns_zero_copy_drops_the_hooks_that_read_planes() {
    let dir = tempfile::tempdir().unwrap();
    // Software frames first, as a first-frame fallback gives, then the decoder's own.
    let events = vec![params(P720, "yuv420p"), params(P720, "mediacodec")];
    let settled = chain_after(display(true), events, dir.path()).await;
    assert_eq!(settled, Some(chosen(P720, false, true, 0, dir.path())));
    assert_eq!(settled, Some(Vec::new()), "nothing for a 720p picture on a 1080p display");
}

#[tokio::test]
async fn a_hook_the_renderer_disabled_steps_the_chain_down_once() {
    let dir = tempfile::tempdir().unwrap();
    // AniSD, as the emulator's GLES fails it: two of its hooks, the second said after the
    // chain had already stepped down to ArtCNN C4F16 for the first.
    let anisd =
        |pass: u8| PlaybackEvent::HookDisabled(format!("ArtCNN C4F32 (Conv2D-{pass}-ReLU)"));
    let events = vec![params(P480, "yuv420p"), anisd(1), anisd(2)];
    let settled = chain_after(display(true), events, dir.path()).await;
    assert_eq!(settled, Some(chosen(P480, true, true, 1, dir.path())));
    assert_ne!(settled, Some(chosen(P480, true, true, 0, dir.path())));
    assert_ne!(settled, Some(chosen(P480, true, true, 2, dir.path())), "stepped once");

    // A hook nothing here describes cannot be placed in a chain: it eases once, and no more.
    let unknown = || PlaybackEvent::HookDisabled("user shader".into());
    let events = vec![params(P480, "yuv420p"), unknown(), unknown()];
    let settled = chain_after(display(true), events, dir.path()).await;
    assert_eq!(settled, Some(chosen(P480, true, true, 1, dir.path())));
}

#[tokio::test]
async fn the_older_renderer_never_gets_artcnn_and_the_picture_claims_none() {
    // F91: Linux's render API draws with mpv's older renderer, where ArtCNN's networks fail and
    // mpv aborts the app. Natural runs chroma only there, and names no upscaler.
    let dir = tempfile::tempdir().unwrap();
    let older = PlaybackEvent::Display {
        width: 1920,
        height: 1080,
        compute: true,
        refresh_hz: None,
        edr_headroom: None,
        software: false,
        older_renderer: true,
    };
    let mut file = opening(&[]);
    *file.last_mut().expect("the opening ends on the display") = older;
    file.extend([params(P480, "yuv420p"), PlaybackEvent::Ended { complete: true }]);
    let rig = Rig::new(vec![file]);
    let settings = PlaySettings { shader_dir: Some(dir.path().to_owned()), ..settings() };
    rig.play(stream(StreamKind::Mp4), context("1", None), settings).await;

    let calls = rig.opener.calls();
    let names = |paths: &[String]| -> Vec<String> {
        paths.iter().filter_map(|p| p.rsplit(['/', '\\']).next().map(str::to_owned)).collect()
    };
    for call in &calls {
        if let Call::Shaders(paths) = call {
            assert!(!names(paths).iter().any(|n| n.contains("ArtCNN")), "{paths:?}");
        }
    }
    let settled = last_shaders(&calls).expect("a chain");
    assert_eq!(names(&settled), ["KrigBilateral.glsl"]);
    let media = calls.iter().rev().find_map(|c| match c {
        Call::Overlay(Overlay::Media(media)) => Some(media.clone()),
        _ => None,
    });
    assert_eq!(media.expect("the picture is described").upscaler, None);
}

#[tokio::test]
async fn a_shader_the_render_api_could_not_compile_leaves_the_chain_and_says_so() {
    // F78-linux: the render API (`vo=libmpv`, Linux) draws with mpv's older renderer, which
    // names no hook when the GL compiler refuses a shader. mpv 0.41's words, with AniSD broken
    // on purpose: the chain leaves AniSD for the light ArtCNN, and the player says so.
    let dir = tempfile::tempdir().unwrap();
    let mut file = opening(&[]);
    *file.last_mut().expect("the opening ends on the display") = display(true);
    file.extend([
        params(P480, "yuv420p"),
        PlaybackEvent::HookDisabled("fragment shader compile log (status=0):".into()),
        PlaybackEvent::Ended { complete: true },
    ]);
    let rig = Rig::new(vec![file]);
    let settings = PlaySettings { shader_dir: Some(dir.path().to_owned()), ..settings() };
    rig.play(stream(StreamKind::Mp4), context("1", None), settings).await;

    let calls = rig.opener.calls();
    let full = chosen(P480, true, true, 0, dir.path());
    assert!(full.iter().any(|p| p.ends_with("AniSD_ArtCNN_C4F32_i4.glsl")), "{full:?}");
    let settled = last_shaders(&calls).expect("a chain");
    assert_eq!(settled, chosen(P480, true, true, 1, dir.path()));
    assert!(!settled.iter().any(|p| p.ends_with("AniSD_ArtCNN_C4F32_i4.glsl")), "{settled:?}");
    let told: Vec<_> = calls
        .iter()
        .filter_map(|c| match c {
            Call::Overlay(Overlay::Toast { text, .. })
                if text.starts_with("Upscaling eased") =>
            {
                Some(text.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(!told[0].contains("AniSD"), "the toast names the chain that runs: {told:?}");
}

#[tokio::test]
async fn a_new_window_starts_on_the_chain_the_renderer_left_in_an_earlier_one() {
    // F78: AniSD fails on this GPU in the first window, which eases. The episode ends with no
    // Up next, so the window closes, and the next playback opens a new one: it starts on the
    // eased chain rather than compile AniSD again and stall the picture while it fails.
    let dir = tempfile::tempdir().unwrap();
    let file = |events: Vec<PlaybackEvent>| {
        let mut file = opening(&[]);
        *file.last_mut().expect("the opening ends on the display") = display(true);
        file.extend(events);
        file.push(PlaybackEvent::Ended { complete: true });
        file
    };
    let refused = PlaybackEvent::HookDisabled("ArtCNN C4F32 (Conv2D-1-ReLU)".into());
    let rig = Rig::new(vec![
        file(vec![params(P480, "yuv420p"), refused]),
        file(vec![params(P480, "yuv420p")]),
    ]);
    let settings = || PlaySettings { shader_dir: Some(dir.path().to_owned()), ..settings() };
    rig.play(stream(StreamKind::Mp4), context("1", None), settings()).await;
    rig.play(stream(StreamKind::Mp4), context("2", None), settings()).await;

    let calls = rig.opener.calls();
    let second = calls
        .iter()
        .enumerate()
        .filter(|(_, c)| matches!(c, Call::Open { .. }))
        .nth(1)
        .map(|(i, _)| i)
        .expect("the second playback opens a window of its own");
    let full = chosen(P480, true, true, 0, dir.path());
    let eased = chosen(P480, true, true, 1, dir.path());
    let chains: Vec<_> = calls[second..]
        .iter()
        .filter_map(|c| match c {
            Call::Shaders(paths) => Some(paths.clone()),
            _ => None,
        })
        .collect();
    assert!(!chains.contains(&full), "the refused chain is not tried again: {chains:?}");
    assert_eq!(chains.last(), Some(&eased), "the new window runs the eased chain");
}

#[tokio::test]
async fn a_network_refused_on_an_sd_file_leaves_an_hd_file_its_own() {
    // F78's review: AniSD refused on an SD file says nothing of C4F16, which HD runs. A step
    // count carried to the next window would have left the 720p file chroma only.
    let dir = tempfile::tempdir().unwrap();
    let file = |events: Vec<PlaybackEvent>| {
        let mut file = opening(&[]);
        *file.last_mut().expect("the opening ends on the display") = display(true);
        file.extend(events);
        file.push(PlaybackEvent::Ended { complete: true });
        file
    };
    let refused = PlaybackEvent::HookDisabled("ArtCNN C4F32 (Conv2D-1-ReLU)".into());
    let rig = Rig::new(vec![
        file(vec![params(P480, "yuv420p"), refused]),
        file(vec![params(P720, "yuv420p")]),
    ]);
    let settings = || PlaySettings { shader_dir: Some(dir.path().to_owned()), ..settings() };
    rig.play(stream(StreamKind::Mp4), context("1", None), settings()).await;
    rig.play(stream(StreamKind::Mp4), context("2", None), settings()).await;

    let hd = chosen(P720, true, true, 0, dir.path());
    assert!(hd.iter().any(|path| path.ends_with("ArtCNN_C4F16.glsl")), "{hd:?}");
    assert_eq!(last_shaders(&rig.opener.calls()), Some(hd), "the HD file keeps C4F16");
}

#[tokio::test]
async fn a_look_picked_again_tries_what_the_renderer_refused() {
    // The GPU or its driver may have changed since: picking the look clears what was refused.
    let dir = tempfile::tempdir().unwrap();
    let refused = PlaybackEvent::HookDisabled("ArtCNN C4F32 (Conv2D-1-ReLU)".into());
    let pick = PlaybackEvent::Script(ScriptEvent::Choose(kaeri_playback::Choice::Upscaling(
        Look::Natural.id().to_owned(),
    )));
    let events = vec![params(P480, "yuv420p"), refused, pick];
    let settled = chain_after(display(true), events, dir.path()).await;
    assert_eq!(settled, Some(chosen(P480, true, true, 0, dir.path())), "AniSD again");
}

/// The fixture's stream, served from `host`.
fn served_from(host: &str) -> Stream {
    Stream {
        url: format!("https://{host}/stardust-wayfarer/1.mp4?token=signed"),
        ..stream(StreamKind::Mp4)
    }
}

/// What the rig's store knows of `host`, as the fixture's provider streams from it.
fn server(rig: &Rig, host: &str) -> Option<ServerHealth> {
    let key = ServerKey::of("yamabiko", &format!("https://{host}")).unwrap();
    rig.store.server_health(&key, kaeri_store::now()).unwrap()
}

#[tokio::test]
async fn each_attempt_is_written_down_against_its_server() {
    // The first server's file ends in an error before a frame; the next one plays.
    let failing = vec![PlaybackEvent::Loaded, PlaybackEvent::Ended { complete: false }];
    let rig = Rig::new(vec![failing, file(&[], (1920, 1080))]);
    let streams = vec![served_from("cdn-a.example"), served_from("cdn-b.example")];
    let events = rig.play_all(streams, context("1", None), settings()).await;
    assert_eq!(ending(&events), Some(Ending::Complete { next: None }));

    let a = server(&rig, "cdn-a.example").expect("the server that failed has a record");
    assert_eq!((a.successes, a.failures, a.consecutive_failures), (0, 1, 1));
    assert_eq!(a.last_failure, Some(ServerFailure::Load));
    let b = server(&rig, "cdn-b.example").expect("the server that played has a record");
    assert_eq!((b.successes, b.failures, b.consecutive_failures), (1, 0, 0));
    assert!(b.first_frame.is_some(), "with how long its first frame took");
}

#[tokio::test]
async fn a_stall_the_viewer_switched_away_from_counts_against_its_server() {
    // It played, then held waiting for data until the viewer took the stall prompt's offer.
    let stalling = vec![
        PlaybackEvent::Loaded,
        PlaybackEvent::Progress { position: 0.0, duration: Some(RUNTIME) },
        PlaybackEvent::Progress { position: 1.0, duration: Some(RUNTIME) },
        PlaybackEvent::Buffering(true),
        PlaybackEvent::Script(ScriptEvent::StallSwitch),
    ];
    let rig = Rig::new(vec![stalling, file(&[], (1920, 1080))]);
    let streams = vec![served_from("cdn-a.example"), served_from("cdn-b.example")];
    rig.play_all(streams, context("1", None), settings()).await;

    let a = server(&rig, "cdn-a.example").unwrap();
    assert_eq!((a.successes, a.failures, a.consecutive_failures), (1, 1, 1));
    assert_eq!(a.last_failure, Some(ServerFailure::Stalled));
    assert_eq!(server(&rig, "cdn-b.example").unwrap().successes, 1);
}

#[tokio::test]
async fn the_sources_menu_says_which_server_has_been_failing() {
    let rig = Rig::new(vec![file(&[], (1920, 1080))]);
    let failing = ServerKey::of("yamabiko", "https://cdn-a.example").unwrap();
    for _ in 0..2 {
        rig.store
            .record_server_failure(&failing, ServerFailure::Http(502), kaeri_store::now())
            .unwrap();
    }
    // As resolution hands them over: the server that has been failing last.
    let streams = vec![served_from("cdn-b.example"), served_from("cdn-a.example")];
    rig.play_all(streams, context("1", None), settings()).await;

    let menus = rig.opener.calls().into_iter().find_map(|call| match call {
        Call::Overlay(Overlay::Menus(menus)) => Some(menus),
        _ => None,
    });
    let notes: Vec<Option<String>> =
        menus.expect("the menus").sources.into_iter().map(|s| s.health).collect();
    assert_eq!(notes, [None, Some("failed the last 2 times · just now".into())]);
}

/// A playback at a watch party, as the party sees it: its seat taken, what the room asks of
/// the player done, and what the player does reported. The file ends after `last` seconds,
/// played to its end when `complete`.
async fn at_a_party(
    complete: bool,
    last: f64,
) -> (Rig, Vec<Event>, Vec<crate::playback::seat::SeatReport>) {
    use crate::playback::seat::{PartyHub, SeatCue, SeatMessage};

    let hub = PartyHub::default();
    let mut party = hub.open();
    let rig = Rig::new(vec![opening(&[])]);
    let settings = PlaySettings { party: hub.clone(), ..settings() };
    let driving = async {
        let Some(SeatMessage::Seated(cues)) = party.recv().await else { panic!("no seat") };
        for cue in [
            SeatCue::Pause(true),
            SeatCue::Seek { to: 42.0, cue: None },
            SeatCue::Notice("Mika paused".into()),
        ] {
            cues.send(cue).unwrap();
        }
        let asked = |calls: &[Call]| {
            calls.contains(&Call::Set { property: "pause", value: json!(true) })
                && calls.contains(&Call::Seek { seconds: 42.0, absolute: true })
                && calls.iter().any(|c| matches!(c, Call::Overlay(Overlay::Toast { text, from_room: true, .. }) if text == "Mika paused"))
        };
        for _ in 0..200 {
            if asked(&rig.opener.calls()) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(asked(&rig.opener.calls()), "{:#?}", rig.opener.calls());
        let window = rig.opener.window().expect("a window is open");
        // A few seconds in, the viewer pauses and plays on; the party hears both.
        for second in 0..=last as u32 {
            let position = f64::from(second);
            window.send(PlaybackEvent::Progress { position, duration: Some(RUNTIME) }).unwrap();
            if second == 3 {
                window.send(PlaybackEvent::Paused(true)).unwrap();
                window.send(PlaybackEvent::Paused(false)).unwrap();
            }
        }
        window.send(PlaybackEvent::Ended { complete }).unwrap();
        let mut reports = Vec::new();
        while let Some(message) = party.recv().await {
            if let SeatMessage::Report(report) = message {
                let ended = matches!(report, crate::playback::seat::SeatReport::Ended { .. });
                reports.push(report);
                if ended {
                    break;
                }
            }
        }
        reports
    };
    let (events, reports) = tokio::join!(
        rig.play(stream(StreamKind::Mp4), context("1", Some("2")), settings),
        driving
    );
    (rig, events, reports)
}

#[tokio::test]
async fn a_party_steers_the_player_and_hears_what_it_does() {
    use crate::playback::seat::SeatReport;

    let (rig, events, reports) = at_a_party(true, RUNTIME - 1.0).await;
    let id = AnilistId::new(900_001);
    assert!(
        matches!(reports.first(), Some(SeatReport::Playing { id: played, episode, name, .. })
            if *played == id && episode == "1" && name == "Stardust Wayfarer"),
        "{reports:?}"
    );
    assert!(reports.iter().any(|r| matches!(r, SeatReport::Sample { paused: true, .. })));
    assert!(reports.iter().any(|r| matches!(r, SeatReport::Sample { paused: false, .. })));
    // Played to its end, it stays in the party and is marked watched; with the party there is
    // no rolling on to the next episode.
    assert_eq!(reports.last(), Some(&SeatReport::Ended { leave: false, finished: true }));
    assert_eq!(rig.store.completed_episodes(id).unwrap(), ["1"]);
    assert!(
        !events.iter().any(|e| matches!(e, Event::PlaybackEnded { rolling_on: true, .. })),
        "{events:?}"
    );
}

/// F56: a playback started in a room was told its own Up next card ("auto, from near the end")
/// before the file took its seat. A player still at the last episode's end counted it down at
/// once, and its Play next moved the room on a whole episode. In a room, never the card.
#[tokio::test]
async fn a_playback_in_a_room_is_never_offered_its_own_up_next() {
    let (rig, _, _) = at_a_party(true, RUNTIME - 1.0).await;
    let calls = rig.opener.calls();
    assert!(
        !calls.iter().any(|c| matches!(c, Call::Overlay(Overlay::Next { card: Some(_), .. }))),
        "{calls:#?}"
    );
}

/// F75: a room episode keeps your place as a solo watch does. Left at 40%, Continue resumes
/// where the room was when you left, not marked watched. The room's paused seek before play
/// (to 42 s) writes nothing of its own: a file that never played says nothing.
#[tokio::test]
async fn a_room_episode_left_at_forty_percent_resumes_there() {
    let (rig, _, reports) = at_a_party(false, 0.4 * RUNTIME).await;
    assert!(
        matches!(reports.last(), Some(crate::playback::seat::SeatReport::Ended { .. })),
        "{reports:?}"
    );
    let id = AnilistId::new(900_001);
    assert_eq!(rig.store.resume_position(id, "1").unwrap(), Some(0.4 * RUNTIME));
    assert!(rig.store.completed_episodes(id).unwrap().is_empty());
}

/// F75: in a room, 85% marks the episode watched, as solo, though the file is left before its
/// end.
#[tokio::test]
async fn a_room_episode_watched_to_eighty_five_percent_is_marked_watched() {
    let (rig, _, _) = at_a_party(false, (0.86 * RUNTIME).ceil()).await;
    let id = AnilistId::new(900_001);
    assert_eq!(rig.store.completed_episodes(id).unwrap(), ["1"]);
}

/// Until `calls` holds a call `matches` accepts, for a test that reports more once the session
/// has done something.
async fn until_called(rig: &Rig, matches: impl Fn(&Call) -> bool) {
    for _ in 0..500 {
        if rig.opener.calls().iter().any(&matches) {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("never called: {:#?}", rig.opener.calls());
}

/// Waits for the marking bar to reach `step`.
async fn until_skip_step(rig: &Rig, step: kaeri_model::playback::SkipMarkStep) {
    until_called(
        rig,
        |call| matches!(call, Call::Overlay(Overlay::SkipMark(Some(bar))) if bar.step == step),
    )
    .await;
}

fn seeks(calls: &[Call]) -> Vec<(f64, bool)> {
    calls
        .iter()
        .filter_map(|call| match call {
            Call::Seek { seconds, absolute } => Some((*seconds, *absolute)),
            _ => None,
        })
        .collect()
}

/// A held arrow key sends seeks while the next episode is still being found and while its file
/// opens. They were aimed at what was on screen then, the episode before or the starting
/// card, and reach this playback's controls only because they are the newest: once its file
/// opened they all landed on it at once and ran it to its end, and the next, and the next.
#[tokio::test]
async fn seeks_sent_before_the_file_loads_are_let_go() {
    let rig = Rig::new(vec![Vec::new()]);
    let (controls, commands) = mpsc::unbounded_channel::<PlayerCommand>();
    for command in
        [PlayerCommand::Seek(5.0), PlayerCommand::Seek(5.0), PlayerCommand::SeekTo(80.0)]
    {
        controls.send(command).unwrap();
    }
    // Read after the seeks, so once it is applied they have been read too.
    controls.send(PlayerCommand::Volume(2.0)).unwrap();
    let driving = async {
        until_called(&rig, |call| matches!(call, Call::Add { property: "volume", .. })).await;
        let window = rig.opener.window().expect("a window is open");
        for event in file(&[], (1920, 1080)) {
            let _ = window.send(event);
        }
    };
    let (events, ()) = tokio::join!(
        rig.play_steered(
            vec![stream(StreamKind::Mp4)],
            context("1", None),
            settings(),
            commands
        ),
        driving
    );
    assert_eq!(seeks(&rig.opener.calls()), [], "{:#?}", rig.opener.calls());
    assert_eq!(ending(&events), Some(Ending::Complete { next: None }));
    drop(controls);
}

/// Forward past the end stops short of it, and the episode ends on its own from there, rather
/// than mpv ending the file at once and the seeks after it landing on the next one.
#[tokio::test]
async fn a_seek_forward_past_the_end_stops_short_of_it() {
    let rig = Rig::new(vec![opening(&[])]);
    let (controls, commands) = mpsc::unbounded_channel::<PlayerCommand>();
    let driving = async {
        until_called(&rig, |call| matches!(call, Call::Load { .. })).await;
        let window = rig.opener.window().expect("a window is open");
        window
            .send(PlaybackEvent::Progress { position: 100.0, duration: Some(RUNTIME) })
            .unwrap();
        until_called(&rig, |call| *call == Call::Overlay(Overlay::Playing)).await;
        // Inside the file, as it is.
        controls.send(PlayerCommand::Seek(5.0)).unwrap();
        until_called(&rig, |call| matches!(call, Call::Seek { .. })).await;
        window
            .send(PlaybackEvent::Progress { position: 118.5, duration: Some(RUNTIME) })
            .unwrap();
        controls.send(PlayerCommand::Volume(1.0)).unwrap();
        until_called(&rig, |call| matches!(call, Call::Add { property: "volume", .. })).await;
        // Past it, from 118.5 s of 120: as far as the end allows, however often.
        controls.send(PlayerCommand::Seek(5.0)).unwrap();
        controls.send(PlayerCommand::Seek(5.0)).unwrap();
        controls.send(PlayerCommand::Volume(1.0)).unwrap();
        for _ in 0..500 {
            let added = rig
                .opener
                .calls()
                .iter()
                .filter(|call| matches!(call, Call::Add { property: "volume", .. }))
                .count();
            if added == 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        window.send(PlaybackEvent::Ended { complete: true }).unwrap();
    };
    tokio::join!(
        rig.play_steered(
            vec![stream(StreamKind::Mp4)],
            context("1", None),
            settings(),
            commands
        ),
        driving
    );
    let seeks = seeks(&rig.opener.calls());
    assert_eq!(seeks[0], (5.0, false), "{seeks:?}");
    assert!(
        seeks[1..].iter().all(|&(to, absolute)| absolute && to == RUNTIME - 1.0),
        "past the end: {seeks:?}"
    );
    assert_eq!(seeks.len(), 3, "{seeks:?}");
}

/// What the marking bar said, in order.
fn bars(calls: &[Call]) -> Vec<Option<kaeri_model::playback::SkipMarkView>> {
    calls
        .iter()
        .filter_map(|call| match call {
            Call::Overlay(Overlay::SkipMark(view)) => Some(view.clone()),
            _ => None,
        })
        .collect()
}

fn notices(calls: &[Call]) -> Vec<kaeri_model::playback::SkipNotice> {
    calls
        .iter()
        .filter_map(|call| match call {
            Call::Overlay(Overlay::SkipNotice(notice)) => Some(*notice),
            _ => None,
        })
        .collect()
}

/// Two presses and Save: the mark is kept, used at once and drawn on the seek bar as yours.
#[tokio::test]
async fn an_opening_marked_in_the_player_is_kept_and_used_at_once() {
    use kaeri_model::playback::{SkipKind as Kind, SkipMarkStep, SkipNotice};
    let rig = Rig::new(vec![opening(&[])]);
    let (controls, commands) = mpsc::unbounded_channel::<PlayerCommand>();
    let driving = async {
        until_called(&rig, |call| matches!(call, Call::Load { .. })).await;
        let window = rig.opener.window().expect("a window is open");
        let at = |position| PlaybackEvent::Progress { position, duration: Some(RUNTIME) };
        window.send(at(10.0)).unwrap();
        until_called(&rig, |call| *call == Call::Overlay(Overlay::Playing)).await;
        controls.send(PlayerCommand::BeginSkipMark { kind: None }).unwrap();
        until_called(&rig, |call| matches!(call, Call::Overlay(Overlay::SkipMark(Some(_)))))
            .await;
        controls.send(PlayerCommand::MarkSkipEdge).unwrap();
        // The two channels are read in either order, so the playhead moves once the start is held.
        until_skip_step(&rig, kaeri_model::playback::SkipMarkStep::End).await;
        window.send(at(70.0)).unwrap();
        window.send(PlaybackEvent::Cached(vec![(0.0, 80.0)])).unwrap();
        until_called(&rig, |call| matches!(call, Call::Overlay(Overlay::Buffered(_)))).await;
        controls.send(PlayerCommand::MarkSkipEdge).unwrap();
        controls
            .send(PlayerCommand::NudgeSkipEdge { edge: SkipEdge::End, by_ms: 1000 })
            .unwrap();
        controls.send(PlayerCommand::SaveSkipMark).unwrap();
        until_called(&rig, |call| matches!(call, Call::Overlay(Overlay::SkipNotice(_)))).await;
        window.send(PlaybackEvent::Ended { complete: true }).unwrap();
    };
    tokio::join!(
        rig.play_steered(
            vec![stream(StreamKind::Mp4)],
            context("1", None),
            settings(),
            commands
        ),
        driving
    );
    let calls = rig.opener.calls();
    let bars = bars(&calls);
    let steps: Vec<_> = bars.iter().map(|bar| bar.as_ref().map(|bar| bar.step)).collect();
    assert_eq!(
        steps,
        [
            Some(SkipMarkStep::Start),
            Some(SkipMarkStep::End),
            Some(SkipMarkStep::Review),
            Some(SkipMarkStep::Review),
            None
        ],
        "{bars:#?}"
    );
    let review = bars[3].as_ref().unwrap();
    assert_eq!(
        (review.kind, review.start, review.end),
        (Kind::Opening, Some(10.0), Some(71.0))
    );
    assert!(review.can_save);
    assert_eq!(review.notes, [kaeri_model::playback::SkipMarkNote::NoEntry], "no MAL id");
    assert_eq!(notices(&calls), [SkipNotice::Saved { kind: Kind::Opening }]);

    let kept = rig.store.skip_marks(AnilistId::new(900_001), "1").unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(
        (kept[0].kind.as_str(), kept[0].start_ms, kept[0].end_ms),
        ("op", 10_000, 71_000)
    );
    assert_eq!(kept[0].length_ms, 120_000);
    let marks: Vec<_> = calls
        .iter()
        .filter_map(|call| match call {
            Call::Overlay(Overlay::Timeline(marks)) => Some(marks.clone()),
            _ => None,
        })
        .collect();
    let last = marks.last().unwrap();
    assert_eq!(last.len(), 1, "{last:#?}");
    assert_eq!(last[0].origin, kaeri_playback::SkipOrigin::Yours);
}

/// Esc steps back one step at a time, then closes the bar; nothing is kept.
#[tokio::test]
async fn cancel_steps_back_then_closes() {
    let rig = Rig::new(vec![opening(&[])]);
    let (controls, commands) = mpsc::unbounded_channel::<PlayerCommand>();
    let driving = async {
        until_called(&rig, |call| matches!(call, Call::Load { .. })).await;
        let window = rig.opener.window().expect("a window is open");
        window
            .send(PlaybackEvent::Progress { position: 100.0, duration: Some(RUNTIME) })
            .unwrap();
        until_called(&rig, |call| *call == Call::Overlay(Overlay::Playing)).await;
        for command in [
            PlayerCommand::BeginSkipMark { kind: None },
            PlayerCommand::MarkSkipEdge,
            PlayerCommand::CancelSkipMark,
            PlayerCommand::CancelSkipMark,
            PlayerCommand::Volume(1.0),
        ] {
            controls.send(command).unwrap();
        }
        until_called(&rig, |call| matches!(call, Call::Add { property: "volume", .. })).await;
        window.send(PlaybackEvent::Ended { complete: true }).unwrap();
    };
    tokio::join!(
        rig.play_steered(
            vec![stream(StreamKind::Mp4)],
            context("1", None),
            settings(),
            commands
        ),
        driving
    );
    let bars = bars(&rig.opener.calls());
    use kaeri_model::playback::{SkipKind as Kind, SkipMarkStep as Step};
    assert_eq!(bars[0].as_ref().map(|bar| bar.kind), Some(Kind::Ending), "the last third");
    let steps: Vec<_> = bars.iter().map(|bar| bar.as_ref().map(|bar| bar.step)).collect();
    assert_eq!(steps, [Some(Step::Start), Some(Step::End), Some(Step::Start), None]);
    assert!(rig.store.skip_marks(AnilistId::new(900_001), "1").unwrap().is_empty());
}

/// A skip by hand of about an opening's length near the start, with no opening known, asks
/// once whether that was it; Don't ask again turns the prompt off in Settings.
#[tokio::test]
async fn a_skip_by_hand_asks_whether_it_was_the_opening() {
    use kaeri_model::playback::SkipPrompt;
    let rig = Rig::new(vec![opening(&[])]);
    let (controls, commands) = mpsc::unbounded_channel::<PlayerCommand>();
    let driving = async {
        until_called(&rig, |call| matches!(call, Call::Load { .. })).await;
        let window = rig.opener.window().expect("a window is open");
        let at = |position| PlaybackEvent::Progress { position, duration: Some(1440.0) };
        window.send(at(20.0)).unwrap();
        until_called(&rig, |call| *call == Call::Overlay(Overlay::Playing)).await;
        controls.send(PlayerCommand::SeekTo(110.0)).unwrap();
        until_called(&rig, |call| matches!(call, Call::Seek { .. })).await;
        // The jump settles before it is asked about.
        tokio::time::sleep(std::time::Duration::from_millis(2_100)).await;
        window.send(at(111.0)).unwrap();
        until_called(&rig, |call| matches!(call, Call::Overlay(Overlay::SkipPrompt(Some(_)))))
            .await;
        controls.send(PlayerCommand::NeverAskWasOpening).unwrap();
        until_called(&rig, |call| matches!(call, Call::Overlay(Overlay::SkipPrompt(None))))
            .await;
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
    };
    let settings = PlaySettings { ask_was_opening: true, ..settings() };
    let (events, ()) = tokio::join!(
        rig.play_steered(vec![stream(StreamKind::Mp4)], context("1", None), settings, commands),
        driving
    );
    let prompts: Vec<_> = rig
        .opener
        .calls()
        .iter()
        .filter_map(|call| match call {
            Call::Overlay(Overlay::SkipPrompt(prompt)) => Some(*prompt),
            _ => None,
        })
        .collect();
    assert_eq!(prompts, [Some(SkipPrompt::WasOpening { start: 20.0, end: 110.0 }), None]);
    assert!(
        events.iter().any(|event| matches!(event, Event::PlayerAskWasOpening(false))),
        "{events:#?}"
    );
}

/// The first Save asks whether to share; Share sends that mark, and the answer is kept in
/// Settings. Nothing reaches AniSkip here: the rig's client resolves no names.
#[tokio::test]
async fn the_first_save_asks_to_share_and_share_queues_the_mark() {
    use kaeri_model::playback::SkipPrompt;
    use kaeri_playback::aniskip::{Request, Submission};
    let rig = Rig::new(vec![opening(&[])]);
    let (controls, commands) = mpsc::unbounded_channel::<PlayerCommand>();
    let driving = async {
        until_called(&rig, |call| matches!(call, Call::Load { .. })).await;
        let window = rig.opener.window().expect("a window is open");
        let at = |position| PlaybackEvent::Progress { position, duration: Some(1440.0) };
        window.send(at(30.0)).unwrap();
        until_called(&rig, |call| *call == Call::Overlay(Overlay::Playing)).await;
        controls.send(PlayerCommand::BeginSkipMark { kind: None }).unwrap();
        until_called(&rig, |call| matches!(call, Call::Overlay(Overlay::SkipMark(Some(_)))))
            .await;
        controls.send(PlayerCommand::MarkSkipEdge).unwrap();
        // The two channels are read in either order, so the playhead moves once the start is held.
        until_skip_step(&rig, kaeri_model::playback::SkipMarkStep::End).await;
        window.send(at(120.0)).unwrap();
        window.send(PlaybackEvent::Cached(vec![(0.0, 130.0)])).unwrap();
        until_called(&rig, |call| matches!(call, Call::Overlay(Overlay::Buffered(_)))).await;
        controls.send(PlayerCommand::MarkSkipEdge).unwrap();
        controls.send(PlayerCommand::SaveSkipMark).unwrap();
        until_called(&rig, |call| {
            matches!(call, Call::Overlay(Overlay::SkipPrompt(Some(SkipPrompt::Share))))
        })
        .await;
        controls.send(PlayerCommand::AnswerShareSkipTimes { share: true }).unwrap();
        until_called(&rig, |call| matches!(call, Call::Overlay(Overlay::SkipPrompt(None))))
            .await;
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
    };
    let context = PlaybackContext { mal_id: Some(4_242), ..context("3", None) };
    let settings = PlaySettings { share_skip_times: None, ..settings() };
    let (events, ()) = tokio::join!(
        rig.play_steered(vec![stream(StreamKind::Mp4)], context, settings, commands),
        driving
    );
    assert!(
        events.iter().any(|event| matches!(event, Event::PlayerShareSkipTimes(true))),
        "{events:#?}"
    );
    let calls = rig.opener.calls();
    let bars = bars(&calls);
    let review = bars.iter().rev().find_map(Option::as_ref).expect("a review");
    assert!(review.notes.is_empty(), "not shared until asked: {review:#?}");

    let queued = rig.store.due_aniskip(i64::MAX, 10).unwrap();
    assert_eq!(queued.len(), 1, "{queued:#?}");
    assert_eq!(
        queued[0].mark,
        Some((AnilistId::new(900_001), "3".to_owned(), "op".to_owned()))
    );
    let request: Request = serde_json::from_str(&queued[0].request).unwrap();
    let marked = Submission::new(4_242, 3, SkipKind::Opening, (30.0, 120.0), 1_440.0);
    assert_eq!(request, Request::Submit(marked));
}

/// With sharing turned off, a save is kept on the device: nothing is queued and nothing asked.
#[tokio::test]
async fn with_sharing_off_a_save_sends_nothing() {
    let rig = Rig::new(vec![opening(&[])]);
    let (controls, commands) = mpsc::unbounded_channel::<PlayerCommand>();
    let driving = async {
        until_called(&rig, |call| matches!(call, Call::Load { .. })).await;
        let window = rig.opener.window().expect("a window is open");
        let at = |position| PlaybackEvent::Progress { position, duration: Some(1440.0) };
        window.send(at(30.0)).unwrap();
        until_called(&rig, |call| *call == Call::Overlay(Overlay::Playing)).await;
        controls.send(PlayerCommand::BeginSkipMark { kind: None }).unwrap();
        until_called(&rig, |call| matches!(call, Call::Overlay(Overlay::SkipMark(Some(_)))))
            .await;
        controls.send(PlayerCommand::MarkSkipEdge).unwrap();
        // The two channels are read in either order, so the playhead moves once the start is held.
        until_skip_step(&rig, kaeri_model::playback::SkipMarkStep::End).await;
        window.send(at(120.0)).unwrap();
        window.send(PlaybackEvent::Cached(vec![(0.0, 130.0)])).unwrap();
        until_called(&rig, |call| matches!(call, Call::Overlay(Overlay::Buffered(_)))).await;
        controls.send(PlayerCommand::MarkSkipEdge).unwrap();
        controls.send(PlayerCommand::SaveSkipMark).unwrap();
        until_called(&rig, |call| matches!(call, Call::Overlay(Overlay::SkipNotice(_)))).await;
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
    };
    let context = PlaybackContext { mal_id: Some(4_242), ..context("3", None) };
    tokio::join!(
        rig.play_steered(vec![stream(StreamKind::Mp4)], context, settings(), commands),
        driving
    );
    let prompts = rig
        .opener
        .calls()
        .iter()
        .filter(|call| matches!(call, Call::Overlay(Overlay::SkipPrompt(Some(_)))))
        .count();
    assert_eq!(prompts, 0, "asked already");
    assert!(rig.store.due_aniskip(i64::MAX, 10).unwrap().is_empty());
    assert_eq!(rig.store.skip_marks(AnilistId::new(900_001), "3").unwrap().len(), 1);
}

/// The generated opening two episodes share, from `kaeri_playback::detect::fixtures`.
const SHARED_OPENING: u64 = 7;
const LENGTH: f64 = 1_440.0;

/// A rig whose store holds episode 1's head: its opening runs from 10 s to 100 s.
fn found_rig() -> Rig {
    use kaeri_playback::detect::{Capture, Part, fixtures};
    let rig = Rig::new(vec![opening(&[])]);
    let one = fixtures::episode(&[(11, 10.0), (SHARED_OPENING, 90.0), (12, 260.0)]);
    let mut capture = Capture::new();
    for (k, chunk) in one.chunks(4096).enumerate() {
        capture.samples(k as f64 * 4096.0 / f64::from(kaeri_playback::detect::RATE), chunk);
    }
    capture.brk();
    let print = capture.print(Part::Head).expect("a head");
    rig.store
        .put_skip_print(&kaeri_store::SkipPrint {
            anilist_id: AnilistId::new(900_001),
            episode: "1".into(),
            part: "head".into(),
            length_ms: 1_440_000,
            start_ms: (print.start * 1000.0).round() as i64,
            items: print.to_bytes(),
            taken_at: kaeri_store::now(),
        })
        .unwrap();
    rig
}

/// Hands episode 2's head to the tap the load turned on, as the player would: its opening runs
/// from 30 s to 120 s. Waits until the seek bar shows what was found.
async fn hear_episode_two(rig: &Rig) {
    let tag = rig
        .opener
        .calls()
        .iter()
        .find_map(|call| match call {
            Call::Load { options, .. } => options
                .iter()
                .find(|(name, _)| name == "demuxer-audio-tap-tag")
                .map(|(_, tag)| tag.parse::<i64>().unwrap()),
            _ => None,
        })
        .expect("the load turns the tap on");
    let two = kaeri_playback::detect::fixtures::episode(&[
        (21, 30.0),
        (SHARED_OPENING, 90.0),
        (22, 240.0),
    ]);
    let rate = f64::from(kaeri_playback::detect::RATE);
    // In chunks of five seconds, well inside what the tap's queue holds.
    let chunk = (5.0 * rate) as usize;
    for (k, samples) in two.chunks(chunk).enumerate() {
        let pts = (k * chunk) as f64 / rate;
        kaeri_audio_tap::deliver(
            tag,
            kaeri_audio_tap::Tap::Samples { pts, samples: samples.to_vec() },
        );
    }
    kaeri_audio_tap::deliver(tag, kaeri_audio_tap::Tap::Break);
    let window = rig.opener.window().expect("a window is open");
    for _ in 0..600 {
        // Any event lets the session say what changed on the seek bar.
        window.send(PlaybackEvent::Progress { position: 1.0, duration: Some(LENGTH) }).unwrap();
        let found = rig.opener.calls().iter().any(|call| {
            matches!(call, Call::Overlay(Overlay::Timeline(marks))
                if marks.iter().any(|m| m.origin == kaeri_playback::SkipOrigin::Found))
        });
        if found {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("nothing found: {:#?}", rig.opener.calls().last());
}

fn found_settings() -> PlaySettings {
    PlaySettings {
        find_skip_times: true,
        auto_skip: true,
        ask_was_opening: true,
        share_skip_times: Some(true),
        ..settings()
    }
}

fn prompts(calls: &[Call]) -> Vec<Option<kaeri_model::playback::SkipPrompt>> {
    calls
        .iter()
        .filter_map(|call| match call {
            Call::Overlay(Overlay::SkipPrompt(prompt)) => Some(*prompt),
            _ => None,
        })
        .collect()
}

/// An opening found from the audio is offered, not skipped by itself, until it is trusted.
/// Skipping it asks about it 3 s later, once per show; Yes keeps it as the viewer's own, shares
/// that one episode and trusts the show's found openings from then on.
#[tokio::test]
async fn a_found_opening_is_offered_then_asked_about_and_yes_shares_it() {
    use kaeri_model::playback::{SkipKind as Kind, SkipPrompt};
    use kaeri_playback::aniskip::Request;
    let rig = found_rig();
    let (controls, commands) = mpsc::unbounded_channel::<PlayerCommand>();
    let driving = async {
        until_called(&rig, |call| matches!(call, Call::Load { .. })).await;
        let window = rig.opener.window().expect("a window is open");
        let at = |position| PlaybackEvent::Progress { position, duration: Some(LENGTH) };
        window.send(at(1.0)).unwrap();
        until_called(&rig, |call| *call == Call::Overlay(Overlay::Playing)).await;
        hear_episode_two(&rig).await;
        window.send(at(40.0)).unwrap();
        until_called(&rig, |call| matches!(call, Call::Overlay(Overlay::SkipOffer { .. })))
            .await;
        controls.send(PlayerCommand::TakeSkip).unwrap();
        until_called(&rig, |call| matches!(call, Call::Seek { .. })).await;
        let (to, _) = *seeks(&rig.opener.calls()).last().unwrap();
        window.send(at(to + 1.0)).unwrap();
        window.send(at(to + 3.5)).unwrap();
        until_called(&rig, |call| matches!(call, Call::Overlay(Overlay::SkipPrompt(Some(_)))))
            .await;
        controls.send(PlayerCommand::ConfirmFoundSkip { kind: Kind::Opening }).unwrap();
        until_called(&rig, |call| {
            matches!(
                call,
                Call::Overlay(Overlay::SkipPrompt(Some(SkipPrompt::FoundSaved { .. })))
            )
        })
        .await;
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
    };
    let context = PlaybackContext { mal_id: Some(4_242), ..context("2", None) };
    tokio::join!(
        rig.play_steered(vec![stream(StreamKind::Mp4)], context, found_settings(), commands),
        driving
    );
    let calls = rig.opener.calls();
    assert!(
        calls.iter().any(|call| matches!(call,
            Call::Set { property: "demuxer-audio-tap-windows", value }
                if value.as_str() == Some("0-360,1200-1440"))),
        "the tail is tapped once the length is known"
    );
    assert!(
        !calls.iter().any(|call| matches!(call, Call::Overlay(Overlay::Skipped { .. }))),
        "not skipped by itself before it is trusted"
    );
    assert_eq!(
        prompts(&calls),
        [
            Some(SkipPrompt::FoundEdges { kind: Kind::Opening, episode: 2 }),
            Some(SkipPrompt::FoundSaved { kind: Kind::Opening, episode: 2 }),
        ]
    );

    let show = AnilistId::new(900_001);
    let found = rig.store.found_skips(show, "2").unwrap();
    assert_eq!(found.len(), 1, "{found:#?}");
    let (start, end) = (found[0].start_ms as f64 / 1000.0, found[0].end_ms as f64 / 1000.0);
    assert!((start - 31.0).abs() <= 1.5 && (end - 119.0).abs() <= 1.5, "{start}-{end}");
    assert_eq!(found[0].state, kaeri_store::skip_found::state::SHARED);
    assert!(rig.store.found_skip_show(show, "op").unwrap().trusted());
    let kept = rig.store.skip_marks(show, "2").unwrap();
    assert_eq!((kept.len(), kept[0].start_ms), (1, found[0].start_ms));

    let queued = rig.store.due_aniskip(i64::MAX, 10).unwrap();
    assert_eq!(queued.len(), 1, "one episode shared: {queued:#?}");
    let Request::Submit(submission) = serde_json::from_str(&queued[0].request).unwrap() else {
        panic!("a submission");
    };
    assert_eq!(submission.episode, 2);
}

/// The order a real session had: a found opening, Up Next known from the start, Skip pressed,
/// the source holding the stream while the player waits at the landing, a pause and play again.
/// The card is asked once play has gone on past the landing, and nothing takes it back.
#[tokio::test]
async fn the_found_card_is_asked_after_a_held_stream_and_stays_up() {
    use kaeri_model::playback::{SkipKind as Kind, SkipPrompt};
    let rig = found_rig();
    let (controls, commands) = mpsc::unbounded_channel::<PlayerCommand>();
    let driving = async {
        until_called(&rig, |call| matches!(call, Call::Load { .. })).await;
        let window = rig.opener.window().expect("a window is open");
        let at = |position| PlaybackEvent::Progress { position, duration: Some(LENGTH) };
        window.send(at(1.0)).unwrap();
        until_called(&rig, |call| *call == Call::Overlay(Overlay::Playing)).await;
        hear_episode_two(&rig).await;
        window.send(at(40.0)).unwrap();
        until_called(&rig, |call| matches!(call, Call::Overlay(Overlay::SkipOffer { .. })))
            .await;
        controls.send(PlayerCommand::TakeSkip).unwrap();
        until_called(&rig, |call| matches!(call, Call::Seek { .. })).await;
        let (to, _) = *seeks(&rig.opener.calls()).last().unwrap();
        // The source holds: the player waits at the landing, then is paused and played again.
        window.send(PlaybackEvent::Seeking(true)).unwrap();
        window.send(PlaybackEvent::Buffering(true)).unwrap();
        window.send(at(to)).unwrap();
        window.send(PlaybackEvent::Paused(true)).unwrap();
        window.send(at(to + 4.0)).unwrap();
        window.send(PlaybackEvent::Paused(false)).unwrap();
        window.send(PlaybackEvent::Seeking(false)).unwrap();
        window.send(PlaybackEvent::Buffering(false)).unwrap();
        window.send(at(to + 1.0)).unwrap();
        window.send(at(to + 3.5)).unwrap();
        until_called(&rig, |call| matches!(call, Call::Overlay(Overlay::SkipPrompt(Some(_)))))
            .await;
        for second in 5..20 {
            window.send(at(to + f64::from(second))).unwrap();
        }
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
    };
    let context = PlaybackContext { mal_id: Some(4_242), ..context("2", Some("3")) };
    tokio::join!(
        rig.play_steered(vec![stream(StreamKind::Mp4)], context, found_settings(), commands),
        driving
    );
    let calls = rig.opener.calls();
    assert!(
        calls
            .iter()
            .any(|call| matches!(call, Call::Overlay(Overlay::Next { card: Some(_), .. }))),
        "Up Next is said: {calls:#?}"
    );
    assert_eq!(
        prompts(&calls),
        [Some(SkipPrompt::FoundEdges { kind: Kind::Opening, episode: 2 })]
    );
    let show = rig.store.found_skip_show(AnilistId::new(900_001), "op").unwrap();
    assert_eq!((show.skips, show.asked, show.confirmed), (1, true, false));
}

/// Don't ask again on the found times' card says so on the card and turns asking off.
#[tokio::test]
async fn never_on_the_found_card_says_so_and_turns_asking_off() {
    use kaeri_model::playback::{SkipKind as Kind, SkipPrompt};
    let rig = found_rig();
    let (controls, commands) = mpsc::unbounded_channel::<PlayerCommand>();
    let driving = async {
        until_called(&rig, |call| matches!(call, Call::Load { .. })).await;
        let window = rig.opener.window().expect("a window is open");
        let at = |position| PlaybackEvent::Progress { position, duration: Some(LENGTH) };
        window.send(at(1.0)).unwrap();
        until_called(&rig, |call| *call == Call::Overlay(Overlay::Playing)).await;
        hear_episode_two(&rig).await;
        window.send(at(40.0)).unwrap();
        until_called(&rig, |call| matches!(call, Call::Overlay(Overlay::SkipOffer { .. })))
            .await;
        controls.send(PlayerCommand::TakeSkip).unwrap();
        until_called(&rig, |call| matches!(call, Call::Seek { .. })).await;
        let (to, _) = *seeks(&rig.opener.calls()).last().unwrap();
        window.send(at(to + 3.5)).unwrap();
        until_called(&rig, |call| matches!(call, Call::Overlay(Overlay::SkipPrompt(Some(_)))))
            .await;
        controls.send(PlayerCommand::NeverAskWasOpening).unwrap();
        until_called(&rig, |call| {
            matches!(call, Call::Overlay(Overlay::SkipPrompt(Some(SkipPrompt::FoundNever))))
        })
        .await;
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
    };
    let context = PlaybackContext { mal_id: Some(4_242), ..context("2", None) };
    let (events, ()) = tokio::join!(
        rig.play_steered(vec![stream(StreamKind::Mp4)], context, found_settings(), commands),
        driving
    );
    assert_eq!(
        prompts(&rig.opener.calls())[..2],
        [
            Some(SkipPrompt::FoundEdges { kind: Kind::Opening, episode: 2 }),
            Some(SkipPrompt::FoundNever),
        ]
    );
    assert!(
        events.iter().any(|event| matches!(event, Event::PlayerAskWasOpening(false))),
        "{events:#?}"
    );
    assert!(rig.store.due_aniskip(i64::MAX, 10).unwrap().is_empty(), "nothing shared");
}

/// Trusted after two skips, a found opening is skipped by itself; Undo says the viewer wanted
/// to watch it, so it is offered again until trusted anew.
#[tokio::test]
async fn undo_after_a_found_skip_takes_the_trust_back() {
    let rig = found_rig();
    let show = AnilistId::new(900_001);
    rig.store.note_found_skip(show, "op").unwrap();
    rig.store.note_found_skip(show, "op").unwrap();
    assert!(rig.store.found_skip_show(show, "op").unwrap().trusted());
    let (controls, commands) = mpsc::unbounded_channel::<PlayerCommand>();
    let driving = async {
        until_called(&rig, |call| matches!(call, Call::Load { .. })).await;
        let window = rig.opener.window().expect("a window is open");
        let at = |position| PlaybackEvent::Progress { position, duration: Some(LENGTH) };
        window.send(at(1.0)).unwrap();
        until_called(&rig, |call| *call == Call::Overlay(Overlay::Playing)).await;
        hear_episode_two(&rig).await;
        window.send(at(40.0)).unwrap();
        until_called(&rig, |call| matches!(call, Call::Overlay(Overlay::Skipped { .. }))).await;
        controls.send(PlayerCommand::UndoSkip { to: 40.0 }).unwrap();
        controls.send(PlayerCommand::Volume(1.0)).unwrap();
        until_called(&rig, |call| matches!(call, Call::Add { property: "volume", .. })).await;
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
    };
    let context = PlaybackContext { mal_id: Some(4_242), ..context("2", None) };
    tokio::join!(
        rig.play_steered(vec![stream(StreamKind::Mp4)], context, found_settings(), commands),
        driving
    );
    let after = rig.store.found_skip_show(show, "op").unwrap();
    assert!(!after.trusted(), "{after:?}");
    let found = rig.store.found_skips(show, "2").unwrap();
    assert_eq!(found[0].state, kaeri_store::skip_found::state::REJECTED);
    assert!(prompts(&rig.opener.calls()).is_empty(), "no card after an Undo");
}

/// How long the files of the failover tests run: long enough that a stream breaking off is
/// well short of the credits.
const EPISODE: f64 = 1440.0;

fn at_second(position: f64) -> PlaybackEvent {
    PlaybackEvent::Progress { position, duration: Some(EPISODE) }
}

/// A stream from `source` at `quality`, served from `host`.
fn from(source: &str, host: &str, quality: u32) -> Stream {
    Stream { provider_id: source.into(), ..served_from(host) }.with_quality(quality)
}

/// A rig whose files at `failing`, counted in the order they load, end in an error.
fn failing_rig(files: Vec<Vec<PlaybackEvent>>, failing: &[usize]) -> Rig {
    let scratch = tempfile::tempdir().unwrap();
    let opener = ScriptedOpener::new(scratch.path(), files).failing(failing);
    Rig::with(Arc::new(opener), scratch)
}

/// The loads in `calls`, by where they are and what they opened.
fn loads(calls: &[Call]) -> Vec<(usize, String, Option<String>)> {
    calls
        .iter()
        .enumerate()
        .filter_map(|(i, call)| match call {
            Call::Load { url, options } => {
                let start = options.iter().find(|(k, _)| k == "start").map(|(_, v)| v.clone());
                Some((i, url.clone(), start))
            }
            _ => None,
        })
        .collect()
}

/// The stream that takes over: another release, whose player picks the Japanese audio and
/// the full subtitles by itself, under its own track numbers, and plays from where it opened to
/// its end.
fn taking_over(from: f64) -> Vec<PlaybackEvent> {
    let mut events = vec![
        PlaybackEvent::Loaded,
        PlaybackEvent::TrackList(json!([
            { "type": "video", "id": 1, "selected": true },
            { "type": "audio", "id": 1, "lang": "jpn", "selected": true },
            { "type": "audio", "id": 2, "lang": "eng" },
            { "type": "sub", "id": 1, "lang": "eng", "title": "Full", "selected": true },
        ])),
    ];
    events.extend((0..5).map(|s| at_second(from + f64::from(s))));
    events.push(PlaybackEvent::Ended { complete: true });
    events
}

/// The first stream plays from 600 s, the viewer turns to the English audio and turns the
/// subtitles off, and then the stream ends as `end` has it: what the playback said and did.
async fn choices_then(end: Vec<PlaybackEvent>, failing: &[usize]) -> (Rig, Vec<Event>) {
    let mut next = taking_over(612.0);
    if !end.iter().any(|event| matches!(event, PlaybackEvent::Ended { .. })) {
        // A file that never ended is ended by the `loadfile` that replaces it, as mpv does.
        next.insert(0, PlaybackEvent::Replaced);
    }
    let rig = failing_rig(vec![opening(&[]), next], failing);
    let (controls, commands) = mpsc::unbounded_channel::<PlayerCommand>();
    let driving = async {
        until_called(&rig, |call| matches!(call, Call::Load { .. })).await;
        let window = rig.opener.window().expect("a window is open");
        window.send(at_second(600.0)).unwrap();
        until_called(&rig, |call| *call == Call::Overlay(Overlay::Playing)).await;
        let audio = kaeri_model::hosted::TrackKind::Audio;
        let subtitles = kaeri_model::hosted::TrackKind::Subtitle;
        controls.send(PlayerCommand::ChooseTrack { kind: audio, id: Some(1) }).unwrap();
        controls.send(PlayerCommand::ChooseTrack { kind: subtitles, id: None }).unwrap();
        until_called(&rig, |call| *call == Call::Set { property: "sid", value: json!("no") })
            .await;
        window.send(at_second(612.0)).unwrap();
        for event in end {
            window.send(event).unwrap();
        }
    };
    let streams =
        vec![from("yamabiko", "cdn-a.example", 1080), from("kodama", "cdn-b.example", 1080)];
    let (events, ()) = tokio::join!(
        rig.play_steered(streams, context("1", None), settings(), commands),
        driving
    );
    drop(controls);
    (rig, events)
}

/// What the stream that took over was told after it loaded: the viewer's audio and no
/// subtitles, in its own track numbers.
fn carried_over(calls: &[Call]) -> bool {
    let Some((second, ..)) = loads(calls).get(1).cloned() else { return false };
    let after = &calls[second..];
    after.contains(&Call::Set { property: "aid", value: json!(2) })
        && after.contains(&Call::Set { property: "sid", value: json!("no") })
}

#[tokio::test]
async fn a_stream_that_breaks_off_fails_over_at_the_same_second_with_the_viewers_tracks() {
    let (rig, events) =
        choices_then(vec![PlaybackEvent::Ended { complete: false }], &[0]).await;
    let calls = rig.opener.calls();

    // The other source's stream opens where the first broke off, in the same window.
    let loads = loads(&calls);
    assert_eq!(loads.len(), 2, "{calls:#?}");
    assert!(loads[1].1.contains("cdn-b.example"), "{loads:?}");
    assert_eq!(loads[1].2.as_deref(), Some("612"));
    assert_eq!(calls.iter().filter(|c| matches!(c, Call::Open { .. })).count(), 1);
    // With the English audio and no subtitles, though nothing is remembered for the series.
    assert!(carried_over(&calls), "{calls:#?}");
    let kept = rig.store.track_memory(AnilistId::new(900_001), Translation::Sub).unwrap();
    assert_eq!(kept, None, "Remember tracks is off, so nothing is written");

    // The step line says it, and once the new stream shows a frame, a quiet notice names it.
    assert!(events.iter().any(|e| matches!(
        e,
        Event::StartingStep {
            step: kaeri_model::starting::StartStep::TryingAnotherStream { .. },
            ..
        }
    )));
    assert_eq!(toasts(&events), ["The stream broke off. kodama took over at the same point."]);
    assert!(events.iter().any(|e| matches!(
        e,
        Event::Toast(n) if n.kind == kaeri_model::notice::NoticeKind::Info
    )));
    assert_eq!(ending(&events), Some(Ending::Complete { next: None }));

    // The server that broke off is written down for the next play to rank.
    let a = server(&rig, "cdn-a.example").expect("a record");
    assert_eq!(a.last_failure, Some(ServerFailure::BrokeOff));
}

#[tokio::test]
async fn a_stall_switched_away_from_keeps_the_viewers_tracks() {
    let stall =
        vec![PlaybackEvent::Buffering(true), PlaybackEvent::Script(ScriptEvent::StallSwitch)];
    let (rig, events) = choices_then(stall, &[]).await;
    let calls = rig.opener.calls();
    assert_eq!(loads(&calls).len(), 2, "{calls:#?}");
    assert!(carried_over(&calls), "{calls:#?}");
    assert!(toasts(&events).is_empty(), "the viewer asked for it: {:?}", toasts(&events));
    assert_eq!(ending(&events), Some(Ending::Complete { next: None }));
}

#[tokio::test]
async fn an_ending_that_was_no_error_does_not_fail_over() {
    // The window stayed, and the player gave no error: as before, the episode ends there.
    let (rig, events) = choices_then(vec![PlaybackEvent::Ended { complete: false }], &[]).await;
    assert_eq!(loads(&rig.opener.calls()).len(), 1);
    assert_eq!(ending(&events), Some(Ending::Failed));
}

/// The opening of a file, and its playhead over `seconds`, from `start`.
fn plays(start: f64, seconds: u32) -> Vec<PlaybackEvent> {
    let mut events = opening(&[]);
    events.extend((0..seconds).map(|s| at_second(start + f64::from(s))));
    events
}

#[tokio::test]
async fn a_stream_picked_by_hand_fails_over_to_another_of_its_quality_first() {
    // The viewer picks the 720p stream from the sources menu; it breaks off, and the other
    // source's 720p takes over ahead of the 1080p streams the pool ranks first.
    let picked = [
        plays(0.0, 3),
        vec![PlaybackEvent::Script(ScriptEvent::Choose(kaeri_playback::Choice::Source(
            "1".into(),
        )))],
    ]
    .concat();
    let broke = [plays(3.0, 3), vec![PlaybackEvent::Ended { complete: false }]].concat();
    let rig = failing_rig(vec![picked, broke, taking_over(6.0)], &[1]);
    let streams = vec![
        from("yamabiko", "cdn-a.example", 1080),
        from("yamabiko", "cdn-b.example", 720),
        from("kodama", "cdn-c.example", 1080),
        from("kodama", "cdn-d.example", 720),
    ];
    let events = rig.play_all(streams, context("1", None), settings()).await;
    let hosts: Vec<String> = loads(&rig.opener.calls()).into_iter().map(|l| l.1).collect();
    assert_eq!(hosts.len(), 3, "{hosts:?}");
    assert!(
        hosts[1].contains("cdn-b.example") && hosts[2].contains("cdn-d.example"),
        "{hosts:?}"
    );
    assert_eq!(ending(&events), Some(Ending::Complete { next: None }));
}

#[tokio::test]
async fn a_pool_of_one_ends_as_before_when_its_stream_breaks_off() {
    let broke = [plays(600.0, 3), vec![PlaybackEvent::Ended { complete: false }]].concat();
    let rig = failing_rig(vec![broke], &[0]);
    let events = rig
        .play_all(vec![from("yamabiko", "cdn-a.example", 1080)], context("1", None), settings())
        .await;
    assert_eq!(loads(&rig.opener.calls()).len(), 1);
    assert_eq!(ending(&events), Some(Ending::Failed));
    assert!(toasts(&events).is_empty(), "{:?}", toasts(&events));
    let a = server(&rig, "cdn-a.example").expect("a record");
    assert_eq!(a.last_failure, Some(ServerFailure::BrokeOff));
}

#[tokio::test]
async fn a_stream_that_breaks_off_in_the_credits_is_let_go() {
    let broke =
        [plays(EPISODE - 60.0, 3), vec![PlaybackEvent::Ended { complete: false }]].concat();
    let rig = failing_rig(vec![broke, taking_over(EPISODE - 57.0)], &[0]);
    let streams =
        vec![from("yamabiko", "cdn-a.example", 1080), from("kodama", "cdn-b.example", 1080)];
    let events = rig.play_all(streams, context("1", None), settings()).await;
    assert_eq!(loads(&rig.opener.calls()).len(), 1);
    assert_eq!(ending(&events), Some(Ending::Failed));
}

/// A play while private: it plays as any other, and Kaeri keeps nothing of it but its place in
/// memory. No history, no resume point, no tracker progress, no track memory, and the window
/// names no show.
#[tokio::test]
async fn a_private_play_keeps_its_place_in_memory_and_writes_nothing_down() {
    let rig = Rig::new(vec![file(&[("Opening", 0.0), ("Part A", 30.0)], (1920, 1080))]);
    let privacy = Arc::new(crate::private::Privacy::default());
    privacy.set(true);
    let id = AnilistId::new(900_001);
    let settings = PlaySettings {
        tracker_ids: vec!["anilist".into()],
        remember_tracks: true,
        share_skip_times: Some(true),
        privacy: privacy.gate(id),
        ..settings()
    };
    let events = rig.play(stream(StreamKind::Mp4), context("1", None), settings).await;

    assert_eq!(ending(&events), Some(Ending::Complete { next: None }));
    let calls = rig.opener.calls();
    let options = calls.iter().find_map(|c| match c {
        Call::Load { options, .. } => Some(options.clone()),
        _ => None,
    });
    let title = options.unwrap_or_default().into_iter().find(|(k, _)| k == "force-media-title");
    assert_eq!(title.map(|(_, v)| v), Some(kaeri_i18n::t::now_playing_private()));
    assert!(rig.store.completed_episodes(id).unwrap().is_empty(), "no history");
    assert_eq!(rig.store.resume_position(id, "1").unwrap(), None, "no resume point");
    assert_eq!(rig.store.outbox_depth(None).unwrap(), 0, "no tracker progress");
    assert_eq!(rig.store.track_memory(id, Translation::Sub).unwrap(), None, "no track memory");
    let kept = privacy.watch_kept(id).expect("the place is kept in memory");
    assert!(kept.completed && kept.episode == "1");
    assert!(!events.iter().any(|e| matches!(e, Event::ProgressQueued)), "no tracker is told");
}

/// An always-private show is held with the mode off, and recorded again once it is not.
#[tokio::test]
async fn an_always_private_show_is_held_with_the_mode_off() {
    let privacy = Arc::new(crate::private::Privacy::default());
    let id = AnilistId::new(900_001);
    let title = kaeri_model::private::PrivateTitle::Show { id };
    let flags = Store::open_in_memory().unwrap();
    privacy.set_always(&flags, &title, true).unwrap();
    let rig = Rig::new(vec![file(&[("Opening", 0.0)], (1920, 1080))]);
    let held = PlaySettings { privacy: privacy.gate(id), ..settings() };
    rig.play(stream(StreamKind::Mp4), context("1", None), held).await;
    assert!(rig.store.completed_episodes(id).unwrap().is_empty(), "no history");
    assert!(privacy.watch_kept(id).is_some());

    privacy.set_always(&flags, &title, false).unwrap();
    let rig = Rig::new(vec![file(&[("Opening", 0.0)], (1920, 1080))]);
    let free = PlaySettings { privacy: privacy.gate(id), ..settings() };
    rig.play(stream(StreamKind::Mp4), context("1", None), free).await;
    assert_eq!(rig.store.completed_episodes(id).unwrap(), ["1"], "recorded again");
}

/// The sources after the pool, as a test has them: `more` for the first ask, then nothing.
/// What each ask passed over and skipped is written down.
#[derive(Default)]
struct Onward {
    more: Mutex<Option<Vec<Stream>>>,
    asks: Mutex<Vec<(Vec<String>, Option<String>)>>,
}

#[async_trait::async_trait]
impl crate::playback::further::Lookup for Onward {
    fn beyond(&self, _: &[Stream]) -> bool {
        self.more.lock().unwrap().is_some()
    }

    async fn after(
        &self,
        streams: &[Stream],
        skipped: Option<&str>,
    ) -> Result<Vec<Stream>, kaeri_model::starting::StartFailure> {
        let passed = streams.iter().map(|s| s.provider_id.clone()).collect();
        self.asks.lock().unwrap().push((passed, skipped.map(str::to_owned)));
        self.more.lock().unwrap().take().filter(|more| !more.is_empty()).ok_or_else(|| {
            kaeri_model::starting::StartFailure {
                why: kaeri_model::room::NoSourceWhy::NotFound,
                text: kaeri_model::Msg::verbatim("No source has episode 1."),
                asked: vec!["kodama".into()],
                unreached: Vec::new(),
                held_back: Vec::new(),
            }
        })
    }
}

/// A playback's further sources, `more` for the first ask, and the starting screen's Skip as
/// the test presses it.
fn onward(
    more: Option<Vec<Stream>>,
) -> (Arc<Onward>, tokio::sync::watch::Sender<u64>, crate::playback::further::Further) {
    let onward = Arc::new(Onward { more: Mutex::new(more), ..Default::default() });
    let (skip, skips) = tokio::sync::watch::channel(0);
    let further = crate::playback::further::Further::new(skips, onward.clone());
    (onward, skip, further)
}

#[tokio::test]
async fn switch_source_on_a_stall_with_a_pool_of_one_plays_on_from_the_next_source() {
    // The only stream found plays, then holds for data until the viewer presses Switch source.
    let stalling = vec![
        PlaybackEvent::Loaded,
        at_second(600.0),
        PlaybackEvent::Buffering(true),
        PlaybackEvent::Script(ScriptEvent::StallSwitch),
    ];
    let rig = Rig::new(vec![stalling, taking_over(600.0)]);
    let (onward, _skip, further) = onward(Some(vec![from("kodama", "cdn-b.example", 1080)]));
    let settings = PlaySettings { further, ..settings() };
    let streams = vec![from("yamabiko", "cdn-a.example", 1080)];
    let events = rig.play_all(streams, context("1", None), settings).await;

    // The source after it was asked, past the one that stalled, and its stream opened where
    // the stall was, in the same window, once the stalled one had stopped.
    assert_eq!(*onward.asks.lock().unwrap(), [(vec!["yamabiko".to_owned()], None)]);
    let calls = rig.opener.calls();
    let loads = loads(&calls);
    assert_eq!(loads.len(), 2, "{calls:#?}");
    assert!(loads[1].1.contains("cdn-b.example"), "{loads:?}");
    assert_eq!(loads[1].2.as_deref(), Some("600"));
    let stopped = position(&calls, |c| *c == Call::Stop).expect("the stalled stream stopped");
    assert!(stopped < loads[1].0);
    assert_eq!(calls.iter().filter(|c| matches!(c, Call::Open { .. })).count(), 1);
    assert!(toasts(&events).is_empty(), "the viewer asked for it: {:?}", toasts(&events));
    assert_eq!(ending(&events), Some(Ending::Complete { next: None }));
}

#[tokio::test]
async fn switch_source_on_a_stall_with_nothing_further_opens_the_stream_again_where_it_was() {
    let stalling = vec![
        PlaybackEvent::Loaded,
        at_second(600.0),
        PlaybackEvent::Buffering(true),
        PlaybackEvent::Script(ScriptEvent::StallSwitch),
    ];
    let rig = Rig::new(vec![stalling, taking_over(600.0)]);
    let streams = vec![from("yamabiko", "cdn-a.example", 1080)];
    let events = rig.play_all(streams, context("1", None), settings()).await;

    let loads = loads(&rig.opener.calls());
    assert_eq!(loads.len(), 2, "{loads:?}");
    assert!(loads[1].1.contains("cdn-a.example"), "{loads:?}");
    assert_eq!(loads[1].2.as_deref(), Some("600"));
    assert_eq!(ending(&events), Some(Ending::Complete { next: None }));
}

/// Plays `streams` with `further`, pressing Skip once the first file has loaded and before it
/// shows a frame.
async fn skipped_before_a_frame(
    rig: &Rig,
    streams: Vec<Stream>,
    skip: tokio::sync::watch::Sender<u64>,
    further: crate::playback::further::Further,
) -> Vec<Event> {
    let settings = PlaySettings { further, ..settings() };
    let pressing = async {
        until_called(rig, |call| matches!(call, Call::Load { .. })).await;
        skip.send_modify(|count| *count += 1);
    };
    let (events, ()) =
        tokio::join!(rig.play_all(streams, context("1", None), settings), pressing);
    events
}

#[tokio::test]
async fn skip_before_the_first_frame_opens_the_next_stream_at_once() {
    // The first stream only loads; nothing would come of it.
    let rig = Rig::new(vec![vec![PlaybackEvent::Loaded], file(&[], (1920, 1080))]);
    let (onward, skip, further) = onward(None);
    let streams =
        vec![from("yamabiko", "cdn-a.example", 1080), from("yamabiko", "cdn-b.example", 1080)];
    let events = skipped_before_a_frame(&rig, streams, skip, further).await;

    let loads = loads(&rig.opener.calls());
    assert_eq!(loads.len(), 2, "{loads:?}");
    assert!(loads[1].1.contains("cdn-b.example"), "{loads:?}");
    assert!(onward.asks.lock().unwrap().is_empty(), "the pool had another stream");
    // The starting screen counts the stream it opens now.
    assert!(events.iter().any(|e| matches!(
        e,
        Event::StartingStep {
            step: kaeri_model::starting::StartStep::OpeningStream { attempt: 2, total: 2 },
            ..
        }
    )));
    assert_eq!(ending(&events), Some(Ending::Complete { next: None }));
    // The viewer moved on: nothing is held against the server it skipped.
    assert!(server(&rig, "cdn-a.example").is_none_or(|a| a.failures == 0));
}

#[tokio::test]
async fn skip_before_the_first_frame_with_a_pool_of_one_asks_the_next_source() {
    let rig = Rig::new(vec![vec![PlaybackEvent::Loaded], file(&[], (1920, 1080))]);
    let (onward, skip, further) = onward(Some(vec![from("kodama", "cdn-b.example", 1080)]));
    let streams = vec![from("yamabiko", "cdn-a.example", 1080)];
    let events = skipped_before_a_frame(&rig, streams, skip, further).await;

    assert_eq!(
        *onward.asks.lock().unwrap(),
        [(vec!["yamabiko".to_owned()], Some("yamabiko".to_owned()))]
    );
    let calls = rig.opener.calls();
    let loads = loads(&calls);
    assert_eq!(loads.len(), 2, "{calls:#?}");
    assert!(loads[1].1.contains("cdn-b.example"), "{loads:?}");
    assert_eq!(loads[1].2, None, "it opens where the episode was to start");
    assert!(position(&calls, |c| *c == Call::Stop).is_some_and(|stop| stop < loads[1].0));
    assert_eq!(ending(&events), Some(Ending::Complete { next: None }));
}

#[tokio::test]
async fn skip_past_the_last_source_fails_the_start_as_the_walk_would() {
    let rig = Rig::new(vec![vec![PlaybackEvent::Loaded]]);
    let (_, skip, further) = onward(Some(Vec::new()));
    let streams = vec![from("yamabiko", "cdn-a.example", 1080)];
    let events = skipped_before_a_frame(&rig, streams, skip, further).await;

    assert_eq!(loads(&rig.opener.calls()).len(), 1);
    assert_eq!(toasts(&events), ["No source has episode 1."]);
    let failure = events.iter().rev().find_map(|event| match event {
        Event::PlaybackEnded { ending: Ending::Failed, failure, .. } => failure.clone(),
        _ => None,
    });
    assert_eq!(failure.map(|f| f.asked), Some(vec!["kodama".to_owned()]));
}

/// A torrent's open Stats for nerds says the swarm after the buffer, asked of the swarm rather
/// than read from mpv's pace on the loopback server, and says nothing of the release.
#[tokio::test]
async fn a_torrent_s_stats_say_the_swarm() {
    use crate::playback::starting::{Held, Pace};
    use kaeri_model::hosted::PlayerStats;

    let rig = Rig::new(vec![opening(&[])]);
    let (controls, commands) = mpsc::unbounded_channel::<PlayerCommand>();
    let said = |call: &Call| match call {
        Call::Overlay(Overlay::Stats(stats @ PlayerStats { waiting: false, .. }))
            if stats.rows.iter().any(|r| r.label == "Peers") =>
        {
            Some(stats.clone())
        }
        _ => None,
    };
    let driving = async {
        until_called(&rig, |call| matches!(call, Call::Load { .. })).await;
        let window = rig.opener.window().expect("a window is open");
        window.send(playing((1920, 1080))[0].clone()).unwrap();
        window
            .send(PlaybackEvent::Progress { position: 5.0, duration: Some(RUNTIME) })
            .unwrap();
        controls.send(PlayerCommand::Stats(true)).unwrap();
        until_called(&rig, |call| matches!(call, Call::Sample(_))).await;
        // mpv's read of the loopback server, which the swarm's pace stands in for.
        let sampled = |name: &str, value| PlaybackEvent::Sampled { name: name.into(), value };
        window.send(sampled("cache-speed", json!(90_000_000))).unwrap();
        window.send(sampled("demuxer-cache-duration", json!(30.0))).unwrap();
        until_called(&rig, |call| said(call).is_some()).await;
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
    };
    let swarm = Swarm::fixed(Pace {
        peers: 7,
        bytes_per_second: 1_200_000,
        found: 31,
        upload_bytes_per_second: 64_000,
        uploaded_bytes: 5_500_000,
        pieces: Some(Held { held: 250, total: 1000, ahead: Some(14) }),
    });
    let torrent = Stream {
        provider_id: "yamabiko".into(),
        ..Stream::new("http://127.0.0.1:9/s/0f3a", StreamKind::TorrentHttp)
    };
    tokio::join!(
        rig.play_steered(
            vec![torrent],
            context("1", None),
            PlaySettings { swarm, ..settings() },
            commands
        ),
        driving
    );
    let stats = rig.opener.calls().iter().find_map(said).expect("the swarm said");
    let rows: Vec<_> =
        stats.rows.iter().map(|r| (r.label.as_str(), r.value.as_str())).collect();
    let at = rows.iter().position(|(label, _)| *label == "Network").expect("a network row");
    assert_eq!(
        rows[at..at + 4],
        [
            ("Network", "1.2 MB/s down · 64 kB/s up"),
            ("Peers", "7 connected · 31 found"),
            ("Pieces", "25% held · 14 ahead"),
            ("Uploaded", "5.5 MB"),
        ]
    );
    assert_eq!(rows[at - 1].0, "Buffer");
    // The TV's summary has no swarm line.
    assert!(stats.summary.iter().all(|line| !line.contains("connected")));
}

/// What the playback said of switches, in order.
fn switches(events: &[Event]) -> Vec<kaeri_model::playback::SourceSwitch> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::PlayerSwitch { state, .. } => Some(state.clone()),
            _ => None,
        })
        .collect()
}

/// The release the viewer picks in the Sources panel, from the source `kodama`.
fn kodama_release() -> kaeri_model::playback::SwitchTo {
    kaeri_model::playback::SwitchTo {
        provider_id: "kodama".into(),
        name: "kodama".into(),
        release: Some("release-2".into()),
        ..Default::default()
    }
}

/// The other version, dubbed, as the engine asks for it: no source until it is found.
fn dubbed() -> kaeri_model::playback::SwitchTo {
    kaeri_model::playback::SwitchTo {
        translation: Some(Translation::Dub),
        ..Default::default()
    }
}

/// The dubbed version once found, from the source `kodama`.
fn dubbed_from_kodama() -> kaeri_model::playback::SwitchTo {
    kaeri_model::playback::SwitchTo {
        provider_id: "kodama".into(),
        name: "kodama".into(),
        ..dubbed()
    }
}

/// The last Sources and sub or dub menus the playback said.
fn last_menus(calls: &[Call]) -> companion::Menus {
    calls
        .iter()
        .rev()
        .find_map(|call| match call {
            Call::Overlay(Overlay::Menus(menus)) => Some(menus.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no menus: {calls:#?}"))
}

/// The first stream plays from 600 s; the engine then says what `news` has of the release the
/// viewer picked, and the test waits for the playback to say `heard` of it before the window
/// reports `after`. The files after the first are `files`, failing at `failing`, counted from
/// the first. What the playback did and said.
async fn switched(
    news: Vec<super::super::switch::SwitchNews>,
    heard: impl Fn(&kaeri_model::playback::SourceSwitch) -> bool,
    after: Vec<PlaybackEvent>,
    files: Vec<Vec<PlaybackEvent>>,
    failing: &[usize],
) -> (Rig, Vec<Event>) {
    let first = from("yamabiko", "cdn-a.example", 1080);
    switched_from(first, Swarm::default(), news, heard, after, files, failing).await
}

/// [`switched`] from the stream `first`, with `swarm` answering for torrents.
async fn switched_from(
    first: Stream,
    swarm: Swarm,
    news: Vec<super::super::switch::SwitchNews>,
    heard: impl Fn(&kaeri_model::playback::SourceSwitch) -> bool,
    after: Vec<PlaybackEvent>,
    files: Vec<Vec<PlaybackEvent>>,
    failing: &[usize],
) -> (Rig, Vec<Event>) {
    let rig = failing_rig([vec![opening(&[])], files].concat(), failing);
    let (door, inbox) = super::super::switch::SwitchInbox::pair();
    let settings = PlaySettings { switches: inbox, swarm, ..settings() };
    let (_controls, commands) = mpsc::unbounded_channel::<PlayerCommand>();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let streams = vec![first];
    let playing = rig.play_heard(streams, context("1", None), settings, commands, tx);
    let driving = async {
        until_called(&rig, |call| matches!(call, Call::Load { .. })).await;
        let window = rig.opener.window().expect("a window is open");
        window.send(at_second(600.0)).unwrap();
        until_called(&rig, |call| *call == Call::Overlay(Overlay::Playing)).await;
        for news in news {
            door.send(news).unwrap();
        }
        let mut events = Vec::new();
        while let Some(event) = rx.recv().await {
            let done = matches!(&event, Event::PlayerSwitch { state, .. } if heard(state));
            events.push(event);
            if done {
                break;
            }
        }
        for event in after {
            window.send(event).unwrap();
        }
        events
    };
    let ((), mut events) = tokio::join!(playing, driving);
    while let Ok(event) = rx.try_recv() {
        events.push(event);
    }
    (rig, events)
}

/// A file the new release opens with, replacing the one that played, that ends in an error
/// before its first frame.
fn no_frame() -> Vec<PlaybackEvent> {
    vec![
        PlaybackEvent::Replaced,
        PlaybackEvent::Loaded,
        PlaybackEvent::Ended { complete: false },
    ]
}

#[tokio::test]
async fn a_release_picked_in_the_player_plays_from_the_playhead_in_the_same_playback() {
    use super::super::switch::SwitchNews;
    use kaeri_model::playback::SourceSwitch;

    let to = kodama_release();
    let found = vec![from("kodama", "cdn-b.example", 1080)];
    let news = vec![SwitchNews::Finding(to.clone()), SwitchNews::Found(to.clone(), found)];
    let next = [vec![PlaybackEvent::Replaced], taking_over(600.0)].concat();
    let (rig, events) = switched(
        news,
        |s| matches!(s, SourceSwitch::Landed { .. }),
        Vec::new(),
        vec![next],
        &[],
    )
    .await;

    // The release opens where the episode was, in the same window and the same playback.
    let calls = rig.opener.calls();
    let loads = loads(&calls);
    assert_eq!(loads.len(), 2, "{calls:#?}");
    assert!(loads[1].1.contains("cdn-b.example"), "{loads:?}");
    assert_eq!(loads[1].2.as_deref(), Some("600"));
    assert_eq!(calls.iter().filter(|c| matches!(c, Call::Open { .. })).count(), 1);
    // Said in order: found, then loading, the picture held, then landed with its first frame.
    assert_eq!(
        switches(&events),
        [
            SourceSwitch::Finding { to: to.clone() },
            SourceSwitch::Loading { to: to.clone(), at: 600.0 },
            SourceSwitch::Landed { to, at: 600.0 },
        ]
    );
    let ended = events.iter().filter(|e| matches!(e, Event::PlaybackEnded { .. })).count();
    assert_eq!(ended, 1, "the playback ends once, at the end of the episode");
    assert_eq!(ending(&events), Some(Ending::Complete { next: None }));
    assert!(toasts(&events).is_empty(), "{:?}", toasts(&events));
}

/// A swarm of seven peers, whose let-goes are written down in the returned list.
fn swarm_letting_go() -> (Swarm, Arc<Mutex<Vec<String>>>) {
    use crate::playback::starting::Pace;
    let gone = Arc::new(Mutex::new(Vec::new()));
    let pace = Pace {
        peers: 7,
        bytes_per_second: 1_200_000,
        found: 31,
        upload_bytes_per_second: 0,
        uploaded_bytes: 0,
        pieces: None,
    };
    let written = Arc::clone(&gone);
    let swarm = Swarm::fixed(pace).letting_go(move |url| {
        written.lock().unwrap().push(url.to_owned());
    });
    (swarm, gone)
}

/// The starting steps said after the switch began loading.
fn steps_after_loading(events: &[Event]) -> Vec<kaeri_model::starting::StartStep> {
    use kaeri_model::playback::SourceSwitch;
    let Some(loading) = events.iter().position(|event| {
        matches!(event, Event::PlayerSwitch { state: SourceSwitch::Loading { .. }, .. })
    }) else {
        panic!("no switch loaded: {events:#?}")
    };
    events[loading..]
        .iter()
        .filter_map(|event| match event {
            Event::StartingStep { step, .. } => Some(step.clone()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_switch_from_a_torrent_to_a_stream_lets_the_torrent_go_and_says_no_start() {
    use super::super::switch::SwitchNews;
    use kaeri_model::playback::SourceSwitch;

    let torrent = Stream {
        provider_id: "yamabiko".into(),
        ..Stream::new("http://127.0.0.1:9/s/0f3a", StreamKind::TorrentHttp)
    };
    let (swarm, gone) = swarm_letting_go();
    let to = kodama_release();
    let found = vec![from("kodama", "cdn-b.example", 1080)];
    let news = vec![SwitchNews::Finding(to.clone()), SwitchNews::Found(to.clone(), found)];
    let next = [vec![PlaybackEvent::Replaced], taking_over(600.0)].concat();
    let (rig, events) = switched_from(
        torrent,
        swarm,
        news,
        |s| matches!(s, SourceSwitch::Landed { .. }),
        Vec::new(),
        vec![next],
        &[],
    )
    .await;

    assert_eq!(loads(&rig.opener.calls()).len(), 2);
    assert_eq!(
        switches(&events),
        [
            SourceSwitch::Finding { to: to.clone() },
            SourceSwitch::Loading { to: to.clone(), at: 600.0 },
            SourceSwitch::Landed { to, at: 600.0 },
        ]
    );
    // The switch plays behind the held picture: nothing lands on the starting screen the
    // episode began with, neither the torrent's peers nor an opening stream.
    assert_eq!(steps_after_loading(&events), []);
    // The torrent the release replaced stops fetching beside the stream once it lands.
    assert_eq!(*gone.lock().unwrap(), ["http://127.0.0.1:9/s/0f3a"]);
}

#[tokio::test]
async fn a_switch_from_a_stream_to_a_torrent_says_no_start_and_lets_nothing_go() {
    use super::super::switch::SwitchNews;
    use kaeri_model::playback::SourceSwitch;

    let (swarm, gone) = swarm_letting_go();
    let to = kodama_release();
    let found = vec![Stream {
        provider_id: "kodama".into(),
        ..Stream::new("http://127.0.0.1:9/s/7c21", StreamKind::TorrentHttp)
    }];
    let news = vec![SwitchNews::Finding(to.clone()), SwitchNews::Found(to.clone(), found)];
    let next = [vec![PlaybackEvent::Replaced], taking_over(600.0)].concat();
    let (rig, events) = switched_from(
        from("yamabiko", "cdn-a.example", 1080),
        swarm,
        news,
        |s| matches!(s, SourceSwitch::Landed { .. }),
        Vec::new(),
        vec![next],
        &[],
    )
    .await;

    let calls = rig.opener.calls();
    let loads = loads(&calls);
    assert_eq!(loads.len(), 2, "{calls:#?}");
    assert!(loads[1].1.contains("/s/7c21"), "{loads:?}");
    assert_eq!(
        switches(&events),
        [
            SourceSwitch::Finding { to: to.clone() },
            SourceSwitch::Loading { to: to.clone(), at: 600.0 },
            SourceSwitch::Landed { to, at: 600.0 },
        ]
    );
    assert_eq!(steps_after_loading(&events), []);
    assert!(gone.lock().unwrap().is_empty(), "{:?}", gone.lock().unwrap());
}

#[tokio::test]
async fn once_a_release_lands_sources_lists_only_its_streams() {
    use super::super::switch::SwitchNews;
    use kaeri_model::playback::SourceSwitch;

    let to = kodama_release();
    let found =
        vec![from("kodama", "cdn-b.example", 1080), from("kodama", "cdn-c.example", 720)];
    let news = vec![SwitchNews::Finding(to.clone()), SwitchNews::Found(to, found)];
    let next = [vec![PlaybackEvent::Replaced], taking_over(600.0)].concat();
    let (rig, _) = switched(
        news,
        |s| matches!(s, SourceSwitch::Landed { .. }),
        Vec::new(),
        vec![next],
        &[],
    )
    .await;

    // The menu said last, as the release landed: its two streams, the one playing current,
    // and nothing of the stream it replaced.
    let calls = rig.opener.calls();
    let Some(menus) = calls.iter().rev().find_map(|call| match call {
        Call::Overlay(Overlay::Menus(menus)) => Some(menus),
        _ => None,
    }) else {
        panic!("no menus: {calls:#?}")
    };
    let listed: Vec<_> = menus.sources.iter().map(|s| (s.label.as_str(), s.current)).collect();
    assert_eq!(listed, [("kodama", true), ("kodama", false)], "{:#?}", menus.sources);
}

#[tokio::test]
async fn a_release_that_shows_no_frame_goes_back_to_what_played_where_it_was() {
    use super::super::switch::SwitchNews;
    use kaeri_model::playback::SourceSwitch;

    let to = kodama_release();
    let found = vec![from("kodama", "cdn-b.example", 1080)];
    let news = vec![SwitchNews::Finding(to.clone()), SwitchNews::Found(to.clone(), found)];
    let files = vec![no_frame(), taking_over(600.0)];
    let (rig, events) =
        switched(news, |s| matches!(s, SourceSwitch::Failed { .. }), Vec::new(), files, &[1])
            .await;

    let loads = loads(&rig.opener.calls());
    assert_eq!(loads.len(), 3, "{loads:?}");
    assert!(loads[2].1.contains("cdn-a.example"), "back on the first: {loads:?}");
    assert_eq!(loads[2].2.as_deref(), Some("600"));
    let said = switches(&events);
    assert!(!said.iter().any(|s| matches!(s, SourceSwitch::Landed { .. })), "{said:?}");
    let Some(SourceSwitch::Failed { to: failed, at, text, .. }) = said.last() else {
        panic!("{said:?}")
    };
    assert_eq!((failed, *at), (&to, 600.0));
    assert_eq!(
        *text,
        kaeri_model::Msg::PlayerPanelSwitchFailed {
            source: "kodama".into(),
            current: "yamabiko".into()
        }
    );
    assert_eq!(ending(&events), Some(Ending::Complete { next: None }));
}

#[tokio::test]
async fn another_stream_of_the_release_is_tried_before_going_back() {
    use super::super::switch::SwitchNews;
    use kaeri_model::playback::SourceSwitch;

    let to = kodama_release();
    let found =
        vec![from("kodama", "cdn-b.example", 1080), from("kodama", "cdn-c.example", 720)];
    let news = vec![SwitchNews::Finding(to.clone()), SwitchNews::Found(to.clone(), found)];
    let files = vec![no_frame(), taking_over(600.0)];
    let (rig, events) =
        switched(news, |s| matches!(s, SourceSwitch::Landed { .. }), Vec::new(), files, &[1])
            .await;

    let loads = loads(&rig.opener.calls());
    assert_eq!(loads.len(), 3, "{loads:?}");
    assert!(loads[2].1.contains("cdn-c.example"), "{loads:?}");
    assert_eq!(loads[2].2.as_deref(), Some("600"));
    let said = switches(&events);
    assert_eq!(said.last(), Some(&SourceSwitch::Landed { to, at: 600.0 }), "{said:?}");
    assert!(!said.iter().any(|s| matches!(s, SourceSwitch::Failed { .. })), "{said:?}");
}

#[tokio::test]
async fn a_release_that_cannot_be_found_leaves_the_episode_playing() {
    use super::super::switch::SwitchNews;
    use kaeri_model::playback::SourceSwitch;

    let to = kodama_release();
    let why = kaeri_model::Msg::verbatim("kodama has no episode 1.");
    let news =
        vec![SwitchNews::Finding(to.clone()), SwitchNews::Failed(to.clone(), why.clone())];
    let after = vec![at_second(601.0), PlaybackEvent::Ended { complete: true }];
    let (rig, events) =
        switched(news, |s| matches!(s, SourceSwitch::Failed { .. }), after, Vec::new(), &[])
            .await;

    assert_eq!(loads(&rig.opener.calls()).len(), 1, "nothing else loaded");
    let text = kaeri_model::Msg::PlayerPanelSwitchFailed {
        source: "kodama".into(),
        current: "yamabiko".into(),
    };
    assert_eq!(
        switches(&events),
        [
            SourceSwitch::Finding { to: to.clone() },
            SourceSwitch::Failed { to, at: 600.0, text, reason: Some(why) },
        ]
    );
    assert_eq!(ending(&events), Some(Ending::Complete { next: None }));
}

#[tokio::test]
async fn a_stream_picked_from_the_menu_that_shows_no_frame_goes_back() {
    use kaeri_model::playback::SourceSwitch;

    let picked = [
        plays(0.0, 3),
        vec![PlaybackEvent::Script(ScriptEvent::Choose(kaeri_playback::Choice::Source(
            "1".into(),
        )))],
    ]
    .concat();
    let broke = vec![PlaybackEvent::Loaded, PlaybackEvent::Ended { complete: false }];
    let rig = failing_rig(vec![picked, broke, taking_over(2.0)], &[1]);
    let streams =
        vec![from("yamabiko", "cdn-a.example", 1080), from("kodama", "cdn-b.example", 720)];
    let events = rig.play_all(streams, context("1", None), settings()).await;

    let hosts: Vec<String> = loads(&rig.opener.calls()).into_iter().map(|l| l.1).collect();
    assert_eq!(hosts.len(), 3, "{hosts:?}");
    assert!(hosts[2].contains("cdn-a.example"), "back on the first: {hosts:?}");
    let said = switches(&events);
    assert!(matches!(said.first(), Some(SourceSwitch::Loading { .. })), "{said:?}");
    assert!(matches!(said.last(), Some(SourceSwitch::Failed { .. })), "{said:?}");
    assert_eq!(ending(&events), Some(Ending::Complete { next: None }));
}

#[tokio::test]
async fn a_switch_picked_while_another_loads_goes_back_to_what_last_played() {
    use kaeri_model::playback::SourceSwitch;

    let choose = |stream: &str| {
        PlaybackEvent::Script(ScriptEvent::Choose(kaeri_playback::Choice::Source(
            stream.into(),
        )))
    };
    // Stream 1 is picked and, before it shows a frame, stream 2; that shows none either.
    let picked = [plays(0.0, 3), vec![choose("1")]].concat();
    let loading = vec![PlaybackEvent::Replaced, PlaybackEvent::Loaded, choose("2")];
    let broke = vec![PlaybackEvent::Loaded, PlaybackEvent::Ended { complete: false }];
    let rig = failing_rig(vec![picked, loading, broke, taking_over(2.0)], &[2]);
    let streams = vec![
        from("yamabiko", "cdn-a.example", 1080),
        from("kodama", "cdn-b.example", 720),
        from("kodama", "cdn-c.example", 720),
    ];
    let events = rig.play_all(streams, context("1", None), settings()).await;

    let hosts: Vec<String> = loads(&rig.opener.calls()).into_iter().map(|l| l.1).collect();
    assert_eq!(hosts.len(), 4, "{hosts:?}");
    assert!(hosts[3].contains("cdn-a.example"), "back on the one that played: {hosts:?}");
    let said = switches(&events);
    assert!(matches!(said.last(), Some(SourceSwitch::Failed { .. })), "{said:?}");
}

#[tokio::test]
async fn a_stream_of_another_source_taking_over_says_the_episode_plays_from_it() {
    use kaeri_model::playback::{SourceSwitch, SwitchTo};

    let (_, events) = choices_then(vec![PlaybackEvent::Ended { complete: false }], &[0]).await;

    // Not a switch anyone asked for, so nothing is held: only where the episode plays now.
    let kodama = SwitchTo {
        provider_id: "kodama".into(),
        name: "kodama".into(),
        stream: Some("1".into()),
        ..SwitchTo::default()
    };
    assert_eq!(switches(&events), [SourceSwitch::Landed { to: kodama, at: 612.0 }]);
}

#[tokio::test]
async fn a_start_whose_first_source_shows_no_video_says_the_source_that_played() {
    use kaeri_model::playback::{SourceSwitch, SwitchTo};

    let nothing = vec![PlaybackEvent::Loaded, PlaybackEvent::Ended { complete: false }];
    let rig = failing_rig(vec![nothing, taking_over(0.0)], &[0]);
    let streams =
        vec![from("yamabiko", "cdn-a.example", 1080), from("kodama", "cdn-b.example", 1080)];
    let events = rig.play_all(streams, context("1", None), settings()).await;

    // The start named yamabiko; kodama is what played.
    let kodama = SwitchTo {
        provider_id: "kodama".into(),
        name: "kodama".into(),
        stream: Some("1".into()),
        ..SwitchTo::default()
    };
    assert_eq!(switches(&events), [SourceSwitch::Landed { to: kodama, at: 0.0 }]);
}

#[tokio::test]
async fn a_start_on_the_source_it_named_says_no_switch() {
    let rig = failing_rig(vec![taking_over(0.0)], &[]);
    let streams =
        vec![from("yamabiko", "cdn-a.example", 1080), from("kodama", "cdn-b.example", 1080)];
    let events = rig.play_all(streams, context("1", None), settings()).await;
    assert!(switches(&events).is_empty(), "{:?}", switches(&events));
}

#[tokio::test]
async fn the_other_version_plays_from_the_playhead_in_the_same_playback() {
    use super::super::switch::SwitchNews;
    use kaeri_model::playback::SourceSwitch;

    let found = vec![from("kodama", "cdn-b.example", 1080)];
    let news = vec![SwitchNews::Finding(dubbed()), SwitchNews::Found(dubbed(), found)];
    let next = [vec![PlaybackEvent::Replaced], taking_over(600.0)].concat();
    let (rig, events) = switched(
        news,
        |s| matches!(s, SourceSwitch::Landed { .. }),
        Vec::new(),
        vec![next],
        &[],
    )
    .await;

    // Found while the episode played on, then loaded where it was, in the same window.
    let calls = rig.opener.calls();
    let loads = loads(&calls);
    assert_eq!(loads.len(), 2, "{calls:#?}");
    assert!(loads[1].1.contains("cdn-b.example"), "{loads:?}");
    assert_eq!(loads[1].2.as_deref(), Some("600"));
    assert_eq!(calls.iter().filter(|c| matches!(c, Call::Open { .. })).count(), 1);
    // The source is named once it is found.
    assert_eq!(
        switches(&events),
        [
            SourceSwitch::Finding { to: dubbed() },
            SourceSwitch::Loading { to: dubbed_from_kodama(), at: 600.0 },
            SourceSwitch::Landed { to: dubbed_from_kodama(), at: 600.0 },
        ]
    );
    // The menus say dub, with the dub's stream alone, and the notice says so as it lands.
    let menus = last_menus(&calls);
    assert_eq!(menus.translation.current, "dub");
    let listed: Vec<_> = menus.sources.iter().map(|s| s.label.as_str()).collect();
    assert_eq!(listed, ["kodama"]);
    assert_eq!(toasts(&events), ["Audio is now dubbed."]);
    let ended = events.iter().filter(|e| matches!(e, Event::PlaybackEnded { .. })).count();
    assert_eq!(ended, 1, "the playback ends once, at the end of the episode");
}

#[tokio::test]
async fn the_other_version_that_cannot_be_found_leaves_the_episode_playing() {
    use super::super::switch::SwitchNews;
    use kaeri_model::playback::SourceSwitch;

    let why = kaeri_model::Msg::verbatim("No source has episode 1 dubbed.");
    let news = vec![SwitchNews::Finding(dubbed()), SwitchNews::Failed(dubbed(), why.clone())];
    let after = vec![at_second(601.0), PlaybackEvent::Ended { complete: true }];
    let (rig, events) =
        switched(news, |s| matches!(s, SourceSwitch::Failed { .. }), after, Vec::new(), &[])
            .await;

    assert_eq!(loads(&rig.opener.calls()).len(), 1, "nothing else loaded");
    let text = kaeri_model::Msg::PlayerPanelDubFailed { episode: "1".into() };
    assert_eq!(
        switches(&events),
        [
            SourceSwitch::Finding { to: dubbed() },
            SourceSwitch::Failed { to: dubbed(), at: 600.0, text, reason: Some(why) },
        ]
    );
    assert!(toasts(&events).is_empty(), "{:?}", toasts(&events));
    assert_eq!(ending(&events), Some(Ending::Complete { next: None }));
}

#[tokio::test]
async fn the_other_version_that_shows_no_frame_goes_back_to_the_one_playing() {
    use super::super::switch::SwitchNews;
    use kaeri_model::playback::SourceSwitch;

    let found = vec![from("kodama", "cdn-b.example", 1080)];
    let news = vec![SwitchNews::Finding(dubbed()), SwitchNews::Found(dubbed(), found)];
    let files = vec![no_frame(), taking_over(600.0)];
    let (rig, events) =
        switched(news, |s| matches!(s, SourceSwitch::Failed { .. }), Vec::new(), files, &[1])
            .await;

    let calls = rig.opener.calls();
    let loads = loads(&calls);
    assert_eq!(loads.len(), 3, "{loads:?}");
    assert!(loads[2].1.contains("cdn-a.example"), "back on the first: {loads:?}");
    let said = switches(&events);
    let Some(SourceSwitch::Failed { to, at, text, .. }) = said.last() else {
        panic!("{said:?}")
    };
    assert_eq!((to, *at), (&dubbed_from_kodama(), 600.0));
    assert_eq!(*text, kaeri_model::Msg::PlayerPanelDubFailed { episode: "1".into() });
    assert_eq!(last_menus(&calls).translation.current, "sub");
    assert!(toasts(&events).is_empty(), "{:?}", toasts(&events));
}

/// The room's cues wait for the file: a pause or a seek sent to a player that hasn't loaded its
/// file fails there ("That didn't work"), and the file's own start would undo it.
#[tokio::test]
async fn the_rooms_cues_wait_until_the_file_has_loaded() {
    use crate::playback::seat::{PartyHub, SeatCue, SeatMessage};

    let hub = PartyHub::default();
    let mut room = hub.open();
    let rig = Rig::new(vec![Vec::new()]);
    let settings = PlaySettings { party: hub.clone(), ..settings() };
    let paused =
        |calls: &[Call]| calls.contains(&Call::Set { property: "pause", value: json!(true) });
    let driving = async {
        let Some(SeatMessage::Seated(cues)) = room.recv().await else { panic!("no seat") };
        cues.send(SeatCue::Pause(true)).unwrap();
        cues.send(SeatCue::Seek { to: 35.0, cue: None }).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        assert!(!paused(&rig.opener.calls()), "{:#?}", rig.opener.calls());
        let window = rig.opener.window().expect("a window is open");
        window.send(PlaybackEvent::Loaded).unwrap();
        for _ in 0..200 {
            if paused(&rig.opener.calls()) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let calls = rig.opener.calls();
        assert!(paused(&calls), "{calls:#?}");
        assert!(calls.contains(&Call::Seek { seconds: 35.0, absolute: true }), "{calls:#?}");
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
    };
    let _ = tokio::join!(
        rig.play(stream(StreamKind::Mp4), context("1", Some("2")), settings),
        driving
    );
}

/// The room hears when its seek has landed (Ready with the wait's cue, at the first frame there)
/// and when the player stalls mid-episode and plays again.
#[tokio::test]
async fn the_room_hears_ready_for_its_seek_and_a_stall() {
    use crate::playback::seat::{PartyHub, SeatCue, SeatMessage, SeatReport};

    let hub = PartyHub::default();
    let mut room = hub.open();
    let rig = Rig::new(vec![opening(&[])]);
    let settings = PlaySettings { party: hub.clone(), ..settings() };
    let driving = async {
        let Some(SeatMessage::Seated(cues)) = room.recv().await else { panic!("no seat") };
        let window = rig.opener.window().expect("a window is open");
        window
            .send(PlaybackEvent::Progress { position: 1.0, duration: Some(RUNTIME) })
            .unwrap();
        cues.send(SeatCue::Seek { to: 35.0, cue: Some(7) }).unwrap();
        for _ in 0..200 {
            if rig.opener.calls().contains(&Call::Seek { seconds: 35.0, absolute: true }) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        window.send(PlaybackEvent::Seeking(true)).unwrap();
        window.send(PlaybackEvent::Seeking(false)).unwrap();
        window.send(PlaybackEvent::Buffering(true)).unwrap();
        window.send(PlaybackEvent::Buffering(false)).unwrap();
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
        let mut reports = Vec::new();
        while let Some(message) = room.recv().await {
            if let SeatMessage::Report(report) = message {
                let ended = matches!(report, SeatReport::Ended { .. });
                reports.push(report);
                if ended {
                    break;
                }
            }
        }
        reports
    };
    let (_, reports) = tokio::join!(
        rig.play(stream(StreamKind::Mp4), context("1", Some("2")), settings),
        driving
    );
    let ready = reports.iter().position(|r| *r == SeatReport::Ready { cue: Some(7) });
    let stalled = reports.iter().position(|r| *r == SeatReport::Stalled(true));
    let again = reports.iter().position(|r| *r == SeatReport::Stalled(false));
    assert!(ready.is_some() && stalled > ready && again > stalled, "{reports:?}");
}

/// In a room, personal auto-skip stays off: the skip would be taken for the viewer's own seek
/// and move everyone past the opening.
#[tokio::test]
async fn in_a_room_personal_auto_skip_stays_off() {
    use crate::playback::seat::{PartyHub, SeatMessage};

    let hub = PartyHub::default();
    let mut room = hub.open();
    let rig = Rig::new(vec![opening(&[("Opening", 0.0), ("Part A", 30.0)])]);
    let settings = PlaySettings { party: hub.clone(), auto_skip: true, ..settings() };
    let driving = async {
        let Some(SeatMessage::Seated(cues)) = room.recv().await else { panic!("no seat") };
        let window = rig.opener.window().expect("a window is open");
        for position in [1.0, 2.0, 3.0, 4.0, 5.0] {
            window.send(PlaybackEvent::Progress { position, duration: Some(RUNTIME) }).unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
        drop(cues);
    };
    let _ = tokio::join!(
        rig.play(stream(StreamKind::Mp4), context("1", Some("2")), settings),
        driving
    );
    let calls = rig.opener.calls();
    assert!(!calls.iter().any(|c| matches!(c, Call::Seek { .. })), "{calls:#?}");
}

/// A room's seek that lands without the player saying it is seeking (inside what it holds)
/// leaves nothing armed: the viewer's own seek after it is still theirs.
#[tokio::test]
async fn a_seek_the_room_cued_that_landed_quietly_never_swallows_the_viewers() {
    use crate::playback::seat::{PartyHub, SeatCue, SeatMessage, SeatReport};

    let hub = PartyHub::default();
    let mut room = hub.open();
    let rig = Rig::new(vec![opening(&[])]);
    let settings = PlaySettings { party: hub.clone(), ..settings() };
    let driving = async {
        let Some(SeatMessage::Seated(cues)) = room.recv().await else { panic!("no seat") };
        let window = rig.opener.window().expect("a window is open");
        let at = |position| PlaybackEvent::Progress { position, duration: Some(RUNTIME) };
        window.send(at(1.0)).unwrap();
        cues.send(SeatCue::Seek { to: 35.0, cue: Some(7) }).unwrap();
        for _ in 0..200 {
            if rig.opener.calls().contains(&Call::Seek { seconds: 35.0, absolute: true }) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        // Landed in what it held: no `seeking`, just the new place.
        let mut pos = 35.0;
        for _ in 0..14 {
            window.send(at(pos)).unwrap();
            pos += 0.25;
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        // The viewer's own seek, said by the player.
        window.send(PlaybackEvent::Seeking(true)).unwrap();
        window.send(at(60.0)).unwrap();
        window.send(PlaybackEvent::Seeking(false)).unwrap();
        for i in 1..6 {
            window.send(at(60.0 + f64::from(i) * 0.25)).unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
        let mut reports = Vec::new();
        while let Some(message) = room.recv().await {
            if let SeatMessage::Report(report) = message {
                let ended = matches!(report, SeatReport::Ended { .. });
                reports.push(report);
                if ended {
                    break;
                }
            }
        }
        reports
    };
    let (_, reports) = tokio::join!(
        rig.play(stream(StreamKind::Mp4), context("1", Some("2")), settings),
        driving
    );
    assert!(
        reports.iter().any(|r| matches!(r, SeatReport::Sample { seeked: true, .. })),
        "{reports:?}"
    );
}

/// A short file looping (or restarting at its end) says `seeking` with no room cue behind it:
/// never the viewer's seek (Android's paused scene, "You jumped from 0:12 to 0:07").
#[tokio::test]
async fn a_file_looping_at_its_end_is_never_the_viewers_seek() {
    use crate::playback::seat::{PartyHub, SeatCue, SeatMessage, SeatReport};

    let hub = PartyHub::default();
    let mut room = hub.open();
    let rig = Rig::new(vec![opening(&[])]);
    let settings = PlaySettings { party: hub.clone(), auto_next: false, ..settings() };
    let driving = async {
        let Some(SeatMessage::Seated(cues)) = room.recv().await else { panic!("no seat") };
        let window = rig.opener.window().expect("a window is open");
        let at = |position| PlaybackEvent::Progress { position, duration: Some(RUNTIME) };
        window.send(at(100.0)).unwrap();
        cues.send(SeatCue::Pause(false)).unwrap();
        // Past the opening, playing to the file's end.
        let mut pos = 100.0;
        while pos < RUNTIME - 0.5 {
            window.send(at(pos)).unwrap();
            pos += 1.25;
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        // It loops: back to the start, said as a seek.
        window.send(PlaybackEvent::Seeking(true)).unwrap();
        window.send(at(0.1)).unwrap();
        window.send(PlaybackEvent::Seeking(false)).unwrap();
        for i in 1..6 {
            window.send(at(0.1 + f64::from(i) * 0.25)).unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
        let mut reports = Vec::new();
        while let Some(message) = room.recv().await {
            if let SeatMessage::Report(report) = message {
                let ended = matches!(report, SeatReport::Ended { .. });
                reports.push(report);
                if ended {
                    break;
                }
            }
        }
        reports
    };
    let (_, reports) = tokio::join!(
        rig.play(stream(StreamKind::Mp4), context("1", Some("2")), settings),
        driving
    );
    assert!(
        !reports.iter().any(|r| matches!(r, SeatReport::Sample { seeked: true, .. })),
        "{reports:?}"
    );
}

/// Reports of `room` until the playback ends.
async fn reports_until_ended(
    room: &mut tokio::sync::mpsc::UnboundedReceiver<crate::playback::seat::SeatMessage>,
) -> Vec<crate::playback::seat::SeatReport> {
    use crate::playback::seat::{SeatMessage, SeatReport};
    let mut reports = Vec::new();
    while let Some(message) = room.recv().await {
        if let SeatMessage::Report(report) = message {
            let ended = matches!(report, SeatReport::Ended { .. });
            reports.push(report);
            if ended {
                break;
            }
        }
    }
    reports
}

/// Neon: a room's seek that lands at once in what a paused player holds says no `seeking` and
/// no further place, so the cue stayed armed and took the viewer's own seek for the room's.
#[tokio::test]
async fn a_seek_the_room_cued_that_landed_while_paused_never_swallows_the_viewers() {
    use crate::playback::seat::{PartyHub, SeatCue, SeatMessage, SeatReport};

    let hub = PartyHub::default();
    let mut room = hub.open();
    let rig = Rig::new(vec![opening(&[])]);
    let settings = PlaySettings { party: hub.clone(), ..settings() };
    let driving = async {
        let Some(SeatMessage::Seated(cues)) = room.recv().await else { panic!("no seat") };
        let window = rig.opener.window().expect("a window is open");
        let at = |position| PlaybackEvent::Progress { position, duration: Some(RUNTIME) };
        for position in [1.0, 1.25, 1.5] {
            window.send(at(position)).unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        cues.send(SeatCue::Pause(true)).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        window.send(PlaybackEvent::Paused(true)).unwrap();
        cues.send(SeatCue::Seek { to: 35.0, cue: None }).unwrap();
        for _ in 0..200 {
            if rig.opener.calls().contains(&Call::Seek { seconds: 35.0, absolute: true }) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        // Landed in what it held, paused: one place, then nothing.
        window.send(at(35.0)).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(3_500)).await;
        // The viewer's own seek, still paused.
        window.send(PlaybackEvent::Seeking(true)).unwrap();
        window.send(at(60.0)).unwrap();
        window.send(PlaybackEvent::Seeking(false)).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(1_200)).await;
        window.send(at(60.0)).unwrap();
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
        let reports = reports_until_ended(&mut room).await;
        drop(cues);
        reports
    };
    let (_, reports) = tokio::join!(
        rig.play(stream(StreamKind::Mp4), context("1", Some("2")), settings),
        driving
    );
    assert!(
        reports.iter().any(|r| matches!(r, SeatReport::Sample { seeked: true, .. })),
        "{reports:?}"
    );
}

/// Session (Linux, real relays): the viewer's seek from the app's controls came within 10 s of a
/// seek the room cued that the player never said `seeking` for, so it was taken for the room's
/// and the room pulled the player back. The controls' word is the viewer's, whatever follows.
#[tokio::test]
async fn a_seek_from_the_controls_soon_after_a_cued_one_is_the_viewers() {
    use crate::playback::seat::{PartyHub, SeatCue, SeatMessage, SeatReport};

    let hub = PartyHub::default();
    let mut room = hub.open();
    let rig = Rig::new(vec![opening(&[])]);
    let settings = PlaySettings { party: hub.clone(), ..settings() };
    let (controls, commands) = mpsc::unbounded_channel::<PlayerCommand>();
    let driving = async {
        let Some(SeatMessage::Seated(cues)) = room.recv().await else { panic!("no seat") };
        let window = rig.opener.window().expect("a window is open");
        let at = |position| PlaybackEvent::Progress { position, duration: Some(RUNTIME) };
        let mut pos = 1.0;
        for _ in 0..4 {
            window.send(at(pos)).unwrap();
            pos += 0.25;
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        cues.send(SeatCue::Seek { to: 35.0, cue: None }).unwrap();
        for _ in 0..200 {
            if rig.opener.calls().contains(&Call::Seek { seconds: 35.0, absolute: true }) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        // The cued seek is still under way, unsaid, when the viewer seeks with the controls.
        controls.send(PlayerCommand::SeekTo(60.0)).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        window.send(PlaybackEvent::Seeking(true)).unwrap();
        window.send(at(60.0)).unwrap();
        window.send(PlaybackEvent::Seeking(false)).unwrap();
        for i in 1..6 {
            window.send(at(60.0 + f64::from(i) * 0.25)).unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
        let reports = reports_until_ended(&mut room).await;
        drop(cues);
        drop(controls);
        reports
    };
    let (_, reports) = tokio::join!(
        rig.play_steered(
            vec![stream(StreamKind::Mp4)],
            context("1", Some("2")),
            settings,
            commands
        ),
        driving
    );
    assert!(
        reports.iter().any(|r| matches!(r, SeatReport::Sample { seeked: true, .. })),
        "{reports:?}"
    );
}

/// Neon: a pause the room cued, with the player's word of the play before it still on its way,
/// took both for the viewer's presses.
#[tokio::test]
async fn a_late_word_of_the_play_before_a_cued_pause_is_never_the_viewers_press() {
    use crate::playback::seat::{PartyHub, SeatCue, SeatMessage, SeatReport};

    let hub = PartyHub::default();
    let mut room = hub.open();
    let rig = Rig::new(vec![opening(&[])]);
    let settings = PlaySettings { party: hub.clone(), ..settings() };
    let driving = async {
        let Some(SeatMessage::Seated(cues)) = room.recv().await else { panic!("no seat") };
        let window = rig.opener.window().expect("a window is open");
        let at = |position| PlaybackEvent::Progress { position, duration: Some(RUNTIME) };
        for position in [1.0, 1.25, 1.5] {
            window.send(at(position)).unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        cues.send(SeatCue::Pause(true)).unwrap();
        for _ in 0..200 {
            let pause = Call::Set { property: "pause", value: json!(true) };
            if rig.opener.calls().contains(&pause) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        window.send(PlaybackEvent::Paused(false)).unwrap();
        window.send(PlaybackEvent::Paused(true)).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
        let reports = reports_until_ended(&mut room).await;
        drop(cues);
        reports
    };
    let (_, reports) = tokio::join!(
        rig.play(stream(StreamKind::Mp4), context("1", Some("2")), settings),
        driving
    );
    assert!(
        !reports.iter().any(|r| matches!(r, SeatReport::Sample { pressed: true, .. })),
        "{reports:?}"
    );
}

/// Session F109 (a): the room's wait paused the player and played it again 33 ms later, both
/// cued before the player's echo of the first. The play cue found the player still playing and
/// forgot the pause: both echoes went out as the viewer's presses, Playheads to every seat,
/// whose own players did the same, a storm. Each cued state's echo is the room's; the viewer's
/// own press after them is still theirs.
#[tokio::test]
async fn a_pause_and_play_cued_before_either_echo_are_never_the_viewers_presses() {
    use crate::playback::seat::{PartyHub, SeatCue, SeatMessage, SeatReport};

    let hub = PartyHub::default();
    let mut room = hub.open();
    let rig = Rig::new(vec![opening(&[])]);
    let settings = PlaySettings { party: hub.clone(), ..settings() };
    let driving = async {
        let Some(SeatMessage::Seated(cues)) = room.recv().await else { panic!("no seat") };
        let window = rig.opener.window().expect("a window is open");
        let at = |position| PlaybackEvent::Progress { position, duration: Some(RUNTIME) };
        for position in [1.0, 1.25, 1.5] {
            window.send(at(position)).unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let told = |pause: bool| {
            let calls = rig.opener.calls();
            let call = Call::Set { property: "pause", value: json!(pause) };
            calls.iter().filter(|c| **c == call).count()
        };
        let wait_for = |pause: bool, n: usize| async move {
            for _ in 0..200 {
                if told(pause) >= n {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            panic!("the player was never told pause={pause}");
        };
        let (pauses_told, plays_told) = (told(true), told(false));
        cues.send(SeatCue::Pause(true)).unwrap();
        wait_for(true, pauses_told + 1).await;
        cues.send(SeatCue::Pause(false)).unwrap();
        wait_for(false, plays_told + 1).await;
        // The player's echoes of both come after.
        window.send(PlaybackEvent::Paused(true)).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        window.send(PlaybackEvent::Paused(false)).unwrap();
        for position in [1.75, 2.0, 2.25] {
            window.send(at(position)).unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        // Then the viewer pauses, theirs.
        window.send(PlaybackEvent::Paused(true)).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
        let reports = reports_until_ended(&mut room).await;
        drop(cues);
        reports
    };
    let (_, reports) = tokio::join!(
        rig.play(stream(StreamKind::Mp4), context("1", Some("2")), settings),
        driving
    );
    let presses: Vec<_> = reports
        .iter()
        .filter_map(|r| match r {
            SeatReport::Sample { pressed: true, paused, .. } => Some(*paused),
            _ => None,
        })
        .collect();
    assert_eq!(presses, [true], "only the viewer's own pause: {reports:?}");
}

/// Session F109, t1's scrub during a wait: a player that says "playing" again while it plays
/// (asked to play when it already was, or unasked) changed nothing; the seat took it for the
/// viewer's press, and that sample, heard just after the room's wait paused it, played the room
/// on without the member it waited for.
#[tokio::test]
async fn a_pause_the_player_says_again_unchanged_is_never_the_viewers_press() {
    use crate::playback::seat::{PartyHub, SeatMessage, SeatReport};

    let hub = PartyHub::default();
    let mut room = hub.open();
    let rig = Rig::new(vec![opening(&[])]);
    let settings = PlaySettings { party: hub.clone(), ..settings() };
    let driving = async {
        let Some(SeatMessage::Seated(cues)) = room.recv().await else { panic!("no seat") };
        let window = rig.opener.window().expect("a window is open");
        let at = |position| PlaybackEvent::Progress { position, duration: Some(RUNTIME) };
        for position in [1.0, 1.25, 1.5] {
            window.send(at(position)).unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        // Playing, it says it plays, twice.
        for _ in 0..2 {
            window.send(PlaybackEvent::Paused(false)).unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        }
        for position in [1.75, 2.0, 2.25] {
            window.send(at(position)).unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        // Then the viewer pauses, theirs.
        window.send(PlaybackEvent::Paused(true)).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
        let reports = reports_until_ended(&mut room).await;
        drop(cues);
        reports
    };
    let (_, reports) = tokio::join!(
        rig.play(stream(StreamKind::Mp4), context("1", Some("2")), settings),
        driving
    );
    let presses: Vec<_> = reports
        .iter()
        .filter_map(|r| match r {
            SeatReport::Sample { pressed: true, paused, .. } => Some(*paused),
            _ => None,
        })
        .collect();
    assert_eq!(presses, [true], "only the viewer's own pause: {reports:?}");
}

/// A player seated before its first frame that the room never cues (opened at the room's place):
/// a seek `after_ms` past its first frame, and whether the seat heard it as the viewer's.
async fn seek_in_an_uncued_seat(after_ms: u64) -> bool {
    seek_in_a_seat(after_ms, false).await
}

/// As [`seek_in_an_uncued_seat`]; with `noticed`, the room's first cue, a notice, reaches the
/// player just before the viewer seeks.
async fn seek_in_a_seat(after_ms: u64, noticed: bool) -> bool {
    use crate::playback::seat::{PartyHub, SeatCue, SeatMessage, SeatReport};

    let hub = PartyHub::default();
    let mut room = hub.open();
    let rig = Rig::new(vec![opening(&[])]);
    let settings = PlaySettings { party: hub.clone(), ..settings() };
    let driving = async {
        let Some(SeatMessage::Seated(cues)) = room.recv().await else { panic!("no seat") };
        let window = rig.opener.window().expect("a window is open");
        let at = |position| PlaybackEvent::Progress { position, duration: Some(RUNTIME) };
        let mut pos = 80.0;
        window.send(at(pos)).unwrap();
        let first = tokio::time::Instant::now();
        while first.elapsed() < std::time::Duration::from_millis(after_ms) {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            pos += 0.25;
            window.send(at(pos)).unwrap();
        }
        if noticed {
            cues.send(SeatCue::Notice("Mika joined".into())).unwrap();
            until_called(&rig, |c| {
                matches!(c, Call::Overlay(Overlay::Toast { text, .. }) if text == "Mika joined")
            })
            .await;
        }
        window.send(PlaybackEvent::Seeking(true)).unwrap();
        window.send(at(20.0)).unwrap();
        window.send(PlaybackEvent::Seeking(false)).unwrap();
        for i in 1..6 {
            window.send(at(20.0 + f64::from(i) * 0.25)).unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
        let reports = reports_until_ended(&mut room).await;
        drop(cues);
        reports
    };
    let (_, reports) = tokio::join!(
        rig.play(stream(StreamKind::Mp4), context("1", Some("2")), settings),
        driving
    );
    reports.iter().any(|r| matches!(r, SeatReport::Sample { seeked: true, .. }))
}

/// Session F22 (Android): a room player reopened from the bar, seated before its first frame and
/// never cued, took every viewer seek for drift and was pulled back. Played past its opening, the
/// viewer's seek is theirs; a seek in its first moments is still its own opening.
#[tokio::test]
async fn an_uncued_seat_takes_the_viewers_seek_once_past_its_opening() {
    assert!(seek_in_an_uncued_seat(4_000).await, "4 s after the first frame");
    assert!(!seek_in_an_uncued_seat(500).await, "in the opening");
}

/// Neon 8: a player done opening was opened again by the room's first cue, a chat line or a
/// notice minutes in, and the viewer's seek just after it was taken for the player's own.
#[tokio::test]
async fn a_first_cue_after_the_opening_never_opens_the_player_again() {
    assert!(seek_in_a_seat(4_000, true).await);
}

/// Neon: a room started from a player a minute into the episode took the viewer's seek in its
/// first 3 s for the player's own opening.
#[tokio::test]
async fn a_room_started_from_a_playing_player_takes_the_viewers_seek_at_once() {
    use crate::playback::seat::{PartyHub, SeatCue, SeatMessage, SeatReport};

    let hub = PartyHub::default();
    let rig = Rig::new(vec![opening(&[])]);
    let settings = PlaySettings { party: hub.clone(), ..settings() };
    let driving = async {
        for _ in 0..200 {
            if rig.opener.window().is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let window = rig.opener.window().expect("a window is open");
        let at = |position| PlaybackEvent::Progress { position, duration: Some(RUNTIME) };
        for position in [60.0, 60.25, 60.5] {
            window.send(at(position)).unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        // Watch together, from here.
        let mut room = hub.open();
        let Some(SeatMessage::Seated(cues)) = room.recv().await else { panic!("no seat") };
        cues.send(SeatCue::Pause(false)).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        window.send(PlaybackEvent::Seeking(true)).unwrap();
        window.send(at(55.0)).unwrap();
        window.send(PlaybackEvent::Seeking(false)).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(1_200)).await;
        window.send(at(56.0)).unwrap();
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
        let reports = reports_until_ended(&mut room).await;
        drop(cues);
        reports
    };
    let (_, reports) = tokio::join!(
        rig.play(stream(StreamKind::Mp4), context("1", Some("2")), settings),
        driving
    );
    assert!(
        reports.iter().any(|r| matches!(r, SeatReport::Sample { seeked: true, .. })),
        "{reports:?}"
    );
}

/// Until the player was told the speed `rate`, or 2 s: whether it was.
async fn told_speed(rig: &Rig, rate: f64, after: usize) -> bool {
    let told = |calls: &[Call]| {
        calls[after.min(calls.len())..]
            .contains(&Call::Set { property: "speed", value: json!(rate) })
    };
    for _ in 0..200 {
        if told(&rig.opener.calls()) {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    told(&rig.opener.calls())
}

/// Neon 6c: a player the room had sped up played on at 1.05× after the viewer left the room.
#[tokio::test]
async fn a_player_the_room_sped_up_is_at_normal_speed_once_the_room_is_gone() {
    use crate::playback::seat::{PartyHub, SeatCue, SeatMessage};

    let hub = PartyHub::default();
    let mut room = hub.open();
    let rig = Rig::new(vec![opening(&[])]);
    let settings = PlaySettings { party: hub.clone(), ..settings() };
    let driving = async {
        let Some(SeatMessage::Seated(cues)) = room.recv().await else { panic!("no seat") };
        let window = rig.opener.window().expect("a window is open");
        window
            .send(PlaybackEvent::Progress { position: 10.0, duration: Some(RUNTIME) })
            .unwrap();
        cues.send(SeatCue::Speed(1.05)).unwrap();
        assert!(told_speed(&rig, 1.05, 0).await, "{:#?}", rig.opener.calls());
        let after = rig.opener.calls().len();
        // The viewer leaves: the room's end of the seat goes.
        drop(cues);
        let normal = told_speed(&rig, 1.0, after).await;
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
        normal
    };
    let (_, normal) = tokio::join!(
        rig.play(stream(StreamKind::Mp4), context("1", Some("2")), settings),
        driving
    );
    assert!(normal, "{:#?}", rig.opener.calls());
}

/// Neon 6b: the room's speed stayed with the window into the next file, another episode
/// played from its sources while the room was on.
#[tokio::test]
async fn the_rooms_speed_never_carries_into_the_next_file_in_the_window() {
    use crate::playback::seat::{PartyHub, SeatCue, SeatMessage};
    use kaeri_model::playback::Successor;

    let hub = PartyHub::default();
    let mut room = hub.open();
    let rig = Rig::new(vec![opening(&[]), opening(&[])]);
    let settings = || PlaySettings { party: hub.clone(), ..settings() };
    let (controls, commands) = mpsc::unbounded_channel::<PlayerCommand>();
    let first = async {
        let Some(SeatMessage::Seated(cues)) = room.recv().await else { panic!("no seat") };
        let window = rig.opener.window().expect("a window is open");
        window
            .send(PlaybackEvent::Progress { position: 10.0, duration: Some(RUNTIME) })
            .unwrap();
        cues.send(SeatCue::Speed(1.05)).unwrap();
        assert!(told_speed(&rig, 1.05, 0).await, "{:#?}", rig.opener.calls());
        controls
            .send(PlayerCommand::Handover(Successor {
                id: AnilistId::new(900_001),
                title: "Stardust Wayfarer".into(),
                episode: "4".into(),
                translation: kaeri_core::media::Translation::Sub,
                cover_url: None,
                banner_url: None,
            }))
            .unwrap();
        cues
    };
    let (_, cues) = tokio::join!(
        rig.play_steered(
            vec![stream(StreamKind::Mp4)],
            context("1", Some("2")),
            settings(),
            commands
        ),
        first
    );
    let second = async {
        // What the first file still said comes first.
        let _cues = loop {
            match room.recv().await {
                Some(SeatMessage::Seated(cues)) => break cues,
                Some(_) => {}
                None => panic!("no seat"),
            }
        };
        let calls = rig.opener.calls();
        let loaded = calls.iter().rposition(|c| matches!(c, Call::Load { .. })).unwrap_or(0);
        let normal = told_speed(&rig, 1.0, loaded).await;
        let window = rig.opener.window().expect("a window is open");
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
        normal
    };
    let (_, normal) =
        tokio::join!(rig.play(stream(StreamKind::Mp4), context("4", None), settings()), second);
    drop(cues);
    let calls = rig.opener.calls();
    assert_eq!(
        calls.iter().filter(|c| matches!(c, Call::Open { .. })).count(),
        1,
        "one window"
    );
    assert!(normal, "{calls:#?}");
}

#[tokio::test]
async fn a_file_playing_before_the_older_renderers_display_never_gets_artcnn() {
    // F91-order: Linux reports its monitor when it knows it, and a file can be playing by then.
    // Chosen for an unknown display, it got Natural's ArtCNN, and mpv aborted the app before the
    // display said which renderer draws. The player says so as it is made, with no size yet.
    let dir = tempfile::tempdir().unwrap();
    let display = |width, height| PlaybackEvent::Display {
        width,
        height,
        compute: true,
        refresh_hz: None,
        edr_headroom: None,
        software: false,
        older_renderer: true,
    };
    let mut file = vec![display(0, 0)];
    let mut opened = opening(&[]);
    opened.pop();
    file.extend(opened);
    file.extend([
        params(P480, "yuv420p"),
        display(1920, 1080),
        PlaybackEvent::Ended { complete: true },
    ]);
    let rig = Rig::new(vec![file]);
    let settings = PlaySettings { shader_dir: Some(dir.path().to_owned()), ..settings() };
    rig.play(stream(StreamKind::Mp4), context("1", None), settings).await;

    let calls = rig.opener.calls();
    let names = |paths: &[String]| -> Vec<String> {
        paths.iter().filter_map(|p| p.rsplit(['/', '\\']).next().map(str::to_owned)).collect()
    };
    let chains: Vec<Vec<String>> = calls
        .iter()
        .filter_map(|c| match c {
            Call::Shaders(paths) => Some(names(paths)),
            _ => None,
        })
        .collect();
    assert!(!chains.is_empty(), "no chain at all");
    for chain in &chains {
        assert!(!chain.iter().any(|n| n.contains("ArtCNN")), "{chains:?}");
    }
}

/// F78b: AniSD refused in an earlier window, a new one runs C4F16 on its SD file, and Stats for
/// nerds named AniSD anyway: it chose without the refused set the chain is chosen with. It names
/// the chain that runs.
#[tokio::test]
async fn stats_never_name_a_shader_the_renderer_refused() {
    use kaeri_model::hosted::PlayerStats;

    let dir = tempfile::tempdir().unwrap();
    let opened = || {
        let mut file = opening(&[]);
        *file.last_mut().expect("the opening ends on the display") = display(true);
        file
    };
    let mut first = opened();
    first.extend([
        params(P480, "yuv420p"),
        PlaybackEvent::HookDisabled("ArtCNN C4F32 (Conv2D-1-ReLU)".into()),
        PlaybackEvent::Ended { complete: true },
    ]);
    let rig = Rig::new(vec![first, opened()]);
    let settings = || PlaySettings { shader_dir: Some(dir.path().to_owned()), ..settings() };
    rig.play(stream(StreamKind::Mp4), context("1", None), settings()).await;

    let (controls, commands) = mpsc::unbounded_channel::<PlayerCommand>();
    let upscaling = |call: &Call| match call {
        Call::Overlay(Overlay::Stats(PlayerStats { rows, .. })) => {
            rows.iter().find(|r| r.label == "Upscaling").map(|r| r.value.clone())
        }
        _ => None,
    };
    let driving = async {
        // The second playback's load: the first's is in the calls already.
        for _ in 0..500 {
            let loads =
                rig.opener.calls().iter().filter(|c| matches!(c, Call::Load { .. })).count();
            if loads >= 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let window = rig.opener.window().expect("a window is open");
        window.send(params(P480, "yuv420p")).unwrap();
        window
            .send(PlaybackEvent::Progress { position: 5.0, duration: Some(RUNTIME) })
            .unwrap();
        controls.send(PlayerCommand::Stats(true)).unwrap();
        until_called(&rig, |call| upscaling(call).is_some()).await;
        window.send(PlaybackEvent::Ended { complete: false }).unwrap();
    };
    tokio::join!(
        rig.play_steered(
            vec![stream(StreamKind::Mp4)],
            context("2", None),
            settings(),
            commands
        ),
        driving
    );
    let said: Vec<String> = rig.opener.calls().iter().filter_map(upscaling).collect();
    assert!(!said.is_empty(), "no Upscaling row");
    for value in &said {
        assert!(!value.contains("AniSD"), "Stats name the refused AniSD: {said:?}");
    }
    assert!(said.iter().any(|v| v.contains("C4F16")), "{said:?}");
}

/// The next episode's file as a window that played another reports it: the last positions of
/// the file it played arrive after the new playback took the window and before the new file
/// loads, then the new file plays `to` seconds in and is left there.
fn rolled_into(stale_at: f64, to: u32) -> Vec<PlaybackEvent> {
    let mut events = vec![
        PlaybackEvent::Progress { position: stale_at, duration: Some(RUNTIME) },
        PlaybackEvent::Progress { position: stale_at + 0.04, duration: Some(RUNTIME) },
        PlaybackEvent::Replaced,
    ];
    events.extend(opening(&[]));
    events.extend(
        (0..=to).map(|s| PlaybackEvent::Progress {
            position: f64::from(s),
            duration: Some(RUNTIME),
        }),
    );
    events.push(PlaybackEvent::Ended { complete: false });
    events
}

/// What `episode` of the test show has written down: each row's position and whether it
/// finished the episode.
fn rows(rig: &Rig, episode: &str) -> Vec<(f64, bool)> {
    rig.store
        .events_for(AnilistId::new(900_001), 1000)
        .unwrap()
        .into_iter()
        .filter(|e| e.episode == episode)
        .map(|e| (e.position_secs, e.completed))
        .collect()
}

#[tokio::test]
async fn an_episode_rolled_on_at_the_end_starts_unwatched_where_its_own_file_starts() {
    let rig = Rig::new(vec![file(&[], (1920, 1080)), rolled_into(119.5, 40)]);
    let first = rig.play(stream(StreamKind::Mp4), context("1", Some("2")), settings()).await;
    assert_eq!(ending(&first), Some(Ending::Complete { next: Some("2".into()) }));

    rig.play(stream(StreamKind::Mp4), context("2", None), settings()).await;
    let completed = rig.store.completed_episodes(AnilistId::new(900_001)).unwrap();
    assert_eq!(completed, ["1"], "episode 2 was left 40 s in: {:?}", rows(&rig, "2"));
    let two = rows(&rig, "2");
    assert!(two.iter().all(|(at, _)| *at <= 40.0), "episode 1's place written as 2's: {two:?}");
}

#[tokio::test]
async fn an_episode_picked_in_the_player_starts_unwatched_where_its_own_file_starts() {
    use kaeri_model::playback::Successor;
    // Episode 1 plays to 93 % and is left there for 2: Next, Up next, the Episodes panel and a
    // party's roll all hand the window over the same way.
    let mut one = opening(&[]);
    one.extend(
        (0..=111).map(|s| PlaybackEvent::Progress {
            position: f64::from(s),
            duration: Some(RUNTIME),
        }),
    );
    let rig = Rig::new(vec![one, rolled_into(111.0, 40)]);
    let (controls, commands) = mpsc::unbounded_channel::<PlayerCommand>();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let playing = rig.play_heard(
        vec![stream(StreamKind::Mp4)],
        context("1", Some("2")),
        settings(),
        commands,
        tx,
    );
    let driving = async {
        until_called(&rig, |call| *call == Call::Overlay(Overlay::Playing)).await;
        // Once the tracker has the file where it was left.
        while let Some(event) = rx.recv().await {
            if matches!(event, Event::Playback { position, .. } if position >= 111.0) {
                break;
            }
        }
        controls
            .send(PlayerCommand::Handover(Successor {
                id: AnilistId::new(900_001),
                title: "Stardust Wayfarer".into(),
                episode: "2".into(),
                translation: Translation::Sub,
                cover_url: None,
                banner_url: None,
            }))
            .unwrap();
    };
    tokio::join!(playing, driving);
    assert_eq!(rig.store.completed_episodes(AnilistId::new(900_001)).unwrap(), ["1"]);

    rig.play(stream(StreamKind::Mp4), context("2", None), settings()).await;
    let calls = rig.opener.calls();
    assert_eq!(
        calls.iter().filter(|c| matches!(c, Call::Open { .. })).count(),
        1,
        "one window"
    );
    let completed = rig.store.completed_episodes(AnilistId::new(900_001)).unwrap();
    assert_eq!(completed, ["1"], "episode 2 was left 40 s in: {:?}", rows(&rig, "2"));
    let two = rows(&rig, "2");
    assert!(two.iter().all(|(at, _)| *at <= 40.0), "episode 1's place written as 2's: {two:?}");
}

#[tokio::test]
async fn another_stream_for_the_same_episode_takes_no_position_from_the_one_it_replaced() {
    // A stream that breaks off at 600 s is replaced in the same window. A report the window
    // made before the new stream loaded, as a front end's player can still be sending when the
    // next file is asked for, is the old file's and must not finish the episode.
    let mut broke = opening(&[]);
    broke.extend((0..=60).map(|s| at_second(f64::from(s) * 10.0)));
    broke.push(PlaybackEvent::Ended { complete: false });
    let mut next = vec![at_second(1400.0)];
    next.extend(opening(&[]));
    next.extend((600..=605).map(|s| at_second(f64::from(s))));
    next.push(PlaybackEvent::Ended { complete: false });
    let rig = failing_rig(vec![broke, next], &[0]);
    let streams =
        vec![from("yamabiko", "cdn-a.example", 1080), from("kodama", "cdn-b.example", 1080)];
    rig.play_all(streams, context("1", None), settings()).await;
    assert_eq!(
        loads(&rig.opener.calls()).len(),
        2,
        "the other stream loads in the same window"
    );
    assert!(
        rig.store.completed_episodes(AnilistId::new(900_001)).unwrap().is_empty(),
        "{:?}",
        rows(&rig, "1")
    );
}
