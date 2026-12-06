//! The room's relays, all read and written: one connection each, dedupe by event id, the send
//! caps, health, the echo round trip, the clock check, the background flush and key epochs. The
//! engine sees a [`Link`]: bodies out, bodies in (the first copy of each, its own echo included).
//!
//! - **Dedupe:** the last 4096 event ids. The first copy is used, so delays come from the fastest
//!   relay.
//! - **Caps:** 20 events a minute and 12 in 10 s per relay. Over it, heartbeats are dropped first
//!   and anything else waits. `rate-limited:` stops heartbeats to that relay for 60 s and halves
//!   its cap for 10 minutes; changes still go to it, chat doesn't. A refused event is never sent
//!   again to the same relay.
//! - **Health:** the socket is open and our own events come back. Unhealthy after an event not
//!   echoed within 20 s (the timer runs only while one is awaited), a socket that failed 3 times
//!   running, three of our events refused running (but for `rate-limited:` and `duplicate:`;
//!   until it takes one again), or `blocked:`/`restricted:`. An `invalid:` about time runs the
//!   clock check again.
//! - **Subscription:** `{"kinds":[23517], "#z":[tags], "since": now − 30}`, today's tag and the
//!   other day's near midnight, and the previous epoch's for two minutes after a rekey. A relay
//!   swap asks only the new relay: a kept one asked again sends the last 30 s over again.
//! - **Closing:** what was said last goes out, and each relay answers or echoes it (2 s at
//!   most) before its socket closes.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
    time::Duration,
};

use nostr::event::Event;
use serde_json::json;
use tokio::sync::mpsc;

use crate::{
    clock,
    envelope::{self, Gate, KIND},
    keys::{RoomKeys, Session},
    link::{Heard, Link, Out, RelayState, Unreachable},
    relay::{self, FromRelay, RelayHandle, ToRelay},
    wire::{Body, Message},
};

/// Event ids remembered for dedupe.
pub const DEDUPE: usize = 4096;
/// Our own expendable events remembered (see `Pool::expendable`).
pub const EXPENDABLE_KEPT: usize = 64;
/// Per relay: events a minute, and a burst in 10 s.
pub const CAP_MINUTE: usize = 20;
pub const CAP_BURST: usize = 12;
/// Our own event not back within this: the relay is unhealthy.
pub const ECHO_LIMIT_MS: i64 = 20_000;
/// A socket failing this many times running is unhealthy.
pub const FAILURES_UNHEALTHY: u32 = 3;
/// A relay refusing this many of our events running, for any reason but `rate-limited:` or
/// `duplicate:`, is unhealthy until it takes one again: a web of trust, PoW or payment the room's
/// fresh session keys never meet.
pub const REFUSED_UNHEALTHY: u32 = 3;
/// After `rate-limited:`: no heartbeats for this long, half the cap for the longer.
pub const RATE_QUIET_MS: i64 = 60_000;
pub const RATE_HALVED_MS: i64 = 600_000;
/// The old epoch is still heard this long after a rekey.
pub const OLD_EPOCH_MS: i64 = 120_000;
/// The background flush waits for one relay's OK at most this long.
pub const FLUSH_LIMIT_MS: i64 = 2_000;
/// A join waits this long for any relay.
pub const JOIN_WAIT: Duration = Duration::from_secs(8);
/// The subscription asks for what the relay still holds from this far back, seconds.
pub const SINCE_S: i64 = 30;
/// What was said while no relay was up waits this long for one, ms.
pub const UNSENT_FOR_MS: i64 = 30_000;
/// And this many at most, the oldest giving way.
pub const UNSENT_CAP: usize = 32;

/// What an event of ours says, for one still waiting under a relay's cap: only the latest
/// playhead and the latest status of this device mean anything once a newer one is said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Playhead,
    Status,
    Other,
}

impl Kind {
    fn of(m: &Message) -> Self {
        match m {
            Message::Playhead(_) => Self::Playhead,
            Message::Status => Self::Status,
            _ => Self::Other,
        }
    }
}

/// Events that reached no relay: none was up. They go to the first that comes up, unless they
/// are too old by then (a relay takes events only near its clock, and the room has moved on).
struct Unsent<T = Event>(VecDeque<(T, i64)>);

impl<T> Default for Unsent<T> {
    fn default() -> Self {
        Self(VecDeque::new())
    }
}

impl<T> Unsent<T> {
    fn push(&mut self, event: T, now: i64) {
        if self.0.len() == UNSENT_CAP {
            self.0.pop_front();
        }
        self.0.push_back((event, now));
    }

    /// Everything still fresh at `now`, oldest first; the queue is empty after.
    fn take(&mut self, now: i64) -> Vec<T> {
        self.0.drain(..).filter(|(_, at)| now - at < UNSENT_FOR_MS).map(|(e, _)| e).collect()
    }
}

/// The local clock, epoch ms. Tests can swap it.
pub type Now = Arc<dyn Fn() -> i64 + Send + Sync>;

fn system_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

struct Slot {
    /// This connection's own number: reports carry it, so a replaced relay's late ones are
    /// never taken for its successor's in the same place.
    id: usize,
    url: String,
    handle: RelayHandle,
    open: bool,
    failures: u32,
    /// Our events refused here running (see [`REFUSED_UNHEALTHY`]).
    refused: u32,
    unusable: bool,
    /// Our events awaiting their echo here: id → sent at, and the event, to send again should
    /// the socket go down first.
    awaiting: HashMap<String, (i64, Event)>,
    rtt: Option<u32>,
    /// Send times in the last minute.
    sent: VecDeque<i64>,
    quiet_until: i64,
    halved_until: i64,
    /// Waiting for room under the cap, with when each was said and what it says. Kept over a
    /// reconnect (a refresh drops none of it), and let go when older than [`UNSENT_FOR_MS`].
    queue: VecDeque<(Event, i64, Kind)>,
}

impl Slot {
    fn healthy(&self, now: i64) -> bool {
        self.open
            && !self.unusable
            && self.failures < FAILURES_UNHEALTHY
            && self.refused < REFUSED_UNHEALTHY
            && !self.awaiting.values().any(|(at, _)| now - at > ECHO_LIMIT_MS)
    }

    fn room(&mut self, now: i64) -> bool {
        while self.sent.front().is_some_and(|t| now - t >= 60_000) {
            self.sent.pop_front();
        }
        let halve = now < self.halved_until;
        let (minute, burst) =
            if halve { (CAP_MINUTE / 2, CAP_BURST / 2) } else { (CAP_MINUTE, CAP_BURST) };
        let recent = self.sent.iter().filter(|t| now - **t < 10_000).count();
        self.sent.len() < minute && recent < burst
    }

    /// Hold `event` for room under the cap. A playhead or status takes the place of the oldest
    /// of its kind still waiting, and the others of its kind go (session F109: a storm of
    /// playheads spent the cap, and the one free place sent the oldest of them, 7 s stale, while
    /// the viewer's fresh seek waited behind it; the others took that for the room's latest and
    /// never waited for the seek).
    fn hold(&mut self, event: Event, now: i64, kind: Kind) -> usize {
        if kind == Kind::Other {
            self.queue.push_back((event, now, kind));
            return 0;
        }
        let Some(first) = self.queue.iter().position(|(_, _, k)| *k == kind) else {
            self.queue.push_back((event, now, kind));
            return 0;
        };
        let before = self.queue.len();
        let mut i = 0;
        self.queue.retain(|(_, _, k)| {
            let keep = *k != kind || i == first;
            i += 1;
            keep
        });
        self.queue[first] = (event, now, kind);
        before - self.queue.len()
    }

    fn put(&mut self, event: Event, now: i64) {
        self.sent.push_back(now);
        self.awaiting.insert(event.id.to_hex(), (now, event.clone()));
        self.handle.send(ToRelay::Send(Box::new(event)));
    }
}

struct Pool {
    now: Now,
    unsent: Unsent<(Event, Kind)>,
    offset: Arc<AtomicI64>,
    keys: RoomKeys,
    old: Option<(RoomKeys, i64)>,
    session: Session,
    gate: Gate,
    slots: Vec<Slot>,
    /// The next connection's number.
    next_id: usize,
    reports: mpsc::UnboundedSender<(usize, FromRelay)>,
    heard: mpsc::UnboundedSender<Heard>,
    seen: HashSet<String>,
    seen_order: VecDeque<String>,
    /// Our recent events that are worth nothing late (heartbeats, statuses, sync asks: a later
    /// one says it, or it's said again once a relay is up), by id: never sent again after a
    /// socket was lost. Bounded to [`EXPENDABLE_KEPT`].
    expendable: VecDeque<String>,
    flushing: Option<(HashSet<String>, i64)>,
    tags: Vec<String>,
    told_up: Option<u32>,
    told_relays: Vec<RelayState>,
    /// The relays' NIP-11 clock client; none if it could not be built, and then no clock check.
    http: Option<reqwest::Client>,
    clock_tx: mpsc::UnboundedSender<Vec<i64>>,
}

/// Options for [`open_with`]. Tests swap the clock.
#[derive(Clone)]
pub struct Options {
    pub now: Now,
    /// Ask each relay's NIP-11 for its clock.
    pub check_clock: bool,
    /// Tried when none of the room's relays answers.
    pub spares: Vec<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self { now: Arc::new(system_now), check_clock: true, spares: Vec::new() }
    }
}

/// Connect to the room with `secret` on `relays`: answered once any relay is up, or
/// [`Unreachable`] after 8 s with none (and 8 s more on the spares).
pub async fn open(secret: [u8; 16], relays: Vec<String>) -> Result<Link, Unreachable> {
    open_with(secret, relays, Options::default()).await
}

pub async fn open_with(
    secret: [u8; 16],
    relays: Vec<String>,
    options: Options,
) -> Result<Link, Unreachable> {
    let session = Session::new();
    let (out_tx, out_rx) = mpsc::unbounded_channel();
    let (heard_tx, heard_rx) = mpsc::unbounded_channel();
    let (reports_tx, reports_rx) = mpsc::unbounded_channel();
    let (clock_tx, clock_rx) = mpsc::unbounded_channel();
    let mut pool = Pool::new(secret, session.clone(), &options, reports_tx, heard_tx, clock_tx);
    let offset = Arc::clone(&pool.offset);
    pool.set_relays(&relays);
    if options.check_clock {
        pool.check_clock();
    }
    // Wait for the first relay, then hand the link over.
    let mut reports_rx = reports_rx;
    let mut used = relays.clone();
    let first = wait_up(&mut pool, &mut reports_rx).await;
    if !first {
        let spares: Vec<String> =
            options.spares.iter().filter(|s| !relays.contains(s)).take(3).cloned().collect();
        if spares.is_empty() {
            return Err(Unreachable::NoRelay);
        }
        pool.set_relays(&spares);
        used = spares;
        if !wait_up(&mut pool, &mut reports_rx).await {
            return Err(Unreachable::NoRelay);
        }
    }
    let room_id = pool.keys.room_id();
    tokio::spawn(run(pool, out_rx, reports_rx, clock_rx));
    Ok(Link {
        out: out_tx,
        heard: heard_rx,
        relays: used,
        session: Arc::new(session),
        room_id,
        offset,
    })
}

async fn wait_up(
    pool: &mut Pool,
    reports: &mut mpsc::UnboundedReceiver<(usize, FromRelay)>,
) -> bool {
    let deadline = tokio::time::sleep(JOIN_WAIT);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            () = &mut deadline => return false,
            report = reports.recv() => match report {
                Some((id, report)) => {
                    let up = matches!(report, FromRelay::Up);
                    if pool.on_report(id, report) && up {
                        return true;
                    }
                }
                None => return false,
            },
        }
    }
}

async fn run(
    mut pool: Pool,
    mut out: mpsc::UnboundedReceiver<Out>,
    mut reports: mpsc::UnboundedReceiver<(usize, FromRelay)>,
    mut clock: mpsc::UnboundedReceiver<Vec<i64>>,
) {
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            o = out.recv() => match o {
                Some(o) => pool.on_out(o),
                None => break,
            },
            Some((id, report)) = reports.recv() => {
                pool.on_report(id, report);
            }
            Some(samples) = clock.recv() => {
                if let Some(off) = clock::offset(&samples) {
                    tracing::info!(offset_ms = off, me = %pool.session.pk8(), "room: clock corrected from the relays");
                    pool.offset.store(off, Ordering::Relaxed);
                    pool.subscribe();
                }
            }
            _ = tick.tick() => pool.on_tick(),
        }
        if pool.heard.is_closed() {
            break;
        }
    }
    // The room is closing: what it said last (a Leave, usually) is still read, then what waits
    // under the cap goes now.
    while let Ok(o) = out.try_recv() {
        pool.on_out(o);
    }
    let now = pool.local();
    for slot in &mut pool.slots {
        while let Some((event, _, _)) = slot.queue.pop_front() {
            slot.put(event, now);
        }
    }
    // Each relay answers it or echoes it before its socket closes, for up to the flush's limit:
    // a public relay takes an event a moment after it comes, and never one whose connection is
    // gone by then.
    let mut pending: HashSet<(usize, String)> = pool
        .slots
        .iter()
        .filter(|s| s.open && !s.unusable)
        .flat_map(|s| s.awaiting.keys().map(|id| (s.id, id.clone())))
        .collect();
    let limit = tokio::time::sleep(Duration::from_millis(FLUSH_LIMIT_MS as u64));
    tokio::pin!(limit);
    while !pending.is_empty() {
        tokio::select! {
            () = &mut limit => break,
            report = reports.recv() => {
                let Some((slot, report)) = report else { break };
                match &report {
                    FromRelay::Ok { id, .. } => { pending.remove(&(slot, id.clone())); }
                    FromRelay::Event(event) => { pending.remove(&(slot, event.id.to_hex())); }
                    FromRelay::Down { .. } | FromRelay::Unusable(_) => {
                        pending.retain(|(s, _)| *s != slot);
                    }
                    FromRelay::Up => {}
                }
                pool.on_report(slot, report);
            }
        }
    }
    // Dropping the slots stops their connections.
    pool.slots.clear();
}

impl Pool {
    fn new(
        secret: [u8; 16],
        session: Session,
        options: &Options,
        reports: mpsc::UnboundedSender<(usize, FromRelay)>,
        heard: mpsc::UnboundedSender<Heard>,
        clock_tx: mpsc::UnboundedSender<Vec<i64>>,
    ) -> Self {
        let keys = RoomKeys::new(secret);
        Self {
            now: Arc::clone(&options.now),
            offset: Arc::new(AtomicI64::new(0)),
            gate: Gate::new(keys.room_id()),
            keys,
            old: None,
            session,
            slots: Vec::new(),
            next_id: 0,
            reports,
            heard,
            seen: HashSet::new(),
            expendable: VecDeque::new(),
            seen_order: VecDeque::new(),
            flushing: None,
            unsent: Unsent::default(),
            tags: Vec::new(),
            told_up: None,
            told_relays: Vec::new(),
            http: clock_client()
                .inspect_err(|e| tracing::warn!("no client for the relays' clocks: {e}"))
                .ok(),
            clock_tx,
        }
    }

    fn local(&self) -> i64 {
        (self.now)()
    }

    /// The corrected clock.
    fn corrected(&self) -> i64 {
        self.local() + self.offset.load(Ordering::Relaxed)
    }

    fn set_relays(&mut self, urls: &[String]) {
        // A relay keeps its connection in its place; a new one in a place gets a new number.
        let mut old: Vec<Option<Slot>> =
            std::mem::take(&mut self.slots).into_iter().map(Some).collect();
        let mut slots = Vec::with_capacity(urls.len());
        let mut fresh = HashSet::new();
        for (i, url) in urls.iter().enumerate() {
            let kept = old.get_mut(i).and_then(|s| s.take_if(|s| s.url == *url));
            slots.push(kept.unwrap_or_else(|| {
                let slot = self.slot(url);
                fresh.insert(slot.id);
                slot
            }));
        }
        self.slots = slots;
        // Only the new relays: a kept one asked again sends everything of the last 30 s again.
        self.subscribe_where(|slot| fresh.contains(&slot.id));
        self.tell_relays();
    }

    fn slot(&mut self, url: &str) -> Slot {
        let id = self.next_id;
        self.next_id += 1;
        Slot {
            id,
            url: url.to_owned(),
            handle: relay::spawn(
                id,
                url.to_owned(),
                self.session.clone(),
                self.reports.clone(),
            ),
            open: false,
            failures: 0,
            refused: 0,
            unusable: false,
            awaiting: HashMap::new(),
            rtt: None,
            sent: VecDeque::new(),
            quiet_until: 0,
            halved_until: 0,
            queue: VecDeque::new(),
        }
    }

    fn check_clock(&self) {
        let Some(http) = self.http.clone() else { return };
        let urls: Vec<String> = self.slots.iter().map(|s| s.url.clone()).collect();
        let now = Arc::clone(&self.now);
        let tx = self.clock_tx.clone();
        tokio::spawn(async move {
            let asks = urls.iter().map(|u| {
                let now = Arc::clone(&now);
                let http = http.clone();
                async move { clock::sample(&http, u, move || now()).await }
            });
            let answers = futures::future::join_all(asks).await;
            if crate::session_log() {
                for (url, answer) in urls.iter().zip(&answers) {
                    let offset = answer.map_or_else(|| "-".to_owned(), |ms| ms.to_string());
                    let host = relay_host(url);
                    tracing::info!(
                        target: crate::SESSION,
                        "clock sample relay={host} offset_ms={offset}"
                    );
                }
            }
            let _ = tx.send(answers.into_iter().flatten().collect());
        });
    }

    fn tags_now(&self) -> Vec<String> {
        let now = self.corrected();
        let mut tags = self.keys.tags_at(now);
        if let Some((old, until)) = &self.old
            && now < *until
        {
            tags.extend(old.tags_at(now));
        }
        tags
    }

    fn subscribe(&mut self) {
        self.subscribe_where(|_| true);
    }

    /// Subscribe the relays `which` picks with today's filter. A new tag list goes to every relay
    /// all the same.
    fn subscribe_where(&mut self, which: impl Fn(&Slot) -> bool) {
        let tags = self.tags_now();
        let changed = tags != self.tags;
        self.tags.clone_from(&tags);
        let since = self.corrected() / 1000 - SINCE_S;
        let filter = json!({"kinds": [KIND], "#z": tags, "since": since.max(0)});
        for slot in self.slots.iter().filter(|s| changed || which(s)) {
            slot.handle.send(ToRelay::Subscribe(filter.clone()));
        }
    }

    fn say(&self, heard: Heard) {
        let _ = self.heard.send(heard);
    }

    fn tell_relays(&mut self) {
        let now = self.local();
        let list: Vec<RelayState> = self
            .slots
            .iter()
            .map(|s| RelayState {
                url: s.url.clone(),
                healthy: s.healthy(now),
                rtt_ms: s.rtt.filter(|_| s.open),
            })
            .collect();
        if list != self.told_relays {
            self.told_relays.clone_from(&list);
            self.say(Heard::Relays(list));
        }
        let up = self.slots.iter().filter(|s| s.open && !s.unusable).count() as u32;
        if self.told_up != Some(up) {
            self.told_up = Some(up);
            self.say(Heard::Up { relays_up: up });
        }
    }

    fn send(&mut self, body: &Body) -> Vec<String> {
        let now = self.local();
        let event = envelope::build(&self.keys, &self.session, body, self.corrected());
        let heartbeat = matches!(body.m, Message::Heartbeat);
        let chat = matches!(body.m, Message::Chat { .. } | Message::React { .. });
        // Said again once a relay is up (Status and SyncReq), or worth nothing late: not kept.
        let keep =
            !matches!(body.m, Message::Heartbeat | Message::Status | Message::SyncReq { .. });
        let up = self.slots.iter().any(|s| s.open && !s.unusable);
        if keep && !up {
            tracing::debug!(target: relay::WIRE, me = %self.session.pk8(), id = %event.id.to_hex(), "kept: no relay up");
            self.unsent.push((event.clone(), Kind::of(&body.m)), now);
        }
        if !keep {
            self.expendable.push_back(event.id.to_hex());
            if self.expendable.len() > EXPENDABLE_KEPT {
                self.expendable.pop_front();
            }
        }
        let session = crate::session_log();
        let kind = || {
            format!("{:?}", body.m)
                .split(|c: char| !c.is_alphanumeric())
                .next()
                .unwrap_or_default()
                .to_owned()
        };
        if session && !keep && !up {
            tracing::info!(target: crate::SESSION, "dropped {} why=no relay up id={}", kind(), event.id.to_hex());
        }
        for slot in &mut self.slots {
            if !slot.open || slot.unusable {
                continue;
            }
            let quiet = now < slot.quiet_until;
            if (heartbeat || chat) && quiet {
                if session {
                    tracing::info!(target: crate::SESSION, "dropped {} why=rate-limited relay={} id={}", kind(), slot.url, event.id.to_hex());
                }
                continue;
            }
            if slot.room(now) {
                slot.put(event.clone(), now);
            } else if heartbeat {
                if session {
                    tracing::info!(target: crate::SESSION, "dropped Heartbeat why=over the cap relay={} id={}", slot.url, event.id.to_hex());
                }
            } else {
                tracing::debug!(target: relay::WIRE, relay = %slot.url, me = %self.session.pk8(), id = %event.id.to_hex(), "held: over the cap");
                let replaced = slot.hold(event.clone(), now, Kind::of(&body.m));
                if session && replaced > 0 {
                    tracing::info!(target: crate::SESSION, "replaced {replaced} older {} waiting under the cap relay={} id={}", kind(), slot.url, event.id.to_hex());
                }
            }
        }
        vec![event.id.to_hex()]
    }

    fn on_out(&mut self, out: Out) {
        match out {
            Out::Body(body) => {
                self.send(&body);
            }
            Out::Flush(body) => {
                let ids = self.send(&body);
                let until = self.local() + FLUSH_LIMIT_MS;
                self.flushing = Some((ids.into_iter().collect(), until));
            }
            Out::Rekey(secret) => {
                let old = std::mem::replace(&mut self.keys, RoomKeys::new(secret));
                self.old = Some((old, self.corrected() + OLD_EPOCH_MS));
                self.gate.set_room_id(self.keys.room_id());
                self.subscribe();
            }
            Out::Refresh => {
                for slot in &self.slots {
                    slot.handle.send(ToRelay::Refresh);
                }
            }
            Out::Relays(list) => self.set_relays(&list),
        }
    }

    fn remember(&mut self, id: &str) -> bool {
        if !self.seen.insert(id.to_owned()) {
            return false;
        }
        self.seen_order.push_back(id.to_owned());
        if self.seen_order.len() > DEDUPE
            && let Some(old) = self.seen_order.pop_front()
        {
            self.seen.remove(&old);
        }
        true
    }

    /// A relay connection's report; `false` when that connection was replaced already.
    fn on_report(&mut self, id: usize, report: FromRelay) -> bool {
        let now = self.local();
        let Some(slot) = self.slots.iter_mut().find(|s| s.id == id) else { return false };
        if matches!(report, FromRelay::Up | FromRelay::Down { .. }) {
            tracing::debug!(target: relay::WIRE, relay = %slot.url, me = %self.session.pk8(), report = ?report, "report");
        }
        match report {
            FromRelay::Up => {
                slot.open = true;
                slot.failures = 0;
                slot.awaiting.clear();
                for (event, kind) in self.unsent.take(now) {
                    if slot.room(now) {
                        slot.put(event, now);
                    } else {
                        slot.hold(event, now, kind);
                    }
                }
            }
            FromRelay::Down { failures } => {
                slot.open = false;
                slot.failures = failures;
                // What wasn't echoed may never have left (a refresh, a write that failed): it
                // goes again once the relay is back, ahead of what waits under the cap. A copy
                // that did arrive is heard once all the same: every event is deduped by its id.
                let expendable = &self.expendable;
                let mut again: Vec<(Event, i64, Kind)> = slot
                    .awaiting
                    .drain()
                    .filter(|(_, (at, _))| now - at < UNSENT_FOR_MS)
                    .filter(|(id, _)| !expendable.contains(id))
                    .map(|(_, (at, event))| (event, at, Kind::Other))
                    .collect();
                again.sort_by_key(|(_, at, _)| *at);
                for item in again.into_iter().rev() {
                    slot.queue.push_front(item);
                }
            }
            FromRelay::Unusable(why) => {
                tracing::info!(relay = %slot.url, %why, "room: relay unusable for this room");
                slot.unusable = true;
                slot.open = false;
            }
            FromRelay::Ok { id, accepted, message } => {
                if accepted {
                    slot.refused = 0;
                    if self.flushing.as_ref().is_some_and(|(ids, _)| ids.contains(&id)) {
                        self.flushing = None;
                        self.say(Heard::Flushed);
                    }
                } else {
                    if crate::session_log() {
                        tracing::info!(target: crate::SESSION, "refused relay={} id={id} answer={message}", slot.url);
                    }
                    slot.awaiting.remove(&id);
                    if !message.starts_with("rate-limited:")
                        && !message.starts_with("duplicate:")
                    {
                        slot.refused += 1;
                    }
                    if message.starts_with("rate-limited:") {
                        slot.quiet_until = now + RATE_QUIET_MS;
                        slot.halved_until = now + RATE_HALVED_MS;
                    } else if message.starts_with("blocked:")
                        || message.starts_with("restricted:")
                    {
                        slot.unusable = true;
                    } else if message.starts_with("invalid:")
                        && ["time", "created_at", "old", "future"]
                            .iter()
                            .any(|w| message.contains(w))
                    {
                        self.check_clock();
                    }
                }
            }
            FromRelay::Event(event) => {
                let id = event.id.to_hex();
                if let Some((sent, _)) = slot.awaiting.remove(&id) {
                    slot.rtt = Some((now - sent).max(0) as u32);
                }
                if self.remember(&id) {
                    self.take(&event);
                }
            }
        }
        self.tell_relays();
        true
    }

    fn take(&mut self, event: &Event) {
        let now = self.corrected();
        // The current key first; the retired one after a rekey only bridges what members said
        // before they switched, and is said apart so it admits no one (see `Heard::Retired`).
        let old = self.old.as_ref().filter(|(_, until)| now < *until).map(|(k, _)| k);
        let opened = match (envelope::open(&[&self.keys], event, now), old) {
            (Err(envelope::Dropped::Seal), Some(old)) => {
                envelope::open(&[old], event, now).map(|body| (body, true))
            }
            (opened, _) => opened.map(|body| (body, false)),
        };
        let (mut body, retired) = match opened {
            Ok(opened) => opened,
            Err(why) => {
                tracing::debug!(?why, me = %self.session.pk8(), id = %event.id.to_hex(), "room: event dropped");
                if crate::session_log() {
                    tracing::info!(target: crate::SESSION, "dropped why={why:?} id={}", event.id.to_hex());
                }
                return;
            }
        };
        if body.from != self.session.pubkey()
            && let Err(why) = self.gate.admit(&mut body, now)
        {
            // A rekey on this device's key from a member it never met: the key it came by was
            // replaced, and it wasn't given the new one.
            if why == envelope::Dropped::Unbound
                && !retired
                && matches!(body.m, Message::Rekey { .. })
            {
                self.say(Heard::KeyReplaced);
            }
            tracing::debug!(?why, me = %self.session.pk8(), id = %event.id.to_hex(), "room: event dropped");
            if crate::session_log() {
                let kind = format!("{:?}", body.m);
                let kind =
                    kind.split(|c: char| !c.is_alphanumeric()).next().unwrap_or_default();
                tracing::info!(target: crate::SESSION, "dropped {kind} from={} t={} why={why:?} id={}", body.mid, body.t, event.id.to_hex());
            }
            return;
        }
        if retired {
            self.say(Heard::Retired(Box::new(body)));
        } else {
            self.say(Heard::Body(Box::new(body)));
        }
    }

    fn on_tick(&mut self) {
        let now = self.local();
        for slot in &mut self.slots {
            slot.queue.retain(|(_, at, _)| now - at < UNSENT_FOR_MS);
            while slot.open && !slot.queue.is_empty() && slot.room(now) {
                let (event, _, _) = slot.queue.pop_front().expect("not empty");
                slot.put(event, now);
            }
        }
        if let Some((_, until)) = &self.flushing
            && now >= *until
        {
            self.flushing = None;
            self.say(Heard::Flushed);
        }
        if self.old.as_ref().is_some_and(|(_, until)| self.corrected() >= *until) {
            self.old = None;
        }
        if self.tags_now() != self.tags {
            self.subscribe();
        }
        self.tell_relays();
    }
}

/// A relay's host for the session log: no scheme, path or query.
fn relay_host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// The client that asks each relay's NIP-11 for its clock, on the relay sockets' own TLS
/// ([`relay::tls_config`]). Never reqwest's default, the platform's verifier: on Android that
/// reaches the system's trust store through JNI, which nothing hands it here, so the first
/// request panicked ("Expect rustls-platform-verifier to be initialized"), the clock task died,
/// and Android's room clock never took the relays' correction.
fn clock_client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder().tls_backend_preconfigured((*relay::tls_config()).clone()).build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_log_names_a_relay_by_its_host_alone() {
        assert_eq!(relay_host("wss://relay.example/room?x=1"), "relay.example");
        assert_eq!(relay_host("ws://127.0.0.1:7000"), "127.0.0.1:7000");
        assert_eq!(relay_host("relay.example#a"), "relay.example");
    }

    #[tokio::test]
    async fn the_clock_client_takes_the_sockets_tls_and_reads_a_relays_clock() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        // reqwest takes a preconfigured rustls config only of its own rustls version and fails
        // the build otherwise; the pool would then check no clock, so a version split shows here.
        let client = clock_client().unwrap();
        // And the client it builds asks a relay's NIP-11 for its clock: a relay 30 s ahead.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut ask = [0u8; 1024];
            let _ = socket.read(&mut ask).await;
            let reply = "HTTP/1.1 200 OK\r\nDate: Thu, 01 Jan 1970 00:01:00 GMT\r\n\
                         Content-Type: application/nostr+json\r\nContent-Length: 2\r\n\r\n{}";
            socket.write_all(reply.as_bytes()).await.unwrap();
        });
        let relay = format!("ws://127.0.0.1:{port}");
        let offset = clock::sample(&client, &relay, || 30_000).await;
        assert_eq!(offset, Some(30_500));
    }

    #[tokio::test]
    async fn a_replaced_relays_late_reports_never_reach_the_one_in_its_place() {
        // Neon: reports named a relay by its place, so the old relay 0's last "unusable" marked
        // the spare that took its place.
        let (reports, _reports_rx) = mpsc::unbounded_channel();
        let (heard, _heard_rx) = mpsc::unbounded_channel();
        let (clock, _clock_rx) = mpsc::unbounded_channel();
        let options = Options { check_clock: false, ..Options::default() };
        let mut pool = Pool::new([5; 16], Session::new(), &options, reports, heard, clock);
        pool.set_relays(&["ws://127.0.0.1:9/old".into()]);
        let old = pool.slots[0].id;
        pool.set_relays(&["ws://127.0.0.1:9/spare".into()]);
        assert!(!pool.on_report(old, FromRelay::Unusable("restricted: no".into())));
        assert!(!pool.on_report(old, FromRelay::Up));
        assert!(!pool.slots[0].unusable && !pool.slots[0].open);
        let spare = pool.slots[0].id;
        assert!(pool.on_report(spare, FromRelay::Up));
        assert!(pool.slots[0].open);
    }

    /// Session F109 (b): a storm of playheads spent a relay's cap, and the one free place then
    /// sent the oldest of them, 7 s stale, while the viewer's fresh seek waited behind the rest.
    /// Held under the cap, a newer playhead takes the place of the oldest waiting, the others
    /// go, and a line said between them keeps its turn.
    #[tokio::test]
    async fn a_newer_playhead_takes_the_place_of_older_ones_waiting_under_the_cap() {
        use crate::wire::{Cause, Ep, Playhead, Status, Up, VERSION};

        let (reports, _reports_rx) = mpsc::unbounded_channel();
        let (heard, _heard_rx) = mpsc::unbounded_channel();
        let (clock, _clock_rx) = mpsc::unbounded_channel();
        let options = Options { check_clock: false, ..Options::default() };
        let session = Session::new();
        let mut pool = Pool::new([5; 16], session.clone(), &options, reports, heard, clock);
        pool.set_relays(&["ws://127.0.0.1:9/a".into()]);
        let id = pool.slots[0].id;
        assert!(pool.on_report(id, FromRelay::Up));
        let mut ctr = 0;
        let mut body = |m: Message| {
            ctr += 1;
            Body {
                v: VERSION,
                from: session.pubkey(),
                mid: "a".into(),
                ctr,
                t: 0,
                st: Status::default(),
                m,
            }
        };
        let head = |seq: u64, pos: f64| {
            Message::Playhead(Playhead {
                seq,
                t: 0,
                pk: session.pubkey(),
                ep: Ep(4242, "9".into()),
                next: None,
                pos,
                play: false,
                cause: Cause::Pause,
                by: "a".into(),
                wseq: 0,
                carry: Vec::new(),
                up: Up::None,
                paused_by: None,
            })
        };
        // The storm fills the burst, and more of it waits.
        for seq in 0..CAP_BURST as u64 {
            pool.send(&body(head(seq, 60.0)));
        }
        let waiting = |pool: &Pool| -> Vec<String> {
            pool.slots[0].queue.iter().map(|q| q.0.id.to_hex()).collect()
        };
        assert!(waiting(&pool).is_empty(), "the burst fits");
        for seq in 12..16 {
            pool.send(&body(head(seq, 60.0)));
        }
        let line = pool.send(&body(Message::Chat { id: "c".into(), text: "hi".into() }));
        let seek = pool.send(&body(head(16, 60.083)));
        assert_eq!(waiting(&pool), [seek, line].concat(), "the seek in the oldest's place");
    }

    #[test]
    fn what_waits_for_a_relay_is_kept_for_a_while_and_only_so_much() {
        let mut unsent = Unsent::default();
        for n in 0..UNSENT_CAP + 2 {
            unsent.push(n, n as i64 * 1_000);
        }
        // The oldest two gave way; of the rest, those older than the limit are let go.
        let now = 3_000 + UNSENT_FOR_MS;
        assert_eq!(unsent.take(now), (4..UNSENT_CAP + 2).collect::<Vec<_>>());
        assert!(unsent.take(now).is_empty(), "sent once");
    }
}
