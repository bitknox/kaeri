//! The engine as the window sees it, on GTK's main loop: commands go out through [`Hub::send`],
//! which only queues them for the engine's runtime, and the engine's events come back in
//! batches, are kept where several screens read them, and are handed to every screen that
//! listens. Covers and banners are fetched by the engine and decoded on a worker thread.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::Weak,
};

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use kaeri_core::ids::AnilistId;
use kaeri_engine::engine::Engine;
use kaeri_model::jobs::JobId;
use kaeri_model::{
    catalog::{ContentFor, Entry},
    command::Command,
    downloads::{DownloadRow, DownloadState, SeedRow},
    event::Event,
    licensed::{LicensedView, TitleAvailability},
    local::{LocalEvent, LocalView},
    party::{PartyForm, PartyMember, PartyView},
    private::{PrivateMode, PrivateTitle},
    servers::{ServerEvent, ServerRow},
    settings::{SettingKey, SettingRow, SettingsView},
    sources::{ProviderOrigin, ProviderRow, ProxyStatus, SourceOption},
    stores::{StorePluginRow, StorePluginStatus, StoreRow},
    sync::SyncState,
};

/// A tracker's sign-in under way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignIn {
    /// Waiting on the engine's work: the device code's wait, Kitsu's password, or the
    /// browser's redirect being finished. Over when the job is.
    Job(Option<JobId>),
    /// The sign-in page is open in the browser, until its redirect comes back or the viewer
    /// cancels.
    Browser,
}

/// What several screens read, kept as the engine last said it.
#[derive(Default)]
pub struct Known {
    /// Every title seen in a list or on its page, by id, as it last stood.
    pub entries: HashMap<u32, Entry>,
    pub settings: Option<SettingsView>,
    /// Episodes with a discussion on AniList, by title and episode, with the comments in it.
    pub discussions: HashMap<(u32, u32), u32>,
    pub sync: HashMap<String, SyncState>,
    pub downloads: Vec<DownloadRow>,
    pub seeding: Vec<SeedRow>,
    pub providers: Vec<ProviderRow>,
    pub stores: Vec<StoreRow>,
    /// The Licensed services page as the engine last said it.
    pub licensed: Option<LicensedView>,
    /// What each title's page says about licensed services, by title.
    pub availability: HashMap<u32, TitleAvailability>,
    /// The media servers saved, as the engine last said.
    pub servers: Vec<ServerRow>,
    /// Your media: the folders, their series and whether a scan runs.
    pub local: Option<LocalView>,
    /// Where the demo stands: on, offered, the only source, played.
    pub demo: kaeri_model::sources::DemoState,
    /// Whether the device has no network, as the engine last said.
    pub offline: bool,
    /// What Kaeri is for on this device (watch, read or both), as the engine last said.
    pub medium: Option<kaeri_model::medium::MediumView>,
    /// The book sources (folders, servers and plugins), as the engine last said.
    pub book_sources: Option<kaeri_model::book_sources::BookSourcesView>,
    /// The chapters read downloading, as the engine last said.
    pub book_downloads: Option<kaeri_model::reading::BookDownloadsView>,
    /// The OPDS feed as the engine last said.
    pub feed: Option<kaeri_model::reading::FeedView>,
    /// Whether trailers may start by themselves, as the engine last said.
    pub autoplay: Option<kaeri_model::trailer::AutoplayView>,
    /// Whether the engine has said what is downloading yet.
    pub downloads_said: bool,
    /// Whether the engine has said which providers there are yet.
    pub providers_said: bool,
    /// The subtitle style as it stood when Reset subtitle style was pressed, for its Undo.
    pub style_before_reset: Option<kaeri_model::subtitle_style::SubtitleStyle>,
    /// Why no sources are available, in the engine's words, while none are.
    pub provider_note: Option<String>,
    /// The jobs running, by number, with their activity: "syncing".
    pub jobs: HashMap<JobId, String>,
    /// Sends the engine started again by itself, for their series' Send dialog to take up.
    pub held_sends: crate::reading::export::HeldSends,
    /// The trackers being signed in to, and how.
    pub signing: HashMap<String, SignIn>,
    /// The torrent proxy check's last word; `None` while torrents are off or before the first.
    pub proxy: Option<ProxyStatus>,
    /// The update check's last word.
    pub update: Option<kaeri_model::updates::UpdateStatus>,
    /// The watch party this device is in, while it is in one.
    pub party: Option<PartyView>,
    /// The party's members, this device's first, once the room has listed them.
    pub party_members: Option<Vec<PartyMember>>,
    /// The party's conversation as the engine last said it, in memory for the party only.
    pub party_chat: kaeri_model::party::PartyConversation,
    /// What this device may do in the conversation: chat on or off, the length, who is muted
    /// and how long Send waits.
    pub party_chat_state: Option<kaeri_model::party::PartyChatState>,
    /// What the form that starts a party opens with, once the engine has said.
    pub party_form: Option<PartyForm>,
    /// The last ten rooms, newest first.
    pub party_recent: Vec<kaeri_model::party::PartyRecentRoom>,
    /// What a look into each room found, by server and room.
    pub party_glimpses:
        std::collections::HashMap<(String, String), kaeri_model::party::PartyGlimpse>,
    /// The room finished the last episode that is out: the episode, and when the next airs.
    pub party_last_out: Option<(String, Option<kaeri_model::Msg>)>,
    /// How sync stands, as the engine last said it.
    pub sync_group: Option<kaeri_model::group::SyncStatus>,
    /// The profiles, empty for one person.
    pub profiles: Vec<kaeri_model::profiles::ProfileView>,
    /// A cloud sign-in for sync under way: the service and the engine's last step.
    pub sync_signin:
        Option<(kaeri_model::group::SyncFolderKind, kaeri_model::group::SyncSignInStep)>,
    /// What went wrong with the last set-up, join or sign-in.
    pub sync_problem: Option<kaeri_model::group::SyncProblem>,
    /// The recovery key the engine said, kept only until its dialog is done.
    pub recovery_key: Option<String>,
    /// The pairing code this device shows: the code, the port and when it stops working.
    pub invite: Option<(String, u16, i64)>,
    /// What each source has of a title, as the engine last listed them for the source picker, in
    /// the order they are tried.
    pub source_options: HashMap<u32, Vec<SourceOption>>,
    /// The match picker's state per title: the questions sources asked, the searches by hand and
    /// what each title is matched to.
    pub matches: crate::matching::MatchBook,
    /// The pins the engine could not use that were said, by title and source, so each is told
    /// once until the title's source is chosen again.
    pin_said: std::collections::HashSet<(u32, String)>,
    /// Private mode, as the engine last said it: off at every launch.
    pub private: bool,
    /// What is known of each title's own flag on this device: always private, or not.
    pub always_private: HashMap<PrivateTitle, bool>,
    /// The shows whose place is held in memory until the app quits, by their last standing.
    pub kept: std::collections::HashSet<u32>,
}

impl Known {
    pub fn setting(&self, key: SettingKey) -> Option<SettingRow> {
        let view = self.settings.as_ref()?;
        view.rows.iter().chain(&view.native_rows).find(|r| r.key == key).cloned()
    }

    /// The account the sidebar shows: AniList when signed in, else the first other tracker
    /// that is, in the order Accounts lists them.
    pub fn account(&self) -> Option<&SyncState> {
        self.anilist().or_else(|| {
            ["mal", "kitsu", "simkl", "trakt"]
                .iter()
                .find_map(|t| self.sync.get(*t).filter(|s| s.connected))
        })
    }

    /// The AniList account, when signed in.
    pub fn anilist(&self) -> Option<&SyncState> {
        self.sync.get("anilist").filter(|s| s.connected)
    }

    /// The sources in the order failover tries them: by where each stands in the order setting,
    /// a plugin it does not name where `"plugins"` stands, or last.
    pub fn ordered_providers(&self) -> Vec<ProviderRow> {
        let order = self.settings.as_ref().map(|s| s.sources.order.clone()).unwrap_or_default();
        sorted(&self.providers, &order)
    }

    /// The order setting as it stands.
    pub fn source_order(&self) -> Vec<String> {
        self.settings.as_ref().map(|s| s.sources.order.clone()).unwrap_or_default()
    }

    /// Where an installed plugin came from: the store that keeps it updated and its row there,
    /// or the first store that lists it as added by hand.
    pub fn origin(&self, plugin: &str) -> Option<(StoreRow, StorePluginRow)> {
        let mut by_hand = None;
        for store in &self.stores {
            let Some(row) = store.plugins.iter().find(|p| p.id == plugin) else { continue };
            match row.status {
                StorePluginStatus::Installed | StorePluginStatus::Update { .. } => {
                    return Some((store.clone(), row.clone()));
                }
                StorePluginStatus::AddedByHand if by_hand.is_none() => {
                    by_hand = Some((store.clone(), row.clone()));
                }
                _ => {}
            }
        }
        by_hand.or_else(|| {
            // A plugin from a store the list has not come back from yet.
            let row = self.providers.iter().find(|p| p.id == plugin)?;
            let ProviderOrigin::Store { id, .. } = &row.origin else { return None };
            let store = self.stores.iter().find(|s| &s.id == id)?;
            Some((store.clone(), store.plugins.iter().find(|p| p.id == plugin)?.clone()))
        })
    }

    /// Whether a sync is running.
    pub fn syncing(&self) -> bool {
        self.jobs.values().any(|activity| activity == "syncing")
    }

    /// Whether this install has been used: a source, a tracker signed in, or a watch history.
    /// First launch is shown only to an install that has none of them. The built-in demo is not
    /// a source here: every new install has it.
    pub fn used(&self) -> bool {
        self.providers.iter().any(|p| !p.is_demo)
            || !self.stores.is_empty()
            || self.sync.values().any(|s| s.connected)
            || self.entries.values().any(|e| e.progress.is_some_and(|p| p.done > 0))
    }

    /// Episodes downloading or waiting to, and those seeding: what closing the window stops.
    pub fn running(&self) -> (usize, usize) {
        let downloading = self
            .downloads
            .iter()
            .filter(|d| matches!(d.state, DownloadState::Active | DownloadState::Queued))
            .count();
        (downloading, self.seeding.len())
    }

    /// A source, or a release of one, picked for a title; `None` for Automatic. Shown at once, so
    /// the picker reads right before the engine's next listing, and a pin the engine cannot use
    /// is told again.
    pub fn choose(&mut self, id: AnilistId, provider: Option<&str>, release: Option<&str>) {
        self.pin_said.retain(|(at, _)| *at != id.get());
        if let Some(options) = self.source_options.get_mut(&id.get()) {
            crate::choices::chose(options, provider, release);
        }
    }

    /// Whether the notice for a pin the engine could not use is new, and so said.
    pub fn say_pin(&mut self, id: AnilistId, provider: &str) -> bool {
        self.pin_said.insert((id.get(), provider.to_owned()))
    }

    /// A title page opens: a pin that cannot be used is told again for this visit.
    pub fn visit(&mut self, id: AnilistId) {
        self.pin_said.retain(|(at, _)| *at != id.get());
    }

    /// Whether there is a source to match a title on, for Fix this match.
    pub fn can_fix_match(&self) -> bool {
        self.providers.iter().any(|p| p.usable)
    }

    /// Whether `title` is always private on this device, as far as the engine has said.
    pub fn always(&self, title: &PrivateTitle) -> bool {
        self.always_private.get(title).copied().unwrap_or(false)
    }

    /// Whether what is watched of show `id` is held now: the mode, or the show's own flag. What
    /// the media controls are told follows it.
    pub fn holds_show(&self, id: AnilistId) -> bool {
        self.private || self.always(&PrivateTitle::Show { id })
    }

    /// The line under show `id`'s main action, when it has one: the show's own flag first, then
    /// the mode, and whether its place is held in memory.
    pub fn show_line(&self, id: AnilistId) -> Option<(PrivateMode, bool)> {
        let own = self.always(&PrivateTitle::Show { id }).then_some(PrivateMode::Always);
        let mode = PrivateMode::shown(own, self.private)?;
        Some((mode, self.kept.contains(&id.get())))
    }

    /// The line under a series' main action: its own flag first, then the mode, with whether
    /// its page is held in memory as its view last said.
    pub fn series_line(&self, work: &str, kept: bool) -> Option<(PrivateMode, bool)> {
        let title = PrivateTitle::Series { work: kaeri_core::books::WorkId::new(work) };
        let own = self.always(&title).then_some(PrivateMode::Always);
        Some((PrivateMode::shown(own, self.private)?, kept))
    }

    fn take(&mut self, event: &Event) {
        self.matches.take(event);
        if let Event::Reading(reading) = event {
            self.held_sends.take(reading);
        }
        match event {
            Event::Content { view, content } => {
                // Continue's list carries the local watch history. The other views' rows may
                // carry a tracker's progress, or none, so they refresh a known title's details
                // and leave what this device watched alone.
                let local = matches!(view, ContentFor::Continue);
                for entry in content.entries() {
                    let mut entry = with_fixture_trailer(entry.clone());
                    if !local && let Some(known) = self.entries.get(&entry.id.get()) {
                        entry.progress = known.progress;
                        entry.resume = known.resume;
                        entry.last_aired = known.last_aired.or(entry.last_aired);
                    }
                    self.entries.insert(entry.id.get(), entry);
                }
            }
            Event::Detail(entry) => {
                self.entries.insert(entry.id.get(), with_fixture_trailer((**entry).clone()));
            }
            Event::Cards(cards) => {
                // Card data for covers the lists did not bring: a known title keeps its row.
                for card in cards {
                    self.entries
                        .entry(card.id.get())
                        .or_insert_with(|| with_fixture_trailer(card.clone()));
                }
            }
            Event::Progress { id, progress, resume, private, kept, .. } => {
                if let Some(entry) = self.entries.get_mut(&id.get()) {
                    entry.progress = *progress;
                    entry.resume = *resume;
                }
                self.always_private.insert(
                    PrivateTitle::Show { id: *id },
                    *private == Some(PrivateMode::Always),
                );
                if *kept {
                    self.kept.insert(id.get());
                } else {
                    self.kept.remove(&id.get());
                }
            }
            Event::Private(on) => self.private = *on,
            Event::AlwaysPrivate { title, on } => {
                self.always_private.insert(title.clone(), *on);
            }
            Event::ShowSettings(view) => {
                self.always_private
                    .insert(PrivateTitle::Show { id: view.id }, view.always_private);
            }
            Event::PlaybackStaged { id, always_private, .. } => {
                self.always_private.insert(PrivateTitle::Show { id: *id }, *always_private);
            }
            Event::Reading(kaeri_model::reading::ReadingEvent::Series(view)) => {
                self.always_private.insert(
                    PrivateTitle::Series { work: view.work.clone() },
                    view.private == Some(PrivateMode::Always),
                );
            }
            Event::LastAired(aired) => {
                for title in aired {
                    if let Some(entry) = self.entries.get_mut(&title.id.get()) {
                        entry.last_aired = Some(title.aired);
                    }
                }
            }
            Event::Settings(view) => self.settings = Some(view.clone()),
            Event::SyncStatus(status) => {
                if status.problem.is_none()
                    && self.sync_problem.as_ref().is_some_and(|p| {
                        !matches!(
                            p,
                            kaeri_model::group::SyncProblem::WrongRecoveryKey
                                | kaeri_model::group::SyncProblem::GroupExists
                                | kaeri_model::group::SyncProblem::NoGroup
                                | kaeri_model::group::SyncProblem::ClearRefused
                        )
                    })
                {
                    self.sync_problem = None;
                }
                self.sync_group = Some(status.clone());
            }
            Event::Profiles(view) => self.profiles = view.profiles.clone(),
            Event::SyncInvite { code, port, seconds } => {
                let now = glib::real_time() / 1_000_000;
                self.invite = Some((code.clone(), *port, now + i64::from(*seconds)));
            }
            Event::SyncRecoveryKey(key) => {
                self.recovery_key = Some(key.clone());
                self.sync_signin = None;
            }
            Event::SyncSignIn { service, step } => {
                self.sync_signin = step.clone().map(|step| (service.clone(), step));
            }
            Event::SyncProblem(problem) => {
                self.sync_problem = Some(problem.clone());
                self.sync_signin = None;
            }
            Event::Sync(state) => {
                if state.connected {
                    self.signing.remove(&state.tracker);
                }
                self.sync.insert(state.tracker.clone(), (**state).clone());
            }
            Event::Authorize { tracker, .. } => {
                self.signing.insert(tracker.clone(), SignIn::Browser);
            }
            Event::Downloads(rows) => {
                self.downloads = rows.clone();
                self.downloads_said = true;
            }
            Event::Seeding(rows) => self.seeding = rows.clone(),
            Event::Demo(state) => self.demo = state.clone(),
            Event::Providers(rows) => {
                self.providers = rows.clone();
                self.providers_said = true;
                if !rows.is_empty() {
                    self.provider_note = None;
                }
            }
            Event::ProviderNote(note) => {
                self.provider_note = Some(crate::say::msg(note));
            }
            Event::Stores(rows) => self.stores = rows.clone(),
            Event::Licensed(view) => self.licensed = Some(view.clone()),
            Event::Availability(availability) => {
                self.availability.insert(availability.id.get(), availability.clone());
            }
            Event::Server(ServerEvent::Servers(rows)) => self.servers = rows.clone(),
            Event::Local(LocalEvent::View(view)) => self.local = Some(view.clone()),
            Event::SourceOptions { id, options } => {
                self.source_options.insert(id.get(), options.clone());
            }
            Event::Connectivity { offline } => self.offline = *offline,
            Event::Medium(view) => self.medium = Some(view.clone()),
            Event::BookSources(kaeri_model::book_sources::BookSourceEvent::View(view)) => {
                self.book_sources = Some(view.clone());
            }
            Event::Reading(kaeri_model::reading::ReadingEvent::Downloads(view)) => {
                self.book_downloads = Some(view.clone());
            }
            Event::Reading(kaeri_model::reading::ReadingEvent::Feed(view)) => {
                self.feed = Some(view.clone());
            }
            Event::Autoplay(view) => self.autoplay = Some(*view),
            Event::DiscussionFound { media, episode, comments, .. } => {
                self.discussions.insert((media.get(), *episode), *comments);
            }
            Event::Update(status) => self.update = Some(status.clone()),
            Event::TorrentProxy(status) => self.proxy = *status,
            Event::JobStarted { job, activity } => {
                self.jobs.insert(*job, activity.clone());
            }
            Event::PartyForm(form) => self.party_form = Some(form.clone()),
            Event::PartyRecent(rooms) => self.party_recent = rooms.clone(),
            Event::PartyGlimpse(glimpse) => {
                self.party_glimpses
                    .insert((glimpse.server.clone(), glimpse.room.clone()), glimpse.clone());
            }
            Event::PartyLastOut { episode, airs } => {
                self.party_last_out = Some((episode.clone(), airs.clone()));
            }
            Event::PartyStarted { .. } => self.party_last_out = None,
            Event::PartyJoined(view) => {
                // A room joined afresh lists its members afresh.
                let same = self
                    .party
                    .as_ref()
                    .is_some_and(|p| p.server == view.server && p.room == view.room);
                if !same {
                    self.party_members = None;
                }
                self.party = Some(view.clone());
            }
            Event::PartyState(view) => self.party = Some(view.clone()),
            Event::PartyMembers(members) => self.party_members = Some(members.clone()),
            Event::PartyChat(conversation) => self.party_chat = conversation.clone(),
            Event::PartyChatState(state) => self.party_chat_state = Some(state.clone()),
            Event::PartyLeft { .. } => {
                self.party_last_out = None;
                self.party = None;
                self.party_members = None;
                self.party_chat = Default::default();
                self.party_chat_state = None;
            }
            Event::JobDone(job) => {
                self.jobs.remove(job);
                self.signing.retain(|_, way| *way != SignIn::Job(Some(*job)));
            }
            _ => {}
        }
    }
}

/// `rows` in the order failover tries them, by `order`.
pub fn sorted(rows: &[ProviderRow], order: &[String]) -> Vec<ProviderRow> {
    let rank = |row: &ProviderRow| {
        order
            .iter()
            .position(|entry| *entry == row.id)
            .or_else(|| {
                (row.kind == "plugin").then(|| order.iter().position(|e| e == "plugins"))?
            })
            .unwrap_or(order.len())
    };
    let mut ranked: Vec<_> =
        rows.iter().enumerate().map(|(at, row)| (rank(row), at, row)).collect();
    ranked.sort_by_key(|(rank, at, _)| (*rank, *at));
    ranked.into_iter().map(|(_, _, row)| row.clone()).collect()
}

type Listener = Rc<dyn Fn(&Event)>;

/// The main loop's side of the engine.
pub struct Hub {
    engine: Weak<Engine>,
    pub known: RefCell<Known>,
    listeners: RefCell<Vec<(u64, Listener)>>,
    next: Cell<u64>,
    art: Art,
    /// Kinds of event the engine's own are set aside for, while a showcase shows its own.
    #[cfg(feature = "fixtures")]
    held: RefCell<Vec<&'static str>>,
    /// The hub itself, for a showcase's answers, which arrive a moment after they are asked.
    #[cfg(feature = "fixtures")]
    me: std::rc::Weak<Hub>,
    /// For a shot: what a proxy check answers in place of the engine, `Some(None)` for
    /// never, so the form's checking and failed states hold still.
    #[cfg(feature = "fixtures")]
    pub check_answer: RefCell<Option<Option<ProxyStatus>>>,
    /// For a shot: what the sources have of a title in place of the engine's listing, and
    /// whether it never comes, so the picker's loading state holds still.
    #[cfg(feature = "fixtures")]
    pub listing: RefCell<Option<(Vec<SourceOption>, bool)>>,
    /// For a shot: a title and the episodes of it, first to last, that no source lists.
    #[cfg(feature = "fixtures")]
    pub unsourced: Cell<Option<(u32, u32, u32)>>,
    /// For a shot: a search by hand that fails, or a pick that never comes back.
    #[cfg(feature = "fixtures")]
    pub match_hold: Cell<MatchHold>,
    /// For a shot: reading's commands answered here, each event after its delay in ms, in place
    /// of the fixture engine, which has no discovery rows or sources' search to show.
    #[cfg(feature = "fixtures")]
    pub read_answer: RefCell<Option<ReadAnswer>>,
    /// For a shot: each event changed before it is heard, for states the fixture engine has
    /// none of (groups, parts, chapters from another group).
    #[cfg(feature = "fixtures")]
    pub dress: RefCell<Option<Dress>>,
    /// For a shot: reader commands the fixture engine has no answer for, taken here first. True
    /// when the shot answered it and the engine never hears it.
    #[cfg(feature = "fixtures")]
    pub reader_answer: RefCell<Option<ReaderAnswer>>,
    /// For a shot: the player panel's commands answered here, each event after its delay in
    /// ms, as the fixture engine has no releases or switches to show.
    #[cfg(feature = "fixtures")]
    pub panel_answer: RefCell<Option<PanelAnswer>>,
}

/// What a shot answers a command with in place of the engine: events and their delays in ms.
#[cfg(feature = "fixtures")]
pub type PanelAnswer = Rc<dyn Fn(&Command) -> Option<Vec<(u64, Event)>>>;

/// What a shot does with a reader command: true when it answered it in place of the engine.
#[cfg(feature = "fixtures")]
pub type ReaderAnswer = Rc<dyn Fn(&kaeri_model::reader::ReaderCommand) -> bool>;

/// How a shot changes each event before it is heard.
#[cfg(feature = "fixtures")]
pub type Dress = Rc<dyn Fn(&mut Event)>;

/// What a shot answers a reading command with, when it answers it: events and their delays.
#[cfg(feature = "fixtures")]
pub type ReadAnswer =
    Rc<dyn Fn(&kaeri_model::reading::ReadingCommand) -> Option<Vec<(u64, Event)>>>;

/// What a match picker shot holds still in place of the engine's answer.
#[cfg(feature = "fixtures")]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MatchHold {
    #[default]
    Nothing,
    /// A search by hand fails as if the source timed out.
    SearchFails,
    /// A pick is never answered, so its row keeps saying Matching.
    PickWaits,
    /// A search by hand is never answered.
    SearchWaits,
}

impl Hub {
    pub fn new(engine: Weak<Engine>) -> Rc<Self> {
        Rc::new_cyclic(|_me| Self {
            engine,
            known: RefCell::default(),
            listeners: RefCell::default(),
            next: Cell::new(1),
            art: Art::default(),
            #[cfg(feature = "fixtures")]
            held: RefCell::default(),
            #[cfg(feature = "fixtures")]
            me: _me.clone(),
            #[cfg(feature = "fixtures")]
            check_answer: RefCell::default(),
            #[cfg(feature = "fixtures")]
            listing: RefCell::default(),
            #[cfg(feature = "fixtures")]
            unsourced: Cell::default(),
            #[cfg(feature = "fixtures")]
            match_hold: Cell::default(),
            #[cfg(feature = "fixtures")]
            read_answer: RefCell::default(),
            #[cfg(feature = "fixtures")]
            dress: RefCell::default(),
            #[cfg(feature = "fixtures")]
            reader_answer: RefCell::default(),
            #[cfg(feature = "fixtures")]
            panel_answer: RefCell::default(),
        })
    }

    /// The engine, for what talks to it off the main loop: the player's reports.
    pub fn engine_link(&self) -> Weak<Engine> {
        self.engine.clone()
    }

    /// Ask the engine for `command`. Never waits: the engine queues it on its runtime.
    pub fn send(&self, command: Command) {
        self.send_job(command);
    }

    /// [`Hub::send`], and the job it starts when it is work someone waits on, which ends with
    /// `Event::JobDone` of this number.
    pub fn send_job(&self, command: Command) -> Option<JobId> {
        // The showcase's stores are not the engine's: their owners' tools are answered here.
        #[cfg(feature = "fixtures")]
        if self.held.borrow().contains(&"stores")
            && let Some(events) = crate::showcase::answer(&command)
        {
            let me = self.me.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
                if let Some(hub) = me.upgrade() {
                    hub.take(events);
                }
            });
            return None;
        }
        // A player panel shot's own answers.
        #[cfg(feature = "fixtures")]
        {
            let answer = self.panel_answer.borrow().clone();
            if let Some(events) = answer.and_then(|answer| answer(&command)) {
                for (ms, event) in events {
                    let me = self.me.clone();
                    glib::timeout_add_local_once(
                        std::time::Duration::from_millis(ms),
                        move || {
                            if let Some(hub) = me.upgrade() {
                                hub.take(vec![event]);
                            }
                        },
                    );
                }
                return None;
            }
        }
        // A reader shot's own answers.
        #[cfg(feature = "fixtures")]
        if let Command::Reader(reader) = &command {
            let answer = self.reader_answer.borrow().clone();
            if answer.is_some_and(|answer| answer(reader)) {
                return None;
            }
        }
        // A reading shot's own answers.
        #[cfg(feature = "fixtures")]
        if let Command::Reading(reading) = &command {
            let answer = self.read_answer.borrow().clone();
            if let Some(events) = answer.and_then(|answer| answer(reading)) {
                for (ms, event) in events {
                    let me = self.me.clone();
                    glib::timeout_add_local_once(
                        std::time::Duration::from_millis(ms),
                        move || {
                            if let Some(hub) = me.upgrade() {
                                hub.show_instead(vec![event]);
                            }
                        },
                    );
                }
                return None;
            }
        }
        // The lawful sources showcase: folders, servers and services the fixture engine has none of.
        #[cfg(feature = "fixtures")]
        if let Some(events) = crate::showcase::lawful_answer(&command) {
            let me = self.me.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
                if let Some(hub) = me.upgrade() {
                    hub.show_instead(events);
                }
            });
            return None;
        }
        // A discussion on the fixture engine has no AniList to read: the showcase's stands in.
        #[cfg(feature = "fixtures")]
        if crate::fixtures::active()
            && let Command::OpenDiscussion { media, episode } = &command
        {
            let (me, media, episode) = (self.me.clone(), *media, *episode);
            glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
                if let Some(hub) = me.upgrade() {
                    hub.take(vec![Event::Discussion(crate::showcase::discussion(
                        media, episode,
                    ))]);
                }
            });
            return None;
        }
        #[cfg(feature = "fixtures")]
        if let Command::LoadSourceOptions(id) = &command
            && let Some((options, silent)) = self.listing.borrow().clone()
        {
            if !silent {
                let (me, id) = (self.me.clone(), *id);
                glib::timeout_add_local_once(
                    std::time::Duration::from_millis(300),
                    move || {
                        if let Some(hub) = me.upgrade() {
                            hub.take(vec![Event::SourceOptions { id, options }]);
                        }
                    },
                );
            }
            return None;
        }
        #[cfg(feature = "fixtures")]
        match (&command, self.match_hold.get()) {
            (Command::ManualSearch { id, query, .. }, MatchHold::SearchFails) => {
                let (me, id, query) = (self.me.clone(), *id, query.clone());
                glib::timeout_add_local_once(
                    std::time::Duration::from_millis(300),
                    move || {
                        if let Some(hub) = me.upgrade() {
                            hub.take(vec![Event::MatchSearchFailed {
                                id,
                                query,
                                reason: kaeri_model::Msg::MatchSearchTimedOut,
                            }]);
                        }
                    },
                );
                return None;
            }
            (Command::ManualSearch { .. }, MatchHold::SearchWaits)
            | (Command::FixMatch { .. }, MatchHold::PickWaits) => return None,
            _ => {}
        }
        #[cfg(feature = "fixtures")]
        if matches!(command, Command::CheckTorrentProxy { .. })
            && let Some(answer) = *self.check_answer.borrow()
        {
            if let Some(view) = answer {
                let me = self.me.clone();
                glib::timeout_add_local_once(
                    std::time::Duration::from_millis(300),
                    move || {
                        if let Some(hub) = me.upgrade() {
                            hub.take(vec![Event::ProxyChecked(view)]);
                        }
                    },
                );
            }
            return None;
        }
        self.engine.upgrade().and_then(|engine| engine.send(command))
    }

    /// Hear every event from now on, until [`Hub::forget`] with the number this returns.
    pub fn listen(&self, listener: impl Fn(&Event) + 'static) -> u64 {
        let id = self.next.get();
        self.next.set(id + 1);
        self.listeners.borrow_mut().push((id, Rc::new(listener)));
        id
    }

    pub fn forget(&self, id: u64) {
        self.listeners.borrow_mut().retain(|(at, _)| *at != id);
    }

    /// A batch of the engine's events, in order.
    pub fn take(self: &Rc<Self>, batch: Vec<Event>) {
        for event in batch {
            #[cfg(feature = "fixtures")]
            let event = {
                let mut event = self.unsourced_in(event);
                let dress = self.dress.borrow().clone();
                if let Some(dress) = dress {
                    dress(&mut event);
                }
                event
            };
            match &event {
                Event::ArtworkReady { url, bytes } => {
                    self.art.arrived(url.clone(), bytes.clone());
                    continue;
                }
                Event::ImageFailed { url, .. } => {
                    self.art.failed(url);
                    continue;
                }
                _ => {}
            }
            #[cfg(feature = "fixtures")]
            if showcase_kind(&event).is_some_and(|kind| self.held.borrow().contains(&kind)) {
                continue;
            }
            self.known.borrow_mut().take(&event);
            if matches!(event, Event::Settings(_)) {
                crate::crash_signal::sync();
            }
            // Cloned out, so a listener may listen or forget as it hears.
            let listeners: Vec<_> =
                self.listeners.borrow().iter().map(|(_, l)| l.clone()).collect();
            for listener in listeners {
                guarded("a page listener", || listener(&event)); // i18n-skip
            }
        }
    }

    /// A shot's table as if the sources fell short of it.
    #[cfg(feature = "fixtures")]
    fn unsourced_in(&self, mut event: Event) -> Event {
        if let (Some((title, first, last)), Event::Episodes { id, rows, .. }) =
            (self.unsourced.get(), &mut event)
            && id.get() == title
        {
            for row in rows.iter_mut() {
                row.unsourced =
                    row.number.parse::<u32>().is_ok_and(|n| (first..=last).contains(&n));
            }
        }
        event
    }

    /// Show `events` in place of the engine's own of their kinds, from now on: rows the fixture
    /// engine has none of, for the screens that show them.
    #[cfg(feature = "fixtures")]
    pub fn show_instead(self: &Rc<Self>, events: Vec<Event>) {
        let kinds: Vec<_> = events.iter().filter_map(showcase_kind).collect();
        self.held.borrow_mut().retain(|kind| !kinds.contains(kind));
        self.take(events);
        self.held.borrow_mut().extend(kinds);
    }

    /// The engine's own events of `kinds` show again, after a shot's.
    #[cfg(feature = "fixtures")]
    pub fn release(&self, kinds: &[&str]) {
        self.held.borrow_mut().retain(|kind| !kinds.contains(kind));
    }

    /// The title as it last stood, when it has been seen.
    pub fn entry(&self, id: AnilistId) -> Option<Entry> {
        self.known.borrow().entries.get(&id.get()).cloned()
    }

    /// Show `url`'s art in `picture` once it is here, fetching it once.
    /// Take the art off `picture`, including art still on its way to it: what showed must go,
    /// as a show hidden by private mode.
    pub fn art_clear(&self, picture: &gtk::Picture) {
        for pictures in self.art.waiting.borrow_mut().values_mut() {
            pictures.retain(|p| p.upgrade().is_some_and(|p| &p != picture));
        }
        picture.set_paintable(None::<&gdk::Paintable>);
    }

    pub fn art(&self, picture: &gtk::Picture, url: Option<&str>) {
        let Some(url) = url.filter(|u| !u.is_empty()) else { return };
        if self.art.bind(url, picture) {
            self.send(Command::FetchArtwork { url: url.to_owned() });
        }
    }
}

/// Decoded art by address, and the pictures waiting for it, while it is fetched and while it
/// is decoded.
#[derive(Default)]
struct Art {
    ready: Rc<RefCell<HashMap<String, gdk::Texture>>>,
    waiting: Rc<RefCell<HashMap<String, Vec<glib::WeakRef<gtk::Picture>>>>>,
}

impl Art {
    /// Show `url` in `picture`: now when it is decoded, or when it arrives. True when it has to
    /// be fetched.
    fn bind(&self, url: &str, picture: &gtk::Picture) -> bool {
        if let Some(texture) = self.ready.borrow().get(url) {
            picture.set_paintable(Some(texture));
            picture.set_opacity(1.0);
            return false;
        }
        let mut waiting = self.waiting.borrow_mut();
        let first = !waiting.contains_key(url);
        waiting.entry(url.to_owned()).or_default().push(picture.downgrade());
        first
    }

    fn arrived(&self, url: String, bytes: Vec<u8>) {
        // The pictures stay waiting through the decode, so a picture cleared meanwhile (private
        // mode turned on) is not painted once it is done, and one bound meanwhile is.
        let (ready, waiting) = (Rc::clone(&self.ready), Rc::clone(&self.waiting));
        glib::spawn_future_local(async move {
            let decoded = gio::spawn_blocking(move || decode(&bytes)).await.ok().flatten();
            let waiting = waiting.borrow_mut().remove(&url).unwrap_or_default();
            let Some((width, height, rgba)) = decoded else { return };
            let texture: gdk::Texture = gdk::MemoryTexture::new(
                width as i32,
                height as i32,
                gdk::MemoryFormat::R8g8b8a8,
                &glib::Bytes::from_owned(rgba),
                width as usize * 4,
            )
            .upcast();
            // Art that arrives fades in over its placeholder; it never pops.
            for picture in waiting.iter().filter_map(glib::WeakRef::upgrade) {
                picture.set_paintable(Some(&texture));
                crate::motion::fade_in(&picture);
            }
            ready.borrow_mut().insert(url, texture);
        });
    }

    fn failed(&self, url: &str) {
        // Tried again the next time a screen shows it.
        self.waiting.borrow_mut().remove(url);
    }
}

/// An image's pixels, RGBA, off the main loop.
fn decode(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let image = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (w, h) = image.dimensions();
    Some((w, h, image.into_raw()))
}

/// The kind of event a showcase sets the engine's own aside by.
#[cfg(feature = "fixtures")]
fn showcase_kind(event: &Event) -> Option<&'static str> {
    Some(match event {
        Event::Providers(_) => "providers",
        Event::SyncStatus(_) => "sync",
        Event::Profiles(_) => "profiles",
        Event::Stores(_) => "stores",
        Event::Seeding(_) => "seeding",
        Event::Local(_) => "local",
        Event::Server(ServerEvent::Servers(_)) => "servers",
        Event::Licensed(_) => "licensed",
        Event::StorePreview(_) => "store-preview",
        Event::BookSources(kaeri_model::book_sources::BookSourceEvent::View(_)) => {
            "book-sources"
        }
        Event::Reading(kaeri_model::reading::ReadingEvent::Home(_)) => "read-home",
        Event::Reading(kaeri_model::reading::ReadingEvent::Search { .. }) => "read-search",
        Event::Reading(kaeri_model::reading::ReadingEvent::SourceSearch(_)) => {
            "read-source-search"
        }
        _ => return None,
    })
}

/// The fixture scene's titles carry no trailer of their own: most are given a made-up one, so the
/// banner and the preview have a video to play, and one in five none, so the state shows too.
#[cfg(feature = "fixtures")]
fn with_fixture_trailer(mut entry: Entry) -> Entry {
    use kaeri_model::catalog::{Trailer, TrailerHost};
    if entry.trailer.is_none() && entry.id.get() % 5 != 4 {
        entry.trailer = Some(Trailer { host: TrailerHost::YouTube, id: "fixtureclip1".into() });
        entry.trailer_url = Some("https://video.example/watch?v=fixtureclip1".into());
    }
    entry
}

thread_local! {
    /// Whether a panic here would be caught: the panic hook leaves the engine running then.
    static GUARDED: Cell<u32> = const { Cell::new(0) };
}

/// Whether the code running now is inside [`guarded`].
pub fn in_guard() -> bool {
    GUARDED.with(|depth| depth.get() > 0)
}

/// Run `work`, and when it panics log that and go on: one page's bug in a callback from GTK's
/// main loop would otherwise abort the whole app, mid-episode.
pub fn guarded(what: &str, work: impl FnOnce()) -> bool {
    GUARDED.with(|depth| depth.set(depth.get() + 1));
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).is_ok();
    GUARDED.with(|depth| depth.set(depth.get() - 1));
    if !done {
        tracing::error!(what, "a callback panicked and was skipped");
    }
    done
}

#[cfg(not(feature = "fixtures"))]
fn with_fixture_trailer(entry: Entry) -> Entry {
    entry
}

#[cfg(test)]
mod tests {
    use super::*;
    use kaeri_model::catalog::{ContentList, ResumePoint};
    use kaeri_model::progress::TitleProgress;

    #[test]
    fn a_panic_in_one_listener_is_caught_and_the_next_one_still_runs() {
        let mut heard = Vec::new();
        assert!(!guarded("a test", || panic!("a page broke")));
        assert!(!in_guard(), "the guard is left");
        assert!(guarded("a test", || heard.push(2)));
        assert_eq!(heard, [2]);
    }

    /// Art taken off a picture while it is still being decoded (private mode turned on as the
    /// cast's art arrives) never lands on it; another picture of the same art still gets it.
    #[test]
    fn art_cleared_while_it_decodes_never_lands() {
        crate::gtk_test::run(|| {
            let runtime = tokio::runtime::Runtime::new().expect("a runtime");
            let dir = tempfile::tempdir().expect("a scratch directory");
            let ctx = crate::window::Ctx::for_tests(runtime.handle(), dir.path());
            let mut png = std::io::Cursor::new(Vec::new());
            image::RgbaImage::new(2, 2)
                .write_to(&mut png, image::ImageFormat::Png)
                .expect("a PNG");
            let url = "https://art.example/cover.png";
            let (cleared, shown) = (gtk::Picture::new(), gtk::Picture::new());
            ctx.hub.art(&cleared, Some(url));
            ctx.hub.art(&shown, Some(url));
            ctx.hub
                .take(vec![Event::ArtworkReady { url: url.into(), bytes: png.into_inner() }]);
            // The decode runs off the main loop, which has not turned since the art arrived.
            ctx.hub.art_clear(&cleared);
            assert!(
                crate::gtk_test::pump_until(5_000, || shown.paintable().is_some()),
                "the art was decoded"
            );
            assert!(cleared.paintable().is_none(), "the cleared picture stays empty");
        });
    }

    #[test]
    fn a_start_over_the_service_refused_outlasts_the_status_after_it() {
        use kaeri_model::group::{SyncProblem, SyncStatus};
        let mut known = Known::default();
        known.take(&Event::SyncProblem(SyncProblem::ClearRefused));
        known.take(&Event::SyncStatus(SyncStatus::default()));
        assert_eq!(known.sync_problem, Some(SyncProblem::ClearRefused));
        known.take(&Event::SyncProblem(SyncProblem::Unreachable));
        known.take(&Event::SyncStatus(SyncStatus::default()));
        assert_eq!(known.sync_problem, None);
    }

    #[test]
    fn a_new_install_with_only_the_demo_has_not_been_used() {
        let mut known = Known::default();
        assert!(!known.used());
        known.providers = vec![kaeri_model::sources::ProviderRow {
            id: "demo".into(),
            is_demo: true,
            ..Default::default()
        }];
        assert!(!known.used(), "the demo alone is how every install starts");
        known.providers.push(kaeri_model::sources::ProviderRow {
            id: "source.example".into(),
            ..Default::default()
        });
        assert!(known.used());
    }

    #[test]
    fn progress_moves_the_title_wherever_it_was_seen() {
        let mut known = Known::default();
        let id = AnilistId::new(7);
        known.take(&Event::Content {
            view: ContentFor::Continue,
            content: ContentList::Entries(vec![Entry::new(id, "A title")]),
        });
        known.take(&Event::Progress {
            id,
            progress: Some(TitleProgress { done: 3, next: 4 }),
            resume: Some(ResumePoint { position: 60.0, fraction: None }),
            episodes: Vec::new(),
            private: None,
            kept: false,
        });
        let entry = &known.entries[&7];
        assert_eq!(entry.progress, Some(TitleProgress { done: 3, next: 4 }));
        assert_eq!(entry.resume.map(|r| r.position), Some(60.0));
    }

    #[test]
    fn the_library_list_does_not_move_continue_back_to_episode_one() {
        use kaeri_model::catalog::LibrarySegment;
        let mut known = Known::default();
        let id = AnilistId::new(900_001);
        let mut local = Entry::new(id, "A title");
        local.episodes = Some(12);
        local.progress = Some(TitleProgress { done: 6, next: 7 });
        local.resume = Some(ResumePoint { position: 606.0, fraction: Some(0.42) });
        known.take(&Event::Content {
            view: ContentFor::Continue,
            content: ContentList::Entries(vec![local.clone()]),
        });
        let mut tracked = local.clone();
        tracked.progress = Some(TitleProgress { done: 12, next: 1 });
        known.take(&Event::Content {
            view: ContentFor::Library(LibrarySegment::Completed),
            content: ContentList::Entries(vec![tracked]),
        });
        let row = crate::say::queue_item(&known.entries[&900_001], None);
        assert_eq!(row.episode, 7, "Continue says: {}", row.action);
    }

    #[test]
    fn a_view_without_air_dates_keeps_what_the_title_already_aired() {
        use kaeri_model::catalog::Aired;
        let mut known = Known::default();
        let id = AnilistId::new(5);
        let mut local = Entry::new(id, "A title");
        local.last_aired = Some(Aired { episode: 3, ago: 600 });
        known.take(&Event::Content {
            view: ContentFor::Continue,
            content: ContentList::Entries(vec![local]),
        });
        known.take(&Event::Content {
            view: ContentFor::Calendar,
            content: ContentList::Entries(vec![Entry::new(id, "A title")]),
        });
        assert_eq!(known.entries[&5].last_aired.map(|a| a.episode), Some(3));
    }

    #[test]
    fn a_title_first_seen_in_another_view_is_kept_as_it_came() {
        let mut known = Known::default();
        let id = AnilistId::new(6);
        let mut tracked = Entry::new(id, "A title");
        tracked.progress = Some(TitleProgress { done: 2, next: 3 });
        known.take(&Event::Content {
            view: ContentFor::Calendar,
            content: ContentList::Entries(vec![tracked]),
        });
        assert_eq!(known.entries[&6].progress.map(|p| p.next), Some(3));
    }

    #[test]
    fn the_reason_there_are_no_sources_stands_until_there_are_some() {
        let mut known = Known::default();
        known.take(&Event::ProviderNote(kaeri_model::Msg::Store(
            kaeri_model::StoreMsg::PluginsLoadFailed { reason: "a folder".into() },
        )));
        assert!(known.provider_note.as_deref().is_some_and(|note| note.contains("a folder")));
        known.take(&Event::Providers(Vec::new()));
        assert!(known.provider_note.is_some(), "an empty list keeps it");
    }

    #[test]
    fn a_sign_in_waits_through_the_browser_and_ends_with_its_job_or_the_account() {
        let mut known = Known::default();
        let connect = JobId::new(1);
        known.signing.insert("mal".into(), SignIn::Job(Some(connect)));
        known.take(&Event::Authorize {
            tracker: "mal".into(),
            url: "https://tracker.example/authorize".into(),
            callback_scheme: "kaeri".into(),
        });
        // The job that opened the browser ends; the sign-in goes on.
        known.take(&Event::JobDone(connect));
        assert_eq!(known.signing.get("mal"), Some(&SignIn::Browser));
        let finish = JobId::new(2);
        known.signing.insert("mal".into(), SignIn::Job(Some(finish)));
        known.take(&Event::JobDone(finish));
        assert!(known.signing.is_empty(), "a finished redirect ends it");

        known.signing.insert("simkl".into(), SignIn::Job(Some(JobId::new(3))));
        let mut state = kaeri_model::sync::SyncState::new("simkl");
        state.connected = true;
        known.take(&Event::Sync(Box::new(state)));
        assert!(known.signing.is_empty(), "signed in ends it");
    }

    #[test]
    fn a_choice_changes_the_listing_and_a_pin_that_cannot_be_used_is_told_once() {
        let mut known = Known::default();
        let id = AnilistId::new(7);
        let option = |provider: &str| SourceOption {
            provider_id: provider.into(),
            name: provider.into(),
            covered: 6,
            of: 13,
            pinned: provider == "a",
            note: None,
            releases: Vec::new(),
            pinned_release: None,
            first: None,
            last: None,
            lacking: Vec::new(),
            lacking_since: None,
        };
        known.take(&Event::SourceOptions { id, options: vec![option("a"), option("b")] });
        known.choose(id, Some("b"), None);
        let listed = &known.source_options[&7];
        assert!(!listed[0].pinned && listed[1].pinned);

        assert!(known.say_pin(id, "a"));
        assert!(!known.say_pin(id, "a"), "told once");
        known.choose(id, None, None);
        assert!(known.say_pin(id, "a"), "a new choice may meet it again");
        assert!(!known.say_pin(id, "a"));
        known.visit(id);
        assert!(known.say_pin(id, "a"), "a new visit tells it again");
    }

    #[test]
    fn closing_counts_what_downloads_and_what_seeds() {
        let row = |state| DownloadRow {
            id: 1,
            anilist_id: AnilistId::new(1),
            title: "A title".into(),
            episode: "1".into(),
            state,
            fraction: 0.0,
            downloaded: 0,
            total: 0,
            error: None,
            path: None,
            ahead: false,
            private: false,
        };
        let mut known = Known::default();
        known.take(&Event::Downloads(vec![
            row(DownloadState::Active),
            row(DownloadState::Queued),
            row(DownloadState::Done),
            row(DownloadState::Paused),
        ]));
        assert_eq!(known.running(), (2, 0));
    }
}
