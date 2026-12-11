//! What a start takes beside the app's host, and how it fails: the only types that cross which
//! are this crate's own rather than the model's.

use std::sync::Arc;

use kaeri_engine::options::{AppClients, Background};
use kaeri_model::{Msg, playback::PlayerTheme};

use crate::host::FfiPageDecoder;

/// Where the engine keeps its files: directories the app chooses, such as its Application
/// Support and Caches directories on macOS, or its container's on iOS.
///
/// Paths as strings, which every foreign language has. Each is created when it is missing.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiDirs {
    /// Where `config.toml` is, and the plugins.
    pub config: String,
    /// Where the database is.
    pub data: String,
    /// Where what can be fetched again is kept: covers, logs, the player's leftovers.
    pub cache: String,
}

/// The work the engine does on its own beside the commands, each piece on its own switch: the
/// engine's [`Background`], as an app hands it over.
///
/// Every field is on unless the app says otherwise, as the terminal app launches, so a front end
/// names only what it turns off: the sync loops, say, where the system runs the app's background
/// work on a schedule of its own. Without the desktop feature there is no player to check, and
/// `player_check` does nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct FfiBackground {
    /// Sweep old logs, stale covers and the player's leftovers at launch, and the torrent cache
    /// when torrents are off.
    #[uniffi(default = true)]
    pub prune: bool,
    /// Ask once a day whether there is a new release, and say so when there is.
    #[uniffi(default = true)]
    pub update_check: bool,
    /// Say what aired since the last launch for the shows being watched.
    #[uniffi(default = true)]
    pub digest: bool,
    /// Keep the mapping datasets current, which the trackers match titles by.
    #[uniffi(default = true)]
    pub datasets: bool,
    /// Push what is queued to the trackers, and pull their lists, on a timer.
    #[uniffi(default = true)]
    pub sync_loops: bool,
    /// Ask each joined plugin store for its list once at launch.
    #[uniffi(default = true)]
    pub store_refresh: bool,
    /// Check that mpv is there to play, and say so at launch.
    #[uniffi(default = true)]
    pub player_check: bool,
    /// Keep next: queue the next episodes of each show being watched, at launch and as the
    /// viewer moves on. Off for a background task's engine, which has seconds to do its work.
    #[uniffi(default = true)]
    pub keep_next: bool,
    /// Join the cast the last run left running on a TV, quietly. Off for a background task's
    /// engine, which then neither reaches for the TV nor touches the record of the cast.
    #[uniffi(default = true)]
    pub rejoin_cast: bool,
}

impl Default for FfiBackground {
    /// Everything on, as the terminal app launches.
    fn default() -> Self {
        Background::default().into()
    }
}

impl From<Background> for FfiBackground {
    fn from(background: Background) -> Self {
        let Background {
            prune,
            update_check,
            digest,
            datasets,
            sync_loops,
            store_refresh,
            player_check,
            keep_next,
            rejoin_cast,
        } = background;
        Self {
            prune,
            update_check,
            digest,
            datasets,
            sync_loops,
            store_refresh,
            player_check,
            keep_next,
            rejoin_cast,
        }
    }
}

impl From<FfiBackground> for Background {
    fn from(background: FfiBackground) -> Self {
        let FfiBackground {
            prune,
            update_check,
            digest,
            datasets,
            sync_loops,
            store_refresh,
            player_check,
            keep_next,
            rejoin_cast,
        } = background;
        Self {
            prune,
            update_check,
            digest,
            datasets,
            sync_loops,
            store_refresh,
            player_check,
            keep_next,
            rejoin_cast,
        }
    }
}

/// What the app says of itself as it starts the engine: how it dresses the player, what it runs
/// on, the sign-in clients it ships with, and where tokens are kept.
///
/// Every field has a default, and [`FfiStart::default`], `FfiStart()` in Swift, is the engine as
/// it started before there was a choice: the terminal app's palette and the app's keychain. The
/// two enums are optional only because UniFFI cannot give an enum field a default; `None` is
/// the default named on each.
#[derive(Clone, Default, uniffi::Record)]
pub struct FfiStart {
    /// How the player's own interface is dressed: the app's palette. `None` for the terminal
    /// app's immersive palette.
    #[uniffi(default = None)]
    pub theme: Option<PlayerTheme>,
    /// What the app runs on, which a plugin store calls this device when it joins with an
    /// invite, unless the person joining names it otherwise: [`FfiPlatform::device_label`].
    /// `None` for "Computer".
    #[uniffi(default = None)]
    pub platform: Option<FfiPlatform>,
    /// The AniList client the app registered and ships with, for signing in through its own
    /// URL scheme. Not yet used: native sign-in (E6) reads it.
    #[uniffi(default = None)]
    pub anilist_client_id: Option<String>,
    /// Where the AniList client redirects, as it was registered: an Android App Link such as
    /// `https://kaeri.app/auth/anilist`, which no other app can claim, where the implicit
    /// grant puts the token in the redirect. `None` for the app's scheme,
    /// `kaeri://auth/anilist`. `Event::Authorize`'s callback scheme follows it.
    #[uniffi(default = None)]
    pub anilist_redirect_uri: Option<String>,
    /// The MyAnimeList client the app registered and ships with, as `anilist_client_id`.
    #[uniffi(default = None)]
    pub mal_client_id: Option<String>,
    /// Where the MyAnimeList client redirects, `None` for `kaeri://auth/mal`.
    #[uniffi(default = None)]
    pub mal_redirect_uri: Option<String>,
    /// The Simkl client the app registered and ships with, for its device sign-in.
    #[uniffi(default = None)]
    pub simkl_client_id: Option<String>,
    /// The Trakt client the app registered and ships with, for its device sign-in.
    #[uniffi(default = None)]
    pub trakt_client_id: Option<String>,
    /// The Trakt client's secret, for a client that has one; `None` signs in without.
    #[uniffi(default = None)]
    pub trakt_client_secret: Option<String>,
    /// The Google Drive client for this platform: iOS, Android, desktop or TV, whichever the app
    /// registered. Used for sync only. `None` for Kaeri's own client of the platform.
    #[uniffi(default = None)]
    pub google_client_id: Option<String>,
    /// The secret of the desktop or TV Google client, which Google asks for in the token
    /// exchange. `None` for iOS and Android.
    #[uniffi(default = None)]
    pub google_client_secret: Option<String>,
    /// The Dropbox app key, `None` for Kaeri's own.
    #[uniffi(default = None)]
    pub dropbox_app_key: Option<String>,
    /// The Microsoft application (client) id for OneDrive, `None` for Kaeri's own.
    #[uniffi(default = None)]
    pub onedrive_client_id: Option<String>,
    /// Where the trackers' and the plugin stores' tokens are kept. `None` for
    /// [`SecretsMode::Host`].
    #[uniffi(default = None)]
    pub secrets: Option<SecretsMode>,
    /// The language the app speaks, as a catalogue tag such as `de` or `pt-BR`. Starting makes
    /// it the process's language, so the words the engine and the model write come in it
    /// (count lines, headings, search chips), and so does the episode line a TV shows while
    /// casting. A tag the catalogue lacks falls back to the same language in another region,
    /// then English. `None` leaves the process's language as it is: English, unless something
    /// set it.
    #[uniffi(default = None)]
    pub language: Option<String>,
    /// The profile to start in, when the install has profiles: the picker's choice, or what
    /// `Event::ProfileSwitch` named. `None` for the one used last. Ignored for a single user.
    #[uniffi(default = None)]
    pub profile: Option<String>,
    /// Whether the player the app hosts hands its audio over for finding skip times: its libmpv
    /// carries the demuxer tap and the app has given it [`audio_tap_callback`]. `false` finds
    /// none.
    #[uniffi(default = false)]
    pub audio_tap: bool,
    /// Whether reading is on. Every app passes `true`; with `false` every reading command is
    /// refused and the medium is Watch, as in a test written without reading. A Fixtures scene
    /// sets it for itself.
    #[uniffi(default = false)]
    pub reading: bool,
    /// The build's edition: the e-reader build is `ReadOnly`. `None` is `Full`, except on
    /// Android TV, which is always `WatchOnly`.
    #[uniffi(default = None)]
    pub edition: Option<kaeri_model::medium::AppEdition>,
    /// The app's image decoder for page formats the engine cannot read, AVIF on an e-ink
    /// screen. `None` when it has none, and such a page fails as unsupported.
    #[uniffi(default = None)]
    pub page_decoder: Option<Arc<dyn FfiPageDecoder>>,
    /// The app's way into book folders it opens for Kaeri rather than by path, such as a
    /// folder picked in Android's system folder picker. `None` when every folder it adds has a
    /// path; one added without a path then shows as not found.
    #[uniffi(default = None)]
    pub folder_access: Option<Arc<dyn crate::FfiFolderAccess>>,
    /// The platform's own grant of access to a cloud drive, such as Android's authorization
    /// through Google Play services for Google Drive on a phone. `None` when it has none, and
    /// the engine signs in to every cloud drive itself.
    #[uniffi(default = None)]
    pub cloud_authorizer: Option<Arc<dyn crate::FfiCloudAuthorizer>>,
}

impl PartialEq for FfiStart {
    /// Field by field, the decoder, the folder access and the cloud authorizer by identity.
    fn eq(&self, other: &Self) -> bool {
        let Self {
            theme,
            platform,
            anilist_client_id,
            anilist_redirect_uri,
            mal_client_id,
            mal_redirect_uri,
            simkl_client_id,
            trakt_client_id,
            trakt_client_secret,
            google_client_id,
            google_client_secret,
            dropbox_app_key,
            onedrive_client_id,
            secrets,
            language,
            profile,
            audio_tap,
            reading,
            edition,
            page_decoder,
            folder_access,
            cloud_authorizer,
        } = self;
        *theme == other.theme
            && *platform == other.platform
            && *anilist_client_id == other.anilist_client_id
            && *anilist_redirect_uri == other.anilist_redirect_uri
            && *mal_client_id == other.mal_client_id
            && *mal_redirect_uri == other.mal_redirect_uri
            && *simkl_client_id == other.simkl_client_id
            && *trakt_client_id == other.trakt_client_id
            && *trakt_client_secret == other.trakt_client_secret
            && *google_client_id == other.google_client_id
            && *google_client_secret == other.google_client_secret
            && *dropbox_app_key == other.dropbox_app_key
            && *onedrive_client_id == other.onedrive_client_id
            && *secrets == other.secrets
            && *language == other.language
            && *profile == other.profile
            && *audio_tap == other.audio_tap
            && *reading == other.reading
            && *edition == other.edition
            && match (page_decoder, &other.page_decoder) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            }
            && match (folder_access, &other.folder_access) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            }
            && match (cloud_authorizer, &other.cloud_authorizer) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            }
    }
}

impl std::fmt::Debug for FfiStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FfiStart")
            .field("platform", &self.platform)
            .field("reading", &self.reading)
            .field("page_decoder", &self.page_decoder.is_some())
            .field("folder_access", &self.folder_access.is_some())
            .field("cloud_authorizer", &self.cloud_authorizer.is_some())
            .finish_non_exhaustive()
    }
}

/// The address of the engine's audio tap callback, for the app to give its libmpv's
/// `mpv_set_audio_tap` before it starts the player: the audio for finding skip times comes back
/// through it, tagged by each file's load. Then [`FfiStart::audio_tap`] tells the engine.
#[uniffi::export]
pub fn audio_tap_callback() -> u64 {
    kaeri_audio_tap::callback_address() as u64
}

impl FfiStart {
    /// The edition in effect: the TV watches only, whatever the app says.
    pub fn edition(&self) -> kaeri_model::medium::AppEdition {
        use kaeri_model::medium::AppEdition;
        if self.platform == Some(FfiPlatform::AndroidTv) {
            return AppEdition::WatchOnly;
        }
        self.edition.unwrap_or(AppEdition::Full)
    }

    /// Where tokens are kept, the default filled in.
    pub fn secrets_mode(&self) -> SecretsMode {
        self.secrets.unwrap_or_default()
    }

    /// The sign-in clients, as the engine is handed them.
    pub fn app_clients(&self) -> AppClients {
        AppClients {
            anilist: self.anilist_client_id.clone(),
            anilist_redirect: self.anilist_redirect_uri.clone(),
            mal: self.mal_client_id.clone(),
            mal_redirect: self.mal_redirect_uri.clone(),
            simkl: self.simkl_client_id.clone(),
            trakt: self.trakt_client_id.clone(),
            trakt_secret: self.trakt_client_secret.clone(),
            google: self.google_client_id.clone(),
            google_secret: self.google_client_secret.clone(),
            dropbox: self.dropbox_app_key.clone(),
            onedrive: self.onedrive_client_id.clone(),
            cloud_kind: self.platform.and_then(FfiPlatform::cloud_kind),
            no_built_in_clients: false,
        }
    }
}

/// The system an app runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiPlatform {
    MacOs,
    Ios,
    IpadOs,
    /// An Android phone.
    Android,
    /// An Android tablet: a screen at least 600 dp wide the short way.
    AndroidTablet,
    /// Android TV or Google TV: a television driven by a remote, whatever its screen.
    AndroidTv,
    Windows,
}

impl FfiPlatform {
    /// Which of the cloud sign-in clients this system uses: the iOS client for Apple's, the
    /// Android client for a phone or tablet, the TV's device flow, the desktop's loopback.
    pub fn cloud_kind(self) -> Option<kaeri_engine::options::CloudClient> {
        use kaeri_engine::options::CloudClient as ClientKind;
        Some(match self {
            Self::MacOs | Self::Ios | Self::IpadOs => ClientKind::Ios,
            Self::Android | Self::AndroidTablet => ClientKind::Android,
            Self::AndroidTv => ClientKind::Tv,
            Self::Windows => ClientKind::Desktop,
        })
    }

    /// What kind of device sync lists this as, on the others' Devices.
    pub fn sync_kind(self) -> kaeri_model::group::SyncDeviceKind {
        use kaeri_model::group::SyncDeviceKind as Kind;
        match self {
            Self::MacOs | Self::Windows => Kind::Computer,
            Self::Ios | Self::Android => Kind::Phone,
            Self::IpadOs | Self::AndroidTablet => Kind::Tablet,
            Self::AndroidTv => Kind::Tv,
        }
    }

    /// A phone or a tablet, which a cast's torrent would keep busy for a whole episode.
    pub fn handheld(self) -> bool {
        matches!(self, Self::Ios | Self::IpadOs | Self::Android | Self::AndroidTablet)
    }

    /// A phone, not a tablet: novel text defaults to left-aligned there.
    pub fn phone(self) -> bool {
        matches!(self, Self::Ios | Self::Android)
    }

    /// What kind of device a room names this one by when the person chose no name (F79).
    pub const fn room_kind(self) -> kaeri_engine::options::RoomKind {
        use kaeri_engine::options::RoomKind as Kind;
        match self {
            Self::MacOs => Kind::Mac,
            Self::Ios => Kind::Iphone,
            Self::IpadOs => Kind::Ipad,
            Self::Android => Kind::AndroidPhone,
            Self::AndroidTablet => Kind::AndroidTablet,
            Self::AndroidTv => Kind::AndroidTv,
            Self::Windows => Kind::Windows,
        }
    }

    /// What a plugin store calls a device of this kind that joins with an invite, unless the
    /// person joining names it otherwise. The kind of device, never its own name, which is
    /// often its owner's.
    pub const fn device_label(self) -> &'static str {
        match self {
            Self::MacOs => "Mac",
            Self::Ios => "iPhone",
            Self::IpadOs => "iPad",
            Self::Android => "Android phone",
            Self::AndroidTablet => "Android tablet",
            Self::AndroidTv => "Android TV",
            Self::Windows => "Windows PC",
        }
    }
}

/// Where the engine keeps the trackers' and the plugin stores' tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, uniffi::Enum)]
pub enum SecretsMode {
    /// Always the app's keychain, through its host: [`FfiHost::secret_get`] and the rest. An iOS
    /// app's, whose keychain is its own.
    ///
    /// [`FfiHost::secret_get`]: crate::FfiHost::secret_get
    #[default]
    Host,
    /// Where the terminal app keeps them, for a Mac app that shares its data: as
    /// `trackers.token_storage` says, with `KAERI_TOKEN_STORAGE` over it as the terminal
    /// has it. `"file"` is `0600` files in `tokens` under the data directory, the terminal's own;
    /// `"keychain"` is the app's keychain through its host, which keeps the one item under
    /// service `kaeri` that holds every secret, the one the terminal keeps, with those files as
    /// the fallback. Signing in through one app signs in the other.
    FollowConfig,
}

/// Why [`FfiEngine::start`](crate::FfiEngine::start) could not stand the engine up, by what
/// failed. `msg` names the file or setting and what to do about it, for a front end to word in
/// its language; `reason` is the same in English, to show as it is.
#[derive(Debug, Clone, PartialEq, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    /// One of the directories could not be created.
    #[error("{reason}")]
    Dirs { reason: String, msg: Msg },
    /// `config.toml` could not be read, or says something unsafe or self-contradictory. Refused
    /// rather than replaced by the defaults, which could mean ignoring a proxy setting.
    #[error("{reason}")]
    Config { reason: String, msg: Msg },
    /// The database could not be opened.
    #[error("{reason}")]
    Store { reason: String, msg: Msg },
    /// The HTTP client could not be built from the network settings.
    #[error("{reason}")]
    Client { reason: String, msg: Msg },
    /// The runtime the engine runs on could not be started.
    #[error("{reason}")]
    Runtime { reason: String, msg: Msg },
    /// The engine itself did not start.
    #[error("{reason}")]
    Engine { reason: String, msg: Msg },
    /// A TV's remote could not start listening, or could not forget a phone.
    #[error("{reason}")]
    Remote { reason: String, msg: Msg },
    /// The hosted player's libmpv core did not start. Only in a build with the `mpv-host`
    /// feature, so the phones' bindings never have it.
    #[cfg(feature = "mpv-host")]
    #[error("{reason}")]
    Player { reason: String, msg: Msg },
}

impl FfiError {
    pub(crate) fn dirs(msg: Msg) -> Self {
        Self::Dirs { reason: msg.english(), msg }
    }
    pub(crate) fn config(msg: Msg) -> Self {
        Self::Config { reason: msg.english(), msg }
    }
    pub(crate) fn store(msg: Msg) -> Self {
        Self::Store { reason: msg.english(), msg }
    }
    pub(crate) fn client(msg: Msg) -> Self {
        Self::Client { reason: msg.english(), msg }
    }
    pub(crate) fn runtime(msg: Msg) -> Self {
        Self::Runtime { reason: msg.english(), msg }
    }
    pub(crate) fn engine(msg: Msg) -> Self {
        Self::Engine { reason: msg.english(), msg }
    }
    #[cfg(feature = "remote")]
    pub(crate) fn remote(msg: Msg) -> Self {
        Self::Remote { reason: msg.english(), msg }
    }
    #[cfg(feature = "mpv-host")]
    pub(crate) fn player(msg: Msg) -> Self {
        Self::Player { reason: msg.english(), msg }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_an_app_names_nothing_of_is_the_engine_as_it_started_before() {
        let start = FfiStart::default();
        assert_eq!(start.theme, None);
        assert_eq!(start.platform, None);
        assert_eq!(start.secrets_mode(), SecretsMode::Host);
        assert_eq!(start.app_clients(), AppClients::default());
        let mac = FfiStart {
            secrets: Some(SecretsMode::FollowConfig),
            anilist_client_id: Some("4242".into()),
            google_client_id: Some("g.example".into()),
            dropbox_app_key: Some("d-key".into()),
            onedrive_client_id: Some("o-id".into()),
            ..FfiStart::default()
        };
        assert_eq!(mac.secrets_mode(), SecretsMode::FollowConfig);
        assert_eq!(
            mac.app_clients(),
            AppClients {
                anilist: Some("4242".into()),
                google: Some("g.example".into()),
                dropbox: Some("d-key".into()),
                onedrive: Some("o-id".into()),
                ..AppClients::default()
            }
        );
    }

    #[test]
    fn a_store_calls_each_device_its_kind() {
        let kinds = [
            (FfiPlatform::MacOs, "Mac"),
            (FfiPlatform::Ios, "iPhone"),
            (FfiPlatform::IpadOs, "iPad"),
            (FfiPlatform::Android, "Android phone"),
            (FfiPlatform::Windows, "Windows PC"),
            (FfiPlatform::AndroidTablet, "Android tablet"),
            (FfiPlatform::AndroidTv, "Android TV"),
        ];
        for (platform, label) in kinds {
            assert_eq!(platform.device_label(), label);
        }
    }

    #[test]
    fn an_apps_redirects_and_device_clients_reach_the_engine_as_given() {
        let android = FfiStart {
            anilist_client_id: Some("4242".into()),
            anilist_redirect_uri: Some("https://kaeri.app/auth/anilist".into()),
            mal_client_id: Some("a-mal-client".into()),
            simkl_client_id: Some("a-simkl-client".into()),
            trakt_client_id: Some("a-trakt-client".into()),
            ..FfiStart::default()
        };
        let clients = android.app_clients();
        assert_eq!(clients.anilist_redirect.as_deref(), Some("https://kaeri.app/auth/anilist"));
        assert_eq!(clients.callback_scheme("anilist"), "https");
        assert_eq!(clients.redirect("mal"), "kaeri://auth/mal", "MyAnimeList keeps its scheme");
        assert_eq!(clients.simkl.as_deref(), Some("a-simkl-client"));
        assert_eq!(clients.trakt.as_deref(), Some("a-trakt-client"));
        assert_eq!(clients.trakt_secret, None);
    }

    #[test]
    fn the_background_an_app_names_nothing_of_is_the_terminal_apps_launch() {
        // Every switch defaults to on, here and in the bindings, so an app turns off only what it
        // names, and a switch added later starts on for an app that does not know of it yet.
        assert_eq!(Background::from(FfiBackground::default()), Background::default());
        let quiet = FfiBackground { sync_loops: false, ..FfiBackground::default() };
        assert_eq!(
            Background::from(quiet),
            Background { sync_loops: false, ..Background::default() }
        );
        assert_eq!(
            FfiBackground::from(Background::none()),
            FfiBackground {
                prune: false,
                update_check: false,
                digest: false,
                datasets: false,
                sync_loops: false,
                store_refresh: false,
                player_check: false,
                keep_next: false,
                rejoin_cast: false,
            }
        );
    }
}
