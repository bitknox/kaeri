//! The folder road of cross-device sync in the running engine: setting a group up, joining one,
//! a pass through the folder, and the status the Sync section shows.
//!
//! What is kept, and where: the folder and the device's name in the personal tables' `sync_meta`,
//! so each profile has its own group; the group keyring, the device's key seed, the recovery key
//! and a WebDAV password in the profile's token store, so they live wherever the host keeps
//! tokens and never in a file of ours.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use kaeri_model::{
    event::Event,
    group::{
        SyncDeviceKind, SyncDeviceView, SyncFolderKind, SyncFolderSpec, SyncFolderView,
        SyncNoteView, SyncPairProblem, SyncProblem, SyncSignInStep, SyncStatus,
    },
};
use kaeri_store::sync::{Effect, kinds};
use kaeri_sync::{
    SyncError,
    folder::{DirTarget, FolderError, FolderTarget},
    keys::{self, DeviceKey, Keyring, RecoveryKey},
    lan::{self, Identity, Listener, Me},
    nextcloud,
    peer::PeerReport,
    road::{FolderReport, FolderRoad},
    webdav::{Password, WebDavTarget},
};

/// What the app's DNS-SD speaks to sync through [`ThisDevice::set_network`].
pub mod network {
    pub use kaeri_sync::lan::{
        Advert, Advertiser, Browser, Discovery, DiscoverySink, Found, SERVICE_TYPE,
    };
}

use crate::{
    cloud::{self, Ended, Service},
    host::Host,
    outbox::{Internal, Outbox},
    plugin_stores::Stores,
    services::Services,
    tracking,
};

/// The folder under a WebDAV or Nextcloud address that holds the group.
const ROOT: &str = "kaeri-sync";
/// How long the person has to approve a Nextcloud sign-in.
const LOGIN_WAIT: Duration = Duration::from_secs(300);
/// Between passes while the engine runs.
pub const EVERY: Duration = Duration::from_secs(300);

pub(crate) const KEYRING: &str = "sync-keyring";
const SEED: &str = "sync-seed";
const RECOVERY: &str = "sync-recovery";
pub(crate) const PASSWORD: &str = "sync-password";
const FOLDER: &str = "engine.folder";
const NAME: &str = "engine.name";
const LAST: &str = "engine.last";
const ERROR: &str = "engine.error";
/// A problem a person can fix, kept until a pass works: `signin:<kind>`.
const PROBLEM: &str = "engine.problem";
const SIGN_IN: &str = "signin:";
/// [`PROBLEM`] once the folder's group was started over on another device: no pass runs until
/// this device joins the new group.
const REPLACED: &str = "replaced";
/// How many devices hold history in the folder that replaced this device's group, for the
/// restore screen that joins it. Kept while [`REPLACED`] stands.
const REPLACED_DEVICES: &str = "engine.replaced_devices";
/// When the recovery key this device holds was made, in Unix seconds.
const RECOVERY_MADE: &str = "engine.recovery_made";
/// `1` while the folder says the group holds back from this device (its Sync switch is off).
const HELD: &str = "engine.held";
/// `1` once a pass or another device said the group removed this device: setting sync up or
/// joining again then starts over under a new id.
const REMOVED: &str = "engine.removed";
/// `1` while a rotation the person asked for (removing a device, a new recovery key) waits for
/// a pass that reaches the folder; that pass shows the new recovery key.
const ROTATE: &str = "engine.rotate";
/// A recovery key this device showed this recently, then replaced by another device's rotation,
/// is shown again with its replacement, as when two removals ran at once.
const SHOWN_LATELY: i64 = 3_600;
/// What kind of device this is, as the app said: [`SyncDeviceKind::word`].
const KIND: &str = "engine.kind";
/// This device's remote key as the app said: `tv:<hex>` or `phone:<hex>`.
const REMOTE_KEY: &str = "engine.remote_key";
/// How long pairing by code waits for the browse to find a device showing one.
const FIND_WAIT: Duration = Duration::from_secs(4);
/// Once one is found, how much longer the browse goes on for others.
const FIND_MORE: Duration = Duration::from_millis(400);
/// What the folder road keeps of the folder it reads (cursors, numbers published), which means
/// nothing in another folder.
const ROAD_META: &str = "folder.";

/// The parts of the services a pass needs, owned, so a pass can run on a task of its own.
#[derive(Clone)]
pub struct Ctx {
    pub store: kaeri_store::Store,
    pub sync: tracking::Sync,
    pub host: Arc<dyn Host>,
    pub stores: Stores,
    pub syncing: Arc<SyncHub>,
    /// The book servers, whose sign-ins a paired device may ask for (see
    /// [`crate::setup_from`]).
    pub book_sources: crate::read_sources::BookSources,
    /// The sign-in clients this build ships with, for the cloud drives.
    pub clients: crate::options::AppClients,
    /// A fixture build: cloud sign-in goes to a fake service and the folder is kept in memory.
    pub fixture: bool,
}

impl Ctx {
    pub fn of(services: &Services) -> Self {
        Self {
            store: services.store.clone(),
            sync: services.sync.clone(),
            host: services.host.clone(),
            stores: services.stores.clone(),
            syncing: services.syncing.clone(),
            book_sources: services.book_sources.clone(),
            clients: services.app_clients.clone(),
            fixture: services.fixture_route,
        }
    }
}

/// What the engine keeps of sync between commands.
#[derive(Default)]
pub struct SyncHub {
    road: Mutex<Option<Arc<FolderRoad>>>,
    /// Moves on each time the road is let go or replaced, so a pass that began on the one
    /// before knows its findings belong to a folder no longer used.
    generation: AtomicU64,
    running: AtomicBool,
    effects: Mutex<Vec<Effect>>,
    listener: Mutex<Option<Arc<Listener>>>,
    /// The cloud sign-in under way, and what a test or a fixture build points it at.
    pub cloud: crate::cloud::State,
    /// The language the front end speaks, as a tag, for the page a desktop sign-in ends on.
    language: Mutex<Option<String>>,
    /// The app's DNS-SD: where a device showing a code says so, and how a device given only
    /// the code finds it. See [`ThisDevice::set_network`].
    advertiser: Mutex<Option<Arc<dyn lan::Advertiser>>>,
    browser: Mutex<Option<Arc<dyn lan::Browser>>>,
    /// The instance registered while this device listens for pairing, to withdraw.
    advertised: Mutex<Option<String>>,
    /// Plugin store invites a paired device handed over and this device has not spent: in
    /// memory only (see [`crate::store_join`]).
    pub(crate) store_invites: Mutex<Vec<crate::store_join::Held>>,
    /// Book servers a paired device handed over with their sign-ins, not yet added: in memory
    /// only (see [`crate::setup_from`]).
    pub(crate) book_servers: Mutex<Vec<crate::setup_from::HeldServer>>,
    /// This device's answer to Watch, read, or both, for a paired device that asks.
    medium: Mutex<Option<kaeri_model::medium::KaeriIsFor>>,
    /// How many devices hold history in the folder the last set-up found holding another
    /// group: [`SyncStatus::restore_devices`].
    restore_devices: std::sync::atomic::AtomicU32,
    /// The folder the last set-up found holding another group, as it was tried, sign-in and
    /// all: what the restore dialog's Enter new key and Start over mean when they name only its
    /// kind. In memory only; let go once a folder is taken.
    tried: Mutex<Option<SyncFolderSpec>>,
}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl std::fmt::Debug for SyncHub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncHub").finish_non_exhaustive()
    }
}

impl SyncHub {
    /// What a pass brought for the config, once.
    pub fn take_effects(&self) -> Vec<Effect> {
        std::mem::take(
            &mut *self.effects.lock().unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    /// This device's answer to Watch, read, or both, as it now stands.
    pub fn set_medium(&self, answer: kaeri_model::medium::KaeriIsFor) {
        *self.medium.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(answer);
    }

    /// This device's answer, for a paired device that asks for its setup.
    pub fn medium(&self) -> Option<kaeri_model::medium::KaeriIsFor> {
        *self.medium.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn set_language(&self, language: Option<String>) {
        *self.language.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = language;
    }

    /// The front end's language, English when it said none.
    pub fn language(&self) -> String {
        self.language
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .unwrap_or_else(|| "en".into())
    }

    fn road(&self) -> Option<Arc<FolderRoad>> {
        self.road.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// Let the road go, or replace it. The one before is retired, so a pass still running on
    /// it keeps nothing more in the store.
    fn set_road(&self, road: Option<Arc<FolderRoad>>) {
        let before = {
            let mut slot = self.road.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            self.generation.fetch_add(1, Ordering::AcqRel);
            std::mem::replace(&mut *slot, road)
        };
        if let Some(before) = before {
            before.retire();
        }
    }

    fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// Use `road`, opened from what was kept, unless the road was let go or replaced since
    /// `generation`. The road in use, or none.
    fn open_road(&self, road: Arc<FolderRoad>, generation: u64) -> Option<Arc<FolderRoad>> {
        let mut slot = self.road.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.generation.load(Ordering::Acquire) != generation {
            road.retire();
            return None;
        }
        Some(slot.get_or_insert(road).clone())
    }
}

fn problem(e: &SyncError) -> SyncProblem {
    problem_in(None, e)
}

/// `e` as a problem, in the cloud drive `kind` names when it is one: a refused sign-in is fixed
/// by signing in again.
fn problem_in(kind: Option<&SyncFolderKind>, e: &SyncError) -> SyncProblem {
    if let (SyncError::Folder(FolderError::Unauthorized), Some(kind)) = (e, kind)
        && Service::of(kind).is_some()
    {
        return SyncProblem::SignInNeeded { service: kind.clone() };
    }
    match e {
        SyncError::WrongRecoveryKey | SyncError::BadRecoveryKey => {
            SyncProblem::WrongRecoveryKey
        }
        SyncError::NoGroup => SyncProblem::NoGroup,
        SyncError::GroupExists => SyncProblem::GroupExists,
        SyncError::GroupReplaced => SyncProblem::GroupReplaced,
        SyncError::Folder(_) | SyncError::Network(_) => SyncProblem::Unreachable,
        other => SyncProblem::Other(error_text(other)),
    }
}

/// An error in words for the status's error line, in the person's language where it is one
/// they act on.
fn error_text(e: &SyncError) -> String {
    match e {
        SyncError::Removed => kaeri_i18n::t::sync_device_removed(),
        other => other.to_string(),
    }
}

/// A problem in words, for the status's error line.
fn describe(p: &SyncProblem) -> String {
    match p {
        SyncProblem::SignInNeeded { .. } => "the sign-in is no longer accepted".into(),
        SyncProblem::Unreachable => "the folder could not be reached".into(),
        SyncProblem::NoGroup => "the folder holds no sync group".into(),
        SyncProblem::WrongRecoveryKey => "that recovery key does not open this folder".into(),
        SyncProblem::GroupExists => "the folder already holds a sync group".into(),
        SyncProblem::GroupReplaced => {
            "the folder's group was started over on another device".into()
        }
        SyncProblem::ClearRefused => "the service did not delete the old sync data".into(),
        SyncProblem::Other(text) => text.clone(),
        _ => "sync could not carry on".into(),
    }
}

pub(crate) fn kind_name(kind: &SyncFolderKind) -> &'static str {
    match kind {
        SyncFolderKind::Directory => "dir",
        SyncFolderKind::WebDav => "webdav",
        SyncFolderKind::Nextcloud => "nextcloud",
        SyncFolderKind::GoogleDrive => "google",
        SyncFolderKind::Dropbox => "dropbox",
        SyncFolderKind::OneDrive => "onedrive",
    }
}

pub(crate) fn kind_of(name: &str) -> Option<SyncFolderKind> {
    Some(match name {
        "dir" => SyncFolderKind::Directory,
        "webdav" => SyncFolderKind::WebDav,
        "nextcloud" => SyncFolderKind::Nextcloud,
        "google" => SyncFolderKind::GoogleDrive,
        "dropbox" => SyncFolderKind::Dropbox,
        "onedrive" => SyncFolderKind::OneDrive,
        _ => return None,
    })
}

/// A folder as kept: no secret in it.
#[derive(serde::Serialize, serde::Deserialize)]
struct Saved {
    kind: String,
    address: Option<String>,
    user: Option<String>,
}

pub(crate) fn save_folder(services: &Ctx, spec: &SyncFolderSpec) {
    let saved = Saved {
        kind: kind_name(&spec.kind).to_owned(),
        address: spec.address.clone(),
        user: spec.user.clone(),
    };
    if let Ok(json) = serde_json::to_string(&saved) {
        let _ = services.store.sync_meta_set(FOLDER, &json);
    }
}

fn saved_folder(services: &Ctx) -> Option<SyncFolderSpec> {
    saved_folder_in(&services.store)
}

/// The folder this device syncs through, as kept: no secret in it.
pub(crate) fn saved_folder_in(store: &kaeri_store::Store) -> Option<SyncFolderSpec> {
    let json = store.sync_meta_get(FOLDER).ok().flatten()?;
    let saved: Saved = serde_json::from_str(&json).ok()?;
    Some(SyncFolderSpec {
        kind: kind_of(&saved.kind)?,
        address: saved.address,
        user: saved.user,
        password: None,
    })
}

/// `spec` with what it leaves out of its folder filled in: a restore dialog's Enter new key and
/// Start over send a folder, a WebDAV or a Nextcloud by its kind alone. The folder the last
/// set-up found holding another group comes first, then the folder this device syncs through,
/// when either is of the same kind: its address, its user, and its kept sign-in, which
/// [`target_for`] reads when no password is given. A cloud drive signs in by its kind and needs
/// nothing more.
fn filled(services: &Ctx, mut spec: SyncFolderSpec) -> SyncFolderSpec {
    let addressed = matches!(
        spec.kind,
        SyncFolderKind::Directory | SyncFolderKind::WebDav | SyncFolderKind::Nextcloud
    );
    if !addressed || spec.address.as_deref().is_some_and(|a| !a.trim().is_empty()) {
        return spec;
    }
    let tried = locked(&services.syncing.tried).clone();
    let Some(known) =
        tried.into_iter().chain(saved_folder(services)).find(|known| known.kind == spec.kind)
    else {
        return spec;
    };
    spec.address = known.address;
    if spec.user.is_none() {
        spec.user = known.user;
    }
    if spec.password.is_none() {
        spec.password = known.password;
    }
    spec
}

fn label_of(spec: &SyncFolderSpec) -> String {
    let address = spec.address.clone().unwrap_or_default();
    match spec.kind {
        SyncFolderKind::Directory => address,
        SyncFolderKind::WebDav | SyncFolderKind::Nextcloud => {
            address.split("://").last().unwrap_or(&address).trim_end_matches('/').to_owned()
        }
        SyncFolderKind::GoogleDrive => "Google Drive".into(),
        SyncFolderKind::Dropbox => "Dropbox".into(),
        SyncFolderKind::OneDrive => "OneDrive".into(),
    }
}

/// The target a folder spec names. A Nextcloud sign-in opens the server's login page and waits
/// for the person to approve; what it hands back is kept as a WebDAV login.
///
/// A cloud drive signs in first when this device holds no sign-in for it and `tx` is given, which
/// is how the person is asked; with no `tx` it is a [`SyncProblem::SignInNeeded`].
pub(crate) async fn target_for(
    services: &Ctx,
    tx: Option<&Outbox>,
    spec: &mut SyncFolderSpec,
) -> Result<Arc<dyn FolderTarget>, Ended> {
    let address = spec.address.clone().unwrap_or_default();
    match spec.kind {
        SyncFolderKind::Directory => {
            if address.is_empty() {
                return Err(SyncProblem::Other("no folder was given".into()).into());
            }
            Ok(Arc::new(DirTarget::new(address)))
        }
        SyncFolderKind::WebDav => {
            let password = match &spec.password {
                Some(secret) => secret.0.clone(),
                None => services.sync.tokens.get(PASSWORD).unwrap_or_default(),
            };
            let target = WebDavTarget::new(
                &address,
                spec.user.as_deref().unwrap_or_default(),
                Password::new(password.clone()),
                ROOT,
            )
            .map_err(|e| SyncProblem::Other(e.to_string()))?;
            target.check().await.map_err(|_| SyncProblem::Unreachable)?;
            let _ = services.sync.tokens.set(PASSWORD, &password);
            Ok(Arc::new(target))
        }
        SyncFolderKind::Nextcloud => {
            let (server, login, password) = match (&spec.user, &spec.password) {
                // Signed in before: the app password is kept.
                (Some(login), None) => (
                    address.clone(),
                    login.clone(),
                    services.sync.tokens.get(PASSWORD).unwrap_or_default(),
                ),
                _ => {
                    let (login_name, app_password) =
                        nextcloud_login(services, tx, &address).await?;
                    (address.clone(), login_name, app_password)
                }
            };
            let target =
                nextcloud::webdav_for(&server, &login, Password::new(password.clone()), ROOT)
                    .map_err(|e| SyncProblem::Other(e.to_string()))?;
            let _ = services.sync.tokens.set(PASSWORD, &password);
            spec.user = Some(login);
            Ok(Arc::new(target))
        }
        SyncFolderKind::GoogleDrive | SyncFolderKind::Dropbox | SyncFolderKind::OneDrive => {
            let service = Service::of(&spec.kind).expect("a cloud drive");
            cloud::target(services, service, tx).await
        }
    }
}

/// Sign in to a Nextcloud server through its login page: opened in the browser (said as
/// [`SyncSignInStep::Browser`]), or on a TV shown for a phone to open
/// ([`SyncSignInStep::Page`]). Cancelled as a cloud sign-in is.
async fn nextcloud_login(
    services: &Ctx,
    tx: Option<&Outbox>,
    address: &str,
) -> Result<(String, String), Ended> {
    let kind = SyncFolderKind::Nextcloud;
    // A pass in the background never asks anyone to sign in.
    let Some(tx) = tx else {
        return Err(SyncProblem::Unreachable.into());
    };
    let start =
        nextcloud::start(address).await.map_err(|e| SyncProblem::Other(e.to_string()))?;
    let url = start.login_url.clone();
    if cloud::on_tv(services) {
        cloud::say_for(tx, &kind, Some(SyncSignInStep::Page { url }));
    } else {
        services.host.open_url(&url).map_err(SyncProblem::Other)?;
        cloud::say_for(tx, &kind, Some(SyncSignInStep::Browser { url }));
    }
    let run = services.syncing.cloud.begin(kind.clone(), false);
    let waited = tokio::select! {
        () = run.cancel.notified() => Err(Ended::Cancelled),
        polled = nextcloud::wait(&start, Duration::from_secs(2), LOGIN_WAIT) => Ok(polled),
    };
    services.syncing.cloud.finish(run.id);
    match waited?.map_err(|e| SyncProblem::Other(e.to_string()))? {
        nextcloud::Poll::Done { login_name, app_password, .. } => {
            cloud::say_for(tx, &kind, Some(SyncSignInStep::Finishing));
            Ok((login_name, app_password.expose().to_owned()))
        }
        nextcloud::Poll::Pending => Err(SyncProblem::SignInExpired { service: kind }.into()),
    }
}

pub(crate) fn device_key(services: &Ctx) -> DeviceKey {
    let seed = match services.sync.tokens.get(SEED).ok().and_then(|h| hex::decode(h).ok()) {
        Some(seed) if seed.len() == 32 => seed,
        _ => {
            let seed = keys::new_device_seed().to_vec();
            let _ = services.sync.tokens.set(SEED, &hex::encode(&seed));
            seed
        }
    };
    DeviceKey::from_identity(&seed)
}

pub(crate) fn keep_ring(services: &Ctx, ring: &Keyring) {
    let _ = services.sync.tokens.set(KEYRING, &hex::encode(ring.to_bytes()));
}

fn device_name(services: &Ctx) -> String {
    services.store.sync_meta_get(NAME).ok().flatten().unwrap_or_default()
}

/// Announce this device in the group's log, once enabled and joined.
fn announce_self(services: &Ctx, id: &str, name: &str, key: &DeviceKey) {
    if let Err(e) = services.store.sync_device_add(id, name, &key.public_hex()) {
        tracing::warn!(error = %e, "could not add this device to the sync log");
    }
    crate::store_join::announce_joined(services);
}

/// How sync stands, from the log and what is kept beside it.
pub fn status(services: &Ctx) -> SyncStatus {
    let store = &services.store;
    let clouds = cloud::views(services);
    let Ok(Some(me)) = store.sync_device() else {
        // The name, kept from a rename while sync is off, for the next pairing to use.
        let device_name = Some(device_name(services)).filter(|n| !n.is_empty());
        let restore_devices = restore_devices(services);
        return SyncStatus { clouds, device_name, restore_devices, ..SyncStatus::default() };
    };
    let my_remote = remote_role(store, &me);
    let seen: std::collections::HashMap<String, i64> = store
        .sync_lead_candidates()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|c| c.last_seen.map(|at| (c.device, at)))
        .collect();
    let trackers: std::collections::HashMap<String, Vec<String>> = store
        .sync_lead_candidates()
        .unwrap_or_default()
        .into_iter()
        .map(|c| (c.device, c.trackers))
        .collect();
    // An old id both copies of a device moved away from is listed by neither.
    let retired = store.sync_retired_ids().unwrap_or_default();
    let devices: Vec<SyncDeviceView> = store
        .sync_peers()
        .unwrap_or_default()
        .into_iter()
        .filter(|(id, _, _, removed)| !removed && !retired.contains(id))
        .map(|(id, name, _, _)| {
            let cloud = device_cloud(store, &id);
            SyncDeviceView {
                this_device: id == me,
                last_seen: seen.get(&id).copied().filter(|at| *at > 0),
                trackers: trackers.get(&id).cloned().unwrap_or_default(),
                sign_ins: cloud.signins.iter().filter_map(|k| kind_of(k)).collect(),
                folder: cloud.folder.as_deref().and_then(kind_of),
                asked: crate::handoff::asked_of(store, &id),
                kind: store
                    .sync_reg_value(kinds::DEVICE_KIND, &id)
                    .ok()
                    .flatten()
                    .and_then(|w| SyncDeviceKind::from_word(&w)),
                paused: store.sync_device_paused(&id)
                    || (id == me
                        && store.sync_meta_get(HELD).ok().flatten().as_deref() == Some("1")),
                remote_key: remote_key_for(store, &me, my_remote.as_ref(), &id),
                remote_off: id != me
                    && store
                        .sync_reg_value(kinds::DEVICE_REMOTE, &pair_key(&me, &id))
                        .ok()
                        .flatten()
                        .is_some_and(|v| v == "off"),
                id,
                name: name.unwrap_or_default(),
            }
        })
        .collect();
    let notes = store
        .sync_notes(0)
        .unwrap_or_default()
        .into_iter()
        .map(|n| SyncNoteView {
            id: n.id,
            anilist_id: n.anilist_id,
            episode: n.episode,
            watch_device: n.watch_device,
            unwatch_device: n.unwatch_device,
            at: n.at,
        })
        .collect();
    let joined: Vec<String> =
        services.stores.rows().unwrap_or_default().into_iter().map(|row| row.url).collect();
    let offers = crate::store_join::offers(services, &joined);
    let folder = saved_folder(services);
    // This device's folder, else the one most of the others say they use.
    let group_folder = folder.as_ref().map(|f| f.kind.clone()).or_else(|| {
        let mut counts: Vec<(SyncFolderKind, usize)> = Vec::new();
        for kind in devices.iter().filter(|d| !d.this_device).filter_map(|d| d.folder.clone()) {
            match counts.iter_mut().find(|(k, _)| *k == kind) {
                Some((_, n)) => *n += 1,
                None => counts.push((kind, 1)),
            }
        }
        counts.into_iter().max_by_key(|(_, n)| *n).map(|(kind, _)| kind)
    });
    let recovery_key = folder.is_some() && recovery_key(services).is_some();
    SyncStatus {
        enabled: true,
        device_name: Some(device_name(services)).filter(|n| !n.is_empty()),
        folder: folder.map(|spec| SyncFolderView {
            label: label_of(&spec),
            account: account_of(store, &spec),
            kind: spec.kind,
        }),
        group_folder,
        recovery_key,
        recovery_key_made: recovery_key
            .then(|| store.sync_meta_get(RECOVERY_MADE).ok().flatten())
            .flatten()
            .and_then(|v| v.parse().ok()),
        devices,
        last_synced: store.sync_meta_get(LAST).ok().flatten().and_then(|v| v.parse().ok()),
        syncing: services.syncing.running.load(Ordering::Relaxed),
        error: store.sync_meta_get(ERROR).ok().flatten().filter(|e| !e.is_empty()),
        notes,
        stores_to_join: offers,
        book_servers_to_add: crate::setup_from::offers(services),
        clouds,
        problem: saved_problem(services),
        restore_devices: restore_devices(services),
    }
}

fn saved_problem(services: &Ctx) -> Option<SyncProblem> {
    let kept = services.store.sync_meta_get(PROBLEM).ok().flatten()?;
    if kept == REPLACED {
        return Some(SyncProblem::GroupReplaced);
    }
    let kind = kind_of(kept.strip_prefix(SIGN_IN)?)?;
    Some(SyncProblem::SignInNeeded { service: kind })
}

pub(crate) fn say_status(services: &Ctx, tx: &Outbox) {
    let _ = tx.send(Event::SyncStatus(status(services)));
}

/// Set sync up with a folder: a new group in an empty folder, or, on a device already in a group
/// (paired nearby), the group's first folder. A folder that already holds this device's group,
/// with keys for this device, is taken as it is.
pub async fn start(services: &Ctx, tx: &Outbox, device_name: String, folder: SyncFolderSpec) {
    let kind = folder.kind.clone();
    start_in(services, tx, device_name, folder).await;
    cloud::ended(services, tx, &kind);
}

async fn start_in(
    services: &Ctx,
    tx: &Outbox,
    device_name: String,
    mut folder: SyncFolderSpec,
) {
    let target = match target_for(services, Some(tx), &mut folder).await {
        Ok(target) => target,
        Err(Ended::Cancelled) => {
            leave_nothing(services, &folder, None);
            return say_status(services, tx);
        }
        Err(Ended::Problem(p)) => {
            leave_nothing(services, &folder, Some(&p));
            return fail(services, tx, p);
        }
    };
    if let Err(p) = start_over_if_removed(services, Some(&*target)).await {
        return fail(services, tx, p);
    }
    set_up(services, tx, device_name, target, folder).await;
}

/// Set sync up on `target`, once it is signed in to: see [`settle`].
async fn set_up(
    services: &Ctx,
    tx: &Outbox,
    device_name: String,
    target: Arc<dyn FolderTarget>,
    folder: SyncFolderSpec,
) {
    let enabled = services.store.sync_device().ok().flatten().is_some();
    let id = device_id(services);
    match settle(services, tx, target, &folder, &id).await {
        Ok(road) => {
            if !enabled {
                if let Err(e) = services.store.sync_enable(&id) {
                    return fail(services, tx, SyncProblem::Other(e.to_string()));
                }
                announce_self(services, &id, &device_name, &device_key(services));
                let _ = services.store.sync_meta_set(NAME, &device_name);
            }
            take_folder(services, &folder, road);
            tracking::commands::announce_signed_in(&services.store, &services.sync);
            pass(services, tx).await;
        }
        Err(p) => {
            note_tried(services, &folder, &p);
            leave_nothing(services, &folder, Some(&p));
            fail(services, tx, p);
        }
    }
}

/// Start sync over in a folder that holds another group, whose recovery key is lost: delete what
/// the folder road keeps there, then set sync up as [`start`] does, with a new recovery key.
/// Everything on this device stays. A folder that holds this device's own group is only taken,
/// never deleted. A clear that stops part way leaves `group.bin`, so the folder still asks for a
/// key, and running this again carries on. A TV never sets a group's folder up, so it is
/// refused there.
pub async fn clear_and_start(
    services: &Ctx,
    tx: &Outbox,
    device_name: String,
    folder: SyncFolderSpec,
) {
    let kind = folder.kind.clone();
    clear_and_start_in(services, tx, device_name, folder).await;
    if Service::of(&kind).is_some() || kind == SyncFolderKind::Nextcloud {
        cloud::ended(services, tx, &kind);
    } else {
        cloud::say_for(tx, &kind, None);
    }
}

async fn clear_and_start_in(
    services: &Ctx,
    tx: &Outbox,
    device_name: String,
    mut folder: SyncFolderSpec,
) {
    if cloud::on_tv(services) {
        return fail(services, tx, SyncProblem::Other("a TV does not start sync over".into()));
    }
    folder = filled(services, folder);
    let target = match target_for(services, Some(tx), &mut folder).await {
        Ok(target) => target,
        Err(Ended::Cancelled) => {
            leave_nothing(services, &folder, None);
            // Ended with a problem, so the restore dialog stops saying the old data is being
            // deleted: nothing was. A newer sign-in to the same service carries on instead.
            if services.syncing.cloud.under_way(&folder.kind) {
                return say_status(services, tx);
            }
            return fail(services, tx, SyncProblem::SignInDenied { service: folder.kind });
        }
        Err(Ended::Problem(p)) => {
            leave_nothing(services, &folder, Some(&p));
            return fail(services, tx, p);
        }
    };
    if let Err(p) = start_over_if_removed(services, Some(&*target)).await {
        return fail(services, tx, p);
    }
    cloud::say_for(tx, &folder.kind, Some(SyncSignInStep::Clearing));
    if let Err(p) = fixture_clear(services).await {
        return fail(services, tx, p);
    }
    let (id, key) = (device_id(services), device_key(services));
    match FolderRoad::open_as_member(target.clone(), "", services.store.clone(), &id, key).await
    {
        // This device's own group: nothing to start over.
        Ok(_) => {}
        Err(SyncError::NoGroup | SyncError::GroupExists) => {
            services.syncing.set_road(None);
            if let Err(e) = FolderRoad::clear(&*target, "").await {
                tracing::warn!(error = %e, "could not delete the old sync data in the folder");
                return fail(services, tx, not_cleared(&folder.kind, &e));
            }
            tracing::info!(kind = ?folder.kind, "the folder's old sync data is deleted");
        }
        Err(e) => return fail(services, tx, problem_in(Some(&folder.kind), &e)),
    }
    cloud::say_for(tx, &folder.kind, Some(SyncSignInStep::Finishing));
    if services.fixture {
        tokio::time::sleep(Duration::from_millis(1_500)).await;
    }
    set_up(services, tx, device_name, target, folder).await;
}

/// Why a clear stopped, for the restore screen: a sign-in to renew, a folder out of reach, or a
/// service that would not delete.
fn not_cleared(kind: &SyncFolderKind, e: &SyncError) -> SyncProblem {
    match e {
        SyncError::Folder(FolderError::Unauthorized) if Service::of(kind).is_some() => {
            SyncProblem::SignInNeeded { service: kind.clone() }
        }
        SyncError::Folder(FolderError::Unreachable(_)) | SyncError::Network(_) => {
            SyncProblem::Unreachable
        }
        _ => SyncProblem::ClearRefused,
    }
}

/// The folder's group was started over on another device. This device stops, keeps everything
/// it holds, and forgets the old group's keyring and recovery key, which open nothing there now.
/// The problem is kept, and no pass runs, until it joins the new group with the new key.
fn group_replaced(services: &Ctx, tx: &Outbox) {
    services.syncing.set_road(None);
    for id in [KEYRING, RECOVERY] {
        let _ = services.sync.tokens.clear(id);
    }
    for key in [HELD, ROTATE] {
        let _ = services.store.sync_meta_set(key, "");
    }
    let _ = services.store.sync_meta_remove(RECOVERY_MADE);
    let text = saved_folder(services).map_or_else(
        || describe(&SyncProblem::GroupReplaced),
        |f| kaeri_i18n::t::cloud_err_started_over(&label_of(&f)),
    );
    let _ = services.store.sync_meta_set(ERROR, &text);
    let was = services.store.sync_meta_get(PROBLEM).ok().flatten();
    if was.as_deref() != Some(REPLACED) {
        let _ = services.store.sync_meta_set(PROBLEM, REPLACED);
        let _ = tx.send(Event::SyncProblem(SyncProblem::GroupReplaced));
        tracing::info!(
            "the folder's group was started over on another device; sync stops here"
        );
    }
}

fn replaced_here(services: &Ctx) -> bool {
    services.store.sync_meta_get(PROBLEM).ok().flatten().as_deref() == Some(REPLACED)
}

/// [`SyncStatus::restore_devices`]: what the last set-up found, else, while the group was
/// replaced, what the folder held when last looked.
fn restore_devices(services: &Ctx) -> u32 {
    let found = services.syncing.restore_devices.load(Ordering::Relaxed);
    if found > 0 || !replaced_here(services) {
        return found;
    }
    let kept = services.store.sync_meta_get(REPLACED_DEVICES).ok().flatten();
    kept.and_then(|n| n.parse().ok()).unwrap_or(0)
}

/// Count the devices in the folder that replaced this device's group, once, for the restore
/// screen. Out of reach, it is looked at again on the next pass.
async fn count_replacing(services: &Ctx) {
    if restore_devices(services) > 0 {
        return;
    }
    let Some(mut folder) = saved_folder(services) else { return };
    let Ok(target) = target_for(services, None, &mut folder).await else { return };
    if let Some(found) = devices_in(target.as_ref()).await.filter(|n| *n > 0) {
        let _ = services.store.sync_meta_set(REPLACED_DEVICES, &found.to_string());
    }
}

/// How many devices hold history in the folder, or `None` when it can't be listed.
async fn devices_in(target: &dyn FolderTarget) -> Option<u32> {
    let all = target.list("devices").await.ok()?;
    Some(u32::try_from(all.iter().filter(|e| e.is_dir).count()).unwrap_or(u32::MAX))
}

/// A set-up through a cloud drive that failed or was cancelled leaves no sign-in behind: a
/// service shows as signed in only once its folder has worked. A folder of that service already
/// in use keeps it, and so does a folder that a join comes next for: another group's, joined with
/// its recovery key, or a TV's that holds no group yet.
fn leave_nothing(services: &Ctx, folder: &SyncFolderSpec, problem: Option<&SyncProblem>) {
    let Some(service) = Service::of(&folder.kind) else { return };
    let in_use = saved_folder(services).is_some_and(|f| f.kind == folder.kind);
    if in_use || matches!(problem, Some(SyncProblem::GroupExists | SyncProblem::NoGroup)) {
        return;
    }
    cloud::forget(services, service);
}

/// The id this device writes under: the one it had, even with sync turned off since, so the log
/// carries on; else a new one.
fn device_id(services: &Ctx) -> String {
    services.store.sync_device_kept().ok().flatten().unwrap_or_else(keys::new_device_id)
}

/// Whether the group removed this device, as a pass or another device said, or as the log has
/// it.
fn removed_here(services: &Ctx) -> bool {
    if services.store.sync_meta_get(REMOVED).ok().flatten().as_deref() == Some("1") {
        return true;
    }
    let Some(id) = services.store.sync_device_kept().ok().flatten() else { return false };
    services
        .store
        .sync_peers()
        .unwrap_or_default()
        .iter()
        .any(|(d, _, _, gone)| *gone && *d == id)
}

/// A device the group removed starts over before it sets sync up or joins again: a new id, new
/// keys and no group, with everything it holds kept, so it joins as a new device rather than
/// under the id the group removed for good. `folder`, when given, is asked too, for a device
/// removed while it was away.
async fn start_over_if_removed(
    services: &Ctx,
    folder: Option<&dyn FolderTarget>,
) -> Result<(), SyncProblem> {
    let mut removed = removed_here(services);
    if !removed
        && let (Some(folder), Some(id)) =
            (folder, services.store.sync_device_kept().ok().flatten())
    {
        removed = FolderRoad::is_removed(folder, "", &id).await.unwrap_or(false);
    }
    if removed { start_over(services) } else { Ok(()) }
}

fn start_over(services: &Ctx) -> Result<(), SyncProblem> {
    services.syncing.set_road(None);
    stop_inviting(services);
    services
        .store
        .sync_new_device(&keys::new_device_id())
        .map_err(|e| SyncProblem::Other(e.to_string()))?;
    // The old id's keys go with it: its X25519 key, its key for nearby sessions, the group's.
    for id in [KEYRING, RECOVERY, SEED, LAN_KEY] {
        let _ = services.sync.tokens.clear(id);
    }
    for key in [FOLDER, LAST, ERROR, PROBLEM, HELD, REMOVED, ROTATE] {
        let _ = services.store.sync_meta_set(key, "");
    }
    let _ = services.store.sync_meta_remove(RECOVERY_MADE);
    let _ = services.store.sync_meta_clear(ROAD_META);
    tracing::info!(
        "this device was removed from its sync group and starts over under a new id"
    );
    Ok(())
}

/// The road to a folder this device is about to sync through. A folder holding the group with
/// keys for this device is opened with them. An empty one gets the group: its keyring and
/// recovery key when this device holds them, else new ones, and a new recovery key is said once.
/// A TV never sets a group's folder up: it only joins one. A folder of another group is
/// [`SyncProblem::GroupExists`].
async fn settle(
    services: &Ctx,
    tx: &Outbox,
    target: Arc<dyn FolderTarget>,
    folder: &SyncFolderSpec,
    id: &str,
) -> Result<FolderRoad, SyncProblem> {
    let key = device_key(services);
    let store = services.store.clone();
    match FolderRoad::open_as_member(target.clone(), "", store.clone(), id, key.clone()).await {
        Ok(road) => return Ok(road),
        Err(SyncError::NoGroup) => {}
        Err(SyncError::GroupExists) => {
            let found = devices_in(target.as_ref()).await.unwrap_or(0);
            services.syncing.restore_devices.store(found, Ordering::Relaxed);
            return Err(SyncProblem::GroupExists);
        }
        Err(e) => return Err(problem_in(Some(&folder.kind), &e)),
    }
    if cloud::on_tv(services) {
        return Err(SyncProblem::NoGroup);
    }
    let ring = kept_ring(services).unwrap_or_else(Keyring::generate);
    let (recovery, fresh) = match recovery_key(services) {
        Some(key) => (key, false),
        None => (RecoveryKey::generate(), true),
    };
    let road = FolderRoad::create_with(target, "", store, id, key, ring, &recovery)
        .await
        .map_err(|e| problem_in(Some(&folder.kind), &e))?;
    let _ = services.sync.tokens.set(RECOVERY, &recovery.to_text());
    if fresh {
        let _ = services.store.sync_meta_set(RECOVERY_MADE, &kaeri_store::now().to_string());
        let _ = tx.send(Event::SyncRecoveryKey(recovery.to_text()));
    }
    Ok(road)
}

/// Sync through `folder` from now on, on `road`: what was read of another folder is forgotten.
pub(crate) fn take_folder(services: &Ctx, folder: &SyncFolderSpec, road: FolderRoad) {
    // The old road goes first, so a pass still on it cannot keep its cursors after the clear.
    services.syncing.set_road(None);
    let _ = services.store.sync_meta_clear(ROAD_META);
    services.syncing.restore_devices.store(0, Ordering::Relaxed);
    *locked(&services.syncing.tried) = None;
    let _ = services.store.sync_meta_remove(REPLACED_DEVICES);
    save_folder(services, folder);
    keep_ring(services, &road.keyring());
    for key in [LAST, ERROR, PROBLEM] {
        let _ = services.store.sync_meta_set(key, "");
    }
    services.syncing.set_road(Some(Arc::new(road)));
    announce_cloud(services);
    tracing::info!(kind = ?folder.kind, "the sync folder is ready");
}

fn kept_ring(services: &Ctx) -> Option<Keyring> {
    services
        .sync
        .tokens
        .get(KEYRING)
        .ok()
        .and_then(|h| hex::decode(h).ok())
        .and_then(|b| Keyring::from_bytes(&b).ok())
}

/// Join the group a folder holds, with its recovery key. A device paired nearby keeps its id and
/// its log, which the folder's group then gets.
pub async fn join(
    services: &Ctx,
    tx: &Outbox,
    device_name: String,
    folder: SyncFolderSpec,
    recovery: &str,
) {
    let kind = folder.kind.clone();
    join_in(services, tx, device_name, folder, recovery).await;
    cloud::ended(services, tx, &kind);
}

async fn join_in(
    services: &Ctx,
    tx: &Outbox,
    device_name: String,
    mut folder: SyncFolderSpec,
    recovery: &str,
) {
    let recovery_key = match RecoveryKey::parse(recovery) {
        Ok(key) => key,
        Err(e) => return fail(services, tx, problem(&e)),
    };
    folder = filled(services, folder);
    let target = match target_for(services, Some(tx), &mut folder).await {
        Ok(target) => target,
        Err(Ended::Cancelled) => return say_status(services, tx),
        Err(Ended::Problem(p)) => return fail(services, tx, p),
    };
    if let Err(p) = start_over_if_removed(services, Some(&*target)).await {
        return fail(services, tx, p);
    }
    let enabled = services.store.sync_device().ok().flatten().is_some();
    let id = device_id(services);
    let key = device_key(services);
    match FolderRoad::join(target, "", services.store.clone(), &id, key.clone(), &recovery_key)
        .await
    {
        Ok(road) => {
            if !enabled {
                if let Err(e) = services.store.sync_enable(&id) {
                    return fail(services, tx, SyncProblem::Other(e.to_string()));
                }
                announce_self(services, &id, &device_name, &key);
                let _ = services.store.sync_meta_set(NAME, &device_name);
            }
            let _ = services.sync.tokens.set(RECOVERY, &recovery_key.to_text());
            // Made before this device knew it: the date is not known.
            let _ = services.store.sync_meta_remove(RECOVERY_MADE);
            take_folder(services, &folder, road);
            tracking::commands::announce_signed_in(&services.store, &services.sync);
            pass(services, tx).await;
        }
        Err(e) => fail(services, tx, problem_in(Some(&folder.kind), &e)),
    }
}

/// Move this device to another folder, keeping the group, or stop using one with `None` and go
/// on syncing nearby. The old folder is left as it is; the other devices move when they choose
/// the new one, which already holds keys for them.
pub async fn change_folder(services: &Ctx, tx: &Outbox, folder: Option<SyncFolderSpec>) {
    let Some(id) = services.store.sync_device().ok().flatten() else {
        return fail(services, tx, SyncProblem::NoGroup);
    };
    let Some(mut folder) = folder else {
        // Removing a cloud drive's folder signs out of it too: no sign-in outlives its folder.
        if let Some(service) = saved_folder(services).and_then(|f| Service::of(&f.kind)) {
            cloud::forget(services, service);
        }
        services.syncing.set_road(None);
        let _ = services.store.sync_meta_clear(ROAD_META);
        for key in [FOLDER, LAST, ERROR, PROBLEM] {
            let _ = services.store.sync_meta_set(key, "");
        }
        let _ = services.sync.tokens.clear(PASSWORD);
        announce_cloud(services);
        return say_status(services, tx);
    };
    let kind = folder.kind.clone();
    let target = match target_for(services, Some(tx), &mut folder).await {
        Ok(target) => target,
        Err(Ended::Cancelled) => {
            leave_nothing(services, &folder, None);
            cloud::ended(services, tx, &kind);
            return say_status(services, tx);
        }
        Err(Ended::Problem(p)) => {
            leave_nothing(services, &folder, Some(&p));
            cloud::ended(services, tx, &kind);
            return fail(services, tx, p);
        }
    };
    match settle(services, tx, target, &folder, &id).await {
        Ok(road) => {
            take_folder(services, &folder, road);
            cloud::ended(services, tx, &kind);
            pass(services, tx).await;
        }
        Err(p) => {
            note_tried(services, &folder, &p);
            leave_nothing(services, &folder, Some(&p));
            cloud::ended(services, tx, &kind);
            fail(services, tx, p);
        }
    }
}

/// A folder found holding another group is the one the restore dialog's Enter new key and Start
/// over go to next: see [`filled`].
fn note_tried(services: &Ctx, folder: &SyncFolderSpec, problem: &SyncProblem) {
    if *problem == SyncProblem::GroupExists {
        *locked(&services.syncing.tried) = Some(folder.clone());
    }
}

/// What a device keeps for the cloud, as its `device_cloud` register says.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct DeviceCloud {
    /// Its folder's kind, by [`kind_name`].
    #[serde(default)]
    pub folder: Option<String>,
    /// The sign-ins it can give another device: Dropbox's, and its Nextcloud or WebDAV login.
    #[serde(default)]
    pub signins: Vec<String>,
}

pub(crate) fn device_cloud(store: &kaeri_store::Store, device: &str) -> DeviceCloud {
    store
        .sync_reg_value(kaeri_store::sync::kinds::DEVICE_CLOUD, device)
        .ok()
        .flatten()
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

/// The sign-ins this device can give another, by [`kind_name`].
pub(crate) fn giveable(services: &Ctx) -> Vec<String> {
    let mut out = Vec::new();
    if cloud::signed_in(services, Service::Dropbox) {
        out.push(kind_name(&SyncFolderKind::Dropbox).to_owned());
    }
    if let Some(folder) = saved_folder(services)
        && matches!(folder.kind, SyncFolderKind::Nextcloud | SyncFolderKind::WebDav)
        && services.sync.tokens.get(PASSWORD).is_ok_and(|p| !p.is_empty())
    {
        out.push(kind_name(&folder.kind).to_owned());
    }
    out
}

/// Tell the group which folder this device syncs through and what it can give, when it changed.
pub(crate) fn announce_cloud(services: &Ctx) {
    let mine = DeviceCloud {
        folder: saved_folder(services).map(|f| kind_name(&f.kind).to_owned()),
        signins: giveable(services),
    };
    if let Ok(json) = serde_json::to_string(&mine)
        && let Err(e) = services.store.sync_set_my_cloud(&json)
    {
        tracing::warn!(error = %e, "could not tell the group about this device's folder");
    }
    announce_device(services);
}

/// Tell the group what kind of device this is and its remote's key, as the app said, when it
/// changed.
fn announce_device(services: &Ctx) {
    for (meta, kind) in [(KIND, kinds::DEVICE_KIND), (REMOTE_KEY, kinds::DEVICE_REMOTE_KEY)] {
        if let Some(value) =
            services.store.sync_meta_get(meta).ok().flatten().filter(|v| !v.is_empty())
            && let Err(e) = services.store.sync_set_mine(kind, &value)
        {
            tracing::warn!(error = %e, "could not tell the group about this device");
        }
    }
}

/// The account a folder is signed in to: the cloud drive's, or the Nextcloud or WebDAV login.
fn account_of(store: &kaeri_store::Store, spec: &SyncFolderSpec) -> Option<String> {
    match Service::of(&spec.kind) {
        Some(service) => cloud::account(store, service),
        None => spec.user.clone().filter(|u| !u.is_empty()),
    }
}

pub(crate) fn fail(services: &Ctx, tx: &Outbox, p: SyncProblem) {
    let _ = tx.send(Event::SyncProblem(p));
    say_status(services, tx);
}

/// The road to the folder, opened from what was kept when it is not up.
async fn road_of(services: &Ctx) -> Result<Arc<FolderRoad>, SyncProblem> {
    let generation = services.syncing.generation();
    if let Some(road) = services.syncing.road() {
        return Ok(road);
    }
    let no_group = || SyncProblem::NoGroup;
    let id = services.store.sync_device().ok().flatten().ok_or_else(no_group)?;
    let mut folder = saved_folder(services).ok_or_else(no_group)?;
    let ring = kept_ring(services).ok_or_else(no_group)?;
    // No `tx`: a pass in the background never asks anyone to sign in.
    let target = match target_for(services, None, &mut folder).await {
        Ok(target) => target,
        Err(Ended::Problem(p)) => return Err(p),
        Err(Ended::Cancelled) => return Err(no_group()),
    };
    let road = Arc::new(FolderRoad::open(
        target,
        "",
        services.store.clone(),
        &id,
        device_key(services),
        ring,
    ));
    // The folder changed or sync was left while it opened: what was kept named another folder.
    services.syncing.open_road(road, generation).ok_or_else(no_group)
}

/// One pass through the folder: what others wrote is read and applied, this device's own is
/// written. Said as the status before and after. At most one runs at a time.
pub async fn pass(services: &Ctx, tx: &Outbox) {
    loop {
        if replaced_here(services) {
            count_replacing(services).await;
            return say_status(services, tx);
        }
        if services.syncing.running.swap(true, Ordering::AcqRel) {
            return;
        }
        say_status(services, tx);
        let generation = services.syncing.generation();
        let asked = services.store.sync_meta_get(ROTATE).ok().flatten().as_deref() == Some("1");
        let outcome = match road_of(services).await {
            Ok(road) => {
                road.sync_rotating(asked).await.map(|report| (road, report)).map_err(|e| {
                    if matches!(e, SyncError::Removed) {
                        let _ = services.store.sync_meta_set(REMOVED, "1");
                    }
                    let kind = saved_folder(services).map(|f| f.kind);
                    (problem_in(kind.as_ref(), &e), error_text(&e))
                })
            }
            Err(p) => Err((p.clone(), describe(&p))),
        };
        services.syncing.running.store(false, Ordering::Release);
        if services.syncing.generation() != generation {
            // The person changed folder or left while this pass ran: its keyring, recovery key
            // and times belong to a folder no longer used. What it applied stays, and the
            // folder now chosen, if any, gets a pass of its own, which returned at once while
            // this one ran.
            if let Ok((_, report)) = outcome {
                carry_out(services, tx, report);
            }
            if saved_folder(services).is_some() {
                continue;
            }
            return say_status(services, tx);
        }
        settle_pass(services, tx, outcome, asked).await;
        return say_status(services, tx);
    }
}

type PassOutcome = Result<(Arc<FolderRoad>, FolderReport), (SyncProblem, String)>;

/// Keep what a pass on the road in use found, or say why it failed.
async fn settle_pass(services: &Ctx, tx: &Outbox, outcome: PassOutcome, asked: bool) {
    match outcome {
        Ok((road, report)) if report.paused => {
            keep_ring(services, &road.keyring());
            let _ = services.store.sync_meta_set(HELD, "1");
            let _ = services.store.sync_meta_set(ERROR, "");
        }
        Ok((road, report)) => {
            keep_ring(services, &road.keyring());
            take_recovery(services, tx, &report, asked);
            let _ = services.store.sync_meta_set(HELD, "");
            let _ = services.store.sync_meta_set(LAST, &kaeri_store::now().to_string());
            let _ = services.store.sync_meta_set(ERROR, "");
            let _ = services.store.sync_meta_set(PROBLEM, "");
            let copied = report.second_copy;
            announce_cloud(services);
            carry_out(services, tx, report);
            move_if_copied(services, copied);
        }
        Err((SyncProblem::GroupReplaced, _)) => {
            group_replaced(services, tx);
            count_replacing(services).await;
        }
        Err((p, text)) => {
            let _ = services.store.sync_meta_set(ERROR, &text);
            // A problem a person can fix is kept, and said once as it starts.
            if let SyncProblem::SignInNeeded { service } = &p {
                let was = services.store.sync_meta_get(PROBLEM).ok().flatten();
                let now = format!("{SIGN_IN}{}", kind_name(service));
                if was.as_deref() != Some(now.as_str()) {
                    let _ = services.store.sync_meta_set(PROBLEM, &now);
                    let _ = tx.send(Event::SyncProblem(p));
                }
            }
        }
    }
}

/// Keep the recovery key a pass made, or found opening the folder, when it is not the one held:
/// a rotation here or on another device replaced it. It is shown when this device rotated, as
/// the person asked or because the key had reached a removed device, since the key they saved
/// stops working; and when the key it replaces was made or shown here lately, as when two
/// removals ran at once and the other one's key is the group's.
fn take_recovery(services: &Ctx, tx: &Outbox, report: &FolderReport, asked: bool) {
    if asked && report.rotated.is_some() {
        let _ = services.store.sync_meta_set(ROTATE, "");
    }
    let Some(new) = report.recovery.clone().or_else(|| report.rotated.clone()) else { return };
    if recovery_key(services).as_ref() == Some(&new) {
        return;
    }
    let now = kaeri_store::now();
    let lately = services
        .store
        .sync_meta_get(RECOVERY_MADE)
        .ok()
        .flatten()
        .and_then(|v| v.parse::<i64>().ok())
        .is_some_and(|at| now - at < SHOWN_LATELY);
    let _ = services.sync.tokens.set(RECOVERY, &new.to_text());
    let show = report.rotated.is_some() || lately;
    if show {
        let _ = services.store.sync_meta_set(RECOVERY_MADE, &now.to_string());
    } else {
        // Made on another device: when is not known.
        let _ = services.store.sync_meta_remove(RECOVERY_MADE);
    }
    if show {
        let _ = tx.send(Event::SyncRecoveryKey(new.to_text()));
    }
}

fn carry_out(services: &Ctx, tx: &Outbox, report: FolderReport) {
    let trackers = tracking::commands::signed_in_tracker_ids(&services.sync);
    crate::sync::fill_tracker_gaps(&report.watches, &trackers, &services.store);
    if !report.effects.is_empty() {
        services
            .syncing
            .effects
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend(report.effects);
        let _ = tx.internal(Internal::SyncEffects);
    }
    if !report.works.is_empty() {
        let _ = tx.internal(Internal::ReadingSynced);
    }
    if report.ops_applied > 0 {
        let _ = tx.send(Event::ProgressQueued);
    }
}

/// Leave the group: this device keeps its data and stops writing ops.
pub fn leave(services: &Ctx, tx: &Outbox) {
    services.syncing.set_road(None);
    stop_inviting(services);
    if let Err(e) = services.store.sync_disable() {
        tracing::warn!(error = %e, "could not turn sync off");
    }
    for id in [KEYRING, RECOVERY, PASSWORD] {
        let _ = services.sync.tokens.clear(id);
    }
    // The cloud drives' sign-ins go with the group.
    cloud::forget_all(services);
    // `REMOVED` stays: a removed device that leaves still starts over when it joins again.
    for key in [FOLDER, NAME, LAST, ERROR, PROBLEM, HELD, ROTATE] {
        let _ = services.store.sync_meta_set(key, "");
    }
    let _ = services.store.sync_meta_remove(RECOVERY_MADE);
    let _ = services.store.sync_meta_clear(ROAD_META);
    crate::handoff::forget_all(&services.store);
    crate::store_join::forget_all(services);
    crate::setup_from::forget_all(services);
    say_status(services, tx);
}

/// Sign in to a cloud drive and keep the sign-in: "Sign in again" after a refused one, or another
/// account. When sync uses that drive, the road is opened afresh and a pass runs.
pub async fn sign_in_again(services: &Ctx, tx: &Outbox, kind: SyncFolderKind) {
    let Some(service) = Service::of(&kind) else {
        return fail(services, tx, SyncProblem::Other("that is not a cloud drive".into()));
    };
    let outcome = cloud::sign_in(services, tx, service).await;
    sign_in_done(services, tx, &kind, outcome).await;
    cloud::ended(services, tx, &kind);
}

/// What follows a sign-in on its own: a pass when sync uses the drive, the problem if it failed.
async fn sign_in_done(
    services: &Ctx,
    tx: &Outbox,
    kind: &SyncFolderKind,
    outcome: Result<(), Ended>,
) {
    match outcome {
        Ok(()) => {
            announce_cloud(services);
            let using = saved_folder(services).is_some_and(|f| &f.kind == kind);
            if using {
                services.syncing.set_road(None);
                if !replaced_here(services) {
                    let _ = services.store.sync_meta_set(PROBLEM, "");
                }
                pass(services, tx).await;
            } else {
                say_status(services, tx);
            }
        }
        Err(Ended::Cancelled) => say_status(services, tx),
        Err(Ended::Problem(p)) => fail(services, tx, p),
    }
}

/// Forget the sign-in to a cloud drive. When sync uses it, the road stops until the person signs
/// in again.
pub fn sign_out(services: &Ctx, tx: &Outbox, kind: &SyncFolderKind) {
    let Some(service) = Service::of(kind) else { return };
    cloud::forget(services, service);
    announce_cloud(services);
    if saved_folder(services).is_some_and(|f| &f.kind == kind) {
        services.syncing.set_road(None);
        let _ = services.store.sync_meta_set(PROBLEM, &format!("{SIGN_IN}{}", kind_name(kind)));
        let _ =
            tx.send(Event::SyncProblem(SyncProblem::SignInNeeded { service: kind.clone() }));
    }
    say_status(services, tx);
}

/// Remove another device. The removal goes in the log, and the pass that follows rotates: a new
/// group key and a new recovery key, so the removed device reads nothing written from then on,
/// even with the recovery key it knew. The new recovery key is shown when the pass makes it, at
/// once or, with the folder out of reach, on the first pass that reaches it. No old recovery key
/// is needed, so any device in the group can remove one.
pub async fn remove_device(services: &Ctx, tx: &Outbox, device: &str) {
    let Ok(Some(me)) = services.store.sync_device() else {
        return fail(services, tx, SyncProblem::NoGroup);
    };
    if device == me {
        return fail(
            services,
            tx,
            SyncProblem::Other("this device stops with LeaveSync".into()),
        );
    }
    if !in_group(services, device) {
        return fail(
            services,
            tx,
            SyncProblem::Other("that device is not in the group".into()),
        );
    }
    if let Err(e) = services.store.sync_device_remove(device) {
        return fail(services, tx, SyncProblem::Other(e.to_string()));
    }
    // Nearby too: no session with it from here.
    let _ = lan::forget(&services.store, device);
    if saved_folder(services).is_some() {
        let _ = services.store.sync_meta_set(ROTATE, "1");
    }
    pass(services, tx).await;
}

fn recovery_key(services: &Ctx) -> Option<RecoveryKey> {
    services.sync.tokens.get(RECOVERY).ok().and_then(|t| RecoveryKey::parse(&t).ok())
}

/// Make a new recovery key, rotating the group key with it: the old one stops working at once,
/// and the other devices learn the new one on their next pass. The pass that makes it shows it.
pub async fn new_recovery_key(services: &Ctx, tx: &Outbox) {
    if let Err(p) = road_of(services).await {
        return fail(services, tx, p);
    }
    let _ = services.store.sync_meta_set(ROTATE, "1");
    pass(services, tx).await;
}

/// Say the recovery key again, for the sheet behind the device's lock.
pub fn reveal_recovery_key(services: &Ctx, tx: &Outbox) {
    if let Some(key) = recovery_key(services) {
        let _ = tx.send(Event::SyncRecoveryKey(key.to_text()));
    }
}

/// Run passes while the engine runs, when sync is set up.
pub fn keep_syncing(services: &Services, tx: &Outbox) {
    if services.fixture_route {
        return;
    }
    if services.store.sync_device().ok().flatten().is_none() {
        return;
    }
    let (services, tx) = (Ctx::of(services), tx.clone());
    tokio::spawn(async move {
        loop {
            pass(&services, &tx).await;
            tokio::time::sleep(EVERY).await;
        }
    });
}

/// How sync stands in a fixture build's scene. No folder is behind any of them, so a build with
/// fixtures never runs a pass by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixtureSync {
    /// Set up on a folder, with a second device that was heard from a moment ago and one note
    /// about a watch that was kept.
    Folder,
    /// Paired nearby with the Living room TV, with no cloud folder yet.
    Nearby,
    /// Syncing through Google Drive, signed in as kim@mail.example, with Kim's MacBook Air and
    /// a recovery key made three days ago.
    Cloud,
    /// This device is the Living room TV, paired with Kim's iPhone, which syncs through Dropbox
    /// and holds the sign-in the TV can use. The TV has no folder yet.
    TvPhoneSignIn,
    /// Sync is off, signed in to Google Drive as kim@mail.example, and the fixtures' Drive
    /// folder holds another group of two devices: choosing Google Drive asks for its recovery
    /// key, and starting over clears the folder and shows a new key, each step held a moment.
    OtherGroup,
    /// [`Self::OtherGroup`], where starting over finds Google Drive out of reach.
    OtherGroupOffline,
    /// [`Self::OtherGroup`], where Google Drive refuses to delete the old sync data.
    OtherGroupRefused,
    /// [`Self::Cloud`] after another device started sync over in Google Drive: the cloud row
    /// says so, with no recovery key, and the fixtures' Drive folder holds the new group.
    StartedOver,
    /// [`Self::TvPhoneSignIn`]'s TV syncing through Google Drive after another device started
    /// sync over there.
    TvStartedOver,
}

/// The fixtures' Drive folder, as [`FixtureSync::OtherGroup`] and the like leave it: `other`,
/// `offline` or `refused`.
const FIXTURE_FOLDER: &str = "engine.fixture_folder";

/// The fixtures' Drive folder holds another group of two, when the scene asks for one and it
/// holds none yet.
#[cfg(feature = "testing")]
pub(crate) async fn fixture_other_group(
    store: &kaeri_store::Store,
    target: &Arc<dyn FolderTarget>,
) {
    if store.sync_meta_get(FIXTURE_FOLDER).ok().flatten().unwrap_or_default().is_empty()
        || FolderRoad::group_exists(&**target, "").await.unwrap_or(true)
    {
        return;
    }
    let Ok(theirs) = kaeri_store::Store::open_in_memory() else { return };
    let device = |seed: u8| DeviceKey::from_identity(&[seed; 32]);
    let made =
        FolderRoad::create(target.clone(), "", theirs.clone(), "f1x7c0de0000000a", device(1))
            .await;
    if let Ok((_, recovery)) = made {
        let _ = FolderRoad::join(
            target.clone(),
            "",
            theirs,
            "f1x7c0de0000000b",
            device(2),
            &recovery,
        )
        .await;
    }
}

/// How the fixtures hold or fail a start-over, so each of its states can be seen.
#[cfg(feature = "testing")]
async fn fixture_clear(services: &Ctx) -> Result<(), SyncProblem> {
    if !services.fixture {
        return Ok(());
    }
    let how = services.store.sync_meta_get(FIXTURE_FOLDER).ok().flatten().unwrap_or_default();
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    match how.as_str() {
        "offline" => Err(SyncProblem::Unreachable),
        "refused" => Err(SyncProblem::ClearRefused),
        _ => Ok(()),
    }
}

#[cfg(not(feature = "testing"))]
async fn fixture_clear(_: &Ctx) -> Result<(), SyncProblem> {
    Ok(())
}

/// Sync as a fixture build shows it on a folder: see [`FixtureSync::Folder`].
pub fn seed_fixture(store: &kaeri_store::Store, now: i64) {
    let _ = seed_fixture_as(store, now, FixtureSync::Folder);
}

/// Seed `kind` into `store`. What comes back is the tokens the scene holds, `(id, value)`, for
/// the token store the fixture engine reads.
pub fn seed_fixture_as(
    store: &kaeri_store::Store,
    now: i64,
    kind: FixtureSync,
) -> Vec<(&'static str, String)> {
    let saved = |kind: &str, address: Option<&str>| {
        if let Ok(json) = serde_json::to_string(&Saved {
            kind: kind.into(),
            address: address.map(str::to_owned),
            user: None,
        }) {
            let _ = store.sync_meta_set(FOLDER, &json);
        }
    };
    // Another device's register, as its own ops would have brought it.
    let cloud_of = |device: &str, folder: Option<&str>, signins: &[&str]| {
        let json = serde_json::to_string(&DeviceCloud {
            folder: folder.map(str::to_owned),
            signins: signins.iter().map(|s| (*s).to_owned()).collect(),
        })
        .unwrap_or_default();
        let _ = store.sync_register(
            kaeri_store::sync::kinds::DEVICE_CLOUD,
            device,
            Some(&json),
            None,
        );
    };
    let trackers_of = |device: &str, trackers: &[&str]| {
        let _ = store.sync_fixture_trackers(device, trackers);
    };
    let me = "fixture-me";
    let other_group = matches!(
        kind,
        FixtureSync::OtherGroup
            | FixtureSync::OtherGroupOffline
            | FixtureSync::OtherGroupRefused
    );
    if !other_group {
        let _ = store.sync_enable(me);
    }
    let mut tokens = Vec::new();
    match kind {
        FixtureSync::Folder => {
            let _ = store.sync_device_add(me, "Kim's iPhone", "00");
            let _ = store.sync_device_add("fixture-tv", "Living room TV", "00");
            let _ = store.sync_touch_peer("fixture-tv", now - 120);
            let _ = store.sync_meta_set(NAME, "Kim's iPhone");
            let _ = store.sync_meta_set(LAST, &(now - 120).to_string());
            saved("dir", Some("Shared/Kaeri"));
            let _ = store.sync_fixture_note(1_000_001, "3", me, "fixture-tv", now - 3_600);
        }
        FixtureSync::Nearby => {
            let _ = store.sync_device_add(me, "Kim's iPhone", "00");
            let _ = store.sync_device_add("fixture-tv", "Living room TV", "00");
            let _ = store.sync_touch_peer("fixture-tv", now - 300);
            trackers_of("fixture-tv", &["anilist"]);
            let _ = store.sync_meta_set(NAME, "Kim's iPhone");
        }
        FixtureSync::Cloud => {
            let _ = store.sync_device_add(me, "Kim's iPhone", "00");
            let _ = store.sync_device_add("fixture-mac", "Kim's MacBook Air", "00");
            let _ = store.sync_touch_peer("fixture-mac", now - 600);
            cloud_of("fixture-mac", Some("google"), &[]);
            let _ = store.sync_meta_set(NAME, "Kim's iPhone");
            let _ = store.sync_meta_set(LAST, &(now - 60).to_string());
            saved("google", None);
            cloud_of(me, Some("google"), &[]);
            cloud::keep_account(store, Service::Google, Some("kim@mail.example"));
            let _ = store.sync_meta_set(RECOVERY_MADE, &(now - 3 * 86_400).to_string());
            tokens.push((Service::Google.token_id(), "fixture-google-refresh".to_owned()));
            tokens.push((RECOVERY, RecoveryKey::generate().to_text()));
            tokens.push((KEYRING, hex::encode(Keyring::generate().to_bytes())));
        }
        FixtureSync::TvPhoneSignIn => {
            let _ = store.sync_device_add(me, "Living room TV", "00");
            let _ = store.sync_device_add("fixture-phone", "Kim's iPhone", "00");
            let _ = store.sync_touch_peer("fixture-phone", now - 120);
            cloud_of("fixture-phone", Some("dropbox"), &["dropbox"]);
            trackers_of("fixture-phone", &["anilist"]);
            let _ = store.sync_meta_set(NAME, "Living room TV");
        }
        FixtureSync::OtherGroup
        | FixtureSync::OtherGroupOffline
        | FixtureSync::OtherGroupRefused => {
            let how = match kind {
                FixtureSync::OtherGroupOffline => "offline",
                FixtureSync::OtherGroupRefused => "refused",
                _ => "other",
            };
            let _ = store.sync_meta_set(FIXTURE_FOLDER, how);
            let _ = store.sync_meta_set(NAME, "Kim's iPhone");
            cloud::keep_account(store, Service::Google, Some("kim@mail.example"));
            tokens.push((Service::Google.token_id(), "fixture-google-refresh".to_owned()));
        }
        FixtureSync::StartedOver | FixtureSync::TvStartedOver => {
            let (name, other, other_name) = if kind == FixtureSync::TvStartedOver {
                ("Living room TV", "fixture-phone", "Kim's iPhone")
            } else {
                ("Kim's iPhone", "fixture-mac", "Kim's MacBook Air")
            };
            let _ = store.sync_device_add(me, name, "00");
            let _ = store.sync_device_add(other, other_name, "00");
            let _ = store.sync_touch_peer(other, now - 86_400);
            cloud_of(other, Some("google"), &[]);
            cloud_of(me, Some("google"), &[]);
            let _ = store.sync_meta_set(NAME, name);
            let _ = store.sync_meta_set(LAST, &(now - 86_400).to_string());
            saved("google", None);
            cloud::keep_account(store, Service::Google, Some("kim@mail.example"));
            let _ = store.sync_meta_set(PROBLEM, REPLACED);
            let _ = store.sync_meta_set(REPLACED_DEVICES, "2");
            let _ = store.sync_meta_set(
                ERROR,
                &kaeri_i18n::t::cloud_err_started_over(&label_of(&SyncFolderSpec {
                    kind: SyncFolderKind::GoogleDrive,
                    address: None,
                    user: None,
                    password: None,
                })),
            );
            let _ = store.sync_meta_set(FIXTURE_FOLDER, "other");
            tokens.push((Service::Google.token_id(), "fixture-google-refresh".to_owned()));
        }
    }
    tokens
}

const LAN_KEY: &str = "sync-lan-key";

fn lan_me(services: &Ctx) -> Option<Me> {
    let device = services.store.sync_device().ok().flatten()?;
    let identity = match services
        .sync
        .tokens
        .get(LAN_KEY)
        .ok()
        .and_then(|h| hex::decode(h).ok())
        .and_then(|b| Identity::from_pkcs8(&b).ok())
    {
        Some(identity) => identity,
        None => {
            let identity = Identity::generate().ok()?;
            let _ = services.sync.tokens.set(LAN_KEY, &hex::encode(identity.to_pkcs8()));
            identity
        }
    };
    Some(Me {
        identity,
        device,
        name: device_name(services),
        key: device_key(services),
        handoff: Some(Arc::new(crate::handoff::EngineHandoff::of(services))),
    })
}

/// Turn sync on for a device that pairs before it has any folder: a group of its own, which the
/// other device's history then joins.
fn enable_for_pairing(services: &Ctx, device_name: &str) -> Result<(), SyncProblem> {
    if removed_here(services) {
        start_over(services)?;
    }
    if services.store.sync_device().ok().flatten().is_some() {
        return Ok(());
    }
    let id = device_id(services);
    services.store.sync_enable(&id).map_err(|e| SyncProblem::Other(e.to_string()))?;
    announce_self(services, &id, device_name, &device_key(services));
    let _ = services.store.sync_meta_set(NAME, device_name);
    tracking::commands::announce_signed_in(&services.store, &services.sync);
    announce_cloud(services);
    Ok(())
}

/// Another copy of this device writes under its id (a backup restored, the install copied): this
/// copy carries on in the same group under a new id, with the key it has, and nothing for the
/// person to do. Its ops the other copy numbered the same are written again under the new id.
fn move_if_copied(services: &Ctx, seen: bool) {
    if !seen && !services.store.sync_second_copy_seen().unwrap_or(false) {
        return;
    }
    let id = keys::new_device_id();
    let key = device_key(services);
    if let Err(e) = services.store.sync_take_new_id(&id, &key.public_hex()) {
        tracing::warn!(error = %e, "could not move this device to a new sync id");
        return;
    }
    tracing::info!(
        "another copy of this device writes under its sync id; carrying on as a new one"
    );
    // The folder road writes under the old id: the next pass opens one under the new.
    services.syncing.set_road(None);
    tracking::commands::announce_signed_in(&services.store, &services.sync);
    announce_cloud(services);
}

/// What a session with another device brought, carried out as a pass through the folder's is.
async fn carry_out_peer(services: &Ctx, tx: &Outbox, report: &PeerReport) {
    if let Some(received) = &report.handoff {
        crate::handoff::take(services, tx, received).await;
    }
    carry_out(
        services,
        tx,
        FolderReport {
            ops_applied: report.applied.ops,
            effects: report.applied.effects.clone(),
            watches: report.applied.watches.clone(),
            works: report.applied.works.clone(),
            read_notes: report.applied.read_notes.clone(),
            ..FolderReport::default()
        },
    );
    move_if_copied(services, report.applied.second_copy);
}

/// Listen for other devices and show a code for one to pair with.
pub async fn invite(services: &Ctx, tx: &Outbox, device_name: String) {
    if let Err(p) = enable_for_pairing(services, &device_name) {
        return fail(services, tx, p);
    }
    let Some(me) = lan_me(services) else {
        return fail(services, tx, SyncProblem::Other("no key for this device".into()));
    };
    let held = services
        .syncing
        .listener
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let advert_of = me.clone();
    let listener = match held {
        Some(listener) => listener,
        None => {
            // The usual port when it is free, so an address typed by hand needs none; any other.
            // A fixture engine on Windows listens on loopback alone: its tests and the testing
            // app pair on 127.0.0.1, and a listener on every interface makes Windows Firewall
            // ask about each new test binary.
            let host = if services.fixture && cfg!(windows) { [127, 0, 0, 1] } else { [0; 4] };
            let any = |port: u16| std::net::SocketAddr::from((host, port));
            let bound = match Listener::bind(
                me.clone(),
                services.store.clone(),
                any(lan::DEFAULT_PORT),
            )
            .await
            {
                Ok(listener) => Ok(listener),
                Err(_) => Listener::bind(me, services.store.clone(), any(0)).await,
            };
            let mut listener = match bound {
                Ok(listener) => listener,
                Err(e) => return fail(services, tx, problem(&e)),
            };
            let mut sessions = listener.take_sessions();
            let listener = Arc::new(listener);
            *services
                .syncing
                .listener
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(listener.clone());
            // Sessions end here, whoever opened them: carried out, and the status said again.
            // The watcher keeps the listener without a lock on it, so a code asked for while it
            // waits is shown at once.
            let (kept, tx, ctx) = (listener.clone(), tx.clone(), services.clone());
            tokio::spawn(async move {
                let _kept = kept;
                while let Some(session) = sessions.recv().await {
                    if let Ok(report) = session {
                        carry_out_peer(&ctx, &tx, &report).await;
                    }
                    say_status(&ctx, &tx);
                }
            });
            listener
        }
    };
    let (code, port) = (listener.show_code(), listener.port());
    // Said on the network for a device given only the code: see `pair_with_code`.
    let advertiser = locked(&services.syncing.advertiser).clone();
    if let Some(advertiser) = advertiser {
        let advert = advert_of.advert(port);
        let before = locked(&services.syncing.advertised).replace(advert.instance.clone());
        if let Some(before) = before.filter(|b| *b != advert.instance) {
            advertiser.withdraw(&before);
        }
        advertiser.advertise(&advert);
    }
    let _ = tx.send(Event::SyncInvite { code, port, seconds: lan::CODE_LIFETIME });
    say_status(services, tx);
}

/// Stop listening: the code is gone and nobody can pair.
pub fn stop_inviting(services: &Ctx) {
    *services.syncing.listener.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    let instance = locked(&services.syncing.advertised).take();
    let advertiser = locked(&services.syncing.advertiser).clone();
    if let (Some(instance), Some(advertiser)) = (instance, advertiser) {
        advertiser.withdraw(&instance);
    }
}

/// An address as given: `host:port`, or an IP address alone on the usual port.
fn address_of(text: &str) -> Result<std::net::SocketAddr, SyncProblem> {
    let text = text.trim();
    text.parse()
        .or_else(|_| {
            text.trim_start_matches('[')
                .trim_end_matches(']')
                .parse::<std::net::IpAddr>()
                .map(|ip| std::net::SocketAddr::new(ip, lan::DEFAULT_PORT))
        })
        .map_err(|_| SyncProblem::Other(format!("not an address: {text}")))
}

/// Say why pairing did not work: for the sheet, then in words.
fn pair_failed(
    services: &Ctx,
    tx: &Outbox,
    problem: SyncPairProblem,
    device: Option<String>,
    words: SyncProblem,
) {
    let _ = tx.send(Event::SyncPairFailed { problem, device });
    fail(services, tx, words);
}

/// The other device says the group removed this one: it starts over under a new id, and the
/// caller tries once more as that new device.
fn removed_by_peer(services: &Ctx, device_name: &str) -> Result<(), SyncProblem> {
    let _ = services.store.sync_meta_set(REMOVED, "1");
    enable_for_pairing(services, device_name)
}

/// Pair with the device showing `code` at `address`, then swap histories.
pub async fn pair(services: &Ctx, tx: &Outbox, device_name: String, address: &str, code: &str) {
    if let Err(p) = enable_for_pairing(services, &device_name) {
        return fail(services, tx, p);
    }
    let mut again = true;
    let dialed = loop {
        let (Some(me), Ok(addr)) = (lan_me(services), address_of(address)) else {
            return fail(
                services,
                tx,
                SyncProblem::Other("could not reach that device".into()),
            );
        };
        match lan::dial(&me, &services.store, addr, Some(code), None).await {
            Err(SyncError::Removed) if again => {
                again = false;
                if let Err(p) = removed_by_peer(services, &device_name) {
                    return fail(services, tx, p);
                }
            }
            other => break other,
        }
    };
    match dialed {
        Ok(report) => {
            carry_out_peer(services, tx, &report).await;
            say_status(services, tx);
        }
        Err(SyncError::WrongCode) => {
            let words = problem(&SyncError::WrongCode);
            pair_failed(services, tx, SyncPairProblem::WrongCode, None, words);
        }
        Err(e @ (SyncError::NoCode | SyncError::Network(_))) => {
            pair_failed(services, tx, SyncPairProblem::NotFound, None, problem(&e));
        }
        Err(e) => fail(services, tx, problem(&e)),
    }
}

/// Pair with whichever device on this network is showing `code`: the app's browse finds the
/// devices listening for pairing, and each is tried with the code until one takes it. A device
/// showing another code counts the try against its own.
pub async fn pair_with_code(services: &Ctx, tx: &Outbox, device_name: String, code: &str) {
    if let Err(p) = enable_for_pairing(services, &device_name) {
        return fail(services, tx, p);
    }
    let mut wrong: Vec<String> = Vec::new();
    let mut again = true;
    'over: loop {
        let Some(me) = lan_me(services) else {
            return fail(services, tx, SyncProblem::Other("no key for this device".into()));
        };
        for peer in showing_codes(services, &me).await {
            for addr in &peer.addresses {
                match lan::dial(&me, &services.store, *addr, Some(code), None).await {
                    Ok(report) => {
                        carry_out_peer(services, tx, &report).await;
                        return say_status(services, tx);
                    }
                    Err(SyncError::WrongCode) => {
                        wrong.push(peer.instance.clone());
                        break;
                    }
                    Err(SyncError::NoCode) => break,
                    Err(SyncError::Removed) if again => {
                        again = false;
                        if let Err(p) = removed_by_peer(services, &device_name) {
                            return fail(services, tx, p);
                        }
                        continue 'over;
                    }
                    // Another of its addresses may answer.
                    Err(_) => {}
                }
            }
        }
        break;
    }
    if wrong.is_empty() {
        let words = SyncProblem::Unreachable;
        return pair_failed(services, tx, SyncPairProblem::NotFound, None, words);
    }
    let device = (wrong.len() == 1).then(|| wrong.remove(0));
    let words = problem(&SyncError::WrongCode);
    pair_failed(services, tx, SyncPairProblem::WrongCode, device, words);
}

/// The devices the app's browse finds listening for pairing, other than this one: the first
/// within [`FIND_WAIT`], and any more within [`FIND_MORE`] of it.
async fn showing_codes(services: &Ctx, me: &Me) -> Vec<lan::Found> {
    let Some(browser) = locked(&services.syncing.browser).clone() else { return Vec::new() };
    let (sink, mut seen) = lan::DiscoverySink::channel();
    browser.start(sink);
    let mine = me.identity.fingerprint().short();
    let mut found: Vec<lan::Found> = Vec::new();
    let mut until = tokio::time::Instant::now() + FIND_WAIT;
    loop {
        match tokio::time::timeout_at(until, seen.recv()).await {
            Ok(Some(lan::Discovery::Found(peer))) => {
                let usable = peer.id.as_deref() != Some(mine.as_str())
                    && !peer.addresses.is_empty()
                    && peer.protocol.is_none_or(|v| v == lan::VERSION);
                found.retain(|p| p.instance != peer.instance);
                if usable {
                    if found.is_empty() {
                        until = until.min(tokio::time::Instant::now() + FIND_MORE);
                    }
                    found.push(peer);
                }
            }
            Ok(Some(lan::Discovery::Lost { instance })) => {
                found.retain(|p| p.instance != instance);
            }
            Ok(None) | Err(_) => break,
        }
    }
    browser.stop();
    found
}

/// Rename this device in the group, or, with sync off, keep the name for the next pairing.
pub fn rename(services: &Ctx, tx: &Outbox, name: &str) {
    let name: String = name.trim().chars().take(64).collect();
    if !name.is_empty() {
        let _ = services.store.sync_meta_set(NAME, &name);
        if let Err(e) = services.store.sync_rename_me(&name) {
            tracing::warn!(error = %e, "could not rename this device in the sync log");
        }
    }
    say_status(services, tx);
}

/// The key of the Remote switch between two devices: both ids, sorted.
pub(crate) fn pair_key(a: &str, b: &str) -> String {
    if a <= b { format!("{a}:{b}") } else { format!("{b}:{a}") }
}

/// A device's remote role and key, as it told the group: `(tv, hex)` or `(phone, hex)`.
fn remote_role(store: &kaeri_store::Store, device: &str) -> Option<(String, String)> {
    let value = store.sync_reg_value(kinds::DEVICE_REMOTE_KEY, device).ok().flatten()?;
    let (role, key) = value.split_once(':')?;
    Some((role.to_owned(), key.to_owned()))
}

/// `device`'s remote key, when it and this device are a TV and a phone: what the Remote switch
/// on its page is about.
fn remote_key_for(
    store: &kaeri_store::Store,
    me: &str,
    mine: Option<&(String, String)>,
    device: &str,
) -> Option<String> {
    if device == me {
        return None;
    }
    let (my_role, _) = mine?;
    let (role, key) = remote_role(store, device)?;
    (role != *my_role).then_some(key)
}

/// After a switch changed a register: through the folder at once when there is one, which
/// carries it and moves the markers; said as the status either way.
async fn publish(services: &Ctx, tx: &Outbox) {
    if saved_folder(services).is_some() {
        pass(services, tx).await;
    } else {
        say_status(services, tx);
    }
}

/// Whether `device` is the id of a device the group lists: what the switches take. Anything
/// else, a device's name among them, would set a switch no device reads.
fn in_group(services: &Ctx, device: &str) -> bool {
    services
        .store
        .sync_peers()
        .unwrap_or_default()
        .iter()
        .any(|(id, _, _, removed)| id == device && !removed)
}

/// Turn another device's Sync switch on or off, for the whole group. `device` is its id.
pub async fn set_device_sync(services: &Ctx, tx: &Outbox, device: &str, on: bool) {
    let Ok(Some(me)) = services.store.sync_device() else {
        return fail(services, tx, SyncProblem::NoGroup);
    };
    if device == me {
        return fail(
            services,
            tx,
            SyncProblem::Other("this device stops with LeaveSync".into()),
        );
    }
    if !in_group(services, device) {
        return fail(
            services,
            tx,
            SyncProblem::Other("that device is not in the group".into()),
        );
    }
    if services.store.sync_device_paused(device) != on {
        return say_status(services, tx);
    }
    let value = (!on).then_some("off");
    if let Err(e) = services.store.sync_register(kinds::DEVICE_SYNC, device, value, None) {
        return fail(services, tx, SyncProblem::Other(e.to_string()));
    }
    publish(services, tx).await;
}

/// Turn the Remote switch between this device and `device`, by its id, on or off.
pub async fn set_device_remote(services: &Ctx, tx: &Outbox, device: &str, on: bool) {
    let Ok(Some(me)) = services.store.sync_device() else {
        return fail(services, tx, SyncProblem::NoGroup);
    };
    if device == me || !in_group(services, device) {
        return fail(
            services,
            tx,
            SyncProblem::Other("that device is not in the group".into()),
        );
    }
    let key = pair_key(&me, device);
    let off = services.store.sync_reg_value(kinds::DEVICE_REMOTE, &key).ok().flatten();
    if (off.as_deref() == Some("off")) != on {
        return say_status(services, tx);
    }
    let value = (!on).then_some("off");
    if let Err(e) = services.store.sync_register(kinds::DEVICE_REMOTE, &key, value, None) {
        return fail(services, tx, SyncProblem::Other(e.to_string()));
    }
    publish(services, tx).await;
}

/// Which side of the remote this device is: a TV's server, or a device that drives TVs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteRole {
    Tv,
    Phone,
}

/// What sync hears about this device from the app beside the commands. Cheap to clone; one per
/// engine, from [`crate::engine::Engine::this_device`].
#[derive(Clone)]
pub struct ThisDevice {
    ctx: Ctx,
    /// A command for the engine, as the app would send it: for a change that is the app's.
    send: Arc<dyn Fn(kaeri_model::command::Command) + Send + Sync>,
}

impl ThisDevice {
    pub(crate) fn of(
        services: &Services,
        send: impl Fn(kaeri_model::command::Command) + Send + Sync + 'static,
    ) -> Self {
        Self { ctx: Ctx::of(services), send: Arc::new(send) }
    }

    /// What kind of device this is, for the others' lists. Said to the group now if sync is on,
    /// else once it is.
    pub fn set_kind(&self, kind: SyncDeviceKind) {
        let _ = self.ctx.store.sync_meta_set(KIND, kind.word());
        announce_device(&self.ctx);
    }

    /// The fingerprint (hex) of this device's remote key: a TV's server, as it starts, or the
    /// key a phone drives TVs with. The others match it against their remote pairings.
    pub fn set_remote_key(&self, role: RemoteRole, fingerprint: &str) {
        let role = match role {
            RemoteRole::Tv => "tv",
            RemoteRole::Phone => "phone",
        };
        let value = format!("{role}:{}", fingerprint.to_ascii_lowercase());
        let _ = self.ctx.store.sync_meta_set(REMOTE_KEY, &value);
        announce_device(&self.ctx);
    }

    /// The platform's DNS-SD, under [`lan::SERVICE_TYPE`]: the advertiser registers a device
    /// while it shows a pairing code, and the browser finds one for `PairWithCode`.
    pub fn set_network(
        &self,
        advertiser: Arc<dyn lan::Advertiser>,
        browser: Arc<dyn lan::Browser>,
    ) {
        *locked(&self.ctx.syncing.advertiser) = Some(advertiser);
        *locked(&self.ctx.syncing.browser) = Some(browser);
    }

    /// The group device that drives TVs with `phone` (a fingerprint, hex), if any.
    fn phone_device(&self, phone: &str) -> Option<(String, String)> {
        let me = self.ctx.store.sync_device().ok().flatten()?;
        let want = format!("phone:{}", phone.to_ascii_lowercase());
        let (device, _) = self
            .ctx
            .store
            .sync_regs(kinds::DEVICE_REMOTE_KEY)
            .ok()?
            .into_iter()
            .find(|(_, value)| *value == want)?;
        Some((me, device))
    }

    /// Whether this TV takes commands from the paired phone `phone` (a fingerprint, hex): no
    /// when it is in the group and the pair's Remote switch is off. A phone outside the group
    /// is the remote's pairing alone to decide.
    pub fn phone_allowed(&self, phone: &str) -> bool {
        let Some((me, device)) = self.phone_device(phone) else { return true };
        self.ctx
            .store
            .sync_reg_value(kinds::DEVICE_REMOTE, &pair_key(&me, &device))
            .ok()
            .flatten()
            .as_deref()
            != Some("off")
    }

    /// `phone` paired again on this TV, with a code: whoever typed it wants the remote on.
    pub fn phone_paired_again(&self, phone: &str) {
        if self.phone_allowed(phone) {
            return;
        }
        if let Some((_, device)) = self.phone_device(phone) {
            (self.send)(kaeri_model::command::Command::SyncGroup(
                kaeri_model::group::SyncCommand::SetDeviceRemote { device, on: true },
            ));
        }
    }
}

/// Swap histories with a device already paired. Whether the session took place.
pub async fn sync_with(services: &Ctx, tx: &Outbox, device: &str, address: &str) -> bool {
    let (Some(me), Ok(addr)) = (lan_me(services), address_of(address)) else {
        fail(services, tx, SyncProblem::Other("could not reach that device".into()));
        return false;
    };
    let pinned = lan::fingerprint_of(&services.store, device);
    if pinned.is_none() {
        fail(services, tx, SyncProblem::Other("that device is not paired".into()));
        return false;
    }
    match lan::dial(&me, &services.store, addr, None, pinned).await {
        Ok(report) => {
            carry_out_peer(services, tx, &report).await;
            say_status(services, tx);
            true
        }
        Err(e) => {
            if matches!(e, SyncError::Removed) {
                let _ = services.store.sync_meta_set(REMOVED, "1");
                let _ = services.store.sync_meta_set(ERROR, &error_text(&e));
            }
            fail(services, tx, problem(&e));
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_without_a_port_is_on_the_usual_one() {
        let at = |text: &str| address_of(text).ok().map(|a| a.to_string());
        assert_eq!(at("192.0.2.4:5000").as_deref(), Some("192.0.2.4:5000"));
        assert_eq!(at(" 192.0.2.4 ").as_deref(), Some("192.0.2.4:47812"));
        assert_eq!(at("2001:db8::4").as_deref(), Some("[2001:db8::4]:47812"));
        assert_eq!(at("[2001:db8::4]").as_deref(), Some("[2001:db8::4]:47812"));
        assert_eq!(at("[2001:db8::4]:9").as_deref(), Some("[2001:db8::4]:9"));
        assert_eq!(at("living-room.example"), None);
    }

    #[test]
    fn the_remote_switch_between_two_devices_has_one_key_either_way() {
        assert_eq!(pair_key("b2", "a1"), "a1:b2");
        assert_eq!(pair_key("a1", "b2"), pair_key("b2", "a1"));
    }
}
