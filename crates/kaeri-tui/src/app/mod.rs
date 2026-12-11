//! Application state and the reducer over it.
//!
//! State lives here and rendering reads it; nothing in [`crate::screens`] mutates. That
//! split is what keeps the event loop honest — the UI thread only ever applies already-
//! computed [`Event`]s, so a slow provider or a large image decode cannot stall a frame.
//!
//! [`App`] is defined here, every field of it, so the module of each feature below reaches the
//! state it works on directly. [`App::apply`] hands each event to the feature it is about, and
//! [`App::press`] starts a key on its way: into a text field, an open overlay, or the screen.
//! The features are the sections' lists, the title page and its episode table, Now Playing,
//! downloads, the Providers table, plugin stores, trackers, settings, notices, the overlays and
//! the text fields. Each module's tests are the ones that exercise it, and what they share is
//! in `fixtures`.

use kaeri_core::{ids::AnilistId, traits::SourceCandidate};
use kaeri_i18n::t;
use kaeri_model::{
    catalog::{ContentFor, ContentList, Entry, LibrarySegment},
    command::Command,
    downloads::{DownloadRow, SeedRow},
    episodes::{DubExtent, EpisodeRow},
    event::Event,
    notice::{Notice, NoticeKind},
    settings::{SettingKey, SettingsView},
    sources::{MatchCandidate, MetaSourceRow, ProviderRow},
    stores::{
        InviteLinkView, LocalPluginRow, OpenJoinView, StoreInviteRow, StoreMemberRow, StoreRow,
    },
    sync::{ConflictRow, DeviceCodePrompt, SyncState},
};

use crate::{
    clock::Clock,
    eyecatch::Eyecatch,
    keymap::{Action, Keymap},
    nav::{Nav, Overlay, Section, StageView},
    theme::Palette,
};

mod accounts;
mod cursor;
mod devices;
mod downloads;
mod episodes;
#[cfg(test)]
mod fixtures;
mod home;
mod input;
mod lists;
pub mod medium;
mod missing;
mod notices;
mod overlays;
mod playback;
mod private;
mod providers;
mod reader;
mod reader_novel;
mod reader_settings;
mod reader_view;
mod reading;
mod room_name;
mod series;
mod settings;
mod stores;
mod text;
mod title;
mod together;

pub(crate) use self::lists::{air_day, airs_in};
pub(crate) use self::notices::LOG_ROW;
pub use self::room_name::length as room_name_length;
use self::title::TitleFrame;
pub use self::together::RoomGo;
pub use self::{
    accounts::sync_badge,
    cursor::{Cursor, Cursors},
    devices::{
        DeviceConfirm, DeviceLine, DevicePageItem, Devices, FolderState, PairCode, StartOver,
        StartOverStep, code_groups, key_groups, pair_link,
    },
    episodes::EpisodeFilter,
    lists::{
        cycle_search_filter, search_filter_labels, search_filter_summary, search_filter_value,
    },
    missing::{CHECKING_AFTER, CHECKING_HELD, MissingStatus},
    notices::{
        ACTIVITY_DELAY, Job, LOG_CAPACITY, LogRow, PlayerLogRow, Toast, alert, info, say,
        worded,
    },
    overlays::{FrameReport, PALETTE_ROWS},
    playback::NowPlaying,
    private::PrivateLine,
    providers::proxy_badge,
    reader::{
        CHROME_ROWS, EndFacts, MIN_COLUMNS, MIN_ROWS, PLATE_AFTER, PageJob, PartKey, Reader,
        ReaderScreen, SECONDS_AFTER, ShownNotice, TWO_PAGE_ROWS,
    },
    reader_novel::{
        NovelFrame, NovelProgress, NovelReading, OPEN_AMOUNT, OPEN_SPACING, TEXT_MARGIN,
        TEXT_WIDTH, TEXT_WIDTH_MIN, TEXT_WIDTH_STEP, TIGHT_AMOUNT,
    },
    reader_settings::{SettingItem, SettingPlace, SettingShown},
    reader_view::{
        CanvasBox, DIVIDER_ROWS, FIT_MARGIN, Piece, StripItem, StripLayout, Viewport,
        ZOOM_PANEL, Zoom, stage_of, strip_cols,
    },
    reading::{
        AnilistState, GROUP_HITS, LOADING_LINE_AFTER, Part, ReadLine, Reading,
        read_filter_labels, read_filter_summary, read_filter_value, read_query_blank,
    },
    series::{
        READ_LISTS, SeriesPage, action_words, chapter_line, chapter_name, downloaded,
        read_list_name, series_facts,
    },
    settings::SettingLine,
    stores::{MemberLine, PluginChoice, StoreConfirm, StoreLine},
    text::{Field, TextField},
};
pub(crate) use self::{
    devices::{is_drive, service_line, service_name},
    episodes::countdown_text,
    reader::reader_hints,
    title::{push_detail, status_text, watch_order, watched_all},
};

/// A title Surprise me opened: on its page `z` is Another, from the same pool.
#[derive(Debug, Clone, PartialEq)]
pub struct Surprised {
    pub id: AnilistId,
    pub pool: kaeri_model::browsing::SurprisePool,
    /// The pool has another title to pick: with a pool of one there is no Another.
    pub more: bool,
}

/// The whole application state.
pub struct App {
    pub nav: Nav,
    pub palette: Palette,
    pub keymap: Keymap,
    /// The config, as the engine last said: the Settings rows, and what else on screen the
    /// config decides. The engine owns the config, and the interface keeps no copy: a change is
    /// asked for, and shows once the engine says it is in effect.
    pub settings: SettingsView,
    pub content: ContentList,
    /// The caption for the list on screen, with the view it belongs to. See [`Event::Caption`].
    pub caption: Option<(ContentFor, String)>,
    /// Home as the engine last sent it. See [`Event::Home`].
    pub home: Option<kaeri_model::home::HomeView>,
    /// The title last hidden with Not interested on Home, which `u` brings back.
    pub(crate) last_dismissed: Option<kaeri_core::ids::AnilistId>,
    /// The Home title the sources were last asked about, so a held key asks once.
    last_probed: Option<kaeri_core::ids::AnilistId>,
    /// What the sources check answered, kept to put back on each new Home.
    playable:
        std::collections::HashMap<kaeri_core::ids::AnilistId, kaeri_model::home::Playable>,
    /// Where each view's highlight is, and the window of each list that keeps one.
    pub cursors: Cursors,
    /// Every text field's line: Search's query and each prompt's. See [`Field`].
    ///
    /// The Kitsu sign-in's two are cleared on every open and dismiss, and the password is
    /// taken, not copied, when the exchange is dispatched.
    texts: [TextField; Field::ALL.len()],
    /// The query the results on screen belong to.
    ///
    /// Lets Enter mean "run this" while the query is new and "open this" once it is not, which is
    /// the difference between a search box you can act on and one that only ever re-submits.
    pub searched_query: kaeri_model::search::SearchQuery,
    /// Server-side filters the next search will carry, its text aside. Sticky across queries on
    /// purpose: narrowing to a genre and then trying three titles should not mean setting it
    /// thrice.
    pub search_filter: kaeri_model::search::SearchQuery,
    /// The results' paging: the last page on screen, whether AniList has more, and whether the
    /// next is on its way.
    search_pages: u32,
    search_more: bool,
    search_loading_more: bool,
    /// Whether the keyboard is in the search results rather than the query field.
    ///
    /// The field takes every printable key, so `j`, `k` and the title keys could never reach
    /// the results while it had focus. ↓ moves from the field into the results, where they are
    /// a list like any other; ↑ from the first row, `/` and Esc go back to typing.
    pub search_in_results: bool,
    /// The title the Title or Episodes view on top is showing, or was last showing.
    ///
    /// It outlives that view on purpose — playback reads the loaded title's episode table after
    /// the viewer has stepped back to a list — so nothing that acts on "the title here" reads it
    /// directly. [`App::target`] is that question, and it only answers with `detail` where it is
    /// the title on screen.
    pub detail: Option<Entry>,
    /// The title pages a relation was opened from, so Back shows each one again as it was.
    title_trail: Vec<TitleFrame>,
    pub status: String,
    pub toasts: Vec<Toast>,
    /// A problem that lasts the session, shown on every screen until the app is restarted —
    /// a config file that did not load, so everything on screen is the defaults. A toast is
    /// gone in seconds, and the one place this was said before was the terminal, just before
    /// the interface covered it.
    pub notice: Option<String>,
    pub should_quit: bool,
    /// Set when the synopsis is expanded on the Title screen.
    pub synopsis_expanded: bool,
    /// Decoded artwork, keyed by URL.
    pub images: crate::image::ImageStore,
    /// The proxy check's result, shown in the header while torrents go through a proxy.
    ///
    /// Visible rather than discoverable: finding out the check is failing only when playback
    /// does not start would be much worse than a badge.
    pub proxy_badge: Option<String>,
    /// Set when the proxy check failed, so the badge can use the alert role.
    pub proxy_failed: bool,
    /// The download queue, as the Downloads screen shows it.
    pub downloads: Vec<DownloadRow>,
    /// Watched episodes still seeding, for the Downloads screen.
    pub seeding: Vec<SeedRow>,
    /// A device code awaiting approval, shown on the Accounts screen.
    pub device_code: Option<DeviceCodePrompt>,
    /// Snapshot for the Providers screen.
    pub providers: Vec<ProviderRow>,
    /// Whether the demo is a source, offered, the only one, and played: what the first run and
    /// the Sources screen word.
    pub demo: kaeri_model::sources::DemoState,
    /// Whether the first-run question has been asked this session.
    first_run_shown: bool,
    /// What Kaeri is for on this computer, as the engine last said. `None` until it has.
    pub medium: Option<kaeri_model::medium::MediumView>,
    /// The question the engine asked that is open, `None` when the choice is a plain change.
    medium_ask: Option<kaeri_model::medium::MediumAsk>,
    /// The medium being turned off, while its confirmation is open.
    medium_off: Option<medium::MediumOff>,
    /// What the chapter downloads take, as the engine last said.
    book_bytes: u64,
    /// The last question put to the person, so one is not asked again once closed.
    medium_asked: Option<kaeri_model::medium::MediumAsk>,
    /// The crash reports saved on this device, newest first, for Report a bug. The host fills it.
    pub crashes: Vec<kaeri_model::crash::CrashRecord>,
    /// Crash reports the person deleted in Report a bug, for the host to remove from disk.
    deleted_crashes: Vec<String>,
    /// Report a bug's Save player log row: what the host said of the log and where a save went.
    pub player_log: PlayerLogRow,
    /// The last playback could not play, so a report opened now is about a playback error.
    playback_failed: bool,
    /// The metadata ladder's rungs, for the Providers screen and the header chip.
    pub meta_status: Vec<MetaSourceRow>,
    /// The source pinned for the title on screen. `None` means automatic.
    pub provider_preference: Option<String>,
    /// What each source has of the title on screen, for the source picker's counts: the answer
    /// to the last `LoadSourceOptions`.
    pub source_options: Vec<kaeri_model::sources::SourceOption>,
    /// The source whose releases the release picker lists.
    pub release_of: Option<String>,
    /// Why there are no sources, when there are none.
    ///
    /// "You have not configured anything" and "the proxy check failed" need different
    /// actions from the user, so the screen must not guess between them.
    pub provider_note: Option<String>,
    /// Live playback state, when something is playing.
    pub playing: Option<NowPlaying>,
    /// The playback still in the window while the one staged over it is looked up. A newer
    /// playback takes the window only once it has something to play, so until then this one's
    /// reports are its own, and if the lookup fails it is what Now Playing shows again.
    superseded: Option<NowPlaying>,
    /// The wipe covering stream resolution, when one is running.
    pub eyecatch: Option<Eyecatch>,
    /// Which Library segment is showing.
    pub library_segment: LibrarySegment,
    /// Sync state per tracker, for the badge and the Accounts overlay.
    pub sync: Vec<SyncState>,
    /// Divergences the user has to settle.
    pub conflicts: Vec<ConflictRow>,
    /// List statuses given with `a` this session, by title, until a Library pull brings the
    /// tracker's own answer for it.
    ///
    /// Not only on the rows, which every reload rebuilds: Home reloaded, and `a` opened at the
    /// top of the picker rather than on the status just given.
    statuses_set: std::collections::HashMap<AnilistId, LibrarySegment>,
    /// Each episode's discussion thread on AniList, by title and episode number, as the engine
    /// found them once the episode counted as watched. Open in browser on that episode's row
    /// opens its thread; the terminal neither reads nor posts in it.
    pub(crate) threads: std::collections::HashMap<(AnilistId, u32), String>,
    /// The help overlay's page. Its own field because Help opens on top of a picker, and paging
    /// through it must not move the picker's selection underneath.
    pub help_page: usize,
    /// How many pages the help table ran to at the last frame, as the renderer reported it — only
    /// it knows how the table breaks at this size — so paging stops at the last page rather than
    /// running past it and making the next few presses look dead.
    help_pages: usize,
    /// Frame counter for the loading pulse, advanced by the idle tick.
    pub pulse: u64,
    /// Where the reducer and the renderer read the time and the zone: the system's, unless a
    /// test stops it so that what a screen shows does not depend on when it was drawn.
    pub clock: Clock,
    /// Idle ticks left before a pending section change is actually fetched.
    ///
    /// Rail navigation has to feel instant, but it must not spend a request per keystroke: at
    /// AniList's measured 30/minute, arrowing across eight sections twice exhausts the whole
    /// budget and the token bucket then makes *everything* crawl — which is precisely the "suddenly
    /// takes a very long time" this exists to prevent. The highlight moves immediately; the fetch
    /// waits for the selection to settle.
    reload_countdown: Option<u8>,
    /// Whether the episode table is waiting on a provider.
    ///
    /// Separate from `episodes.is_empty()`, which cannot tell "still loading" from "this source has
    /// no episodes" — and those need opposite messages.
    pub episodes_loading: bool,
    /// Running work, oldest first. See [`Job`].
    pub jobs: Vec<Job>,
    next_job: u64,
    /// The palette variant detection settled on at startup.
    ///
    /// Kept so switching *out* of immersive mode can restore the right one without re-querying
    /// the terminal's background from inside the render loop.
    adaptive_variant: crate::theme::Variant,
    /// Recent errors and notices, for the Logs overlay.
    pub logs: Vec<LogRow>,
    /// The instant the calendar on screen was fetched against, frozen so its page numbering
    /// stays meaningful while older pages are pulled in. `None` until a calendar has loaded.
    calendar_anchor: Option<i64>,
    /// Pages of past the calendar holds. The backfill asks for the one after.
    calendar_pages: u32,
    /// Whether there are older broadcasts to fetch. False once AniList says the window is spent.
    calendar_more_past: bool,
    /// A backfill is in flight. Without this a fast scroll would ask for the same page on every
    /// keystroke and empty the request budget answering one question.
    calendar_loading_past: bool,
    /// Pages of the days ahead the calendar holds. The forward paging asks for the one after.
    calendar_ahead_pages: u32,
    /// Whether there are later broadcasts to fetch, up to the engine's ceiling.
    calendar_more_ahead: bool,
    /// A forward page is in flight, as [`Self::calendar_loading_past`] is for the past.
    calendar_loading_ahead: bool,
    /// The title a mark made here is waiting on the engine's word for. The engine writes the
    /// mark and says where the title stands, at once; until it has, the loop holds the next
    /// frame and key, so the frame after the key shows the mark and a second press reads it.
    marking: Option<AnilistId>,
    /// An ending rolled on, and the next episode's staging is on its way: the engine says it
    /// right after the ending. Until it comes, Now Playing stays as it was and the loop holds
    /// the next frame and key, so the frame after the ending shows the next episode staged, and
    /// no key acts on the one that has just ended.
    rolling: bool,
    /// Work the reducer produced outside a key's answer, in the order it was produced, which the
    /// event loop drains each iteration: what the viewer asked for, without a key that could
    /// carry it. The calendar's backfill is triggered by scrolling near its top, which reports
    /// no task of its own; and a section's reload waits for the rail to settle, and goes out
    /// from the idle tick.
    ///
    /// A queue rather than one slot, so nothing put here can displace what is already waiting.
    /// What a playback leads to on its own, the next episode and the rest, is not here: the
    /// engine starts it, and says what it staged.
    commands: Vec<Command>,
    /// Rows for the Episodes screen — the ones the current filter admits. Everything that
    /// reads or navigates episodes works on this list, which is what keeps the filter from
    /// needing index remapping at every call site.
    pub episodes: Vec<EpisodeRow>,
    /// Every row, unfiltered — the source [`Self::episodes`] is re-derived from.
    pub(crate) episodes_all: Vec<EpisodeRow>,
    /// Which title the rows are, set with them. `detail` is not enough to say: it moves to a
    /// title the moment one is opened, while the rows stay the last title's until its own load
    /// answers, and asked by `detail` they spoke for a show they were never part of.
    episodes_for: Option<AnilistId>,
    /// The checks of a missing episode the title page asked for, and what they came to.
    checks: missing::Checks,
    /// How far a title's dub goes, as the engine last said for it: the Episodes screen's
    /// "Dub to episode 6", for the title it names alone.
    pub dub: Option<(AnilistId, DubExtent)>,
    /// The active episode filter, cycled with `f`.
    pub episode_filter: EpisodeFilter,
    /// The digits typed on the episode list, for the `G` that goes to that episode.
    pub go_count: String,
    /// Why the last typed `G` went nowhere, said in the status line until the next key.
    pub go_error: Option<String>,
    /// A typed `G` just moved the episode cursor: the next frame puts its row in the table's
    /// top third, and says where the window went.
    pub episodes_jumped: bool,
    /// The pool a Surprise me is being picked from: another press waits for it.
    surprising: Option<kaeri_model::browsing::SurprisePool>,
    /// The last title Surprise me opened, and its pool, for Another on its page.
    surprised: Option<Surprised>,
    /// The provider that actually resolved the most recent stream. The header prefers
    /// this over the configured order: during failover the first configured source is
    /// exactly the one that is *not* serving.
    pub active_provider: Option<String>,
    /// Candidates awaiting a decision, with the provider and title they belong to.
    pub match_candidates: Vec<MatchCandidate>,
    /// Which title and provider the pending candidates are for.
    pub match_context: Option<(AnilistId, String)>,
    /// Selectable releases for the Sources overlay.
    pub sources: Vec<SourceCandidate>,
    /// Which title and episode the pending source list is for.
    pub source_context: Option<(AnilistId, String)>,
    /// The screen the pending source list was asked from: its answer opens only there.
    pub source_asked_on: Option<crate::nav::StageView>,
    /// Which title a manual search would re-match.
    pub manual_target: Option<AnilistId>,
    /// Which text-valued setting the editor is writing.
    pub edit_target: Option<SettingKey>,
    /// The room this terminal is in, as the engine last said.
    pub room: Option<kaeri_model::room::RoomView>,
    /// Who is in it, this device first.
    pub room_members: Vec<kaeri_model::room::RoomMember>,
    /// The last rooms, newest first.
    pub room_recent: Vec<kaeri_model::room::RoomRecent>,
    /// The room's conversation, kept for the room only.
    pub room_chat: kaeri_model::room::RoomConversation,
    /// What this device may do in the conversation, once the engine has said.
    pub room_chat_state: Option<kaeri_model::room::RoomChatState>,
    /// The invite last sent to join, kept while the engine answers: a full room's Join anyway
    /// sends it again.
    pub room_joining: Option<String>,
    /// The invite of a room that said it was full: the Join line offers Join anyway.
    pub room_full: Option<String>,
    /// The name this device goes by in rooms, once the engine has said.
    pub room_name: Option<kaeri_model::room::RoomNameView>,
    /// Joined plugin stores.
    pub stores: Vec<StoreRow>,
    /// Whether the store list has arrived at least once, so "none joined" is not said early.
    pub stores_loaded: bool,
    /// The store whose members are on screen, and them.
    pub members_for: Option<String>,
    pub store_members: Vec<StoreMemberRow>,
    pub store_invites: Vec<StoreInviteRow>,
    /// The store action the confirm overlay is asking about.
    pub store_confirm: Option<StoreConfirm>,
    /// The invite link overlay's link.
    pub invite_link: Option<InviteLinkView>,
    /// Whether that link went to the terminal's clipboard: set by whoever runs the app, once
    /// a copy has gone through. Every new link starts uncopied.
    pub invite_copied: bool,
    /// Who can join the store whose members are on screen, as its server last said.
    pub open_join: Option<(String, OpenJoinView)>,
    /// Whether the open link overlay's link went to the clipboard, as `invite_copied` says it.
    pub open_link_copied: bool,
    /// The Devices screen: sync, pairing and profiles.
    pub devices: Devices,
    /// The store just opened from its page, whose link is shown when the answer comes.
    pub(crate) opening: Option<String>,
    /// Text waiting to go to the terminal's clipboard: see [`App::take_clipboard`].
    pub(crate) clipboard: Option<String>,
    /// The plugin the plugin overlay is about: store id, plugin id.
    pub plugin_action: Option<(String, String)>,
    /// What that overlay offers, fixed when it opened. A store list arriving while it is open
    /// must not reorder the choices under the cursor and turn "stop offering it" into "remove".
    pub plugin_options: Vec<PluginChoice>,
    /// Plugins that could be published, and the store they would go to.
    pub local_plugins: Vec<LocalPluginRow>,
    pub publish_for: Option<String>,
    /// Reading's Home and Search, while this computer is set to reading alone.
    pub reading: Reading,
    /// The reader, from its open until it is left.
    pub reader: Option<Reader>,
    /// Page files waiting to be decoded: see [`App::take_page_jobs`].
    page_jobs: Vec<PageJob>,
    /// The blocks notice has been given in this run.
    blocks_said: bool,
    /// The blocks notice waits for the status rule to be free.
    blocks_owed: bool,
    /// The window's size, as the last frame was drawn.
    pub window: Option<(u16, u16)>,
    /// The engine says the computer is offline.
    pub offline: bool,
    /// Private watching and reading: the mode, the titles kept private, and the notice.
    pub(crate) private: private::Private,
}

impl App {
    /// The app on `settings`, as the config it was launched on makes them, painted with
    /// `palette` and driven by `keymap`.
    pub fn new(settings: SettingsView, palette: Palette, keymap: Keymap) -> Self {
        Self::with_images(settings, palette, keymap, crate::image::ImageEngine::disabled())
    }

    pub fn with_images(
        settings: SettingsView,
        palette: Palette,
        keymap: Keymap,
        engine: crate::image::ImageEngine,
    ) -> Self {
        Self {
            images: crate::image::ImageStore::new(engine),
            nav: Nav::new(),
            palette,
            keymap,
            settings: settings::drop_unnamed(settings),
            content: ContentList::Loading,
            caption: None,
            home: None,
            last_dismissed: None,
            last_probed: None,
            playable: std::collections::HashMap::new(),
            cursors: Cursors::default(),
            texts: Default::default(),
            searched_query: Default::default(),
            search_filter: Default::default(),
            search_pages: 0,
            search_more: false,
            search_loading_more: false,
            search_in_results: false,
            detail: None,
            title_trail: Vec::new(),
            status: String::new(),
            toasts: Vec::new(),
            notice: None,
            should_quit: false,
            synopsis_expanded: false,
            playing: None,
            superseded: None,
            eyecatch: None,
            library_segment: LibrarySegment::default(),
            sync: Vec::new(),
            conflicts: Vec::new(),
            statuses_set: std::collections::HashMap::new(),
            threads: std::collections::HashMap::new(),
            help_page: 0,
            help_pages: 1,
            pulse: 0,
            clock: Clock::system(),
            downloads: Vec::new(),
            seeding: Vec::new(),
            device_code: None,
            reload_countdown: None,
            episodes_loading: false,
            jobs: Vec::new(),
            next_job: 0,
            adaptive_variant: match palette.variant {
                // Started in immersive, so there is no detected variant to remember. Dark is the
                // safer default of the two, and a restart re-runs real detection.
                crate::theme::Variant::Immersive => crate::theme::Variant::Dark,
                detected => detected,
            },
            logs: Vec::new(),
            calendar_anchor: None,
            calendar_pages: 0,
            calendar_more_past: false,
            calendar_loading_past: false,
            calendar_ahead_pages: 0,
            calendar_more_ahead: false,
            calendar_loading_ahead: false,
            marking: None,
            rolling: false,
            commands: Vec::new(),
            proxy_badge: None,
            proxy_failed: false,
            providers: Vec::new(),
            demo: kaeri_model::sources::DemoState::default(),
            first_run_shown: false,
            medium: None,
            medium_ask: None,
            medium_off: None,
            book_bytes: 0,
            medium_asked: None,
            crashes: Vec::new(),
            deleted_crashes: Vec::new(),
            player_log: PlayerLogRow::default(),
            playback_failed: false,
            meta_status: Vec::new(),
            provider_preference: None,
            source_options: Vec::new(),
            release_of: None,
            provider_note: None,
            episodes: Vec::new(),
            episodes_all: Vec::new(),
            dub: None,
            episodes_for: None,
            checks: missing::Checks::default(),
            episode_filter: EpisodeFilter::default(),
            go_count: String::new(),
            go_error: None,
            episodes_jumped: false,
            surprising: None,
            surprised: None,
            active_provider: None,
            match_candidates: Vec::new(),
            match_context: None,
            sources: Vec::new(),
            source_context: None,
            source_asked_on: None,
            manual_target: None,
            edit_target: None,
            stores: Vec::new(),
            room: None,
            room_members: Vec::new(),
            room_recent: Vec::new(),
            room_chat: Default::default(),
            room_chat_state: None,
            room_joining: None,
            room_full: None,
            room_name: None,
            stores_loaded: false,
            members_for: None,
            store_members: Vec::new(),
            store_invites: Vec::new(),
            store_confirm: None,
            invite_link: None,
            invite_copied: false,
            open_join: None,
            open_link_copied: false,
            devices: Devices::default(),
            opening: None,
            clipboard: None,
            plugin_action: None,
            plugin_options: Vec::new(),
            local_plugins: Vec::new(),
            publish_for: None,
            reading: Reading::default(),
            reader: None,
            page_jobs: Vec::new(),
            blocks_said: false,
            blocks_owed: false,
            window: None,
            offline: false,
            private: private::Private::default(),
        }
    }

    /// The key for `action` as a sentence names it: see [`Keymap::key_for`].
    pub fn key_for(&self, action: Action) -> String {
        self.keymap.key_for(action)
    }

    /// The key that jumps to `section`.
    pub fn section_key(&self, section: Section) -> String {
        self.key_for(Action::JumpSection(section.index() as u8 + 1))
    }

    /// Apply an update from a background task.
    pub fn apply(&mut self, update: Event) {
        // Resolution has finished, one way or the other — let the wipe complete. An alert is
        // as much a result as a first frame is, and holding the band over a failure would
        // leave the user staring at amber.
        // A report from the playback still in the window says nothing about the one being found.
        let ours = self.superseded.is_none();
        if (matches!(update, Event::Playback { .. } | Event::PlaybackEnded { .. } if ours)
            || matches!(update, Event::Toast(Notice { kind: NoticeKind::Alert, .. })))
            && let Some(eyecatch) = &mut self.eyecatch
        {
            eyecatch.release();
        }

        match update {
            Event::CalendarWindow {
                anchor, pages, more_past, ahead_pages, more_ahead, ..
            } => self.apply_calendar_window(anchor, pages, more_past, ahead_pages, more_ahead),
            Event::CalendarBackfill { page, entries, more_past } => {
                self.apply_calendar_backfill(page, entries, more_past)
            }
            Event::CalendarAhead { page, entries, more_ahead } => {
                self.apply_calendar_ahead(page, entries, more_ahead)
            }
            Event::Caption { view, text } => self.apply_caption(view, text),
            Event::SearchPaging { query, has_next } => {
                self.apply_search_paging(query, has_next)
            }
            Event::SearchMore { query, page, entries, has_next } => {
                self.apply_search_more(query, page, entries, has_next)
            }
            // The terminal's Search has no rails, no tokens, no live search and no recents:
            // an empty Enter browses, with the filters it has.
            Event::LiveSearch { .. }
            | Event::Browse(_)
            | Event::Facets(_)
            | Event::RecentSearches(_) => {}
            Event::Private(on) => self.apply_private(on),
            Event::AlwaysPrivate { title, on } => self.apply_always_private(&title, on),
            // The periods' rail is the native apps'; the terminal has them in the Sort row.
            Event::Trending { .. } => {}
            Event::Surprise { pool, outcome } => self.apply_surprise(pool, outcome),
            // The terminal draws no licensed services yet: what the native apps are sent is not
            // asked for here.
            Event::Licensed(_)
            | Event::Availability(_)
            | Event::LicensedReturn(_)
            | Event::Server(_)
            | Event::Local(_) => {}
            // The terminal has no reader, and what Kaeri is for is drawn. The download meter says
            // what turning reading off would delete.
            Event::Reading(kaeri_model::reading::ReadingEvent::Downloads(view)) => {
                self.take_book_downloads(view.meter.used)
            }
            // Reading's Home and Search are drawn as text while reading is all this computer is
            // for; the Sources view names each source's kind there.
            Event::Reading(event) => self.apply_reading(event),
            Event::BookSources(kaeri_model::book_sources::BookSourceEvent::View(view)) => {
                self.apply_book_sources(&view)
            }
            Event::Reader(event) => self.apply_reader(event),
            Event::BookSources(_) => {}
            Event::Medium(view) => self.apply_medium(view),
            Event::Content { view, content } => self.apply_content(view, content),
            // Up next for you is a section of Home now; it is not asked for on its own.
            Event::UpNext(_) => {}
            Event::Home(view) => self.apply_home(*view),
            // The terminal has no Settings, Hidden titles, and Home is sent again when a sources
            // check answers.
            Event::TitlePlayable { id, playable } => self.apply_playable(id, playable),
            Event::HiddenTitles(_) => {}
            // Every way into a title sets a stand-in `detail` for it before the fetch goes out, so
            // a full record for any other id answers a title the user has already left.
            Event::Detail(entry) => {
                self.apply_detail(entry);
                self.list_if_missing();
            }
            // The terminal has no hover cards.
            Event::Cards(cards) => self.apply_note_titles(&cards),
            // The engine names every title as the setting says; nothing here asks the viewer's.
            Event::ViewerTitleLanguage(_) => {}
            Event::TitlesChanged(_) => self.titles_changed(),
            Event::DeviceCode(prompt) => self.device_code = prompt,
            // A native app's sign-in sheet: the terminal signs in on a loopback port.
            Event::Authorize { .. } => {}
            // A native app's notifications and widgets, which the terminal never asks for: what
            // aired while it was closed is the digest's to say, at launch.
            Event::NewEpisodes(_) | Event::WidgetSnapshot(_) | Event::UpcomingNotices(_) => {}
            // The terminal reads no thread: Open in browser on the episode's row opens it.
            Event::DiscussionFound { media, episode, url, .. } => {
                if !url.is_empty() {
                    self.threads.insert((media, episode), url);
                }
            }
            // The native apps' discussion sheet.
            Event::Discussion(_) => {}
            // What a check for a missing episode came to, for the title page's status line.
            Event::EpisodeChecked(check) => self.apply_check(check),
            // What the update check found, for an app's Settings: the terminal's own notice
            // comes as a toast, naming `kaeri --update`.
            Event::Update(_) => {}
            // A TV's remote, which the terminal never runs.
            Event::Remote(_) => {}
            // A link the viewer opened in an app; the terminal plays one with `--open-torrent`.
            Event::LinkOpened(_) | Event::OpenedChoices { .. } => {}
            // The room: joined, how it stands, who is in it and what they said. Leaving and an
            // episode no source here has are said as toasts.
            Event::RoomJoined(view) => self.room_joined(view),
            Event::RoomState(view) => self.set_room(view),
            Event::RoomMembers(members) => self.set_room_members(members),
            Event::RoomRecent(rooms) => self.set_recent_rooms(rooms),
            Event::RoomLeft { why } => self.room_left(why),
            Event::RoomNoSource { reason, .. } => self.push_toast(alert(format!(
                "{} {}", // i18n-skip: joins two sentences
                say(&reason),
                t::room_no_source_line_short()
            ))),
            Event::RoomChat(conversation) => self.set_room_chat(conversation),
            Event::RoomChatState(state) => self.room_chat_state = Some(state),
            Event::RoomChatRefused(refusal) => self.chat_refused(refusal),
            Event::RoomName(view) => self.set_room_name(view),
            // The room's episode starts here as an app's does: the terminal plays it from the
            // start, never this device's own resume point, and the room moves the player to its
            // place.
            Event::RoomStarted { id, episode, .. } => {
                self.commands.push(Command::Play {
                    id,
                    episode,
                    from_start: true,
                    translation: None,
                });
            }
            // The room's own words are already lines in its chat; a reaction shows there too.
            // A look into a room, a move to a new one and the relay settings are a native app's.
            Event::RoomMessage(_)
            | Event::RoomReaction(_)
            | Event::RoomGlimpse(_)
            | Event::RoomLookFailed { .. }
            | Event::RoomLastOut { .. }
            | Event::RoomMoveOffer(_)
            | Event::RoomMoveOfferGone { .. }
            | Event::RoomFlushed
            | Event::RoomRelays(_) => {}
            // A native app's network monitor, which the terminal has none of: it never says the
            // path, so the engine never says it changed.
            Event::Connectivity { offline } => self.reader_connectivity(offline),
            // Trailers play in the native apps' web views, and the terminal has none.
            Event::Autoplay(_) => {}
            Event::Seeding(rows) => self.seeding = rows,
            Event::Downloads(rows) => self.apply_downloads(rows),
            Event::LastAired(rows) => self.apply_last_aired(rows),
            Event::Toast(notice) => self.push_toast(notice),
            // Decoded off the loop, and back through `artwork_decoded`.
            Event::ArtworkReady { .. } => {}
            Event::ImageFailed { url, offline } => self.images.mark_failed(&url, offline),
            Event::Providers(rows) => self.apply_providers(rows),
            Event::Demo(state) => {
                let first_run = state.on && state.only && !state.played;
                self.demo = state;
                if first_run && !self.first_run_shown && !self.nav.has_overlay() {
                    self.first_run_shown = true;
                    self.nav.open_overlay(Overlay::FirstRun);
                }
            }
            Event::MetaStatus(rows) => self.meta_status = rows,
            Event::Stores(rows) => self.apply_stores(rows),
            Event::Profiles(view) => self.apply_profiles(view),
            Event::ProfileSwitch { id } => self.apply_profile_switch(id),
            Event::SyncStatus(status) => self.apply_sync_status(status),
            Event::SyncInvite { code, port, seconds } => {
                self.apply_sync_invite(code, port, seconds)
            }
            Event::SyncSignIn { service, step } => self.apply_sync_sign_in(service, step),
            Event::SyncRecoveryKey(key) => self.apply_recovery_key(key),
            Event::SyncProblem(problem) => self.apply_sync_problem(problem),
            // Copying sign-ins to another device is the phone apps' part.
            Event::SyncSignInsCopied { .. } => {}
            Event::StorePreview(outcome) => self.apply_store_preview(outcome),
            Event::StoreJoined { store } => self.apply_store_joined(store),
            Event::InviteLink(view) => self.apply_invite_link(view),
            Event::StoreMembers { store, members, invites, .. } => {
                self.apply_store_members(store, members, invites)
            }
            Event::LocalPlugins { store, plugins } => self.apply_local_plugins(store, plugins),
            Event::OpenJoin { store, view } => self.apply_open_join(store, view),
            Event::Settings(view) => self.take_settings(view),
            // A native app's show sheet, which the terminal has none of.
            Event::ShowSettings(_) => {}
            Event::TitleDub { id, dub } => self.apply_dub(id, dub),
            Event::SourcesChanged => self.status = t::status_reloading_sources(),
            Event::ProviderNote(note) => self.provider_note = Some(say(&note)),
            Event::ProviderPreference(choice) => self.provider_preference = choice,
            Event::SourceOptions { id, options } => {
                if self.title_on_screen() == Some(id) {
                    self.source_options = options;
                }
            }
            Event::PinUnavailable { name, .. } => {
                self.push_toast(info(t::pin_unavailable(&name)))
            }
            Event::Sources { id, episode, candidates, missed } => {
                self.apply_sources(id, episode, candidates, &missed)
            }
            // The terminal's picker opens once every source has answered.
            Event::SourcesProgress { .. } => {}
            // Its alert beside it says why. The question is answered: a replay of it later
            // must not open the picker over another screen.
            Event::SourcesFailed { id, episode, .. } => self.sources_failed(id, &episode),
            Event::MatchChoices { id, provider_id, candidates, answers, .. } => {
                self.apply_match_choices(id, provider_id, candidates, answers)
            }
            // The terminal asks in overlays that close as they are answered, so a failure is a
            // toast, as it was before the apps' sheets needed to tell one apart.
            Event::MatchSearchFailed { reason, .. } => self.push_toast(Notice::alert(reason)),
            Event::MatchFixFailed { id, reason } => self.apply_match_fix_failed(id, reason),
            // The terminal names the match only in the toast it makes when one is picked.
            Event::TitleMatch { .. } => {}

            Event::Playback { position, duration, paused } => {
                self.apply_playback(position, duration, paused)
            }
            Event::SkipAvailable { kind, to } => self.apply_skip_available(kind, to),
            Event::SkipCleared => self.apply_skip_cleared(),
            // What the player changes of the config on its own is the engine's to keep and to
            // save, as it passes: see `kaeri_engine::settings::remember`. It says the
            // settings after, the speed a new playback starts at among them. Saved from here,
            // they waited in a single slot, and a save that found it taken was skipped.
            Event::PlaybackSpeed(speed) => self.apply_playback_speed(speed),
            Event::ActiveProvider(provider) => self.active_provider = Some(provider),
            Event::PlaybackKept => self.apply_playback_kept(),
            Event::PlaybackStaged {
                id,
                title,
                episode,
                episode_title,
                speed,
                always_private,
                ..
            } => {
                self.private.take_flag(id, always_private);
                self.playback_failed = false;
                self.take_staged(id, title, episode, episode_title, speed);
            }
            // The terminal has no starting screen; it keeps the notice a stream with no video
            // had before the step carried it.
            Event::StartingStep {
                step: kaeri_model::starting::StartStep::TryingAnotherStream { next, total },
                ..
            } => self.push_toast(Notice::info(kaeri_model::Msg::NoticeStreamNoVideo {
                next: i64::from(next),
                total: i64::from(total),
            })),
            Event::StartingStep { .. } => {}
            // A play cast to a TV, which the terminal does not do: no player of its own opens.
            Event::CastStaged { .. } => {}
            // The window has changed hands, so what reports from here on is the successor. What
            // the episode left moves of its title, the engine says ahead of this.
            Event::EpisodeLeft { id, episode, .. } => self.apply_episode_left(id, episode),
            // What a playback leads to on its own is the engine's to start: an episode picked in
            // the player, the episode again in the other translation, the next one's streams.
            // What it started comes as `PlaybackStaged`, and the notice that it now uses the
            // other translation with it. And what the player changes of the config is the
            // engine's to keep.
            Event::PlayerPlayEpisode { .. }
            | Event::PlayerTranslation(_)
            | Event::PrefetchNext { .. }
            | Event::PlayerUpscaling(_)
            | Event::PlayerToneMapping(_)
            | Event::PlayerNightMode(_)
            | Event::PlayerSubtitleStyle { .. }
            | Event::PlayerAskWasOpening(_)
            | Event::PlayerShareSkipTimes(_)
            | Event::PlaybackVolume(_) => {}
            // For a front end that hosts the player; the terminal's is mpv, which the engine
            // drives itself.
            Event::PlayerOps { .. }
            | Event::PlayerUi { .. }
            | Event::PlayerSwitch { .. }
            | Event::PlayerTimeline { .. }
            | Event::PlayerBuffered { .. }
            | Event::PlayerStats { .. }
            | Event::PlayerSkipMark { .. }
            | Event::PlayerSkipPrompt { .. }
            | Event::PlayerSkipNotice { .. }
            | Event::Clipboard { .. } => {}
            // A check a native app's proxy form asks for before it saves; the terminal's
            // proxy is the config file's, read at launch.
            Event::ProxyChecked(_) => {}
            // The playback still in the window ended while its successor was being found: the
            // successor is what was asked for, so nothing comes down and nothing rolls on.
            //
            // What either ending moves of its title, the engine says ahead of it: the screen
            // the viewer drops back to shows the finished episode as finished.
            Event::PlaybackEnded { .. } if self.superseded.is_some() => self.superseded = None,
            // Rolling on: the engine has started the next episode in this window, and stages it
            // with the `PlaybackStaged` that follows. Now Playing stays up as it is until then,
            // and the loop draws and reads keys again once it has come: see `rolling`.
            //
            // Whether it rolls on is the playback's decision, which the engine follows. That side
            // knows how the episode ended — closing the window past the commit threshold is
            // `watched` too, and rolling on from it opened a new window on someone who had just
            // closed one — whether Up Next was cancelled for this episode, and whether the
            // episode list has a next one at all. It is also the side keeping a window open for
            // the next episode, so the two cannot disagree into a window left waiting for an
            // episode nobody starts.
            Event::PlaybackEnded { rolling_on: true, .. } => self.rolling = true,
            Event::PlaybackEnded { ending, .. } => {
                self.playback_failed = ending == kaeri_model::playback::Ending::Failed;
                self.apply_playback_ended(ending)
            }
            Event::Sync(state) => self.apply_sync(*state),
            Event::JobStarted { job, activity } => self.start_job(job, activity),
            Event::JobNote { job, note, wait } => self.apply_job_note(job, say(&note), wait),
            Event::JobDone(job) => self.jobs.retain(|j| j.id != job),
            Event::ProgressQueued => self.apply_progress_queued(),
            Event::Conflicts(rows) => self.apply_conflicts(rows),
            Event::Resumed { position } => self.apply_resumed(position),
            Event::TorrentProxy(status) => self.apply_proxy(status),
            Event::Episodes { id, rows, .. } => self.apply_episodes(id, rows),
            Event::Progress { id, progress, resume, episodes, private, kept } => {
                self.private.take_standing(id, private, kept);
                self.apply_progress(id, progress, resume, episodes)
            }
            Event::SyncPairFailed { problem, device } => {
                self.apply_pair_failed(problem, device)
            }
            // Joining a store through a paired device is the apps' first launch.
            Event::SyncStoreJoined { .. } | Event::SyncStoreJoinFailed { .. } => {}
            // The first run's setup sheets and the add-source reports are the apps'.
            Event::SetupFrom(_) | Event::CameIn(_) => {}
            // The watch party's events, until the model drops them: the terminal sends nothing
            // that makes them.
            #[allow(unreachable_patterns)]
            _ => {}
        }
    }

    /// A cover decoded from the bytes an [`Event::ArtworkReady`] brought, or `None` when they
    /// were not an image — a failure like any other, tried again after the backoff.
    pub fn artwork_decoded(&mut self, url: &str, image: Option<image::DynamicImage>) {
        match image {
            Some(image) => {
                self.images.insert(url, image);
                self.images.requests().network_returned();
            }
            None => self.images.mark_failed(url, false),
        }
    }

    /// Take the work the reducer queued outside a key's answer, oldest first: see `commands`.
    pub fn take_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.commands)
    }
}

impl App {
    /// Artwork the current view will render, so the caller can prefetch it.
    ///
    /// Returns the *visible* set only. Fetching every cover in a 40-item page would spend
    /// bandwidth on rows nobody has scrolled to.
    pub fn visible_artwork(&self, visible_rows: usize) -> Vec<String> {
        let mut urls = Vec::new();

        if let Some(detail) = &self.detail
            && matches!(self.nav.current(), StageView::Title(_))
        {
            // The Title screen leads with the banner; the cover is the fallback.
            if let Some(url) = detail.banner_url.as_ref().or(detail.cover_url.as_ref()) {
                urls.push(url.clone());
            }
        }
        if let Some(selected) = self.selected_entry()
            && let Some(url) = &selected.cover_url
        {
            urls.push(url.clone());
        }
        // The still for the episode under the cursor, plus its immediate neighbours so that
        // moving one row does not stall on a fetch.
        if matches!(self.nav.current(), StageView::Episodes(_)) {
            let from = self.cursors.episodes.selected.saturating_sub(1);
            for row in self.episodes.iter().skip(from).take(3) {
                if let Some(url) = &row.thumbnail {
                    urls.push(url.clone());
                }
            }
        }
        // A small lookahead so scrolling does not stall on every step.
        for entry in self
            .content
            .entries()
            .iter()
            .skip(self.section_cursor().offset)
            .take(visible_rows.saturating_add(4))
        {
            if let Some(url) = &entry.cover_url {
                urls.push(url.clone());
            }
        }
        urls.retain(|u| self.images.should_fetch(u));
        urls
    }
}
