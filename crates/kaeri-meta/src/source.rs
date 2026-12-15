//! The metadata failover: AniList, then Tenrai, then what was cached.
//!
//! Freshness first, always. This application exists for what is airing *now*, so a
//! fallback that quietly served stale data while a fresh source could answer would be
//! worse than the outage it papers over. The ladder only descends on failure: AniList
//! is the canonical source, Tenrai is a different well of the same fresh water — keyed
//! by `mal_id` and translated home through the mapping table — and the cache is the
//! last resort that exists so an AniList outage can never stop an episode you have
//! watched thirty times from playing.
//!
//! Two calls never descend, deliberately. The airing calendar needs exact timestamps
//! and Tenrai publishes only broadcast weekdays — a wrong countdown is worse than a
//! missing one. And `last_aired` has no equivalent anywhere else; absent beats guessed.
//!
//! Every successful fetch, from either fresh source, rewrites the cache. The cache is
//! therefore exactly as stale as the last outage was long — nothing ages in it while
//! the network works. Except the broadcast schedule, which only AniList has: a Tenrai answer
//! carries the one AniList last gave, so what has aired is still known while AniList is down.
//!
//! A fresh source that keeps failing is left alone for a while. Each rung waits out its
//! own timeout before the next is tried, so with the network hanging every screen spent
//! a timeout on AniList and another on Tenrai before reaching the cache — forty seconds a
//! view. After a few failures in a row a [`Breaker`] skips the source for a cooldown, then
//! lets one request through to see whether it is back.
//!
//! One title asked for again within minutes is not asked of AniList again. Opening a title
//! asks for it three times over — its page, its episodes, then the play — and each was a
//! request against thirty a minute for an answer a moment old. See [`Recent`].

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use kaeri_core::ids::AnilistId;
use kaeri_store::Store;

use crate::{
    anilist::{
        AiringEntry, AiringPage, AniList, AniListError, BrowseFilter, Facets, LastAired, Media,
        Page, Season, StreamingEpisode,
    },
    franchise,
    tenrai::{Tenrai, TenraiError},
};

pub mod books;

#[derive(Debug, Clone, thiserror::Error)]
pub enum MetaError {
    #[error("{0}")]
    Anilist(#[from] AniListError),
    /// AniList failed, and so did every rung below it. The primary error leads, because
    /// it is the one whose outage this ladder exists to survive.
    #[error("anilist: {anilist}; fallback: {fallback}")]
    Exhausted { anilist: AniListError, fallback: String },
}

type Result<T> = std::result::Result<T, MetaError>;

/// A page of a search, and what of its filter the source that answered could not apply.
#[derive(Debug, Clone)]
pub struct Found {
    pub page: Page<Media>,
    /// In words for a caption ("tags", "episode length"); empty when AniList answered.
    pub unapplied: Vec<&'static str>,
}

/// Which rung answered most recently. Only transitions are worth a toast.
const FRESH: u8 = 0;
const TENRAI: u8 = 1;
const CACHE: u8 = 2;

/// What [`CACHE`] says, when the ladder steps down to it.
const CACHED_NOTICE: &str = "no metadata source answered — showing what was last cached";

/// One rung's condition, for the Providers screen.
#[derive(Debug, Clone)]
pub struct SourceHealth {
    pub source: &'static str,
    /// One word the screen can print: `live`, `serving`, `standby`, `failing`, …
    pub state: &'static str,
    pub healthy: bool,
    /// Whether this rung answered the most recent request.
    pub active: bool,
    /// The last error, or the cache's size — whatever explains the state.
    pub detail: Option<String>,
    /// While the source is being skipped, when the next request goes through as a probe.
    ///
    /// A deadline rather than a countdown: the screen is redrawn on change, not every second,
    /// so "next try in 39s" formatted here read 39s for as long as the screen sat idle.
    pub retry_at: Option<SystemTime>,
}

/// The last error each fresh source produced, cleared on its next success.
#[derive(Default)]
struct Weather {
    anilist: Option<String>,
    tenrai: Option<String>,
}

/// Failures in a row that take a fresh source out of the ladder for a cooldown.
const BREAKER_THRESHOLD: u32 = 3;

/// The first cooldown. Each probe that fails doubles it, up to [`BREAKER_MAX`].
const BREAKER_COOLDOWN: Duration = Duration::from_secs(30);

/// The longest a source is left alone between probes. Short enough that a recovered
/// AniList is back on the ground floor within minutes without anyone pressing a key.
const BREAKER_MAX: Duration = Duration::from_secs(300);

/// How long AniList's answer for one title answers every ask for it again.
///
/// Long enough to cover a title being opened, its episodes listed and an episode played,
/// short enough that what a title page shows is never older than a few minutes. An episode
/// airing in the meantime ends it early: see [`Answered::serves`].
pub const REUSE_FOR: Duration = Duration::from_secs(5 * 60);

/// One ask for a title: under way, or answered.
///
/// Shared by everyone who asks for the title while it is under way, so a page and its
/// episode table opened together cost one request, and an outage one walk down the ladder
/// rather than one each.
type Flight = Arc<tokio::sync::OnceCell<Answered>>;

/// What an ask for a title came back with.
#[derive(Debug, Clone)]
struct Answered {
    at: Instant,
    outcome: Result<Media>,
    /// Whether AniList itself answered. Only its answers are asked for again from here: an
    /// answer from the fallback or the cache is for an outage, and the next ask should find
    /// out whether it is over.
    fresh: bool,
    /// Whether the people the viewer follows were asked after: someone was signed in to AniList
    /// and Show people you follow was on. An answer is not reused across a sign-in or a
    /// sign-out, or the switch turned: the one would miss them, the other would keep them.
    following: bool,
}

impl Answered {
    /// Whether this answer still answers an ask made `now`.
    ///
    /// Not once an episode has aired since: the next one and its countdown have moved, and
    /// the episode count with them.
    fn serves(&self, now: Instant, reuse_for: Duration, following: bool) -> bool {
        let age = now.saturating_duration_since(self.at);
        let Ok(media) = &self.outcome else { return false };
        let aired = media.next_airing_episode.as_ref().is_some_and(|next| {
            next.time_until_airing <= i64::try_from(age.as_secs()).unwrap_or(i64::MAX)
        });
        self.fresh && age < reuse_for && !aired && self.following == following
    }

    /// The answer as of `now`, its countdown run on by the time since.
    fn as_of(&self, now: Instant) -> Result<Media> {
        let age = now.saturating_duration_since(self.at);
        self.outcome.clone().map(|media| as_of(media, age))
    }
}

/// `media` as of `age` after it came: its countdown run on by that much.
fn as_of(mut media: Media, age: Duration) -> Media {
    let age = i64::try_from(age.as_secs()).unwrap_or(i64::MAX);
    if let Some(next) = &mut media.next_airing_episode {
        next.time_until_airing = next.time_until_airing.saturating_sub(age);
    }
    media
}

/// The asks for single titles under way, and AniList's answers from the last
/// [`REUSE_FOR`].
///
/// Kept beside the cache, not read from it: the cache holds whichever fetch touched a title
/// last, and a list fetch writes a title without its relations, recommendations or episode
/// names. A title page drawn from that row would be missing half of itself.
#[derive(Default)]
struct Recent {
    titles: HashMap<AnilistId, Flight>,
    /// The class each ask under way goes in, raised by whoever joins it: see
    /// [`crate::anilist::Lane`].
    lanes: HashMap<AnilistId, crate::anilist::Lane>,
}

/// A circuit breaker for one fresh source.
///
/// Closed, every request goes through. After [`BREAKER_THRESHOLD`] failures in a row it
/// opens and requests are skipped, so the ladder goes straight to the next rung. When the
/// cooldown has run, one request goes through as a probe while the rest keep skipping: a
/// success closes the breaker, a failure opens it again for twice as long.
#[derive(Debug, Default)]
struct Breaker {
    failures: u32,
    /// Times it has opened since the source last answered, which sets the cooldown.
    trips: u32,
    open_until: Option<Instant>,
}

impl Breaker {
    /// Whether a request may go to the source now. Past the cooldown this lets one probe
    /// through and holds everyone else for another cooldown while it is out.
    fn allows(&mut self, now: Instant) -> bool {
        match self.open_until {
            None => true,
            Some(until) if now >= until => {
                self.open_until = Some(now + self.cooldown());
                true
            }
            Some(_) => false,
        }
    }

    /// The source answered — with data, or with an answer such as "not found".
    fn answered(&mut self) {
        *self = Self::default();
    }

    /// The source failed: unreachable, erroring, or answering in a shape we cannot read.
    fn failed(&mut self, now: Instant) {
        self.failures = self.failures.saturating_add(1);
        if self.failures >= BREAKER_THRESHOLD {
            self.trips = self.trips.saturating_add(1);
            self.open_until = Some(now + self.cooldown());
        }
    }

    fn cooldown(&self) -> Duration {
        let doublings = self.trips.saturating_sub(1).min(8);
        (BREAKER_COOLDOWN * 2_u32.pow(doublings)).min(BREAKER_MAX)
    }

    /// How long until the next probe, while the source is being skipped.
    fn resting_for(&self, now: Instant) -> Option<Duration> {
        self.open_until.filter(|until| *until > now).map(|until| until - now)
    }
}

/// One breaker per fresh source.
#[derive(Debug, Default)]
struct Breakers {
    anilist: Breaker,
    tenrai: Breaker,
}

/// What a skipped request says instead of asking, after the source's name.
const SKIPPED: &str = "skipped after repeated failures";

/// What a skipped request says instead of asking.
fn skipped(source: &str, wait: Duration) -> String {
    format!("{source} {SKIPPED}; next try in {}s", wait.as_secs().max(1))
}

/// AniList's latest failure to be reached, and whose it was: see [`Meta::anilists_fault`].
#[derive(Debug, Clone, Copy)]
struct Fault {
    /// Just before the request that failed went out: what the other hosts did after it is
    /// the evidence.
    since: kaeri_net::reach::Mark,
    blame: Option<Blame>,
}

/// Who a failure to reach AniList is down to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Blame {
    /// The device lost its path: the platform said so, or every host failed together.
    Device,
    /// AniList alone: another host answered meanwhile, or AniList answered with its own error.
    Anilist,
}

/// The metadata source the application talks to, in place of any one service.
#[derive(Clone)]
pub struct Meta {
    /// Which form of each title is shown, shared with every clone.
    titles: crate::titles::Titles,
    anilist: AniList,
    tenrai: Option<std::sync::Arc<Tenrai>>,
    /// The per-title episode fill (synopses, titles, stills), when switched on: see
    /// [`crate::episode_text`].
    episode_text: Option<Arc<crate::episode_text::EpisodeText>>,
    store: Store,
    rung: std::sync::Arc<AtomicU8>,
    notice: std::sync::Arc<Mutex<Option<String>>>,
    weather: std::sync::Arc<Mutex<Weather>>,
    breakers: std::sync::Arc<Mutex<Breakers>>,
    /// AniList's latest failure to be reached, until it answers again.
    fault: Arc<Mutex<Option<Fault>>>,
    recent: Arc<Mutex<Recent>>,
    /// How long one of AniList's answers for a title is used again: [`REUSE_FOR`].
    reuse_for: Duration,
    /// Every prequel and sequel learned so far, which the season walk goes along: see
    /// [`Self::seasons`].
    relations: Arc<Mutex<franchise::Relations>>,
    /// How long a page waits for the season walk: [`franchise::HOLD`].
    season_hold: Duration,
    /// Several titles asked for together, in one request: see [`Self::media_many`].
    many: Arc<Mutex<Many>>,
    /// When each title last aired, kept until its next broadcast: see [`Self::last_aired_kept`].
    aired: Arc<Mutex<HashMap<AnilistId, (LastAired, i64)>>>,
    /// What the episode tables of the covers on screen need, asked together: see
    /// [`Self::media_tables`].
    tables: Arc<Mutex<Tables>>,
    /// The seasons whose headers are being asked for: see [`Self::season_headers`].
    headers_asking: Arc<Mutex<HashSet<AnilistId>>>,
}

/// What [`Meta::media_tables`] brought, in memory only, and what it is still asking.
#[derive(Default)]
struct Tables {
    /// Each title's record and when it came, for titles whose past broadcasts came whole.
    kept: HashMap<AnilistId, (Instant, Media)>,
    /// The titles of a lookup under way, each with word of when it is done.
    asking: HashMap<AnilistId, tokio::sync::watch::Receiver<bool>>,
    /// The titles quiet lookups want tables for, gathered for [`BATCH_WAIT`] into one
    /// [`Meta::media_tables`], with word of when it is done: see [`Meta::table_media`].
    gathering: Option<(Vec<AnilistId>, tokio::sync::watch::Receiver<bool>)>,
}

/// How long a record [`Meta::media_tables`] brought builds an episode table: a screen's covers
/// are hovered over minutes, and what the table reads of AniList changes when an episode airs,
/// which ends it early.
pub const TABLE_FOR: Duration = Duration::from_secs(30 * 60);

/// Whether a record that came at `at` still builds a table at `now`: younger than
/// [`TABLE_FOR`], and no episode has aired since.
fn table_serves(at: Instant, media: &Media, now: Instant) -> bool {
    now.saturating_duration_since(at) < TABLE_FOR && !aired_since(at, media, now)
}

/// Whether `media`, which came at `at`, has aired an episode by `now`.
fn aired_since(at: Instant, media: &Media, now: Instant) -> bool {
    let age = now.saturating_duration_since(at);
    media.next_airing_episode.as_ref().is_some_and(|next| {
        next.time_until_airing <= i64::try_from(age.as_secs()).unwrap_or(i64::MAX)
    })
}

/// Whether a header that came at `at` still heads its page at `now`: no episode has aired
/// since, which moves its count and its countdown. How long it is kept is the franchise's
/// ([`franchise::Relations::header`]).
fn header_serves(at: Instant, media: &Media, now: Instant) -> bool {
    !aired_since(at, media, now)
}

/// A title recommendations were asked from: its id, its name and the ids recommended off it,
/// best rated first.
pub type Recommended = (AnilistId, String, Vec<AnilistId>);

/// What [`Meta::suggestions`] found, part by part, each as it would have come alone. A part
/// that was not asked for is `None`.
#[derive(Debug)]
pub struct Suggested {
    pub titles: Result<Vec<Media>>,
    pub from: Option<Result<Vec<Recommended>>>,
    pub because: Option<Result<Vec<AnilistId>>>,
}

/// The titles asked for in one go.
#[derive(Default)]
struct Many {
    /// The batch still taking titles, which goes out shortly after it opens.
    open: Option<Batch>,
}

type BatchAnswer = Arc<Result<Vec<Media>>>;

struct Batch {
    ids: Vec<AnilistId>,
    /// The class it goes in: the most urgent of those waiting on it.
    lane: crate::anilist::Lane,
    answer: Arc<tokio::sync::watch::Sender<Option<BatchAnswer>>>,
}

/// How long a batch waits for more titles before it goes out: long enough for the lookups a
/// screen starts together, short enough not to be noticed.
const BATCH_WAIT: Duration = Duration::from_millis(25);

impl Meta {
    pub fn new(anilist: AniList, tenrai: Option<Tenrai>, store: Store) -> Self {
        Self {
            titles: crate::titles::Titles::default(),
            anilist,
            tenrai: tenrai.map(std::sync::Arc::new),
            episode_text: None,
            store,
            rung: std::sync::Arc::new(AtomicU8::new(FRESH)),
            notice: std::sync::Arc::new(Mutex::new(None)),
            weather: std::sync::Arc::new(Mutex::new(Weather::default())),
            breakers: std::sync::Arc::new(Mutex::new(Breakers::default())),
            fault: Arc::default(),
            recent: Arc::default(),
            reuse_for: REUSE_FOR,
            relations: Arc::default(),
            season_hold: franchise::HOLD,
            many: Arc::default(),
            aired: Arc::default(),
            tables: Arc::default(),
            headers_asking: Arc::default(),
        }
    }

    /// With the per-title synopsis fill, or without it when `None`.
    pub fn with_episode_text(mut self, text: Option<crate::episode_text::EpisodeText>) -> Self {
        self.episode_text = text.map(Arc::new);
        self
    }

    /// The per-title synopsis fill, when it is on.
    pub fn episode_text(&self) -> Option<Arc<crate::episode_text::EpisodeText>> {
        self.episode_text.clone()
    }

    /// Which form of each title is shown: the setting, and the signed-in viewer's own choice
    /// when the setting follows AniList.
    pub fn titles(&self) -> &crate::titles::Titles {
        &self.titles
    }

    /// This source, using AniList's answer for a title again for `reuse_for` rather than
    /// [`REUSE_FOR`]. Zero asks every time, for a test of the ladder beneath; asks made
    /// together are still asked once.
    #[must_use]
    pub fn reusing_for(self, reuse_for: Duration) -> Self {
        Self { reuse_for, ..self }
    }

    /// This source, with a title page waiting `hold` for the season walk rather than
    /// [`franchise::HOLD`] before it is shown without its seasons: for a test of what a page
    /// says while the walk is still under way.
    #[must_use]
    pub fn holding_seasons_for(self, hold: Duration) -> Self {
        Self { season_hold: hold, ..self }
    }

    /// Every rung's condition, for the Providers screen: is the ladder standing on the
    /// ground floor, and if not, why not. "Has it died?" should never need a log file.
    pub fn health(&self) -> Vec<SourceHealth> {
        let rung = self.rung.load(Ordering::Relaxed);
        let weather = self.weather.lock().map(|w| (w.anilist.clone(), w.tenrai.clone()));
        let (anilist_err, tenrai_err) = weather.unwrap_or((None, None));

        let now = kaeri_store::instant_now();
        let (anilist_rest, tenrai_rest) = self
            .breakers
            .lock()
            .map(|b| (b.anilist.resting_for(now), b.tenrai.resting_for(now)))
            .unwrap_or((None, None));

        let mut rows = Vec::with_capacity(3);
        rows.push(SourceHealth {
            source: "anilist",
            state: match (anilist_rest, &anilist_err) {
                (Some(_), _) => "backing off",
                (None, None) => "live",
                (None, Some(_)) => "unreachable",
            },
            healthy: anilist_err.is_none() && anilist_rest.is_none(),
            active: rung == FRESH,
            // The cause, beside the deadline: the screen says that requests are being skipped
            // and until when, so a screen loading from the fallback does not read as AniList
            // being ignored.
            detail: match anilist_rest {
                Some(_) => Some(anilist_err.unwrap_or_else(|| "failing".into())),
                None => anilist_err,
            },
            retry_at: anilist_rest.map(|wait| kaeri_store::system_now() + wait),
        });
        rows.push(match &self.tenrai {
            None => SourceHealth {
                source: "tenrai",
                state: "off",
                healthy: true,
                active: false,
                detail: Some("meta.fallback = false".into()),
                retry_at: None,
            },
            Some(_) => SourceHealth {
                source: "tenrai",
                state: match (rung == TENRAI, tenrai_err.is_none(), tenrai_rest.is_some()) {
                    (true, _, _) => "serving",
                    (false, _, true) => "backing off",
                    (false, true, false) => "standby",
                    (false, false, false) => "failing",
                },
                healthy: tenrai_err.is_none() && tenrai_rest.is_none(),
                active: rung == TENRAI,
                detail: match tenrai_rest {
                    Some(_) => Some(tenrai_err.unwrap_or_else(|| "failing".into())),
                    None => tenrai_err,
                },
                retry_at: tenrai_rest.map(|wait| kaeri_store::system_now() + wait),
            },
        });
        let cached = self.store.cached_media_count().unwrap_or(0);
        rows.push(SourceHealth {
            source: "cache",
            state: if rung == CACHE { "serving" } else { "ready" },
            // An empty cache is only a problem when it is what everything depends on.
            healthy: cached > 0 || rung != CACHE,
            active: rung == CACHE,
            detail: Some(match cached {
                1 => "1 title".into(),
                n => format!("{n} titles"),
            }),
            retry_at: None,
        });
        rows
    }

    fn note_anilist(&self, error: Option<String>) {
        if let Ok(mut weather) = self.weather.lock() {
            weather.anilist = error;
        }
    }

    /// Tenrai's weather is noted by the callers, which see skips as errors too. While it is
    /// resting the error that put it there is kept, so a skip cannot stand in for the cause.
    fn note_tenrai(&self, error: Option<String>) {
        if error.is_some() && self.resting("tenrai") {
            return;
        }
        if let Ok(mut weather) = self.weather.lock() {
            weather.tenrai = error;
        }
    }

    fn resting(&self, source: &str) -> bool {
        self.breakers
            .lock()
            .map(|mut b| {
                self.breaker(&mut b, source).resting_for(kaeri_store::instant_now()).is_some()
            })
            .unwrap_or(false)
    }

    /// Ask AniList, unless it has failed often enough lately to be skipped.
    ///
    /// The call is a future, so a skipped one is never polled and never sends anything.
    /// Its outcome is noted here — the breaker, and the weather the Providers screen reads —
    /// so a skip cannot overwrite the error that caused it.
    async fn ask_anilist<T>(
        &self,
        call: impl std::future::Future<Output = std::result::Result<T, AniListError>>,
    ) -> std::result::Result<T, AniListError> {
        if let Some(wait) = self.skip("anilist") {
            return Err(AniListError::Network(skipped("anilist", wait)));
        }
        let since = self.anilist.reach().0.mark();
        let result = call.await;
        match &result {
            Err(e) if Self::outage(e) => {
                self.note_anilist(Some(e.to_string()));
                self.trip("anilist");
                self.faulted(since, e);
            }
            Ok(_) => {
                self.note_anilist(None);
                self.reset("anilist");
                self.reached();
            }
            // Over the limit is AniList asking for patience, not failing: no strike for the
            // breaker, so it is never skipped for it. This call falls to what is kept.
            Err(AniListError::RateLimited { .. }) => {}
            // An answer: not found, or GraphQL refusing this request. Either says the service
            // is up.
            Err(_) => {
                self.reset("anilist");
                self.reached();
            }
        }
        result
    }

    /// AniList answered: no failure is left to weigh.
    fn reached(&self) {
        if let Ok(mut fault) = self.fault.lock() {
            *fault = None;
        }
    }

    /// AniList could not be reached by the request that went out at `since`. Whose that is
    /// down to is weighed now, with what the other hosts did meanwhile, and again when the
    /// ladder falls ([`Self::anilists_fault`]), by when the rung below has been asked too.
    fn faulted(&self, since: kaeri_net::reach::Mark, error: &AniListError) {
        let blame = match error {
            AniListError::Network(said) if said.starts_with(kaeri_core::error::NO_NETWORK) => {
                Some(Blame::Device)
            }
            AniListError::Network(_) => self.judge(since, false),
            _ => Some(Blame::Anilist),
        };
        if let Ok(mut fault) = self.fault.lock() {
            // With no other host asked meanwhile, the failure before it stands: AniList has not
            // answered since, so the path is as it was found then.
            let blame = blame.or(fault.and_then(|before| before.blame));
            *fault = Some(Fault { since, blame });
        }
    }

    /// Whose a failure to reach AniList after `since` is, from what the platform says of the
    /// path and what the other hosts did after it, or `None` with no other host asked. With
    /// `first`, only the first of them counts: weighed long after, what came later may be the
    /// path coming back.
    fn judge(&self, since: kaeri_net::reach::Mark, first: bool) -> Option<Blame> {
        let (ledger, anilist) = self.anilist.reach();
        if ledger.offline() {
            return Some(Blame::Device);
        }
        let others = ledger.others(anilist, since);
        let answered = if first {
            others.first_answered?
        } else if others.answered || others.failed {
            others.answered
        } else {
            return None;
        };
        Some(if answered { Blame::Anilist } else { Blame::Device })
    }

    /// Whether a failure to reach AniList (`cause`) is AniList's, rather than the device's: a
    /// device that lost its path (the platform says so, or every host failed together) is not
    /// AniList being down, and the app's offline state says that instead.
    ///
    /// AniList's own errors are its own. A fresh failure is weighed with everything the other
    /// hosts did since it went out, the rung below included. A skip is weighed as the failure
    /// that last reached the network was, or, never weighed, by the first host asked after it.
    /// With nothing to go on it is AniList's, as it always was.
    fn anilists_fault(&self, cause: &AniListError) -> bool {
        let AniListError::Network(said) = cause else { return true };
        if said.starts_with(kaeri_core::error::NO_NETWORK) || self.anilist.reach().0.offline() {
            return false;
        }
        let skip = said.starts_with("anilist ") && said.contains(SKIPPED);
        let Ok(mut fault) = self.fault.lock() else { return true };
        let Some(fault) = fault.as_mut() else { return true };
        if !skip {
            fault.blame = self.judge(fault.since, false).or(fault.blame);
        } else if fault.blame.is_none() {
            fault.blame = self.judge(fault.since, true);
        }
        if fault.blame == Some(Blame::Device) {
            tracing::debug!(
                "anilist and the other hosts failed together; the connection is down"
            );
            return false;
        }
        true
    }

    /// Ask Tenrai, on the same terms as [`Self::ask_anilist`]. Its weather is noted by the
    /// callers, which aggregate it across titles.
    async fn ask_tenrai<T>(
        &self,
        call: impl std::future::Future<Output = std::result::Result<T, TenraiError>>,
    ) -> std::result::Result<T, TenraiError> {
        if let Some(wait) = self.skip("tenrai") {
            return Err(TenraiError::Network(skipped("tenrai", wait)));
        }
        let result = call.await;
        match &result {
            Err(TenraiError::Network(_) | TenraiError::Api(_)) => self.trip("tenrai"),
            _ => self.reset("tenrai"),
        }
        result
    }

    /// How long a source still has to rest, or `None` to go ahead (claiming the probe).
    fn skip(&self, source: &str) -> Option<Duration> {
        let now = kaeri_store::instant_now();
        let mut breakers = self.breakers.lock().ok()?;
        let breaker = self.breaker(&mut breakers, source);
        if breaker.allows(now) { None } else { breaker.resting_for(now) }
    }

    fn trip(&self, source: &str) {
        if let Ok(mut breakers) = self.breakers.lock() {
            let breaker = self.breaker(&mut breakers, source);
            let was_open = breaker.resting_for(kaeri_store::instant_now()).is_some();
            breaker.failed(kaeri_store::instant_now());
            if !was_open && breaker.resting_for(kaeri_store::instant_now()).is_some() {
                tracing::warn!(source, cooldown = ?breaker.cooldown(), "failing repeatedly; skipping it for a while");
            }
        }
    }

    fn reset(&self, source: &str) {
        if let Ok(mut breakers) = self.breakers.lock() {
            self.breaker(&mut breakers, source).answered();
        }
    }

    fn breaker<'a>(&self, breakers: &'a mut Breakers, source: &str) -> &'a mut Breaker {
        if source == "tenrai" { &mut breakers.tenrai } else { &mut breakers.anilist }
    }

    /// The lower rungs' collective failure, spelled out. A full-ladder failure that only
    /// mentioned AniList read exactly like the fallback not existing.
    fn exhausted(&self, anilist: AniListError, tenrai_error: Option<String>) -> MetaError {
        let fallback = match (self.tenrai.is_some(), tenrai_error) {
            (false, _) => "tenrai is off; nothing useful cached".to_owned(),
            (true, Some(e)) => format!("tenrai: {e}; nothing useful cached"),
            (true, None) => "nothing useful cached".to_owned(),
        };
        MetaError::Exhausted { anilist, fallback }
    }

    /// The platform says whether it has a usable path, each time that changes. While it has
    /// none, AniList failing is not said to be AniList's: see [`Self::anilists_fault`].
    pub fn path(&self, offline: bool) {
        self.anilist.reach().0.path(offline);
    }

    /// The AniList client itself, for the calls that have no fallback semantics.
    pub fn anilist(&self) -> &AniList {
        &self.anilist
    }

    /// How long the primary's rate limiter would stall a request right now.
    ///
    /// The task scheduler uses this to defer non-urgent work; it deliberately reads the
    /// primary's budget, because that is the source the work will hit first.
    pub async fn rate_limit_wait(&self) -> Option<std::time::Duration> {
        self.anilist.rate_limit_wait().await
    }

    /// The one-line degradation notice, at most once per transition.
    ///
    /// Taken, not peeked: the caller toasts it exactly once. Transitions in both
    /// directions speak — silently recovering would leave the last thing said untrue.
    pub fn take_notice(&self) -> Option<String> {
        self.notice.lock().ok()?.take()
    }

    /// A rung below AniList answered, because AniList failed with `cause`. Said only when it is
    /// true, and to someone looking.
    ///
    /// A rate limit or GraphQL's own refusal is an answer from a live AniList, so the ladder
    /// stays where it stands and nothing is said: "no source answered" would be false. Work
    /// nobody is looking at ([`crate::in_background`]) says nothing either, while the screens'
    /// own asks are answered, unless AniList keeps failing long enough to be skipped. A
    /// background request's failure is not what the screen shows, and the ladder is one for
    /// every lane: moved by it, the next screen answer would move it back, a toast each way.
    ///
    /// A device without a path fails every host together, and that is not AniList being down:
    /// the app's offline state says it, and the ladder stays and says nothing, so nothing has to
    /// be taken back once the path returns. See [`Self::anilists_fault`].
    fn fell(&self, rung: u8, cause: &AniListError) {
        if !Self::outage(cause) || !self.anilists_fault(cause) {
            return;
        }
        if crate::anilist::is_background() && !self.resting("anilist") {
            return;
        }
        self.went(rung);
    }

    /// Stand on `rung`, with a notice when that moves the ladder. AniList's answer comes here
    /// directly ([`FRESH`]), from any lane, so a recovery is said once; the rungs below come
    /// through [`Self::fell`].
    fn went(&self, rung: u8) {
        let was = self.rung.swap(rung, Ordering::Relaxed);
        if was == rung {
            return;
        }
        let message = match rung {
            TENRAI => "anilist is unreachable — fresh data via tenrai for now",
            CACHE => CACHED_NOTICE,
            _ => "anilist is back",
        };
        if let Ok(mut slot) = self.notice.lock() {
            *slot = Some(message.to_owned());
        }
    }

    /// Whether this failure is the ladder's business, or an answer to respect.
    ///
    /// Not-found is a fact about the title, not the service; falling back on it would
    /// re-ask a question that was already answered. Unauthenticated cannot happen on
    /// these unauthenticated reads, but if it ever does, another source is not the fix.
    fn descends(error: &AniListError) -> bool {
        Self::outage(error)
            || matches!(error, AniListError::Api(_) | AniListError::RateLimited { .. })
    }

    /// Whether this failure says AniList is down, rather than answering: unreachable, its own
    /// trouble (a `5xx`), or a body that could not be read (a gateway's error page). Only these
    /// count towards the breaker and move the ladder's notice. A breaker's skip comes as
    /// `Network`, and only outages open it.
    fn outage(error: &AniListError) -> bool {
        matches!(
            error,
            AniListError::Network(_) | AniListError::Server { .. } | AniListError::Decode(_)
        )
    }

    /// Write-through: every successful fetch leaves the cache exactly this fresh.
    ///
    /// Except for the streaming listings, which a list's answer never asks for: where it comes
    /// with none, the ones a fuller answer cached stay, so a title's episode stills outlast the
    /// lists that show it, for the wide art Home draws where there is no banner.
    fn remember(&self, media: &Media) {
        let kept;
        let (listings, following) = self.cached_extras(media);
        let media = if listings.is_some() || following.is_some() {
            kept = Media {
                streaming_episodes: listings
                    .unwrap_or_else(|| media.streaming_episodes.clone()),
                following: following.or_else(|| media.following.clone()),
                ..media.clone()
            };
            &kept
        } else {
            media
        };
        let Ok(payload) = serde_json::to_string(media) else { return };
        if let Err(e) = self.store.cache_media(media.id, &payload, kaeri_store::now()) {
            tracing::warn!(error = %e, "could not cache metadata");
        }
    }

    /// A fallback's answer for a title, with the schedule AniList last gave for it put back.
    ///
    /// Tenrai publishes no broadcast times, so its answer has none. Taken as it came, it would
    /// say nothing of what has aired, and an episode not out yet would read as out to a play
    /// and to Up next for as long as AniList is down. Written to the cache as it came, it would
    /// also take the last schedule's place there. AniList's last word on the broadcasts stands
    /// in instead, its countdown run on to now ([`Self::recall`]): an episode it had ahead stays
    /// ahead until its time is past. An answer with a schedule of its own keeps that.
    fn with_kept_schedule(&self, mut media: Media) -> Media {
        let unscheduled = media.next_airing_episode.is_none()
            && media.aired.is_empty()
            && media.upcoming.nodes.is_empty();
        if unscheduled && let Some(kept) = self.recall(media.id) {
            media.next_airing_episode = kept.next_airing_episode;
            media.aired = kept.aired;
            media.upcoming = kept.upcoming;
        }
        media
    }

    /// What the cache holds for `media` that its answer leaves out: the listings, when it comes
    /// with none, and the people the viewer follows, when they were not asked after (a list's
    /// answer, or the fallback's), so the page keeps them for offline.
    fn cached_extras(
        &self,
        media: &Media,
    ) -> (Option<Vec<StreamingEpisode>>, Option<Vec<crate::anilist::model::Follower>>) {
        /// The fields read back, so the rest of the payload is not decoded.
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Extras {
            #[serde(default)]
            streaming_episodes: Vec<StreamingEpisode>,
            #[serde(default)]
            following: Option<Vec<crate::anilist::model::Follower>>,
        }
        let wants_listings = media.streaming_episodes.is_empty();
        let wants_following = media.following.is_none();
        if !wants_listings && !wants_following {
            return (None, None);
        }
        let Some((payload, _)) = self.store.cached_media(media.id).ok().flatten() else {
            return (None, None);
        };
        let Ok(cached) = serde_json::from_str::<Extras>(&payload) else { return (None, None) };
        let listings = Some(cached.streaming_episodes)
            .filter(|listings| wants_listings && !listings.is_empty());
        let following = crate::anilist::model::Follower::told_apart(cached.following);
        (listings, following.filter(|_| wants_following))
    }

    /// The people the viewer follows as the cache last had them for `id`, for a page answered
    /// by the fallback; `None` while they are not asked after.
    fn cached_following(&self, id: AnilistId) -> Option<Vec<crate::anilist::model::Follower>> {
        if !self.anilist.asks_following() {
            return None;
        }
        self.recall(id)?.following
    }

    /// Show people you follow, this device's switch, put in effect: off, title pages stop asking
    /// after them and the cache lets go of what it kept of them.
    pub fn show_following(&self, on: bool) {
        self.anilist.show_following(on);
        if !on {
            self.forget_following();
        }
    }

    /// Let go of every cached page's people followed: the viewer signed out of AniList, or the
    /// switch was turned off.
    pub fn forget_following(&self) {
        if let Err(e) = self.store.forget_following() {
            tracing::warn!(error = %e, "could not take the people followed out of the cache");
        }
    }

    fn remember_page(&self, page: &Page<Media>) {
        for media in &page.items {
            self.remember(media);
        }
    }

    /// A cached row, with its clock made honest again.
    fn recall(&self, id: AnilistId) -> Option<Media> {
        let (payload, _) = self.store.cached_media(id).ok().flatten()?;
        let mut media: Media = serde_json::from_str(&payload).ok()?;
        // Only while they would be asked after: never past a sign-out or the switch turned off,
        // even before the cache has let go of them.
        if !self.anilist.asks_following() {
            media.following = None;
        }
        media.following = crate::anilist::model::Follower::told_apart(media.following.take());
        // The stored countdown froze at fetch time; the air date did not move.
        if let Some(next) = &mut media.next_airing_episode {
            next.time_until_airing = next.airing_at - kaeri_store::now();
        }
        Some(media)
    }

    /// One title, with the full detail-screen surface.
    ///
    /// From AniList's answer of the last few minutes when there is one, and otherwise asked,
    /// once for everyone asking at the same time: see [`Recent`].
    pub async fn media(&self, id: AnilistId) -> Result<Media> {
        self.media_answered(id).await.map(|(media, _)| media)
    }

    /// [`Self::media`], and whether AniList itself answered: `false` for an answer from the
    /// fallback or the cache, which may be a list's row with none of the page's fields.
    pub async fn media_answered(&self, id: AnilistId) -> Result<(Media, bool)> {
        let flight = self.flight(id);
        let lane = self.flight_lane(id);
        let following = self.anilist.asks_following();
        let answered = flight
            .get_or_init(|| {
                lane.run(async {
                    let (outcome, fresh) = self.ask_media(id).await;
                    Answered { at: kaeri_store::instant_now(), outcome, fresh, following }
                })
            })
            .await;
        answered.as_of(kaeri_store::instant_now()).map(|media| (media, answered.fresh))
    }

    /// The covers a screen shows, with what each one's episode table needs, at low priority and
    /// fifty to a request: the cards to show, and the records [`Self::table_media`] builds the
    /// tables from later, so a hover card's Play line and stills ask nothing of their own.
    /// Titles kept or asked already are not asked again. AniList only: the cache and Tenrai have
    /// none of the listings, and a failure leaves each table to be asked when it is wanted.
    pub async fn media_tables(&self, ids: &[AnilistId]) -> Vec<Media> {
        let now = kaeri_store::instant_now();
        let (done, word) = tokio::sync::watch::channel(false);
        let (wanted, mut found) = {
            let Ok(mut tables) = self.tables.lock() else { return Vec::new() };
            tables.kept.retain(|_, (at, media)| table_serves(*at, media, now));
            let mut wanted: Vec<AnilistId> = Vec::new();
            let mut kept = Vec::new();
            for id in ids {
                if let Some((at, media)) = tables.kept.get(id) {
                    kept.push(as_of(media.clone(), now.saturating_duration_since(*at)));
                } else if !tables.asking.contains_key(id)
                    && !wanted.contains(id)
                    && !crate::demo::is_demo(*id)
                {
                    wanted.push(*id);
                }
            }
            for id in &wanted {
                tables.asking.insert(*id, word.clone());
            }
            (wanted, kept)
        };
        for chunk in wanted.chunks(50) {
            let asked = crate::anilist::in_background(self.anilist.media_tables(chunk));
            match self.ask_anilist(asked).await {
                Ok(list) => {
                    self.went(FRESH);
                    let at = kaeri_store::instant_now();
                    for (media, whole) in list {
                        self.remember(&media);
                        if whole && let Ok(mut tables) = self.tables.lock() {
                            tables.kept.insert(media.id, (at, media.clone()));
                        }
                        found.push(media);
                    }
                }
                Err(e) => {
                    tracing::debug!(error = %e, "the screen's episode tables were not asked")
                }
            }
        }
        if let Ok(mut tables) = self.tables.lock() {
            for id in &wanted {
                tables.asking.remove(id);
            }
        }
        let _ = done.send(true);
        found
    }

    /// Title `id` for its episode table: AniList's answer for its page when one is in or under
    /// way, else what [`Self::media_tables`] brought for the screen (waited for while it is
    /// coming), else [`Self::media`]. A quiet lookup (see [`crate::in_background`]) of a title
    /// with none of these joins the others made within [`BATCH_WAIT`] in one
    /// [`Self::media_tables`], so the stills of a row of cards cost one request, not one each.
    pub async fn table_media(&self, id: AnilistId) -> Result<Media> {
        if !self.detail_under_way(id) {
            if crate::anilist::is_background() {
                self.gather_table(id).await;
            }
            let word = self.tables.lock().ok().and_then(|t| t.asking.get(&id).cloned());
            if let Some(mut word) = word {
                let _ = word.wait_for(|done| *done).await;
            }
            let now = kaeri_store::instant_now();
            let kept = self.tables.lock().ok().and_then(|tables| {
                let (at, media) = tables.kept.get(&id)?;
                table_serves(*at, media, now)
                    .then(|| as_of(media.clone(), now.saturating_duration_since(*at)))
            });
            if let Some(media) = kept {
                return Ok(media);
            }
        }
        self.media(id).await
    }

    /// Put title `id` in the tables being gathered, unless its table is kept or asked already,
    /// and wait until they have been asked.
    async fn gather_table(&self, id: AnilistId) {
        let word = {
            let Ok(mut tables) = self.tables.lock() else { return };
            let now = kaeri_store::instant_now();
            let served =
                tables.kept.get(&id).is_some_and(|(at, media)| table_serves(*at, media, now));
            if served || tables.asking.contains_key(&id) || crate::demo::is_demo(id) {
                return;
            }
            let (ids, word) = tables.gathering.get_or_insert_with(|| {
                let (done, word) = tokio::sync::watch::channel(false);
                let me = self.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(BATCH_WAIT).await;
                    let ids = me.tables.lock().ok().and_then(|mut t| t.gathering.take());
                    if let Some((ids, _)) = ids {
                        me.media_tables(&ids).await;
                    }
                    let _ = done.send(true);
                });
                (Vec::new(), word)
            });
            if !ids.contains(&id) {
                ids.push(id);
            }
            word.clone()
        };
        let mut word = word;
        let _ = word.wait_for(|done| *done).await;
    }

    /// Whether an ask for title `id`'s page is under way, or its answer still serves.
    fn detail_under_way(&self, id: AnilistId) -> bool {
        let now = kaeri_store::instant_now();
        let following = self.anilist.asks_following();
        self.recent.lock().is_ok_and(|recent| {
            recent.titles.get(&id).is_some_and(|flight| {
                flight
                    .get()
                    .is_none_or(|answered| answered.serves(now, self.reuse_for, following))
            })
        })
    }

    /// The cards of these titles, at most fifty, each with its relations two levels deep: one
    /// step of the season walk. AniList only: nothing else knows the chain.
    pub async fn relations(
        &self,
        ids: &[AnilistId],
    ) -> Result<Vec<crate::anilist::model::RelationNode>> {
        // The walk goes on behind a page already shown, so it leaves the last of the budget
        // to what is on screen.
        self.weathered(crate::anilist::in_background(self.anilist.relations(ids))).await
    }

    /// The seasons of `media`'s franchise, the same from every one of them, said through `say`
    /// as its page should show them: at once when the chain is known, and otherwise once the
    /// walk along it has asked AniList what it needs to, or `None` first when that takes
    /// longer than a page should wait. See [`franchise`].
    ///
    /// `fresh` is what [`Self::media_answered`] said of `media`.
    pub async fn seasons(
        &self,
        media: &Media,
        fresh: bool,
        mut say: impl FnMut(Option<Vec<crate::anilist::model::RelationNode>>),
    ) {
        // The demo's title has no franchise to walk, and AniList no entry to walk it from.
        if crate::demo::is_demo(media.id) {
            say(Some(Vec::new()));
            return;
        }
        // A spent budget would hold the page for the walk's every request: it is shown at once.
        let hold = match self.anilist.rate_limit_wait().await {
            Some(_) => Duration::ZERO,
            None => self.season_hold,
        };
        let ask = |ids: Vec<AnilistId>| async move { self.relations(&ids).await };
        franchise::seasons(&self.relations, media, fresh, hold, ask, say).await;
    }

    /// The headers of the seasons of `id`'s franchise, for each season's page to show its top at
    /// once when it is opened: its title, art, facts and synopsis, before AniList answers for
    /// the page. Those not kept already go in one request at low priority (see
    /// [`AniList::media_many`]), and are kept with the franchise for as long as it is
    /// ([`franchise::Relations::header`]), so the other seasons' pages cost nothing more.
    ///
    /// Every season's header that is known comes back, `id`'s own left out, so a screen can
    /// fetch their art ahead. Nothing while the walk along the franchise is still under way, and
    /// nothing is asked when AniList fails: each page is then asked for when it is opened, as
    /// before. AniList only, since the fallbacks have no franchise.
    pub async fn season_headers(&self, id: AnilistId) -> Vec<Media> {
        if crate::demo::is_demo(id) {
            return Vec::new();
        }
        let now = kaeri_store::instant_now();
        let Some(seasons) = franchise::lock(&self.relations).seasons_known(id, now) else {
            return Vec::new();
        };
        let others: Vec<AnilistId> =
            seasons.iter().map(|card| card.id).filter(|season| *season != id).collect();
        let wanted: Vec<AnilistId> = {
            let Ok(mut asking) = self.headers_asking.lock() else { return Vec::new() };
            let relations = franchise::lock(&self.relations);
            let wanted: Vec<AnilistId> = others
                .iter()
                .copied()
                .filter(|season| {
                    relations
                        .header(*season, now)
                        .is_none_or(|(media, at)| !header_serves(at, &media, now))
                        && !self.answered(*season)
                        && !asking.contains(season)
                        && !crate::demo::is_demo(*season)
                })
                .collect();
            asking.extend(wanted.iter().copied());
            wanted
        };
        if !wanted.is_empty() {
            self.preload_season_headers(&wanted).await;
            if let Ok(mut asking) = self.headers_asking.lock() {
                for season in &wanted {
                    asking.remove(season);
                }
            }
        }
        let now = kaeri_store::instant_now();
        let relations = franchise::lock(&self.relations);
        others
            .iter()
            .filter_map(|season| relations.header(*season, now))
            .filter(|(media, at)| header_serves(*at, media, now))
            .map(|(media, at)| as_of(media, now.saturating_duration_since(at)))
            .collect()
    }

    /// The one request of [`Self::season_headers`]: the headers of `ids`, as work for the page
    /// on screen (see [`crate::anilist::on_screen`]): ahead of the background queue, but never
    /// into the share of the limit kept for screens. Kept with the franchise when they come; a
    /// failure asks nothing else, and each page is asked for when it is opened.
    async fn preload_season_headers(&self, ids: &[AnilistId]) {
        let asked = crate::anilist::on_screen(self.anilist.media_headers(ids));
        match self.ask_anilist(asked).await {
            Ok(found) => {
                self.went(FRESH);
                for media in &found {
                    self.remember(media);
                }
                franchise::lock(&self.relations)
                    .learn_headers(&found, kaeri_store::instant_now());
            }
            Err(e) => tracing::debug!(error = %e, "the seasons' headers were not asked"),
        }
    }

    /// Title `id`'s header as [`Self::season_headers`] kept it, with its franchise's seasons, for
    /// its page to show at once while AniList is asked for the rest. `None` when the page itself
    /// answers at once (AniList's answer for it still serves), when no header is kept or one
    /// has aired an episode since, and while its franchise's seasons are not all known.
    pub fn season_header(
        &self,
        id: AnilistId,
    ) -> Option<(Media, Vec<crate::anilist::model::RelationNode>)> {
        if self.answered(id) || crate::demo::is_demo(id) {
            return None;
        }
        let now = kaeri_store::instant_now();
        let relations = franchise::lock(&self.relations);
        let (media, at) = relations.header(id, now)?;
        if !header_serves(at, &media, now) {
            return None;
        }
        let seasons = relations.seasons_known(id, now)?;
        Some((as_of(media, now.saturating_duration_since(at)), seasons))
    }

    /// Whether AniList's answer for title `id`'s page is in and still serves.
    fn answered(&self, id: AnilistId) -> bool {
        let now = kaeri_store::instant_now();
        let following = self.anilist.asks_following();
        self.recent.lock().is_ok_and(|recent| {
            recent
                .titles
                .get(&id)
                .and_then(|flight| flight.get())
                .is_some_and(|answered| answered.serves(now, self.reuse_for, following))
        })
    }

    /// The ask for `id` to join: one under way, or an answer that still serves, or else a
    /// new one. Answers that serve no longer are let go on the way.
    fn flight(&self, id: AnilistId) -> Flight {
        let now = kaeri_store::instant_now();
        let following = self.anilist.asks_following();
        let Ok(mut recent) = self.recent.lock() else { return Flight::default() };
        recent.titles.retain(|_, flight| {
            flight.get().is_none_or(|answered| answered.serves(now, self.reuse_for, following))
        });
        let Recent { titles, lanes } = &mut *recent;
        lanes.retain(|id, _| titles.get(id).is_some_and(|flight| !flight.initialized()));
        Arc::clone(recent.titles.entry(id).or_default())
    }

    /// The class the ask for `id` goes in, raised to the caller's: a page that opens on a title
    /// asked for in the background is not left waiting in the queue.
    fn flight_lane(&self, id: AnilistId) -> crate::anilist::Lane {
        let mine = crate::anilist::priority();
        let Ok(mut recent) = self.recent.lock() else { return crate::anilist::Lane::current() };
        let lane =
            recent.lanes.entry(id).or_insert_with(|| crate::anilist::Lane::new(mine)).clone();
        lane.raise(mine);
        lane
    }

    /// The ladder, for one title. Returns whether AniList itself answered.
    async fn ask_media(&self, id: AnilistId) -> (Result<Media>, bool) {
        // The demo's title is the engine's own: no request leaves for it, and nothing is kept.
        if crate::demo::is_demo(id) {
            return (Ok(crate::demo::media()), true);
        }
        let primary = match self.ask_anilist(self.anilist.media(id)).await {
            Ok(media) => {
                self.went(FRESH);
                self.remember(&media);
                return (Ok(media), true);
            }
            Err(e) if !Self::descends(&e) => return (Err(e.into()), false),
            Err(e) => e,
        };

        let mut tenrai_error = None;
        // Over the limit is no reason to take a thinner record from Tenrai: what is cached
        // stands in, and the page asks AniList again when it is let.
        let patient = matches!(primary, AniListError::RateLimited { .. });
        if let Some(tenrai) = self.tenrai.as_ref().filter(|_| !patient) {
            match self.ask_tenrai(tenrai.media(id)).await {
                Ok(media) => {
                    let mut media = self.with_kept_schedule(media);
                    self.note_tenrai(None);
                    self.fell(TENRAI, &primary);
                    self.remember(&media);
                    // The fallback knows nobody's follows: the page keeps the ones it last had.
                    media.following = self.cached_following(id);
                    return (Ok(media), false);
                }
                Err(e) => {
                    tracing::warn!(error = %e, "tenrai could not answer either");
                    tenrai_error = Some(e.to_string());
                    self.note_tenrai(tenrai_error.clone());
                }
            }
        }
        if let Some(media) = self.recall(id) {
            self.fell(CACHE, &primary);
            return (Ok(media), false);
        }
        (Err(self.exhausted(primary, tenrai_error)), false)
    }

    /// Several titles, in the order asked, with lookups made together sharing one request: the
    /// Continue rail, Home's refresh of it and Up next's probe ask for the same ids within
    /// moments, and cost AniList one request between them. A title nothing can describe is left
    /// out.
    pub async fn media_many(&self, ids: &[AnilistId]) -> Result<Vec<Media>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mine = crate::anilist::priority();
        let mut rx = {
            let Ok(mut many) = self.many.lock() else {
                return self.media_many_direct(ids).await;
            };
            let batch = many.open.get_or_insert_with(|| {
                let (tx, _) = tokio::sync::watch::channel(None);
                let lane = crate::anilist::Lane::new(mine);
                let batch = Batch { ids: Vec::new(), lane, answer: Arc::new(tx) };
                let (me, answer) = (self.clone(), batch.answer.clone());
                tokio::spawn(async move { me.send_batch(answer).await });
                batch
            });
            // One screen's lookup in the batch makes the whole of it a screen's.
            batch.lane.raise(mine);
            for id in ids {
                if !batch.ids.contains(id) {
                    batch.ids.push(*id);
                }
            }
            batch.answer.subscribe()
        };
        let answer = rx.wait_for(|a| a.is_some()).await.ok().and_then(|a| a.clone());
        let Some(answer) = answer else { return self.media_many_direct(ids).await };
        match answer.as_ref() {
            Ok(found) => Ok(ids
                .iter()
                .filter_map(|id| found.iter().find(|m| m.id == *id).cloned())
                .collect()),
            Err(e) => Err(e.clone()),
        }
    }

    /// Send the batch that is open, once it has had [`BATCH_WAIT`] to fill, and say the answer.
    async fn send_batch(&self, answer: Arc<tokio::sync::watch::Sender<Option<BatchAnswer>>>) {
        tokio::time::sleep(BATCH_WAIT).await;
        let batch = self.many.lock().ok().and_then(|mut many| many.open.take());
        let Some(batch) = batch else { return };
        let ask = async {
            let mut found = Vec::new();
            let mut failure = None;
            for chunk in batch.ids.chunks(50) {
                match self.media_many_direct(chunk).await {
                    Ok(list) => found.extend(list),
                    Err(e) => failure = Some(e),
                }
            }
            match failure {
                Some(e) if found.is_empty() => Err(e),
                _ => Ok(found),
            }
        };
        let result = batch.lane.run(ask).await;
        let _ = answer.send(Some(Arc::new(result)));
    }

    /// Several titles, in the order asked. Fallback assembles per title — the cache
    /// first, because these are almost always titles from the caller's own history,
    /// then Tenrai for the gaps. A title nothing can describe is omitted, not invented.
    async fn media_many_direct(&self, ids: &[AnilistId]) -> Result<Vec<Media>> {
        // The demo's title is the engine's own: asked of no one, and put back where it was asked.
        if ids.iter().any(|id| crate::demo::is_demo(*id)) {
            let others: Vec<AnilistId> =
                ids.iter().copied().filter(|id| !crate::demo::is_demo(*id)).collect();
            let mut found = if others.is_empty() {
                Vec::new()
            } else {
                Box::pin(self.media_many_direct(&others)).await.unwrap_or_default()
            };
            let at = ids.iter().position(|id| crate::demo::is_demo(*id)).unwrap_or(0);
            found.insert(at.min(found.len()), crate::demo::media());
            return Ok(found);
        }
        let primary = match self.ask_anilist(self.anilist.media_many(ids)).await {
            Ok(list) => {
                self.went(FRESH);
                for media in &list {
                    self.remember(media);
                }
                return Ok(list);
            }
            Err(e) if !Self::descends(&e) => return Err(e.into()),
            Err(e) => e,
        };
        self.media_many_below(ids, primary).await
    }

    /// The rungs below AniList for [`Self::media_many_direct`], which AniList failed with
    /// `primary`.
    async fn media_many_below(
        &self,
        ids: &[AnilistId],
        primary: AniListError,
    ) -> Result<Vec<Media>> {
        let mut assembled = Vec::with_capacity(ids.len());
        let mut tenrai_error = None;
        let mut rung = CACHE;
        let patient = matches!(primary, AniListError::RateLimited { .. });
        for id in ids {
            if let Some(media) = self.recall(*id) {
                assembled.push(media);
            } else if let Some(tenrai) = self.tenrai.as_ref().filter(|_| !patient) {
                match self.ask_tenrai(tenrai.media(*id)).await {
                    Ok(media) => {
                        let media = self.with_kept_schedule(media);
                        self.remember(&media);
                        rung = TENRAI;
                        assembled.push(media);
                    }
                    Err(e) => tenrai_error = Some(e.to_string()),
                }
            }
        }
        if tenrai_error.is_none() && rung == TENRAI {
            self.note_tenrai(None);
        } else if tenrai_error.is_some() {
            self.note_tenrai(tenrai_error.clone());
        }
        if assembled.is_empty() && !ids.is_empty() {
            return Err(self.exhausted(primary, tenrai_error));
        }
        self.fell(rung, &primary);
        Ok(assembled)
    }

    /// The titles recommended off each of `ids` (at most six), with each one's name. AniList
    /// only: nothing else has recommendations, and absent beats guessed.
    pub async fn recommended_from(
        &self,
        ids: &[AnilistId],
    ) -> Result<Vec<(AnilistId, String, Vec<AnilistId>)>> {
        self.weathered(self.anilist.recommended_from(ids)).await
    }

    /// What one step of Up next asks, in one request where AniList takes it: the titles (as
    /// [`Self::media_many`]), what people who liked each of `from` rated highest (as
    /// [`Self::recommended_from`]), and with `because` the ids of the `each` titles rated highest
    /// off that one. See [`AniList::suggestions`].
    ///
    /// Each part is answered as it would be alone. Refused as a whole (a GraphQL error, such as
    /// one for what the query costs), the parts are asked apart. Failed for any other reason,
    /// each part fails as it would have alone, the titles falling to the cache and Tenrai.
    pub async fn suggestions(
        &self,
        titles: &[AnilistId],
        from: &[AnilistId],
        because: Option<(AnilistId, u32)>,
    ) -> Suggested {
        let from = &from[..from.len().min(crate::anilist::query::RECOMMENDED_FROM)];
        // More than one request holds, or the demo's: the titles are asked as before, beside it.
        let carried = titles.len() <= 50 && !titles.iter().any(|id| crate::demo::is_demo(*id));
        let in_request: &[AnilistId] = if carried { titles } else { &[] };
        let parts = usize::from(!in_request.is_empty())
            + usize::from(!from.is_empty())
            + usize::from(because.is_some());
        if parts < 2 {
            return self.suggestions_apart(titles, from, because).await;
        }
        let alone = async {
            match carried {
                true => None,
                false => Some(self.media_many(titles).await),
            }
        };
        let asked = self.ask_together(self.anilist.suggestions(in_request, from, because));
        let (alone, asked) = tokio::join!(alone, asked);
        match asked {
            Ok(found) => {
                self.went(FRESH);
                for media in &found.titles {
                    self.remember(media);
                }
                Suggested {
                    titles: alone.unwrap_or(Ok(found.titles)),
                    from: (!from.is_empty()).then_some(Ok(found.from)),
                    because: found.because.map(Ok),
                }
            }
            Err(AniListError::Api(e)) => {
                tracing::info!(error = %e, "Up next's lookups were refused together; asking apart");
                let apart = self.suggestions_apart(in_request, from, because).await;
                Suggested { titles: alone.unwrap_or(apart.titles), ..apart }
            }
            Err(e) => {
                let titles = match alone {
                    Some(titles) => titles,
                    None if Self::descends(&e) => {
                        self.media_many_below(titles, e.clone()).await
                    }
                    None => Err(e.clone().into()),
                };
                Suggested {
                    titles,
                    from: (!from.is_empty()).then(|| Err(e.clone().into())),
                    because: because.map(|_| Err(e.into())),
                }
            }
        }
    }

    /// [`Self::suggestions`]' parts, each asked on its own.
    async fn suggestions_apart(
        &self,
        titles: &[AnilistId],
        from: &[AnilistId],
        because: Option<(AnilistId, u32)>,
    ) -> Suggested {
        let titles = self.media_many(titles).await;
        let from = if from.is_empty() { None } else { Some(self.recommended_from(from).await) };
        let because = match because {
            Some((id, each)) => Some(
                self.weathered(self.anilist.suggestions(&[], &[], Some((id, each))))
                    .await
                    .map(|found| found.because.unwrap_or_default()),
            ),
            None => None,
        };
        Suggested { titles, from, because }
    }

    /// [`Self::ask_anilist`] for a request that carries several lookups: a GraphQL error is
    /// AniList refusing this request's shape, not an outage, so the breaker is not told of it
    /// and the caller asks the parts apart.
    async fn ask_together<T>(
        &self,
        call: impl std::future::Future<Output = std::result::Result<T, AniListError>>,
    ) -> std::result::Result<T, AniListError> {
        if let Some(wait) = self.skip("anilist") {
            return Err(AniListError::Network(skipped("anilist", wait)));
        }
        let result = call.await;
        if matches!(result, Err(AniListError::Api(_))) {
            return result;
        }
        self.ask_anilist(std::future::ready(result)).await
    }

    /// One page of a search for `term` with `filter`, or a browse when `term` is empty.
    /// Tenrai applies what MAL can express; the rest is named in [`Found::unapplied`], not
    /// faked.
    pub async fn find(
        &self,
        term: &str,
        filter: &BrowseFilter,
        page: u32,
        per_page: u32,
    ) -> Result<Found> {
        let primary =
            match self.ask_anilist(self.anilist.browse(term, filter, page, per_page)).await {
                Ok(found) => {
                    self.went(FRESH);
                    self.remember_page(&found);
                    return Ok(Found { page: found, unapplied: Vec::new() });
                }
                Err(e) if !Self::descends(&e) => return Err(e.into()),
                Err(e) => e,
            };

        let mut tenrai_error = None;
        if let Some(tenrai) = &self.tenrai {
            match self
                .ask_tenrai(self.find_on_tenrai(tenrai, term, filter, page, per_page))
                .await
            {
                Ok(mut found) => {
                    let items = std::mem::take(&mut found.page.items);
                    found.page.items =
                        items.into_iter().map(|media| self.with_kept_schedule(media)).collect();
                    self.note_tenrai(None);
                    self.fell(TENRAI, &primary);
                    self.remember_page(&found.page);
                    return Ok(found);
                }
                Err(e) => {
                    tracing::warn!(error = %e, "tenrai search failed too");
                    tenrai_error = Some(e.to_string());
                    self.note_tenrai(tenrai_error.clone());
                }
            }
        }
        // No cache rung for discovery: a stale search result claims titles exist that
        // may not match the query today, and this screen is where people expect fresh.
        Err(self.exhausted(primary, tenrai_error))
    }

    /// A season with nothing typed goes to Tenrai's season endpoint, which takes no filters,
    /// so genres, formats and statuses are applied to its answer here: fewer rows, never
    /// wrong rows. Anything else is Tenrai's search.
    async fn find_on_tenrai(
        &self,
        tenrai: &Tenrai,
        term: &str,
        filter: &BrowseFilter,
        page: u32,
        per_page: u32,
    ) -> std::result::Result<Found, TenraiError> {
        let (Some(season), Some(year), true) = (
            filter.season.as_deref().and_then(Season::parse),
            filter.year,
            term.trim().is_empty(),
        ) else {
            let found = tenrai.search(term, filter, page, per_page).await?;
            return Ok(Found { page: found, unapplied: crate::tenrai::unapplied(filter) });
        };
        let mut found = tenrai.seasonal(season, year as u16, page, per_page).await?;
        let wire = |value: Option<serde_json::Value>| {
            value.and_then(|v| v.as_str().map(str::to_owned))
        };
        found.items.retain(|media| {
            filter.genres.iter().all(|g| media.genres.contains(g))
                && !filter.genres_excluded.iter().any(|g| media.genres.contains(g))
                // By AniList's name for the format, which the filter carries: the enum's
                // name upper-cased is `TVSHORT`, not `TV_SHORT`.
                && (filter.formats.is_empty()
                    || wire(media.format.and_then(|m| serde_json::to_value(m).ok()))
                        .is_some_and(|f| filter.formats.contains(&f)))
                && (filter.statuses.is_empty()
                    || wire(media.status.and_then(|m| serde_json::to_value(m).ok()))
                        .is_some_and(|s| filter.statuses.contains(&s)))
        });
        let applied = BrowseFilter {
            season: None,
            formats: Vec::new(),
            statuses: Vec::new(),
            year: None,
            ..filter.clone()
        };
        let mut unapplied = crate::tenrai::unapplied(&applied);
        unapplied.retain(|what| *what != "some genres");
        Ok(Found { page: found, unapplied })
    }

    /// [`Self::find`], without saying what was left out.
    pub async fn search(
        &self,
        term: &str,
        filter: &BrowseFilter,
        page: u32,
        per_page: u32,
    ) -> Result<Page<Media>> {
        Ok(self.find(term, filter, page, per_page).await?.page)
    }

    /// The first page of several browses in one request: Search's rails. AniList only, as
    /// rails are a nicety and Tenrai's budget is better spent on what was asked for.
    pub async fn browse_many(
        &self,
        browses: &[(&str, &BrowseFilter)],
        per_page: u32,
    ) -> Result<Vec<Page<Media>>> {
        let pages = self.weathered(self.anilist.browse_many(browses, 1, per_page)).await?;
        for page in &pages {
            self.remember_page(page);
        }
        Ok(pages)
    }

    /// Several browses in one request, each its own page of its own size: see
    /// [`AniList::browse_pages`].
    pub async fn browse_pages(
        &self,
        browses: &[(&str, &BrowseFilter, u32, u32)],
    ) -> Result<Vec<Page<Media>>> {
        let pages = self.weathered(self.anilist.browse_pages(browses)).await?;
        for page in &pages {
            self.remember_page(page);
        }
        Ok(pages)
    }

    /// What was trending over the last `days` days (7 or 30; anything else is the week), most
    /// first, summed from AniList's daily figures. See [`AniList::trending_week`].
    pub async fn trending_over(
        &self,
        days: i64,
        now: i64,
    ) -> std::result::Result<Vec<Media>, AniListError> {
        let from = now - days * 86_400;
        let media = if days > 7 {
            self.ask_anilist(self.anilist.trending_month(from)).await?
        } else {
            self.ask_anilist(self.anilist.trending_week(from)).await?
        };
        for media in &media {
            self.remember(media);
        }
        Ok(media)
    }

    /// How many titles `filter` matches, `None` when AniList did not say: see
    /// [`AniList::browse_total`].
    pub async fn browse_total(
        &self,
        filter: &BrowseFilter,
    ) -> std::result::Result<Option<u32>, AniListError> {
        self.ask_anilist(self.anilist.browse_total(filter)).await
    }

    /// What the cache holds of `ids`, in that order, asking nobody: titles a screen showed
    /// before, to show again at once while a fresh answer is on its way.
    pub fn cached(&self, ids: &[AnilistId]) -> Vec<Media> {
        ids.iter().filter_map(|id| self.recall(*id)).collect()
    }

    /// The genres, tags and streaming sites the filters choose from. AniList only.
    pub async fn facets(&self) -> Result<Facets> {
        self.weathered(self.anilist.facets()).await
    }

    /// The calendar. AniList only: Tenrai publishes broadcast weekdays, not timestamps,
    /// and a wrong countdown is worse than a missing calendar.
    pub async fn airing_between(
        &self,
        from: i64,
        to: i64,
        page: u32,
        per_page: u32,
    ) -> Result<Page<AiringEntry>> {
        self.weathered(self.anilist.airing_between(from, to, page, per_page)).await
    }

    /// Several pages of the calendar, in one request where AniList takes it (see
    /// [`AniList::airing_pages`]), each answered as it would be alone, in the order asked.
    /// Refused as a whole, the pages are asked one by one.
    pub async fn airing_pages(&self, pages: &[AiringPage]) -> Vec<Result<Page<AiringEntry>>> {
        if let [page] = pages {
            let one = self.airing_between_sorted(
                page.from,
                page.to,
                page.page,
                page.per_page,
                page.newest_first,
            );
            return vec![one.await];
        }
        match self.ask_together(self.anilist.airing_pages(pages)).await {
            Ok(found) => found.into_iter().map(Ok).collect(),
            Err(AniListError::Api(e)) => {
                tracing::info!(error = %e, "the calendar's pages were refused together");
                let mut found: Vec<Result<Page<AiringEntry>>> = Vec::with_capacity(pages.len());
                for p in pages {
                    // A page refused on its own too says the trouble is not the request's size:
                    // the pages after it are given the same answer, not asked into a failing
                    // service one by one.
                    if let Some(Err(e)) = found.last() {
                        found.push(Err(e.clone()));
                        continue;
                    }
                    let one = self.airing_between_sorted(
                        p.from,
                        p.to,
                        p.page,
                        p.per_page,
                        p.newest_first,
                    );
                    found.push(one.await);
                }
                found
            }
            Err(e) => pages.iter().map(|_| Err(e.clone().into())).collect(),
        }
    }

    /// The same window, with the sort direction chosen by the caller.
    pub async fn airing_between_sorted(
        &self,
        from: i64,
        to: i64,
        page: u32,
        per_page: u32,
        newest_first: bool,
    ) -> Result<Page<AiringEntry>> {
        self.weathered(self.anilist.airing_between_sorted(
            from,
            to,
            page,
            per_page,
            newest_first,
        ))
        .await
    }

    /// When each title last aired. AniList only — nothing else knows; absent beats guessed.
    pub async fn last_aired(&self, ids: &[AnilistId]) -> Result<Vec<LastAired>> {
        self.weathered(self.anilist.last_aired(ids)).await
    }

    /// [`Self::last_aired`] for titles whose next broadcast is at `(id, next)`: an answer is kept
    /// in memory until that broadcast, since nothing can have aired before it, and only the
    /// titles without a kept answer are asked for, in one request as background work. The kept
    /// answers come back with the new ones, and if the request fails, alone with the error.
    pub async fn last_aired_kept(
        &self,
        titles: &[(AnilistId, i64)],
        now: i64,
    ) -> (Vec<LastAired>, Option<MetaError>) {
        let (mut found, missing): (Vec<LastAired>, Vec<AnilistId>) = {
            let aired = self.aired.lock().map(|a| a.clone()).unwrap_or_default();
            let mut found = Vec::new();
            let mut missing = Vec::new();
            for (id, _) in titles {
                match aired.get(id) {
                    Some((row, until)) if now < *until => found.push(*row),
                    _ => missing.push(*id),
                }
            }
            (found, missing)
        };
        if missing.is_empty() {
            return (found, None);
        }
        match crate::anilist::in_background(self.last_aired(&missing)).await {
            Ok(rows) => {
                if let Ok(mut aired) = self.aired.lock() {
                    for row in &rows {
                        if let Some((_, next)) =
                            titles.iter().find(|(id, _)| *id == row.media_id)
                        {
                            aired.insert(row.media_id, (*row, *next));
                        }
                    }
                }
                found.extend(rows);
                (found, None)
            }
            Err(e) => (found, Some(e)),
        }
    }

    /// What aired for the titles followed, after `from` and before `to`: the new-episode check.
    /// AniList only, as the calendar is: a notification for an episode that has not aired is
    /// worse than one a check later.
    pub async fn aired_since(
        &self,
        ids: &[AnilistId],
        from: i64,
        to: i64,
    ) -> Result<Page<AiringEntry>> {
        self.weathered(self.anilist.aired_since(ids, from, to)).await
    }

    /// A passthrough still reports the weather — a calendar failure is the same outage the
    /// Providers screen should be able to explain — and still skips a source that is
    /// resting, so the calendar and the broadcast lines fail at once rather than after a
    /// timeout each.
    async fn weathered<T>(
        &self,
        call: impl std::future::Future<Output = std::result::Result<T, AniListError>>,
    ) -> Result<T> {
        self.ask_anilist(call).await.map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fallback's format filter compares against the filter's value, which is AniList's
    /// name for the format. The enum's own name upper-cased is `TVSHORT`, which matched nothing.
    #[test]
    fn a_format_compares_by_the_name_the_filter_uses() {
        let wire = serde_json::to_value(kaeri_core::media::MediaFormat::TvShort).ok();
        assert_eq!(wire, Some(serde_json::Value::from("TV_SHORT")));
    }

    #[test]
    fn health_starts_on_the_ground_floor_with_everything_in_its_place() {
        let store = Store::open_in_memory().unwrap();
        let http =
            kaeri_net::HttpClient::new(&kaeri_core::config::NetworkConfig::default()).unwrap();
        let anilist = AniList::new(http.clone(), 30);
        let meta =
            Meta::new(anilist, Some(crate::tenrai::Tenrai::new(http, store.clone())), store);

        let rows = meta.health();
        assert_eq!(rows.len(), 3);
        assert_eq!((rows[0].source, rows[0].state, rows[0].active), ("anilist", "live", true));
        assert_eq!(
            (rows[1].source, rows[1].state, rows[1].active),
            ("tenrai", "standby", false)
        );
        assert_eq!((rows[2].source, rows[2].state, rows[2].active), ("cache", "ready", false));
        assert_eq!(rows[2].detail.as_deref(), Some("0 titles"));
        assert!(rows.iter().all(|r| r.healthy));
    }

    #[test]
    fn a_disabled_fallback_says_so_instead_of_looking_broken() {
        let store = Store::open_in_memory().unwrap();
        let http =
            kaeri_net::HttpClient::new(&kaeri_core::config::NetworkConfig::default()).unwrap();
        let meta = Meta::new(AniList::new(http, 30), None, store);
        let tenrai = &meta.health()[1];
        assert_eq!(tenrai.state, "off");
        assert!(tenrai.healthy, "off by choice is not unhealthy");
        assert_eq!(tenrai.detail.as_deref(), Some("meta.fallback = false"));
    }

    #[test]
    fn a_full_ladder_failure_names_every_rung() {
        // The error names every rung, so it never reads like the fallback not existing.
        let store = Store::open_in_memory().unwrap();
        let http =
            kaeri_net::HttpClient::new(&kaeri_core::config::NetworkConfig::default()).unwrap();
        let meta = Meta::new(
            AniList::new(http.clone(), 30),
            Some(crate::tenrai::Tenrai::new(http, store.clone())),
            store,
        );
        let error = meta.exhausted(
            AniListError::Network("timed out".into()),
            Some("504 gateway timeout".into()),
        );
        let text = error.to_string();
        assert!(text.contains("timed out"), "got {text:?}");
        assert!(text.contains("tenrai"), "got {text:?}");
        assert!(text.contains("504"), "got {text:?}");
        assert!(text.contains("cached"), "got {text:?}");
    }

    fn meta() -> Meta {
        let store = Store::open_in_memory().unwrap();
        let http =
            kaeri_net::HttpClient::new(&kaeri_core::config::NetworkConfig::default()).unwrap();
        Meta::new(
            AniList::new(http.clone(), 30),
            Some(crate::tenrai::Tenrai::new(http, store.clone())),
            store,
        )
    }

    /// A list's answer asks for no streaming listings: written over a page's answer, it leaves
    /// the stills that page brought in the cache, and takes everything else of its own.
    #[test]
    fn a_list_answer_keeps_the_listings_a_fuller_answer_cached() {
        let meta = meta();
        let media = |fields: serde_json::Value| -> Media {
            let mut wire = serde_json::json!({ "id": 900_005, "episodes": 12 });
            wire.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
            serde_json::from_value(wire).unwrap()
        };
        let listing = serde_json::json!([{
            "title": "Episode 1 - The Lantern",
            "url": "https://watch.example/1",
            "site": "Hikari Library",
            "thumbnail": "https://img.example/ep/900005/1.jpg",
        }]);
        meta.remember(&media(serde_json::json!({ "streamingEpisodes": listing })));
        meta.remember(&media(serde_json::json!({ "averageScore": 81 })));

        let [cached] = meta.cached(&[AnilistId::new(900_005)]).try_into().unwrap();
        assert_eq!(cached.average_score, Some(81), "the list's own fields are written");
        assert_eq!(
            cached.episode_thumbnails().get(&1).map(String::as_str),
            Some("https://img.example/ep/900005/1.jpg"),
        );

        // A fuller answer's own listings replace them.
        let newer = serde_json::json!([{
            "title": "Episode 1 - The Lantern",
            "thumbnail": "https://img.example/ep/900005/1b.jpg",
        }]);
        meta.remember(&media(serde_json::json!({ "streamingEpisodes": newer })));
        let [cached] = meta.cached(&[AnilistId::new(900_005)]).try_into().unwrap();
        assert_eq!(
            cached.episode_thumbnails().get(&1).map(String::as_str),
            Some("https://img.example/ep/900005/1b.jpg"),
        );
    }

    /// E21: Tenrai's answer has no schedule. Taken while AniList is down, it carries the one
    /// AniList last gave, in what it answers and in the cache, so an episode not out yet stays
    /// ruled out and the next look still has it.
    #[test]
    fn a_fallback_answer_keeps_the_last_schedule_anilist_gave() {
        let meta = meta();
        let now = kaeri_store::now();
        let title = |fields: serde_json::Value| -> Media {
            let mut wire =
                serde_json::json!({ "id": 900_007, "status": "RELEASING", "episodes": 12 });
            wire.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
            serde_json::from_value(wire).unwrap()
        };
        let next = |episode: u32, at: i64| serde_json::json!({ "episode": episode, "airingAt": at, "timeUntilAiring": at - now });
        meta.remember(&title(serde_json::json!({
            "nextAiringEpisode": next(6, now + 86_400),
            "aired": [{ "episode": 5, "airingAt": now - 518_400 }],
        })));

        let answered = meta.with_kept_schedule(title(serde_json::json!({})));
        assert_eq!(answered.next_airing_episode.map(|next| next.episode), Some(6));
        assert_eq!(answered.air_times().get(&5), Some(&(now - 518_400)));
        meta.remember(&answered);
        let [cached] = meta.cached(&[AnilistId::new(900_007)]).try_into().unwrap();
        assert_eq!(cached.next_airing_episode.map(|next| next.episode), Some(6));

        // An answer with a schedule of its own keeps it.
        let moved = title(serde_json::json!({ "nextAiringEpisode": next(7, now + 3_600) }));
        let answered = meta.with_kept_schedule(moved);
        assert_eq!(answered.next_airing_episode.map(|next| next.episode), Some(7));
        assert!(answered.aired.is_empty());
    }

    #[test]
    fn a_breaker_opens_after_repeated_failures_and_probes_after_the_cooldown() {
        let start = Instant::now();
        let mut breaker = Breaker::default();
        for _ in 0..BREAKER_THRESHOLD - 1 {
            breaker.failed(start);
            assert!(breaker.allows(start), "a failure or two is not an outage");
        }
        breaker.failed(start);
        assert!(!breaker.allows(start), "skipped once it keeps failing");
        assert_eq!(breaker.resting_for(start), Some(BREAKER_COOLDOWN));

        // After the cooldown one probe goes through, and the rest keep skipping meanwhile.
        let later = start + BREAKER_COOLDOWN;
        assert!(breaker.allows(later));
        assert!(!breaker.allows(later), "only one probe at a time");

        // A failed probe rests twice as long; an answer closes it.
        breaker.failed(later);
        assert_eq!(breaker.resting_for(later), Some(BREAKER_COOLDOWN * 2));
        breaker.answered();
        assert!(breaker.allows(later));
        assert_eq!(breaker.resting_for(later), None);
    }

    /// A title whose next episode airs `in_secs` from when it was asked for.
    fn airing(in_secs: i64) -> Media {
        serde_json::from_value(serde_json::json!({
            "id": 154_587,
            "nextAiringEpisode": { "episode": 6, "airingAt": 1_000 + in_secs, "timeUntilAiring": in_secs },
        }))
        .unwrap()
    }

    #[test]
    fn an_answer_serves_for_its_minutes_and_not_past_a_broadcast() {
        let at = Instant::now();
        let answered =
            |media: Media, fresh| Answered { at, outcome: Ok(media), fresh, following: false };
        let minute = Duration::from_secs(60);

        let hour_away = answered(airing(3_600), true);
        assert!(hour_away.serves(at + minute, REUSE_FOR, false));
        assert!(!hour_away.serves(at + REUSE_FOR, REUSE_FOR, false), "only for so long");
        assert!(
            !hour_away.serves(at, Duration::ZERO, false),
            "and not at all with no time to serve"
        );
        // The countdown runs on from the answer.
        let later = hour_away.as_of(at + minute).unwrap();
        assert_eq!(later.next_airing_episode.unwrap().time_until_airing, 3_540);

        // An episode that airs in the meantime ends it: the next one is another answer.
        let soon = answered(airing(90), true);
        assert!(soon.serves(at + minute, REUSE_FOR, false));
        assert!(!soon.serves(at + Duration::from_secs(90), REUSE_FOR, false));

        // The fallback's answers, and failures, are asked again.
        assert!(!answered(airing(3_600), false).serves(at, REUSE_FOR, false));
        let failed = Answered {
            at,
            outcome: Err(MetaError::Anilist(AniListError::NotFound)),
            fresh: true,
            following: false,
        };
        assert!(!failed.serves(at, REUSE_FOR, false));

        // A sign-in or a sign-out is another answer: the people the viewer follows come with one
        // and must not outlast the other.
        assert!(!hour_away.serves(at, REUSE_FOR, true), "not after a sign-in");
        let signed_in = Answered { following: true, ..answered(airing(3_600), true) };
        assert!(signed_in.serves(at, REUSE_FOR, true));
        assert!(!signed_in.serves(at, REUSE_FOR, false), "nor after a sign-out");
    }

    #[test]
    fn a_breaker_rests_no_longer_than_its_ceiling() {
        let now = Instant::now();
        let mut breaker = Breaker::default();
        for _ in 0..40 {
            breaker.failed(now);
        }
        assert_eq!(breaker.cooldown(), BREAKER_MAX);
    }

    #[tokio::test]
    async fn a_resting_anilist_is_not_asked_and_says_why_on_the_providers_screen() {
        // With the network hanging every view waited out AniList's timeout before the
        // fallback was even tried. A resting source is skipped without a request: the call
        // below would panic if it were polled.
        let meta = meta();
        meta.note_anilist(Some("network: timed out".into()));
        for _ in 0..BREAKER_THRESHOLD {
            meta.trip("anilist");
        }

        let answer: std::result::Result<(), _> =
            meta.ask_anilist(async { panic!("a resting source was asked") }).await;
        let Err(AniListError::Network(message)) = answer else { panic!("not skipped") };
        assert!(message.contains("next try in"), "{message}");

        let row = &meta.health()[0];
        assert_eq!(row.state, "backing off");
        assert!(!row.healthy);
        let detail = row.detail.as_deref().unwrap_or_default();
        assert!(detail.contains("timed out"), "the cause survives the skip: {detail}");
        // A deadline, not a countdown: one formatted here froze on an idle screen.
        let retry = row.retry_at.expect("a resting source says when it is tried again");
        let ahead = retry.duration_since(std::time::SystemTime::now()).unwrap_or_default();
        assert!(ahead > Duration::ZERO && ahead <= BREAKER_COOLDOWN, "{ahead:?}");

        // The calendar and the broadcast lines skip too, rather than each waiting it out.
        assert!(meta.last_aired(&[AnilistId::new(1)]).await.is_err());
    }

    #[tokio::test]
    async fn an_answer_closes_the_breaker_and_clears_the_weather() {
        let meta = meta();
        meta.trip("anilist");
        meta.trip("anilist");
        let found: std::result::Result<(), _> =
            meta.ask_anilist(async { Err(AniListError::NotFound) }).await;
        assert!(found.is_err());
        // Not-found is an answer, so the count starts over.
        meta.trip("anilist");
        assert!(meta.skip("anilist").is_none());

        let ok = meta.ask_anilist(async { Ok::<_, AniListError>(1) }).await;
        assert_eq!(ok.unwrap(), 1);
        assert_eq!(meta.health()[0].state, "live");
    }

    #[tokio::test]
    async fn a_resting_tenrai_is_skipped_too() {
        let meta = meta();
        for _ in 0..BREAKER_THRESHOLD {
            meta.trip("tenrai");
        }
        let answer: std::result::Result<(), _> =
            meta.ask_tenrai(async { panic!("a resting source was asked") }).await;
        assert!(matches!(answer, Err(TenraiError::Network(_))));
        assert_eq!(meta.health()[1].state, "backing off");

        // The skip, noted by a caller, does not replace the cause.
        meta.note_tenrai(Some("network: tenrai skipped".into()));
        let row = &meta.health()[1];
        assert_eq!(row.detail.as_deref(), Some("failing"));
        assert!(row.retry_at.is_some());
    }

    #[tokio::test]
    async fn a_rate_limit_never_trips_the_breaker() {
        let store = Store::open_in_memory().unwrap();
        let http =
            kaeri_net::HttpClient::new(&kaeri_core::config::NetworkConfig::default()).unwrap();
        let meta = Meta::new(AniList::new(http, 30), None, store);
        for _ in 0..BREAKER_THRESHOLD * 3 {
            let answer = meta
                .ask_anilist(async {
                    Err::<(), _>(AniListError::RateLimited { retry_in_secs: 5 })
                })
                .await;
            assert!(matches!(answer, Err(AniListError::RateLimited { .. })));
        }
        assert!(meta.skip("anilist").is_none(), "AniList is still asked after many refusals");
        assert!(meta.health()[0].healthy, "{:?}", meta.health()[0]);
    }

    #[test]
    fn only_service_failures_descend_the_ladder() {
        // Not-found is an answer about the title; re-asking Tenrai would second-guess it.
        assert!(Meta::descends(&AniListError::Network("timed out".into())));
        assert!(Meta::descends(&AniListError::Api("internal error".into())));
        assert!(Meta::descends(&AniListError::Decode("shape changed".into())));
        assert!(Meta::descends(&AniListError::Server { status: 502, message: String::new() }));
        assert!(!Meta::descends(&AniListError::NotFound));
        assert!(!Meta::descends(&AniListError::Unauthenticated));
    }

    #[test]
    fn only_a_down_anilist_is_an_outage() {
        assert!(Meta::outage(&AniListError::Network("timed out".into())));
        assert!(Meta::outage(&AniListError::Server { status: 503, message: String::new() }));
        assert!(Meta::outage(&AniListError::Decode("a gateway's page".into())));
        // Answers from a live AniList: what is kept stands in, and nothing claims it is down.
        assert!(!Meta::outage(&AniListError::Api("Max query complexity exceeded".into())));
        assert!(!Meta::outage(&AniListError::RateLimited { retry_in_secs: 30 }));
        assert!(!Meta::outage(&AniListError::NotFound));
    }

    #[tokio::test]
    async fn graphql_refusing_a_request_never_trips_the_breaker() {
        let meta = meta();
        for _ in 0..BREAKER_THRESHOLD * 3 {
            let answer = meta
                .ask_anilist(async { Err::<(), _>(AniListError::Api("Validation".into())) })
                .await;
            assert!(matches!(answer, Err(AniListError::Api(_))));
        }
        assert!(meta.skip("anilist").is_none(), "AniList is still asked after many refusals");
        assert!(meta.health()[0].healthy, "{:?}", meta.health()[0]);
    }

    #[test]
    fn a_fall_for_an_answer_from_anilist_says_nothing() {
        let meta = meta();
        meta.fell(CACHE, &AniListError::RateLimited { retry_in_secs: 5 });
        meta.fell(TENRAI, &AniListError::Api("Validation".into()));
        assert_eq!(meta.take_notice(), None);
        meta.fell(CACHE, &AniListError::Network("timed out".into()));
        assert_eq!(meta.take_notice().as_deref(), Some(CACHED_NOTICE));
    }
}
