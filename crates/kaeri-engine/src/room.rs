//! The room: watching together with no host. One task beside the engine holds the room's link
//! (`kaeri_room::link`), its state (`kaeri_room::Room`), the seat playbacks take (the same
//! [`PartyHub`](crate::playback::seat::PartyHub) as before), and the conversation, and tells the
//! front end the room as it stands. Built with the `room` feature. See `docs/room-protocol.md`.

use std::{collections::HashMap, time::Duration};

use kaeri_core::ids::AnilistId;
use kaeri_meta::Meta;
use kaeri_model::{
    Msg,
    event::Event,
    room::{
        CARRY_ON_AFTER_MS, DEFAULT_RELAYS, MoveCandidate, OldInvite, PausedFor, Reaction,
        RelayHealth, RoomCarriedOn, RoomCommand, RoomConnection, RoomEpisode, RoomEpisodeInfo,
        RoomGlimpse, RoomLeftWhy, RoomMember, RoomMessage, RoomMessageKind, RoomMoveOffer,
        RoomMoved, RoomRecent, RoomRelaySettings, RoomShare, RoomStartKind, RoomUpNext,
        RoomView, SPARE_RELAYS, WaitReason, base64url, clock, unbase64url,
    },
};
use kaeri_room::{
    Happening, Reason, Room, Word,
    keys::{Identity, RoomKeys, pk8},
    link::{self, Heard, Link, Out},
    wire::{self, Body, Cause, Ep, Message, Mid, MovePayload, MoveTo, StateCode, Status, Up},
};
use tokio::sync::mpsc;

use crate::{
    outbox::Outbox,
    playback::seat::{MovingOn, SeatCue, SeatMessage, SeatReport},
    room_chat::Chat,
    services::Services,
    state::EngineState,
};

/// How long a newcomer waits for a sync answer before it is the room.
const SYNC_WAIT: Duration = Duration::from_secs(3);
/// The heartbeat, and the faster one while this device is waited for.
const HEARTBEAT_MS: i64 = 15_000;
/// The task's tick (every 500 ms) or a player sample this long after the last one: the engine
/// was asleep meanwhile (Android's Doze, a laptop's sleep), while the player may have played on.
const ASLEEP_AFTER_MS: i64 = 3_000;
/// A body from the room heard no later than this (by its member's own delays) is the room as it
/// is now: what a player held at normal speed since the engine slept waits for.
const HEARD_FRESH_MS: i64 = 2_000;
/// After a new invite's key, Hello again this long after the first: members still moving to
/// the new key missed the first, and hold an older proof to answer newcomers with.
const REHELLO_MS: i64 = 2_000;
const HEARTBEAT_WAITED_MS: i64 = 5_000;
/// A pause taken as the viewer's this soon before the app goes to the background was the
/// system's, and is withdrawn.
const SYSTEM_PAUSE_MS: i64 = 300;
/// A stall this long reads Buffering, and may hold the room.
const STALL_GRACE_MS: i64 = 1_500;
/// A member who stalled twice in this long doesn't hold the room again.
const STALL_REPEAT_MS: i64 = 600_000;
/// A Move offer lasts this long.
const OFFER_LIFE_MS: i64 = 600_000;
/// The app's version as a Hello says it.
const APP: &str = "0.6";

/// What the engine tells the room's task.
enum Control {
    Command(RoomCommand),
    /// The app quits: say Leave, see it go to a relay (or give up after [`QUIT_WAIT`]), and
    /// answer. The only Leave a quit sends: channels that just close are a crash's (F62).
    Quit(tokio::sync::oneshot::Sender<()>),
    /// The sources check for the room's episode found nothing here.
    NoSource,
    /// This device's own Up next point came: its player asked for the room's next episode,
    /// this one. Taken only while it is still the room's next: by the time the room hears it,
    /// the room may already be on it (Play next now, or the room's own Up next).
    UpNextPoint(Ep),
    /// The app went to the background or came back.
    Phase(kaeri_model::command::AppState),
    /// The network path changed: open the sockets again. `offline`: to no network at all.
    Network {
        offline: bool,
    },
    /// This device's name changed in Settings: `name` is the one to go by now, the device's
    /// kind when `chosen` is false.
    Rename {
        name: String,
        chosen: bool,
    },
}

/// The room's episode and the one after it, as the task last saw them.
type Episodes = std::sync::Arc<std::sync::Mutex<Option<(Ep, Option<Ep>)>>>;

/// The room going, as the engine steers it.
pub struct Running {
    control: mpsc::UnboundedSender<Control>,
    episodes: Episodes,
    /// A scene holds this device as Choosing (testing builds only).
    held: Held,
    place: Place,
}

/// Whether a scene holds this device as Choosing, as the engine reads it.
type Held = std::sync::Arc<std::sync::atomic::AtomicBool>;

/// The room's place as the task last saw it, for the engine's plays: the episode, the second,
/// when (epoch ms), and whether the room was playing on from there.
type Place = std::sync::Arc<std::sync::Mutex<Option<(Ep, f64, i64, bool)>>>;

/// How long this device's own look at a room is known as its own, ms: a join just after it
/// hears what the look said, handed on by the relays (session F96).
const OWN_LOOK_KEPT_MS: i64 = 30_000;

/// The member ids this device's looks used, by room, as they were said: a look speaks as a
/// throwaway member, and a join right after it hears that member's request, 0.66 s old, as
/// "Someone" asking (session F96, R2). The engine's, shared with its looks and its room's task.
#[derive(Clone, Default)]
pub struct OwnLooks(std::sync::Arc<std::sync::Mutex<Vec<(String, String, i64)>>>);

impl OwnLooks {
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<(String, String, i64)>> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A look at `room_id` speaks as `mid`, at `now`.
    fn add(&self, room_id: &str, mid: &str, now: i64) {
        let mut kept = self.lock();
        kept.retain(|(_, _, at)| now - at <= OWN_LOOK_KEPT_MS);
        kept.push((room_id.to_owned(), mid.to_owned(), now));
    }

    /// Whether `mid` in `room_id` is one of this device's own recent looks.
    fn is_own(&self, room_id: &str, mid: &str, now: i64) -> bool {
        self.lock().iter().any(|(room, look, at)| {
            room == room_id && look == mid && now - at <= OWN_LOOK_KEPT_MS
        })
    }
}

/// Where a play of episode `episode` of `id` opens while a room is going: never this device's
/// own resume point, but the room's place on the room's episode (`Some(at)`), or the start
/// (`None`) before play and on any other episode. `None` outside a room.
pub fn opens_at(id: AnilistId, episode: &str, engine: &EngineState) -> Option<Option<f64>> {
    let running = going(engine)?;
    let place = running.place.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    let at = place.and_then(|(ep, pos, at, playing)| {
        let pos = if playing { pos + (now_ms() - at).max(0) as f64 / 1000.0 } else { pos };
        (ep == Ep(id.get(), episode.to_owned()) && pos > 0.5).then_some(pos)
    });
    Some(at)
}

/// Whether a scene holds this device as Choosing: the app's real play finding no source is not
/// said over the picker the scene shows (testing builds only; never in a product build).
pub fn held_choosing(engine: &EngineState) -> bool {
    going(engine).is_some_and(|r| r.held.load(std::sync::atomic::Ordering::Relaxed))
}

impl Running {
    fn going(&self) -> bool {
        !self.control.is_closed()
    }
}

fn going(engine: &EngineState) -> Option<&Running> {
    engine.room.as_ref().filter(|running| running.going())
}

/// The clock rooms run on: epoch milliseconds, or the stopped moment of a scene recording.
pub fn now_ms() -> i64 {
    if let Some(at) = crate::clock::stopped() {
        return at * 1000;
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// A room command from the front end.
pub fn command(
    command: RoomCommand,
    engine: &mut EngineState,
    services: &Services,
    tx: &Outbox,
) {
    match command {
        RoomCommand::Lobby { invite, name, pick, anyway } => {
            join(invite.as_deref(), name, pick, anyway, engine, services, tx);
        }
        // A look never leaves the room this device is in: it fails as a look.
        RoomCommand::PeekInvite { invite } => match target(&invite) {
            Ok(target) => peek(target, Look::Invite(invite), engine, services, tx),
            Err(why) => look_failed(Look::Invite(invite), String::new(), why, tx),
        },
        RoomCommand::Rejoin { room_id } => match recent(&room_id, services) {
            Some((target, stored)) => {
                let start = Start::Join { anyway: false, invite: false };
                // The name the room was last joined under is kept only when it is the one the
                // person chose: a stored "kaeri" or a kind word ("Mac", "Guest") is never theirs,
                // and given back would be saved as theirs (F79).
                let chosen = engine.config.effective().room.chosen_name();
                let name = chosen.filter(|c| *c == stored.trim()).map(str::to_owned);
                begin(target, start, name, engine, services, tx);
            }
            None => gone(room_id, tx),
        },
        RoomCommand::LookIn { room_id } => match recent(&room_id, services) {
            Some((target, _)) => peek(target, Look::Recent(room_id), engine, services, tx),
            None => gone(room_id, tx),
        },
        RoomCommand::LoadRecent => {
            // A failed read is said, not shown as an empty list: Recent rooms read empty on
            // Linux at a relaunch while the store held the room (R1, step 13).
            let rooms = services.store.recent_rooms().unwrap_or_else(|e| {
                tracing::warn!(error = %e, "room: couldn't read the recent rooms");
                Vec::new()
            });
            let rooms = rooms
                .into_iter()
                .map(|r| RoomRecent {
                    room_id: r.room_id,
                    id: r.anilist_id,
                    title: r.title,
                    episode: r.episode,
                    names: r.names,
                    last_at: r.last_at,
                    cover_url: r.cover_url,
                })
                .collect();
            let _ = tx.send(Event::RoomRecent(rooms));
        }
        RoomCommand::ForgetRoom { room_id } => {
            if let Err(e) = services.store.forget_room(&room_id) {
                tracing::warn!(error = %e, "room: couldn't forget a recent room");
            }
        }
        RoomCommand::LoadRelays => relays(engine, tx),
        RoomCommand::SetSpareRelays { relays: list } => {
            let list = list.into_iter().filter(|r| kaeri_model::room::valid_relay(r)).collect();
            crate::settings::save_room_spares(list, engine, services, tx);
            // A room going swaps in the new spares from now on.
            if let Some(running) = going(engine) {
                let relays = spares(engine);
                let _ = running
                    .control
                    .send(Control::Command(RoomCommand::SetSpareRelays { relays }));
            }
            relays(engine, tx);
        }
        RoomCommand::SetRelays { relays: list } => {
            let list = list.into_iter().filter(|r| kaeri_model::room::valid_relay(r)).collect();
            crate::settings::save_room_relays(list, engine, services, tx);
            relays(engine, tx);
        }
        RoomCommand::HideChat { hidden } => {
            // Kept for every room on this device, and told to the one going.
            crate::settings::save_hide_chat(hidden, engine, services, tx);
            if let Some(running) = going(engine) {
                let _ =
                    running.control.send(Control::Command(RoomCommand::HideChat { hidden }));
            }
        }
        RoomCommand::Rename { name } => {
            // One name for every room on this device, kept, and taken by the one going at once.
            let name = kaeri_room::name::clean(&name);
            crate::settings::save_room_name(name, engine, services, tx);
            let view = name_view(engine);
            if let Some(running) = going(engine) {
                let chosen = view.chosen.is_some();
                let name = view.chosen.clone().unwrap_or_else(|| view.device.clone());
                let _ = running.control.send(Control::Rename { name, chosen });
            }
            let _ = tx.send(Event::RoomName(view));
        }
        RoomCommand::LoadName => {
            let _ = tx.send(Event::RoomName(name_view(engine)));
        }
        RoomCommand::Leave => {
            if let Some(running) = going(engine) {
                let _ = running.control.send(Control::Command(RoomCommand::Leave));
            }
            engine.room = None;
        }
        other => {
            if let Some(running) = going(engine) {
                let _ = running.control.send(Control::Command(other));
            }
        }
    }
}

fn relays(engine: &EngineState, tx: &Outbox) {
    let _ = tx.send(Event::RoomRelays(RoomRelaySettings {
        defaults: shown(&DEFAULT_RELAYS),
        spares: spares(engine),
        default_spares: shown(&SPARE_RELAYS),
        chosen: engine.config.effective().room.relays.clone(),
    }));
}

/// A testing build's rooms on the built-in relays and spares a release has, with a line in the
/// log for each sync step ([`session_log`]): the Fixtures apps' cross-device session on the
/// public relays turns it on at launch. Off in every other testing run; a release build has
/// no such switch.
/// The switch is [`kaeri_room::session_log`]'s, so the relay pool logs what it drops too.
#[cfg(feature = "testing")]
pub fn testing_public_relays() {
    kaeri_room::testing_session_log();
}

/// Whether the room writes its sync steps to the log: the cross-device session only.
fn session_log() -> bool {
    kaeri_room::session_log()
}

/// A start count's release later than this after its zero plays from the room's place (F76), ms.
const RELEASE_LATE_MS: i64 = 50;
/// A player still on another episode this long after the room's changed here missed the room's
/// RoomStarted (session F77: said while Android slept, it played on alone for 4 minutes): said
/// again, once for that write, ms.
const RESTART_AFTER_MS: i64 = 10_000;

/// A joiner by a link that no one has answered this long (no sync answer, nothing from another
/// member written since it came) leaves, saying so: past a heartbeat and its jitter.
const NO_ANSWER_AFTER_JOIN_MS: i64 = 20_000;
/// Every device in this process that took the room's place as its own, by member id.
#[cfg(feature = "testing")]
static SELF_PLACED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// How many times the device with member id `mid` took the room's place as its own (no one
/// answered it): a room of unsure devices settles with one doing so (session F88b). Testing
/// builds only.
#[cfg(feature = "testing")]
pub fn testing_self_placings(mid: &str) -> usize {
    SELF_PLACED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .filter(|m| *m == mid)
        .count()
}

/// A word written this long before this device's join began still counts as since it came:
/// clocks a little apart, as the corrected `t` may still be.
const SINCE_CAME_SLACK_MS: i64 = 2_000;
/// An unanswered join by a link asks the room again this often while it waits.
const SYNC_ASK_AGAIN_MS: i64 = 5_000;
/// A device unsure of its place, with everyone else present asking too, takes its turn after
/// this long ([`Task::everyone_unsure`]), ms. With its last ask and [`SYNC_WAIT`], a room of
/// unsure devices settles in about 10 s (session F88b).
const UNSURE_GIVE_UP_MS: i64 = 6_000;
/// And this much later for each device before it in the order: the first, placed, answers the
/// asks it held at once, so the next has its place long before its own turn, ms.
const UNSURE_STEP_MS: i64 = 4_000;
/// Another member's ask this recent says it is unsure too, ms.
const ASKED_FRESH_MS: i64 = 12_000;
/// A paused player this near the room's place is there, s: as near as a cue's frame must be.
const READY_WITHIN_S: f64 = 1.5;
/// A paused seat off the room's place is cued there again at most this often, ms.
const READY_RECUE_MS: i64 = 5_000;

/// Up next's count is taken to have run out within this of its end, seconds: a device's 500 ms
/// tick ends it a little early or late.
const COUNT_SLACK_SECONDS: f64 = 1.0;

/// A jump the player makes this soon after this seat applied someone's write, or wrote one
/// itself, is the player settling on it, never the viewer's seek (unless the app's controls
/// asked for a seek after that write), ms.
const SETTLING_MS: i64 = 1_000;

/// A seat whose player played to its end is at the room's end while both the room's place and
/// where it ended are within this of its file's known length: it waits there for Up next.
/// Further back, or with no length known, its player has closed short of the room (session F71).
const END_SLACK_S: f64 = 10.0;

/// The longest a new room started from this device's player waits for that player's seat, ms.
const SEAT_WAIT_MS: u64 = 3_000;

/// A paused room resuming moves a player held further than this from its place, seconds.
const RESUME_ALIGN_SECONDS: f64 = 0.25;
/// A follower further than this from where someone paused the room is moved there, paused
/// (session F4b: heard 0.7 to 1 s late, players rested up to 0.58 s past the pauser).
const PAUSE_ALIGN_SECONDS: f64 = 0.1;

/// How often the session's log says where the player is, between its corrections.
const SESSION_LOG_EVERY_MS: i64 = 2_000;

/// A message's name for the session's log, without what it carries (a chat line's text).
fn message_kind(m: &Message) -> String {
    let said = format!("{m:?}");
    said.split(|c: char| !c.is_alphanumeric()).next().unwrap_or_default().to_owned()
}

/// Who wrote a body, for the session log: the member's name once known here, else the start of
/// their member id, which later lines name; a look as one, never a member (R1r, E15/E16: both
/// read "Someone").
fn log_from(name: Option<&str>, mid: &str, look: bool) -> String {
    let id: String = mid.chars().take(8).collect();
    match name {
        _ if look => format!("look:{id}"),
        Some(name) => named(name),
        None => format!("mid:{id}"),
    }
}

/// A built-in relay list as Settings shows it. Testing builds (the apps' Fixtures, shots) show
/// made-up hosts, never real ones, unless the cross-device session asked for the real ones.
fn shown(list: &[&str; 3]) -> Vec<String> {
    #[cfg(feature = "testing")]
    if !session_log() {
        let base = if list == &SPARE_RELAYS { 4 } else { 1 };
        return (base..base + 3).map(|n| format!("wss://relay-{n}.example")).collect();
    }
    list.iter().map(|r| (*r).to_owned()).collect()
}

/// The spares in use: Settings' own, or the built-in ones.
fn spares(engine: &EngineState) -> Vec<String> {
    engine.config.effective().room.spare_relays.clone().unwrap_or_else(|| shown(&SPARE_RELAYS))
}

/// How long a quit waits for its Leave to reach a relay.
const QUIT_WAIT: Duration = Duration::from_millis(1_500);

/// The app quits: the room is told this device left, and the mark goes. Answers once the Leave
/// went to a relay, or [`QUIT_WAIT`] is up; `None` with no room going.
pub fn quit(engine: &mut EngineState) -> Option<tokio::sync::oneshot::Receiver<()>> {
    let running = engine.room.take()?;
    let (done, left) = tokio::sync::oneshot::channel();
    running.control.send(Control::Quit(done)).ok()?;
    Some(left)
}

/// The engine lets go of the room's task as when the system ends the app (testing builds only):
/// its channels close and nothing more. See [`Control::Quit`].
#[cfg(feature = "testing")]
pub fn lose(engine: &mut EngineState) {
    drop(engine.room.take());
}

/// Another room takes this one's place, or this device leaves it.
pub fn leave(engine: &mut EngineState) {
    if let Some(running) = engine.room.take() {
        let _ = running.control.send(Control::Command(RoomCommand::Leave));
    }
}

/// How long a farewell waits for a relay, and then for one to take the Leave.
const FAREWELL_WAIT: Duration = Duration::from_secs(10);
/// Whether the farewell's timings are a test's: a testing build on the fake room, never one on
/// the public relays (the Fixtures apps' cross-device session), which keeps a release's.
fn short_timings() -> bool {
    cfg!(feature = "testing") && !session_log()
}

/// How often a room this device is in stamps itself alive in the kept row (see
/// [`kaeri_store::Store::room_alive`]): a heartbeat's period; a second on the fake room, so a
/// test sees a stamp lapse in seconds.
fn alive_every_ms() -> i64 {
    if short_timings() { 1_000 } else { 15_000 }
}

/// A stamp this old is a room nobody keeps alive any more: four stamps missed.
fn alive_lapsed_ms() -> i64 {
    4 * alive_every_ms()
}

/// After launch, how long a farewell holds: an app that rejoins at once calls it off first.
fn farewell_hold() -> Duration {
    Duration::from_secs(if short_timings() { 1 } else { 5 })
}

/// A farewell under way, for [`begin`] to call off: its task, and a flag it reads before each
/// thing it sends (an abort can't take back what is already queued on the link).
pub struct Farewell {
    task: tokio::task::AbortHandle,
    off: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Farewell {
    fn call_off(&self) {
        self.off.store(true, std::sync::atomic::Ordering::SeqCst);
        self.task.abort();
    }
}

/// Session F5: the kept rooms this device was still in when the app last ran, the system having
/// ended it without a word, are told now that it left, so the others see it go at once and not
/// after 3 or 10 minutes of silence.
///
/// A room is still in use while its stamp is fresh: another launch on the same data (the
/// terminal app beside the desktop one, a second Fixtures build) may be in it now, so a room is
/// told only once its stamp has lapsed ([`alive_lapsed_ms`]), looked at again just before. A
/// stamp older than the backstop (a background member's 10 minutes) needs no word: the others
/// read Left already, so the mark just goes. Told as the same member (the kept identity), by a
/// Hello that proves it and only binds its session ("bye") and a Leave. A room no relay could be
/// told keeps its mark, for the next launch. Joining one again calls its farewell off.
pub fn farewell(engine: &mut EngineState, services: &Services) {
    let rooms = match services.store.seated_rooms() {
        Ok(rooms) => rooms,
        Err(e) => {
            tracing::warn!(error = %e, "room: couldn't read the rooms left without a word");
            return;
        }
    };
    for (kept, alive_at) in rooms {
        let room_id = kept.room_id.clone();
        let age = now_ms() - alive_at;
        if age > kaeri_room::room::LEFT_AFTER_BACKGROUND {
            farewell_log(
                &room_id,
                format_args!("age_ms={age} past the backstop: cleared, nothing said"),
            );
            let _ = services.store.left_room_since(&room_id, alive_at);
            continue;
        }
        let (Some((target, name)), Some(identity)) =
            (recent(&room_id, services), Identity::from_secret_hex(&kept.identity))
        else {
            farewell_log(
                &room_id,
                format_args!("age_ms={age} unreadable: cleared, nothing said"),
            );
            let _ = services.store.left_room_since(&room_id, alive_at);
            continue;
        };
        farewell_log(
            &room_id,
            format_args!(
                "age_ms={age} lapse_ms={} hold_ms={}",
                alive_lapsed_ms(),
                farewell_hold().as_millis()
            ),
        );
        let store = services.store.clone();
        let spares = spares(engine);
        let id = room_id.clone();
        let off = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let called_off = std::sync::Arc::clone(&off);
        let task = tokio::spawn(async move {
            tokio::time::sleep(farewell_hold()).await;
            let Some(at) = lapsed(&store, &id).await else {
                farewell_log(
                    &id,
                    format_args!("left, rejoined or past the backstop meanwhile: nothing said"),
                );
                return;
            };
            farewell_log(
                &id,
                format_args!("stamp lapsed age_ms={}: telling the room", now_ms() - at),
            );
            let Some(link) = room_up(target, spares).await else {
                farewell_log(&id, format_args!("no relay answered: kept for the next launch"));
                return;
            };
            // Still to be told, right before each send: not called off (a rejoin here), and not
            // alive again (a rejoin, or another launch on the same data, stamps it).
            let still = || {
                !called_off.load(std::sync::atomic::Ordering::SeqCst)
                    && store.room_alive_at(&id).ok().flatten() == Some(at)
            };
            if say_left(link, &identity, name, still).await {
                farewell_log(&id, format_args!("Hello (bye) and Leave sent"));
                let _ = store.left_room_since(&id, at);
            } else {
                farewell_log(
                    &id,
                    format_args!("called off or alive again before a send: nothing more said"),
                );
            }
        });
        engine.room_farewells.insert(room_id, Farewell { task: task.abort_handle(), off });
    }
}

/// A farewell's step in the session log (the cross-device session only): what it decided for
/// room `id` (its first 8 characters) and why.
fn farewell_log(id: &str, step: std::fmt::Arguments<'_>) {
    if session_log() {
        tracing::info!(target: kaeri_room::SESSION, "farewell room={} {step}", &id[..id.len().min(8)]);
    }
}

/// Wait until room `id`'s stamp has lapsed, and say it; `None` when the room is left, gone or
/// past the backstop meanwhile (its mark then cleared).
async fn lapsed(store: &kaeri_store::Store, id: &str) -> Option<i64> {
    loop {
        let at = store.room_alive_at(id).ok().flatten()?;
        // A clock set back since the stamp reads as no time at all, never as a long wait.
        let age = (now_ms() - at).max(0);
        if age > kaeri_room::room::LEFT_AFTER_BACKGROUND {
            let _ = store.left_room_since(id, at);
            return None;
        }
        if age > alive_lapsed_ms() {
            return Some(at);
        }
        let left = (alive_lapsed_ms() - age).clamp(0, alive_lapsed_ms()) as u64 + 100;
        tokio::time::sleep(Duration::from_millis(left)).await;
    }
}

/// A link to `target`'s room with a relay up, or `None`.
async fn room_up(target: Target, spares: Vec<String>) -> Option<Link> {
    let mut link = link::open(target.secret, target.relays.clone(), spares).await.ok()?;
    let up = tokio::time::timeout(FAREWELL_WAIT, async {
        loop {
            match link.heard.recv().await {
                Some(Heard::Up { relays_up }) if relays_up > 0 => return true,
                Some(_) => {}
                None => return false,
            }
        }
    });
    matches!(up.await, Ok(true)).then_some(link)
}

/// How long the link is kept open after the Leave, for its relays to take it.
const FAREWELL_SENT: Duration = Duration::from_secs(2);

/// Tell the room on `link` that `identity`'s member left, each send only while `still` holds:
/// whether the Leave went out.
async fn say_left(
    link: Link,
    identity: &Identity,
    name: String,
    still: impl Fn() -> bool,
) -> bool {
    let session = link.session.pubkey();
    let me = identity.mid();
    let st = Status { s: StateCode::PlayerClosed, ..Status::default() };
    let t = link.corrected(now_ms());
    let body = |ctr: u64, m: Message| Body {
        v: wire::VERSION,
        from: session.clone(),
        mid: me.clone(),
        ctr,
        t,
        st: st.clone(),
        m,
    };
    // The room admits nothing from a session it hasn't bound to a member: a Hello proves this
    // one is the kept identity's, and "bye" says it brings nobody back.
    let idpk = identity.pubkey();
    let idsig = identity.prove(&session, &link.room_id);
    let caps = vec![wire::CAP_BYE.to_owned()];
    let hello = Message::Hello { name, app: APP.into(), caps, idpk, idsig };
    if !still() {
        return false;
    }
    let _ = link.out.send(Out::Body(body(1, hello)));
    if !still() {
        return false;
    }
    // Not a flush: a plain body, the last thing this link sends. The relays take it in their own
    // time, so the link stays a moment before it goes.
    let _ = link.out.send(Out::Body(body(2, Message::Leave)));
    if session_log() {
        tracing::info!(target: kaeri_room::SESSION, "farewell send Hello+Leave mid={me} t={t}");
    }
    tokio::time::sleep(FAREWELL_SENT).await;
    drop(link);
    true
}

/// Where a play in a room came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Play {
    /// Someone picked the episode (Episodes, in the app or the player): it goes on for everyone.
    Pick,
    /// The player rolled on by itself (Up next's Play now): the room's next is this device's Up
    /// next point, as its Up next moves everyone together, never one player on its own.
    RollOn,
}

/// A play while a room is going: the room's episode plays here (`false`); the room's next one,
/// rolled on to, is this device's Up next point; any other, and any picked, becomes the room's
/// episode. `false` with no room.
pub fn play_in_room(id: AnilistId, episode: &str, how: Play, engine: &EngineState) -> bool {
    let Some(running) = going(engine) else { return false };
    let ep = Ep(id.get(), episode.to_owned());
    let (room, next) = running
        .episodes
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
        .unzip();
    // The room's own episode plays here: it's how the app answers RoomStarted.
    if room.as_ref() == Some(&ep) {
        return false;
    }
    let control = if how == Play::RollOn && next.flatten().as_ref() == Some(&ep) {
        Control::UpNextPoint(ep)
    } else {
        Control::Command(RoomCommand::ChangeEpisode { id, episode: episode.to_owned() })
    };
    running.control.send(control).is_ok()
}

/// The app went to the background or came back: the room says so in this device's status.
pub fn app_phase(phase: kaeri_model::command::AppState, engine: &EngineState) {
    if let Some(running) = going(engine) {
        let _ = running.control.send(Control::Phase(phase));
    }
}

/// The network path changed: the room's sockets open again at once.
pub fn network_changed(engine: &EngineState, offline: bool) {
    if let Some(running) = going(engine) {
        let _ = running.control.send(Control::Network { offline });
    }
}

/// A room is going on this device.
pub fn is_going(engine: &EngineState) -> bool {
    going(engine).is_some()
}

/// The room's episode has no source here: this device reads No source (the reason stays here),
/// unless the source picker is open for it, which it still reads as Choosing.
pub fn no_source(engine: &EngineState) {
    if let Some(running) = going(engine) {
        let _ = running.control.send(Control::NoSource);
    }
}

/// Where a player that just opened on the room's episode is moved: the room's place, playing or
/// not, as a paused or waiting room is somewhere in the episode too. Before play the room is at
/// the start, where the player already is.
fn seat_at(playing: bool, position: Option<f64>) -> Option<f64> {
    position.filter(|&pos| playing || pos > 0.5)
}

fn random_secret() -> [u8; 16] {
    rand::random()
}

fn random_hex(bytes: usize) -> String {
    (0..bytes).map(|_| format!("{:02x}", rand::random::<u8>())).collect()
}

/// Where a room is: its secret and relays, and what the invite said.
#[derive(Debug, Clone)]
struct Target {
    secret: [u8; 16],
    relays: Vec<String>,
    by: Option<String>,
    title: Option<String>,
    /// A recent room's episode, as this device last kept it: shown until a playhead comes, and
    /// started again when nobody is there to say one.
    kept: Option<Ep>,
}

fn target(invite: &str) -> Result<Target, RoomLeftWhy> {
    match RoomShare::parse(invite) {
        Ok(Some(share)) => {
            let relays = if share.relays.is_empty() {
                link::relays_for_new_room(&[], &DEFAULT_RELAYS)
            } else {
                share.relays
            };
            // The sender's name as any heard name is: cleaned, and none when nothing is left.
            let by = share.by.map(|b| kaeri_room::name::clean(&b)).filter(|b| !b.is_empty());
            Ok(Target { secret: share.secret, relays, by, title: share.title, kept: None })
        }
        Ok(None) => Err(RoomLeftWhy::Failed { reason: Msg::RoomLookNotAnInvite }),
        Err(OldInvite::SyncplayLink | OldInvite::Code) => Err(RoomLeftWhy::OldInvite),
    }
}

/// How a room starts on this device.
#[derive(Debug, Clone)]
enum Start {
    /// Join and follow the room. `invite`: by a link (or a move), which no one answering ends;
    /// a recent room picked up again (`false`) is the room when no one else is there.
    Join { anyway: bool, invite: bool },
    /// A new room watching this episode.
    New(RoomEpisode),
    /// The first member of a moved room: same episode, from here, playing or not. `at`: when
    /// the room was at `pos`, before the new room's relays opened.
    Moved { ep: Ep, pos: f64, playing: bool, at: i64 },
}

/// After a write heard late, how long the player's cues wait for more of its burst (session
/// F25c): relays can hand a late pause and its play over in two deliveries, and the player was
/// told to pause, then to play. Within it, they go to the player once, where the room ends.
const LATE_COALESCE_MS: u64 = 300;

/// After this device refreshes its relays (back in the app, a network path change), how long
/// their reopening reads as nothing: a pool closes every socket at once and opens them again
/// within half a second (0.6.1 A4, E22: the room read Reconnecting and "2 of 3 relays aren't
/// answering" for a reopen it made itself). Still down after it, it is an outage.
const REFRESH_GRACE_MS: i64 = 3_000;

/// Back on a relay after an outage, how long what is heard is held to be taken in the order it
/// was written (session F54): the relays' stored events, newest first, and the answers to this
/// device's own sync ask come within it.
const CATCH_UP_MS: i64 = 1_000;

/// A burst of what was heard together, its events in the order they were written (session F54):
/// relays hand a seat back from an outage their stored events newest first, sync answers written
/// for someone else's ask among them. Taken as they came, the newest playhead won first and every
/// older write lost to it, saying nothing: no seek, pause or play in the feed for the whole gap.
/// Only the events move, by their `t`; the rest (relays up, their health) keeps its place.
fn in_written_order(mut burst: Vec<Heard>) -> Vec<Heard> {
    let at: Vec<usize> =
        (0..burst.len()).filter(|&i| matches!(burst[i], Heard::Body(_))).collect();
    let mut bodies: Vec<Heard> = at
        .iter()
        .map(|&i| std::mem::replace(&mut burst[i], Heard::Up { relays_up: 0 }))
        .collect();
    bodies.sort_by_key(|h| match h {
        Heard::Body(b) => b.t,
        _ => 0,
    });
    for (i, body) in at.into_iter().zip(bodies) {
        burst[i] = body;
    }
    burst
}

/// A recent room's way back in: its target and the name used there.
fn recent(room_id: &str, services: &Services) -> Option<(Target, String)> {
    let room = services.store.recent_room(room_id).ok()??;
    let secret =
        unbase64url(&room.secret).and_then(|s| <[u8; 16]>::try_from(s.as_slice()).ok())?;
    let relays = if room.relays.is_empty() {
        link::relays_for_new_room(&[], &DEFAULT_RELAYS)
    } else {
        room.relays
    };
    let kept = (!room.episode.is_empty()).then(|| Ep(room.anilist_id.get(), room.episode));
    Some((Target { secret, relays, by: None, title: Some(room.title), kept }, room.name))
}

fn gone(room_id: String, tx: &Outbox) {
    let _ = tx.send(Event::RoomLookFailed {
        room_id,
        reason: Msg::RoomLookNotKept,
        invite: None,
        why: None,
    });
}

/// What a look is into: an invite before joining it, or a recent room by its id.
enum Look {
    Invite(String),
    Recent(String),
}

/// A look into a room found nothing.
fn look_failed(look: Look, room_id: String, why: RoomLeftWhy, tx: &Outbox) {
    let reason = match &why {
        RoomLeftWhy::OldInvite => Msg::RoomLookOldInvite,
        RoomLeftWhy::Failed { reason } => reason.clone(),
        _ => Msg::RoomLookUnreachable,
    };
    let (room_id, invite) = match look {
        Look::Invite(invite) => (room_id, Some(invite)),
        Look::Recent(id) => (id, None),
    };
    let _ = tx.send(Event::RoomLookFailed { room_id, reason, invite, why: Some(why) });
}

fn join(
    invite: Option<&str>,
    name: Option<String>,
    pick: Option<RoomEpisode>,
    anyway: bool,
    engine: &mut EngineState,
    services: &Services,
    tx: &Outbox,
) {
    let (target, start) = match invite {
        Some(invite) => match target(invite) {
            Ok(target) => (target, Start::Join { anyway, invite: true }),
            Err(why) => {
                let _ = tx.send(Event::RoomLeft { why });
                return;
            }
        },
        None => {
            let Some(pick) = pick.clone() else {
                let _ = tx.send(Event::RoomLeft {
                    why: RoomLeftWhy::Failed { reason: Msg::RoomNeedsEpisode },
                });
                return;
            };
            let relays = link::relays_for_new_room(
                &engine.config.effective().room.relays,
                &DEFAULT_RELAYS,
            );
            (
                Target { secret: random_secret(), relays, by: None, title: None, kept: None },
                Start::New(pick),
            )
        }
    };
    begin(target, start, name, engine, services, tx);
}

/// A member's name to show: the guest word for one that cleaned down to nothing.
fn named(name: &str) -> String {
    if name.is_empty() { kaeri_i18n::t::room_guest_name() } else { name.to_owned() }
}

/// The name this device goes by in rooms, for Settings, the editor and the invite screen.
fn name_view(engine: &EngineState) -> kaeri_model::room::RoomNameView {
    kaeri_model::room::RoomNameView {
        chosen: engine.config.effective().room.chosen_name().map(str::to_owned),
        device: unchosen_name(engine.room_kind),
        max: kaeri_room::name::MAX as u32,
    }
}

/// The name a room knows this device by when the person chose none: its kind, else the guest
/// word, in the engine's language. Never the app's name, and never the device's own name, which
/// is often its owner's and would go out over public relays (F79).
fn unchosen_name(kind: Option<crate::options::RoomKind>) -> String {
    kind.map_or_else(kaeri_i18n::t::room_guest_name, crate::options::RoomKind::name)
}

/// Start the room's task for `target`, leaving any room before it.
fn begin(
    target: Target,
    start: Start,
    name: Option<String>,
    engine: &mut EngineState,
    services: &Services,
    tx: &Outbox,
) {
    leave(engine);
    // Back in a room the last launch ended in: it is not to be told this device left. Stamped
    // alive at once, for a farewell waiting in another launch on the same data too.
    let room_id = RoomKeys::new(target.secret).room_id_hex();
    if let Some(farewell) = engine.room_farewells.remove(&room_id) {
        farewell_log(&room_id, format_args!("called off: this device is joining it again"));
        farewell.call_off();
    }
    if let Err(e) = services.store.room_alive(&room_id, now_ms()) {
        tracing::warn!(error = %e, "room: couldn't stamp the room alive");
    }
    let chosen = name
        .map(|n| kaeri_room::name::clean(&n))
        .filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case(kaeri_core::APP_NAME))
        .or_else(|| engine.config.effective().room.chosen_name().map(kaeri_room::name::clean))
        .filter(|n| !n.is_empty());
    let name_chosen = chosen.is_some();
    let name = chosen.unwrap_or_else(|| unchosen_name(engine.room_kind));
    let (control, controls) = mpsc::unbounded_channel();
    let seats = services.party.open();
    let held = Held::default();
    let place = Place::default();
    let env = Env {
        meta: services.meta.clone(),
        store: services.store.clone(),
        tx: tx.clone(),
        hidden: engine.config.effective().room.hide_chat,
        name_chosen,
        kind: engine.room_kind.map(crate::options::RoomKind::word),
        spares: spares(engine),
        held: held.clone(),
        place: place.clone(),
        looks: engine.room_looks.clone(),
        party: services.party.clone(),
        slot: services.slot.clone(),
    };
    let episodes = Episodes::default();
    // A new room started from the episode this device plays: the room waits for that player's
    // seat before it writes, so the player keeps playing (see `run`).
    let seat_due = match &start {
        Start::New(pick) => engine
            .staging
            .front()
            .is_some_and(|s| s.id == pick.id && s.episode == pick.episode)
            .then(|| ep_of(pick)),
        _ => None,
    };
    tokio::spawn(run(target, start, seat_due, name, env, controls, seats, episodes.clone()));
    engine.room = Some(Running { control, episodes, held, place });
}

#[derive(Clone)]
struct Env {
    meta: Meta,
    store: kaeri_store::Store,
    tx: Outbox,
    hidden: bool,
    /// The relays this room swaps in or opens on when the room's own are down: Settings'.
    spares: Vec<String>,
    /// Whether a scene holds this device as Choosing, for the engine to read.
    #[cfg_attr(not(feature = "testing"), allow(dead_code))]
    held: Held,
    /// The room's place, for the engine's plays.
    place: Place,
    /// Whether the person set this device's name; else the room knows it by its kind.
    name_chosen: bool,
    /// This device's kind's word on the wire, when the app said it ([`crate::options::RoomKind`]).
    kind: Option<&'static str>,
    /// This device's own looks, whose words a join hears as its own (session F96).
    looks: OwnLooks,
    /// Where playbacks find the room, and the window a playback keeps for the room's Up next.
    party: crate::playback::seat::PartyHub,
    slot: crate::playback::slot::PlayerSlot,
}

/// The player window kept for the room's Up next (F119), as the room's task sees it: a
/// playback of the room's episode that plays to its end keeps its window while the room's Up
/// next will move everyone on, and the room's move on plays the next episode in it. A window
/// kept for a move on the room no longer makes closes at once, not after the two minutes a
/// kept window waits at most; so does one the room leaves behind.
struct KeptForUpNext {
    party: crate::playback::seat::PartyHub,
    slot: crate::playback::slot::PlayerSlot,
    /// Where the room's Up next will take everyone, as last said.
    said: Option<MovingOn>,
    /// The episode the room moved on to, whose play takes the kept window.
    moved_to: Option<(AnilistId, String)>,
}

impl KeptForUpNext {
    fn new(
        party: crate::playback::seat::PartyHub,
        slot: crate::playback::slot::PlayerSlot,
    ) -> Self {
        Self { party, slot, said: None, moved_to: None }
    }

    /// Say where the room's Up next will take everyone now, from the room's episode `ep`.
    fn say(&mut self, now: Option<MovingOn>, ep: Option<(AnilistId, String)>) {
        if now == self.said {
            return;
        }
        let was = std::mem::replace(&mut self.said, now.clone());
        self.party.set_moving_on(now);
        // Moved on to the episode the window was kept for: the room's play of it takes it.
        if was.is_some_and(|was| ep.as_ref() == Some(&was.to)) {
            self.moved_to = ep;
            return;
        }
        if self.moved_to.is_some() && self.moved_to != ep {
            self.moved_to = None;
        }
        if self.moved_to.is_none() {
            self.slot.release_party();
        }
    }
}

impl Drop for KeptForUpNext {
    fn drop(&mut self) {
        self.slot.release_party();
    }
}

/// Look into a room without anyone seeing: an invite's, or a recent room's (`room_id`).
fn peek(target: Target, look: Look, engine: &EngineState, services: &Services, tx: &Outbox) {
    let spares = spares(engine);
    let looks = engine.room_looks.clone();
    let tx = tx.clone();
    let meta = services.meta.clone();
    let (room_id, invite) = match &look {
        Look::Recent(id) => (Some(id.clone()), None),
        Look::Invite(invite) => (None, Some(invite.clone())),
    };
    tokio::spawn(async move {
        let Ok(mut link) = link::open(target.secret, target.relays.clone(), spares).await
        else {
            let id = RoomKeys::new(target.secret).room_id_hex();
            look_failed(look, id, RoomLeftWhy::Unreachable, &tx);
            return;
        };
        let now = now_ms();
        let me = random_hex(8);
        looks.add(&RoomKeys::new(target.secret).room_id_hex(), &me, now);
        let session = link.session.pubkey();
        let mut room = Room::new(&me, "", &session, now);
        let nonce = random_hex(8);
        room.asking(&nonce);
        let body = Body {
            v: wire::VERSION,
            from: session.clone(),
            mid: me.clone(),
            ctr: 1,
            t: now,
            st: Status::default(),
            m: Message::SyncReq { nonce: nonce.clone(), peek: true },
        };
        let _ = link.out.send(Out::Body(body));
        let deadline = tokio::time::sleep(SYNC_WAIT);
        tokio::pin!(deadline);
        loop {
            tokio::select! {
                () = &mut deadline => break,
                heard = link.heard.recv() => match heard {
                    Some(Heard::Body(body)) if matches!(&body.m, Message::SyncAns { nonce: n, .. } if *n == nonce) => {
                        room.receive(*body, now_ms());
                        break;
                    }
                    Some(_) => {}
                    None => break,
                },
            }
        }
        let now = now_ms();
        let members: Vec<RoomMember> = room
            .members()
            .into_iter()
            .filter(|m| m.mid != me && m.left_at.is_none())
            .map(|m| member_of(&room, m, now, &HashMap::new()))
            .collect();
        let room_episode = match room.playhead() {
            Some(head) => Some(info(&meta, &head.ep, target.title.as_deref()).await),
            None => None,
        };
        let _ = tx.send(Event::RoomGlimpse(RoomGlimpse {
            room_id,
            by: target.by.clone(),
            full: members.len() as u32 >= kaeri_model::room::ROOM_CAP,
            members,
            room_episode,
            playing: room.playing(),
            invite,
        }));
    });
}

async fn info(meta: &Meta, ep: &Ep, fallback: Option<&str>) -> RoomEpisodeInfo {
    let id = AnilistId::new(ep.0);
    let media = meta.media(id).await.ok();
    RoomEpisodeInfo {
        id,
        episode: ep.1.clone(),
        title: media
            .as_ref()
            .map(|m| m.title.display().to_owned())
            .or_else(|| fallback.map(str::to_owned))
            .unwrap_or_else(|| stand_in_title(id)),
        name: None,
        banner_url: media.as_ref().and_then(|m| m.banner_image.clone()),
        cover_url: media.as_ref().and_then(|m| m.cover_image.best().map(str::to_owned)),
    }
}

/// The card's words for a title no lookup or invite named. Never passed on in an invite: the
/// invitee would show it in place of its own lookup's fallback (session F107).
fn stand_in_title(id: AnilistId) -> String {
    format!("Title {id}") // i18n-skip: a stand-in id, shown only until a lookup lands
}

fn ep_of(e: &RoomEpisode) -> Ep {
    Ep(e.id.get(), e.episode.clone())
}

fn episode_of(ep: &Ep) -> RoomEpisode {
    RoomEpisode { id: AnilistId::new(ep.0), episode: ep.1.clone() }
}

/// Two Up next states the same, a count's place within a landing of each other: two devices
/// starting the count at once differ by a tick.
fn same_up(a: &Up, b: &Up) -> bool {
    match (a, b) {
        (Up::Counting { from_pos: x }, Up::Counting { from_pos: y }) => {
            (x - y).abs() <= kaeri_room::drift::LANDED
        }
        _ => a == b,
    }
}

/// The episode after `ep`, by number.
fn next_of(ep: &Ep) -> Option<Ep> {
    let n: u32 = ep.1.trim().parse().ok()?;
    Some(Ep(ep.0, (n + 1).to_string()))
}

fn word_state(word: Word) -> kaeri_model::room::MemberState {
    use kaeri_model::room::MemberState as S;
    match word {
        Word::Watching => S::Watching,
        Word::Ready => S::Ready,
        Word::Paused => S::Paused,
        Word::Loading => S::Loading,
        Word::Buffering => S::Buffering,
        Word::Behind => S::Behind,
        Word::OtherEpisode => S::OtherEpisode,
        Word::Choosing => S::Choosing,
        Word::NoSource => S::NoSource,
        Word::PlayerClosed => S::PlayerClosed,
        Word::Reconnecting => S::Reconnecting,
        Word::Left => S::Left,
    }
}

/// The position a Status says: the player's own while it is open (so the others can see how far
/// behind it is), else where the room is.
fn wire_pos(st: &Status, room: Option<f64>) -> Option<f64> {
    st.pos.filter(|_| st.s.player_open()).or(room)
}

/// Local ms to epoch ms: the room's clock is the epoch already.
fn member_of(
    room: &Room,
    m: &kaeri_room::Member,
    now: i64,
    muted: &HashMap<Mid, bool>,
) -> RoomMember {
    // Session F50: one source for the row and the room's wait. A seat the room waits for reads
    // its waiting word, as the header names it; its own status can still say Watching (a seek
    // it hasn't landed, its ready lost).
    let waited = room.waited(now).into_iter().find(|w| w.mid == m.mid);
    let word = match (room.word(m, now), &waited) {
        (Word::Watching | Word::Ready | Word::Paused | Word::Behind, Some(w)) => match w.reason
        {
            Reason::Buffering => Word::Buffering,
            Reason::Loading | Reason::Seeking => Word::Loading,
            Reason::Reconnecting => Word::Reconnecting,
        },
        (word, _) => word,
    };
    let behind = (word == Word::Behind)
        .then(|| {
            let pos = m.status.pos?;
            let room_pos = room.position(now)?;
            let moved = if m.status.play { (now - m.status_at) as f64 / 1000.0 } else { 0.0 };
            Some((room_pos - pos - moved).max(0.0) as f32)
        })
        .flatten();
    RoomMember {
        id: m.mid.clone(),
        name: m.name.clone(),
        you: m.mid == room.me(),
        state: word_state(word),
        // A waited member's row counts from the wait's start, as the room's line does.
        // One on its way after a roll counts from the roll (0.6.1 E11); one carried past with
        // no live word of its own, from the carry-on (E12).
        since_ms: Some(waited.as_ref().map_or_else(
            || {
                room.on_the_way(m, now)
                    .then(|| room.rolled_at())
                    .flatten()
                    .or_else(|| room.coming_since(m))
                    .unwrap_or_else(|| m.since())
            },
            |w| w.since,
        )),
        behind_s: behind,
        episode: (word == Word::OtherEpisode)
            .then(|| m.status.ep.as_ref().map(episode_of))
            .flatten(),
        paused_room: room.paused_room(m),
        waited: waited.is_some(),
        background: m.status.bg,
        muted: muted.get(&m.mid).copied().unwrap_or(false),
    }
}

fn reason(reason: Reason) -> WaitReason {
    match reason {
        Reason::Loading => WaitReason::Loading,
        Reason::Seeking => WaitReason::Seeking,
        Reason::Buffering => WaitReason::Buffering,
        Reason::Reconnecting => WaitReason::Reconnecting,
    }
}

/// A Move offer this device holds.
struct Offer {
    payload: MovePayload,
    expires: i64,
}

struct Task {
    env: Env,
    name: String,
    /// A rename's Hello still to send: it waits while renames go faster than the send limit,
    /// and a newer rename replaces it.
    hello_due: bool,
    renames: kaeri_room::SendLimits,
    /// This device's identity key in this room: it gives `me`.
    identity: Identity,
    me: Mid,
    session: String,
    ctr: u64,
    target: Target,
    link: Link,
    room: Room,
    chat: Chat,
    muted: HashMap<Mid, bool>,
    /// Where cues go: the playback seated last.
    cues: Option<mpsc::UnboundedSender<SeatCue>>,
    /// Back from an outage: until when what is heard is held, and what is held (see
    /// [`CATCH_UP_MS`]).
    catch_up: Option<(i64, Vec<Heard>)>,
    /// While a burst of what was heard together is applied: the pause and seek it cued, held
    /// for its end ([`Task::release_cues`]).
    held_cues: std::cell::RefCell<Option<HeldCues>>,
    /// The burst being taken had a write heard late: its cues wait [`LATE_COALESCE_MS`] for the
    /// rest of it.
    late_heard: bool,
    /// When this seat last applied someone else's playhead write ([`SETTLING_MS`]).
    applied_at: Option<i64>,
    /// When this seat last told the player to play again, whatever played the room: a wait
    /// that ended plays it with no write (session F52) ([`SETTLING_MS`]).
    played_at: Option<i64>,
    /// When the app's own controls last asked for a seek here: never held back as settling.
    asked_at: Option<i64>,
    /// When this seat last wrote a playhead itself (play, pause, seek): see [`SETTLING_MS`].
    wrote_at: Option<i64>,
    /// When the room's episode last changed here ([`RESTART_AFTER_MS`]).
    ep_since: i64,
    /// The wait whose RoomStarted was said again for a player on another episode: once each.
    restarted: Option<u64>,
    /// The player's episode and the room's, last logged as apart: said once a pair.
    apart_logged: Option<(Option<Ep>, Ep)>,
    /// Back in the foreground: a player still on another episode than the room's is told the
    /// room's at once, whatever was said while the app couldn't act (F77b).
    tell_now: bool,
    /// Since when no relay has been up: what this device wrote meanwhile waits in the pool and
    /// leaves when one is back ([`kaeri_room::Room::writes_left`]).
    down_since: Option<i64>,
    /// What this device's player says it is doing.
    status: Status,
    status_at: i64,
    /// The room's episode, with its words.
    infos: HashMap<Ep, RoomEpisodeInfo>,
    pending_infos: Vec<tokio::sync::oneshot::Receiver<RoomEpisodeInfo>>,
    /// The relays as shown: as heard, except that one down only for this device's own refresh
    /// still reads as it did ([`REFRESH_GRACE_MS`]).
    relays: Vec<RelayHealth>,
    /// The relays as heard.
    relays_heard: Vec<RelayHealth>,
    /// When this device last refreshed its relays ([`Task::reopen`]).
    refreshed_at: Option<i64>,
    /// None up since a refresh, within its grace: not taken for an outage yet.
    refresh_down: bool,
    connection: RoomConnection,
    last_sent: i64,
    /// What the player was last told, paused or not, and whether its samples caught up.
    pause: PlayerPause,
    /// This player kept with the room's position.
    drift: kaeri_room::drift::Drift,
    /// When the session's log last said where this player was ([`session_log`]).
    session_logged: i64,
    /// Since when this player has been held waiting for data mid-episode.
    stall_since: Option<i64>,
    /// None of this device's sources has the room's episode: closing the empty player or the
    /// source picker leaves it reading No source, not Player closed.
    no_source: bool,
    /// Where the app was last told to open the player (RoomStarted's `at`): a player reporting
    /// it late is never the viewer's seek.
    opened_at: Option<f64>,
    /// Where the room was just before this device's own write, for its Seeked line.
    seek_from: Option<f64>,
    /// Whether the player last said it was paused: a room started from the player starts
    /// playing or paused as it is.
    player_paused: Option<bool>,
    /// Where this seat's player last said it was, since it took its seat (`status.pos` keeps
    /// the last file's place): `None` before its first sample.
    seat_pos: Option<f64>,
    /// The length of the file this seat's player has open, once it says one.
    seat_len: Option<f64>,
    /// When the player's last place ([`Status::pos`]) was sampled.
    sampled_at: Option<i64>,
    /// The player's speed in that sample.
    sampled_speed: f64,
    /// When the player said its pause changed with no cue behind it: a press is the viewer's
    /// only then.
    pressed_at: Option<i64>,
    /// A scene holds this device's posed state against its own player's reports.
    #[cfg(feature = "testing")]
    held: bool,
    /// How far behind the held pose says you are, kept as posed while the room plays on.
    #[cfg(feature = "testing")]
    held_behind: Option<f64>,
    /// When this device wrote a stall wait: not again for a member who stalled twice in 10
    /// minutes.
    stall_writes: Vec<i64>,
    /// When the player's last pause was taken as the viewer's: one just before going to the
    /// background was the system's.
    last_pause_at: Option<i64>,
    /// The status before going to the background, to come back to.
    before_bg: Option<Status>,
    /// The last wait said in the chat.
    said_wait: u64,
    told_view: Option<RoomView>,
    told_members: Vec<RoomMember>,
    offers: HashMap<String, Offer>,
    moved: Option<(Mid, Vec<Mid>)>,
    joined: bool,
    /// When to say Hello again after a new key.
    rehello_at: Option<i64>,
    /// Joining by a link and not answered yet: since when. An invite replaced by a new one (its
    /// key retired) or a room no one is in answers nothing; past [`NO_ANSWER_AFTER_JOIN_MS`]
    /// the join says so rather than sitting in an empty room.
    unanswered_since: Option<i64>,
    /// When this device's join began, on the corrected clock `t` is on; `None` for the room's
    /// starter. Only a Hello written since then says "joined" (session F81).
    came_t: Option<i64>,
    /// Before the room ever synced this device, someone moved it to a new key not given to this
    /// device: the invite it came by was replaced.
    replaced: bool,
    /// The room answered this device's sync ask (or this device is the room): a rekey that
    /// leaves it out is then a member's absence at the press, not a replaced invite.
    synced: bool,
    /// When the tick or a player sample last ran: a gap past [`ASLEEP_AFTER_MS`] is a sleep.
    ran_at: Option<i64>,
    /// When this device last asked the room where it is ([`Task::ask_place`]).
    place_asked: i64,
    /// A relay of this link has been up: a pool's first word, none up while its sockets open,
    /// is no outage (session F67).
    ever_up: bool,
    /// When each other sender was last heard live, a member this device knows or not (a joiner
    /// unanswered knows nobody yet): with no one heard, this device is alone (session F67). A
    /// relay's stored event isn't someone heard (F74).
    heard_others: HashMap<Mid, i64>,
    /// Since when this device, unsure of its place, has had everyone else here unsure too: the
    /// turns count from then, the same moment on every device (session F88b: counted from each
    /// one's own doubt, two long unsure took their turns at once when a third left).
    all_unsure_since: Option<i64>,
    /// Its turn came with everyone else unsure, and it asked once more then: it takes its own
    /// place only if that ask goes unanswered (F74 review: the first in turn, placed, answers it).
    turn_asked: bool,
    /// When each other member last asked the room where it is (not a look), and its request:
    /// one that asks is unsure of its place too.
    asked_by: HashMap<Mid, (i64, String)>,
    /// The wait the player was last cued to a seek for, and when: its seat says that wait's
    /// Ready at a frame there, never the engine from a place reported mid-seek
    /// ([`Task::ready_check`]).
    seek_cued: std::cell::Cell<Option<(u64, i64)>>,
    /// When this room was last stamped alive in its kept row (see [`alive_every_ms`]).
    alive_stamped: i64,
    /// While unanswered, what the relays replayed from before this device came, held: taken
    /// (oldest first) once the room answers, dropped if no one does. A replaced invite's room
    /// otherwise listed members who had long left.
    replays: Vec<kaeri_room::wire::Body>,
    /// The room's episode and the next, for the engine's plays.
    episodes: Episodes,
    /// The window kept for the room's Up next.
    kept: KeptForUpNext,
    /// What recent rooms last kept of this room: its id, episode, title and who was there.
    remembered: Option<(String, Ep, String, Vec<String>)>,
    /// This device is writing a rejoined room's start again on its kept episode, alone: the
    /// line says it picked the room up, not that it started one.
    picking_up: bool,
}

impl Task {
    fn now(&self) -> i64 {
        now_ms()
    }

    fn say(&self, event: Event) {
        let _ = self.env.tx.send(event);
    }

    fn say_chat_state(&mut self) {
        let state = self.chat.state(now_ms());
        self.say(Event::RoomChatState(state));
    }

    fn name_of(&self, mid: &str) -> String {
        self.room.member(mid).map_or_else(|| "Someone".to_owned(), |m| named(&m.name))
    }

    /// Who wrote `body`, for the session log.
    fn log_from(&self, body: &Body) -> String {
        let look = matches!(body.m, Message::SyncReq { peek: true, .. });
        log_from(self.room.member(&body.mid).map(|m| m.name.as_str()), &body.mid, look)
    }

    fn who(&self, mid: &str) -> String {
        if mid == self.me { kaeri_i18n::t::room_you() } else { self.name_of(mid) }
    }

    /// [`Self::who`] inside a list of names, mid-sentence: "Ren and you".
    fn who_in_list(&self, mid: &str) -> String {
        if mid == self.me { kaeri_i18n::t::room_you_in_list() } else { self.name_of(mid) }
    }

    fn body(&mut self, m: Message) -> Body {
        let now = self.now();
        self.ctr += 1;
        self.last_sent = now;
        let mut st = self.status.clone();
        st.age = (now - self.status_at).max(0) as u32;
        st.dg = [self.room.seq(), self.room.relays_seq(), self.room.epoch().0];
        st.play = self.room.playing();
        st.pos = wire_pos(&st, self.room.position(now));
        st.jn = self.room.is_joining();
        Body {
            v: wire::VERSION,
            from: self.session.clone(),
            mid: self.me.clone(),
            ctr: self.ctr,
            t: self.link.corrected(now),
            st,
            m,
        }
    }

    /// This device is in the room now: its kept row says so, for [`farewell`] in any launch on
    /// the same data.
    fn stamp_alive(&mut self) {
        self.alive_stamped = self.now();
        let room_id = RoomKeys::new(self.target.secret).room_id_hex();
        if let Err(e) = self.env.store.room_alive(&room_id, now_ms()) {
            tracing::warn!(error = %e, "room: couldn't stamp the room alive");
        }
    }

    /// Say this device leaves the room, and keep the room as left: nothing to tell at the next
    /// launch (see [`farewell`]).
    /// The app quits: Leave, seen to a relay ([`QUIT_WAIT`] at most), and the mark goes.
    async fn quit(&mut self) {
        let room_id = RoomKeys::new(self.target.secret).room_id_hex();
        if let Err(e) = self.env.store.left_room(&room_id) {
            tracing::warn!(error = %e, "room: couldn't keep the room as left");
        }
        if !self.joined {
            return;
        }
        let body = self.body(Message::Leave);
        if session_log() {
            tracing::info!(target: kaeri_room::SESSION, "send leave t={} (quit)", body.t);
        }
        let _ = self.link.out.send(Out::Flush(body));
        let heard = &mut self.link.heard;
        let flushed = tokio::time::timeout(QUIT_WAIT, async {
            while let Some(heard) = heard.recv().await {
                if matches!(heard, Heard::Flushed) {
                    return;
                }
            }
        });
        if flushed.await.is_err() {
            tracing::warn!("room: the quit's Leave didn't reach a relay in time");
        }
    }

    fn leave_room(&mut self) {
        self.send(Message::Leave);
        let room_id = RoomKeys::new(self.target.secret).room_id_hex();
        if let Err(e) = self.env.store.left_room(&room_id) {
            tracing::warn!(error = %e, "room: couldn't keep the room as left");
        }
    }

    fn send(&mut self, m: Message) {
        // Only an answer to one of this device's own requests is taken (session F48).
        if let Message::SyncReq { nonce, .. } = &m {
            let now = self.now();
            self.room.asking_at(nonce, now);
        }
        let body = self.body(m);
        if session_log() {
            tracing::info!(
                target: kaeri_room::SESSION,
                "send {} t={} st={:?}",
                message_kind(&body.m),
                body.t,
                body.st.s,
            );
        }
        let _ = self.link.out.send(Out::Body(body));
    }

    fn set_status(&mut self, change: impl FnOnce(&mut Status)) {
        // A scene's held pose stands against this device's own player (testing builds only).
        #[cfg(feature = "testing")]
        if self.held {
            return;
        }
        let before = self.status.clone();
        change(&mut self.status);
        if self.status.s != before.s {
            self.status_at = self.now();
        }
        if self.status != before {
            let now = self.now();
            self.room.set_status(self.status.clone(), now);
            if self.joined {
                self.send(Message::Status);
            }
        }
    }

    fn write(&mut self, change: impl FnOnce(&mut Playhead), ep: Option<Ep>) {
        let now = self.now();
        let old = self.room.playhead().cloned();
        self.seek_from = self.room.position(now);
        if let Some(head) = self.room.write(now, now, change, ep) {
            self.wrote_at = Some(now);
            // Ready for a seek's wait the viewer made here: the player is already there.
            if head.wseq == head.seq
                && head.cause == Cause::Seek
                && self.status.s == StateCode::Watching
            {
                self.status.rdy = Some(head.wseq);
                self.room.set_status(self.status.clone(), now);
            }
            self.send(Message::Playhead(head.clone()));
            self.on_playhead(old, head);
        } else {
            self.seek_from = None;
        }
    }

    /// A playhead won: say it, and move the player.
    fn on_playhead(&mut self, old: Option<Playhead>, new: Playhead) {
        self.took_playhead(&new);
        let seek_from = self.seek_from.take();
        let by = self.who(&new.by);
        let at = new.pos;
        // Two writes at the same seq: the one that lost was said where it was written. A play
        // pressed here that lost to someone's pause says so; the same change from another
        // device (each device writes Up next's count and move on, Carry on and play can come
        // from two at once) says nothing again.
        let tie = old.as_ref().filter(|o| o.seq == new.seq);
        let lost_play = tie.is_some_and(|o| {
            o.by == self.me && o.play && new.by != self.me && new.cause == Cause::Pause
        });
        let same_change = tie.is_some_and(|o| {
            o.ep == new.ep
                && o.cause == new.cause
                && o.play == new.play
                && same_up(&o.up, &new.up)
                && (o.pos - new.pos).abs() <= kaeri_room::drift::LANDED
        });
        let kind = if lost_play {
            Some(RoomMessageKind::AlreadyPaused { by })
        } else if same_change {
            None
        } else {
            self.playhead_word(old.as_ref(), &new, by, at, seek_from)
        };
        if let Some(kind) = kind {
            self.message(kind);
        }
        self.after_playhead(old, new);
    }

    /// This device's own write never reached the room, and the room's playhead took its place
    /// (session F77): the player goes where the room is, with no line for a change the room
    /// never made.
    fn on_retaken(&mut self, lost: Playhead, room: Playhead) {
        if session_log() {
            tracing::info!(
                target: kaeri_room::SESSION,
                "retaken lost_seq={} lost_ep={:?} room_seq={} room_ep={:?} by={}",
                lost.seq,
                lost.ep,
                room.seq,
                room.ep,
                self.name_of(&room.by),
            );
        }
        self.took_playhead(&room);
        self.after_playhead(Some(lost), room);
    }

    /// What every playhead taken here does first, said or not.
    fn took_playhead(&mut self, new: &Playhead) {
        // What `play_in_room` reads, before the app hears of the new episode and answers it
        // with a play: a stale pair took the room's new episode for its next (Up next point)
        // and the room counted on past it.
        self.publish_episodes();
        if new.by != self.me {
            self.applied_at = Some(self.now());
        }
        // The room's place for this file: a player reporting it later is late, not the viewer.
        if self.status.ep.as_ref() == Some(&new.ep) {
            self.drift.placed(new.pos);
        }
        // Session F40: nobody is behind a paused room. Behind ends here (the row and its "4 s
        // behind" with it), and comes back after the resume only if the player is still behind.
        if !new.play {
            self.drift.room_paused();
            if self.status.s == StateCode::Behind {
                self.set_status(|s| s.s = StateCode::Watching);
            }
        }
    }

    /// Where the player is now: its last sample, and how far it has played since at its speed.
    fn player_place(&self) -> Option<f64> {
        let pos = self.status.pos?;
        let moved = match (self.player_paused, self.sampled_at) {
            (Some(false), Some(at)) => {
                (self.now() - at).max(0) as f64 / 1000.0 * self.sampled_speed
            }
            _ => 0.0,
        };
        Some(pos + moved)
    }

    /// The line a playhead that won says in the chat.
    fn playhead_word(
        &self,
        old: Option<&Playhead>,
        new: &Playhead,
        by: String,
        at: f64,
        seek_from: Option<f64>,
    ) -> Option<RoomMessageKind> {
        match new.cause {
            // The first playhead this seat learns is where the room is, not a change it saw
            // (session F116: a joiner's own answer, heard after a member's line had ended its
            // wait, read "Ada jumped from 0:00 to 12:11", from no place to the answerer's).
            Cause::Pause | Cause::Seek | Cause::SkipOpening if old.is_none() => None,
            // Only a pause of a room that played: a second pause written while paused (a press
            // and the room's own pause at once, another device's word of it) says nothing again.
            Cause::Pause => {
                old.is_some_and(|o| o.play).then_some(RoomMessageKind::Paused { by, at })
            }
            // Play before the room ever played starts the count, not a resume.
            Cause::Play if self.room.before_play() => None,
            Cause::Play => old.filter(|o| !o.play).map(|_| RoomMessageKind::Resumed { by }),
            // A seek after writes this seat missed (back from the background, its sockets
            // closed; a gap the relays didn't fill): where it came from isn't known here, and
            // the last place this seat held is stale ("from 10:05" for a seek from 10:31).
            Cause::Seek if old.is_some_and(|o| new.seq > o.seq + 1) => None,
            Cause::Seek => {
                // From where the room was, not where its last playhead was written; a seek that
                // moved nothing is not one.
                let from = seek_from.or(old.map(|o| o.pos)).unwrap_or(0.0);
                ((new.pos - from).abs() > kaeri_room::drift::LANDED)
                    .then_some(RoomMessageKind::Seeked { by, from, to: new.pos })
            }
            Cause::SkipOpening => Some(RoomMessageKind::SkippedOpening { by }),
            Cause::Episode if old.is_none() && self.picking_up => {
                Some(RoomMessageKind::PickedUp { by, episode: new.ep.1.clone() })
            }
            Cause::Episode if old.is_none() => {
                Some(RoomMessageKind::Started { by, episode: new.ep.1.clone() })
            }
            Cause::Episode | Cause::MoveOn => {
                // Only repeating the move the room just made (several Up next counts end
                // together, a write or two apart): said once already.
                let again = old.is_some_and(|o| {
                    o.ep == new.ep
                        && matches!(o.cause, Cause::Episode | Cause::MoveOn)
                        && (o.pos - new.pos).abs() <= kaeri_room::drift::LANDED
                });
                // Up next's count ran out: nobody put the episode on ("Linux put on episode 8"
                // for the device whose count ended first); "Up next: … for everyone" said it.
                let counted = new.cause == Cause::MoveOn
                    && old.is_some_and(|o| match o.up {
                        Up::Counting { from_pos } => seek_from.is_some_and(|at| {
                            at >= from_pos + kaeri_room::room::UP_NEXT_SECONDS
                                - COUNT_SLACK_SECONDS
                        }),
                        _ => false,
                    });
                (!again && !counted)
                    .then(|| RoomMessageKind::EpisodeChanged { by, episode: new.ep.1.clone() })
            }
            Cause::CarryOn => {
                // Nobody carries on without themselves, and only names this device knows are
                // said: a joiner hearing a carry-on from before it came said "without Someone".
                // None it knows: no line.
                let past: Vec<String> = new
                    .carry
                    .iter()
                    .filter(|m| **m != new.by)
                    .filter(|m| **m == self.me || self.room.member(m).is_some())
                    .map(|m| self.who_in_list(m))
                    .collect();
                // The same carry-on again (another device's word of it, heard in a sync answer
                // seconds later): it names no one the room hadn't already carried on without.
                let again = old.is_some_and(|o| {
                    o.cause == Cause::CarryOn
                        && o.wseq == new.wseq
                        && new.carry.iter().all(|m| o.carry.contains(m))
                });
                (!past.is_empty() && !again).then_some(RoomMessageKind::CarriedOn { by, past })
            }
            Cause::UpNext => {
                new.next.as_ref().map(|n| RoomMessageKind::UpNext { episode: n.1.clone() })
            }
            Cause::UpNextCancel => Some(RoomMessageKind::UpNextCancelled { by }),
            Cause::Stall => None,
        }
    }

    /// What a playhead that won does here, past its line: waits, the player, the episode.
    fn after_playhead(&mut self, old: Option<Playhead>, new: Playhead) {
        let new_episode = old.as_ref().is_none_or(|o| o.ep != new.ep);
        let new_wait = old.as_ref().is_none_or(|o| o.wseq != new.wseq);
        let seek_wait = new_wait
            && !new_episode
            && matches!(new.cause, Cause::Seek | Cause::SkipOpening)
            && !(new.by == self.me && new.cause == Cause::Seek);
        if seek_wait
            && self.status.s.player_open()
            && self.status.ep.as_ref() == Some(&new.ep)
            && self.cues.is_none()
        {
            // No player seated here: nothing to wait for.
            let wseq = new.wseq;
            self.set_status(|s| s.rdy = Some(wseq));
        }
        if new_episode {
            self.ep_since = self.now();
            self.look_up(new.ep.clone());
            if let Some(next) = &new.next {
                self.look_up(next.clone());
            }
            if old.is_some() || self.status.ep.as_ref() != Some(&new.ep) {
                let kind = if new.cause == Cause::MoveOn {
                    RoomStartKind::MoveOn
                } else {
                    RoomStartKind::Start
                };
                // The roll's line went out with the last episode's marks (E20): the column
                // hears again without them, or their ticks stay on the next one's timeline.
                if self.chat.new_episode() {
                    self.say(Event::RoomChat(self.chat.conversation()));
                }
                self.status.ue = false;
                self.no_source = false;
                self.say(Event::RoomStarted {
                    id: AnilistId::new(new.ep.0),
                    episode: new.ep.1.clone(),
                    kind,
                    at: None,
                });
            }
        } else if seek_wait {
            // The player moves there and answers Ready at its first frame.
            let now = self.now();
            self.drift.cued_seek(new.pos, now);
            self.cue(SeatCue::Seek { to: new.pos, cue: Some(new.wseq) });
        } else if new.cause == Cause::CarryOn {
            let now = self.now();
            self.cue_room_place(new.pos, now);
        } else if !new_episode
            && !new.play
            && new.cause == Cause::Pause
            && new.by != self.me
            && old.as_ref().is_some_and(|o| o.play)
            && self.status.ep.as_ref() == Some(&new.ep)
            && self.player_place().is_some_and(|p| (p - new.pos).abs() > PAUSE_ALIGN_SECONDS)
        {
            // Someone paused the room: every seat rests where they did (session F4b: the pause
            // heard 0.7 to 1 s late, players played on until it came and rested up to 0.58 s
            // past the pauser). A cued seek, never the viewer's, and no line of its own.
            let now = self.now();
            self.drift.cued_seek(new.pos, now);
            self.cue(SeatCue::Seek { to: new.pos, cue: None });
        } else if !new_episode
            && new.play
            && old.as_ref().is_some_and(|o| !o.play)
            && self.status.ep.as_ref() == Some(&new.ep)
            && self.status.pos.is_some_and(|p| {
                (p - self.room_place(self.now()).unwrap_or(new.pos)).abs()
                    > RESUME_ALIGN_SECONDS
            })
        {
            // A paused room resumes from its own place on every seat, the presser's too: a
            // player that paused late or stalled holds a place of its own, and playing on from
            // it would keep it that far off the room for good (nothing corrects under 1.5 s).
            // Heard late, the room has played on since: its place now, not the write's.
            let now = self.now();
            self.cue_room_place(new.pos, now);
        }
        self.cue_play();
    }

    fn message(&mut self, kind: RoomMessageKind) {
        let message = RoomMessage { text: words(&kind), kind };
        self.cue(SeatCue::Notice(message.text.clone()));
        self.chat.room_line(message.clone());
        self.say(Event::RoomMessage(message));
        self.say(Event::RoomChat(self.chat.conversation()));
    }

    /// Where the room is now while it plays (`None` paused or waiting): a seek it cues goes
    /// there, not to the write's own place, which a write heard late has long left.
    fn room_place(&self, now: i64) -> Option<f64> {
        self.room.playing().then(|| self.room.position(now)).flatten()
    }

    /// Cue the player to the room's place now: while the room plays, aimed ahead by this seat's
    /// seek latency and measured where it lands (session F108), else to `paused_at`.
    fn cue_room_place(&mut self, paused_at: f64, now: i64) {
        match self.room_place(now) {
            Some(place) => self.cue_to_playing_room(place, now),
            None => {
                self.drift.cued_seek(paused_at, now);
                self.cue(SeatCue::Seek { to: paused_at, cue: None });
            }
        }
    }

    /// Cue the player to `place`, the playing room's place now (session F108: a seek and its
    /// first frame take a while, and the room plays on meanwhile).
    fn cue_to_playing_room(&mut self, place: f64, now: i64) {
        let to = self.drift.cued_seek_playing(place, now);
        self.cue(SeatCue::Seek { to, cue: None });
    }

    fn cue(&self, cue: SeatCue) {
        // Within a burst of what was heard together, the player's pause and place wait for the
        // burst's end: one of each, the last, not every stale step in turn.
        if let Some(held) = self.held_cues.borrow_mut().as_mut() {
            match cue {
                SeatCue::Pause(p) => {
                    held.pause = Some(p);
                    return;
                }
                SeatCue::Seek { to, cue: None } => {
                    // A later place with no wait of its own keeps the wait an earlier seek in
                    // the burst cued: its Ready is still owed (session F51: a backlog's resume
                    // overwrote the seek's, and the room waited 153 s for a Ready never sent).
                    let owed = match held.seek {
                        Some(SeatCue::Seek { cue, .. }) => cue,
                        _ => None,
                    };
                    held.seek = Some(SeatCue::Seek { to, cue: owed });
                    return;
                }
                SeatCue::Seek { .. } => {
                    held.seek = Some(cue);
                    return;
                }
                _ => {}
            }
        }
        if session_log()
            && let SeatCue::Seek { to, cue } = &cue
        {
            tracing::info!(target: kaeri_room::SESSION, "cue Seek to={to:.3} wait={cue:?}");
        }
        if let Some(cues) = &self.cues {
            if let SeatCue::Seek { cue: Some(wseq), .. } = &cue {
                self.seek_cued.set(Some((*wseq, self.now())));
            }
            let _ = cues.send(cue);
        }
    }

    /// Hold the player's pause and seek cues until [`Task::release_cues`].
    fn hold_cues(&self) {
        // Cues still held for late writes a moment ago stay held with the new ones.
        self.held_cues.borrow_mut().get_or_insert_with(HeldCues::default);
    }

    /// The burst is over: its last seek (to the room's place now, while the room plays) and its
    /// last pause go to the player.
    fn release_cues(&mut self) {
        let Some(held) = self.held_cues.borrow_mut().take() else { return };
        if let Some(SeatCue::Seek { to, cue }) = held.seek {
            let now = self.now();
            if cue.is_none() {
                self.cue_room_place(to, now);
            } else if let Some(place) = self.room_place(now) {
                // The room plays: the seek's wait ended in the burst, without this seat (session
                // F113: back from an outage, the seek and the answer placing the room playing
                // came together, and the player landed the outage behind). Its Ready is owed
                // to no one, but said as before.
                let to = self.drift.cued_seek_playing(place, now);
                self.cue(SeatCue::Seek { to, cue });
            } else {
                self.drift.cued_seek(to, now);
                self.cue(SeatCue::Seek { to, cue });
            }
        }
        if let Some(paused) = held.pause {
            self.cue(SeatCue::Pause(paused));
        }
    }

    /// The player closed without finishing: Player closed, unless this device has no source
    /// for the episode or its source picker is open, which the closed player doesn't change.
    fn close_player(&mut self) {
        self.set_status(|s| {
            if !matches!(s.s, StateCode::NoSource | StateCode::Choosing) {
                s.s = StateCode::PlayerClosed;
            }
        });
    }

    /// Tell the player to play or pause with the room. Before the room has a playhead (a
    /// player handing over to a room it starts) there is nothing to follow yet: the player
    /// stays as it is, and the room starts from it.
    fn cue_play(&mut self) {
        if self.room.playhead().is_none() {
            return;
        }
        let paused = !self.room.playing();
        let now = self.now();
        // A start count's release that comes late (the engine looked after the zero) plays from
        // the room's place, not from where the player waited (session F76): a gap of a few
        // tenths would stay, under what drift corrects.
        let count_zero = (!paused).then(|| self.room.take_count_zero()).flatten();
        if self.pause.tell(paused, now) {
            if !paused {
                self.played_at = Some(now);
                if count_zero.is_some_and(|zero| now - zero > RELEASE_LATE_MS)
                    && self
                        .room
                        .playhead()
                        .is_some_and(|h| self.status.ep.as_ref() == Some(&h.ep))
                    && let Some(place) = self.room.position(now)
                {
                    self.cue_to_playing_room(place, now);
                }
            }
            self.cue(SeatCue::Pause(paused));
        }
    }

    fn look_up(&mut self, ep: Ep) {
        if self.infos.contains_key(&ep) {
            return;
        }
        let fallback = self.target.title.clone();
        self.infos.insert(
            ep.clone(),
            RoomEpisodeInfo {
                id: AnilistId::new(ep.0),
                episode: ep.1.clone(),
                title: fallback.clone().unwrap_or_default(),
                name: None,
                banner_url: None,
                cover_url: None,
            },
        );
        let meta = self.env.meta.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let _ = tx.send(info(&meta, &ep, fallback.as_deref()).await);
        });
        self.pending_infos.push(rx);
    }

    fn view(&self) -> RoomView {
        let now = self.now();
        let room = &self.room;
        let head = room.playhead();
        // Paused, the place was last moved by a seek or a skip of someone who didn't pause it.
        let mover = head
            .filter(|h| !h.play && matches!(h.cause, Cause::Seek | Cause::SkipOpening))
            .map(|h| &h.by)
            .filter(|by| head.and_then(wire::Playhead::pauser) != Some(*by));
        let waited = room.waited(now);
        let waiting: Vec<PausedFor> = waited
            .iter()
            .map(|w| PausedFor {
                id: w.mid.clone(),
                name: self.name_of(&w.mid),
                you: w.mid == self.me,
                reason: reason(w.reason),
                since_ms: w.since,
            })
            .collect();
        let oldest = waited.iter().map(|w| w.since).min();
        let present = room.present(now);
        let carried = room.carried_past(now);
        let up_next = head.and_then(|h| {
            let next = h.next.as_ref()?;
            let episode = self.infos.get(next).cloned()?;
            let waiting_for: Vec<String> =
                room.up_next_waiting_for(now).into_iter().map(|m| m.name.clone()).collect();
            match &h.up {
                Up::Counting { .. } => Some(RoomUpNext {
                    episode,
                    ends_at_ms: room.up_next_ends_at(now),
                    waiting_for: Vec::new(),
                    cancelled_by: None,
                }),
                Up::Cancelled => Some(RoomUpNext {
                    episode,
                    ends_at_ms: None,
                    waiting_for: Vec::new(),
                    cancelled_by: Some(self.who(&h.by)),
                }),
                Up::None if self.status.ue && !waiting_for.is_empty() => Some(RoomUpNext {
                    episode,
                    ends_at_ms: None,
                    waiting_for,
                    cancelled_by: None,
                }),
                Up::None => None,
            }
        });
        let share = RoomShare {
            secret: self.target.secret,
            relays: if self.target.relays.iter().map(String::as_str).eq(DEFAULT_RELAYS) {
                Vec::new()
            } else {
                self.target.relays.clone()
            },
            // An invite made with no name set carries none: "You're invited", not "Mac invited
            // you".
            by: self.env.name_chosen.then(|| self.name.clone()),
            // Rebuilt with every view, so the title comes in once its lookup lands (F107); a
            // stand-in from a failed one is no title.
            title: head
                .and_then(|h| self.infos.get(&h.ep))
                .filter(|i| !i.title.is_empty() && i.title != stand_in_title(i.id))
                .map(|i| i.title.clone()),
            episode: head.map(|h| h.ep.1.clone()),
        };
        RoomView {
            room_id: RoomKeys::new(self.target.secret).room_id_hex(),
            name: self.name.clone(),
            name_chosen: self.env.name_chosen,
            connection: self.connection,
            episode: self.status.ep.as_ref().map(episode_of),
            // Before any playhead, a recent room's own record: its show and episode, never the
            // member's name in their place on the card.
            room_episode: match head {
                Some(h) => self.infos.get(&h.ep).cloned(),
                None => self.target.kept.as_ref().map(|ep| RoomEpisodeInfo {
                    id: AnilistId::new(ep.0),
                    episode: ep.1.clone(),
                    title: self.target.title.clone().unwrap_or_default(),
                    name: None,
                    banner_url: None,
                    cover_url: None,
                }),
            },
            next_episode: head
                .and_then(|h| h.next.as_ref())
                .and_then(|n| self.infos.get(n).cloned()),
            link: Some(share.https_link()),
            playing: room.playing(),
            before_play: room.before_play(),
            starts_at_ms: room.starts_at(),
            // Kept through a seek or a new episode while paused (session F68); the place goes to
            // whoever moved it (E10).
            paused_by: head.and_then(wire::Playhead::pauser).map(|by| self.name_of(by)),
            paused_by_you: head
                .and_then(wire::Playhead::pauser)
                .is_some_and(|by| *by == self.me),
            moved_by: mover.filter(|by| **by != self.me).map(|by| self.name_of(by)),
            moved_by_you: mover.is_some_and(|by| *by == self.me),
            position: room.position(now),
            position_at_ms: now,
            wait_shown_at_ms: oldest.map(|at| at + kaeri_room::room::WAIT_SHOWN_AFTER),
            carry_on_at_ms: oldest.map(|at| at + CARRY_ON_AFTER_MS),
            can_carry_on: oldest.is_some_and(|at| now - at >= CARRY_ON_AFTER_MS),
            can_dont_wait: waited.iter().any(|w| w.mid == self.me),
            waiting,
            carried_on: (!carried.is_empty()).then(|| {
                let by = head.map(|h| h.by.clone()).unwrap_or_default();
                RoomCarriedOn {
                    by: self.name_of(&by),
                    by_you: by == self.me,
                    past: carried.iter().map(|m| m.name.clone()).collect(),
                }
            }),
            up_next,
            sources: None,
            relays: self.relays.clone(),
            looking: !self.joined,
            move_candidates: present
                .iter()
                .filter(|m| m.mid != self.me)
                .map(|m| {
                    let muted = self.muted.get(&m.mid).copied().unwrap_or(false);
                    MoveCandidate {
                        id: m.mid.clone(),
                        name: m.name.clone(),
                        muted,
                        ticked: !muted,
                    }
                })
                .collect(),
            moved: self.moved.as_ref().map(|(by, went)| RoomMoved {
                by: self.name_of(by),
                went: went.iter().map(|m| self.name_of(m)).collect(),
            }),
            latency_ms: self.relays.iter().filter_map(|r| r.rtt_ms).min(),
        }
    }

    fn members(&self) -> Vec<RoomMember> {
        let now = self.now();
        self.room
            .members()
            .into_iter()
            .filter(|m| self.room.shown(m, now))
            .map(|m| {
                let mut row = member_of(&self.room, m, now, &self.muted);
                if row.you && row.behind_s.is_some() {
                    row.behind_s = self.own_behind(now);
                }
                row
            })
            .collect()
    }

    /// How far your own player is behind the room: from its last sample, or as a held scene
    /// posed it. The room's own record of you keeps no player clock to count from.
    fn own_behind(&self, now: i64) -> Option<f32> {
        #[cfg(feature = "testing")]
        if let (true, Some(b)) = (self.held, self.held_behind) {
            return Some(b as f32);
        }
        let pos = self.status.pos?;
        Some((self.room.position(now)? - pos).max(0.0) as f32)
    }

    /// Tell the front end what changed.
    /// Keep this room in recent rooms, with its episode and who is there, as they change.
    fn remember(&mut self) {
        if !self.joined {
            return;
        }
        let Some(head) = self.room.playhead() else { return };
        let ep = head.ep.clone();
        let info = self.infos.get(&ep);
        let title = info.map(|i| i.title.clone()).unwrap_or_default();
        if title.is_empty() {
            return;
        }
        let keys = RoomKeys::new(self.target.secret);
        let room_id = keys.room_id_hex();
        let mut names: Vec<String> = self
            .room
            .members()
            .into_iter()
            .filter(|m| m.mid != self.me && m.left_at.is_none())
            .map(|m| m.name.clone())
            .collect();
        names.sort();
        // Who was there stays once they've gone: names only grow while in the room.
        if let Some((id, _, _, before)) = &self.remembered
            && *id == room_id
        {
            for name in before {
                if !names.contains(name) {
                    names.push(name.clone());
                }
            }
            names.sort();
        }
        let key = (room_id.clone(), ep.clone(), title.clone(), names.clone());
        if self.remembered.as_ref() == Some(&key) {
            return;
        }
        let relays = if self.target.relays.iter().map(String::as_str).eq(DEFAULT_RELAYS) {
            Vec::new()
        } else {
            self.target.relays.clone()
        };
        let row = kaeri_store::RecentRoom {
            room_id,
            secret: base64url(&self.target.secret),
            relays,
            identity: self.identity.secret_hex(),
            name: self.name.clone(),
            anilist_id: AnilistId::new(ep.0),
            title,
            episode: ep.1.clone(),
            names,
            cover_url: info.and_then(|i| i.cover_url.clone()),
            last_at: self.now() / 1000,
        };
        match self.env.store.remember_room(&row) {
            Ok(()) => {
                self.remembered = Some(key);
                self.stamp_alive();
            }
            Err(e) => {
                tracing::warn!(error = %e, "room: couldn't keep the room in recent rooms")
            }
        }
    }

    /// The room's episode and its next, for [`play_in_room`] on the engine's side, and where
    /// its Up next will take everyone, for the playback's window (see [`KeptForUpNext`]).
    fn publish_episodes(&mut self) {
        let now = self.room.playhead().map(|h| (h.ep.clone(), h.next.clone()));
        *self.episodes.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = now;
        let head = self.room.playhead();
        let ep = head.map(|h| (AnilistId::new(h.ep.0), h.ep.1.clone()));
        let moving_on = head
            .filter(|h| !matches!(h.up, Up::Cancelled))
            .and_then(|h| Some((h, h.next.as_ref()?)))
            .map(|(h, next)| MovingOn {
                from: (AnilistId::new(h.ep.0), h.ep.1.clone()),
                to: (AnilistId::new(next.0), next.1.clone()),
            });
        self.kept.say(moving_on, ep);
    }

    fn refresh(&mut self) {
        self.remember();
        self.publish_episodes();
        let at = self.now();
        let place = self.room.playhead().map(|h| {
            (h.ep.clone(), self.room.position(at).unwrap_or(0.0), at, self.room.playing())
        });
        *self.env.place.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = place;
        let view = self.view();
        let mut compare = view.clone();
        compare.position_at_ms = 0;
        compare.position = compare.position.map(|p| p.floor());
        let told = self.told_view.as_ref().map(|v| {
            let mut v = v.clone();
            v.position_at_ms = 0;
            v.position = v.position.map(|p| p.floor());
            v
        });
        if told.as_ref() != Some(&compare)
            || told.as_ref().is_some_and(|t| t.playing != view.playing)
        {
            if self.told_view.is_none() {
                self.say(Event::RoomJoined(view.clone()));
            } else {
                self.say(Event::RoomState(view.clone()));
            }
            self.told_view = Some(view);
        }
        let members = self.members();
        if members != self.told_members {
            self.say(Event::RoomMembers(members.clone()));
            self.told_members = members;
        }
        self.cue_play();
    }

    /// Why a join by a link that no one answered ends: the invite was replaced, or no one
    /// answered in time (see `unanswered_since`).
    fn join_failed(&self) -> Option<Msg> {
        if self.replaced {
            return Some(Msg::RoomLookReplaced);
        }
        let since = self.unanswered_since?;
        (self.now() - since >= NO_ANSWER_AFTER_JOIN_MS).then_some(Msg::RoomLookNoAnswer)
    }

    /// The room answered: what was replayed from before this device came is taken now.
    fn answered(&mut self) {
        self.unanswered_since = None;
        let mut replays = std::mem::take(&mut self.replays);
        replays.sort_by_key(|b| b.t);
        // How long the relays kept them is no member's delay: taken as one, a member's own
        // answer after them read seconds early, and its place was dropped (session F48).
        self.room.set_replaying(true);
        for body in replays {
            self.on_heard(Heard::Body(Box::new(body)));
        }
        self.room.set_replaying(false);
    }

    /// End a join no one answered, with why.
    fn leave_unanswered(&mut self, reason: Msg) {
        self.replays.clear();
        self.leave_room();
        self.say(Event::RoomLeft { why: RoomLeftWhy::Failed { reason } });
    }

    /// The engine ran at `now`: after a sleep (the tick or a sample [`ASLEEP_AFTER_MS`] late),
    /// a player sped up or slowed down by the room goes to normal speed at once and is held
    /// there, with no jump, until the room is heard again; and the room is asked at once.
    fn ran(&mut self, now: i64) {
        let asleep = self.ran_at.is_some_and(|at| now - at > ASLEEP_AFTER_MS);
        self.ran_at = Some(now);
        if !asleep || !self.joined {
            return;
        }
        let acts = self.drift.slept(now);
        if session_log() {
            tracing::info!(target: kaeri_room::SESSION, "slept at={now} acts={acts:?}");
        }
        for act in acts {
            if let kaeri_room::drift::Act::Speed(rate) = act {
                self.cue(SeatCue::Speed(rate));
            }
        }
        self.ask_place(now);
    }

    /// A paused player says its place once and then nothing, and its seat says Ready only on
    /// a frame at a cue's target: one paused off the target, or at the room's place with no cue,
    /// never said it (session F51: rooms held 153 s for it). In a paused room this seat, paused
    /// at the room's place, is ready for a wait no seek was cued for (one that was is the seat's
    /// to say, at a frame there); paused elsewhere, it is cued there again, its Ready owed, every
    /// [`READY_RECUE_MS`] at most.
    fn ready_check(&mut self, now: i64) {
        let Some(head) = self.room.playhead() else { return };
        let (wseq, ep) = (head.wseq, head.ep.clone());
        if self.room.playing()
            || self.status.s != StateCode::Watching
            || self.status.rdy == Some(wseq)
            || self.status.ep.as_ref() != Some(&ep)
            || self.player_paused != Some(true)
            || self.cues.is_none()
        {
            return;
        }
        let (Some(place), Some(pos)) = (self.room.position(now), self.status.pos) else {
            return;
        };
        let cued = self.seek_cued.get();
        if (place - pos).abs() <= READY_WITHIN_S {
            // Cued a seek for this wait, the player may say the place while still seeking, before
            // any frame there: its seat says Ready once it lands.
            if cued.is_some_and(|(w, _)| w == wseq) {
                return;
            }
            if session_log() {
                tracing::info!(
                    target: kaeri_room::SESSION,
                    "ready at the room's place wait={wseq} pos={pos:.3} room={place:.3}"
                );
            }
            self.set_status(|s| s.rdy = Some(wseq));
        } else if cued.is_none_or(|(w, at)| w != wseq || now - at >= READY_RECUE_MS) {
            self.drift.cued_seek(place, now);
            self.cue(SeatCue::Seek { to: place, cue: Some(wseq) });
        }
    }

    /// No one else here, but for `asker`: none present, and nobody heard from live, known or
    /// not, in the time a member reads Reconnecting (a joiner unanswered knows nobody yet), but
    /// those who left (session F67). A request's own sender doesn't make this device less alone
    /// for answering it (F63; F74 review: a returning device stopped answering a newcomer).
    fn alone_but(&self, now: i64, asker: Option<&Mid>) -> bool {
        let someone = |mid: &Mid| {
            *mid != self.me
                && Some(mid) != asker
                && self.room.member(mid).is_none_or(|m| m.left_at.is_none())
        };
        self.room.present(now).iter().all(|m| !someone(&m.mid))
            && self.heard_others.iter().all(|(mid, at)| {
                !someone(mid) || now - at > kaeri_room::room::RECONNECTING_AFTER
            })
    }

    /// Everyone else here is unsure of their place too (each has asked lately): how many come
    /// before this device in the turns. Devices placed before go first, then joiners, each by
    /// member id (F74b review: a joiner's empty place could win over a returning device's).
    fn all_unsure(&self, now: i64) -> Option<i64> {
        let fresh = |mid: &Mid| {
            self.asked_by.get(mid).is_some_and(|(at, _)| now - at <= ASKED_FRESH_MS)
        };
        let present = self.room.present(now);
        let mut others: Vec<&Mid> =
            present.iter().map(|m| &m.mid).filter(|mid| **mid != self.me).collect();
        // Someone asking who isn't known here (their Hello came before this device did) is
        // unsure too, and in the turns (session F88b: a joiner never counted a member back
        // from the background, and only that member could take a turn).
        for mid in self.asked_by.keys() {
            let gone = self.room.member(mid).is_some_and(|m| m.left_at.is_some());
            if *mid != self.me && !gone && fresh(mid) && !others.contains(&mid) {
                others.push(mid);
            }
        }
        if others.is_empty() || !others.iter().all(|mid| fresh(mid)) {
            return None;
        }
        // One rule for a joiner, read alike everywhere: joining, not yet placed, as this device
        // knows of itself and the others hear in its Status (session F88c: judged by the time
        // since its Hello, devices could read the 30 s mark either side and take two places).
        let joiner = |mid: &Mid| {
            if *mid == self.me {
                self.room.is_joining()
            } else {
                self.room.member(mid).is_some_and(|m| m.status.jn)
            }
        };
        let mine = (joiner(&self.me), &self.me);
        Some(others.iter().filter(|mid| (joiner(mid), **mid) < mine).count() as i64)
    }

    /// Everyone else here is unsure too, and this device's turn has come: [`UNSURE_GIVE_UP_MS`]
    /// since the room became all unsure, and [`UNSURE_STEP_MS`] more for each before it. A room
    /// whose devices all lost their place (its starter gone, the rest back from an outage)
    /// settles on the first one's (session F74).
    fn everyone_unsure(&self, now: i64) -> bool {
        let (Some(since), Some(before)) = (self.all_unsure_since, self.all_unsure(now)) else {
            return false;
        };
        now - since >= UNSURE_GIVE_UP_MS + before * UNSURE_STEP_MS
    }

    /// No one answered: this device takes the room's place as its own.
    fn place_self(&mut self) {
        self.room.place_here();
        #[cfg(feature = "testing")]
        SELF_PLACED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(self.me.clone());
    }

    /// This device's place in the room is in doubt (a join, a sleep, a return, or everyone
    /// watching far from it): it asks the room, answers no one's request, and reads in step
    /// for no one until its own answer comes (sessions F48, F51).
    fn ask_place(&mut self, now: i64) {
        self.place_asked = now;
        self.room.unplace();
        self.send(Message::SyncReq { nonce: random_hex(8), peek: false });
    }

    /// [`Task::ask_place`] on a return to the app, or after this device's own refresh of its
    /// relays: nothing went wrong, so its own row keeps reading as it did (0.6.1 A4).
    fn ask_again(&mut self, now: i64) {
        self.place_asked = now;
        self.room.ask_again();
        self.send(Message::SyncReq { nonce: random_hex(8), peek: false });
    }

    /// The relays' sockets open again at once (back in the app, a network path change). Their
    /// reopening reads as nothing for [`REFRESH_GRACE_MS`].
    fn reopen(&mut self, now: i64) {
        if session_log() {
            tracing::info!(target: kaeri_room::SESSION, "relays reopen");
        }
        self.refreshed_at = Some(now);
        let _ = self.link.out.send(Out::Refresh);
    }

    fn in_refresh(&self, now: i64) -> bool {
        self.refreshed_at.is_some_and(|at| now - at <= REFRESH_GRACE_MS)
    }

    /// The catch-up after an outage is over: what was held goes in, in the order it was written,
    /// and the player is told only where it ends.
    fn catch_up_done(&mut self) {
        if self.catch_up.as_ref().is_none_or(|(until, _)| self.now() < *until) {
            return;
        }
        let Some((_, held)) = self.catch_up.take() else { return };
        self.hold_cues();
        // How long the relays kept what was said meanwhile is no member's delay (session F54c):
        // taken as one, it filled their windows, and the answer to this seat's own ask after
        // them read seconds early and placed nothing.
        self.room.set_replaying(true);
        for heard in in_written_order(held) {
            self.on_heard(heard);
        }
        self.room.set_replaying(false);
        self.late_heard = false;
        self.release_cues();
        self.refresh();
    }

    fn tick(&mut self) {
        self.catch_up_done();
        self.send_due_hello();
        let now = self.now();
        self.ran(now);
        self.room.settle(now);
        // Gone silent until Left (died, or a ghost): said as any leaving is.
        for mid in self.room.take_expired() {
            let name = self.name_of(&mid);
            self.message(RoomMessageKind::Left { name });
        }
        if self.joined {
            // Unplaced, or everyone says this device's place is far off: ask again.
            let lost = !self.room.placed() || self.room.far_off(now);
            if self.room.placed() {
                self.turn_asked = false;
            }
            if !self.room.placed() && self.all_unsure(now).is_some() {
                self.all_unsure_since.get_or_insert(now);
            } else {
                self.all_unsure_since = None;
            }
            // Its ask unanswered, alone (session F67: a lone device asked every 5 s and read
            // Reconnecting for good), or with everyone else unsure too, in its turn (F74: an
            // unsure device answers no one, so a room of them would wait for ever): this device
            // is the room, and its place the room's.
            // In its turn it asks once more first, and takes its own place only if that ask
            // goes unanswered: the one before it may have just taken its own.
            // The turn is looked at every tick, not only at the next ask (session F88b: a room
            // of unsure devices took 16 to 25 s to settle).
            let unsure = !self.room.placed();
            let since_ask = now - self.place_asked;
            if unsure && lost && since_ask >= SYNC_ASK_AGAIN_MS && self.alone_but(now, None) {
                self.place_self();
            } else if unsure && self.everyone_unsure(now) {
                if !self.turn_asked {
                    self.turn_asked = true;
                    self.ask_place(now);
                } else if since_ask >= SYNC_WAIT.as_millis() as i64 {
                    self.place_self();
                    // The asks it held back, unsure, are answered now and at once: the next in
                    // turn takes this place, not one of its own (F74 review; F88b: in the order,
                    // the answer came up to 400 ms late, and the next could take its own).
                    let held = held_in_turn(&self.asked_by, now, |mid| {
                        self.room.member(mid).is_some_and(|m| m.status.jn)
                    });
                    for nonce in held {
                        self.room.answer_now(&nonce, now);
                    }
                    self.answer_due();
                }
            } else if lost && since_ask >= SYNC_ASK_AGAIN_MS {
                self.turn_asked = false;
                self.ask_place(now);
            }
            self.ready_check(now);
            self.up_next(now);
            self.stall(now);
            self.relays_check(now);
            self.answer_due();
            if self.rehello_at.is_some_and(|at| now >= at) {
                self.rehello_at = None;
                self.hello();
            }
        }
        // Waits worth saying in the chat: past 1 s.
        let waited = self.room.waited(now);
        let wseq = self.room.playhead().map_or(0, |h| h.wseq);
        // Before play the header says it ("Starting when Ren is ready"): nothing was paused,
        // so the chat has no wait line.
        if let Some(first) = waited.first()
            && !self.room.before_play()
            && now - first.since >= kaeri_room::room::WAIT_SHOWN_AFTER
            && self.said_wait != wseq
        {
            self.said_wait = wseq;
            let names = waited.iter().map(|w| self.who_in_list(&w.mid)).collect();
            self.message(RoomMessageKind::WaitingFor { names, reason: reason(first.reason) });
        }
        let period = if waited.iter().any(|w| w.mid == self.me) {
            HEARTBEAT_WAITED_MS
        } else {
            HEARTBEAT_MS
        };
        if self.joined && now - self.last_sent >= period {
            self.send(Message::Heartbeat);
        }
        if self.joined && now - self.alive_stamped >= alive_every_ms() {
            self.stamp_alive();
        }
        if self.chat.tick(now) {
            self.say(Event::RoomChat(self.chat.conversation()));
        }
        self.offers.retain(|id, offer| {
            let keep = offer.expires > now;
            if !keep {
                let _ = self.env.tx.send(Event::RoomMoveOfferGone { id: id.clone() });
            }
            keep
        });
        // A refresh's grace is over: relays still down read as they are, and none up is an
        // outage, asked through as any other once one is back.
        if !self.in_refresh(now) {
            if std::mem::take(&mut self.refresh_down) {
                self.connection = RoomConnection::Reconnecting { relays_up: 0 };
            }
            if self.relays != self.relays_heard {
                self.relays = self.relays_heard.clone();
            }
        }
        self.refresh();
    }

    /// The relays as shown at `now`: as heard, except that within a refresh's grace one heard
    /// down that read healthy still reads so.
    fn relays_shown(&self, now: i64) -> Vec<RelayHealth> {
        if !self.in_refresh(now) {
            return self.relays_heard.clone();
        }
        self.relays_heard
            .iter()
            .map(|r| {
                let was = self.relays.iter().find(|o| o.url == r.url && o.healthy);
                if r.healthy { r.clone() } else { was.cloned().unwrap_or_else(|| r.clone()) }
            })
            .collect()
    }

    fn on_heard(&mut self, heard: Heard) {
        if matches!(heard, Heard::Body(_))
            && let Some((_, held)) = self.catch_up.as_mut()
        {
            held.push(heard);
            return;
        }
        match heard {
            Heard::KeyReplaced => {
                if !self.synced {
                    self.replaced = true;
                }
            }
            Heard::Retired(body) => {
                // The retired key admits no one: only a member present here, still on it, and
                // nothing that joins or syncs.
                let now = self.now();
                let present = self
                    .room
                    .present(now)
                    .iter()
                    .any(|m| m.mid == body.mid && m.mid != self.me);
                let joins = matches!(
                    body.m,
                    Message::Hello { .. } | Message::SyncReq { .. } | Message::SyncAns { .. }
                );
                if present && !joins {
                    self.on_heard(Heard::Body(body));
                } else if session_log() {
                    tracing::info!(
                        target: kaeri_room::SESSION,
                        "dropped {} from={} t={} why=retired key",
                        message_kind(&body.m),
                        self.log_from(&body),
                        body.t,
                    );
                }
            }
            Heard::Body(body) => {
                if body.mid == self.me {
                    if session_log() {
                        let now = self.now();
                        tracing::info!(
                            target: kaeri_room::SESSION,
                            "echo {} t={} late_ms={}",
                            message_kind(&body.m),
                            body.t,
                            now - body.t,
                        );
                    }
                    if let Message::Playhead(head) = &body.m {
                        self.room.echoed(head);
                    }
                    if let Message::Chat { id, .. } | Message::React { id, .. } = &body.m {
                        self.chat.echoed(id, &self.name.clone());
                        self.say(Event::RoomChat(self.chat.conversation()));
                    }
                    return;
                }
                // What this device's own look just before said, handed on by the relays: its
                // own words, not someone asking (session F96).
                let room_id = RoomKeys::new(self.target.secret).room_id_hex();
                if self.env.looks.is_own(&room_id, &body.mid, self.now()) {
                    if session_log() {
                        let now = self.now();
                        tracing::info!(
                            target: kaeri_room::SESSION,
                            "echo {} (look) t={} late_ms={}",
                            message_kind(&body.m),
                            body.t,
                            now - body.t,
                        );
                    }
                    return;
                }
                let now = self.now();
                if session_log() {
                    tracing::info!(
                        target: kaeri_room::SESSION,
                        "heard {} from={} t={} late_ms={} st={:?}",
                        message_kind(&body.m),
                        self.log_from(&body),
                        body.t,
                        now - body.t,
                        body.st.s,
                    );
                }
                // Someone in the room, written since this device came (not a replay from before
                // it): the join was answered. Both sides on the corrected clock, as `t` is.
                match self.unanswered_since {
                    Some(since)
                        if body.t >= self.link.corrected(since) - SINCE_CAME_SLACK_MS =>
                    {
                        self.answered()
                    }
                    Some(_) => {
                        self.replays.push(*body);
                        return;
                    }
                    None => {}
                }
                // Written well before this device came: a relay's stored event, handed over as a
                // relay came up after the join was answered. Its delay is the relay's keeping,
                // no member's (session F74: heartbeats 5 to 26 s old set a member's least delay,
                // and its fresh answer read 4.6 s early: its place was dropped), and a request
                // in it was answered long ago (the look this device made just before joining).
                let stored =
                    self.came_t.is_some_and(|came| body.t < came - SINCE_CAME_SLACK_MS);
                // A look is no member: never someone around (session F96).
                let look = matches!(body.m, Message::SyncReq { peek: true, .. });
                if !stored && !look {
                    self.heard_others.insert(body.mid.clone(), now);
                    // Answering, it knows where the room is: no longer unsure (F74 review: its
                    // ask stayed fresh, and the next in turn took its own place too).
                    if matches!(body.m, Message::SyncAns { .. }) {
                        self.asked_by.remove(&body.mid);
                    }
                }
                // A heartbeat a heartbeat late says nothing a later one won't: a socket's own
                // retries after a network gap delivered them tens of seconds late, all at once.
                // Judged by the member's own delays (`Room::lateness`), whatever the clocks.
                let late = self.room.lateness(&body.mid, &body.from, now - body.t);
                if matches!(body.m, Message::Heartbeat) && late > HEARTBEAT_MS {
                    if !stored {
                        self.room.heard_delay(&body.mid, &body.from, now - body.t);
                    }
                    if session_log() {
                        tracing::info!(
                            target: kaeri_room::SESSION,
                            "dropped Heartbeat from={} t={} why=late late_ms={late}",
                            self.log_from(&body),
                            body.t,
                        );
                    }
                    return;
                }
                // The room as it is now: a player held since the engine slept goes on.
                // A write heard late may come in more than one delivery: the rest of its burst
                // a moment after it (session F25c).
                if matches!(body.m, Message::Playhead(_)) && late > HEARD_FRESH_MS {
                    self.late_heard = true;
                }
                if late <= HEARD_FRESH_MS {
                    self.drift.heard(now);
                }
                let mover = matches!(body.m, Message::Leave).then(|| body.mid.clone());
                let before = session_log().then(|| self.room.relays().to_vec());
                let from = session_log().then(|| self.log_from(&body));
                // A seek heard is said from where the room had played to, not from its last
                // playhead's place: "jumped from 10:05" for a seek from 10:31, 26 s after the
                // room resumed at 10:05.
                // Heard late, from where the room was when it was written, not on hearing.
                if matches!(body.m, Message::Playhead(_)) {
                    let late = self
                        .room
                        .lateness(&body.mid, &body.from, now - body.t)
                        .clamp(0, 60_000);
                    self.seek_from = self.room.position(now - late);
                }
                // Session F81: the relays replay a room's last seconds to a device as it comes,
                // and the answers to its own request list who is there. Only a Hello written
                // since this device came is someone joining; a member first seen any other way
                // (an older Hello, a sync answer's list) was there already.
                let says_joined = match &body.m {
                    Message::Hello { .. } => {
                        self.came_t.is_none_or(|came| body.t >= came - SINCE_CAME_SLACK_MS)
                    }
                    Message::SyncAns { .. } => false,
                    _ => true,
                };
                let replaying = self.room.replaying();
                self.room.set_replaying(replaying || stored);
                let happenings = self.room.receive(*body, now);
                self.room.set_replaying(replaying);
                for happening in happenings {
                    if !says_joined && matches!(happening, Happening::Joined { .. }) {
                        continue;
                    }
                    // Session F88: a sync request written before this device came was the others'
                    // to answer, and was; answering it now only adds traffic.
                    if stored && matches!(happening, Happening::SyncRequested { .. }) {
                        continue;
                    }
                    self.on_happening(happening);
                }
                self.seek_from = None;
                if let (Some(before), Some(from)) = (before, from)
                    && before != self.room.relays()
                {
                    tracing::info!(
                        target: kaeri_room::SESSION,
                        "relays list by={from} seq={} list={:?}",
                        self.room.relays_seq(),
                        self.room.relays(),
                    );
                }
                let _ = mover;
            }
            Heard::Up { relays_up } => {
                if session_log() {
                    tracing::info!(target: kaeri_room::SESSION, "relays up={relays_up}");
                }
                // Back on a relay after none: say where this device is and ask the room again.
                // Nothing relies on relays keeping events.
                // Only after one was up: a pool says none while its sockets open, after a
                // starter's Hello, and a lone starter that asked then never had its place again
                // (session F67).
                let was_down = self.ever_up
                    && matches!(self.connection, RoomConnection::Reconnecting { .. });
                let now = self.now();
                // None up for this device's own refresh is no outage within its grace: the room
                // doesn't read Reconnecting for it (0.6.1 A4, E22). See `tick` for after it.
                let own_refresh = self.ever_up && !was_down && self.in_refresh(now);
                self.ever_up |= relays_up > 0;
                if relays_up == 0 {
                    self.down_since.get_or_insert(now);
                } else if let Some(since) = self.down_since.take() {
                    // What was kept for a relay leaves now: its echo is due from now (F77b).
                    self.room.writes_left(now, since);
                }
                let reopened = relays_up > 0 && std::mem::take(&mut self.refresh_down);
                if relays_up == 0 && own_refresh {
                    self.refresh_down = true;
                }
                if (was_down || reopened) && relays_up > 0 && self.joined {
                    // What was said meanwhile comes now, newest first: held, and taken in the
                    // order it was written (see `catch_up_done`).
                    let until = self.now() + CATCH_UP_MS;
                    self.catch_up.get_or_insert((until, Vec::new()));
                    self.send(Message::Status);
                    let now = self.now();
                    if was_down {
                        self.ask_place(now);
                    } else if self.refreshed_at.is_some_and(|at| self.place_asked < at) {
                        // A return asked already, as the refresh began; its ask went out on
                        // the reopened sockets.
                        self.ask_again(now);
                    }
                }
                if !self.refresh_down {
                    self.connection = if relays_up == 0 {
                        RoomConnection::Reconnecting { relays_up: 0 }
                    } else if self.joined {
                        RoomConnection::Connected
                    } else {
                        RoomConnection::Joining
                    };
                }
            }
            Heard::Relays(list) => {
                // A bit per room relay that works here, and the round trip, in every status.
                let ok = list
                    .iter()
                    .take(8)
                    .enumerate()
                    .filter(|(_, r)| r.healthy)
                    .fold(0u8, |bits, (i, _)| bits | (1 << i));
                let rtt = list.iter().filter_map(|r| r.rtt_ms).min().unwrap_or(0);
                if session_log()
                    && (self.relays_heard.len() != list.len()
                        || self
                            .relays_heard
                            .iter()
                            .zip(&list)
                            .any(|(was, now)| was.url != now.url || was.healthy != now.healthy))
                {
                    let each: Vec<String> = list
                        .iter()
                        .map(|r| {
                            format!(
                                "{}:{}:{}",
                                r.url.trim_start_matches("wss://"),
                                if r.healthy { "ok" } else { "down" },
                                r.rtt_ms.map_or_else(|| "-".to_owned(), |ms| ms.to_string()),
                            )
                        })
                        .collect();
                    tracing::info!(
                        target: kaeri_room::SESSION,
                        "relays health ok={ok:#010b} each={}",
                        each.join(","),
                    );
                }
                self.status.ok = ok;
                self.status.rtt = rtt.min(u32::from(u16::MAX)) as u16;
                self.relays_heard = list
                    .into_iter()
                    .map(|r| RelayHealth { url: r.url, healthy: r.healthy, rtt_ms: r.rtt_ms })
                    .collect();
                let now = self.now();
                self.relays = self.relays_shown(now);
            }
            Heard::Flushed => self.say(Event::RoomFlushed),
            Heard::Backdate { mid, ms } => self.room.backdate(&mid, ms),
            Heard::Pose { s, ms_ago, ep, behind, ue, hold } => {
                #[cfg(feature = "testing")]
                {
                    self.held = false;
                    self.held_behind = None;
                }
                let now = self.now();
                let head = self.room.playhead().cloned();
                let ep = ep.or_else(|| head.as_ref().map(|h| h.ep.clone()));
                let ready =
                    s == StateCode::Watching && head.as_ref().map(|h| &h.ep) == ep.as_ref();
                let pos = behind.and_then(|b| Some((self.room.position(now)? - b).max(0.0)));
                self.set_status(|st| {
                    st.s = s;
                    st.ep = ep;
                    st.rdy = if ready { head.as_ref().map(|h| h.wseq) } else { None };
                    st.rejoin = false;
                    st.dw = false;
                    st.ue = ue;
                    if pos.is_some() {
                        st.pos = pos;
                    }
                });
                self.status_at = now - ms_ago;
                self.room.set_status_since(self.status.clone(), now, ms_ago);
                if self.joined {
                    self.send(Message::Status);
                }
                #[cfg(feature = "testing")]
                {
                    self.held = hold;
                    let choosing = hold && s == StateCode::Choosing;
                    self.env.held.store(choosing, std::sync::atomic::Ordering::Relaxed);
                    self.held_behind = behind.filter(|_| hold);
                }
                #[cfg(not(feature = "testing"))]
                let _ = hold;
            }
        }
    }

    fn on_happening(&mut self, happening: Happening) {
        match happening {
            Happening::Joined { mid } => {
                if self.joined {
                    let name = self.name_of(&mid);
                    self.message(RoomMessageKind::Joined { name });
                }
            }
            Happening::Renamed { mid, from } => {
                if self.joined {
                    let name = self.name_of(&mid);
                    self.message(RoomMessageKind::NameChanged { old: named(&from), name });
                }
            }
            Happening::Left { mid } => {
                let name = self.name_of(&mid);
                let went = self.moved.as_mut().is_some_and(|(by, went)| {
                    if *by == mid {
                        return false;
                    }
                    went.push(mid.clone());
                    true
                });
                if went {
                    self.message(RoomMessageKind::WentAlong { name });
                } else if self.moved.as_ref().is_some_and(|(by, _)| *by == mid) {
                    // Said as the move.
                } else {
                    self.message(RoomMessageKind::Left { name });
                }
            }
            Happening::Playhead { old, new } => self.on_playhead(old.map(|o| *o), *new),
            Happening::Retaken { lost, room } => self.on_retaken(*lost, *room),
            Happening::Chat { mid, id, text } => {
                let from = self.name_of(&mid);
                let muted = self.muted.get(&mid).copied().unwrap_or(false);
                self.chat.heard_said(&mid, &id, &from, &text, muted);
                if !muted && !self.env.hidden {
                    self.cue(SeatCue::Chat {
                        who: from.clone(),
                        you: false,
                        text: text.clone(),
                        notice: format!("{from}: {text}"),
                    });
                }
                self.say(Event::RoomChat(self.chat.conversation()));
            }
            Happening::React { mid, id, reaction, at } => {
                let from = self.name_of(&mid);
                let muted = self.muted.get(&mid).copied().unwrap_or(false);
                let reaction = from_wire(reaction);
                self.chat.heard_reaction(&mid, &id, &from, reaction, at, muted);
                if !muted {
                    self.say(Event::RoomReaction(kaeri_model::room::RoomReaction {
                        from: from.clone(),
                        you: false,
                        reaction,
                        at,
                    }));
                    self.cue(SeatCue::Reaction { who: from, reaction });
                }
                self.say(Event::RoomChat(self.chat.conversation()));
            }
            Happening::SyncRequested { from, nonce, peek } => {
                let now = self.now();
                if !peek {
                    self.asked_by.insert(from.clone(), (now, nonce.clone()));
                }
                // Unsure of its place, a device answers no one while anyone else is around to
                // (session F74: a joiner answered the look it had made itself just before,
                // with no view of the room). Alone, it is the room, and answers (F63).
                if self.joined && (self.room.placed() || self.alone_but(now, Some(&from))) {
                    self.room.will_answer_from(Some(&from), &nonce, now);
                    self.answer_due();
                }
            }
            Happening::Move { by, id, to } => {
                let now = self.now();
                self.moved = Some((by.clone(), Vec::new()));
                let name = self.name_of(&by);
                self.message(RoomMessageKind::MovedRoom { by: name.clone() });
                let from = self.room.member(&by).map(|m| m.session.clone()).unwrap_or_default();
                let mine = to.iter().find(|t| t.mid == self.me && t.pk8 == pk8(&self.session));
                if let Some(mine) = mine
                    && let Some(payload) =
                        self.link.session.open_from(&from, &mine.sealed).and_then(|plain| {
                            serde_json::from_slice::<MovePayload>(&plain).ok()
                        })
                {
                    let names = to
                        .iter()
                        .filter(|t| t.mid != self.me)
                        .map(|t| self.name_of(&t.mid))
                        .collect();
                    let title = self
                        .infos
                        .get(&payload.ep)
                        .map(|i| i.title.clone())
                        .unwrap_or_default();
                    let offer = RoomMoveOffer {
                        id: id.clone(),
                        by: name,
                        names,
                        title,
                        episode: payload.ep.1.clone(),
                        expires_at_ms: now + OFFER_LIFE_MS,
                    };
                    self.offers.insert(id, Offer { payload, expires: now + OFFER_LIFE_MS });
                    self.say(Event::RoomMoveOffer(offer));
                }
            }
            Happening::Relays { list } => {
                self.target.relays = list.clone();
                let _ = self.link.out.send(Out::Relays(list));
            }
            Happening::Rekey { by, seq, t, session, to } => {
                let me = pk8(&self.session);
                let Some(secret) = to
                    .iter()
                    .find(|(pk, _)| *pk == me)
                    .and_then(|(_, sealed)| self.link.session.open_from(&session, sealed))
                    .and_then(|plain| String::from_utf8(plain).ok())
                    .and_then(|text| unbase64url(&text))
                    .and_then(|bytes| <[u8; 16]>::try_from(bytes.as_slice()).ok())
                else {
                    // Not sealed to this session: this device was Reconnecting at the press, or,
                    // never synced by the room, came by the invite this rekey replaced (a join
                    // a moment after the press hears the rekeyer's Hello, then this).
                    if !self.synced {
                        self.replaced = true;
                    }
                    return;
                };
                if self.room.take_epoch(seq, t, &session) {
                    let _ = self.link.out.send(Out::Rekey(secret));
                    self.reprove(secret);
                    let by = self.who(&by);
                    self.message(RoomMessageKind::NewInvite { by });
                }
            }
        }
    }

    fn on_report(&mut self, report: SeatReport) {
        match report {
            SeatReport::Playing { id, episode, duration, .. } => {
                self.seat_len = duration;
                let ep = Ep(id.get(), episode);
                let wseq = self.room.playhead().map(|h| h.wseq);
                let on_room = self.room.playhead().is_some_and(|h| h.ep == ep);
                self.set_status(|s| {
                    s.s = StateCode::Watching;
                    s.ep = Some(ep);
                    s.rdy = if on_room { wseq } else { None };
                    s.rejoin = false;
                    s.dw = false;
                });
                self.pause.forget();
                self.drift.reset();
                if on_room {
                    // The places this player may still report from before it opened.
                    let placed = self.room.playhead().map(|h| h.pos).into_iter();
                    for pos in placed.chain(self.opened_at) {
                        self.drift.placed(pos);
                    }
                }
                self.stall_since = None;
                self.no_source = false;
                self.cue_play();
                if on_room
                    && let Some(pos) =
                        seat_at(self.room.playing(), self.room.position(self.now()))
                {
                    let now = self.now();
                    if self.room.playing() {
                        self.cue_to_playing_room(pos, now);
                    } else {
                        self.drift.cued_seek(pos, now);
                        self.cue(SeatCue::Seek { to: pos, cue: None });
                    }
                }
            }
            SeatReport::Ready { cue } => {
                if session_log() {
                    tracing::info!(target: kaeri_room::SESSION, "seat Ready wait={cue:?}");
                }
                let head = self.room.playhead().cloned();
                if let (Some(cue), Some(head)) = (cue, head)
                    && cue == head.wseq
                    && self.status.ep.as_ref() == Some(&head.ep)
                {
                    self.set_status(|s| s.rdy = Some(cue));
                }
            }
            SeatReport::Stalled(true) => {
                if self.stall_since.is_none() && self.status.s.player_open() {
                    self.stall_since = Some(self.now());
                }
            }
            SeatReport::Stalled(false) => {
                self.stall_since = None;
                if self.status.s == StateCode::Buffering {
                    // Playing again where it stalled: ready for the room's wait.
                    let wseq = self.room.playhead().map(|h| h.wseq);
                    self.set_status(|s| {
                        s.s = StateCode::Watching;
                        s.rdy = wseq;
                    });
                }
            }
            SeatReport::Sample { position, paused, speed, seeked, pressed, asked, last } => {
                self.seat_pos = Some(position);
                if asked {
                    self.asked_at = Some(self.now());
                    self.drift.viewer_asked(self.now());
                }
                if seeked {
                    self.drift.viewer_seeked(self.now());
                }
                if pressed {
                    self.pressed_at = Some(self.now());
                }
                #[cfg(feature = "testing")]
                let held = self.held;
                #[cfg(not(feature = "testing"))]
                let held = false;
                if !held {
                    self.status.pos = Some(position);
                    self.sampled_at = Some(self.now());
                    self.sampled_speed = speed;
                }
                self.player_paused = Some(paused);
                // Away, a pause is the system's (a call, the lock screen): never the room's.
                if self.status.bg {
                    return;
                }
                if self.status.rejoin
                    && self
                        .room
                        .position(self.now())
                        .is_some_and(|p| (p - position).abs() <= 1.0)
                {
                    self.set_status(|s| s.rejoin = false);
                }
                self.follow(position, paused, speed, seeked, pressed, last);
                // The player is going: its pause is no press, and it is told nothing again.
                if last {
                    return;
                }
                // The viewer pressed play or pause on the player; a sample from before the
                // player took the room's last cue is not a press, unless the player said so.
                let sampled = self.pause.report(paused, pressed, self.now());
                let now = self.now();
                let by_viewer = matches!(sampled, Sampled::Pressed(_))
                    && self.pressed_at.take().is_some_and(|at| now - at <= PRESSED_FOR_MS);
                match sampled {
                    Sampled::Same => {}
                    // The player never showed what it was told (its own file start unpaused it):
                    // tell it again, never take it as the viewer's.
                    Sampled::Again(paused) => self.cue(SeatCue::Pause(paused)),
                    // Not the viewer's (the player's pause never changed by itself): a stale
                    // or bursty sample. The player is told the room's state again.
                    Sampled::Pressed(_) if !by_viewer => {
                        self.pause.forget();
                        self.cue_play();
                    }
                    // The room is paused already (the app paused it too): nothing to write.
                    Sampled::Pressed(true) if !self.room.playhead().is_some_and(|h| h.play) => {
                        self.last_pause_at = Some(self.now());
                    }
                    Sampled::Pressed(true) => {
                        self.last_pause_at = Some(self.now());
                        // The room rests where the viewer stopped the player, not where the room
                        // had played on to by the time the press came (session F108, R1r: the
                        // iPad rested 0.27 s short of its own room's pause, the others moved
                        // there). Everyone else is moved to it as to any pause; the pauser's
                        // frame stays put. A player far from the room (behind, still loading) is
                        // not where the room is: the room keeps its own place, and the player
                        // goes there.
                        let room_at = self.room.position(now);
                        let near = room_at
                            .is_none_or(|r| (position - r).abs() <= kaeri_room::drift::LANDED);
                        self.write(
                            |h| {
                                h.play = false;
                                h.cause = Cause::Pause;
                                if near {
                                    h.pos = position;
                                }
                            },
                            None,
                        );
                        if !near && let Some(at) = room_at {
                            self.drift.cued_seek(at, now);
                            self.cue(SeatCue::Seek { to: at, cue: None });
                        }
                    }
                    Sampled::Pressed(false) => self.play(),
                }
            }
            SeatReport::Ended { finished, .. } => {
                let now = self.now();
                let head = self.room.playhead().map(|h| (h.ep.clone(), h.wseq));
                // Played to its end with the room there too (its own seek to the end, or the end
                // the room plays to): it waits there for Up next, and is ready for the room's
                // wait at the end, which a player that ends at once on a seek to the very end
                // never shows a frame to answer (session F71).
                // Only near a length the player said, where it said it was: a file that ends
                // early, one whose length is never said, or one that never said a place (its last
                // stream failed; the length comes with the first place) never claims the end
                // (t1c on F71's follow-up).
                let room_pos = self.room.position(now);
                let near = |at: Option<f64>| {
                    at.zip(self.seat_len).is_some_and(|(at, len)| at + END_SLACK_S >= len)
                };
                let at_end = finished
                    && head.as_ref().is_some_and(|(ep, _)| self.status.ep.as_ref() == Some(ep))
                    && near(room_pos)
                    && near(self.seat_pos);
                if at_end {
                    let wseq = head.map(|(_, wseq)| wseq);
                    self.set_status(|s| {
                        s.ue = true;
                        s.rdy = wseq;
                    });
                } else {
                    // Its player closed short of the room's end: Player closed, never Watching
                    // (session F71: the iPad read Watching while the room played on at 5:00).
                    self.close_player();
                }
                self.cues = None;
            }
        }
    }

    /// Swap or add a relay when the health reports call for it (see `Room::relay_change`).
    fn relays_check(&mut self, now: i64) {
        let spares = self.env.spares.clone();
        let Some(list) = self.room.relay_change(now, &spares) else { return };
        let seq = self.room.relays_seq() + 1;
        tracing::info!(relays = list.len(), "room: the room's relays change");
        if session_log() {
            tracing::info!(
                target: kaeri_room::SESSION,
                "relays list by=me seq={seq} list={list:?}",
            );
        }
        self.room.set_relays(list.clone(), seq);
        self.target.relays = list.clone();
        self.send(Message::Relays { seq, list: list.clone() });
        let _ = self.link.out.send(Out::Relays(list));
    }

    /// The app's phase. In the background without playing, this device reads Player closed and
    /// says so once (the app's background task waits for [`Event::RoomFlushed`]); playing on in
    /// the background (PiP, AirPlay, audio) its status stays real. Either way heartbeats slow to
    /// 30 s. Back in the foreground: fresh sockets, the room asked again, and the player comes
    /// back in at the room's place without being waited for.
    fn phase(&mut self, phase: kaeri_model::command::AppState) {
        use kaeri_model::command::AppState;
        let now = self.now();
        match phase {
            AppState::Background { playing } => {
                if self.status.bg {
                    return;
                }
                // A pause the app made for going away just before this never reaches the room.
                if self.last_pause_at.is_some_and(|at| now - at <= SYSTEM_PAUSE_MS) {
                    self.last_pause_at = None;
                    self.write(
                        |h| {
                            h.play = true;
                            h.cause = Cause::Play;
                        },
                        None,
                    );
                }
                self.before_bg = Some(self.status.clone());
                self.status.bg = true;
                self.status.hb = 30;
                if !playing {
                    self.status.s = StateCode::PlayerClosed;
                    self.status_at = now;
                }
                self.room.set_status(self.status.clone(), now);
                if self.joined {
                    let body = self.body(Message::Status);
                    let _ = self.link.out.send(Out::Flush(body));
                } else {
                    self.say(Event::RoomFlushed);
                }
            }
            AppState::Foreground | AppState::BackgroundDownloads => {
                if !self.status.bg {
                    return;
                }
                let before = self.before_bg.take().unwrap_or_else(|| self.status.clone());
                self.status =
                    Status { bg: false, hb: 15, rejoin: before.s.player_open(), ..before };
                self.status_at = now;
                self.room.set_status(self.status.clone(), now);
                self.reopen(now);
                if self.joined {
                    self.send(Message::Status);
                    self.ask_again(now);
                }
                // A RoomStarted said while the app couldn't act on it is said again, as soon as
                // the player reports still being on another episode (F77b).
                self.tell_now = true;
                self.pause.forget();
                self.drift.reset();
                self.cue_play();
            }
        }
    }

    /// The player plays another episode than the room's: nothing to keep with (session F77:
    /// back from Doze, Android played on alone 4 minutes, and nothing said so). Logged once,
    /// and a while after the room's episode changed, with the room placed here, the room's
    /// RoomStarted is said again (once for its wait): the app missed it, as one asleep does.
    fn apart(&mut self, now: i64, ep: Ep, wseq: u64) {
        let Some(mine) = self.status.ep.clone() else { return };
        let pair = (Some(mine.clone()), ep.clone());
        if self.apart_logged.as_ref() != Some(&pair) {
            if session_log() {
                tracing::info!(
                    target: kaeri_room::SESSION,
                    "apart player_ep={mine:?} room_ep={ep:?} wseq={wseq} since_ms={}",
                    now - self.ep_since,
                );
            }
            self.apart_logged = Some(pair);
        }
        let due = self.tell_now
            || (now - self.ep_since >= RESTART_AFTER_MS && self.restarted != Some(wseq));
        if self.catch_up.is_none() && self.room.placed() && due {
            self.tell_now = false;
            self.restarted = Some(wseq);
            if session_log() {
                tracing::info!(target: kaeri_room::SESSION, "restart room_ep={ep:?} wseq={wseq}");
            }
            let kind = if self.room.playhead().is_some_and(|h| h.cause == Cause::MoveOn) {
                RoomStartKind::MoveOn
            } else {
                RoomStartKind::Start
            };
            self.say(Event::RoomStarted {
                id: AnilistId::new(ep.0),
                episode: ep.1,
                kind,
                at: None,
            });
        }
    }

    /// Keep the player with the room: the viewer's own seek is the room's, the player is moved
    /// or slowed to stay with it, and Behind is said as it comes and goes.
    /// `seeked` and `pressed`: the viewer's own seek or press in this sample, for the session's
    /// log only. `last`: the player's last word at its file's end (see [`SeatReport::Sample`]).
    fn follow(
        &mut self,
        position: f64,
        paused: bool,
        speed: f64,
        seeked: bool,
        pressed: bool,
        last: bool,
    ) {
        let now = self.now();
        self.ran(now);
        let head = self.room.playhead().map(|h| (h.ep.clone(), h.wseq));
        let open = self.status.s.player_open();
        let on_room =
            open && head.as_ref().is_some_and(|(ep, _)| self.status.ep.as_ref() == Some(ep));
        if !on_room {
            if open && let Some((ep, wseq)) = head {
                self.apart(now, ep, wseq);
            }
            return;
        }
        self.apart_logged = None;
        self.tell_now = false;
        // Back from an outage, what was said meanwhile is held a moment (`catch_up`): the place
        // here is from before it. Drift takes the sample but no room to correct toward, or the
        // player would be moved to the stale place and moved again once the writes apply.
        let room = if self.catch_up.is_some() {
            None
        } else {
            self.room.position(now).map(|p| (p, self.room.playing()))
        };
        let mut acts = self.drift.sample(position, paused, speed, now, room);
        // A jump right after this seat applied someone's write is the player settling on it
        // (Linux's jumped 2.25 s within 0.2 s of a resume, and said it seeked): never the
        // viewer's seek for the room. Drift brings it in like any other.
        // Settling: within 1 s of this seat applying someone's write or writing one itself
        // (its own resume: Linux's player jumped 2.58 s 200 ms after each, while the seek said
        // twice before it still held drift's window open). Only a seek asked for in the app's
        // own controls after that write is the viewer's.
        let soon = |at: Option<i64>| at.is_some_and(|at| now - at <= SETTLING_MS);
        let settling = soon(self.applied_at) || soon(self.wrote_at) || soon(self.played_at);
        let written = self.applied_at.max(self.wrote_at).max(self.played_at);
        let asked = self.asked_at.is_some_and(|at| {
            now - at <= kaeri_room::drift::VIEWER_SEEK_MS && written.is_none_or(|w| at > w)
        });
        // At the file's end the viewer's seek to it is owed to the room, whatever was written
        // just before: nothing after it can be the player settling (t26 on F71: a seek with
        // desktop keys within 1 s of a resume was dropped, and the seat read Player closed).
        let owed = last && seeked;
        if !asked && settling && !owed {
            // A player settling lands near the room (Linux's 2.25 to 2.58 s): a seek further
            // from the room's place than a jump is the viewer's, made in the moment after the
            // write (session F121: a scrub let go as the room's seek reached the player).
            let far = |to: f64| {
                room.is_some_and(|(at, _)| (to - at).abs() > kaeri_room::drift::JUMP_THRESHOLD)
            };
            acts.retain(|act| {
                let settling =
                    matches!(act, kaeri_room::drift::Act::ViewerSeek(to) if !far(*to));
                if settling && session_log() {
                    tracing::info!(target: kaeri_room::SESSION, "dropped ViewerSeek why=settling pos={position:.3}");
                }
                !settling
            });
        }
        if session_log()
            && (!acts.is_empty()
                || seeked
                || pressed
                || now - self.session_logged >= SESSION_LOG_EVERY_MS)
        {
            self.session_logged = now;
            tracing::info!(
                target: kaeri_room::SESSION,
                "sync at={now} pos={position:.3} room={} playing={} paused={paused} speed={speed} seeked={seeked} pressed={pressed} acts={acts:?}",
                room.map_or_else(|| "-".to_owned(), |(p, _)| format!("{p:.3}")),
                self.room.playing(),
            );
        }
        // A player that is going is cued nothing: only the viewer's seek goes to the room.
        if last {
            acts.retain(|act| matches!(act, kaeri_room::drift::Act::ViewerSeek(_)));
        }
        for act in acts {
            match act {
                kaeri_room::drift::Act::ViewerSeek(to) => self.write(
                    |h| {
                        h.pos = to;
                        h.cause = Cause::Seek;
                    },
                    None,
                ),
                kaeri_room::drift::Act::Seek(to) => self.cue(SeatCue::Seek { to, cue: None }),
                kaeri_room::drift::Act::Speed(rate) => self.cue(SeatCue::Speed(rate)),
                kaeri_room::drift::Act::Behind(behind) => {
                    if matches!(self.status.s, StateCode::Watching | StateCode::Behind) {
                        self.set_status(|s| {
                            s.s = if behind { StateCode::Behind } else { StateCode::Watching };
                        });
                    }
                }
            }
        }
    }

    /// A stall past 1.5 s reads Buffering, and in a room of 5 or fewer holds the room for this
    /// player alone, unless this member stalled twice in the last 10 minutes.
    fn stall(&mut self, now: i64) {
        let Some(since) = self.stall_since else { return };
        if now - since < STALL_GRACE_MS || self.status.s == StateCode::Buffering {
            return;
        }
        self.set_status(|s| s.s = StateCode::Buffering);
        self.status_at = since;
        self.stall_writes.retain(|at| now - at < STALL_REPEAT_MS);
        if self.room.playing() && self.room.stall_may_wait(now) && self.stall_writes.len() < 2 {
            self.stall_writes.push(now);
            let pos = self.status.pos;
            self.write(
                |h| {
                    h.cause = Cause::Stall;
                    if let Some(pos) = pos {
                        h.pos = pos;
                    }
                },
                None,
            );
        }
    }

    /// Play: Play for everyone before play, Carry on during a wait, else play.
    fn play(&mut self) {
        let now = self.now();
        let waiting = !self.room.waited(now).is_empty();
        if self.room.playhead().is_some_and(|h| h.play) && waiting {
            self.carry_on();
        } else {
            self.write(
                |h| {
                    h.play = true;
                    h.cause = Cause::Play;
                },
                None,
            );
        }
    }

    /// The room's Up next, from this device: once everyone taking part has reached their own Up
    /// next point, the count starts from the room's place; when it runs out, the room moves on.
    /// Every device may write either; they agree on the tie.
    fn up_next(&mut self, now: i64) {
        let Some(head) = self.room.playhead().cloned() else { return };
        let Some(next) = head.next.clone() else { return };
        match head.up {
            Up::None => {
                let everyone = self.status.ue
                    && self.room.playing()
                    && self.room.up_next_waiting_for(now).is_empty();
                if everyone {
                    let from_pos = self.room.position(now).unwrap_or(head.pos);
                    self.write(
                        |h| {
                            h.cause = Cause::UpNext;
                            h.up = Up::Counting { from_pos };
                        },
                        None,
                    );
                }
            }
            Up::Counting { .. } => {
                if self.room.up_next_ends_at(now).is_some_and(|end| end <= now) {
                    let after = next_of(&next);
                    self.write(
                        |h| {
                            h.cause = Cause::MoveOn;
                            h.pos = 0.0;
                            h.play = true;
                            h.up = Up::None;
                            h.next = after;
                        },
                        Some(next),
                    );
                }
            }
            Up::Cancelled => {}
        }
    }

    /// Carry on without whoever the room waits for. This device never carries on past itself:
    /// when it is among them, that part is Don't wait for me.
    fn carry_on(&mut self) {
        let now = self.now();
        let waited: Vec<Mid> = self.room.waited(now).into_iter().map(|w| w.mid).collect();
        if waited.contains(&self.me) {
            self.set_status(|s| s.dw = true);
        }
        let others: Vec<Mid> = waited.into_iter().filter(|m| *m != self.me).collect();
        if others.is_empty() {
            return;
        }
        self.write(
            |h| {
                h.play = true;
                h.cause = Cause::CarryOn;
                h.carry.extend(others);
            },
            None,
        );
    }

    /// A command; `true` when the task is over.
    async fn on_command(&mut self, command: RoomCommand) -> bool {
        // A held pose stands against the player opening and closing, never against what you
        // choose yourself (testing builds only).
        #[cfg(feature = "testing")]
        // An app closes its picker or opens its player by itself as it plays; Choosing a source,
        // Play, Carry on and the like are what you choose.
        if matches!(
            command,
            RoomCommand::Play { .. }
                | RoomCommand::ChangeEpisode { .. }
                | RoomCommand::CarryOn
                | RoomCommand::DontWait
                | RoomCommand::SkipOpening { .. }
                | RoomCommand::CancelUpNext
                | RoomCommand::PlayNextNow
                | RoomCommand::ChoosingSource { open: true }
                | RoomCommand::Leave
        ) {
            self.held = false;
            self.held_behind = None;
            self.env.held.store(false, std::sync::atomic::Ordering::Relaxed);
        }
        match command {
            RoomCommand::Leave => {
                self.leave_room();
                self.say(Event::RoomLeft { why: RoomLeftWhy::Left });
                return true;
            }
            RoomCommand::Play { play: true } => self.play(),
            RoomCommand::Play { play: false } => self.write(
                |h| {
                    h.play = false;
                    h.cause = Cause::Pause;
                },
                None,
            ),
            RoomCommand::CarryOn => self.carry_on(),
            RoomCommand::DontWait => self.set_status(|s| s.dw = true),
            RoomCommand::SkipOpening { to } => self.write(
                |h| {
                    h.pos = to;
                    h.cause = Cause::SkipOpening;
                },
                None,
            ),
            RoomCommand::CancelUpNext => self.write(
                |h| {
                    h.cause = Cause::UpNextCancel;
                    h.up = Up::Cancelled;
                },
                None,
            ),
            RoomCommand::PlayNextNow => {
                if let Some(next) = self.room.playhead().and_then(|h| h.next.clone()) {
                    let after = next_of(&next);
                    self.write(
                        |h| {
                            h.cause = Cause::MoveOn;
                            h.pos = 0.0;
                            h.play = true;
                            h.up = Up::None;
                            h.next = after;
                        },
                        Some(next),
                    );
                }
            }
            RoomCommand::ChangeEpisode { id, episode }
                if self
                    .room
                    .playhead()
                    .is_some_and(|h| h.ep == Ep(id.get(), episode.clone())) =>
            {
                return Box::pin(self.on_command(RoomCommand::OpenPlayer)).await;
            }
            RoomCommand::ChangeEpisode { id, episode } => {
                let ep = Ep(id.get(), episode);
                let next = next_of(&ep);
                self.write(
                    |h| {
                        h.cause = Cause::Episode;
                        h.pos = 0.0;
                        h.next = next;
                        h.up = Up::None;
                    },
                    Some(ep),
                );
            }
            RoomCommand::ChoosingSource { open: true } => {
                self.no_source |= self.status.s == StateCode::NoSource;
                self.set_status(|s| s.s = StateCode::Choosing)
            }
            RoomCommand::ChoosingSource { open: false } => {
                let no_source = self.no_source;
                self.set_status(|s| {
                    if s.s == StateCode::Choosing {
                        s.s = if no_source {
                            StateCode::NoSource
                        } else {
                            StateCode::PlayerClosed
                        };
                    }
                });
            }
            RoomCommand::ClosePlayer => {
                self.close_player();
                self.cues = None;
            }
            RoomCommand::OpenPlayer => {
                if let Some(head) = self.room.playhead().cloned() {
                    self.set_status(|s| {
                        s.s = StateCode::Loading;
                        s.ep = Some(head.ep.clone());
                        s.rejoin = true;
                    });
                    let at = self.room.position(self.now());
                    self.opened_at = at;
                    self.say(Event::RoomStarted {
                        id: AnilistId::new(head.ep.0),
                        episode: head.ep.1.clone(),
                        kind: RoomStartKind::Rejoin,
                        at,
                    });
                }
            }
            RoomCommand::NewInvite => {
                let secret = random_secret();
                let now = self.now();
                let plain = base64url(&secret);
                // The new secret, sealed to every member present now (their proved sessions).
                let to: Vec<(String, String)> = self
                    .room
                    .present(now)
                    .into_iter()
                    .filter(|m| m.mid != self.me && !m.session.is_empty())
                    .filter_map(|m| {
                        Some((
                            pk8(&m.session),
                            self.link.session.seal_to(&m.session, plain.as_bytes())?,
                        ))
                    })
                    .collect();
                let seq = self.room.epoch().0 + 1;
                let body = self.body(Message::Rekey { seq, to });
                self.room.take_epoch(seq, body.t, &self.session.clone());
                let _ = self.link.out.send(Out::Body(body));
                let _ = self.link.out.send(Out::Rekey(secret));
                self.reprove(secret);
                self.message(RoomMessageKind::NewInvite { by: kaeri_i18n::t::room_you() });
            }
            RoomCommand::MoveRoom { take } => return self.move_room(&take).await,
            RoomCommand::AnswerMove { offer, go } => {
                let Some(offer_held) = self.offers.remove(&offer) else { return false };
                self.say(Event::RoomMoveOfferGone { id: offer });
                if go {
                    let Some(secret) = unbase64url(&offer_held.payload.secret)
                        .and_then(|s| <[u8; 16]>::try_from(s.as_slice()).ok())
                    else {
                        return false;
                    };
                    let target = Target {
                        secret,
                        relays: offer_held.payload.relays.clone(),
                        by: Some(offer_held.payload.by.clone()),
                        title: self.target.title.clone(),
                        kept: None,
                    };
                    return self
                        .switch(target, Start::Join { anyway: true, invite: true })
                        .await;
                }
            }
            RoomCommand::EditRelays { relays } => {
                let list: Vec<String> =
                    relays.into_iter().filter(|r| kaeri_model::room::valid_relay(r)).collect();
                if list.is_empty() {
                    // Nothing a room can use: sent, it would cut everyone off. The room keeps
                    // its relays, and the app is told the room as it stands.
                    tracing::info!("room: Edit relays with no usable relay changes nothing");
                    let view = self.view();
                    self.say(Event::RoomState(view));
                    return false;
                }
                let seq = self.room.relays_seq() + 1;
                self.room.set_relays(list.clone(), seq);
                self.target.relays = list.clone();
                self.send(Message::Relays { seq, list: list.clone() });
                let _ = self.link.out.send(Out::Relays(list));
            }
            RoomCommand::Say { text } => {
                let now = self.now();
                match self.chat.say(&text, now) {
                    Ok(Some((id, text))) => {
                        self.send(Message::Chat { id, text });
                        self.say(Event::RoomChat(self.chat.conversation()));
                    }
                    Ok(None) => {}
                    Err(refusal) => self.say(Event::RoomChatRefused(refusal)),
                }
                self.say_chat_state();
            }
            RoomCommand::React { reaction } => {
                let now = self.now();
                let at = self.status.pos.filter(|_| self.status.s.player_open());
                match self.chat.react(reaction, at, now) {
                    Ok((id, at)) => {
                        self.send(Message::React { id, reaction: to_wire(reaction), at });
                        self.say(Event::RoomReaction(kaeri_model::room::RoomReaction {
                            from: self.name.clone(),
                            you: true,
                            reaction,
                            at,
                        }));
                    }
                    Err(refusal) => self.say(Event::RoomChatRefused(refusal)),
                }
                self.say_chat_state();
            }
            RoomCommand::Mute { id, muted } => {
                self.muted.insert(id.clone(), muted);
                self.chat.mute(&id, muted);
                self.say(Event::RoomChat(self.chat.conversation()));
                self.say_chat_state();
            }
            // Settings' spares changed: the engine sends the list in use.
            RoomCommand::SetSpareRelays { relays } => self.env.spares = relays,
            RoomCommand::HideChat { hidden } => {
                self.env.hidden = hidden;
                self.chat.set_hidden(hidden);
                if hidden {
                    self.cue(SeatCue::ChatCleared);
                }
                self.say_chat_state();
            }
            // Answered by the engine itself.
            RoomCommand::Lobby { .. }
            | RoomCommand::Rejoin { .. }
            | RoomCommand::LoadRelays
            | RoomCommand::SetRelays { .. }
            | RoomCommand::LoadRecent
            | RoomCommand::ForgetRoom { .. }
            | RoomCommand::LookIn { .. }
            | RoomCommand::PeekInvite { .. }
            // Taken by the engine, which tells the room as `Control::Rename`.
            | RoomCommand::Rename { .. }
            | RoomCommand::LoadName => {}
        }
        false
    }

    /// Move to a new room with `take`: offers sealed to each, then this device goes first.
    async fn move_room(&mut self, take: &[String]) -> bool {
        let Some(head) = self.room.playhead().cloned() else { return false };
        let now = self.now();
        let secret = random_secret();
        let pos = self.room.position(now).unwrap_or(head.pos);
        let playing = self.room.playing();
        let payload = MovePayload {
            secret: base64url(&secret),
            relays: self.target.relays.clone(),
            by: self.name.clone(),
            ep: head.ep.clone(),
            now_pos: pos,
            playing,
        };
        let plain = serde_json::to_vec(&payload).unwrap_or_default();
        // Sealed to each ticked member's proved session key: nobody else can open it.
        let to: Vec<MoveTo> = take
            .iter()
            .filter_map(|mid| self.room.member(mid))
            .filter(|m| !m.session.is_empty() && m.mid != self.me)
            .filter_map(|m| {
                Some(MoveTo {
                    mid: m.mid.clone(),
                    pk8: pk8(&m.session),
                    sealed: self.link.session.seal_to(&m.session, &plain)?,
                })
            })
            .collect();
        if to.is_empty() {
            return false;
        }
        self.send(Message::Move { id: random_hex(8), to });
        let target = Target {
            secret,
            relays: self.target.relays.clone(),
            by: Some(self.name.clone()),
            title: self.target.title.clone(),
            kept: None,
        };
        self.switch(target, Start::Moved { ep: head.ep, pos, playing, at: now }).await
    }

    /// Leave this room with an ordinary Leave and join `target`, keeping the player.
    async fn switch(&mut self, target: Target, start: Start) -> bool {
        self.leave_room();
        let spares = self.env.spares.clone();
        let link = match link::open(target.secret, target.relays.clone(), spares).await {
            Ok(link) => link,
            Err(_) => {
                self.say(Event::RoomLeft { why: RoomLeftWhy::Unreachable });
                return true;
            }
        };
        self.say(Event::RoomLeft { why: RoomLeftWhy::Moved });
        let now = self.now();
        self.identity = Identity::new();
        self.me = self.identity.mid();
        self.session = link.session.pubkey();
        self.ctr = 0;
        self.link = link;
        self.target = target;
        self.room = Room::new(&self.me, &self.name, &self.session, now);
        self.room.set_my_kind(self.env.kind.unwrap_or_default());
        self.room.set_relays(self.target.relays.clone(), 0);
        self.room.set_status(self.status.clone(), now);
        self.chat = Chat::new(self.env.hidden);
        self.muted.clear();
        self.moved = None;
        self.told_view = None;
        self.told_members.clear();
        self.joined = false;
        self.offers.clear();
        self.begin(start).await
    }

    /// Find the room: ask, and wait for the answer or be the room. `true` when it's over.
    async fn begin(&mut self, start: Start) -> bool {
        self.replaced = false;
        self.unanswered_since = None;
        self.came_t = None;
        self.replays.clear();
        self.catch_up = None;
        self.synced = !matches!(start, Start::Join { .. });
        let nonce = random_hex(8);
        if !matches!(start, Start::Join { .. }) {
            return self.first(start);
        }
        let invite = matches!(start, Start::Join { invite: true, .. });
        let since = self.now();
        self.unanswered_since = Some(since);
        self.came_t = Some(self.link.corrected(since));
        self.room.joining();
        self.place_asked = since;
        self.send(Message::SyncReq { nonce: nonce.clone(), peek: false });
        let deadline = tokio::time::sleep(SYNC_WAIT);
        tokio::pin!(deadline);
        // A join by a link no one has answered yet asks again and waits, unseated, until the
        // room answers, the invite turns out replaced, or [`NO_ANSWER_AFTER_JOIN_MS`] pass: it
        // is never seated in an empty room.
        let mut waited = false;
        let mut check = tokio::time::interval(Duration::from_secs(1));
        let mut asked = since;
        // Each ask again is a request of its own: an answer is timed against the send it answers
        // (F92 review: with one nonce for all, an answer to a later send was judged by the first,
        // and one a relay held from the first by the last).
        let mut nonces = vec![nonce];
        loop {
            tokio::select! {
                () = &mut deadline, if !waited => {
                    waited = true;
                    if !invite {
                        break;
                    }
                }
                _ = check.tick(), if waited => {
                    let now = self.now();
                    if now - since >= NO_ANSWER_AFTER_JOIN_MS {
                        self.leave_unanswered(Msg::RoomLookNoAnswer);
                        return true;
                    }
                    if now - asked >= SYNC_ASK_AGAIN_MS {
                        asked = now;
                        self.place_asked = now;
                        let nonce = random_hex(8);
                        nonces.push(nonce.clone());
                        self.send(Message::SyncReq { nonce, peek: false });
                    }
                }
                heard = self.link.heard.recv() => match heard {
                    Some(Heard::Body(body)) if matches!(&body.m, Message::SyncAns { nonce: n, .. } if nonces.contains(n)) => {
                        self.answered();
                        self.synced = true;
                        let now = self.now();
                        self.room.receive(*body, now);
                        break;
                    }
                    Some(heard) => {
                        self.on_heard(heard);
                        if self.replaced || self.unanswered_since.is_none() {
                            break;
                        }
                    }
                    None => {
                        self.say(Event::RoomLeft { why: RoomLeftWhy::Unreachable });
                        return true;
                    }
                },
            }
        }
        if self.replaced
            && let Some(reason) = self.join_failed()
        {
            self.leave_unanswered(reason);
            return true;
        }
        // A recent room no one else is in: this device is the room, with what was replayed as
        // its own history.
        let alone = self.unanswered_since.is_some();
        if alone {
            self.answered();
            self.place_self();
        }
        let Start::Join { anyway, .. } = start else { unreachable!() };
        if !anyway && self.room.count() > kaeri_model::room::ROOM_CAP as usize {
            self.say(Event::RoomLeft { why: RoomLeftWhy::Full });
            return true;
        }
        let free = self.room.free_name(&self.name);
        if free != self.name {
            self.name = free.clone();
            self.room.rename_me(&free);
            self.message(RoomMessageKind::Renamed { name: free });
        }
        // Hello after this device's status is set for the room: a rejoin with the player
        // already up says ready in its Hello, not only in a Status that may never arrive (a
        // Status lost after the Hello left the others waiting for this device "loading").
        if let Some(head) = self.room.playhead().cloned() {
            self.look_up(head.ep.clone());
            if let Some(next) = &head.next {
                self.look_up(next.clone());
            }
            let on_it =
                self.status.ep.as_ref() == Some(&head.ep) && self.status.s.player_open();
            if !on_it {
                let kind = if self.room.before_play() {
                    RoomStartKind::Start
                } else {
                    RoomStartKind::Rejoin
                };
                self.set_status(|s| {
                    s.s = StateCode::Loading;
                    s.ep = Some(head.ep.clone());
                    s.rejoin = kind == RoomStartKind::Rejoin;
                });
                let at = (kind == RoomStartKind::Rejoin)
                    .then(|| self.room.position(self.now()))
                    .flatten();
                self.opened_at = at;
                self.say(Event::RoomStarted {
                    id: AnilistId::new(head.ep.0),
                    episode: head.ep.1.clone(),
                    kind,
                    at,
                });
            } else {
                let wseq = head.wseq;
                self.set_status(|s| s.rdy = Some(wseq));
            }
        }
        self.hello();
        // Alone, and nothing replayed held a playhead: the room had none, and sat with no
        // episode and a player that never opened (Johan's review build, f790e5604). It starts
        // again from the episode this device kept for it, as a new room's starter does.
        if alone
            && self.room.playhead().is_none()
            && let Some(ep) = self.target.kept.clone()
        {
            let next = next_of(&ep);
            self.picking_up = true;
            self.write(
                |h| {
                    h.cause = Cause::Episode;
                    h.play = false;
                    h.next = next;
                },
                Some(ep),
            );
            self.picking_up = false;
        }
        false
    }

    /// A new invite's key: this device proves itself for the new room id and says Hello again,
    /// so the others answer a newcomer by the new link with proofs it can check.
    fn reprove(&mut self, secret: [u8; 16]) {
        // The kept row goes by the room's id, which the key gives: the old row is no longer
        // this room's, and the new one is stamped once kept.
        let old = RoomKeys::new(self.target.secret).room_id_hex();
        if let Err(e) = self.env.store.left_room(&old) {
            tracing::warn!(error = %e, "room: couldn't keep the old key's room as left");
        }
        self.target.secret = secret;
        self.link.room_id = RoomKeys::new(secret).room_id();
        if self.joined {
            self.hello();
            self.rehello_at = Some(self.now() + REHELLO_MS);
        }
    }

    /// Answer the sync requests whose turn has come here.
    fn answer_due(&mut self) {
        let now = self.now();
        for nonce in self.room.answers_due(now) {
            // Which ask each answer is for, in the order they go (session F98): by member id.
            if session_log() {
                let asker =
                    self.asked_by.iter().find(|(_, (_, n))| *n == nonce).map(|(m, _)| m);
                tracing::info!(
                    target: kaeri_room::SESSION,
                    "answer to={} jn={} nonce={}",
                    asker.map_or("-", |m| m.get(..8).unwrap_or(m)),
                    asker.and_then(|m| self.room.member(m)).is_some_and(|m| m.status.jn),
                    nonce.get(..8).unwrap_or(&nonce),
                );
            }
            let answer = self.room.sync_answer(&nonce, now);
            self.send(answer);
        }
    }

    /// This device goes by `name` from now on (its kind when not `chosen`): in its own seat and
    /// list at once, and to the others with a Hello as soon as the send limit lets it.
    fn rename(&mut self, name: &str, chosen: bool) {
        self.env.name_chosen = chosen;
        let free = self.room.free_name(name);
        if free == self.name {
            return;
        }
        self.name.clone_from(&free);
        self.room.rename_me(&free);
        self.message(RoomMessageKind::YouRenamed { name: free });
        if self.joined {
            self.hello_due = true;
            self.send_due_hello();
        }
    }

    /// The Hello a rename owes, when the send limit lets it go: with the name as it is then.
    fn send_due_hello(&mut self) {
        if !self.hello_due || self.renames.take_message(self.now() as f64 / 1000.0).is_err() {
            return;
        }
        self.hello_due = false;
        let name = self.name.clone();
        let idpk = self.identity.pubkey();
        let idsig = self.identity.prove(&self.session, &self.link.room_id);
        let caps = self.caps();
        self.send(Message::Hello { name, app: APP.into(), caps, idpk, idsig });
    }

    /// What this device's Hello says of it besides its name: its kind (0.6.1 E17).
    fn caps(&self) -> Vec<String> {
        self.env
            .kind
            .map(|k| format!("{}{k}", kaeri_room::wire::CAP_KIND))
            .into_iter()
            .collect()
    }

    fn hello(&mut self) {
        self.joined = true;
        if !matches!(self.connection, RoomConnection::Reconnecting { .. }) {
            self.connection = RoomConnection::Connected;
        }
        let name = self.name.clone();
        let idpk = self.identity.pubkey();
        let idsig = self.identity.prove(&self.session, &self.link.room_id);
        self.room.set_my_proof(&idpk, &idsig);
        let caps = self.caps();
        self.send(Message::Hello { name, app: APP.into(), caps, idpk, idsig });
    }

    /// This device is the room's first member.
    fn first(&mut self, start: Start) -> bool {
        self.hello();
        match start {
            Start::New(pick) => {
                let ep = ep_of(&pick);
                let next = next_of(&ep);
                let on_it = self.status.ep.as_ref() == Some(&ep) && self.status.s.player_open();
                if on_it {
                    // Started from the player: it keeps playing, the player becomes the room. Its
                    // place now, not its last sample's: the room starts now, and a sample taken
                    // a while ago left the player that far ahead of its own room for good
                    // (session F108: the iPad +0.2 s from its start).
                    let pos = self.player_place().unwrap_or(0.0);
                    let playing = self.player_paused != Some(true);
                    self.write(
                        |h| {
                            h.cause = Cause::Play;
                            h.play = playing;
                            h.pos = pos;
                            h.next = next;
                            h.wseq = 0;
                        },
                        Some(ep.clone()),
                    );
                    self.look_up(ep);
                } else {
                    self.write(
                        |h| {
                            h.cause = Cause::Episode;
                            h.play = false;
                            h.next = next;
                        },
                        Some(ep),
                    );
                }
            }
            Start::Moved { ep, pos, playing, at } => {
                let next = next_of(&ep);
                // The old room played on while the new one's relays opened (session F108): its
                // place now, as the others' players, moved too, are there.
                let pos =
                    if playing { pos + (self.now() - at).max(0) as f64 / 1000.0 } else { pos };
                self.write(
                    |h| {
                        h.cause = Cause::Play;
                        h.play = playing;
                        h.pos = pos;
                        h.next = next;
                        h.wseq = 0;
                    },
                    Some(ep),
                );
            }
            Start::Join { .. } => {}
        }
        false
    }
}

/// The fresh asks held back while unsure, in the turns' order (session F98): members before
/// joiners, then by member id, as [`Task::all_unsure`] orders the turns. Answered in a hash
/// map's order, a later joiner's answer could go before the next in turn's and leave it to take
/// a place of its own.
fn held_in_turn(
    asked_by: &HashMap<Mid, (i64, String)>,
    now: i64,
    joiner: impl Fn(&Mid) -> bool,
) -> Vec<String> {
    let mut held: Vec<(bool, &Mid, &String)> = asked_by
        .iter()
        .filter(|(_, (at, _))| now - at <= ASKED_FRESH_MS)
        .map(|(mid, (_, nonce))| (joiner(mid), mid, nonce))
        .collect();
    held.sort_unstable_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    held.into_iter().map(|(_, _, nonce)| nonce.clone()).collect()
}

use kaeri_room::wire::Playhead;

fn from_wire(reaction: wire::Reaction) -> Reaction {
    match reaction {
        wire::Reaction::Laugh => Reaction::Laugh,
        wire::Reaction::Gasp => Reaction::Gasp,
        wire::Reaction::Clap => Reaction::Clap,
        wire::Reaction::Cry => Reaction::Cry,
    }
}

fn to_wire(reaction: Reaction) -> wire::Reaction {
    match reaction {
        Reaction::Laugh => wire::Reaction::Laugh,
        Reaction::Gasp => wire::Reaction::Gasp,
        Reaction::Clap => wire::Reaction::Clap,
        Reaction::Cry => wire::Reaction::Cry,
    }
}

/// "Mika and Ren", "Mika, Ren and Sol", in the app's language.
fn and(names: &[String]) -> String {
    use kaeri_i18n::t;
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => {
            let mut head = rest[0].clone();
            for name in &rest[1..] {
                head = t::room_names_comma(&head, name);
            }
            t::room_names_and(&head, last)
        }
    }
}

/// The room's line in words, in the app's language.
pub(crate) fn words(kind: &RoomMessageKind) -> String {
    use RoomMessageKind as K;
    use kaeri_i18n::t;
    let you = t::room_you();
    match kind {
        K::Started { by, episode } if *by == you => t::room_chat_you_started(episode),
        K::Started { by, episode } => t::room_chat_started(by, episode),
        K::PickedUp { by, episode } if *by == you => t::room_chat_you_picked_up(episode),
        K::PickedUp { by, episode } => t::room_chat_picked_up(by, episode),
        K::Joined { name } => t::room_chat_joined(name),
        K::Left { name } => t::room_chat_left(name),
        K::Paused { by, at } if *by == you => t::room_chat_you_paused(&clock(*at)),
        K::Paused { by, at } => t::room_chat_paused(by, &clock(*at)),
        K::Resumed { by } => t::room_chat_resumed(by),
        K::Seeked { by, from, to } => t::room_chat_jumped(by, &clock(*from), &clock(*to)),
        K::Corrected => t::room_chat_corrected(),
        K::EpisodeChanged { by, episode } => t::room_chat_episode_changed(by, episode),
        K::JoinedAt { name } => t::room_chat_caught_up(name),
        K::AlreadyPaused { by } => t::room_chat_already_paused(by),
        K::WaitingFor { names, reason } => {
            if names.len() == 1 && names[0] == t::room_you_in_list() {
                return t::room_chat_paused_for_you();
            }
            let names = and(names);
            match reason {
                WaitReason::Loading => t::room_chat_paused_for_loading(&names),
                WaitReason::Seeking => t::room_chat_paused_for_seeking(&names),
                WaitReason::Buffering => t::room_chat_paused_for_buffering(&names),
                WaitReason::Reconnecting => t::room_chat_paused_for_reconnecting(&names),
            }
        }
        K::CarriedOn { by, past } => t::room_chat_carried_on(by, &and(past)),
        K::SkippedOpening { by } => t::room_chat_skipped_opening(by),
        K::NewInvite { by } => t::room_chat_new_invite(by),
        K::UpNext { episode } => t::room_chat_up_next(episode),
        K::UpNextCancelled { by } => t::room_chat_up_next_cancelled(by),
        K::MovedRoom { by } => t::room_chat_moved(by),
        K::WentAlong { name } => t::room_chat_went(name),
        K::Renamed { name } => t::room_chat_renamed(name),
        K::NameChanged { old, name } => t::room_chat_name_changed(old, name),
        K::YouRenamed { name } => t::room_chat_you_name_changed(name),
    }
}

#[allow(clippy::too_many_arguments)]
async fn run(
    target: Target,
    start: Start,
    seat_due: Option<Ep>,
    name: String,
    env: Env,
    mut controls: mpsc::UnboundedReceiver<Control>,
    mut seats: mpsc::UnboundedReceiver<SeatMessage>,
    episodes: Episodes,
) {
    let link = match link::open(target.secret, target.relays.clone(), env.spares.clone()).await
    {
        Ok(link) => link,
        Err(_) => {
            let _ = env.tx.send(Event::RoomLeft { why: RoomLeftWhy::Unreachable });
            return;
        }
    };
    let now = now_ms();
    // The same identity key as the last time in this room: a rejoin is the same person.
    let room_id = RoomKeys::new(target.secret).room_id_hex();
    let identity = env
        .store
        .recent_room(&room_id)
        .ok()
        .flatten()
        .and_then(|r| Identity::from_secret_hex(&r.identity))
        .unwrap_or_default();
    let me = identity.mid();
    let session = link.session.pubkey();
    let hidden = env.hidden;
    let kept = KeptForUpNext::new(env.party.clone(), env.slot.clone());
    let mut task = Task {
        env,
        name: name.clone(),
        hello_due: false,
        renames: kaeri_room::SendLimits::default(),
        identity,
        room: Room::new(&me, &name, &session, now),
        me,
        session,
        ctr: 0,
        target,
        link,
        chat: Chat::new(hidden),
        muted: HashMap::new(),
        cues: None,
        held_cues: std::cell::RefCell::new(None),
        late_heard: false,
        catch_up: None,
        applied_at: None,
        played_at: None,
        asked_at: None,
        wrote_at: None,
        ep_since: now,
        restarted: None,
        apart_logged: None,
        tell_now: false,
        down_since: None,
        status: Status::default(),
        status_at: now,
        infos: HashMap::new(),
        pending_infos: Vec::new(),
        relays: Vec::new(),
        relays_heard: Vec::new(),
        refreshed_at: None,
        refresh_down: false,
        connection: RoomConnection::Joining,
        last_sent: now,
        pause: PlayerPause::default(),
        drift: kaeri_room::drift::Drift::default(),
        session_logged: 0,
        stall_since: None,
        no_source: false,
        player_paused: None,
        seat_pos: None,
        seat_len: None,
        sampled_at: None,
        sampled_speed: 1.0,
        pressed_at: None,
        #[cfg(feature = "testing")]
        held: false,
        #[cfg(feature = "testing")]
        held_behind: None,
        opened_at: None,
        seek_from: None,
        stall_writes: Vec::new(),
        last_pause_at: None,
        before_bg: None,
        said_wait: 0,
        told_view: None,
        told_members: Vec::new(),
        offers: HashMap::new(),
        moved: None,
        joined: false,
        rehello_at: None,
        unanswered_since: None,
        picking_up: false,
        came_t: None,
        replaced: false,
        synced: false,
        ran_at: None,
        place_asked: 0,
        ever_up: false,
        heard_others: HashMap::new(),
        turn_asked: false,
        all_unsure_since: None,
        asked_by: HashMap::new(),
        seek_cued: std::cell::Cell::new(None),
        alive_stamped: 0,
        replays: Vec::new(),
        episodes,
        kept,
        remembered: None,
    };
    task.room.set_my_kind(task.env.kind.unwrap_or_default());
    task.room.set_relays(task.target.relays.clone(), 0);
    // A playback going takes its seat first: starting from the player keeps it. The player of
    // the episode a new room starts from is waited for (a slow device's player can be busy a
    // moment), up to SEAT_WAIT_MS: had the room written first, it would start before play and
    // pause that player.
    let settle = tokio::time::sleep(Duration::from_millis(300));
    let cap = tokio::time::sleep(Duration::from_millis(SEAT_WAIT_MS));
    tokio::pin!(settle, cap);
    loop {
        let seated = seat_due.as_ref().is_none_or(|ep| {
            task.status.ep.as_ref() == Some(ep) && task.status.s.player_open()
        });
        tokio::select! {
            () = &mut settle, if seated => break,
            () = &mut cap => break,
            Some(message) = seats.recv() => task.on_seat(message),
        }
    }
    if task.begin(start).await {
        return;
    }
    task.refresh();
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // While late writes may still be coming: until when their cues are held.
    let mut late_until: Option<tokio::time::Instant> = None;
    task.late_heard = false;
    loop {
        // A start count's zero: the release then, not at the next tick (session F76).
        let release_at = task.room.starts_at().map(|at| {
            let wait = u64::try_from(at - task.now()).unwrap_or(0);
            tokio::time::Instant::now() + Duration::from_millis(wait)
        });
        tokio::select! {
            () = async { if let Some(at) = release_at { tokio::time::sleep_until(at).await } }, if release_at.is_some() => {
                task.take_infos();
                task.tick();
            }
            () = async { if let Some(at) = late_until { tokio::time::sleep_until(at).await } }, if late_until.is_some() => {
                late_until = None;
                task.release_cues();
                task.refresh();
            }
            heard = task.link.heard.recv() => match heard {
                Some(heard) => {
                    // Everything already heard goes in at once (a phone back from a freeze hears
                    // a minute's writes together): the player is told only where it ends.
                    task.hold_cues();
                    let mut burst = vec![heard];
                    while let Ok(more) = task.link.heard.try_recv() {
                        burst.push(more);
                    }
                    for heard in in_written_order(burst) {
                        task.on_heard(heard);
                    }
                    if std::mem::take(&mut task.late_heard) && late_until.is_none() {
                        let wait = Duration::from_millis(LATE_COALESCE_MS);
                        late_until = Some(tokio::time::Instant::now() + wait);
                    }
                    if late_until.is_none() {
                        task.release_cues();
                    }
                    task.refresh();
                }
                None => {
                    task.connection = RoomConnection::Reconnecting { relays_up: 0 };
                    let now = task.now();
                    task.down_since.get_or_insert(now);
                    task.refresh();
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            },
            message = seats.recv() => match message {
                Some(message) => {
                    task.on_seat(message);
                    task.refresh();
                }
                // The hub was opened for another room (which said Leave first), or the engine is
                // gone without a quit: as after a crash, the mark stays for the next launch's
                // farewell, and nothing is said (F62).
                None => return,
            },
            command = controls.recv() => match command {
                Some(Control::Command(command)) => {
                    if task.on_command(command).await {
                        return;
                    }
                    task.refresh();
                }
                Some(Control::Phase(phase)) => {
                    task.phase(phase);
                    task.refresh();
                }
                Some(Control::Quit(done)) => {
                    task.quit().await;
                    let _ = done.send(());
                    return;
                }
                Some(Control::Network { offline }) => {
                    if offline {
                        // Gone: no grace, the sockets closing are the outage.
                        task.refreshed_at = None;
                        let _ = task.link.out.send(Out::Refresh);
                    } else {
                        let now = task.now();
                        task.reopen(now);
                    }
                }
                Some(Control::Rename { name, chosen }) => {
                    task.rename(&name, chosen);
                    task.refresh();
                }
                Some(Control::UpNextPoint(ep)) => {
                    if task.room.playhead().and_then(|h| h.next.as_ref()) == Some(&ep) {
                        task.set_status(|s| s.ue = true);
                    }
                    task.refresh();
                }
                Some(Control::NoSource) => {
                    task.no_source = true;
                    task.set_status(|s| {
                        if s.s != StateCode::Choosing {
                            s.s = StateCode::NoSource;
                            s.rdy = None;
                        }
                    });
                    task.refresh();
                }
                // The engine is gone without a quit (the system ended the app, its runtime going
                // under this task): as after a crash, the mark stays and nothing is said. A quit
                // says Leave itself, before the runtime goes (F62).
                None => return,
            },
            _ = tick.tick() => {
                if let Some(reason) = task.join_failed() {
                    task.leave_unanswered(reason);
                    return;
                }
                task.take_infos();
                task.tick();
            }
        }
    }
}

impl Task {
    fn on_seat(&mut self, message: SeatMessage) {
        match message {
            SeatMessage::Seated(cues) => {
                self.cues = Some(cues);
                self.seat_pos = None;
                self.seat_len = None;
                self.pause.forget();
            }
            SeatMessage::Report(report) => self.on_report(report),
        }
    }

    fn take_infos(&mut self) {
        let mut changed = false;
        self.pending_infos.retain_mut(|rx| match rx.try_recv() {
            Ok(info) => {
                let ep = Ep(info.id.get(), info.episode.clone());
                self.infos.insert(ep, info);
                changed = true;
                false
            }
            Err(tokio::sync::oneshot::error::TryRecvError::Empty) => true,
            Err(_) => false,
        });
        if changed {
            self.refresh();
        }
    }
}

/// How long a pause or play cue is waited for in the player's samples. A sample taken before the
/// player took the cue still shows the old state; within this it is stale, not a press.
const EXPECT_PAUSE_MS: i64 = 2_000;

/// What the player was told, paused or not, and the cue its samples haven't caught up with yet.
/// Without the wait, a sample from before a cue reads as the viewer pressing the other way, the
/// room follows it, and room and player pause and resume each other for ever.
#[derive(Debug, Default)]
struct PlayerPause {
    told: Option<bool>,
    /// The state told, until when its samples are waited for.
    expect: Option<(bool, i64)>,
    /// When the player last showed the told state: reports it made before that can still
    /// arrive just after.
    confirmed_at: Option<i64>,
}

/// A sample's press is the viewer's only this soon after the player said its pause changed by
/// itself, ms.
const PRESSED_FOR_MS: i64 = 3_000;

/// After the player shows the told state, a contrary sample this soon is an older report
/// arriving late, not a press.
const SETTLE_MS: i64 = 1_000;

/// The pause and seek cued within a burst, held for its end.
#[derive(Default)]
struct HeldCues {
    pause: Option<bool>,
    seek: Option<SeatCue>,
}

impl PlayerPause {
    /// The room wants `paused`: `true` when the player must be told.
    fn tell(&mut self, paused: bool, now: i64) -> bool {
        if self.told == Some(paused) {
            return false;
        }
        self.told = Some(paused);
        self.expect = Some((paused, now + EXPECT_PAUSE_MS));
        true
    }

    #[cfg(test)]
    fn told(&self) -> Option<bool> {
        self.told
    }

    /// A new player, or a new file: nothing told yet.
    fn forget(&mut self) {
        *self = Self::default();
    }

    /// A sample with the player's word: `pressed` when its pause changed with no cue asking,
    /// which is the viewer's press however soon after the room's last cue it came. A player
    /// sends no more samples while it stays paused, so the windows below would hold this one
    /// back for good, and the next sample, seconds later, undo it (session F82: a pause 0.3 s
    /// after the room's start, played over 7 s later).
    fn report(&mut self, paused: bool, pressed: bool, now: i64) -> Sampled {
        if pressed && self.told.is_some_and(|told| told != paused) {
            self.told = Some(paused);
            self.expect = None;
            self.confirmed_at = Some(now);
            return Sampled::Pressed(paused);
        }
        self.sample(paused, now)
    }

    /// A sample from the player: the viewer's own press, the told state to send again, or
    /// nothing to do.
    fn sample(&mut self, paused: bool, now: i64) -> Sampled {
        let Some(told) = self.told else { return Sampled::Same };
        if let Some((want, until)) = self.expect {
            if paused == want {
                self.expect = None;
                self.confirmed_at = Some(now);
                return Sampled::Same;
            }
            if now < until {
                return Sampled::Same;
            }
            // It never showed the told state: something else moved it (a file's own start).
            // A press counts only once the player has done what it was told.
            self.expect = Some((want, now + EXPECT_PAUSE_MS));
            return Sampled::Again(want);
        }
        if paused == told {
            return Sampled::Same;
        }
        if self.confirmed_at.is_some_and(|at| now - at < SETTLE_MS) {
            return Sampled::Same;
        }
        self.told = Some(paused);
        Sampled::Pressed(paused)
    }
}

/// What a player's sample means for the room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sampled {
    Same,
    /// The viewer pressed pause (`true`) or play.
    Pressed(bool),
    /// Send the player its told state again.
    Again(bool),
}

#[cfg(test)]
mod held_asks_tests {
    use std::collections::HashMap;

    use super::{ASKED_FRESH_MS, held_in_turn};

    /// Session F98: the asks a device held while unsure are answered in the turns' order,
    /// members before joiners and then by member id, never in a hash map's order.
    #[test]
    fn held_asks_are_answered_in_the_turns_order() {
        let now = 100_000;
        let mut asked_by = HashMap::new();
        let mids = ["m07", "j02", "m01", "j09", "m04", "j05", "m10", "j03"];
        for (i, mid) in mids.iter().enumerate() {
            asked_by.insert((*mid).to_owned(), (now - 1_000 - i as i64, format!("n-{mid}")));
        }
        // Too old to say its device is still unsure: not answered.
        asked_by.insert("m00".to_owned(), (now - ASKED_FRESH_MS - 1, "n-m00".to_owned()));
        let held = held_in_turn(&asked_by, now, |mid| mid.starts_with('j'));
        assert_eq!(
            held,
            ["n-m01", "n-m04", "n-m07", "n-m10", "n-j02", "n-j03", "n-j05", "n-j09"],
            "answered in the turns' order"
        );
    }
}

#[cfg(test)]
mod log_from_tests {
    use super::log_from;

    /// R1r (0.6.1, E15/E16): the session log read "from=Someone" for a look, and for a member
    /// before their name came. It names a member once known, and says the member id until then;
    /// a look, a member of no one's, is said to be one.
    #[test]
    fn the_session_log_names_who_wrote_by_name_member_id_or_as_a_look() {
        assert_eq!(log_from(Some("Juniper"), "4f2a9c01d3e5b7a8", false), "Juniper");
        assert_eq!(log_from(None, "4f2a9c01d3e5b7a8", false), "mid:4f2a9c01");
        assert_eq!(log_from(None, "77c0ffee12345678", true), "look:77c0ffee");
        assert_eq!(log_from(None, "ab", false), "mid:ab", "a short id whole");
        assert_eq!(
            log_from(None, "ééééééééé", false),
            "mid:éééééééé",
            "never cut mid-character"
        );
    }
}

#[cfg(test)]
mod own_looks_tests {
    use super::{OWN_LOOK_KEPT_MS, OwnLooks};

    /// F96: a look's member id is this device's own in that room, for 30 s, and nowhere else.
    #[test]
    fn a_look_is_known_as_ones_own_in_its_room_for_a_while() {
        let looks = OwnLooks::default();
        looks.add("room-a", "look1", 1_000);
        assert!(looks.is_own("room-a", "look1", 1_000 + OWN_LOOK_KEPT_MS));
        assert!(!looks.is_own("room-b", "look1", 2_000), "another room");
        assert!(!looks.is_own("room-a", "mika", 2_000), "a member");
        assert!(!looks.is_own("room-a", "look1", 1_001 + OWN_LOOK_KEPT_MS), "long ago");
    }
}

#[cfg(test)]
mod pause_tests {
    use super::{PlayerPause, Sampled};

    /// The room and a player that applies cues a moment late, with samples every 250 ms: what
    /// the room writes as the viewer's presses over 5 s. The player's first samples after each
    /// cue still show the state before it.
    fn presses(guarded: bool) -> usize {
        presses_with(guarded, None, false)
    }

    /// [`presses`], with the room waiting (paused) from the start, and the player's own file
    /// start unpausing it at `file_start` ms.
    fn presses_with(guarded: bool, file_start: Option<i64>, waiting: bool) -> usize {
        let mut pause = PlayerPause::default();
        let mut room_paused = waiting;
        let mut player_paused = true;
        // Cues in flight, applied in order 600 ms after each was sent.
        let mut cues: std::collections::VecDeque<(bool, i64)> = Default::default();
        let mut presses = 0;
        let mut now = 0;
        while now < 5_000 {
            if pause.tell(room_paused, now) {
                cues.push_back((room_paused, now + 600));
            }
            while let Some((to, at)) = cues.front().copied()
                && now >= at
            {
                player_paused = to;
                cues.pop_front();
            }
            if file_start == Some(now) {
                // The file starts: the player unpauses by itself, and its seat reports Playing,
                // which tells the player the room's state again from here.
                player_paused = false;
                pause.forget();
            }
            let press = if guarded {
                match pause.sample(player_paused, now) {
                    Sampled::Pressed(p) => Some(p),
                    Sampled::Again(p) => {
                        cues.push_back((p, now + 600));
                        None
                    }
                    Sampled::Same => None,
                }
            } else {
                // The old rule: any sample that differs from what was told is a press.
                pause.told().is_some_and(|t| t != player_paused).then_some(player_paused)
            };
            if let Some(paused) = press {
                presses += 1;
                room_paused = paused;
            }
            now += 250;
        }
        presses
    }

    #[test]
    fn a_player_opening_in_a_paused_or_waiting_room_goes_to_the_rooms_place() {
        assert_eq!(super::seat_at(true, Some(12.0)), Some(12.0));
        assert_eq!(super::seat_at(false, Some(12.0)), Some(12.0), "paused at 0:12");
        assert_eq!(super::seat_at(false, Some(35.0)), Some(35.0), "waiting after a seek");
        assert_eq!(super::seat_at(false, Some(0.0)), None, "before play: already there");
        assert_eq!(super::seat_at(true, None), None);
    }

    #[test]
    fn a_late_report_after_the_player_took_the_pause_is_not_a_press() {
        // The room waits: pause. The player takes it late, after its file loaded, and an older
        // position report saying it plays arrives just after.
        let mut pause = PlayerPause::default();
        assert!(pause.tell(true, 0));
        assert_eq!(pause.sample(false, 900), Sampled::Same, "before it took the cue");
        assert_eq!(pause.sample(true, 1_500), Sampled::Same, "it took it");
        assert_eq!(pause.sample(false, 1_600), Sampled::Same, "an older report, late");
        assert_eq!(pause.sample(true, 1_900), Sampled::Same);
        // A real play, later, is the viewer's.
        assert_eq!(pause.sample(false, 4_000), Sampled::Pressed(false));
    }

    #[test]
    fn the_others_see_how_far_behind_your_player_is() {
        // Neon: your Status said the room's clock as your place, so the others read Behind 0 s.
        use kaeri_room::wire::{Body, Ep, Message, StateCode, Status, VERSION};
        use std::collections::HashMap;
        let ep = Ep(4242, "9".into());
        let mut mika = kaeri_room::room::Room::new("m", "Mika", "pm", 0);
        mika.write(
            0,
            0,
            |h| {
                h.play = true;
                h.cause = kaeri_room::wire::Cause::Episode;
            },
            Some(ep.clone()),
        );
        let wseq = mika.playhead().unwrap().wseq;
        mika.set_status(
            Status {
                s: StateCode::Watching,
                ep: Some(ep.clone()),
                rdy: Some(wseq),
                ..Status::default()
            },
            0,
        );
        mika.settle(3_000);
        // Ada's player is 6 s behind the room at 20 s.
        let now = 23_000;
        let room = mika.position(now);
        assert_eq!(room, Some(20.0));
        let mut st = Status {
            s: StateCode::Behind,
            ep: Some(ep),
            pos: Some(14.0),
            play: true,
            ..Status::default()
        };
        st.pos = super::wire_pos(&st, room);
        let hello = Message::Hello {
            name: "Ada".into(),
            app: "0.6".into(),
            caps: vec![],
            idpk: String::new(),
            idsig: String::new(),
        };
        let body = |m| Body {
            v: VERSION,
            from: "pa".into(),
            mid: "a".into(),
            ctr: 1,
            t: 0,
            st: st.clone(),
            m,
        };
        mika.receive(body(hello), now);
        mika.receive(body(Message::Status), now);
        let ada = mika.members().into_iter().find(|m| m.mid == "a").unwrap();
        let row = super::member_of(&mika, ada, now, &HashMap::new());
        assert_eq!(row.behind_s, Some(6.0));
    }

    /// Session F50: the iPad's row read Watching while the header said the room waited for it.
    /// A seat the room waits for reads its waiting word in its row.
    #[test]
    fn a_seat_the_room_waits_for_reads_waiting_in_its_row() {
        use kaeri_model::room::MemberState;
        use kaeri_room::wire::{Body, Cause, Ep, Message, StateCode, Status, VERSION};
        use std::collections::HashMap;
        let ep = Ep(4242, "9".into());
        let mut mika = kaeri_room::room::Room::new("m", "Mika", "pm", 0);
        mika.write(
            0,
            0,
            |h| {
                h.play = true;
                h.cause = Cause::Episode;
            },
            Some(ep.clone()),
        );
        let wseq = mika.playhead().unwrap().wseq;
        let ready = |rdy| Status {
            s: StateCode::Watching,
            ep: Some(ep.clone()),
            rdy: Some(rdy),
            play: true,
            ..Status::default()
        };
        mika.set_status(ready(wseq), 0);
        let ipad = |ctr, m: Message, st: Status| Body {
            v: VERSION,
            from: "pi".into(),
            mid: "i".into(),
            ctr,
            t: 0,
            st,
            m,
        };
        let hello = Message::Hello {
            name: "iPad".into(),
            app: "0.6".into(),
            caps: vec![],
            idpk: String::new(),
            idsig: String::new(),
        };
        mika.receive(ipad(1, hello, ready(wseq)), 0);
        mika.settle(3_000);
        let row = |mika: &kaeri_room::room::Room, now| {
            let ipad = mika.members().into_iter().find(|m| m.mid == "i").unwrap();
            super::member_of(mika, ipad, now, &HashMap::new())
        };
        assert_eq!(row(&mika, 3_000).state, MemberState::Watching, "with the room");
        // Mika jumps: the room waits for the iPad, whose status still says Watching.
        let sought = mika
            .write(
                4_000,
                4_000,
                |h| {
                    h.pos = 600.0;
                    h.cause = Cause::Seek;
                },
                None,
            )
            .unwrap();
        mika.set_status(ready(sought.wseq), 4_000);
        mika.settle(4_500);
        let waited: Vec<_> = mika.waited(4_500).into_iter().map(|w| w.mid).collect();
        assert_eq!(waited, ["i".to_owned()], "the header waits for the iPad");
        let waiting = row(&mika, 4_500);
        assert_eq!(waiting.state, MemberState::Loading, "and so does its row");
        assert_eq!(waiting.since_ms, Some(4_000), "counting from the jump");
        // Ready there: back with the room.
        mika.receive(ipad(2, Message::Status, ready(sought.wseq)), 5_000);
        mika.settle(5_000);
        assert_eq!(row(&mika, 5_000).state, MemberState::Watching);
    }

    #[test]
    fn a_files_own_start_playing_over_a_wait_is_never_your_press() {
        assert!(presses_with(false, Some(1_000), true) > 0, "the old rule takes it as yours");
        assert_eq!(presses_with(true, Some(1_000), true), 0);
    }

    #[test]
    fn stale_samples_no_longer_pause_and_resume_the_room_for_ever() {
        assert!(presses(false) > 4, "the old rule loops: {}", presses(false));
        assert_eq!(presses(true), 0);
    }

    #[test]
    fn a_real_press_still_counts_once_the_player_has_done_what_it_was_told() {
        let mut pause = PlayerPause::default();
        assert!(pause.tell(false, 0));
        assert_eq!(pause.sample(true, 100), Sampled::Same, "stale");
        assert_eq!(pause.sample(false, 300), Sampled::Same, "caught up");
        assert_eq!(pause.sample(true, 1_400), Sampled::Pressed(true), "the viewer paused");
        assert!(!pause.tell(true, 1_450), "already paused there");
        // Nothing told yet: no press.
        pause.forget();
        assert_eq!(pause.sample(false, 4_000), Sampled::Same);
    }

    #[test]
    fn a_pause_the_player_says_was_pressed_just_after_the_rooms_start_is_the_viewers() {
        // Session F82: the room starts playing; 0.3 s on, the viewer pauses. The player says it
        // was pressed, then sends nothing more while paused until 7.5 s later.
        let mut old = PlayerPause::default();
        assert!(old.tell(false, 0));
        assert_eq!(old.sample(false, 100), Sampled::Same, "it plays as told");
        assert_eq!(old.sample(true, 400), Sampled::Same, "the old rule: settling, held back");
        assert_eq!(old.sample(true, 7_900), Sampled::Pressed(true), "taken 7.5 s on, too late");

        let mut pause = PlayerPause::default();
        assert!(pause.tell(false, 0));
        assert_eq!(pause.report(false, false, 100), Sampled::Same);
        assert_eq!(pause.report(true, true, 400), Sampled::Pressed(true), "the viewer paused");
        assert_eq!(pause.report(true, false, 7_900), Sampled::Same, "and stays paused");
        assert!(!pause.tell(true, 7_950), "the room's pause is already the player's");

        // Before the player showed the start's play, too: its word is the press.
        let mut early = PlayerPause::default();
        assert!(early.tell(false, 0));
        assert_eq!(early.report(true, true, 300), Sampled::Pressed(true));
        assert_eq!(early.report(true, false, 2_500), Sampled::Same, "never told to play again");

        // Without the player's word, a contrary sample in the window is still stale.
        let mut stale = PlayerPause::default();
        assert!(stale.tell(false, 0));
        assert_eq!(stale.report(true, false, 300), Sampled::Same);
    }

    #[test]
    fn a_player_that_unpauses_at_its_files_start_is_told_again_not_taken_as_a_press() {
        let mut pause = PlayerPause::default();
        // The room waits: pause. The player's own file start plays over it and never pauses.
        assert!(pause.tell(true, 0));
        assert_eq!(pause.sample(false, 500), Sampled::Same);
        assert_eq!(pause.sample(false, 2_500), Sampled::Again(true));
        assert_eq!(pause.sample(false, 3_000), Sampled::Same, "waiting for the cue again");
        assert_eq!(pause.sample(true, 3_400), Sampled::Same, "it took it");
        // Now a play is the viewer's.
        assert_eq!(pause.sample(false, 6_000), Sampled::Pressed(false));
    }
}

#[cfg(test)]
mod relay_tests {
    #[test]
    fn the_room_and_the_settings_agree_on_what_a_relay_is() {
        for url in [
            "wss://relay.example",
            "WSS://Relay.Example/path",
            "wss://relay.example:443",
            "ws://localhost:7777",
            "ws://127.0.0.1:7777",
            "ws://box.local",
            "ws://relay.example",
            "https://relay.example",
            "wss://",
            "wss://bad..example",
            "wss://sp ace.example",
            "",
            " ",
            "wss://é.example",
            "wsé://relay.example",
        ] {
            assert_eq!(
                kaeri_room::relay::usable(url),
                kaeri_model::room::valid_relay(url),
                "{url:?}"
            );
        }
    }
}

#[cfg(test)]
mod farewell_tests {
    use std::{cell::Cell, sync::Arc};

    use kaeri_room::{Word, fake::FakeRoom};

    use super::*;

    /// Ada in Mika's room as any member is: a Hello from her first launch.
    async fn ada_in(room: &FakeRoom, identity: &Identity) -> Mid {
        let link =
            link::open(room.secret(), room.relays(), Vec::new()).await.expect("the room");
        let session = link.session.pubkey();
        let idsig = identity.prove(&session, &link.room_id);
        let hello = Message::Hello {
            name: "Ada".into(),
            app: APP.into(),
            caps: Vec::new(),
            idpk: identity.pubkey(),
            idsig,
        };
        let body = Body {
            v: wire::VERSION,
            from: session,
            mid: identity.mid(),
            ctr: 1,
            t: link.corrected(now_ms()),
            st: Status::default(),
            m: hello,
        };
        let _ = link.out.send(Out::Body(body));
        for _ in 0..50 {
            if room.member_sees("Mika", &identity.mid()).is_some() {
                return identity.mid();
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("Mika never heard Ada");
    }

    /// F5's review: a rejoin between the farewell's last look and its sends (the Hello queued,
    /// the Leave not yet) stops the Leave: nothing queued after it is called off goes out.
    #[tokio::test]
    async fn a_rejoin_after_the_last_look_stops_the_leave() {
        let room = FakeRoom::start(Arc::new(now_ms));
        room.add_member("Mika");
        let identity = Identity::new();
        let ada = ada_in(&room, &identity).await;
        let link = link::open(room.secret(), room.relays(), Vec::new()).await.unwrap();
        // Still to be told for the Hello, called off before the Leave.
        let looks = Cell::new(0);
        let still = || {
            looks.set(looks.get() + 1);
            looks.get() == 1
        };
        assert!(!say_left(link, &identity, "Ada".into(), still).await, "said it left");
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_ne!(room.member_sees("Mika", &ada), Some(Word::Left), "Ada read as Left");

        // Not called off: the same goodbye says it.
        let link = link::open(room.secret(), room.relays(), Vec::new()).await.unwrap();
        assert!(say_left(link, &identity, "Ada".into(), || true).await);
        assert_eq!(room.member_sees("Mika", &ada), Some(Word::Left));
    }
}
