//! Finding what an episode plays from: its streams, and the context its playback records
//! history against. And the releases an episode can be played from, for the user to pick.

use kaeri_core::ids::AnilistId;
use kaeri_meta::Meta;
use kaeri_model::StoreMsg;
use kaeri_model::starting::{
    ListingMiss, ListingState, MissedListing, SourceHold, SourceListing, StartStep,
};
use kaeri_model::{Cause, Msg};
use kaeri_model::{event::Event, notice::Notice, room::NoSourceWhy};
use kaeri_providers::{ProviderRegistry, walk};
use kaeri_store::Store;

use crate::{
    jobs::JobGuard, now_epoch, outbox::Outbox, playback, playback::starting::Starting,
    services::Services, state::EngineState,
};

/// What a lookup says when there is no source to ask.
pub(crate) fn no_sources() -> Cause {
    Cause::NoSources
}

/// A reason as the toast or the dialog says it.
pub(crate) fn explained(cause: Cause) -> Msg {
    Msg::NoticeReason { reason: cause }
}

/// Why `episode` of `media` cannot be played yet, when its schedule says it has not aired.
///
/// Asked for, every source would be tried in turn for an episode none of them can have, and
/// the play would fail in the end as a missing one. Only an episode the schedule rules out: one
/// whose own broadcast is still ahead, said by its own time, or, past the broadcasts the title
/// carries, one after the next to air while that is still ahead. A label that is not a number,
/// or a title with no schedule, is looked up as ever.
pub(crate) fn not_aired(media: &kaeri_meta::Media, episode: &str) -> Option<Msg> {
    not_aired_in(media, episode, &jiff::tz::TimeZone::system())
}

/// [`not_aired`], saying the time in `zone`.
fn not_aired_in(
    media: &kaeri_meta::Media,
    episode: &str,
    zone: &jiff::tz::TimeZone,
) -> Option<Msg> {
    let number: u32 = episode.trim().parse().ok()?;
    let next = media.next_airing_episode.as_ref();
    // Now as the answer had it, so what is ahead and the day it falls on are counted by the
    // clock its countdown was; a title with nothing to come has only the wall clock.
    let now = next.map_or_else(now_epoch, |next| next.airing_at - next.time_until_airing);
    match media.air_times().get(&number) {
        Some(&at) if at > now => Some(Msg::NoticeNotAired {
            episode: i64::from(number),
            when: airs_when(at, now, zone)?,
        }),
        Some(_) => None,
        // Not among the broadcasts the title carries: ruled out only by coming after the next.
        None => {
            let next =
                next.filter(|next| next.time_until_airing > 0 && number > next.episode)?;
            let when = airs_when(next.airing_at, now, zone)?;
            Some(Msg::NoticeNotAiredYet {
                episode: i64::from(number),
                next: i64::from(next.episode),
                when,
            })
        }
    }
}

/// Why a play found nothing to play, as the lookup decided it: its kind, for a party's
/// no-source dialog to offer what fits, and its words, for a toast or the terminal.
#[derive(Debug, Clone, PartialEq)]
pub struct Unplayable {
    pub why: NoSourceWhy,
    pub text: Msg,
    /// The ids of the sources asked that gave no real answer: failed, took too long or skipped.
    /// A source held back was never asked and is not among them. What a new start of the same
    /// episode gives a fresh chance.
    pub unreached: Vec<String>,
}

impl Unplayable {
    /// The device stayed offline while the start waited for a connection.
    pub(crate) fn no_connection() -> Self {
        Self::of(NoSourceWhy::NoConnection, explained(Cause::NoConnection))
    }

    /// No source is set up to ask: [`no_sources`].
    pub(crate) fn no_sources() -> Self {
        Self::of(NoSourceWhy::NoSources, explained(no_sources()))
    }

    /// The schedule rules the episode out: [`not_aired`]'s words.
    pub(crate) fn not_aired(text: Msg) -> Self {
        Self::of(NoSourceWhy::NotAired, text)
    }

    fn of(why: NoSourceWhy, text: Msg) -> Self {
        Self { why, text, unreached: Vec::new() }
    }
}

/// The title couldn't be looked up. AniList unreachable or slow, or its own trouble, is the
/// network's failure, said in Kaeri's words with Try again first; any other answer (the title
/// isn't there, a refusal) is said as AniList gave it.
fn lookup_failed(error: &kaeri_meta::source::MetaError) -> Unplayable {
    use kaeri_meta::{AniListError as E, source::MetaError};
    let anilist = match error {
        MetaError::Anilist(e) | MetaError::Exhausted { anilist: e, .. } => e,
    };
    let network = |cause| Unplayable::of(NoSourceWhy::NoConnection, explained(cause));
    match anilist {
        E::Network(_) => network(Cause::TitleLookupUnreachable),
        E::Server { .. } | E::Decode(_) | E::RateLimited { .. } => {
            network(Cause::TitleLookupTrouble)
        }
        E::Api(_) | E::NotFound | E::Unauthenticated => {
            Cause::verbatim(error.to_string()).into()
        }
    }
}

/// Any other failure: the sources were asked, and none of them played it.
impl From<Cause> for Unplayable {
    fn from(cause: Cause) -> Self {
        Self::of(NoSourceWhy::NotFound, explained(cause))
    }
}

impl std::fmt::Display for Unplayable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.text)
    }
}

impl std::error::Error for Unplayable {}

/// When a broadcast at `at` is, as someone in `zone` says it at `now`: today, tomorrow, in so
/// many days within the week, and on its date after.
fn airs_when(at: i64, now: i64, zone: &jiff::tz::TimeZone) -> Option<Cause> {
    let at = jiff::Timestamp::from_second(at).ok()?.to_zoned(zone.clone());
    let today = jiff::Timestamp::from_second(now).ok()?.to_zoned(zone.clone()).date();
    let days = today.until(at.date()).ok()?.get_days();
    let time = at.strftime("%H:%M").to_string();
    Some(match days {
        ..=0 => Cause::AirsToday { time },
        1 => Cause::AirsTomorrow { time },
        2..=6 => Cause::AirsInDays { days: i64::from(days), time },
        _ => Cause::AirsOnDate { date: at.strftime("%Y-%m-%d").to_string(), time },
    })
}

/// An episode's streams and playback context, as resolution produces them.
pub type Resolved = (Vec<kaeri_core::stream::Stream>, playback::PlaybackContext);

/// What a play names in place of the resolution ladder's choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    /// The release the user picked in the Sources overlay.
    Release { provider_id: String, source_id: String },
    /// A magnet link the viewer opened and confirmed as this episode: it plays through torrent
    /// playback, and no source is asked. See [`crate::opened`].
    Link(String),
    /// A magnet link the viewer opened, played with nothing recorded and named `name`. Its
    /// playback goes by [`kaeri_model::opened::UNTRACKED`] in place of a title.
    Untracked { link: String, name: String },
}

impl Pick {
    /// Whether the play records nothing.
    pub fn untracked(pick: Option<&Pick>) -> bool {
        matches!(pick, Some(Pick::Untracked { .. }))
    }

    /// The opened link a play names, if it names one.
    fn link(&self) -> Option<&str> {
        match self {
            Pick::Link(link) | Pick::Untracked { link, .. } => Some(link),
            Pick::Release { .. } => None,
        }
    }
}

/// The stream an opened link plays from, through torrent playback.
async fn opened_stream(
    registry: &ProviderRegistry,
    link: &str,
    episode: &str,
) -> std::result::Result<Vec<kaeri_core::stream::Stream>, kaeri_core::error::ProviderError> {
    use kaeri_core::stream::{Stream, StreamKind};
    let named = Stream {
        provider_id: crate::opened::PROVIDER.into(),
        ..Stream::new(link, StreamKind::Torrent)
    };
    Ok(vec![registry.torrents().start(&named, episode).await?])
}

/// Why an opened link could not start: torrent playback off, or the torrent itself failing.
fn link_failed(error: kaeri_core::error::ProviderError) -> Unplayable {
    match error {
        kaeri_core::error::ProviderError::Unavailable(_) => {
            Unplayable::of(NoSourceWhy::NotFound, Msg::Store(StoreMsg::TorrentLinkPlaybackOff))
        }
        e => Cause::ReleaseFailed { detail: e.to_string() }.into(),
    }
}

/// How long a play waits for its sources to give it a stream, all told.
const RESOLVE_WAIT: std::time::Duration = std::time::Duration::from_secs(
    kaeri_providers::torrent::session::METADATA_WAIT.as_secs() + 30,
);

/// Everything needed before mpv can be spawned: a stream, and the context history needs.
#[allow(clippy::too_many_arguments, clippy::result_large_err)]
pub async fn resolve_for_playback(
    meta: &Meta,
    store: &Store,
    registry: &ProviderRegistry,
    id: kaeri_core::ids::AnilistId,
    episode: &str,
    pick: Option<Pick>,
    playback: &kaeri_core::config::PlaybackConfig,
    job: Option<&JobGuard>,
    starting: Option<&Starting>,
) -> std::result::Result<(Vec<kaeri_core::stream::Stream>, playback::PlaybackContext), Unplayable>
{
    // The step under way, on the job when there is one; with none, as the command line plays,
    // only the log has it.
    let step = |text: Msg| match job {
        Some(job) => job.note(text, None),
        None => tracing::info!(step = %text.english(), "playback"),
    };
    // The same steps for the starting screen, which Android, TV and Windows read in place of the
    // job's notes.
    let say = |step: kaeri_model::starting::StartStep, line: Msg| {
        if let Some(starting) = starting {
            starting.step(step, Some(line));
        }
    };
    let watch = || starting.map(Starting::watch).unwrap_or_default();
    let began = std::time::Instant::now();
    tracing::info!(
        %id, episode, sources = ?registry.ids(), usable = ?registry.usable_ids(), picked = pick.is_some(),
        "resolving a play"
    );
    if let Some(Pick::Untracked { link, name }) = &pick {
        step(Msg::StatusSearchingSources { episode: episode.to_owned() });
        let streams = walk::asking(&watch(), None, opened_stream(registry, link, episode))
            .await
            .map_err(link_failed)?;
        return Ok((streams, untracked_context(name, episode, playback)));
    }
    // An opened link needs no source: it plays through torrent playback.
    let opened = pick.as_ref().and_then(Pick::link).is_some();
    if !opened && registry.is_empty() && !registry.is_arriving() {
        tracing::warn!("no sources to resolve against");
        return Err(Unplayable::no_sources());
    }
    // Phase-labelled, because the wait between Enter and mpv is where every tool in
    // this category earns its "is it frozen?" issues. The status line names the rung
    // being climbed; the eyecatch's own timer says how long it has taken.
    step(Msg::StatusLookingUpTitle);
    say(StartStep::LookingUpTitle, Msg::StartLookingUpTitle);
    let media = meta.media(id).await.map_err(|e| {
        tracing::warn!(error = %e, elapsed_ms = began.elapsed().as_millis() as u64, "could not look up the title");
        lookup_failed(&e)
    })?;
    tracing::info!(elapsed_ms = began.elapsed().as_millis() as u64, "title looked up");
    if let Some(reason) = not_aired(&media, episode).filter(|_| !opened) {
        return Err(Unplayable::not_aired(reason));
    }
    // Plugins still compiling are part of the chain a moment from now. Looked up without
    // them, the episode would come from whichever source was ready first, or from none.
    if !opened {
        crate::sources::arrived(registry, || {
            step(Msg::StatusLoadingSources);
            say(StartStep::GettingSourcesReady, Msg::StartGettingSourcesReady);
        })
        .await;
    }
    if !opened && registry.is_empty() {
        tracing::warn!("no sources to resolve against");
        return Err(Unplayable::no_sources());
    }
    let now = now_epoch();

    // "Use this source for this series", applied *before* the title is matched.
    //
    // The order matters: a `ProviderKey` is only meaningful to the provider that issued it, so
    // matching against the whole chain and then resolving against a pinned source would hand one
    // provider's key to another and look like a missing episode. Each source is matched on its
    // own, so the pinned one is simply first.
    //
    // A pin ranks a source; it does not remove the others. A pinned source with part of a season
    // hands the episodes it lacks to the next, as the automatic order does.
    //
    // Skipped when the user picked an exact release from the Sources overlay. That pick is the
    // more immediate instruction of the two, it already names its own provider, and honouring the
    // remembered preference instead would refuse a release the user is looking straight at.
    //
    // A preference naming a provider that is not registered, is switched off or is resting falls
    // back to the normal chain: refusing to play because a remembered choice is momentarily
    // unusable would be a worse answer than playing.
    let mut pinned_to = None;
    // The source the show is pinned to, by its pin on the source or on a release of it, when it
    // is in use. What a play from another source says it passed over.
    let mut pin_holder = None;
    let chain = pick.is_none().then(|| {
        match crate::titles::episodes::pin_of(store, registry, id) {
            crate::titles::episodes::Pin::Held(name) => {
                tracing::info!(provider = %name, "the series is pinned to a source");
                pin_holder = Some(name.clone());
                pinned_to = Some(name);
            }
            crate::titles::episodes::Pin::Unavailable(name) => {
                tracing::info!(provider = %name, "pinned source is not usable, using the chain");
            }
            crate::titles::episodes::Pin::Automatic => {}
        }
        crate::titles::episodes::chain_for(store, registry, id)
    });
    let registry = chain.as_ref().unwrap_or(registry);
    if pin_holder.is_none() && pick.is_none() {
        pin_holder = store
            .release_preference(id)
            .ok()
            .flatten()
            .map(|pin| pin.provider_id)
            .filter(|provider| registry.usable_ids().contains(provider));
    }
    let target = media.match_target();

    step(Msg::StatusSearchingSources { episode: episode.to_owned() });
    // Bounded as a whole, beyond each source's own limits: a play that never ends leaves the
    // starting screen up with nothing to say. A torrent waits up to `METADATA_WAIT` for its
    // metadata, so this leaves room for that and the asking around it.
    let asked = tokio::time::timeout(RESOLVE_WAIT, async {
        Ok::<_, Unplayable>(match &pick {
            // The viewer's own link plays as it is.
            Some(Pick::Link(link)) => {
                walk::asking(&watch(), None, opened_stream(registry, link, episode))
                    .await
                    .map_err(link_failed)?
            }
            Some(Pick::Untracked { .. }) => unreachable!("an untracked play returned above"),
            // A picked release goes straight to its provider, no failover: substituting a
            // different stream for the one the user chose would silently undo the choice. Matched
            // on that provider, whose key it is.
            Some(Pick::Release { provider_id, source_id }) => {
                let source = registry
                    .pinned(provider_id)
                    .ok_or_else(|| Cause::SourceGone { source: provider_id.clone() })?;
                let name = registry.get(provider_id).map(|s| s.manifest().display_name.clone());
                if let Some(name) = &name {
                    let line = Msg::StartAskingSource { name: name.clone() };
                    let step = StartStep::AskingSource {
                        name: name.clone(),
                        place: 1,
                        total: 1,
                        pinned: false,
                    };
                    if let Some(starting) = starting {
                        starting.step(step, Some(line));
                    }
                }
                let resolution = kaeri_providers::resolve(
                    store,
                    &source,
                    id,
                    &target,
                    playback.translation,
                    now,
                )
                .await;
                let key = resolution
                    .key()
                    .cloned()
                    .ok_or_else(|| Cause::TitleNoMatch { detail: resolution.explain() })?;
                walk::asking(
                    &watch(),
                    name.as_deref(),
                    source.resolve_source(
                        provider_id,
                        &key,
                        episode,
                        playback.translation,
                        source_id,
                        now,
                    ),
                )
                .await
                .map_err(|e| Cause::ReleaseFailed { detail: e.to_string() })?
            }
            None => {
                let from_release = pinned_release(
                    store,
                    registry,
                    id,
                    &target,
                    episode,
                    playback.translation,
                    now,
                    starting,
                )
                .await;
                if let Some(streams) = from_release {
                    streams
                } else {
                    let walking =
                        starting.map(|s| s.walk(pinned_to.clone())).unwrap_or_default();
                    let answer = kaeri_providers::first_answer_with(
                        store,
                        registry,
                        id,
                        &target,
                        playback.translation,
                        now,
                        &walking,
                        |source, key, hints| async move {
                            source
                                .resolve(&key, episode, playback.translation, &hints, now)
                                .await
                        },
                    )
                    .await;
                    match answer {
                        kaeri_providers::Answer::Answered { value, .. } => value,
                        kaeri_providers::Answer::Ambiguous { .. } => {
                            return Err(Cause::TitleNoMatch { detail: answer.explain() }.into());
                        }
                        kaeri_providers::Answer::Unanswered {
                            matched,
                            ref unreached,
                            ref held,
                            ..
                        } => {
                            let unreached = unreached.clone();
                            let cause = no_source_has(
                                registry,
                                episode,
                                matched,
                                &unreached,
                                held,
                                &answer.explain(),
                            );
                            return Err(Unplayable { unreached, ..cause.into() });
                        }
                    }
                }
            }
        })
    })
    .await;
    let mut streams = match asked {
        Ok(streams) => streams?,
        Err(_) => {
            tracing::warn!(
                secs = RESOLVE_WAIT.as_secs(),
                "the sources took too long to answer; the play is given up"
            );
            return Err(Cause::SourcesTimedOut.into());
        }
    };

    // Toward the configured quality, preferring a step down over upscaling. The whole list is
    // returned rather than the winner: the sort is a preference, and playback falls over to
    // the next entry when a stream turns out not to decode.
    streams.sort_by_key(|s| s.quality_rank(playback.quality));
    // Then, within one quality, the servers that keep failing after the ones that play. Never a
    // release the user picked, which plays as it was picked.
    playback::health::order(store, &mut streams, playback.quality, pick.is_some(), now);
    if let (Some(starting), Some(step)) = (
        starting,
        pin_missed(pin_holder.as_deref(), pick.is_some(), &streams, |provider| {
            registry.get(provider).map(|s| s.manifest().display_name.clone())
        }),
    ) {
        starting.step(step, None);
    }
    if streams.is_empty() {
        tracing::warn!(
            elapsed_ms = began.elapsed().as_millis() as u64,
            "the source answered with no stream"
        );
        return Err(Cause::NoPlayableStream.into());
    }
    if let Some(first) = streams.first() {
        tracing::info!(
            streams = streams.len(),
            provider = %first.provider_id,
            kind = ?first.kind,
            quality = ?first.quality,
            from = %crate::logged::address(&first.url),
            elapsed_ms = began.elapsed().as_millis() as u64,
            "streams found; the first is picked"
        );
    }

    // Resume and skip data are both best-effort: a database hiccup or a missing MAL id must
    // not stop an episode from playing.
    let resume_at = store
        .resume_position(id, episode)
        .inspect_err(|e| tracing::warn!(error = %e, "could not read resume position"))
        .unwrap_or(None);
    let mal_id = store.mapping_for(id).ok().flatten().and_then(|m| m.mal_id);

    let context = playback::PlaybackContext {
        anilist_id: id,
        mal_id,
        episode: episode.to_owned(),
        // The name the terminal shows the title by, so the player's top bar, the window and
        // the terminal agree. The match target's first title is whichever the matcher tries
        // first, which is often the romaji one.
        title: meta.titles().pick(&media.title).to_owned(),
        translation: playback.translation,
        resume_at,
        runtime_secs: media.duration.map(|minutes| minutes * 60),
        speed: playback.carried_speed(),
        volume: playback.persist_volume.then_some(playback.persisted_volume).flatten(),
        // Filled in by the caller, which has the episode table; headless play has none.
        next: None,
        episodes: Vec::new(),
        cover_url: media.cover_image.best().map(str::to_owned),
        banner_url: media.banner_image.clone(),
        episode_total: media.episodes,
    };
    Ok((streams, context))
}

/// The step that tells the viewer a pinned source was passed over: the show is pinned to
/// `holder` (a source id), nothing was picked by hand, and the first of `streams` comes from
/// another source. `name_of` gives a source its display name.
fn pin_missed(
    holder: Option<&str>,
    picked: bool,
    streams: &[kaeri_core::stream::Stream],
    name_of: impl Fn(&str) -> Option<String>,
) -> Option<StartStep> {
    let holder = holder.filter(|_| !picked)?;
    let first = streams.first()?;
    if first.provider_id == holder {
        return None;
    }
    Some(StartStep::PinMissed { name: name_of(holder)? })
}

/// What an untracked play of an opened link is about: a name and nothing else, so it records
/// no history, finds no skips and plays nothing after it.
fn untracked_context(
    name: &str,
    episode: &str,
    playback: &kaeri_core::config::PlaybackConfig,
) -> playback::PlaybackContext {
    playback::PlaybackContext {
        anilist_id: kaeri_model::opened::UNTRACKED,
        mal_id: None,
        episode: episode.to_owned(),
        title: name.to_owned(),
        translation: playback.translation,
        resume_at: None,
        runtime_secs: None,
        speed: playback.carried_speed(),
        volume: playback.persist_volume.then_some(playback.persisted_volume).flatten(),
        next: None,
        episodes: Vec::new(),
        cover_url: None,
        banner_url: None,
        episode_total: None,
    }
}

/// The streams of the release pinned for a title, when one is pinned, its source is in use and
/// the release holds `episode`. Otherwise `None`, and the episode is found as ever: a batch
/// that stops at episode 6 is no reason to refuse episode 7.
#[allow(clippy::too_many_arguments)]
async fn pinned_release(
    store: &Store,
    registry: &ProviderRegistry,
    id: AnilistId,
    target: &kaeri_meta::title::MatchTarget,
    episode: &str,
    translation: kaeri_core::media::Translation,
    now: i64,
    starting: Option<&Starting>,
) -> Option<Vec<kaeri_core::stream::Stream>> {
    let pin = store.release_preference(id).ok().flatten()?;
    if !registry.usable_ids().contains(&pin.provider_id) {
        return None;
    }
    let source = registry.pinned(&pin.provider_id)?;
    let name = registry.get(&pin.provider_id).map(|s| s.manifest().display_name.clone());
    if let (Some(starting), Some(name)) = (starting, &name) {
        starting.step(
            StartStep::AskingSource { name: name.clone(), place: 1, total: 1, pinned: true },
            Some(Msg::StartAskingSource { name: name.clone() }),
        );
    }
    let watching = starting.map(Starting::watch).unwrap_or_default();
    let resolution =
        kaeri_providers::resolve(store, &source, id, target, translation, now).await;
    let key = resolution.key()?.clone();
    let offered = source.sources(&key, episode, translation, now).await;
    if !offered.iter().any(|candidate| candidate.id == pin.release_id) {
        tracing::info!(provider = %pin.provider_id, episode, "the pinned release does not hold this episode");
        return None;
    }
    let streams = walk::asking(
        &watching,
        name.as_deref(),
        source.resolve_source(
            &pin.provider_id,
            &key,
            episode,
            translation,
            &pin.release_id,
            now,
        ),
    )
    .await;
    match streams {
        Ok(streams) if !streams.is_empty() => Some(streams),
        Ok(_) => None,
        Err(error) => {
            tracing::info!(provider = %pin.provider_id, %error, "the pinned release did not play");
            None
        }
    }
}

/// What a play says when no source gave the episode. That none has it only when every source
/// said so: when any asked gave no real answer (`unreached`: failed, took too long or skipped),
/// the ones it couldn't reach, since any of them may have it. A source held back (`held`) was
/// never asked, so it is never one it couldn't reach: it is named as not asked. Otherwise that
/// none has the episode, when one matched the title, and that none could match the title when
/// none did.
fn no_source_has(
    registry: &ProviderRegistry,
    episode: &str,
    matched: bool,
    unreached: &[String],
    held: &[String],
    reasons: &str,
) -> Cause {
    let named = |ids: &[String]| -> Vec<String> {
        ids.iter().map(|id| display_name(registry, id)).collect()
    };
    if !unreached.is_empty() {
        Cause::SourcesUnreached { names: named(unreached).join(", ") }
    } else if !held.is_empty() {
        Cause::SourcesNotAsked {
            count: held.len() as i64,
            names: named(held).join(", "),
            episode: episode.to_owned(),
        }
    } else if matched {
        Cause::NoSourceHasEpisode { episode: episode.to_owned(), detail: reasons.to_owned() }
    } else {
        Cause::TitleNoMatch { detail: reasons.to_owned() }
    }
}

/// A source by the name it goes by on screen, and by its id when it is not in the chain.
pub(crate) fn display_name(registry: &ProviderRegistry, provider_id: &str) -> String {
    registry
        .get(provider_id)
        .map_or_else(|| provider_id.to_owned(), |source| source.manifest().display_name.clone())
}

/// How long [`source_slate`] waits for every source together. A plugin call may take 20 s and a
/// source makes two (matching the title, then listing the episode), so without it one source
/// could hold the Sources tab for 40 s. A source still asked then is said to have taken too long.
pub(crate) const SOURCES_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

/// The selectable releases for one episode, across every source, and what each source that
/// listed none said, in the order set in Sources.
///
/// Shares the title-matching rung with playback: the slate is only meaningful for the
/// provider key the ladder would actually use. Every source is asked together, each one in
/// turn through its own hold, match and listing, so each keeps its own call limits and the wait
/// is the slowest source's, up to `limit`. Sources resting after failures are asked too; a
/// source local policy holds back is not asked at all, as in a play, and one switched off is
/// never asked.
///
/// `said` gets every row each time one changes, starting with every row at once; when it
/// returns false nobody is listening any more and the asking stops.
#[allow(clippy::too_many_arguments)]
async fn source_slate(
    meta: &Meta,
    store: &Store,
    registry: &ProviderRegistry,
    id: kaeri_core::ids::AnilistId,
    episode: &str,
    translation: kaeri_core::media::Translation,
    limit: std::time::Duration,
    mut said: impl FnMut(&[SourceListing]) -> bool,
) -> std::result::Result<(Vec<kaeri_core::traits::SourceCandidate>, Vec<MissedListing>), Msg> {
    use futures::StreamExt;

    if registry.is_empty() && !registry.is_arriving() {
        return Err(explained(no_sources()));
    }
    let media = meta.media(id).await.map_err(|error| {
        tracing::warn!(%error, "could not look up the title for its sources");
        Msg::NoticeTitleLoadFailed
    })?;
    if let Some(reason) = not_aired(&media, episode) {
        return Err(reason);
    }
    crate::sources::arrived(registry, || ()).await;
    if registry.is_empty() {
        return Err(explained(no_sources()));
    }
    let target = media.match_target();
    let now = now_epoch();

    // Every row from the start, in the chain's order: switched off and held back ones say so at
    // once, and every other one is being asked. A source waiting for a torrent session on its
    // way is asked, since the session may come up while it waits.
    let mut rows: Vec<SourceListing> = registry
        .all()
        .into_iter()
        .map(|provider| {
            let provider_id = provider.manifest().id.clone();
            let state = if registry.is_disabled(&provider_id) {
                ListingState::Off
            } else {
                match registry.hold(&provider_id, now).map(|reason| hold_of_error(&reason)) {
                    Some(SourceHold::TorrentsStarting) | None => ListingState::Asking,
                    Some(why) => ListingState::Missed { miss: ListingMiss::HeldBack { why } },
                }
            };
            SourceListing { name: display_name(registry, &provider_id), provider_id, state }
        })
        .collect();
    let mut listening = said(&rows);

    // Each provider's releases under its own key: one provider's key means nothing to another.
    // A provider that cannot match the title has nothing to offer here, and the rest still do.
    let ask = |place: usize, provider_id: String, name: String| {
        let target = &target;
        async move {
            // Switched off since the rows were drawn: said as off, not as a source that failed
            // or lacks the title, whenever it happened while asked.
            let off = || registry.is_disabled(&provider_id);
            let Some(source) =
                registry.pinned(&provider_id).map(ProviderRegistry::even_resting)
            else {
                // Or taken out of the chain.
                let state = if off() {
                    ListingState::Off
                } else {
                    ListingState::Missed { miss: ListingMiss::Failed }
                };
                return (place, state);
            };
            let state = match registry.hold_when_asked(&provider_id, now).await {
                Some(reason) => ListingState::Missed {
                    miss: ListingMiss::HeldBack { why: hold_of_error(&reason) },
                },
                None => {
                    listing_of(store, &source, id, target, episode, translation, now, &name)
                        .await
                }
            };
            // Whatever it answered: a source switched off offers nothing.
            let state = if off() { ListingState::Off } else { state };
            (place, state)
        }
    };
    let mut asked: futures::stream::FuturesUnordered<_> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row.state == ListingState::Asking)
        .map(|(place, row)| ask(place, row.provider_id.clone(), row.name.clone()))
        .collect();
    let deadline = tokio::time::Instant::now() + limit;
    while listening && !asked.is_empty() {
        match tokio::time::timeout_at(deadline, asked.next()).await {
            Ok(Some((place, state))) => {
                if let ListingState::Missed { miss } = &state {
                    tracing::info!(provider = %rows[place].provider_id, ?miss, "listed no release");
                }
                rows[place].state = state;
                listening = said(&rows);
            }
            Ok(None) => break,
            Err(_) => {
                // Past the overall limit: whoever is still asked took too long, and is no
                // longer waited for.
                for row in rows.iter_mut().filter(|row| row.state == ListingState::Asking) {
                    tracing::info!(provider = %row.provider_id, "still asked at the limit");
                    row.state = if registry.is_disabled(&row.provider_id) {
                        ListingState::Off
                    } else {
                        ListingState::Missed { miss: ListingMiss::TimedOut }
                    };
                }
                said(&rows);
                break;
            }
        }
    }

    let mut slate = Vec::new();
    let mut missed = Vec::new();
    for row in rows {
        match row.state {
            ListingState::Listed { releases } => slate.extend(releases),
            ListingState::Missed { miss } => {
                missed.push(MissedListing { name: row.name, miss })
            }
            ListingState::Asking | ListingState::Off => {}
        }
    }
    Ok((slate, missed))
}

/// What one source, held back by nothing, lists for an episode: its releases named as it goes
/// by, or why it has none.
#[allow(clippy::too_many_arguments)]
async fn listing_of(
    store: &Store,
    source: &ProviderRegistry,
    id: kaeri_core::ids::AnilistId,
    target: &kaeri_meta::title::MatchTarget,
    episode: &str,
    translation: kaeri_core::media::Translation,
    now: i64,
    name: &str,
) -> ListingState {
    let miss = match kaeri_providers::resolve(store, source, id, target, translation, now).await
    {
        kaeri_providers::Resolution::Resolved { key, .. } => {
            match source.listing(&key, episode, translation, now).await {
                Ok(listed) if listed.is_empty() => ListingMiss::NoEpisode,
                Ok(listed) => {
                    let releases = listed
                        .into_iter()
                        .map(|candidate| kaeri_core::traits::SourceCandidate {
                            provider_name: name.to_owned(),
                            ..candidate
                        })
                        .collect();
                    return ListingState::Listed { releases };
                }
                Err(error) => listing_failed(&error),
            }
        }
        // Candidates and none sure: the picker has no release to offer from it.
        kaeri_providers::Resolution::Ambiguous { .. } => ListingMiss::Ambiguous,
        kaeri_providers::Resolution::NotFound { miss, .. } => match miss {
            walk::Miss::TimedOut => ListingMiss::TimedOut,
            walk::Miss::Failed | walk::Miss::Skipped => ListingMiss::Failed,
            walk::Miss::NoMatch | walk::Miss::NoEpisode => ListingMiss::NoMatch,
        },
    };
    ListingState::Missed { miss }
}

/// Why a source that failed to list said nothing: it took too long, or it failed.
fn listing_failed(error: &kaeri_core::error::ProviderError) -> ListingMiss {
    match error {
        kaeri_core::error::ProviderError::NotFound => ListingMiss::NoEpisode,
        kaeri_core::error::ProviderError::Unavailable(reason) => {
            ListingMiss::HeldBack { why: crate::playback::starting::hold_of(reason) }
        }
        error if error.to_string().to_ascii_lowercase().contains("timed out") => {
            ListingMiss::TimedOut
        }
        _ => ListingMiss::Failed,
    }
}

/// Why a source is held back, from the error its hold gave.
fn hold_of_error(error: &kaeri_core::error::ProviderError) -> SourceHold {
    match error {
        kaeri_core::error::ProviderError::Unavailable(reason) => {
            crate::playback::starting::hold_of(reason)
        }
        _ => SourceHold::Other,
    }
}

/// The releases an episode can be played from, for the Sources overlay: each source's row as
/// it answers, then the whole slate. A newer `LoadSources` of the same episode takes over, and
/// this one stops asking at once, lets its job go and says nothing more.
pub fn load_sources(
    id: AnilistId,
    episode: String,
    job: Option<JobGuard>,
    engine: &EngineState,
    services: &Services,
    tx: &Outbox,
) {
    let Services { meta, store, registry, .. } = services;
    // Sub or dub as a play of the title goes: the show's own, or what the player last picked.
    let translation =
        crate::playback::start::play_config(engine, store, id).playback.translation;
    let ticket = engine.listed.sources_ticket(id, &episode);
    let (store, registry, meta, tx) =
        (store.clone(), registry.clone(), meta.clone(), tx.clone());
    tokio::spawn(async move {
        let _job = job;
        let progress = |rows: &[SourceListing]| {
            let event =
                Event::SourcesProgress { id, episode: episode.clone(), rows: rows.to_vec() };
            ticket.send(&tx, event)
        };
        let slate = source_slate(
            &meta,
            &store,
            &registry,
            id,
            &episode,
            translation,
            SOURCES_LIMIT,
            progress,
        );
        let slate = tokio::select! {
            slate = slate => slate,
            // A newer one took over: the sources still asked are let go with it.
            () = ticket.superseded() => return,
        };
        match slate {
            // The releases, and what each source that listed none said.
            Ok((candidates, missed)) => {
                ticket.send(&tx, Event::Sources { id, episode, candidates, missed });
            }
            // Said as an alert, and ended for a list still waiting on it.
            Err(why) => {
                let alert = Event::Toast(Notice::alert(why.clone()));
                ticket.send_all(&tx, [alert, Event::SourcesFailed { id, episode, why }]);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use kaeri_core::config::NetworkConfig;
    use kaeri_meta::AniList;
    use kaeri_providers::MockProvider;

    use super::*;

    /// F41: a title lookup that couldn't reach AniList, or timed out partway through its answer,
    /// failed the play with the client's own English ("unexpected response shape: …") as a
    /// source that lacked the episode. Kaeri's words now, and Try again first.
    #[test]
    fn a_failed_title_lookup_is_the_networks_in_kaeris_own_words() {
        use kaeri_meta::{AniListError as E, source::MetaError};
        let reason = |u: &Unplayable| match &u.text {
            Msg::NoticeReason { reason } => reason.clone(),
            other => panic!("{other:?}"),
        };
        let network = lookup_failed(&MetaError::Anilist(E::Network("timed out".into())));
        assert_eq!(network.why, NoSourceWhy::NoConnection);
        assert_eq!(reason(&network), Cause::TitleLookupUnreachable);
        let exhausted = lookup_failed(&MetaError::Exhausted {
            anilist: E::Network("timed out".into()),
            fallback: "tenrai: down".into(),
        });
        assert_eq!(reason(&exhausted), Cause::TitleLookupUnreachable);
        for trouble in [
            E::Server { status: 502, message: String::new() },
            E::Decode("expected value".into()),
            E::RateLimited { retry_in_secs: 60 },
        ] {
            let failed = lookup_failed(&MetaError::Anilist(trouble));
            assert_eq!(failed.why, NoSourceWhy::NoConnection);
            assert_eq!(reason(&failed), Cause::TitleLookupTrouble);
        }
        // An answer from AniList itself is said as it gave it.
        let answered = lookup_failed(&MetaError::Anilist(E::NotFound));
        assert_eq!(answered.why, NoSourceWhy::NotFound);
    }

    const HOUR: i64 = 3_600;
    const DAY: i64 = 86_400;

    /// What a play of `episode` of the cached title `media` fails with, against `sources`,
    /// offline.
    async fn failure(
        media: serde_json::Value,
        episode: &str,
        sources: Vec<MockProvider>,
    ) -> Unplayable {
        play(media, episode, sources).await.expect_err("the play fails")
    }

    /// What a play of `episode` of the cached title `media` comes to, against `sources`,
    /// offline.
    #[allow(clippy::result_large_err)]
    async fn play(
        media: serde_json::Value,
        episode: &str,
        sources: Vec<MockProvider>,
    ) -> std::result::Result<Resolved, Unplayable> {
        let registry =
            ProviderRegistry::new(sources.into_iter().map(MockProvider::arc).collect());
        play_from(&registry, media, episode).await
    }

    /// [`play`] against a chain the test holds.
    #[allow(clippy::result_large_err)]
    async fn play_from(
        registry: &ProviderRegistry,
        media: serde_json::Value,
        episode: &str,
    ) -> std::result::Result<Resolved, Unplayable> {
        let store = Store::open_in_memory().unwrap();
        store.cache_media(AnilistId::new(900_201), &media.to_string(), now_epoch()).unwrap();
        let http = kaeri_net::HttpClient::offline(&NetworkConfig::default()).unwrap();
        let meta = Meta::new(AniList::new(http, 30), None, store.clone());
        let playback = kaeri_core::config::PlaybackConfig::default();
        resolve_for_playback(
            &meta,
            &store,
            registry,
            AnilistId::new(900_201),
            episode,
            None,
            &playback,
            None,
            None,
        )
        .await
    }

    /// A source whose search finds `show`'s film, and `show` itself when `sure`, playing
    /// `https://{id}.example/3.m3u8`.
    fn searched(id: &str, sure: bool) -> MockProvider {
        use kaeri_core::media::{MediaFormat, SearchHit};
        let hit = |key: &str, title: &str, episodes, format| SearchHit {
            episode_count: Some(episodes),
            format: Some(format),
            ..SearchHit::new(kaeri_core::ids::ProviderKey::new(format!("{id}-{key}")), title)
        };
        let mut hits =
            vec![hit("film", "The Hidden Star: Beyond the Orbit", 1, MediaFormat::Movie)];
        if sure {
            hits.push(hit("show", "The Hidden Star", 12, MediaFormat::Tv));
        }
        let url = format!("https://{id}.example/3.m3u8");
        MockProvider::new(id).with_hits(hits).with_streams(vec![
            kaeri_core::stream::Stream::new(url, kaeri_core::stream::StreamKind::Hls),
        ])
    }

    #[tokio::test]
    async fn a_play_passes_over_a_source_that_cannot_choose_for_one_that_matches() {
        let sources = vec![searched("drift", false), searched("shelf", true)];
        let (streams, _) = play(show(false), "3", sources).await.expect("shelf plays it");
        let urls: Vec<_> = streams.iter().map(|s| s.url.as_str()).collect();
        assert_eq!(urls, ["https://shelf.example/3.m3u8"]);
        // With no source sure of the title, nothing plays: the title has no match.
        let sources = vec![searched("drift", false), searched("haze", false)];
        let unmatched = failure(show(false), "3", sources).await;
        assert_eq!(unmatched.why, NoSourceWhy::NotFound);
    }

    fn show(airing: bool) -> serde_json::Value {
        let mut media = serde_json::json!({
            "id": 900_201,
            "title": { "romaji": "Hoshi no Kakurega", "english": "The Hidden Star" },
            "format": "TV",
            "status": if airing { "RELEASING" } else { "FINISHED" },
            "episodes": 12,
        });
        if airing {
            media["nextAiringEpisode"] = serde_json::json!({ "episode": 6, "airingAt": now_epoch() + DAY, "timeUntilAiring": DAY });
        }
        media
    }

    #[test]
    fn a_passed_over_pin_is_told_only_when_another_source_plays_a_pinned_show() {
        use kaeri_core::stream::{Stream, StreamKind};
        let from = |provider: &str| {
            let mut stream = Stream::new("https://media.example/a.m3u8", StreamKind::Hls);
            stream.provider_id = provider.to_owned();
            vec![stream]
        };
        let name = |provider: &str| Some(provider.to_uppercase());
        // The pinned source plays.
        assert_eq!(pin_missed(Some("alpha"), false, &from("alpha"), name), None);
        // The pinned source lacks the episode and the next plays.
        assert_eq!(
            pin_missed(Some("alpha"), false, &from("gamma"), name),
            Some(StartStep::PinMissed { name: "ALPHA".into() })
        );
        // No pin.
        assert_eq!(pin_missed(None, false, &from("gamma"), name), None);
        // A release picked from the Sources overlay.
        assert_eq!(pin_missed(Some("alpha"), true, &from("gamma"), name), None);
    }

    #[tokio::test]
    async fn each_failure_says_its_kind_where_it_is_decided() {
        // No source to ask.
        let none = failure(show(false), "3", Vec::new()).await;
        assert_eq!(none.why, NoSourceWhy::NoSources);
        assert_eq!(none.text, explained(no_sources()));
        // The schedule rules the episode out before any source is asked.
        let unaired = failure(show(true), "8", vec![MockProvider::new("sample")]).await;
        assert_eq!(unaired.why, NoSourceWhy::NotAired);
        // Asked, and no source had it.
        let missing = failure(show(false), "3", vec![MockProvider::new("sample")]).await;
        assert_eq!(missing.why, NoSourceWhy::NotFound);
        assert!(
            missing.text.english().contains("sample"),
            "the source's answer, not the title's lookup: {}",
            missing.text.english()
        );
    }

    /// AniList answering `500` to every query, the fallback on and knowing title 900_201 as
    /// Tenrai does (by its MAL id, still airing, with no schedule, since Tenrai publishes none),
    /// and `cached` as AniList's last answer for it on this device. The fake is handed back to
    /// keep it serving.
    async fn anilist_down(
        cached: Option<serde_json::Value>,
    ) -> (kaeri_testkit::anilist::FakeAniList, Store, Meta) {
        use kaeri_testkit::anilist::{Failure, FakeAniList};
        let fake = FakeAniList::start().await;
        fake.fail_always(Failure::Status(500));
        fake.add_tenrai_titles([serde_json::json!({
            "mal_id": 77_201,
            "title": "Hoshi no Kakurega",
            "title_english": "The Hidden Star",
            "type": "TV",
            "status": "Currently Airing",
            "episodes": 12,
        })]);
        let store = Store::open_in_memory().unwrap();
        let mapping = kaeri_store::MappingInput {
            anilist_id: 900_201,
            mal_id: Some(77_201),
            ..Default::default()
        };
        store.materialise_mapping("test", 0, &[mapping], None, 0).unwrap();
        if let Some(media) = cached {
            store
                .cache_media(AnilistId::new(900_201), &media.to_string(), now_epoch())
                .unwrap();
        }
        let meta = fake.meta_with_tenrai(&store);
        (fake, store, meta)
    }

    /// A play of `episode` of title 900_201 through `meta`, against `sources`.
    #[allow(clippy::result_large_err)]
    async fn play_through(
        meta: &Meta,
        store: &Store,
        sources: Vec<MockProvider>,
        episode: &str,
    ) -> std::result::Result<Resolved, Unplayable> {
        let registry =
            ProviderRegistry::new(sources.into_iter().map(MockProvider::arc).collect());
        let playback = kaeri_core::config::PlaybackConfig::default();
        let id = AnilistId::new(900_201);
        resolve_for_playback(meta, store, &registry, id, episode, None, &playback, None, None)
            .await
    }

    /// E21: AniList answered `500` to every query, and the fallback answered the title with no
    /// schedule, which took the place of the one this device last had. Nothing then said the
    /// next episode was not out, so a play of it searched every source. The last schedule
    /// known stands in while AniList is down, and is still there for the next look.
    #[tokio::test]
    async fn the_last_known_schedule_rules_an_episode_out_while_anilist_is_down() {
        let (_fake, store, meta) = anilist_down(Some(show(true))).await;
        let sample = || vec![MockProvider::new("sample")];

        let unaired = play_through(&meta, &store, sample(), "6").await.expect_err("not out");
        assert_eq!(unaired.why, NoSourceWhy::NotAired, "{}", unaired.text.english());
        let after = play_through(&meta, &store, sample(), "7").await.expect_err("not out");
        assert_eq!(after.why, NoSourceWhy::NotAired, "{}", after.text.english());
        // One the schedule has out is asked for as ever.
        let aired = play_through(&meta, &store, sample(), "5").await.expect_err("none has it");
        assert_eq!(aired.why, NoSourceWhy::NotFound);

        let [kept] = meta.cached(&[AnilistId::new(900_201)]).try_into().unwrap();
        assert_eq!(
            kept.next_airing_episode.map(|next| next.episode),
            Some(6),
            "the fallback's answer kept the schedule in the cache"
        );
    }

    /// E21, the title's table meanwhile: a source that lists the next episode before it airs
    /// had it read as out, a bare row with no date, as every row is with no schedule. Dated by
    /// the last schedule known, it reads as the episode still to come that it is.
    #[tokio::test]
    async fn the_table_dates_the_next_episode_by_the_last_known_schedule_while_anilist_is_down()
    {
        let (_fake, store, meta) = anilist_down(Some(show(true))).await;
        let listed = (1..=6).map(kaeri_core::media::Episode::new).collect();
        let registry =
            ProviderRegistry::new(vec![searched("shelf", true).with_episodes(listed).arc()]);
        let id = AnilistId::new(900_201);
        let load = crate::titles::episodes::load_episodes(&meta, &store, &registry, id).await;
        let Ok(crate::titles::episodes::EpisodeLoad::Rows(rows)) = load else {
            panic!("the source lists the title");
        };
        let dated = |n: &str| rows.iter().find(|row| row.number == n).and_then(|r| r.airs_at);
        assert!(dated("6").is_some_and(|at| at > now_epoch()), "6 airs tomorrow: {rows:?}");
        assert_eq!(dated("5"), None, "the schedule says nothing of 5 but that it is out");
    }

    /// With AniList down and no schedule ever seen on this device, nothing can say whether an
    /// episode is out. The play goes to the sources, as it does for a title AniList keeps no
    /// schedule for: refusing on a guess would block the newest episode of every show on the
    /// air for as long as the outage lasts, and asking costs one search that ends in "no
    /// source has it" when it is not out.
    #[tokio::test]
    async fn with_no_schedule_ever_seen_the_sources_decide() {
        let (_fake, store, meta) = anilist_down(None).await;
        let sources = vec![MockProvider::new("sample")];
        let asked = play_through(&meta, &store, sources, "6").await.expect_err("none has it");
        assert_eq!(asked.why, NoSourceWhy::NotFound, "{}", asked.text.english());
    }

    /// A source sure of the show that lists no stream for any episode of it.
    fn lacking(id: &str) -> MockProvider {
        use kaeri_core::media::{MediaFormat, SearchHit};
        MockProvider::new(id).with_hits(vec![SearchHit {
            episode_count: Some(12),
            format: Some(MediaFormat::Tv),
            ..SearchHit::new(
                kaeri_core::ids::ProviderKey::new(format!("{id}-show")),
                "The Hidden Star",
            )
        }])
    }

    fn transport() -> kaeri_core::error::ProviderError {
        kaeri_core::error::ProviderError::Transport("connection reset".into())
    }

    #[tokio::test]
    async fn one_source_failing_makes_the_failure_one_not_reached_never_a_missing_episode() {
        let sources = vec![
            lacking("alpha").named("Alpha").failing(transport()),
            lacking("brook").named("Brook"),
        ];
        let failed = failure(show(false), "3", sources).await;
        assert_eq!(failed.unreached, ["alpha"]);
        assert_eq!(
            failed.text,
            explained(Cause::SourcesUnreached { names: "Alpha".into() }),
            "{}",
            failed.text.english()
        );
        assert!(!failed.text.english().contains("No source has"), "{}", failed.text.english());
    }

    #[tokio::test]
    async fn a_held_back_source_is_not_asked_never_unreached() {
        let sources = vec![
            lacking("harbor")
                .named("Harbor")
                .unavailable(kaeri_providers::torrent::bridge::PLAYBACK_OFF),
            lacking("brook").named("Brook"),
        ];
        let failed = failure(show(false), "3", sources).await;
        assert!(failed.unreached.is_empty(), "Harbor was never asked, so never unreached");
        assert_eq!(
            failed.text,
            explained(Cause::SourcesNotAsked {
                count: 1,
                names: "Harbor".into(),
                episode: "3".into()
            }),
        );
        assert!(!failed.text.english().contains("Couldn't reach"), "{}", failed.text.english());
    }

    #[tokio::test]
    async fn no_source_has_the_episode_only_when_every_source_said_so() {
        let failed = failure(show(false), "3", vec![lacking("alpha"), lacking("brook")]).await;
        assert!(failed.unreached.is_empty());
        assert!(
            matches!(
                &failed.text,
                Msg::NoticeReason { reason: Cause::NoSourceHasEpisode { .. } }
            ),
            "{:?}",
            failed.text
        );
    }

    /// What the picker lists for episode 3 of the cached show against `sources`, offline.
    async fn slate(
        sources: Vec<MockProvider>,
    ) -> (Vec<kaeri_core::traits::SourceCandidate>, Vec<MissedListing>) {
        let registry =
            ProviderRegistry::new(sources.into_iter().map(MockProvider::arc).collect());
        slate_from(&registry).await
    }

    /// [`slate`] against a chain the test holds.
    async fn slate_from(
        registry: &ProviderRegistry,
    ) -> (Vec<kaeri_core::traits::SourceCandidate>, Vec<MissedListing>) {
        let store = Store::open_in_memory().unwrap();
        store
            .cache_media(AnilistId::new(900_201), &show(false).to_string(), now_epoch())
            .unwrap();
        let http = kaeri_net::HttpClient::offline(&NetworkConfig::default()).unwrap();
        let meta = Meta::new(AniList::new(http, 30), None, store.clone());
        source_slate(
            &meta,
            &store,
            registry,
            AnilistId::new(900_201),
            "3",
            kaeri_core::media::Translation::Sub,
            SOURCES_LIMIT,
            |_| true,
        )
        .await
        .expect("a slate")
    }

    #[tokio::test]
    async fn the_picker_says_why_each_source_listed_nothing_by_its_name() {
        let release = kaeri_core::traits::SourceCandidate {
            id: "r1".into(),
            provider_id: "brook".into(),
            provider_name: String::new(),
            title: "The Hidden Star - 03 (1080p)".into(),
            quality: Some(1080),
            label: None,
            size: None,
            dual_audio: false,
            dubbed: false,
            auto_pick: true,
        };
        let (listed, missed) = slate(vec![
            lacking("alpha").named("Alpha").failing(transport()),
            lacking("harbor")
                .named("Harbor")
                .unavailable(kaeri_providers::torrent::bridge::PLAYBACK_OFF),
            lacking("cove").named("Cove"),
            lacking("brook").named("Brook").with_sources(vec![release]),
        ])
        .await;
        // A release names its source as it goes by, not by its id.
        let names: Vec<_> = listed.iter().map(|c| c.provider_name.as_str()).collect();
        assert_eq!(names, ["Brook"]);
        assert_eq!(
            missed,
            [
                MissedListing { name: "Alpha".into(), miss: ListingMiss::Failed },
                MissedListing {
                    name: "Harbor".into(),
                    miss: ListingMiss::HeldBack { why: SourceHold::TorrentsOff },
                },
                MissedListing { name: "Cove".into(), miss: ListingMiss::NoEpisode },
            ]
        );
    }

    #[tokio::test]
    async fn the_picker_keeps_each_source_s_own_order_with_its_pick_marked() {
        let release = |id: &str, quality, auto_pick| kaeri_core::traits::SourceCandidate {
            id: id.into(),
            provider_id: "brook".into(),
            provider_name: String::new(),
            title: format!("The Hidden Star - 03 ({quality}p)"),
            quality: Some(quality),
            label: None,
            size: None,
            dual_audio: false,
            dubbed: false,
            auto_pick,
        };
        // The source lists its releases best first by its own lights, not by quality.
        let given = vec![
            release("r1", 480, false),
            release("r2", 1080, false),
            release("r3", 720, true),
        ];
        let (listed, _) =
            slate(vec![lacking("brook").named("Brook").with_sources(given)]).await;
        let order: Vec<_> = listed.iter().map(|c| (c.id.as_str(), c.auto_pick)).collect();
        assert_eq!(order, [("r1", false), ("r2", false), ("r3", true)]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_source_switched_off_while_asked_is_said_as_off() {
        let second = std::time::Duration::from_secs(1);
        let registry = ProviderRegistry::new(vec![
            lacking("alpha").named("Alpha").arc(),
            lacking("brook").named("Brook").with_latency(2 * second).arc(),
            lacking("cove").named("Cove").arc(),
            lacking("dawn")
                .named("Dawn")
                .with_latency(2 * second)
                .with_sources(vec![release_of("dawn", "d1")])
                .arc(),
            lacking("eve").named("Eve").with_latency(40 * second).arc(),
        ]);
        let store = Store::open_in_memory().unwrap();
        store
            .cache_media(AnilistId::new(900_201), &show(false).to_string(), now_epoch())
            .unwrap();
        let http = kaeri_net::HttpClient::offline(&NetworkConfig::default()).unwrap();
        let meta = Meta::new(AniList::new(http, 30), None, store.clone());
        // Brook is switched off while it is matching the title.
        let switch = registry.clone();
        tokio::spawn(async move {
            tokio::time::sleep(second).await;
            // Dawn then lists a release, and Eve is still asked at the limit.
            let off = ["alpha", "brook", "dawn", "eve"];
            switch.set_disabled(off.map(str::to_owned));
        });
        let mut last = Vec::new();
        let (listed, missed) = source_slate(
            &meta,
            &store,
            &registry,
            AnilistId::new(900_201),
            "3",
            kaeri_core::media::Translation::Sub,
            SOURCES_LIMIT,
            |rows| {
                // Alpha is switched off as soon as the rows are drawn, before it is asked.
                if last.is_empty() {
                    registry.set_disabled(["alpha".to_owned()]);
                }
                last = states(rows);
                true
            },
        )
        .await
        .expect("a slate");
        assert_eq!(last, ["alpha off", "brook off", "cove NoEpisode", "dawn off", "eve off"]);
        assert!(listed.is_empty(), "a source switched off offers nothing: {listed:?}");
        assert_eq!(
            missed,
            [MissedListing { name: "Cove".into(), miss: ListingMiss::NoEpisode }]
        );
    }

    /// Release `id` of episode 3 from `provider`, the automatic pick when `auto_pick`.
    fn release_of(provider: &str, id: &str) -> kaeri_core::traits::SourceCandidate {
        kaeri_core::traits::SourceCandidate {
            id: id.into(),
            provider_id: provider.into(),
            provider_name: String::new(),
            title: format!("The Hidden Star - 03 ({id})"),
            quality: Some(1080),
            label: None,
            size: None,
            dual_audio: false,
            dubbed: false,
            auto_pick: false,
        }
    }

    /// Every set of rows the slate said as it went, then the slate, for `registry` within
    /// `limit`.
    async fn progress_from(
        registry: &ProviderRegistry,
        limit: std::time::Duration,
    ) -> (Vec<Vec<String>>, Vec<kaeri_core::traits::SourceCandidate>, Vec<MissedListing>) {
        let store = Store::open_in_memory().unwrap();
        store
            .cache_media(AnilistId::new(900_201), &show(false).to_string(), now_epoch())
            .unwrap();
        let http = kaeri_net::HttpClient::offline(&NetworkConfig::default()).unwrap();
        let meta = Meta::new(AniList::new(http, 30), None, store.clone());
        let mut said = Vec::new();
        let (listed, missed) = source_slate(
            &meta,
            &store,
            registry,
            AnilistId::new(900_201),
            "3",
            kaeri_core::media::Translation::Sub,
            limit,
            |rows| {
                said.push(states(rows));
                true
            },
        )
        .await
        .expect("a slate");
        (said, listed, missed)
    }

    /// Each row in short: its source and where it is.
    fn states(rows: &[SourceListing]) -> Vec<String> {
        rows.iter()
            .map(|row| {
                let state = match &row.state {
                    ListingState::Asking => "asking".to_owned(),
                    ListingState::Listed { releases } => format!("listed {}", releases.len()),
                    ListingState::Missed { miss } => format!("{miss:?}"),
                    ListingState::Off => "off".to_owned(),
                };
                format!("{} {state}", row.provider_id)
            })
            .collect()
    }

    #[tokio::test(start_paused = true)]
    async fn the_sources_are_asked_together_and_each_row_is_said_as_it_answers() {
        let second = std::time::Duration::from_secs(1);
        let slow = || {
            lacking("slow")
                .named("Slow")
                .with_latency(4 * second)
                .with_sources(vec![release_of("slow", "s1"), release_of("slow", "s2")])
        };
        // The slow source alone, for how long it takes.
        let alone = ProviderRegistry::new(vec![slow().arc()]);
        let began = tokio::time::Instant::now();
        progress_from(&alone, SOURCES_LIMIT).await;
        let slowest = began.elapsed();
        assert!(slowest >= 8 * second, "a match and a listing, 4 s each: {slowest:?}");

        let registry = ProviderRegistry::new(vec![
            slow().arc(),
            lacking("quick").named("Quick").with_sources(vec![release_of("quick", "q1")]).arc(),
            lacking("broken").named("Broken").with_latency(second).failing(transport()).arc(),
            lacking("old").named("Old").with_sources(vec![release_of("old", "o1")]).arc(),
            lacking("harbor")
                .named("Harbor")
                .unavailable(kaeri_providers::torrent::bridge::PLAYBACK_OFF)
                .arc(),
            lacking("cove").named("Cove").with_latency(2 * second).arc(),
        ]);
        registry.set_disabled(["old".to_owned()]);
        let began = tokio::time::Instant::now();
        let (said, listed, missed) = progress_from(&registry, SOURCES_LIMIT).await;
        // Together: the slowest source's wait, not the sum of them all.
        assert_eq!(began.elapsed(), slowest);
        // Every row at once in the chain's order, switched off and held back ones said so;
        // then one row at a time, in the order they answered, nothing added or moved.
        let held = "harbor HeldBack { why: TorrentsOff }";
        assert_eq!(
            said,
            [
                [
                    "slow asking",
                    "quick asking",
                    "broken asking",
                    "old off",
                    held,
                    "cove asking"
                ],
                [
                    "slow asking",
                    "quick listed 1",
                    "broken asking",
                    "old off",
                    held,
                    "cove asking"
                ],
                [
                    "slow asking",
                    "quick listed 1",
                    "broken Failed",
                    "old off",
                    held,
                    "cove asking"
                ],
                [
                    "slow asking",
                    "quick listed 1",
                    "broken Failed",
                    "old off",
                    held,
                    "cove NoEpisode"
                ],
                [
                    "slow listed 2",
                    "quick listed 1",
                    "broken Failed",
                    "old off",
                    held,
                    "cove NoEpisode"
                ],
            ]
        );
        // The slate keeps the chain's order and each source's own, named as each goes by.
        let releases: Vec<_> =
            listed.iter().map(|c| (c.provider_name.as_str(), c.id.as_str())).collect();
        assert_eq!(releases, [("Slow", "s1"), ("Slow", "s2"), ("Quick", "q1")]);
        // What each source that listed nothing said, though others listed some.
        assert_eq!(
            missed,
            [
                MissedListing { name: "Broken".into(), miss: ListingMiss::Failed },
                MissedListing {
                    name: "Harbor".into(),
                    miss: ListingMiss::HeldBack { why: SourceHold::TorrentsOff },
                },
                MissedListing { name: "Cove".into(), miss: ListingMiss::NoEpisode },
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_source_still_asked_at_the_limit_took_too_long_and_the_rest_still_count() {
        let registry = ProviderRegistry::new(vec![
            lacking("quick").named("Quick").with_sources(vec![release_of("quick", "q1")]).arc(),
            lacking("stuck")
                .named("Stuck")
                .with_latency(std::time::Duration::from_secs(600))
                .arc(),
            lacking("plugin")
                .named("Plugin")
                .with_latency(std::time::Duration::from_secs(5))
                .failing(kaeri_core::error::ProviderError::Other("plugin timed out".into()))
                .arc(),
        ]);
        let limit = std::time::Duration::from_secs(30);
        let began = tokio::time::Instant::now();
        let (said, listed, missed) = progress_from(&registry, limit).await;
        assert_eq!(began.elapsed(), limit, "nobody is waited for past the limit");
        assert_eq!(
            said.last().unwrap(),
            &["quick listed 1", "stuck TimedOut", "plugin TimedOut"],
            "{said:?}"
        );
        // The plugin's own time-out was said as it came, the limit's at the limit.
        assert_eq!(said[said.len() - 2], ["quick listed 1", "stuck asking", "plugin TimedOut"]);
        let ids: Vec<_> = listed.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["q1"]);
        assert_eq!(
            missed,
            [
                MissedListing { name: "Stuck".into(), miss: ListingMiss::TimedOut },
                MissedListing { name: "Plugin".into(), miss: ListingMiss::TimedOut },
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_source_that_cannot_choose_the_title_says_so_not_that_it_lacks_the_show() {
        let registry = ProviderRegistry::new(vec![
            searched("drift", false).named("Drift").arc(),
            lacking("void").named("Void").with_hits(Vec::new()).arc(),
        ]);
        let (said, _, missed) = progress_from(&registry, SOURCES_LIMIT).await;
        assert_eq!(said.last().unwrap(), &["drift Ambiguous", "void NoMatch"]);
        assert_eq!(
            missed[0],
            MissedListing { name: "Drift".into(), miss: ListingMiss::Ambiguous }
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_slate_nobody_listens_to_any_more_stops_asking() {
        let source =
            lacking("slow").named("Slow").with_latency(std::time::Duration::from_secs(9));
        let calls = source.call_count();
        let registry = ProviderRegistry::new(vec![source.arc()]);
        let store = Store::open_in_memory().unwrap();
        store
            .cache_media(AnilistId::new(900_201), &show(false).to_string(), now_epoch())
            .unwrap();
        let http = kaeri_net::HttpClient::offline(&NetworkConfig::default()).unwrap();
        let meta = Meta::new(AniList::new(http, 30), None, store.clone());
        let began = tokio::time::Instant::now();
        let mut told = 0;
        let (listed, missed) = source_slate(
            &meta,
            &store,
            &registry,
            AnilistId::new(900_201),
            "3",
            kaeri_core::media::Translation::Sub,
            SOURCES_LIMIT,
            |_| {
                told += 1;
                false
            },
        )
        .await
        .expect("a slate");
        assert_eq!(told, 1, "only the first rows were said");
        assert_eq!(began.elapsed(), std::time::Duration::ZERO, "nothing was waited for");
        assert_eq!(
            calls.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "the source was never asked"
        );
        assert!(listed.is_empty() && missed.is_empty());
    }

    /// Meta, store and sources for the cached show, offline.
    fn offline(sources: Vec<MockProvider>) -> (Meta, Store, ProviderRegistry) {
        let store = Store::open_in_memory().unwrap();
        store
            .cache_media(AnilistId::new(900_201), &show(false).to_string(), now_epoch())
            .unwrap();
        let http = kaeri_net::HttpClient::offline(&NetworkConfig::default()).unwrap();
        let meta = Meta::new(AniList::new(http, 30), None, store.clone());
        let registry =
            ProviderRegistry::new(sources.into_iter().map(MockProvider::arc).collect());
        (meta, store, registry)
    }

    #[tokio::test]
    async fn a_release_found_for_a_switch_is_its_source_s_and_written_down_nowhere() {
        let id = AnilistId::new(900_201);
        let url = "https://brook.example/r2/3.m3u8";
        let stream = kaeri_core::stream::Stream::new(url, kaeri_core::stream::StreamKind::Hls);
        let (meta, store, registry) = offline(vec![
            lacking("alpha").named("Alpha"),
            lacking("brook").named("Brook").with_source_streams("r2", vec![stream]),
        ]);
        let playback = kaeri_core::config::PlaybackConfig::default();
        let find = |release| {
            crate::playback::switch::find(&meta, &store, &registry, id, "3", release, &playback)
        };

        let found = find(("brook", "r2")).await.expect("the release plays");
        let urls: Vec<_> = found.iter().map(|s| s.url.as_str()).collect();
        assert_eq!(urls, [url]);
        // A pick in the player is for this episode only: no source or release is pinned.
        assert_eq!(store.provider_preference(id).unwrap(), None);
        assert_eq!(store.release_preference(id).unwrap(), None);

        // A release the source refuses says why, and still pins nothing.
        let refused = find(("brook", "r9")).await.expect_err("no such release");
        assert!(!refused.english().is_empty());
        assert_eq!(store.provider_preference(id).unwrap(), None);
    }

    /// A torrent session that reaches nothing: through a fixture proxy, whose check passes
    /// without connecting, so DHT is off, and with no torrent in it.
    async fn quiet_session(
        dir: &std::path::Path,
    ) -> std::sync::Arc<kaeri_providers::torrent::TorrentSession> {
        let route =
            kaeri_providers::proxy::TorrentRoute::fixed(Some("socks5://127.0.0.1:9".into()))
                .unwrap();
        route.verify().await;
        std::sync::Arc::new(
            kaeri_providers::torrent::TorrentSession::start(
                route,
                dir.join("torrents"),
                dir.join("dht.json"),
                "tok".into(),
            )
            .await
            .expect("a session with nothing to reach"),
        )
    }

    /// A chain of one source that names torrents, Harbor, which has episode 3 as a web stream
    /// and one release of it.
    fn harbor() -> ProviderRegistry {
        let release = kaeri_core::traits::SourceCandidate {
            id: "r1".into(),
            provider_id: "harbor".into(),
            provider_name: String::new(),
            title: "The Hidden Star - 03 (1080p)".into(),
            quality: Some(1080),
            label: None,
            size: None,
            dual_audio: false,
            dubbed: false,
            auto_pick: true,
        };
        let source =
            searched("harbor", true).named("Harbor").torrents().with_sources(vec![release]);
        ProviderRegistry::new(vec![source.arc()])
    }

    #[tokio::test]
    async fn with_torrents_on_and_starting_a_play_waits_for_the_session_then_asks() {
        let registry = harbor();
        registry.torrents().starting();
        let scratch = tempfile::tempdir().unwrap();
        let session = quiet_session(scratch.path()).await;
        let torrents = registry.torrents().clone();
        let up = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            torrents.set(Some(session), Vec::new());
        });
        let (streams, _) =
            play_from(&registry, show(false), "3").await.expect("Harbor plays it");
        up.await.unwrap();
        let urls: Vec<_> = streams.iter().map(|s| s.url.as_str()).collect();
        assert_eq!(urls, ["https://harbor.example/3.m3u8"]);
    }

    #[tokio::test]
    async fn with_torrents_on_and_starting_the_picker_waits_for_the_session_then_asks() {
        let registry = harbor();
        registry.torrents().starting();
        let scratch = tempfile::tempdir().unwrap();
        let session = quiet_session(scratch.path()).await;
        let torrents = registry.torrents().clone();
        let up = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            torrents.set(Some(session), Vec::new());
        });
        let (listed, missed) = slate_from(&registry).await;
        up.await.unwrap();
        assert_eq!(listed.len(), 1, "{missed:?}");
        assert!(missed.is_empty(), "{missed:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_still_starting_after_the_wait_is_said_to_be_starting_not_off() {
        let registry = harbor();
        registry.torrents().starting();
        let began = tokio::time::Instant::now();
        let (listed, missed) = slate_from(&registry).await;
        assert!(
            began.elapsed() >= kaeri_providers::torrent::bridge::SESSION_WAIT,
            "it waited for the session"
        );
        assert!(listed.is_empty());
        assert_eq!(
            missed,
            [MissedListing {
                name: "Harbor".into(),
                miss: ListingMiss::HeldBack { why: SourceHold::TorrentsStarting },
            }]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_source_ahead_of_one_that_names_torrents_plays_without_waiting_for_the_session() {
        let web = searched("brook", true).named("Brook");
        let registry = ProviderRegistry::new(vec![web.arc(), harbor().all().remove(0)]);
        registry.torrents().starting();
        let began = tokio::time::Instant::now();
        let (streams, _) =
            play_from(&registry, show(false), "3").await.expect("Brook plays it");
        assert_eq!(began.elapsed(), std::time::Duration::ZERO, "nothing waited");
        let urls: Vec<_> = streams.iter().map(|s| s.url.as_str()).collect();
        assert_eq!(urls, ["https://brook.example/3.m3u8"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_that_could_not_start_is_said_so_not_off() {
        let registry = harbor();
        registry.torrents().failed();
        let began = tokio::time::Instant::now();
        let (_, missed) = slate_from(&registry).await;
        assert_eq!(began.elapsed(), std::time::Duration::ZERO, "nothing is coming to wait for");
        assert_eq!(
            missed,
            [MissedListing {
                name: "Harbor".into(),
                miss: ListingMiss::HeldBack { why: SourceHold::TorrentsFailed },
            }]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn with_torrents_off_a_source_that_names_them_is_said_off_at_once() {
        let registry = harbor();
        let began = tokio::time::Instant::now();
        let (listed, missed) = slate_from(&registry).await;
        assert!(
            began.elapsed() < std::time::Duration::from_secs(1),
            "nothing is coming to wait for"
        );
        assert!(listed.is_empty());
        assert_eq!(
            missed,
            [MissedListing {
                name: "Harbor".into(),
                miss: ListingMiss::HeldBack { why: SourceHold::TorrentsOff },
            }]
        );
    }

    /// A title whose episode `next` airs `in_secs` after the moment `now` it was asked for.
    fn airing(next: u32, now: i64, in_secs: i64) -> kaeri_meta::Media {
        serde_json::from_value(serde_json::json!({
            "id": 154_587,
            "nextAiringEpisode": {
                "episode": next,
                "airingAt": now + in_secs,
                "timeUntilAiring": in_secs,
            },
        }))
        .unwrap()
    }

    /// Two hours east, as the reader is.
    fn zone() -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::fixed(jiff::tz::offset(2))
    }

    /// Unix seconds for a local time in [`zone`].
    fn local(at: &str) -> i64 {
        let civil: jiff::civil::DateTime = at.parse().unwrap();
        civil.to_zoned(zone()).unwrap().timestamp().as_second()
    }

    #[test]
    fn an_episode_yet_to_air_is_said_by_when_it_airs_where_the_reader_is() {
        // Wednesday 21 October 2026, ten in the morning.
        let now = local("2026-10-21T10:00");
        let said = |next, in_secs, episode| {
            not_aired_in(&airing(next, now, in_secs), episode, &zone()).map(|msg| msg.english())
        };
        assert_eq!(
            said(4, 8 * HOUR + 1_800, "4").as_deref(),
            Some("Episode 4 airs today at 18:30.")
        );
        assert_eq!(
            said(4, 15 * HOUR, "4").as_deref(),
            Some("Episode 4 airs tomorrow at 01:00.")
        );
        let saturday = local("2026-10-24T18:30") - now;
        assert_eq!(
            said(4, saturday, "4").as_deref(),
            Some("Episode 4 airs in 3 days at 18:30.")
        );
        let fortnight = local("2026-11-02T18:30") - now;
        assert_eq!(
            said(4, fortnight, "4").as_deref(),
            Some("Episode 4 airs on 2026-11-02 at 18:30.")
        );
        // One after it has not aired either, and is told when the next one is.
        assert_eq!(
            said(4, saturday, " 6").as_deref(),
            Some("Episode 6 hasn't aired yet. Episode 4 airs in 3 days at 18:30.")
        );
    }

    #[test]
    fn an_episode_further_out_is_said_by_its_own_broadcast() {
        let now = local("2026-10-21T10:00");
        let saturday = local("2026-10-24T18:30");
        // The next is episode 4 on Saturday; 5 and 6 are on the schedule the weeks after.
        let media: kaeri_meta::Media = serde_json::from_value(serde_json::json!({
            "id": 154_587,
            "nextAiringEpisode": {
                "episode": 4,
                "airingAt": saturday,
                "timeUntilAiring": saturday - now,
            },
            "upcoming": { "nodes": [
                { "episode": 4, "airingAt": saturday },
                { "episode": 5, "airingAt": saturday + 7 * 24 * HOUR },
                { "episode": 6, "airingAt": saturday + 14 * 24 * HOUR },
            ] },
            "aired": [{ "episode": 3, "airingAt": saturday - 7 * 24 * HOUR }],
        }))
        .unwrap();
        let said = |episode| not_aired_in(&media, episode, &zone()).map(|msg| msg.english());
        assert_eq!(said("4").as_deref(), Some("Episode 4 airs in 3 days at 18:30."));
        assert_eq!(said("5").as_deref(), Some("Episode 5 airs on 2026-10-31 at 18:30."));
        assert_eq!(said("6").as_deref(), Some("Episode 6 airs on 2026-11-07 at 18:30."));
        // Past what the schedule carries, the next one is what can be said.
        assert_eq!(
            said("9").as_deref(),
            Some("Episode 9 hasn't aired yet. Episode 4 airs in 3 days at 18:30.")
        );
        // Out already.
        assert_eq!(said("3"), None);
    }

    #[test]
    fn an_episode_the_schedule_does_not_rule_out_is_looked_up() {
        let now = local("2026-10-21T10:00");
        let said = |next, in_secs, episode| {
            not_aired_in(&airing(next, now, in_secs), episode, &zone()).map(|msg| msg.english())
        };
        // Aired already, or due by now with the schedule not yet moved on.
        assert_eq!(said(4, HOUR, "3"), None);
        assert_eq!(said(4, 0, "4"), None);
        assert_eq!(said(4, -HOUR, "5"), None);
        // Not a number the schedule counts.
        assert_eq!(said(4, HOUR, "4.5"), None);
        assert_eq!(said(4, HOUR, "OVA"), None);
        // No schedule at all: finished, or not announced.
        let finished: kaeri_meta::Media =
            serde_json::from_value(serde_json::json!({ "id": 1 })).unwrap();
        assert_eq!(not_aired_in(&finished, "13", &zone()), None);
    }
}
