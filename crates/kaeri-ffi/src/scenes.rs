//! The engine started on a scene: the test kit's fixtures with a history already in the
//! database, and the fake AniList answering at the real time, for the Apple app's Fixtures build
//! to show its screens filled.

use std::sync::Arc;

use kaeri_core::media::{Episode, MediaFormat, SearchHit, Translation};
use kaeri_core::stream::{Stream, StreamKind};
use kaeri_engine::clock::Clock;
use kaeri_meta::Media;
use kaeri_model::Msg;
use kaeri_providers::{MockProvider, ProviderRegistry};
use kaeri_store::Store;
use kaeri_testkit::books as scene_books;
use kaeri_testkit::{
    Failure, FakeAniList, Operation,
    fixtures::{self, AIRING, AIRING_NO_MAL, FINISHED, ONA},
    home_world::{HomeClock, HomeWorld},
    seed, sources,
};
use kaeri_track::secret::{Backend, TokenStore};

use crate::{
    engine::{FfiEngine, Opened, RemoteHome, runtime},
    host::{Adapter, FfiHost},
    start::{FfiDirs, FfiError, FfiStart, SecretsMode},
    testing,
};

/// What a scene puts in the database before the engine starts on it.
///
/// Every scene's fake AniList also has the test kit's long franchise
/// ([`fixtures::LONG_FRANCHISE_SEASONS`], twelve seasons of Cloudcutter Airship) and the short one
/// ([`fixtures::FRANCHISE_SEASONS`], five seasons of Lantern Wood), in no list, search or
/// schedule: their pages open by id.
///
/// With the environment variable [`HOME_WORLD_VAR`] set to `1` when a scene starts, the scene
/// has Home's world too ([`HomeWorld`], ids 950001 to 950036): invented titles dated by the
/// scene's clock, fourteen of them airing this season, so This season, Airing today, Search,
/// Seasonal and the Calendar have a season's worth whatever the date. The signed-in scenes with
/// a history ([`Self::Watching`], its kin and [`Self::Suggested`]) also have the world's
/// history: four shows finished here and Completed on the list, The Forest Courier last, three
/// caught up and Watching, and two on Planning. None of it is in Continue, so Home's shelves
/// fill as the design board draws them and Continue is as it was. It is for Home's shots: the
/// caught-up shows and what airs today change the new-episode notices and the widgets' record,
/// which the apps' tests read from the scenes as they are without it.
///
/// With the environment variable `KAERI_FIXTURES_CATALOGUE` set to `1` when a scene starts,
/// eight more invented titles ([`fixtures::catalogue_titles`], ids 900101 to 900108) join the
/// six in Search and browse, for a grid of fourteen: no scene's own data changes, and with the
/// variable unset or anything else the six-title world is exactly as it was.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiScene {
    /// Nothing: a first launch, as [`FfiEngine::start_testing`] starts.
    Fresh,
    /// Signed in to the fake AniList, whose library then fills the Library, and four titles
    /// under way, newest first, as Continue shows them:
    ///
    /// - Hoshikuzu no Tabibito, episodes 1 to 6 watched and episode 7 left at 10:06 of 24:00;
    /// - Hagane no Niwashi, episode 1 watched and episode 2 left at 13:30 of 18:00;
    /// - Kumo no Ue no Toshokan, episodes 1 to 3 watched, so episode 4 is next;
    /// - Natsukaze Relay, episodes 1 to 7 watched, and episode 8 out since 19 hours ago.
    Watching,
    /// [`Self::Watching`] with no source set up: every title's episodes come from AniList's own
    /// data, marked so, and a page offers to add a source in place of Play.
    Sourceless,
    /// A scene that plays: Hoshikuzu no Tabibito's episodes 1 to 6 watched, so Continue starts
    /// episode 7, and every episode of every title streams `media`, a local file or URL the
    /// app's own player can open (the test kit's own clip is a lavfi source, which the app's
    /// libmpv has no device for). Skipping the opening is off, so the skip is offered rather
    /// than taken, unless the config says otherwise. An address ending `.m3u8` is a web stream:
    /// HLS behind a referer lock, as provider CDNs have them, which goes through the engine's
    /// stream proxy with its header ([`SCENE_REFERER`]).
    Playing { media: String },
    /// [`Self::Playing`], with skip times the viewer marked on episode 7, `length_secs` long as
    /// `media` is: a recap from 0:00 to 0:08 and an opening from 0:10 to 0:40. The seek line
    /// marks them as yours and Skip recap, then Skip opening, are offered as each comes.
    SkipMarked { media: String, length_secs: u32 },
    /// [`Self::Playing`] for switching what plays from the player's panel. Episode 7 starts from
    /// `media` on the fixture source, named Lantern Index here, which also lists two releases of
    /// it, one subtitled by Lamplight Subs and one by Ember Subs. A second source, Harbor Index,
    /// lists a release by Harbor Subs and has the episode in the dub, which the fixture source
    /// does not. A third, Driftwood Subs, lists only that group's release and is named for it,
    /// so a switch to it is named by a group. Every stream but the first comes slowly from loopback ([`slow::serve`]), so the
    /// starting screen shows while each switch opens its file.
    Switching { media: String },
    /// [`Self::Playing`], with six more sources after the fixture one, in this order, for the
    /// player panel's Sources tab while it loads. Each matches Hoshikuzu no Tabibito at once and
    /// then takes its time over episode 7's releases, from when the tab asks
    /// ([`SOURCES_LOADING_TIMES`]):
    ///
    /// - Home server lists one release at 0.45 s, inside the panel's silent 600 ms;
    /// - Media folder cannot tell which title it is, at 1.3 s;
    /// - Example index lists five releases at 2.4 s;
    /// - Second example takes too long: its plugin call times out at 20 s;
    /// - Archive example answers with an error at 6.2 s;
    /// - Old example is switched off and never asked.
    ///
    /// Every release plays `media`, as the fixture source does.
    SourcesLoading { media: String },
    /// [`Self::Watching`], with every episode streaming `media` as [`Self::Playing`]'s do: a TV
    /// on a fixture resumes episode 7 at once from a file it can seek, where the test kit's clip
    /// is a test pattern mpv must play through to the resume point.
    WatchingMedia { media: String },
    /// [`Self::Watching`] with a second source ahead of the fixture one, Hotaru Open Archive,
    /// which lists four titles for Hoshikuzu no Tabibito and is sure of none: two could be it
    /// and two are ruled out, one by its year and one by its format. So its page asks for the
    /// match. A search there for "Stardust Wayfarer" finds the show itself, whose episodes play,
    /// and its specials, ruled out. Every other title it has nothing for, so the fixture source
    /// answers for them as in [`Self::Watching`].
    Unsure,
    /// Home's second spotlight case: signed in, every episode of Hoshikuzu no Tabibito watched
    /// and nothing under way, so Continue is empty and the spotlight is from Up next for you.
    /// With the Home world on, that is The Ice Knight Season 2, a new season airing now of a
    /// show finished here.
    Suggested,
    /// Signed out, with one show in Continue: Natsukaze Relay's episodes 1 to 7 watched and
    /// episode 8 out, the spotlight's first case. Once episode 8 is watched or marked so, the
    /// show is caught up and the spotlight turns to the popular pick: the change from the first
    /// case to the third, with Continue at one and then at none.
    OneLeft,
    /// [`Self::Watching`] for Search's extras. Cards say what is known of their dubs: Hoshikuzu no
    /// Tabibito "Dub 8", Natsukaze Relay "Dub" with no count, and the rest nothing. A source that
    /// can search for dubs, Tsuki Dub Catalogue, lists Hoshikuzu no Tabibito in the dub with eight
    /// episodes, so a search for it asks, finds that and says "Dub 8". Surprise me has the
    /// fixtures to pick from, and the long franchise's table is long enough for ranges.
    Browsing,
    /// Signed in, with fifteen shows under way, each stopped part way into episode 1, so
    /// Continue shows twelve with View all and its count.
    ContinueFull,
    /// Signed in with nothing watched, and the one source has none of the titles: every title
    /// Home asks after is not found in your sources, and its main action is Add to Planning.
    NotFound,
    /// [`Self::Watching`] with AniList slow for everything but the queue's own titles: each of
    /// Home's discovery requests is answered after [`SLOW_ANSWER`], so the local sections show
    /// at once, the placeholders come in and the activity line after them.
    Slow,
    /// [`Self::Watching`] with AniList failing everything but the queue's own titles and their
    /// broadcasts: Continue shows, the discovery shelves are left out and one notice says so.
    Failed,
    /// [`Self::Sourceless`] with the viewer's licensed services chosen: Lantern Library, which
    /// AniList lists for Hoshikuzu no Tabibito. Its page is the licensed-service case where the
    /// title does not play here and the main action is Watch on Lantern Library, and the Licensed
    /// services page has one service ticked and the rest to choose.
    Licensed,
    /// [`Self::Watching`] with one Jellyfin server saved, Mika's Jellyfin: two libraries, the
    /// anime one read, three series and two of them matched. The Media servers page has its row,
    /// and the server is a source in the chain.
    Servers,
    /// [`Self::Watching`] with one folder added, Media: matched series, ones that need a look
    /// (Hoshikuzu Tabibito S2 1080p, 12 files, a 71% best guess), ones not matched (Hoshikage
    /// Home Movies, 8 files), and a file with no episode number waiting for Set episode
    /// (extras/Making of.mkv). The Your media page has its three lists.
    Library,
    /// [`Self::Library`] and [`Self::Servers`] together, mid-work: the folder's row says
    /// "Matching · 31 of 58 series · Waiting for AniList · 12 s", Mika's Jellyfin says "Matching ·
    /// 12 of 84 series", a second server, Studio server, has signed this device out, with Sign in
    /// again, and a third, Attic server, says "Not answering · last seen" two hours before the
    /// scene's now. Check this server's data is [`testing_certificate_check`].
    SourcesBusy,
    /// [`Self::Library`] and [`Self::Servers`] together, with Lantern Library chosen as a licensed
    /// service, for Search's Available filter. A result's line ends "In your library" for
    /// Stardust Wayfarer (the folder comes before the server), "On Mika's Jellyfin" for The
    /// Library Above the Clouds and "On Lantern Library" for Stardust Wayfarer Season 2. Plays here
    /// keeps to the first two, and On your services to the titles Lantern Library carries.
    Available,
    /// [`Self::Watching`] with three rooms kept, as Together shows them: Natsukaze
    /// Relay's with two friends an hour ago, Stardust Wayfarer's with one a day ago, and
    /// Cloudcutter Airship's alone a week ago. The room itself is staged with
    /// [`FfiEngine::start_fake_room`].
    Together,
    /// Nothing watched and offline from the start: the fake AniList hangs up on every request
    /// and the engine is told the path is offline, whatever the host says, so Home has nothing
    /// saved to show. [`FfiEngine::testing_set_offline`] does the same to any other scene once
    /// Home has loaded, for the offline line over what it last loaded.
    Offline,
    /// [`Self::Watching`], and the viewer has just opened a magnet link of their own,
    /// [`FIXTURE_OPENED_LINK`]: once the engine has started it answers with
    /// `Event::LinkOpened`, its guess Hoshikuzu no Tabibito, episode 3, for the confirm step
    /// ("Is this…?" with Change and Play without tracking). Torrent playback is off, as it is in
    /// every scene, so the step offers to turn it on in place of Play.
    LinkOpened,
    /// A first launch with the demo as the only source: Home's spotlight offers the demo, and
    /// Sources lists it with About the demo.
    DemoOnly,
    /// [`Self::DemoOnly`] after part 1 was played: the spotlight is gone, Continue holds the
    /// demo, and Home ends as a user with only the demo would.
    DemoPlayed,
    /// The fixture source beside the demo, as after adding a source with the demo still on.
    DemoAndStore,
    /// No source at all and the demo taken out, so Sources offers Add the demo.
    DemoRemoved,
    /// [`Self::Watching`] with a styled look: larger serif yellow subtitles on a plate, styled
    /// subtitles restyled.
    SubtitleStyled,
    /// A first launch with crash reports off, as they are until turned on.
    CrashOff,
    /// Crash reports on, with one saved report in the list, a crash in the player, and three
    /// playbacks in the player log.
    CrashSaved,
    /// Crash reports on, turned on a day ago. The app offers its system's own records from the
    /// week before; the scene has none of its own.
    CrashHeld,
    /// [`Self::Fresh`] with a plugin store, Hilltop Plugins, served on loopback and joined as its
    /// owner, for the owner screens' invite links:
    ///
    /// - Book club, a link that works five times for 30 days, used by Alex and Kim;
    /// - Sam, a link that works once for seven days, not used yet;
    /// - in the ended group, Rin, used up, and Film night, cancelled after Jo joined with it.
    ///
    /// The members are the owner, Alex, Kim, Rin and Jo.
    StoreOwner,
    /// [`Self::Fresh`] with the same store, not joined: [`FfiEngine::testing_store_invite`] is
    /// the Book club link, used once so far, for the join sheet with its name field.
    StoreInvited,
    /// [`Self::Watching`] with sync set up: this device is Kim's iPhone, the group holds the
    /// Living room TV as well, heard from two minutes ago, the folder is `Shared/Kaeri`, and one
    /// note says a watch of Hoshikuzu no Tabibito episode 3 was kept although the iPhone marked
    /// it unwatched. No folder is behind it; the engine runs no pass.
    SyncOn,
    /// [`Self::Watching`] with sync on nearby only: this device is Kim's iPhone, paired with the
    /// Living room TV (signed in to AniList), heard from five minutes ago. No cloud folder, so no
    /// recovery key.
    SyncNearby,
    /// [`Self::Watching`] syncing through Google Drive, signed in as kim@mail.example: this
    /// device is Kim's iPhone, the group holds Kim's MacBook Air, and the recovery key was made
    /// three days ago and can be shown again.
    SyncCloud,
    /// [`Self::Watching`] on a TV (start it with `FfiPlatform::AndroidTv`): this device is the
    /// Living room TV, paired with Kim's iPhone, which syncs through Dropbox and holds the
    /// sign-in the TV can use. The TV has no folder yet.
    SyncTvPhoneSignIn,
    /// [`Self::Watching`] with sync off, signed in to Google Drive as kim@mail.example, whose
    /// folder holds another group of two devices: choosing Google Drive in Add a cloud folder
    /// asks for its recovery key (two devices), and Start over without the key clears the
    /// folder and shows a new key. The clearing and set-up steps each hold 1.5 s.
    SyncOtherGroup,
    /// [`Self::SyncOtherGroup`], where starting over finds Google Drive out of reach.
    SyncOtherGroupOffline,
    /// [`Self::SyncOtherGroup`], where Google Drive refuses to delete the old history.
    SyncOtherGroupRefused,
    /// [`Self::SyncCloud`] after another device started sync over in Google Drive: the cloud
    /// row says so with Enter new key, and there is no recovery key row.
    SyncStartedOver,
    /// [`Self::Watching`] on a TV (start it with `FfiPlatform::AndroidTv`): the Living room TV,
    /// syncing through Google Drive, after another device started sync over there.
    SyncTvStartedOver,
    /// [`Self::Watching`] with three profiles: Alex, who is in use and whose data this is,
    /// Kim, and Sam, a kids profile. Kim's and Sam's start empty.
    Profiles,
    /// [`Self::Watching`] with the people the viewer follows on AniList
    /// ([`fixtures::following`]): ten on Stardust Wayfarer, whose page shows five and Show all
    /// 10, four of them on episode 8 for a row of three pictures and a count, and five on the
    /// airing title. Every other title has nobody, so its page leaves the section out.
    Following,
    /// [`Self::Following`] with AniList slow to answer a title page, after
    /// [`FOLLOWING_SLOW_ANSWER`]: the placeholders show, then the people take their place.
    FollowingSlow,
    /// Reading on, a first launch: Watch, read or both is asked on page 2 of the first run,
    /// nothing chosen.
    ReadingFirstRun,
    /// Reading on after an update: the config is there and has no answer, so one sheet over
    /// Home asks, with Watch chosen.
    ReadingUpdateSheet,
    /// Reading on, this device set to Watch, and the account set to Read by Kim's iPad: the
    /// question says so, with Read chosen.
    ReadingJoinAsk,
    /// Reading on and set to Both, with reading history: The Lantern Ferry (manga, a:900301)
    /// chapter 13 at page 9 of 20 after 1 to 12 read, and The Glass Orchard (novel, a:900302)
    /// part way into chapter 3 after 1 and 2. Manga read most, light novels next, a webtoon
    /// on Reading: Home's discovery fills all eight rows, Because you finished and More Slice
    /// of Life among them. The engine answers Home with its empty shape until the catalogue
    /// lands.
    ReadingHome,
    /// [`Self::ReadingHome`] with the manga's series choices: right to left, kept for the
    /// series, and chapter 7 bookmarked.
    ReadingSeries,
    /// [`Self::ReadingHome`] for a right-to-left manga in the reader.
    ReaderMangaRtl,
    /// [`Self::ReadingHome`] with a strip series, Paper Kites Over Juniper Row (a:900303), set
    /// to strip and part way down chapter 2.
    ReaderStrip,
    /// [`Self::ReadingHome`] for the novel in the reader, at its place in chapter 3.
    ReaderNovel,
    /// [`Self::ReadingHome`] with keeping chapters ready on and the Downloads screen filled:
    /// the manga's chapter 14 downloaded, 15 downloading (6 of 20 pages) and 16 and 17 queued,
    /// all three kept ready, the novel's chapter 4 downloaded, and the strip's chapter 2 failed
    /// for being offline. The queue stays as seeded, the engine fetching nothing by itself.
    ReadingDownloads,
    /// [`Self::ReadingHome`] with the manga read further on Kim's iPad a minute ago: chapter 14
    /// at page 5, for "Moved to where you were on Kim's iPad".
    ReaderMoved,
    /// [`Self::ReadingHome`] with the manga a long series: 120 chapters listed, 1 to 59 read and
    /// chapter 60 at page 9 of 20, so the chapter lists open with their place in the middle.
    ReaderLong,
    /// Reading on and set to Read with nothing added and the reading demo on: the demo is the
    /// only thing to read, as after a first run that added no source.
    ReadingDemo,
    /// [`Self::ReadingHome`] with a second source, Northwind, a book server that never answers a
    /// search: reading's Search gives its row placeholders, then after fifteen seconds "Northwind
    /// didn't answer." with "No answer in 15 s." and Try again, while Folders answers as before.
    ReadingSourceFailed,
    /// [`Self::ReadingHome`] with AniList failing every reading request beyond what the device
    /// kept: Home's discovery rows leave and one notice says so, and reading's Search says
    /// AniList didn't answer while the sources are still asked.
    ReadingAnilistFailed,
    /// Reading on and set to Read, e-ink on and the screen in greys.
    EinkGrey,
    /// Reading on and set to Read, e-ink on and the screen unsure: "Is this a colour screen?"
    /// still to ask.
    EinkKaleidoUnsure,
    /// [`Self::EinkGrey`] with the history and the long manga of [`Self::ReaderLong`].
    EinkLong,
    /// Reading as release builds have it: off, whatever the start says, with Both kept from a
    /// Fixtures build. The medium is Watch and every reading command is refused.
    ReadingDark,
    /// Signed in, with Kumo no Ue no Toshokan's episodes 1 to 5 watched and episode 6 aired
    /// [`MISSING_AIRED_AGO`] seconds before the scene's now, which no source lists yet: its page
    /// says the episode aired and offers Check again and Play episode 5. The fixture source lists
    /// episode 6 from its third listing of the show on, each listing after the first taking
    /// [`MISSING_CHECK_TAKES`], so the first Check again shows Checking and comes back empty and
    /// the second finds it. A second source, Yamabiko, lists episodes 1 to 4, and a third, Minato,
    /// finds no match, for the lines in Source for this title.
    MissingEpisode,
}

/// How long before [`FfiScene::MissingEpisode`]'s now its missing episode aired: 25 minutes.
pub const MISSING_AIRED_AGO: i64 = 25 * 60;
/// How long each check of [`FfiScene::MissingEpisode`]'s fixture source takes after the first:
/// past the 600 ms an app waits before it shows Checking.
pub const MISSING_CHECK_TAKES: std::time::Duration = std::time::Duration::from_millis(1_400);

/// The works the reading scenes use, made up like every fixture.
pub const READING_MANGA: &str = "a:900301";
pub const READING_NOVEL: &str = "a:900302";
pub const READING_STRIP: &str = "a:900303";

/// The works' series as their generated books are kept.
const MANGA_SERIES: scene_books::Series = scene_books::Series {
    id: "fixture-lantern-ferry",
    work: READING_MANGA,
    name: "The Lantern Ferry",
    medium: "manga",
    format: "MANGA",
    origin: Some("JP"),
};
const NOVEL_SERIES: scene_books::Series = scene_books::Series {
    id: "fixture-glass-orchard",
    work: READING_NOVEL,
    name: "The Glass Orchard",
    medium: "novel",
    format: "NOVEL",
    origin: Some("JP"),
};
const STRIP_SERIES: scene_books::Series = scene_books::Series {
    id: "fixture-paper-kites",
    work: READING_STRIP,
    name: "Paper Kites Over Juniper Row",
    medium: "manga",
    format: "MANGA",
    origin: Some("KR"),
};

/// The magnet link [`FfiScene::LinkOpened`] opens: a made-up info hash whose name is
/// `Hoshikuzu no Tabibito - 03 [1080p].mkv`. No swarm has it.
pub const FIXTURE_OPENED_LINK: &str = "magnet:?xt=urn:btih:5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e\
&dn=Hoshikuzu%20no%20Tabibito%20-%2003%20%5B1080p%5D.mkv";

/// [`FIXTURE_OPENED_LINK`], for a Fixtures build to open again, as its Open link or file item
/// does with a link pasted.
///
/// Only in a build with the `testing` feature, which an app never turns on.
#[uniffi::export]
pub fn fixture_opened_link() -> String {
    FIXTURE_OPENED_LINK.to_owned()
}

/// The environment variable that puts Home's world in a scene: see [`FfiScene`].
pub const HOME_WORLD_VAR: &str = "KAERI_FIXTURES_HOME_WORLD";

/// Whether the environment asks for Home's world.
fn home_world_asked() -> bool {
    std::env::var(HOME_WORLD_VAR).is_ok_and(|v| v == "1")
}

/// The environment variable that gives Stardust Wayfarer (900001) the long made-up English title
/// [`LONG_SHOW`] when a scene starts, for the rooms' and players' long-title shots. Unset or
/// anything but `1`, the title is as it was.
pub const LONG_SHOW_VAR: &str = "KAERI_FIXTURES_LONG_SHOW";

/// The long title [`LONG_SHOW_VAR`] gives Stardust Wayfarer: 58 characters, all made up.
pub const LONG_SHOW: &str = "Stardust Wayfarer and the Lanterns of the Far Northern Sea";

/// The environment variable that stops the engine's clock at a moment, in seconds since the Unix
/// epoch, when a scene starts: for recording the apps' scenes, which must come out the same on
/// every run, whatever the day. The recorder sets it; the apps' Fixtures builds do not.
pub const SCENES_AT_VAR: &str = "KAERI_SCENES_AT";

/// The moment the environment stops the clock at, if it does.
fn scenes_at() -> Option<i64> {
    std::env::var(SCENES_AT_VAR).ok()?.trim().parse().ok().filter(|at| *at > 0)
}

/// The environment variable that holds the scene's made-up waits at a moment, in seconds from
/// when the scene starts (`4`, `0.3`): a still shot of what shows that long in, taken at once
/// and the same on every run. See [`kaeri_providers::still`], and `testing_still_clock_hold`,
/// which an app calls for its own launch argument.
pub const STILL_AT_VAR: &str = "KAERI_STILL_AT";

/// The moment the environment holds the scene's waits at, if it does.
fn still_at() -> Option<std::time::Duration> {
    parse_still_at(&std::env::var(STILL_AT_VAR).ok()?)
}

/// Seconds, as `KAERI_STILL_AT` and the apps' launch arguments say them.
pub(crate) fn parse_still_at(seconds: &str) -> Option<std::time::Duration> {
    let seconds: f64 = seconds.trim().parse().ok()?;
    (seconds.is_finite() && seconds >= 0.0).then(|| std::time::Duration::from_secs_f64(seconds))
}

/// What Check this server shows for a made-up server at home whose certificate this device
/// does not trust: the host, the address to pass back with Allow this certificate, and the
/// fingerprint in groups of four. For the apps' fixture shots of that step, which no scene can
/// reach without a server on the network. Only in a build with the `testing` feature.
#[uniffi::export]
pub fn testing_certificate_check() -> kaeri_model::servers::CertificateCheck {
    // Made up, in the shape the engine sends: SHA-256 as upper-case hex.
    let fingerprint = "3F9A61C4E07B2D58A1F6093CB7E4D2096A5C18F3B04E7D92C6A13F58E9B0274D";
    kaeri_model::servers::CertificateCheck {
        host: "jellyfin.mika.example".into(),
        address: "https://jellyfin.mika.example".into(),
        groups: fingerprint
            .as_bytes()
            .chunks(4)
            .map(|c| String::from_utf8_lossy(c).into_owned())
            .collect(),
        fingerprint: fingerprint.into(),
    }
}

/// How long [`FfiScene::Slow`]'s fake AniList holds each of Home's discovery answers: past the
/// four seconds after which Home's activity line shows, within the five the engine's client
/// waits for an answer.
pub const SLOW_ANSWER: std::time::Duration = std::time::Duration::from_millis(4_500);

/// How long [`FfiScene::FollowingSlow`]'s fake AniList holds a title page: past the 600 ms after
/// which the people's placeholders show, well within the time the client waits.
pub const FOLLOWING_SLOW_ANSWER: std::time::Duration = std::time::Duration::from_millis(2_000);

/// What Home asks AniList for beyond its queue's titles and their broadcasts: the season's
/// lists, the genre shelf, recommendations and the season walk. [`FfiScene::Slow`] and
/// [`FfiScene::Failed`] hold these up.
const DISCOVERY: [Operation; 6] = [
    Operation::Browse,
    Operation::Search,
    Operation::Seasonal,
    Operation::Recommended,
    Operation::Relations,
    Operation::Schedule,
];

impl FfiScene {
    /// Whether the scene has the Home world's history and list entries beside its own.
    fn has_world_history(&self) -> bool {
        matches!(
            self,
            Self::Watching
                | Self::Browsing
                | Self::Servers
                | Self::Library
                | Self::SourcesBusy
                | Self::Available
                | Self::WatchingMedia { .. }
                | Self::Sourceless
                | Self::SubtitleStyled
                | Self::Suggested
                | Self::Slow
                | Self::Failed
                | Self::LinkOpened
                | Self::SyncOn
                | Self::SyncNearby
                | Self::SyncCloud
                | Self::SyncTvPhoneSignIn
                | Self::SyncOtherGroup
                | Self::SyncOtherGroupOffline
                | Self::SyncOtherGroupRefused
                | Self::SyncStartedOver
                | Self::SyncTvStartedOver
                | Self::Profiles
                | Self::Following
                | Self::FollowingSlow
        )
    }

    /// Whether the scene starts signed in to the fake AniList.
    fn signed_in(&self) -> bool {
        matches!(
            self,
            Self::Watching
                | Self::MissingEpisode
                | Self::Browsing
                | Self::Servers
                | Self::Library
                | Self::SourcesBusy
                | Self::Available
                | Self::WatchingMedia { .. }
                | Self::Sourceless
                | Self::SubtitleStyled
                | Self::Unsure
                | Self::LinkOpened
                | Self::Suggested
                | Self::ContinueFull
                | Self::NotFound
                | Self::Slow
                | Self::Failed
                | Self::SyncOn
                | Self::SyncNearby
                | Self::SyncCloud
                | Self::SyncTvPhoneSignIn
                | Self::SyncOtherGroup
                | Self::SyncOtherGroupOffline
                | Self::SyncOtherGroupRefused
                | Self::SyncStartedOver
                | Self::SyncTvStartedOver
                | Self::Profiles
                | Self::Following
                | Self::FollowingSlow
        )
    }

    /// How sync stands in the scene, for those that have it on.
    /// Whether the scene turns reading on or off, whatever the start says.
    fn reading(&self) -> Option<bool> {
        match self {
            Self::ReadingFirstRun
            | Self::ReadingUpdateSheet
            | Self::ReadingJoinAsk
            | Self::ReadingHome
            | Self::ReadingSeries
            | Self::ReadingDownloads
            | Self::ReaderMangaRtl
            | Self::ReaderStrip
            | Self::ReaderNovel
            | Self::ReaderMoved
            | Self::ReaderLong
            | Self::EinkLong
            | Self::ReadingDemo
            | Self::ReadingSourceFailed
            | Self::ReadingAnilistFailed
            | Self::EinkGrey
            | Self::EinkKaleidoUnsure => Some(true),
            Self::ReadingDark => Some(false),
            _ => None,
        }
    }

    /// Whether the manga is the long series, its place in the middle.
    fn long(&self) -> bool {
        matches!(self, Self::ReaderLong | Self::EinkLong)
    }

    fn sync(&self) -> Option<kaeri_engine::syncing::FixtureSync> {
        use kaeri_engine::syncing::FixtureSync;
        Some(match self {
            Self::SyncOn => FixtureSync::Folder,
            Self::SyncNearby => FixtureSync::Nearby,
            Self::SyncCloud => FixtureSync::Cloud,
            Self::SyncTvPhoneSignIn => FixtureSync::TvPhoneSignIn,
            Self::SyncOtherGroup => FixtureSync::OtherGroup,
            Self::SyncOtherGroupOffline => FixtureSync::OtherGroupOffline,
            Self::SyncOtherGroupRefused => FixtureSync::OtherGroupRefused,
            Self::SyncStartedOver => FixtureSync::StartedOver,
            Self::SyncTvStartedOver => FixtureSync::TvStartedOver,
            _ => return None,
        })
    }
}

#[uniffi::export]
impl FfiEngine {
    /// [`FfiEngine::start_testing`] on `scene`, with the fake AniList answering at the time
    /// the engine starts rather than the fixtures' own, so that what aired and what airs next
    /// is counted from now, as the engine counts it. `start` is taken as `start_testing` takes
    /// it: tokens are files under `dirs.data` whatever its `secrets` says.
    ///
    /// Only in a build with the `testing` feature, which an app never turns on.
    #[uniffi::constructor(default(start))]
    pub fn start_scene(
        dirs: FfiDirs,
        host: Arc<dyn FfiHost>,
        scene: FfiScene,
        start: FfiStart,
    ) -> Result<Arc<Self>, FfiError> {
        let world = home_world_asked();
        if let Some(at) = scenes_at() {
            kaeri_engine::clock::stop_at(at);
        }
        if let Some(at) = still_at() {
            kaeri_providers::still::hold_from_start(at);
        }
        Self::start_scene_from(dirs, host, scene, &start, Clock::default(), world)
    }
}

impl FfiEngine {
    /// [`FfiEngine::start_scene`] on `clock` rather than the system's own: the scene seeded, and
    /// the fake AniList answering, as of the moment it reads, and today and the week read in its
    /// zone. For a Rust test that reads days in a zone of its own (`Clock::in_zone`), so that its
    /// today and its week come out the same on any date, at any hour and in any zone it runs in;
    /// `testing_advance_clock` moves the clock on. Not in the bindings.
    pub fn start_scene_on(
        dirs: FfiDirs,
        host: Arc<dyn FfiHost>,
        scene: FfiScene,
        clock: Clock,
    ) -> Result<Arc<Self>, FfiError> {
        let world = home_world_asked();
        Self::start_scene_from(dirs, host, scene, &FfiStart::default(), clock, world)
    }

    /// [`FfiEngine::start_scene_on`] with Home's world in the scene, whatever the environment
    /// says: see [`FfiScene`]. For Home's own scene tests. Not in the bindings.
    pub fn start_home_scene_on(
        dirs: FfiDirs,
        host: Arc<dyn FfiHost>,
        scene: FfiScene,
        clock: Clock,
    ) -> Result<Arc<Self>, FfiError> {
        Self::start_scene_from(dirs, host, scene, &FfiStart::default(), clock, true)
    }

    fn start_scene_from(
        dirs: FfiDirs,
        host: Arc<dyn FfiHost>,
        scene: FfiScene,
        start: &FfiStart,
        clock: Clock,
        home_world: bool,
    ) -> Result<Arc<Self>, FfiError> {
        let mut start = start.clone();
        if let Some(reading) = scene.reading() {
            start.reading = reading;
        }
        let start = &start;
        if scene.signed_in() {
            sign_in_config(&dirs)?;
        }
        if matches!(
            scene,
            FfiScene::Playing { .. }
                | FfiScene::SkipMarked { .. }
                | FfiScene::Switching { .. }
                | FfiScene::SourcesLoading { .. }
        ) {
            offer_skips(&dirs)?;
        }
        let now = clock.now();
        scene_config(&dirs, &scene, now)?;
        if scene == FfiScene::Profiles {
            seed_profiles(&dirs, now)?;
        }
        let opened = Opened::open_as(&dirs, start.profile.as_deref())?;
        seed_crashes(&opened.paths.data_dir, &scene, now);
        let world = home_world.then(|| HomeWorld::at(HomeClock::in_zone(now, &clock.zone())));
        seed_scene(&opened.store, &scene, now);
        seed_books(&opened.store, &opened.paths.data_dir, &scene, now);
        if seed::dropped_change_asked() {
            seed::dropped_change(&opened.store, FINISHED, "Stardust Wayfarer", now);
        }
        if let Some(sync) = scene.sync() {
            let tokens =
                TokenStore::with_backend(opened.paths.data_dir.join("tokens"), Backend::File);
            for (id, value) in kaeri_engine::syncing::seed_fixture_as(&opened.store, now, sync)
            {
                tokens.set(id, &value).map_err(|e| {
                    FfiError::engine(Msg::StartFailed { reason: e.to_string() })
                })?;
            }
        }
        if let Some(world) = world.as_ref().filter(|_| scene.has_world_history()) {
            world.seed_history(&opened.store, now);
            library_statuses(&opened.store, world, now);
        }
        if scene.signed_in() {
            // Where the testing engine keeps tokens: files under the data directory.
            TokenStore::with_backend(opened.paths.data_dir.join("tokens"), Backend::File)
                .set("anilist", "fixture-anilist-token")
                .map_err(|e| FfiError::engine(Msg::StartFailed { reason: e.to_string() }))?;
        }
        let host = Adapter::new(host, SecretsMode::Host, &opened.config, &opened.paths)
            .with_page_decoder(start.page_decoder.clone())
            .with_folder_access(start.folder_access.clone())
            .with_cloud_authorizer(start.cloud_authorizer.clone());
        let home = RemoteHome::of(&host, &opened.paths);
        let runtime = runtime()?;
        let started = runtime.block_on(async {
            let server = FakeAniList::start().await;
            server.set_now(now);
            if scene == FfiScene::MissingEpisode {
                // The broadcasts moved back so that episode 6 aired a moment ago, the fake's
                // clock left at now.
                let back = missing_episode_shift();
                server.set_now(now - back);
                server.advance(back);
            }
            // The long franchise beside the six, for a season picker of twelve: a page opens on
            // it by id, as no list has it.
            server.add_titles(fixtures::long_franchise());
            // And two for the episode list's synopses: twelve episodes, and 230 for its ranges.
            server.add_titles(fixtures::synopsis_shows());
            // And the short one, five seasons with a film, an OVA and a web series beside them,
            // for a season row that fits across the page with Related beside it.
            server.add_titles(fixtures::franchise());
            // Home's world: this season's titles, the rest in the browse, and their broadcasts.
            if let Some(world) = &world {
                let (season, rest): (Vec<_>, Vec<_>) = world
                    .titles
                    .iter()
                    .cloned()
                    .partition(|t| world.this_season.iter().any(|id| t["id"] == id.get()));
                server.add_season(season);
                server.add_catalogue(rest);
                server.add_broadcasts(world.broadcasts.iter().copied());
                if scene.has_world_history() {
                    server.add_entries(world.entries.iter().cloned());
                }
            }
            // Eight more titles in the browse, for a grid of fourteen, only when asked for.
            if std::env::var("KAERI_FIXTURES_CATALOGUE").is_ok_and(|v| v == "1") {
                server.add_catalogue(fixtures::catalogue_titles());
            }
            // Stardust Wayfarer under a long title, in place of its own, only when asked for.
            if std::env::var(LONG_SHOW_VAR).is_ok_and(|v| v == "1") {
                server.add_titles(fixtures::retitled(FINISHED, LONG_SHOW));
            }
            match scene {
                FfiScene::Slow => {
                    for operation in DISCOVERY {
                        server.answer_slowly(operation, SLOW_ANSWER);
                    }
                }
                FfiScene::Failed => {
                    for operation in DISCOVERY {
                        server.fail_operation(operation, Failure::Status(500));
                    }
                }
                FfiScene::Following | FfiScene::FollowingSlow => {
                    for id in [fixtures::FINISHED, fixtures::AIRING] {
                        server.set_following(id, fixtures::following(id));
                    }
                    if scene == FfiScene::FollowingSlow {
                        server.answer_slowly(Operation::Detail, FOLLOWING_SLOW_ANSWER);
                    }
                }
                FfiScene::ReadingAnilistFailed => {
                    server.fail_operation(Operation::Books, Failure::Status(500));
                }
                _ => {}
            }
            let provided = world.as_ref().map(HomeWorld::provided).unwrap_or_default();
            let sources = Some(match &scene {
                FfiScene::Switching { media } => {
                    let slow = slow::serve(media.into()).await.map_err(|e| {
                        FfiError::engine(Msg::StartFailed { reason: e.to_string() })
                    })?;
                    switching_sources(&server.art_base(), media, &slow)
                }
                _ => scene_sources(&scene, &server.art_base(), &provided),
            });
            let store_invite = match scene {
                FfiScene::StoreOwner | FfiScene::StoreInvited => Some(
                    stores::serve(&opened, scene == FfiScene::StoreOwner)
                        .await
                        .map_err(|e| FfiError::engine(Msg::StartFailed { reason: e }))?,
                ),
                _ => None,
            };
            let testing = testing::Testing::new(server, clock);
            if let Some(link) = store_invite {
                let _ = testing.store_invite.set(link);
            }
            let mut options = testing::options(opened, &testing, start, sources)?;
            if scene == FfiScene::ReadingSourceFailed {
                options.book_source = Some(Arc::new(Northwind::new()));
            }
            Ok::<_, FfiError>((Self::launch(options, host).await?, testing))
        });
        let engine = match started {
            Ok((started, testing)) => {
                Self::hold(runtime, Ok(started), Some(Box::new(testing)), home)
            }
            Err(e) => Self::hold(runtime, Err(e), None, home),
        }?;
        if scene == FfiScene::Offline {
            engine.testing_set_offline(true);
        }
        if scene == FfiScene::LinkOpened {
            engine.send(kaeri_model::command::Command::Opened(
                kaeri_model::opened::OpenedCommand::OpenLink {
                    input: FIXTURE_OPENED_LINK.to_owned(),
                },
            ));
        }
        if seed::dropped_change_asked() {
            // The app's own drain runs at launch, and a scene's engine runs none of its loops,
            // so the drain that says the given-up change is asked for, as Sync now asks.
            engine.send(kaeri_model::command::Command::SyncNow);
        }
        Ok(engine)
    }
}

/// [`FfiScene::ReadingSourceFailed`]'s second source: a book server named Northwind that has
/// manga and novels and never answers a search, so reading's Search runs out of time waiting for
/// it. A server rather than a plugin: the engine keeps only the plugins it loaded itself.
struct Northwind {
    manifest: kaeri_core::books::BookSourceManifest,
}

impl Northwind {
    fn new() -> Self {
        use kaeri_core::{books::BookSourceKind, media::Medium};
        Self {
            manifest: kaeri_core::books::BookSourceManifest {
                id: "fixture-northwind".into(),
                name: "Northwind".into(),
                version: "1".into(),
                kind: BookSourceKind::Server,
                media: vec![Medium::Manga, Medium::Novel],
                languages: vec!["en".into()],
                allowed_hosts: Vec::new(),
                capabilities: Vec::new(),
            },
        }
    }
}

#[async_trait::async_trait]
impl kaeri_core::traits::BookSource for Northwind {
    fn manifest(&self) -> &kaeri_core::books::BookSourceManifest {
        &self.manifest
    }

    async fn search(
        &self,
        _: &str,
        _: &kaeri_core::books::BookHints,
    ) -> Result<Vec<kaeri_core::books::SeriesHit>, kaeri_core::ProviderError> {
        std::future::pending().await
    }

    async fn series(
        &self,
        _: &str,
        _: &kaeri_core::books::BookHints,
    ) -> Result<kaeri_core::books::SeriesDetail, kaeri_core::ProviderError> {
        Err(kaeri_core::ProviderError::NotFound)
    }

    async fn chapters(
        &self,
        _: &str,
        _: &kaeri_core::books::BookHints,
    ) -> Result<Vec<kaeri_core::books::SourceChapter>, kaeri_core::ProviderError> {
        Err(kaeri_core::ProviderError::NotFound)
    }

    async fn content(
        &self,
        _: &str,
        _: &str,
    ) -> Result<kaeri_core::books::ChapterContent, kaeri_core::ProviderError> {
        Err(kaeri_core::ProviderError::NotFound)
    }
}

/// Downloads for the Downloads screen to show, seeded into the database at `dirs` before a scene
/// starts on it: episode 6 of the finished fixture downloaded, its file `clip` (a real file on
/// the device, which plays offline), episode 7 of it 40% in, and episode 3 of the airing one
/// waiting. The engine's downloads are torrents, which no fixture has, so this is how a build
/// shows them without one.
///
/// Only in a build with the `testing` feature, which an app never turns on.
#[uniffi::export]
pub fn seed_fixture_downloads(dirs: FfiDirs, clip: String) -> Result<(), FfiError> {
    let opened = Opened::open(&dirs)?;
    let size = std::fs::metadata(&clip)
        .map_err(|e| FfiError::dirs(Msg::verbatim(format!("{clip}: {e}"))))?
        .len();
    seed_downloads(&opened.store, &clip, size)
        .map_err(|e| FfiError::store(Msg::verbatim(format!("seeding the downloads: {e}"))))
}

/// The three rows [`seed_fixture_downloads`] seeds, the finished one at `clip`, `size` bytes.
fn seed_downloads(store: &Store, clip: &str, size: u64) -> kaeri_store::Result<()> {
    use kaeri_store::DownloadState;
    let done = seed::download(store, FINISHED, "6", DownloadState::Done);
    store.update_download_progress(done.id, size, size, Some(clip))?;
    store.finish_download(done.id, Some(clip))?;
    seed::download(store, FINISHED, "7", DownloadState::Active);
    seed::download(store, AIRING, "3", DownloadState::Queued);
    Ok(())
}

/// The scene's sources: the test kit's fixture provider, its stills under `art`, with the long
/// franchise's titles beside the six, which the scene's fake AniList has too, and `provided`,
/// Home's world's titles with the episodes out of each, when the scene has it. Every episode
/// streams the test kit's episode-long clip, or `media` in a scene that plays. None at all for
/// [`FfiScene::Sourceless`].
fn scene_sources(scene: &FfiScene, art: &str, provided: &[(Media, u32)]) -> ProviderRegistry {
    use kaeri_providers::demo::DemoProvider;
    let demo = DemoProvider::shared();
    match scene {
        // The demo alone: what a first launch with nothing else has.
        FfiScene::DemoOnly
        | FfiScene::DemoPlayed
        | FfiScene::CrashOff
        | FfiScene::CrashSaved
        | FfiScene::CrashHeld => return ProviderRegistry::new(vec![demo]),
        FfiScene::DemoRemoved => return ProviderRegistry::new(Vec::new()),
        // The fixture source, and the demo last.
        FfiScene::Fresh | FfiScene::DemoAndStore => {
            let registry = fixture_sources(scene, art, provided);
            registry.extend(vec![demo]);
            return registry;
        }
        _ => {}
    }
    fixture_sources(scene, art, provided)
}

/// [`scene_sources`] without the demo.
fn fixture_sources(scene: &FfiScene, art: &str, provided: &[(Media, u32)]) -> ProviderRegistry {
    if matches!(scene, FfiScene::Sourceless | FfiScene::Licensed) {
        return ProviderRegistry::new(Vec::new());
    }
    if *scene == FfiScene::MissingEpisode {
        return missing_episode_sources(art);
    }
    if *scene == FfiScene::NotFound {
        // A source that answers every search with nothing: a miss for every title.
        return ProviderRegistry::new(vec![
            MockProvider::new(sources::PROVIDER_ID).with_hits(Vec::new()).arc(),
        ]);
    }
    let franchise = || franchise(art, provided);
    let (FfiScene::Playing { media }
    | FfiScene::SourcesLoading { media }
    | FfiScene::SkipMarked { media, .. }
    | FfiScene::WatchingMedia { media }) = scene
    else {
        let clip = sources::episode_clip();
        let mut provider = franchise();
        for id in fixtures::ALL {
            provider = provider.with_streams_for(sources::key(id), vec![clip.clone()]);
        }
        let others = fixtures::long_franchise_media()
            .into_iter()
            .chain(provided.iter().map(|p| p.0.clone()));
        for media in others {
            provider = provider.with_streams_for(sources::key(media.id), vec![clip.clone()]);
        }
        if *scene == FfiScene::Unsure {
            return ProviderRegistry::new(vec![
                unsure_source(art, &clip).arc(),
                provider.arc(),
            ]);
        }
        return ProviderRegistry::new(vec![provider.arc()]);
    };
    let web = media.starts_with("http")
        && media.split('?').next().is_some_and(|path| path.ends_with(".m3u8"));
    let stream = Stream {
        provider_id: sources::PROVIDER_ID.into(),
        headers: if web { vec![("Referer".into(), SCENE_REFERER.into())] } else { Vec::new() },
        ..Stream::new(media, if web { StreamKind::Hls } else { StreamKind::Mp4 })
    };
    let mut provider = franchise();
    for id in fixtures::ALL {
        provider = provider.with_streams_for(sources::key(id), vec![stream.clone()]);
    }
    if matches!(scene, FfiScene::SourcesLoading { .. }) {
        let mut chain = vec![provider.arc()];
        chain.extend(loading_sources(&stream).into_iter().map(MockProvider::arc));
        return ProviderRegistry::new(chain);
    }
    ProviderRegistry::new(vec![provider.arc()])
}

/// The fixture source as every scene with one has it: the six, the long franchise and the
/// synopsis shows, and `provided` beside them.
fn franchise(art: &str, provided: &[(Media, u32)]) -> MockProvider {
    let mut titles = provided.to_vec();
    titles.extend(fixtures::synopsis_shows_media().into_iter().map(|media| {
        // The long runner is still airing: the source lists what is out.
        let episodes = if media.id == fixtures::LONG_RUNNER {
            fixtures::LONG_RUNNER_AIRED
        } else {
            media.episodes.unwrap_or(1)
        };
        (media, episodes)
    }));
    sources::with_synopsis_episodes(sources::with_long_franchise_and(
        sources::provider_with_art(art),
        &titles,
    ))
}

/// [`FfiScene::Switching`]'s second source, by id.
pub const HARBOR_ID: &str = "harbor";
/// [`FfiScene::Switching`]'s third source, by id: an index of one group's releases, named for it.
pub const DRIFTWOOD_ID: &str = "driftwood";

/// [`FfiScene::Switching`]'s three sources: the fixture source, named Lantern Index, whose
/// episodes start from `media`, then Harbor Index, then Driftwood Subs, a source named for the
/// one group whose releases it lists, as the starting screen then names a group. Their
/// releases and the other two's streams come from `slow`, the address [`slow::serve`] gave.
fn switching_sources(art: &str, media: &str, slow: &str) -> ProviderRegistry {
    use kaeri_core::traits::SourceCandidate;
    let stream = |provider: &str, url: String| Stream {
        provider_id: provider.into(),
        quality: Some(1080),
        ..Stream::new(url, StreamKind::Mp4)
    };
    let release =
        |provider: &str, name: &str, id: &str, title: &str, group: &str, dub: bool| {
            SourceCandidate {
                id: id.into(),
                provider_id: provider.into(),
                provider_name: name.into(),
                title: title.into(),
                quality: Some(1080),
                label: Some(group.into()),
                size: Some("1.4 GiB".into()),
                dual_audio: false,
                dubbed: dub,
                auto_pick: false,
            }
        };
    const LANTERN: &str = "Lantern Index";
    const HARBOR: &str = "Harbor Index";
    const DRIFTWOOD: &str = "Driftwood Subs";
    let mut lantern = franchise(art, &[]).named(LANTERN);
    for id in fixtures::ALL {
        lantern = lantern.with_streams_for(
            sources::key(id),
            vec![stream(sources::PROVIDER_ID, media.to_owned())],
        );
    }
    let lantern = lantern
        .with_sources(vec![
            release(
                sources::PROVIDER_ID,
                LANTERN,
                "lamplight",
                "Stardust Wayfarer 07 [Lamplight Subs]",
                "Lamplight Subs",
                false,
            ), // i18n-skip
            release(
                sources::PROVIDER_ID,
                LANTERN,
                "ember",
                "Stardust Wayfarer 07 [Ember Subs]",
                "Ember Subs",
                false,
            ), // i18n-skip
        ])
        .with_source_streams(
            "lamplight",
            vec![stream(sources::PROVIDER_ID, format!("{slow}/lamplight/07.mkv"))],
        )
        .with_source_streams(
            "ember",
            vec![stream(sources::PROVIDER_ID, format!("{slow}/ember/07.mkv"))],
        );
    let harbor_stream = stream(HARBOR_ID, format!("{slow}/harbor/07.mkv"));
    let episodes = sources::episodes(FINISHED);
    let harbor = MockProvider::new(HARBOR_ID)
        .named(HARBOR)
        .with_hits(sources::hits())
        .with_episodes_for(sources::key(FINISHED), episodes.clone())
        .with_dub_for(sources::key(FINISHED), episodes)
        .with_streams_for(sources::key(FINISHED), vec![harbor_stream.clone()])
        .with_sources(vec![release(
            HARBOR_ID,
            HARBOR,
            "harbor-subs",
            "Stardust Wayfarer 07 [Harbor Subs]",
            "Harbor Subs",
            false,
        )]) // i18n-skip
        .with_source_streams("harbor-subs", vec![harbor_stream]);
    let driftwood_stream = stream(DRIFTWOOD_ID, format!("{slow}/driftwood/07.mkv"));
    let driftwood = MockProvider::new(DRIFTWOOD_ID)
        .named(DRIFTWOOD)
        .with_hits(sources::hits())
        .with_episodes_for(sources::key(FINISHED), sources::episodes(FINISHED))
        .with_streams_for(sources::key(FINISHED), vec![driftwood_stream.clone()])
        .with_sources(vec![release(
            DRIFTWOOD_ID,
            DRIFTWOOD,
            "driftwood-subs",
            "Stardust Wayfarer 07 [Driftwood Subs]",
            DRIFTWOOD,
            false,
        )]) // i18n-skip
        .with_source_streams("driftwood-subs", vec![driftwood_stream]);
    ProviderRegistry::new(vec![lantern.arc(), harbor.arc(), driftwood.arc()])
}

/// [`FfiScene::Switching`]'s slow server: the scene's file over HTTP on loopback, as a slow
/// source serves an episode. A request from the file's first byte is answered at once and one
/// from further in after [`WAIT`], and every body comes at [`RATE`] bytes a second: the player
/// opens the file quickly, then waits for the picture at the playhead, with the starting screen
/// up. Any path serves the same file.
mod slow {
    use std::{io::SeekFrom, path::PathBuf, time::Duration};

    use tokio::{
        io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
        net::{TcpListener, TcpStream},
    };

    /// How long a request from past the first byte waits for its answer.
    pub(super) const WAIT: Duration = Duration::from_millis(2_500);
    /// How fast a body comes, in bytes a second.
    pub(super) const RATE: u64 = 1 << 20;
    /// A body comes in pieces this far apart.
    const TICK: Duration = Duration::from_millis(50);

    /// Serve `file` on loopback for as long as the runtime runs, and say where: `http://127.0.0.1:<port>`.
    pub(super) async fn serve(file: PathBuf) -> std::io::Result<String> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let base = format!("http://{}", listener.local_addr()?);
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(answer(socket, file.clone()));
            }
        });
        Ok(base)
    }

    /// The first and last byte a `Range: bytes=a-b` header asks for, the last when it names one.
    pub(super) fn range(value: &str) -> Option<(u64, Option<u64>)> {
        let (start, end) = value.trim().strip_prefix("bytes=")?.split_once('-')?;
        let end = end.trim();
        Some((start.trim().parse().ok()?, if end.is_empty() { None } else { end.parse().ok() }))
    }

    async fn answer(mut socket: TcpStream, file: PathBuf) {
        let mut head = Vec::new();
        let mut piece = [0u8; 4096];
        while !head.windows(4).any(|w| w == b"\r\n\r\n") {
            match socket.read(&mut piece).await {
                Ok(0) | Err(_) => return,
                Ok(n) => head.extend_from_slice(&piece[..n]),
            }
            if head.len() > 64 * 1024 {
                return;
            }
        }
        let head = String::from_utf8_lossy(&head).into_owned();
        let Ok(mut body) = tokio::fs::File::open(&file).await else { return };
        let Ok(total) = body.metadata().await.map(|m| m.len()) else { return };
        let asked = head.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim().eq_ignore_ascii_case("range").then(|| range(value)).flatten()
        });
        let (start, end) = asked.map_or((0, total.saturating_sub(1)), |(start, end)| {
            (start, end.unwrap_or(u64::MAX).min(total.saturating_sub(1)))
        });
        if start >= total || end < start {
            let _ = socket
                .write_all(format!("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes())
                .await;
            return;
        }
        if start > 0 {
            tokio::time::sleep(WAIT).await;
        }
        let length = end - start + 1;
        let mut reply = format!(
            "HTTP/1.1 {}\r\nContent-Type: video/x-matroska\r\nAccept-Ranges: bytes\r\nContent-Length: {length}\r\nConnection: close\r\n",
            if asked.is_some() { "206 Partial Content" } else { "200 OK" }
        );
        if asked.is_some() {
            reply.push_str(&format!("Content-Range: bytes {start}-{end}/{total}\r\n"));
        }
        reply.push_str("\r\n");
        if socket.write_all(reply.as_bytes()).await.is_err() || head.starts_with("HEAD ") {
            return;
        }
        if body.seek(SeekFrom::Start(start)).await.is_err() {
            return;
        }
        let each = usize::try_from(RATE * TICK.as_millis() as u64 / 1_000).unwrap_or(65_536);
        let mut data = vec![0; each];
        let mut left = length;
        while left > 0 {
            let n = usize::try_from(left).map_or(each, |left| left.min(each));
            if body.read_exact(&mut data[..n]).await.is_err()
                || socket.write_all(&data[..n]).await.is_err()
            {
                return;
            }
            left -= n as u64;
            tokio::time::sleep(TICK).await;
        }
    }
}

/// [`FfiScene::SourcesLoading`]'s sources after the fixture one: id, name, and when each answers
/// the Sources tab, from when it asks.
pub const LOADING_SOURCES: [(&str, &str); 6] = [
    ("fixture-home-server", "Home server"),
    ("fixture-media-folder", "Media folder"),
    ("fixture-example-index", "Example index"),
    ("fixture-second-example", "Second example"),
    ("fixture-archive-example", "Archive example"),
    ("fixture-old-example", "Old example"),
];

/// When each of [`LOADING_SOURCES`] answers, in the same order: listed, could not choose the
/// title, listed, timed out, failed. The last is never
/// asked.
pub const SOURCES_LOADING_TIMES: [std::time::Duration; 5] = [
    std::time::Duration::from_millis(450),
    std::time::Duration::from_millis(1_300),
    std::time::Duration::from_millis(2_400),
    std::time::Duration::from_secs(20),
    std::time::Duration::from_millis(6_200),
];

/// [`LOADING_SOURCES`] as sources whose releases of every episode play `stream`.
fn loading_sources(stream: &Stream) -> Vec<MockProvider> {
    use kaeri_core::error::ProviderError;
    use kaeri_core::traits::SourceCandidate;
    let key = sources::key(FINISHED);
    let hit = sources::hits().into_iter().find(|hit| hit.key == key);
    let release =
        |provider: &str, n: u32, title: &str, quality: u32, auto_pick: bool| SourceCandidate {
            id: format!("{provider}-r{n}"),
            provider_id: provider.into(),
            provider_name: String::new(),
            title: title.into(),
            quality: Some(quality),
            label: None,
            size: None,
            dual_audio: false,
            dubbed: false,
            auto_pick,
        };
    let source = |at: usize, releases: Vec<SourceCandidate>, error: Option<ProviderError>| {
        let (id, name) = LOADING_SOURCES[at];
        let own = Stream { provider_id: id.into(), ..stream.clone() };
        let mut source = MockProvider::new(id)
            .named(name)
            .with_hits(hit.iter().cloned().collect())
            .with_episodes_for(key.clone(), sources::episodes(FINISHED))
            .with_streams_for(key.clone(), vec![own.clone()])
            .listing_after(SOURCES_LOADING_TIMES.get(at).copied().unwrap_or_default(), error)
            // Only the episode playing: the coverage the tab's lines take answers at once.
            .listing_after_only_for("7");
        for release in &releases {
            source = source.with_source_streams(&release.id, vec![own.clone()]);
        }
        source.with_sources(releases)
    };
    let home = LOADING_SOURCES[0].0;
    let index = LOADING_SOURCES[2].0;
    let vague = |n: u32, title: &str, year: u16| SearchHit {
        episode_count: Some(12),
        year: Some(year),
        format: Some(MediaFormat::Tv),
        ..SearchHit::new(format!("{}:{n}", LOADING_SOURCES[1].0), title)
    };
    vec![
        source(0, vec![release(home, 1, "Episode 07 [1080p]", 1080, true)], None),
        // Two titles like it and neither sure: a match it cannot choose, after its one search.
        MockProvider::new(LOADING_SOURCES[1].0)
            .named(LOADING_SOURCES[1].1)
            .with_hits(vec![
                vague(1, "Hoshi Tabi Diaries", 2024),
                vague(2, "Tabibito to Hoshikuzu", 2025),
            ])
            .with_latency(SOURCES_LOADING_TIMES[1]),
        source(
            2,
            vec![
                release(index, 1, "Episode 07 [1080p]", 1080, true),
                release(index, 2, "Episode 07 [720p]", 720, false),
                release(index, 3, "Episode 07 (1080p, second audio)", 1080, false),
                release(index, 4, "Episode 07 [480p]", 480, false),
                release(index, 5, "Episodes 01-12 batch [1080p]", 1080, false),
            ],
            None,
        ),
        source(3, Vec::new(), Some(ProviderError::Other("plugin timed out".into()))),
        source(4, Vec::new(), Some(ProviderError::Transport("HTTP 503".into()))),
        source(5, Vec::new(), None),
    ]
}

/// How far [`FfiScene::MissingEpisode`] moves the fake's broadcasts back: from the fixtures'
/// now to [`MISSING_AIRED_AGO`] after Kumo no Ue no Toshokan's episode 6 airs.
fn missing_episode_shift() -> i64 {
    let next = fixtures::media(AIRING).next_airing_episode.map_or(0, |n| n.airing_at);
    next - fixtures::FIXTURE_NOW + MISSING_AIRED_AGO
}

/// [`FfiScene::MissingEpisode`]'s sources: the fixture source, whose listings of Kumo no Ue no
/// Toshokan find episode 6 from the third on; Yamabiko, with episodes 1 to 4 of it; and Minato,
/// which matches nothing.
fn missing_episode_sources(art: &str) -> ProviderRegistry {
    let key = sources::key(AIRING);
    let listed = sources::episodes(AIRING);
    let mut found = listed.clone();
    found.push(Episode { duration: listed.last().and_then(|e| e.duration), ..Episode::new(6) });
    let fixture = sources::provider_with_art(art)
        .with_listing_turns(
            key.clone(),
            vec![
                (std::time::Duration::ZERO, listed.clone()),
                (MISSING_CHECK_TAKES, listed.clone()),
                (MISSING_CHECK_TAKES, found),
            ],
        )
        .with_streams_for(key.clone(), vec![sources::episode_clip()]);
    let hit = sources::hits().into_iter().find(|hit| hit.key == key);
    let short = MockProvider::new("fixture-yamabiko")
        .named("Yamabiko")
        .with_hits(
            hit.iter().map(|hit| SearchHit { episode_count: Some(4), ..hit.clone() }).collect(),
        )
        .with_episodes_for(key.clone(), listed.into_iter().take(4).collect())
        .with_streams_for(key, vec![sources::episode_clip()]);
    let none = MockProvider::new("fixture-minato").named("Minato").with_hits(Vec::new());
    ProviderRegistry::new(vec![fixture.arc(), short.arc(), none.arc()])
}

/// The source [`FfiScene::Unsure`] puts first: an invented archive that lists four titles for
/// Hoshikuzu no Tabibito, none close enough to choose, and the show itself for a search by its
/// English title. The show's episodes are the fixture's, streaming `clip`.
fn unsure_source(art: &str, clip: &Stream) -> MockProvider {
    let hit =
        |key: &str, title: &str, episodes: u32, year: u16, format: MediaFormat| SearchHit {
            episode_count: Some(episodes),
            year: Some(year),
            format: Some(format),
            ..SearchHit::new(format!("{UNSURE_SOURCE}:{key}"), title)
        };
    let show = format!("{UNSURE_SOURCE}:stardust-wayfarer");
    let episodes = sources::episodes(FINISHED)
        .into_iter()
        .map(|e| Episode {
            thumbnail: e.thumbnail.map(|t| t.replacen(fixtures::ART_HOST, art, 1)),
            ..e
        })
        .collect();
    let clip = Stream { provider_id: UNSURE_SOURCE.into(), ..clip.clone() };
    MockProvider::new(UNSURE_SOURCE)
        .named("Hotaru Open Archive")
        .with_hits_for(
            "Hoshikuzu no Tabibito",
            vec![
                hit("hoshi-tabi", "Hoshi Tabi Diaries", 12, 2024, MediaFormat::Tv),
                hit("tabibito-hoshikuzu", "Tabibito to Hoshikuzu", 13, 2025, MediaFormat::Tv),
                hit("hoshikuzu-2019", "Hoshikuzu no Tabibito", 10, 2019, MediaFormat::Tv),
                hit("hoshikuzu-ova", "Hoshikuzu no Tabibito: Yoru", 1, 2024, MediaFormat::Ova),
            ],
        )
        .with_hits_for(
            "Stardust Wayfarer",
            vec![
                hit("stardust-wayfarer", "Stardust Wayfarer", 12, 2024, MediaFormat::Tv),
                hit(
                    "stardust-specials",
                    "Stardust Wayfarer Specials",
                    2,
                    2024,
                    MediaFormat::Special,
                ),
            ],
        )
        .with_episodes_for(show.clone(), episodes)
        .with_streams_for(show, vec![clip])
}

/// The id of [`FfiScene::Unsure`]'s first source.
pub const UNSURE_SOURCE: &str = "hotaru-open-archive";

/// The referer a Playing scene's web stream is locked to: an invented source's.
pub const SCENE_REFERER: &str = "https://lantern-archive.example/";

/// A config with AniList enabled, as a signed-in user's has it: the fixtures' client, and tokens
/// in files. Left alone when there is a config already.
fn sign_in_config(dirs: &FfiDirs) -> Result<(), FfiError> {
    let file = std::path::Path::new(&dirs.config).join("config.toml");
    if file.exists() {
        return Ok(());
    }
    let written = std::fs::create_dir_all(&dirs.config).and_then(|()| {
        std::fs::write(
            &file,
            "[trackers]\nenabled = [\"anilist\"]\ntoken_storage = \"file\"\n\n\
             [trackers.anilist]\nclient_id = \"fixture\"\nclient_secret = \"fixture\"\n",
        )
    });
    written.map_err(|e| FfiError::config(Msg::verbatim(format!("{}: {e}", file.display()))))
}

/// The config a scene starts from, written where there is none yet. A first launch has none, and
/// reads as having the demo on; the scenes that say otherwise write it.
fn scene_config(dirs: &FfiDirs, scene: &FfiScene, now: i64) -> Result<(), FfiError> {
    let file = std::path::Path::new(&dirs.config).join("config.toml");
    let text = match scene {
        FfiScene::DemoAndStore => "[sources]\ndemo = true\n".to_owned(),
        FfiScene::DemoRemoved => "[sources]\ndemo = false\n".to_owned(),
        FfiScene::SubtitleStyled => "[subtitles]\nsize = 130\nfont = \"serif\"\n\
             colour = \"yellow\"\nedge = \"outline\"\nbackground = \"each-line\"\n\
             opacity = 75\nraise = 8\nstyled = \"restyle\"\n"
            .to_owned(),
        // Watch already answered: a config written without it reads as an update from before
        // reading, which asks Watch, read or both over the player.
        FfiScene::SourcesLoading { .. } => format!(
            "[reading]\nkaeri_is_for = \"watch\"\n\n[providers]\ndisabled = [\"{}\"]\n",
            LOADING_SOURCES[5].0
        ),
        FfiScene::CrashSaved => crash_config(now),
        FfiScene::CrashHeld => crash_config(now - 24 * 3_600),
        FfiScene::ReadingUpdateSheet => "[sources]\ndemo = true\n".to_owned(),
        FfiScene::ReadingDemo => {
            "[reading]\nkaeri_is_for = \"read\"\n\n[sources]\ndemo = true\n".to_owned()
        }
        FfiScene::ReadingJoinAsk => "[reading]\nkaeri_is_for = \"watch\"\n".to_owned(),
        FfiScene::ReadingDownloads => {
            "[reading]\nkaeri_is_for = \"both\"\nkeep_chapters_ready = true\n".to_owned()
        }
        FfiScene::ReadingHome
        | FfiScene::ReadingSourceFailed
        | FfiScene::ReadingAnilistFailed
        | FfiScene::ReadingSeries
        | FfiScene::ReaderMangaRtl
        | FfiScene::ReaderStrip
        | FfiScene::ReaderNovel
        | FfiScene::ReaderMoved
        | FfiScene::ReaderLong
        | FfiScene::ReadingDark => "[reading]\nkaeri_is_for = \"both\"\n".to_owned(),
        FfiScene::EinkGrey | FfiScene::EinkLong => {
            "[reading]\nkaeri_is_for = \"read\"\n\n[reading.eink]\n\
             mode = \"on\"\ncolour_panel = \"greys\"\n"
                .to_owned()
        }
        FfiScene::EinkKaleidoUnsure => {
            "[reading]\nkaeri_is_for = \"read\"\n\n[reading.eink]\nmode = \"on\"\n".to_owned()
        }
        _ => return Ok(()),
    };
    // A signed-in scene's file is there already, with tables of its own: add this scene's after them.
    let text = match std::fs::read_to_string(&file) {
        Ok(existing) if existing.contains(text.lines().next().unwrap_or("[")) => return Ok(()),
        Ok(existing) => format!("{existing}\n{text}"),
        Err(_) => text,
    };
    std::fs::create_dir_all(&dirs.config).and_then(|()| std::fs::write(&file, text)).map_err(
        |e| FfiError::dirs(Msg::verbatim(format!("{} cannot be written: {e}", file.display()))),
    )
}

/// Saving on since `since` (Unix seconds), with the demo on.
fn crash_config(since: i64) -> String {
    format!(
        "[sources]\ndemo = true\n\n[crash_reports]\nsave = true\nask = true\nenabled_at = {}\n",
        since * 1_000
    )
}

/// The one saved report of [`FfiScene::CrashSaved`], in the crash store of the scene's data, and
/// three playbacks in the player log.
fn seed_crashes(data_dir: &std::path::Path, scene: &FfiScene, now: i64) {
    use kaeri_model::crash::{CrashFrame, CrashPlace, CrashRecord};
    if *scene != FfiScene::CrashSaved {
        return;
    }
    // A crash in the player, after three playbacks: Report opens with the log ticked.
    kaeri_engine::player_log::seed_fixture(3);
    let record = CrashRecord {
        id: "scene-1".into(),
        at_ms: (now - 2 * 3_600) * 1_000,
        uptime_secs: 754,
        platform: "Fixtures".into(),
        app_version: env!("CARGO_PKG_VERSION").into(),
        place: CrashPlace::Player,
        detail: "playing".into(),
        reason: "index out of bounds".into(),
        frames: vec![CrashFrame {
            module: "kaeri".into(),
            symbol: Some("kaeri_engine::play::start".into()),
            offset: 0,
        }],
        demo_on: true,
        ..CrashRecord::default()
    };
    kaeri_engine::crash::CrashStore::in_data(data_dir).save(&record, true, now * 1_000);
}

/// A config that offers skips rather than taking them, written where there is none yet.
fn offer_skips(dirs: &FfiDirs) -> Result<(), FfiError> {
    let file = std::path::Path::new(&dirs.config).join("config.toml");
    if file.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(&dirs.config)
        .and_then(|()| std::fs::write(&file, "[playback]\nskip_opening = false\n"))
        .map_err(|e| {
            FfiError::dirs(Msg::verbatim(format!("{} cannot be written: {e}", file.display())))
        })
}

/// The fake library's statuses as the last sync left them: the fixture library's and the Home
/// world's. A scene starts with them, so what Home leaves out or suggests from the list is
/// there from the first load rather than after the engine's first sync.
fn library_statuses(store: &Store, world: &HomeWorld, now: i64) {
    let mut statuses = fixtures::library_statuses();
    statuses.extend(world.library_statuses());
    store
        .replace_library_statuses("anilist", &statuses, now)
        .expect("seeding the list's statuses");
}

/// The history `scene` describes, the newest watch an hour before `now`.
fn seed_scene(store: &Store, scene: &FfiScene, now: i64) {
    if matches!(scene, FfiScene::Library | FfiScene::SourcesBusy | FfiScene::Available) {
        kaeri_engine::local::seed_fixture(store);
    }
    if matches!(scene, FfiScene::Servers | FfiScene::SourcesBusy | FfiScene::Available) {
        kaeri_engine::servers::seed_fixture(store);
    }
    if *scene == FfiScene::SourcesBusy {
        kaeri_engine::local::seed_fixture_matching(store);
        kaeri_engine::servers::seed_fixture_busy(store, now);
    }
    if matches!(scene, FfiScene::Licensed | FfiScene::Available) {
        kaeri_engine::licensed::set_services(vec!["Lantern Library".into()], store);
    }
    const HOUR: i64 = 3_600;
    const DAY: i64 = 24 * HOUR;
    match scene {
        FfiScene::MissingEpisode => seed::watched(store, AIRING, 5, now - DAY),
        FfiScene::Fresh
        | FfiScene::NotFound
        | FfiScene::Offline
        | FfiScene::DemoOnly
        | FfiScene::DemoAndStore
        | FfiScene::DemoRemoved
        | FfiScene::CrashOff
        | FfiScene::CrashSaved
        | FfiScene::CrashHeld
        | FfiScene::StoreOwner
        | FfiScene::StoreInvited
        | FfiScene::ReadingFirstRun
        | FfiScene::ReadingUpdateSheet
        | FfiScene::ReadingDemo
        | FfiScene::EinkGrey
        | FfiScene::EinkKaleidoUnsure
        | FfiScene::ReadingDark => {}
        FfiScene::ReadingJoinAsk => seed_reading_join(store, now),
        FfiScene::ReadingHome
        | FfiScene::ReadingSourceFailed
        | FfiScene::ReadingAnilistFailed
        | FfiScene::ReadingSeries
        | FfiScene::ReadingDownloads
        | FfiScene::ReaderMangaRtl
        | FfiScene::ReaderStrip
        | FfiScene::ReaderNovel
        | FfiScene::ReaderMoved
        | FfiScene::ReaderLong
        | FfiScene::EinkLong => seed_reading(store, scene, now),
        FfiScene::DemoPlayed => {
            seed::watched(store, kaeri_core::demo::DEMO_ANILIST_ID, 1, now - HOUR);
        }
        FfiScene::Playing { .. } | FfiScene::SourcesLoading { .. } => {
            seed::watched(store, FINISHED, 6, now - HOUR)
        }
        FfiScene::Switching { .. } => {
            seed::watched(store, FINISHED, 6, now - HOUR);
            // The dub reaches episode 7, as Harbor Index has it: the panel offers Dubbed.
            let row = kaeri_store::DubRow {
                has_dub: true,
                through: None,
                complete: true,
                aired: None,
                said_at: now,
                until: now + 24 * HOUR,
            };
            store.put_dub(FINISHED, "franchise", &row).expect("seeding a dub");
        }
        FfiScene::SkipMarked { length_secs, .. } => {
            seed::watched(store, FINISHED, 6, now - HOUR);
            seed::skip_marks(store, FINISHED, "7", f64::from(*length_secs), now - HOUR);
        }
        FfiScene::Suggested => {
            let all = fixtures::media(FINISHED).episodes.unwrap_or(1);
            seed::watched(store, FINISHED, all, now - HOUR);
        }
        FfiScene::OneLeft => seed::watched(store, AIRING_NO_MAL, 7, now - DAY),
        FfiScene::ContinueFull => {
            let long = fixtures::long_franchise_media();
            let shows = fixtures::ALL.into_iter().chain(long.iter().map(|m| m.id)).take(15);
            // Oldest first, an hour apart, each stopped five minutes into episode 1.
            for (n, id) in shows.collect::<Vec<_>>().into_iter().rev().enumerate() {
                let at = now - (15 - n as i64) * HOUR;
                seed::stopped_at(store, id, "1", 5.0 * 60.0, at);
            }
        }
        FfiScene::Watching
        | FfiScene::Servers
        | FfiScene::Library
        | FfiScene::SourcesBusy
        | FfiScene::Available
        | FfiScene::Together
        | FfiScene::WatchingMedia { .. }
        | FfiScene::Sourceless
        | FfiScene::Licensed
        | FfiScene::SubtitleStyled
        | FfiScene::Unsure
        | FfiScene::Slow
        | FfiScene::Failed
        | FfiScene::SyncOn
        | FfiScene::SyncNearby
        | FfiScene::SyncCloud
        | FfiScene::SyncTvPhoneSignIn
        | FfiScene::SyncOtherGroup
        | FfiScene::SyncOtherGroupOffline
        | FfiScene::SyncOtherGroupRefused
        | FfiScene::SyncStartedOver
        | FfiScene::SyncTvStartedOver
        | FfiScene::Profiles
        | FfiScene::Following
        | FfiScene::FollowingSlow
        | FfiScene::Browsing
        | FfiScene::LinkOpened => {
            // Oldest first, since each watch moves its title to the top.
            seed::watched(store, AIRING_NO_MAL, 7, now - 3 * DAY);
            seed::watched(store, AIRING, 3, now - 2 * DAY);
            seed::watched(store, ONA, 1, now - DAY - HOUR);
            // Switched to the dub after episode 1, so its row is marked "Dub".
            seed::stopped_in(store, ONA, "2", 13.0 * 60.0 + 30.0, Translation::Dub, now - DAY);
            seed::watched(store, FINISHED, 6, now - 2 * HOUR);
            seed::stopped_at(store, FINISHED, "7", 10.0 * 60.0 + 6.0, now - HOUR);
            if *scene == FfiScene::Together {
                seed_rooms(store, now);
            }
            if *scene == FfiScene::Browsing {
                seed_dubs(store, now);
            }
        }
    }
}

/// This device as sync names it in the reading scenes, and the iPad beside it.
const READING_DEVICE: &str = "fixture-iphone";
const READING_PEER: &str = "fixture-ipad";

/// Sync on, with Kim's iPad in the group, and `bodies` as the iPad's ops from a minute ago.
fn from_the_ipad(store: &Store, now: i64, bodies: Vec<kaeri_store::sync::OpBody>) {
    use kaeri_store::sync::{Op, OpBody, stamp_of_secs};
    let _ = store.sync_enable(READING_DEVICE);
    let mut bodies = bodies;
    bodies.insert(
        0,
        OpBody::DeviceAdd {
            device: READING_PEER.into(),
            name: "Kim's iPad".into(),
            pubkey: "00".into(),
        },
    );
    // Stamped after this device's own reads, which the store stamps by the wall clock: a scene
    // clock in the past would make the iPad's reads the older ones.
    let wall = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let base = stamp_of_secs((now - 60).max(wall + 1));
    let ops = bodies
        .into_iter()
        .enumerate()
        .map(|(i, body)| Op {
            device: READING_PEER.into(),
            seq: i as u64 + 1,
            stamp: base + i as u64,
            body,
        })
        .collect();
    if let Err(e) = store.apply_ops(ops) {
        tracing::warn!(error = %e, "the reading scene's sync was not seeded");
    }
}

/// [`FfiScene::ReadingJoinAsk`]: the account set to Read by Kim's iPad.
fn seed_reading_join(store: &Store, now: i64) {
    from_the_ipad(
        store,
        now,
        vec![kaeri_store::sync::OpBody::Reg {
            kind: kaeri_store::sync::kinds::MEDIUM_ACCOUNT.into(),
            key: "account".into(),
            value: Some("read".into()),
        }],
    );
}

/// The books the reading scenes read, made on the spot: the manga's chapters 12 to 15 of twenty
/// pages, the strip's three chapters of eight tall images and the novel's chapters 2 to 4. In
/// the long scenes the manga's chapters are 1 to 120, the ones around chapter 60 of twenty pages
/// and the rest of one, so every chapter list is long.
fn seed_books(store: &Store, data_dir: &std::path::Path, scene: &FfiScene, now: i64) {
    if !matches!(
        scene,
        FfiScene::ReadingHome
            | FfiScene::ReadingSourceFailed
            | FfiScene::ReadingAnilistFailed
            | FfiScene::ReadingSeries
            | FfiScene::ReaderMangaRtl
            | FfiScene::ReaderStrip
            | FfiScene::ReaderNovel
            | FfiScene::ReaderMoved
            | FfiScene::EinkGrey
            | FfiScene::EinkKaleidoUnsure
            | FfiScene::ReaderLong
            | FfiScene::EinkLong
    ) {
        return;
    }
    let manga: &[u32] = if scene.long() { &[59, 60, 61, 62] } else { &[12, 13, 14, 15] };
    scene_books::comics(store, data_dir, &MANGA_SERIES, manga, 20, now);
    if scene.long() {
        let rest: Vec<u32> = (1..=LONG_MANGA as u32).filter(|n| !manga.contains(n)).collect();
        scene_books::comics(store, data_dir, &MANGA_SERIES, &rest, 1, now);
    }
    scene_books::strips(store, data_dir, &STRIP_SERIES, &[1, 2, 3], 8, now);
    scene_books::novels(store, data_dir, &NOVEL_SERIES, &[2, 3, 4], now);
}

/// How many chapters the manga lists in [`FfiScene::ReaderLong`] and [`FfiScene::EinkLong`].
const LONG_MANGA: i64 = 120;

/// Set once a home has its reading scene, so a later start on the same home keeps what the
/// person changed since: the reader's settings for a series and the places reached.
const READING_SEEDED: &str = "fixtures:reading:seeded";

/// The reading history of [`FfiScene::ReadingHome`] and its kin, written on a home's first start
/// only. The Fixtures apps start each launch in an empty home, so a launch shows the scene as
/// it is drawn; an engine started again on the same home, after a restart or on a kept home,
/// goes on from where the person left it.
fn seed_reading(store: &Store, scene: &FfiScene, now: i64) {
    use kaeri_store::reading::ReadEvent;
    const DAY: i64 = 24 * 3_600;
    if store.get_meta_i64(READING_SEEDED).ok().flatten().is_some() {
        return;
    }
    if let Err(e) = store.set_meta_i64(READING_SEEDED, now) {
        tracing::warn!(error = %e, "a reading scene's home was not marked as seeded");
    }
    let read = |work: &str, chapter: &str, at: i64, fill: &dyn Fn(&mut ReadEvent)| {
        let mut event = ReadEvent::new(work, chapter, at);
        fill(&mut event);
        if let Err(e) = store.record_read(&event, Vec::new()) {
            tracing::warn!(error = %e, "a reading scene's read was not seeded");
        }
    };
    let (last_read, reading) = if scene.long() { ("59", "60") } else { ("12", "13") };
    let _ = store.adopt_read(READING_MANGA, last_read, None, now - 3 * DAY);
    read(READING_MANGA, reading, now - 2 * 3_600, &|e| {
        e.page = Some(9);
        e.of_pages = Some(20);
        e.source_id = Some("fixture-books".into());
    });
    // The novel's first two chapters, read last week: light novels are read second most, after
    // manga, so Home's rows follow the board's person with history.
    for (chapter, days) in [("1", 8), ("2", 7)] {
        read(READING_NOVEL, chapter, now - days * DAY, &|e| e.completed = true);
    }
    read(READING_NOVEL, "3", now - DAY, &|e| {
        e.novel_pos = Some("3/0.4.1/120".into());
        // The reader keeps the page it laid out with the place: a third of the way in.
        e.page = Some(16);
        e.of_pages = Some(47);
    });
    seed_reading_catalog(store, if scene.long() { LONG_MANGA } else { 15 }, now);
    match scene {
        FfiScene::ReadingSeries | FfiScene::ReaderMangaRtl => {
            let _ =
                store.set_series_setting(READING_MANGA, "direction", Some("rtl"), true, now);
            if *scene == FfiScene::ReadingSeries {
                let _ = store.set_bookmark(READING_MANGA, "7", true, now - DAY);
            }
        }
        FfiScene::ReadingDownloads => seed_book_downloads(store, now),
        FfiScene::ReaderStrip => {
            let _ = store.set_series_setting(READING_STRIP, "mode", Some("strip"), true, now);
            read(READING_STRIP, "2", now - 600, &|e| {
                e.strip_image = Some(4);
                e.strip_offset = Some(0.35);
            });
        }
        FfiScene::ReaderMoved => from_the_ipad(
            store,
            now,
            vec![kaeri_store::sync::OpBody::Read {
                work: READING_MANGA.into(),
                chapter: "14".into(),
                page: Some(5),
                of: Some(20),
                strip_image: None,
                strip_offset: None,
                novel_pos: None,
                completed: false,
                source_id: Some("fixture-books".into()),
                at: now - 60,
                version_label: None,
                queued_for: Vec::new(),
                seen_unread: 0,
            }],
        ),
        _ => {}
    }
}

/// The queue of [`FfiScene::ReadingDownloads`], written as the engine writes it. The files are
/// not there: the Downloads screen shows rows, and nothing opens them.
fn seed_book_downloads(store: &Store, now: i64) {
    use kaeri_store::book_downloads::BookDownloadAsk;
    let ask = |work: &'static str, chapter: &'static str, keep_ready: bool| {
        let ask = BookDownloadAsk {
            work,
            chapter,
            source_id: "fixture-books",
            version_label: None,
            keep_ready,
        };
        if let Err(e) = store.queue_book_download(&ask, now - 600) {
            tracing::warn!(error = %e, "a reading scene's download was not seeded");
        }
        store.book_download(work, chapter).ok().flatten().map(|row| row.id)
    };
    let warn = |e: kaeri_store::StoreError| {
        tracing::warn!(error = %e, "a reading scene's download was not seeded");
    };
    // The titles the Downloads screen names the series by, as the catalogue keeps them.
    for (work, medium, title) in [
        (READING_MANGA, "manga", "The Lantern Ferry"),
        (READING_NOVEL, "novel", "The Glass Orchard"),
        (READING_STRIP, "manga", "Paper Kites Over Juniper Row"),
    ] {
        store.seed_book_work(work, medium, None, None, title, now).unwrap_or_else(warn);
    }
    if let Some(id) = ask(READING_MANGA, "14", false) {
        let path = "/data/book-downloads/a~3a900301/14.cbz";
        store.book_download_done(id, path, Some(20), 9_400_000, now - 500).unwrap_or_else(warn);
    }
    if let Some(id) = ask(READING_MANGA, "15", true) {
        store.book_download_progress(id, 6, Some(20), now - 60).unwrap_or_else(warn);
    }
    ask(READING_MANGA, "16", true);
    ask(READING_MANGA, "17", true);
    if let Some(id) = ask(READING_NOVEL, "4", false) {
        let path = "/data/book-downloads/a~3a900302/4.epub";
        store.book_download_done(id, path, None, 1_200_000, now - 400).unwrap_or_else(warn);
    }
    if let Some(id) = ask(READING_STRIP, "2", false) {
        store.book_download_failed(id, "offline", now - 300).unwrap_or_else(warn);
    }
}

/// What reading's catalogue kept for [`FfiScene::ReadingHome`] and its kin: which folder series
/// each work is, the chapters each listed last, how often they come out, and the reading lists.
/// The books themselves come from the fake AniList.
fn seed_reading_catalog(store: &Store, manga_chapters: i64, now: i64) {
    use kaeri_store::book_catalog::BookRhythm;
    const DAY: i64 = 24 * 3_600;
    let warn = |e: kaeri_store::StoreError| {
        tracing::warn!(error = %e, "a reading scene's catalogue was not seeded");
    };
    // In the chapter cache's own JSON, which the engine reads back.
    let chapter = |n: i64, published: i64, seen_at: Option<i64>, title: Option<&str>| {
        let optional = |v: Option<String>| v.unwrap_or_else(|| "null".into());
        format!(
            r#"{{"id":"{n}","source_ref":"c-{n}","label":"Chapter {n}","number":"{n}","title":{},"language":"en","published":{published},"seen_at":{}}}"#,
            optional(title.map(|t| format!("\"{t}\""))),
            optional(seen_at.map(|at| at.to_string())),
        )
    };
    // The manga comes out weekly; the newest chapter two hours ago, seen on the last check.
    let last = manga_chapters;
    let manga: Vec<_> = (1..=last)
        .map(|n| {
            let newest = n == last;
            let seen = newest.then_some(now - 3_600);
            chapter(
                n,
                now - 2 * 3_600 - (last - n) * 7 * DAY,
                seen,
                newest.then_some("The Far Shore"),
            )
        })
        .collect();
    // The novel, a part a month.
    let novel: Vec<_> =
        (1..=5).map(|n| chapter(n, now - DAY - (5 - n) * 30 * DAY, None, None)).collect();
    // The strip, weekly, the newest three days ago.
    let strip: Vec<_> =
        (1..=8).map(|n| chapter(n, now - 3 * DAY - (8 - n) * 7 * DAY, None, None)).collect();
    for (work, series, list) in [
        (READING_MANGA, MANGA_SERIES.id, manga),
        (READING_NOVEL, NOVEL_SERIES.id, novel),
        (READING_STRIP, STRIP_SERIES.id, strip),
    ] {
        let _ = store
            .set_book_match("folders", series, work, 100, true, false, now - 40 * DAY)
            .map_err(warn);
        let json = format!("[{}]", list.join(","));
        let _ = store.put_book_chapters("folders", series, &json, now - 3_600).map_err(warn);
    }
    for (work, last) in [(READING_MANGA, now - 2 * 3_600), (READING_STRIP, now - 3 * DAY)] {
        let rhythm = BookRhythm {
            weekday: None,
            every_days: Some(7),
            last_published: Some(last),
            checked_at: now - 3_600,
        };
        let _ = store.set_book_rhythm(work, &rhythm).map_err(warn);
    }
    for (work, status) in [
        (READING_MANGA, "reading"),
        (READING_STRIP, "reading"),
        ("a:900304", "planning"),
        ("a:900306", "planning"),
        ("a:900307", "completed"),
    ] {
        let _ = store.set_read_status(work, Some(status), now - DAY).map_err(warn);
    }
    let _ =
        store.set_meta_text("read:updates:checked", &(now - 3_600).to_string()).map_err(warn);
}

/// The profiles [`FfiScene::Profiles`] keeps, Alex last used.
fn seed_profiles(dirs: &FfiDirs, now: i64) -> Result<(), FfiError> {
    let data = std::path::Path::new(&dirs.data);
    let failed = |e: kaeri_store::StoreError| {
        FfiError::store(Msg::StartFailedDatabase {
            path: dirs.data.clone(),
            reason: e.to_string(),
        })
    };
    kaeri_store::profile::add(data, "Kim", false, "Alex", now - 20).map_err(failed)?;
    kaeri_store::profile::add(data, "Sam", true, "Alex", now - 10).map_err(failed)?;
    kaeri_store::profile::touch(data, "p1", now).map_err(failed)
}

/// The dubs [`FfiScene::Browsing`]'s cards say, as title pages once found them.
fn seed_dubs(store: &Store, now: i64) {
    let row = |through: Option<u32>| kaeri_store::DubRow {
        has_dub: true,
        through,
        complete: false,
        aired: None,
        said_at: now,
        until: now + 24 * 3_600,
    };
    store.put_dub(FINISHED, "franchise", &row(Some(8))).expect("seeding a dub");
    store.put_dub(AIRING_NO_MAL, "franchise", &row(None)).expect("seeding a dub");
}

/// The three rooms [`FfiScene::Together`] keeps: each with its own secret and an identity key
/// for this device, so Rejoin and Look in find them.
fn seed_rooms(store: &Store, now: i64) {
    #[cfg(feature = "room")]
    {
        use kaeri_room::keys::{Identity, RoomKeys};
        use kaeri_store::RecentRoom;
        const HOUR: i64 = 3_600;
        let rooms = [
            (AIRING_NO_MAL, 1u8, "8", &["Mika", "Ren"][..], now - HOUR),
            (FINISHED, 2, "3", &["Mika"][..], now - 24 * HOUR),
            (ONA, 3, "1", &[][..], now - 7 * 24 * HOUR),
        ];
        for (id, n, episode, names, last_at) in rooms {
            let media = fixtures::media(id);
            let secret = [n; 16];
            store
                .remember_room(&RecentRoom {
                    room_id: RoomKeys::new(secret).room_id_hex(),
                    secret: kaeri_model::room::base64url(&secret),
                    relays: Vec::new(),
                    identity: Identity::new().secret_hex(),
                    name: "Ada".into(),
                    anilist_id: id,
                    title: media.title.display().to_owned(),
                    episode: episode.into(),
                    names: names.iter().map(|n| (*n).to_owned()).collect(),
                    cover_url: None,
                    last_at,
                })
                .expect("seeding a recent room");
        }
    }
    #[cfg(not(feature = "room"))]
    let _ = (store, now);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Home's world at the tests' moment, read in UTC.
    fn world() -> HomeWorld {
        HomeWorld::at(HomeClock::in_zone(1_800_000_000, &jiff::tz::TimeZone::UTC))
    }

    #[test]
    fn the_worlds_history_leaves_continue_as_it_was_and_the_list_in_the_store() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let store = Store::open(dir.path().join("kaeri.db")).expect("a database");
        seed_scene(&store, &FfiScene::Watching, 1_800_000_000);
        let world = world();
        world.seed_history(&store, 1_800_000_000);
        library_statuses(&store, &world, 1_800_000_000);
        let continuing = store.continue_list(15).expect("the rail");
        let ids: Vec<_> = continuing.iter().map(|p| p.anilist_id).collect();
        assert_eq!(ids, [FINISHED, ONA, AIRING, AIRING_NO_MAL]);
        assert_eq!(store.watched_titles(50).expect("the history").len(), 4 + 7);
        let completed = store.library_with_status("COMPLETED").expect("the list");
        assert_eq!(completed.len(), 1 + 4, "{completed:?}");
        assert_eq!(store.library_with_status("PLANNING").expect("the list").len(), 1 + 2);
    }

    #[test]
    fn watching_leaves_four_titles_to_continue_with_the_newest_first() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let store = Store::open(dir.path().join("kaeri.db")).expect("a database");
        seed_scene(&store, &FfiScene::Watching, 1_800_000_000);

        let continuing = store.continue_list(15).expect("the rail");
        let ids: Vec<_> = continuing.iter().map(|p| p.anilist_id).collect();
        assert_eq!(ids, [FINISHED, ONA, AIRING, AIRING_NO_MAL]);
        assert_eq!(store.resume_position(FINISHED, "7").expect("a read"), Some(606.0));
        assert_eq!(store.resume_position(ONA, "2").expect("a read"), Some(810.0));
        // One watched dubbed, the rest subbed.
        let dubbed =
            continuing.iter().map(|p| store.last_translation(p.anilist_id).expect("a read"));
        let sub = Some(Translation::Sub);
        assert_eq!(dubbed.collect::<Vec<_>>(), [sub, Some(Translation::Dub), sub, sub]);
    }

    #[test]
    fn sourceless_is_watching_with_no_source_at_all() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let store = Store::open(dir.path().join("kaeri.db")).expect("a database");
        seed_scene(&store, &FfiScene::Sourceless, 1_800_000_000);
        assert_eq!(store.continue_list(15).expect("the rail").len(), 4);
        let none = scene_sources(
            &FfiScene::Sourceless,
            "http://127.0.0.1:9/art/",
            &world().provided(),
        );
        assert!(none.is_empty());
    }

    #[test]
    fn library_has_three_groups_in_three_states() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let store = Store::open(dir.path().join("kaeri.db")).expect("a database");
        seed_scene(&store, &FfiScene::Library, 1_800_000_000);
        let groups = kaeri_engine::local::saved(&store);
        assert_eq!(groups.len(), 5);
        let waiting: Vec<_> = groups
            .iter()
            .flat_map(|g| g.files.iter().filter(|f| g.waits_for_episode(f)))
            .map(|f| f.path.as_str())
            .collect();
        assert_eq!(waiting, ["/Volumes/Media/Stardust Wayfarer/extras/Making of.mkv"]);
    }

    #[test]
    fn sources_busy_adds_a_signed_out_and_a_silent_server_to_the_library_and_servers() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let store = Store::open(dir.path().join("kaeri.db")).expect("a database");
        seed_scene(&store, &FfiScene::SourcesBusy, 1_800_000_000);
        let saved = kaeri_engine::servers::saved(&store);
        assert_eq!(saved.len(), 3);
        assert!(saved[1].signed_out);
        assert!(saved[2].not_answering && !saved[2].signed_out);
        assert_eq!(saved[2].last_seen, Some(1_800_000_000 - 2 * 3_600));
        assert_eq!(kaeri_engine::local::saved(&store).len(), 5);
    }

    #[test]
    fn available_has_the_library_a_server_and_a_service() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let store = Store::open(dir.path().join("kaeri.db")).expect("a database");
        seed_scene(&store, &FfiScene::Available, 1_800_000_000);
        assert_eq!(kaeri_engine::local::saved(&store).len(), 5);
        assert_eq!(kaeri_engine::servers::saved(&store).len(), 1);
        assert_eq!(kaeri_engine::licensed::settings(&store).services, ["Lantern Library"]);
    }

    #[test]
    fn the_certificate_check_is_sixteen_groups_of_four() {
        let check = testing_certificate_check();
        assert_eq!(check.groups.len(), 16);
        assert_eq!(check.groups.concat(), check.fingerprint);
    }

    #[test]
    fn servers_has_one_saved_server_with_two_matches() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let store = Store::open(dir.path().join("kaeri.db")).expect("a database");
        seed_scene(&store, &FfiScene::Servers, 1_800_000_000);
        let saved = kaeri_engine::servers::saved(&store);
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].matches().len(), 2);
    }

    #[test]
    fn licensed_is_sourceless_with_a_service_chosen() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let store = Store::open(dir.path().join("kaeri.db")).expect("a database");
        seed_scene(&store, &FfiScene::Licensed, 1_800_000_000);
        assert_eq!(store.continue_list(15).expect("the rail").len(), 4);
        assert_eq!(kaeri_engine::licensed::settings(&store).services, ["Lantern Library"]);
        let none =
            scene_sources(&FfiScene::Licensed, "http://127.0.0.1:9/art/", &world().provided());
        assert!(none.is_empty());
    }

    #[test]
    fn unsure_asks_about_the_finished_title_and_finds_it_by_its_english_one() {
        use kaeri_core::Provider;
        use kaeri_meta::title::{MatchTarget, Rejection, rank};
        let target = MatchTarget {
            titles: vec![
                "Hoshikuzu no Tabibito".into(),
                "Stardust Wayfarer".into(),
                "Hoshitabi".into(),
            ],
            episode_count: Some(12),
            year: Some(2024),
            format: Some(MediaFormat::Tv),
            hints: Default::default(),
        };
        let source = unsure_source("http://127.0.0.1:9/art/", &sources::episode_clip());
        let runtime =
            tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let search = |query: &str| {
            runtime
                .block_on(source.search(query, Translation::Sub, &Default::default()))
                .unwrap()
        };

        let ladder = search("Hoshikuzu no Tabibito");
        let ranked = rank(&target, &ladder);
        let open: Vec<_> = ranked.iter().filter(|s| s.rejected.is_none()).collect();
        assert_eq!(open.len(), 2, "{ranked:?}");
        assert!(open.iter().all(|s| !s.is_confident()), "{ranked:?}");
        let mut out: Vec<_> = ranked.iter().filter_map(|s| s.rejected).collect();
        out.sort_by_key(|r| format!("{r:?}"));
        assert_eq!(out, [Rejection::Format, Rejection::Year]);

        let asked = search("  stardust WAYFARER ");
        let ranked = rank(&target, &asked);
        assert!(ranked[0].is_confident(), "{ranked:?}");
        assert_eq!(ranked[0].hit.title, "Stardust Wayfarer");
        assert!(search("Kumo no Ue no Toshokan").is_empty());

        let registry =
            scene_sources(&FfiScene::Unsure, "http://127.0.0.1:9/art/", &world().provided());
        assert_eq!(registry.ids(), [UNSURE_SOURCE, sources::PROVIDER_ID]);
    }

    #[test]
    fn browsing_says_the_dubs_it_was_seeded_with_on_the_cards() {
        let store = Store::open_in_memory().expect("a database");
        seed_scene(&store, &FfiScene::Browsing, 1_800_000_000);
        let line = |id| {
            kaeri_engine::data::entry_from(&fixtures::media(id), Some(&store))
                .count_line
                .map(|line| line.long)
                .unwrap_or_default()
        };
        assert!(line(FINISHED).ends_with("Dub 8"), "{}", line(FINISHED));
        assert!(line(AIRING_NO_MAL).ends_with("Dub"), "{}", line(AIRING_NO_MAL));
        assert!(!line(ONA).contains("Dub"));
    }

    #[test]
    fn the_reader_scenes_shelve_their_generated_books() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let store = Store::open(dir.path().join("kaeri.db")).expect("a database");
        seed_books(&store, dir.path(), &FfiScene::ReaderMangaRtl, 1_800_000_000);
        let shelf = store.shelf(READING_MANGA).expect("the shelf");
        assert_eq!(shelf.iter().map(|f| f.label.as_str()).collect::<Vec<_>>().len(), 4);
        assert_eq!(store.shelf(READING_STRIP).expect("the strip's shelf").len(), 3);
        let novel = store.shelf(READING_NOVEL).expect("the novel's shelf");
        assert!(
            novel.iter().all(|f| f.format == "epub" && std::path::Path::new(&f.path).is_file())
        );
        let kind = store.book_work_kind(READING_STRIP).expect("a kind").expect("a row");
        assert_eq!(
            (kind.origin.as_deref(), kind.title.as_deref()),
            (Some("KR"), Some("Paper Kites Over Juniper Row"))
        );
        seed_books(&store, dir.path(), &FfiScene::Fresh, 1_800_000_000);
    }

    #[test]
    fn fresh_leaves_the_database_empty() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let store = Store::open(dir.path().join("kaeri.db")).expect("a database");
        seed_scene(&store, &FfiScene::Fresh, 1_800_000_000);
        assert!(store.continue_list(15).expect("the rail").is_empty());
    }

    #[test]
    fn playing_leaves_episode_seven_to_start_and_streams_the_media_for_every_episode() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let store = Store::open(dir.path().join("kaeri.db")).expect("a database");
        let scene = FfiScene::Playing { media: "/tmp/episode.mkv".into() };
        seed_scene(&store, &scene, 1_800_000_000);
        let continuing = store.continue_list(15).expect("the rail");
        assert_eq!(continuing.iter().map(|p| p.anilist_id).collect::<Vec<_>>(), [FINISHED]);
        assert_eq!(store.resume_position(FINISHED, "7").expect("a read"), None);
        let playing = scene_sources(&scene, "http://127.0.0.1:9/art/", &world().provided());
        assert_eq!(playing.ids(), [sources::PROVIDER_ID]);
        // The same, with the viewer's own skip times on episode 7.
        let marked = FfiScene::SkipMarked { media: "/tmp/episode.mkv".into(), length_secs: 90 };
        let store = Store::open(dir.path().join("marked.db")).expect("a database");
        seed_scene(&store, &marked, 1_800_000_000);
        let marks = store.skip_marks(FINISHED, "7").expect("a read");
        assert_eq!(
            marks
                .iter()
                .map(|m| (m.kind.as_str(), m.start_ms, m.length_ms))
                .collect::<Vec<_>>(),
            [("op", 10_000, 90_000), ("recap", 0, 90_000)]
        );
        // Watching on a file of its own: Watching's history, and the file for every episode.
        let file = FfiScene::WatchingMedia { media: "/tmp/episode.mp4".into() };
        let store = Store::open(dir.path().join("watching.db")).expect("a database");
        seed_scene(&store, &file, 1_800_000_000);
        assert_eq!(store.resume_position(FINISHED, "7").expect("a read"), Some(606.0));
        assert_eq!(
            scene_sources(&file, "http://127.0.0.1:9/art/", &world().provided()).ids(),
            [sources::PROVIDER_ID]
        );
        // Every scene has the fixture provider, with the long franchise beside the six.
        let watching =
            scene_sources(&FfiScene::Watching, "http://127.0.0.1:9/art/", &world().provided());
        assert_eq!(watching.ids(), [sources::PROVIDER_ID]);
    }

    #[test]
    fn switching_starts_episode_seven_on_lantern_index_with_two_sources_after_it() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let store = Store::open(dir.path().join("kaeri.db")).expect("a database");
        let scene = FfiScene::Switching { media: "/tmp/episode.mkv".into() };
        seed_scene(&store, &scene, 1_800_000_000);
        let continuing = store.continue_list(15).expect("the rail");
        assert_eq!(continuing.iter().map(|p| p.anilist_id).collect::<Vec<_>>(), [FINISHED]);
        let dub = store.dub_row(FINISHED, "franchise").expect("a read").expect("the dub");
        assert!(dub.complete, "the panel offers Dubbed for episode 7");
        let sources = switching_sources(
            "http://127.0.0.1:9/art/",
            "/tmp/episode.mkv",
            "http://127.0.0.1:9",
        );
        assert_eq!(sources.ids(), [sources::PROVIDER_ID, HARBOR_ID, DRIFTWOOD_ID]);
        let names = sources
            .ids()
            .iter()
            .map(|id| sources.get(id).expect("listed").manifest().display_name.clone())
            .collect::<Vec<_>>();
        assert_eq!(names, ["Lantern Index", "Harbor Index", "Driftwood Subs"]);
    }

    #[test]
    fn a_range_names_its_first_byte_and_its_last_when_it_has_one() {
        assert_eq!(slow::range("bytes=0-"), Some((0, None)));
        assert_eq!(slow::range(" bytes=100-199"), Some((100, Some(199))));
        assert_eq!(slow::range("items=0-1"), None);
    }

    #[tokio::test]
    async fn the_slow_server_answers_the_first_byte_at_once_and_the_rest_after_a_wait() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let dir = tempfile::tempdir().expect("a temporary directory");
        let file = dir.path().join("07.mkv");
        std::fs::write(&file, b"0123456789").expect("the file");
        let base = slow::serve(file).await.expect("a server");
        let address = base.trim_start_matches("http://").to_owned();
        let ask = |range: &'static str| {
            let address = address.clone();
            async move {
                let started = std::time::Instant::now();
                let mut socket =
                    tokio::net::TcpStream::connect(address).await.expect("a socket");
                let request = format!("GET /harbor/07.mkv HTTP/1.1\r\nRange: {range}\r\n\r\n");
                socket.write_all(request.as_bytes()).await.expect("sent");
                let mut reply = String::new();
                socket.read_to_string(&mut reply).await.expect("read");
                (reply, started.elapsed())
            }
        };
        let (reply, took) = ask("bytes=0-3").await;
        assert!(reply.starts_with("HTTP/1.1 206"), "{reply}");
        assert!(reply.contains("Content-Range: bytes 0-3/10"), "{reply}");
        assert!(reply.ends_with("\r\n\r\n0123"), "{reply}");
        assert!(took < slow::WAIT, "{took:?}");
        let (reply, took) = ask("bytes=4-").await;
        assert!(reply.ends_with("456789"), "{reply}");
        assert!(took >= slow::WAIT, "{took:?}");
    }

    #[test]
    fn the_fixture_downloads_are_one_finished_at_the_clip_one_running_and_one_waiting() {
        use kaeri_store::DownloadState;
        let dir = tempfile::tempdir().expect("a temporary directory");
        let store = Store::open(dir.path().join("kaeri.db")).expect("a database");
        seed_downloads(&store, "/sdcard/clip.mkv", 2_048).expect("seeded");
        let rows = store.downloads().expect("the queue");
        let states: Vec<_> = rows.iter().map(|row| (row.episode.as_str(), row.state)).collect();
        assert!(states.contains(&("6", DownloadState::Done)), "{states:?}");
        assert!(states.contains(&("7", DownloadState::Active)), "{states:?}");
        assert!(states.contains(&("3", DownloadState::Queued)), "{states:?}");
        let done = rows.iter().find(|row| row.episode == "6").expect("the finished one");
        assert_eq!(done.path.as_deref(), Some("/sdcard/clip.mkv"));
        assert_eq!((done.downloaded, done.total), (2_048, 2_048));
    }

    #[test]
    fn playing_offers_skips_in_a_config_of_its_own_and_keeps_one_already_there() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let at = |name: &str| dir.path().join(name).display().to_string();
        let dirs = FfiDirs { config: at("config"), data: at("data"), cache: at("cache") };
        offer_skips(&dirs).expect("written");
        let written = std::fs::read_to_string(dir.path().join("config/config.toml")).unwrap();
        assert!(written.contains("skip_opening = false"), "{written}");
        std::fs::write(dir.path().join("config/config.toml"), "# mine\n").unwrap();
        offer_skips(&dirs).expect("left alone");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("config/config.toml")).unwrap(),
            "# mine\n"
        );
    }
}

/// The plugin store scenes' store: Hilltop Plugins on loopback, with its invite links.
mod stores {
    use std::sync::Arc;

    use kaeri_engine::plugin_stores::Stores;
    use kaeri_model::stores::{InviteLasts, InviteUses};
    use kaeri_plugin_store::{
        Invite, StoreClient,
        protocol::{self, InviteRequest, Role},
        server::{self, Server, Storage},
    };
    use kaeri_track::secret::{Backend, TokenStore};

    use crate::engine::Opened;

    const NAME: &str = "Hilltop Plugins";

    /// Serve the store from under the scene's data directory, its invite links made and used as
    /// [`FfiScene::StoreOwner`](super::FfiScene::StoreOwner) lists them, and join it as its
    /// owner when `joined`. Answers the Book club link. The server runs on the engine's runtime
    /// for as long as the engine does.
    pub(super) async fn serve(opened: &Opened, joined: bool) -> Result<String, String> {
        let (listener, addr) = server::bind("127.0.0.1:0".parse().map_err(|e| format!("{e}"))?)
            .await
            .map_err(|e| e.to_string())?;
        let base = format!("http://{addr}");
        // A scene starts afresh each time, on a new port: a store or a record of joining one
        // left by the last run would point at an address nothing answers.
        let dir = opened.paths.data_dir.join("fixture-store");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_file(kaeri_engine::plugin_stores::state_path(&opened.paths));
        let store = server::open(&Storage::Dir(dir), Some(&base), Some(NAME)).await?;
        let owner_invite = store
            .fresh_owner_invite(&base, server::now())
            .await
            .map_err(|e| e.to_string())?
            .ok_or("the scene's store already has an owner")?;
        let server = Arc::new(Server::new(store, Some(base.clone()), None, None, false));
        tokio::spawn(server::serve(listener, server, None, std::future::pending()));

        // The owner: this device when the scene joins, someone else's when it does not.
        let client = StoreClient::offline(std::time::Duration::from_secs(5))
            .map_err(|e| e.to_string())?;
        let owner = if joined {
            let tokens =
                TokenStore::with_backend(opened.paths.data_dir.join("tokens"), Backend::File);
            let stores =
                Stores::with_offline_tokens(&opened.config, &opened.paths, tokens.clone())
                    .map_err(|e| e.english())?;
            let joined =
                stores.join(&owner_invite.link(), None).await.map_err(|e| e.english())?;
            tokens.get(&joined.token_key()).map_err(|e| e.to_string())?
        } else {
            client.redeem(&owner_invite, "Computer").await.map_err(|e| e.to_string())?.token
        };

        let make = |name: &'static str, uses: InviteUses, lasts: InviteLasts| {
            let request = InviteRequest::Member {
                name: name.into(),
                role: Role::Member,
                uses: match uses {
                    InviteUses::Once => protocol::InviteUses::Once,
                    InviteUses::Five => protocol::InviteUses::Five,
                    InviteUses::Any => protocol::InviteUses::Any,
                },
                lasts: match lasts {
                    InviteLasts::Day => protocol::InviteLasts::Day,
                    InviteLasts::Week => protocol::InviteLasts::Week,
                    InviteLasts::Month => protocol::InviteLasts::Month,
                    InviteLasts::Forever => protocol::InviteLasts::Forever,
                },
            };
            let (client, base, owner) = (client.clone(), base.clone(), owner.clone());
            async move {
                let made = client
                    .create_invite(&base, &owner, &request)
                    .await
                    .map_err(|e| e.to_string())?;
                let link = Invite::parse(&made.link).map_err(|e| e.to_string())?;
                Ok::<_, String>((made.id, link))
            }
        };
        let join = |invite: Invite, name: Option<&'static str>| {
            let client = client.clone();
            async move {
                client
                    .redeem_as(&invite, "Phone", name)
                    .await
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            }
        };

        let (_, book_club) = make("Book club", InviteUses::Five, InviteLasts::Month).await?;
        join(book_club.clone(), Some("Alex")).await?;
        if joined {
            join(book_club.clone(), Some("Kim")).await?;
            make("Sam", InviteUses::Once, InviteLasts::Week).await?;
            let (_, rin) = make("Rin", InviteUses::Once, InviteLasts::Week).await?;
            join(rin, None).await?;
            let (film, film_night) =
                make("Film night", InviteUses::Five, InviteLasts::Week).await?;
            join(film_night, Some("Jo")).await?;
            client.cancel_invite(&base, &owner, &film).await.map_err(|e| e.to_string())?;
        }
        Ok(book_club.link())
    }
}
