//! What the effect layer keeps between one command and the next, on its own side of the seam.
//!
//! The interface's `App` held some of it, and the loop the rest, and `dispatch` read the config
//! and the episode table off the `App`. This is the engine side's half: the config, which it
//! owns, its record of the titles the front end shows, the live player's controls, and the
//! torrent stack the settings stand down and back up. The engine's actor owns it, beside the
//! `Services`, and nothing here reads the interface.
//!
//! Not here: the receiving ends of the channels the actor reads, and the count the jobs are
//! numbered by, which `Engine::send` keeps so that it can say a job's number at once.

use std::sync::{Arc, RwLock};

use kaeri_core::{
    config::{Config, Paths},
    ids::AnilistId,
};
use kaeri_model::{Msg, command::PlayerCommand, playback::PlaybackId};
use kaeri_providers::{proxy::TorrentRoute, torrent::TorrentSession};
use tokio::sync::mpsc;

use crate::{
    SharedConfig,
    cache::TitleCache,
    config::ConfigState,
    outbox::Played,
    playback::autonext::Staging,
    sources::{TorrentUp, torrent::TorrentTasks},
};

/// Where a bring-up of torrent playback reports in, tagged with the bring-up it answers.
pub type Arrivals = mpsc::UnboundedSender<(u64, Result<TorrentUp, Msg>)>;

/// The effect layer's own state: what commands read and leave for the commands after them.
pub struct EngineState {
    /// The config: the one in effect, which the work runs on and each playback builds its
    /// player from, so a setting changed on screen reaches the next one; and the file's, which
    /// a new source order is checked against, to tell a reorder from a change of which sources
    /// there are. The engine's own: front ends ask it for changes.
    pub config: ConfigState,
    /// The live player's control channel. Replaced on each new playback, so a stale sender
    /// from a finished episode can never steer the current one.
    pub player_tx: Option<mpsc::UnboundedSender<PlayerCommand>>,
    /// The playback started last, while it finds its stream: a Stop that reaches it before it
    /// opens a player sets this, and it opens none. Closed once it opens, so a Stop from then
    /// on is the session's, read off `player_tx` as every other control is. `None` for a play
    /// that opens at once.
    pub finding: Option<tokio::sync::watch::Sender<bool>>,
    /// The same playback's skip of the source being asked: each `SkipSource` moves the count,
    /// which the walk through the sources watches, and the playback until its first frame. Set
    /// where `finding` is.
    pub skipping: Option<tokio::sync::watch::Sender<u64>>,
    /// Whether the viewer asked this playback to begin at 0 (`PlayFromBeginning`). Set where
    /// `finding` is.
    pub beginning: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// Each playback's door, where a release picked in the player is handed to it: see
    /// [`crate::playback::switch`].
    pub switches: crate::playback::switch::Doors,
    /// Sub or dub as last picked in the player, and for which title: a play of that title goes
    /// by it over the show's own setting, as the rest go by the session's.
    pub translation_picked:
        Option<(kaeri_core::ids::AnilistId, kaeri_core::media::Translation)>,
    /// The copy of the config the background tasks read: the download manager, the seeding
    /// watch and the stream cache's. Brought up to `config` whenever a setting is written, so
    /// "saved" and "in effect" are the same moment.
    pub shared_config: SharedConfig,
    /// The torrent stack's live parts, held so a settings change can tear them down and stand
    /// them back up without a restart.
    pub torrent_tasks: TorrentTasks,
    /// The route torrent traffic takes and the session on it, once torrent playback is up.
    /// Replaced along with the tasks above when the settings stand the stack down and back up.
    pub torrent_route: Option<(TorrentRoute, Arc<TorrentSession>)>,
    /// Where torrent playback reports in once it is up. The actor holds the other end.
    pub arrivals: Arrivals,
    /// Playbacks started so far: what the next one is numbered after, so that what each says
    /// is told apart from what another of the same episode says.
    pub playbacks: u64,
    /// The engine's record of the titles the front end shows: see [`TitleCache`].
    pub cache: TitleCache,
    /// Which playback Now Playing shows, and what it goes back to: see [`Staging`].
    pub staging: Staging,
    /// Where the app is, as the front end last said: in the background torrents wait.
    pub phase: kaeri_model::command::AppState,
    /// The network the device uses, as the front end last said: on cellular only what the
    /// settings let run there runs, and in Low Data Mode downloads and seeding wait.
    pub network: crate::phases::Network,
    /// Whether the front end has said the network yet. Until it has, nothing waits on Wi-Fi
    /// starts: the network may be cellular.
    pub network_said: bool,
    /// What to ask for again once the network is back: see [`crate::connectivity`].
    pub missed: crate::connectivity::Missed,
    /// Once "Up next for you" has been asked for: the titles on Continue when it was last sent,
    /// so that a change to them sends it again. See [`crate::catalog::up_next`].
    pub up_next_queue: Option<Vec<u32>>,
    /// Home as last sent, and the parts on their way: see [`crate::catalog::home`].
    pub home: crate::catalog::home::HomeMemory,
    /// Once Home has been asked for: where Continue stood when it was last loaded, so that a
    /// change to it sends Home again.
    pub home_mark: Option<u64>,
    /// When each title's sources were last checked from Home, so a title looked at twice in a
    /// row is asked about once.
    pub probed: std::collections::HashMap<kaeri_core::ids::AnilistId, i64>,
    /// What the device last said of itself: see [`crate::autoplay`].
    pub device: kaeri_model::trailer::Device,
    /// Whether trailers may start by themselves, as last said: see [`crate::autoplay`].
    pub autoplay: Option<kaeri_model::trailer::AutoplayView>,
    /// The TV every play casts to, from [`Command::CastTo`] until casting stops: what auto-next
    /// opens its cast with when the TV's window was not kept.
    ///
    /// [`Command::CastTo`]: kaeri_model::command::Command::CastTo
    #[cfg(feature = "cast")]
    pub casting: Option<std::sync::Arc<crate::playback::link::cast::CastOpener>>,
    /// What the torrent session was last told of it, for a setting saved to tell whether that
    /// changed: see [`crate::phases::gate_for`].
    pub gated: Option<crate::phases::Gate>,
    /// Held by each new-episode check while it runs, so two asked for together take turns
    /// rather than both saying the same episode.
    pub episode_check: Arc<tokio::sync::Mutex<()>>,
    /// Keep next: whether it runs, and the top-up asked for while one runs. See
    /// [`crate::downloads::ahead`].
    pub ahead: crate::downloads::ahead::Ahead,
    /// The daily update check, which the Check for updates setting starts and stops.
    pub updates: crate::updates::Daily,
    /// The people the viewer follows, put on the episode rows on their way out: see
    /// [`crate::followed`].
    pub followed: crate::followed::Followed,
    /// Search's kept answers and the search waiting or running: see
    /// [`crate::catalog::search::Searches`].
    pub search: crate::catalog::search::Searches,
    /// How far each title's dub goes, kept, and the lookup running: see
    /// [`crate::titles::dub`].
    pub dubs: crate::titles::dub::Dubs,
    /// The last picks of Surprise me, and the counts of matches it asked.
    pub picks: crate::catalog::surprise::Picks,
    /// The calendar's last window, kept ten minutes: see [`crate::catalog::calendar`].
    pub calendar: crate::catalog::calendar::CalendarMemory,
    /// Episode titles and stills another source gave a table without them, kept, and the
    /// lookup running: see [`crate::titles::names`].
    pub names: crate::titles::names::Names,
    /// The titles whose episodes were listed lately, for listing them again when the sources
    /// change: see [`crate::titles::refresh`].
    pub listed: crate::titles::refresh::Listed,
    /// The hover-card work under way, which a cover hovered again joins: see
    /// [`crate::catalog::cards::HoverAsks`].
    pub hover: crate::catalog::cards::HoverAsks,
    /// The quiet rechecks of episodes that aired and no source lists: see
    /// [`crate::titles::recheck`].
    pub rechecks: crate::titles::recheck::Rechecks,
    /// The episode discussion open, and the episodes whose threads were looked up: see
    /// [`crate::discussion`].
    pub discussion: crate::discussion::Discussions,
    /// The room going, if one is: see [`crate::room`].
    #[cfg(feature = "room")]
    pub room: Option<crate::room::Running>,
    /// The kept rooms being told this device left them, by room id: see
    /// [`crate::room::farewell`]. A rejoin of one calls its farewell off.
    #[cfg(feature = "room")]
    pub room_farewells: std::collections::HashMap<String, crate::room::Farewell>,
    /// The member ids this device's room looks spoke as, which a join hears as its own
    /// (session F96).
    #[cfg(feature = "room")]
    pub room_looks: crate::room::OwnLooks,
    /// What kind of device this is, for the name a room knows it by when the person chose none:
    /// see [`crate::options::EngineOptions::room_kind`].
    pub room_kind: Option<crate::options::RoomKind>,
    /// The room going was joined under a name the person never chose: the device's kind or the
    /// guest word, which is never kept as their name (F79).
    #[cfg(feature = "room")]
    pub room_name_unchosen: bool,
    /// Whether reading is in this build, the edition, and the medium: see [`crate::reading`].
    pub reading: crate::reading::ReadingState,
    /// The open reader session and the page worker: see [`crate::reading::session`].
    pub reader: crate::reading::Reader,
}

impl EngineState {
    /// The network as the front end last said it, or `None` before it has said one.
    pub fn said_network(&self) -> Option<crate::phases::Network> {
        self.network_said.then_some(self.network)
    }

    /// The engine side as it starts: on the config the app was launched with, and the file's,
    /// as given or as it is at `paths`. No torrent stack yet, and `arrivals` for it to report on
    /// when one is brought up.
    pub fn new(
        config: Config,
        saved: Option<Config>,
        paths: &Paths,
        arrivals: Arrivals,
    ) -> Self {
        Self {
            shared_config: Arc::new(RwLock::new(config.clone())),
            config: ConfigState::new(config, saved, paths),
            player_tx: None,
            finding: None,
            skipping: None,
            beginning: None,
            switches: Default::default(),
            translation_picked: None,
            torrent_tasks: TorrentTasks::default(),
            torrent_route: None,
            arrivals,
            playbacks: 0,
            cache: TitleCache::default(),
            staging: Staging::default(),
            phase: Default::default(),
            network: Default::default(),
            network_said: false,
            missed: Default::default(),
            up_next_queue: None,
            home: Default::default(),
            home_mark: None,
            probed: Default::default(),
            device: Default::default(),
            autoplay: None,
            #[cfg(feature = "cast")]
            casting: None,
            gated: None,
            episode_check: Arc::default(),
            ahead: Default::default(),
            updates: Default::default(),
            followed: Default::default(),
            search: Default::default(),
            dubs: Default::default(),
            picks: Default::default(),
            calendar: Default::default(),
            names: Default::default(),
            listed: Default::default(),
            hover: Default::default(),
            rechecks: Default::default(),
            discussion: Default::default(),
            #[cfg(feature = "room")]
            room: None,
            #[cfg(feature = "room")]
            room_farewells: std::collections::HashMap::new(),
            #[cfg(feature = "room")]
            room_looks: Default::default(),
            room_kind: None,
            #[cfg(feature = "room")]
            room_name_unchosen: false,
            reading: Default::default(),
            reader: Default::default(),
        }
    }

    /// The next playback, of `episode` of `id`, numbered, and the record told it is starting.
    pub(crate) fn next_playback(&mut self, id: AnilistId, episode: &str) -> Played {
        self.playbacks += 1;
        let played =
            Played { serial: PlaybackId::new(self.playbacks), id, episode: episode.to_owned() };
        self.cache.started(&played);
        played
    }
}
