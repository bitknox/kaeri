//! An in-process room with scripted members, for tests and the apps' Fixtures builds: every state
//! on the board can be staged with no network. Testing builds only, never an app's release.
//!
//! Each scripted member runs the same [`Room`] as a real device and answers as one: it joins
//! with a Hello, answers sync requests, writes playheads, and gets ready for a wait on its own
//! unless it was told to load. A device joins the fake through [`crate::link::open`] with any of
//! [`FakeRoom::relays`]; any secret on those relays reaches a room, so New invite and Move to a new
//! room work too.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc, Mutex, PoisonError, Weak,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use tokio::sync::mpsc;

use crate::{
    link::{Heard, Link, Out, RelayState},
    room::Room,
    wire::{
        Body, Cause, Ep, Message, Mid, MovePayload, MoveTo, Playhead, Reaction, StateCode,
        Status, Up, VERSION,
    },
};

/// The clock the fake and the device share, in epoch milliseconds.
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

static NEXT: AtomicU64 = AtomicU64::new(1);

struct Net {
    /// Every fake relay url.
    relays: Vec<String>,
    /// Rooms by secret.
    buses: HashMap<[u8; 16], Arc<Bus>>,
    /// The relays the latest fake started, for new rooms: the fallback for a room started off
    /// any fake's runtime.
    latest: Option<Vec<String>>,
    /// The relays of the latest fake started on each runtime (each test's engine has its own):
    /// a room a device starts goes to its own test's fake, never to another test's.
    latest_by: HashMap<tokio::runtime::Id, Vec<String>>,
    /// The latest fake's clock, which every new bus takes. Process-wide: every fake today is
    /// given the same `now_ms`, so it leaks nothing; scope it like `latest_by` once one isn't.
    clock: Option<Clock>,
    /// Relays that answer nothing at all.
    dead: Vec<String>,
    /// The runtimes whose links say their relays as a real pool does: none up at first, then
    /// the ones that are (session F67). Per runtime, so one test's asking reaches no other.
    pool_like: std::collections::HashSet<tokio::runtime::Id>,
    /// Runtimes whose links refresh as a real pool does: every socket closes at once and opens
    /// again a moment later.
    refresh_like: std::collections::HashSet<tokio::runtime::Id>,
}

/// The runtime this runs on, when it runs on one: each test's engine has its own.
fn runtime() -> Option<tokio::runtime::Id> {
    tokio::runtime::Handle::try_current().ok().map(|h| h.id())
}

static NET: Mutex<Option<Net>> = Mutex::new(None);

fn net<T>(f: impl FnOnce(&mut Net) -> T) -> T {
    let mut net = NET.lock().unwrap_or_else(PoisonError::into_inner);
    let net = net.get_or_insert_with(|| Net {
        relays: Vec::new(),
        buses: HashMap::new(),
        latest: None,
        latest_by: HashMap::new(),
        clock: None,
        dead: Vec::new(),
        pool_like: std::collections::HashSet::new(),
        refresh_like: std::collections::HashSet::new(),
    });
    f(net)
}

/// The fake's relays, which new rooms use in place of the settings': the latest started on this
/// runtime (this test's), or the latest of all off any.
pub(crate) fn relays() -> Option<Vec<String>> {
    let here = runtime();
    net(|net| {
        here.and_then(|id| net.latest_by.get(&id).cloned()).or_else(|| net.latest.clone())
    })
}

/// A link to the room with `secret`, when `relays` names a fake relay.
pub(crate) fn open(
    secret: [u8; 16],
    relays: &[String],
) -> Option<Result<Link, crate::link::Unreachable>> {
    let bus = net(|net| {
        if !relays.iter().any(|r| net.relays.contains(r)) {
            return None;
        }
        if relays.iter().all(|r| net.dead.contains(r)) {
            return Some(None);
        }
        let clock = net.clock.clone()?;
        Some(Some(net.buses.entry(secret).or_insert_with(|| Bus::new(clock)).clone()))
    })?;
    Some(match bus {
        Some(bus) => Ok(bus.subscribe(secret, relays.to_vec())),
        None => Err(crate::link::Unreachable::NoRelay),
    })
}

/// A random-enough secret for a fake room: no crypto needed here.
fn fresh_secret() -> [u8; 16] {
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    let mut out = [0u8; 16];
    out[..8].copy_from_slice(&crate::mix(&n.to_string(), &t.to_string()).to_le_bytes());
    out[8..].copy_from_slice(&crate::mix(&t.to_string(), "kaeri-fake").to_le_bytes());
    out
}

/// A member the fake plays.
struct Scripted {
    mid: Mid,
    session: String,
    /// Its session key, which seals its pairwise payloads.
    keys: crate::keys::Session,
    room: Room,
    status: Status,
    status_at: i64,
    ctr: u64,
    /// Gets ready for a wait by itself.
    auto_ready: bool,
    /// Dropped: sends nothing.
    silent: bool,
    /// Answers no sync request (its answer lost, or a seat that can't): still here (F92).
    no_answers: bool,
}

struct Device {
    tx: mpsc::UnboundedSender<Heard>,
    mid: Option<Mid>,
    session: Option<String>,
}

#[derive(Default)]
struct BusState {
    devices: BTreeMap<u64, Device>,
    members: BTreeMap<String, Scripted>,
    /// Members relaunched afresh, whose old selves went quiet.
    relaunched: Vec<Mid>,
    /// How many times a device refreshed its relays.
    refreshes: u32,
    swallow_chat: bool,
    /// A device's own chat and reactions come back to it this late, ms; everyone else hears
    /// them at once (F59: "Couldn't send", then the late echo).
    own_echoes_late_ms: u64,
    relays: Vec<RelayState>,
    /// The room the last move went to, for a scripted member to go along.
    moved_to: Option<Arc<Bus>>,
    /// The status each Hello from a device carried, in order.
    hellos: Vec<Status>,
    /// The invite devices come by was replaced: no member hears them, and a device's sync ask
    /// meets only the rekey that replaced its key.
    replaced: bool,
    /// As `replaced`, but the device hears the rekeyer's Hello and then its Rekey (leaving the
    /// device out), both moments old: a join a moment after the press.
    replaced_just_now: bool,
    /// The scripted members' clocks run this far from the devices', ms: their bodies' `t` as
    /// the devices hear them.
    members_clock_ms: i64,
    /// The members' sync answers reach the devices this long after they were written, ms (a
    /// relay holding them while a joiner's sockets come up): held that long, as written. An
    /// answer is never older than the request it answers (session F92).
    answers_late_ms: i64,
    /// The members' playhead writes reach the devices this long after they were written, ms
    /// (a phone back from a freeze hears them together): their `t` as of then.
    writes_late_ms: i64,
    /// The members' playhead writes don't reach the devices (a seat in the background, its
    /// sockets closed): it learns them later, from what comes after.
    writes_unheard: bool,
    /// The devices are offline (session F54): what is said to them waits here, and comes when
    /// they are back as the relays' stored events do, newest first.
    offline: Option<Vec<Body>>,
    /// Writes meant to be heard together (session F25b): what is said to the devices waits here
    /// and goes to each in one go, back to back, so the engine takes it as one burst.
    together: Option<Vec<Body>>,
    /// The members' sync answers don't reach the devices (a joiner's relays dropped just as
    /// they answered it).
    answers_unheard: bool,
    /// The devices' Status bodies reach the members this long after they were sent, ms: a
    /// sender slow to put them out, its own room already moved on.
    statuses_late_ms: u64,
    /// The devices' sync answers reach the others this long after they were sent, ms, each on
    /// its own (F88b): two sent at once both come that much later, not one after the other.
    device_answers_late_ms: u64,
    /// The devices' Hellos reach the others this long after they were sent, ms: their join
    /// heard that much later than it was said (F88c).
    device_hellos_late_ms: u64,
    /// What the relays replay to a device as it comes, written before it came.
    replays: Vec<StaleReplay>,
    /// A room's last seconds as the relays replay them to a device as it comes, in the order
    /// they came on the R2 joins (session F81): see [`FakeRoom::replay_join_backlog`].
    join_backlog: Option<JoinBacklog>,
    /// Sync requests from newcomers the relays replay to a device as it comes, each written
    /// this long before, ms (session F88): see [`FakeRoom::replay_join_ask`].
    join_asks: Vec<i64>,
    /// The nonces of the newcomers' requests ([`FakeRoom::replay_join_ask`],
    /// [`FakeRoom::stranger_asks`]), and those a device answered.
    stranger_nonces: Vec<String>,
    stranger_answers: usize,
    /// How many sync requests the devices have sent.
    sync_asks: usize,
    /// The nonces of the scripted members' own sync requests ([`FakeRoom::member_asks_sync`]),
    /// by member, and how many answers the devices gave them (session F96).
    member_asks: Vec<(String, String)>,
    member_answers: HashMap<String, usize>,
    /// While the devices are offline, their playhead writes are lost: no member hears them and
    /// no relay echoes them (session F77: Android in Doze, its relays down).
    offline_writes_lost: bool,
    /// The nonce of the look replayed to a device ([`BusState::looked`]), and how many times a
    /// device answered it.
    look_nonce: Option<String>,
    look_answered: usize,
    /// How many sync answers the devices have sent, to anyone.
    device_answers: usize,
    /// A device coming next looked into the room by link just before (session F74): its link
    /// hears the room's answer to that look, the look's own request, and this member's
    /// heartbeats from the seconds before, as a relay coming up hands them over.
    looked_before: Option<String>,
    /// While the devices are offline, their playhead writes wait, as the pool keeps them for a
    /// relay, and go out this long after the devices are back, ms (F77b: relays reached in
    /// another order, so the members answer before they have them). `None`: heard at once.
    offline_writes_kept: Option<u64>,
    /// The writes kept so.
    kept: Vec<Body>,
}

/// A member's old answer to someone else's sync request, which the relays replay to a device as
/// it comes: see [`FakeRoom::replay_stale_answer`].
struct StaleReplay {
    name: String,
    /// How long before the device came it was written, ms.
    age_ms: i64,
    /// How far its playhead's place lies behind the room's place when it was written, s.
    behind: f64,
}

/// A sync request from a newcomer the room hasn't heard yet, written at `t`, and its nonce.
fn stranger_ask(t: i64) -> (Body, String) {
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let nonce = format!("{:016x}", crate::mix("stranger", &n.to_string()));
    let body = Body {
        v: VERSION,
        from: crate::keys::Session::new().pubkey(),
        mid: format!("{:016x}", crate::mix("newcomer", &n.to_string())),
        ctr: 1,
        t,
        st: Status::default(),
        m: Message::SyncReq { nonce: nonce.clone(), peek: false },
    };
    (body, nonce)
}

/// What [`FakeRoom::replay_join_backlog`] replays.
struct JoinBacklog {
    /// A member whose Hello, written `hello_ms` before the device came, is replayed.
    hello: String,
    hello_ms: i64,
    /// A member who never said Hello (the room's starter): its answers to someone else's sync
    /// request, one a second old and one `answer_ms` old, are replayed.
    answerer: String,
    answer_ms: i64,
}

impl BusState {
    /// The join backlog's bodies, as the relays gave them on R2: a second-old answer first,
    /// which ends a joiner's wait, then the older Hello and answer behind it.
    fn join_backlog(&mut self, now: i64) -> Vec<Body> {
        let Some(backlog) = self.join_backlog.as_ref() else { return Vec::new() };
        let (hello, hello_ms) = (backlog.hello.clone(), backlog.hello_ms);
        let (answerer, answer_ms) = (backlog.answerer.clone(), backlog.answer_ms);
        let offset = self.members_clock_ms;
        let mut out = Vec::new();
        let answer = |m: &mut Scripted, written: i64| {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let nonce = format!("{:016x}", crate::mix("someone else", &n.to_string()));
            let answer = m.room.sync_answer(&nonce, written);
            m.body(answer, written)
        };
        if let Some(m) = self.members.get_mut(&answerer) {
            out.push(answer(m, now - 1_000));
        }
        if let Some(m) = self.members.get_mut(&hello) {
            let said = Message::Hello {
                name: hello.clone(),
                app: "0.6".into(),
                caps: vec![],
                idpk: String::new(),
                idsig: String::new(),
            };
            out.push(m.body(said, now - hello_ms));
        }
        if let Some(m) = self.members.get_mut(&answerer) {
            out.push(answer(m, now - answer_ms));
        }
        for body in &mut out {
            body.t += offset;
        }
        out
    }

    /// The bodies the relays replay to a device coming now, oldest first: for each stale
    /// answer, a heartbeat its member wrote 10 s before it, then the answer itself.
    fn replayed(&self, now: i64) -> Vec<Body> {
        let mut out = Vec::new();
        let offset = self.members_clock_ms;
        for replay in &self.replays {
            let Some(m) = self.members.get(&replay.name) else { continue };
            let written = now - replay.age_ms;
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let nonce = format!("{:016x}", crate::mix("someone else", &n.to_string()));
            let mut answer = m.room.sync_answer(&nonce, written);
            if let Message::SyncAns { playhead: Some(head), now_pos, .. } = &mut answer {
                // The room had played on from where the answerer's run last stopped.
                let there = m.room.position(now).map(|p| p - replay.age_ms as f64 / 1000.0);
                *now_pos = there;
                head.pos = there.map_or(head.pos, |p| (p - replay.behind).max(0.0));
            }
            let body = |ctr: u64, t: i64, message: Message| Body {
                v: VERSION,
                from: m.session.clone(),
                mid: m.mid.clone(),
                ctr,
                t: t + offset,
                st: m.status.clone(),
                m: message,
            };
            out.push(body(1, written - 10_000, Message::Heartbeat));
            out.push(body(2, written, answer));
        }
        out
    }

    /// What a device that looked into the room just before hears as it comes (session F74):
    /// the answer to its look, written 0.5 s ago by a member since gone (with `name`'s view of
    /// the room); the look's own request, 0.6 s ago, from the look's throwaway member; then
    /// every member's heartbeats from 12, 8 and 5 s ago, all they have said before. Counted 0,
    /// so every live word after them is newer.
    fn looked(&mut self, now: i64) -> Vec<Body> {
        let Some(name) = self.looked_before.take() else { return Vec::new() };
        let Some(m) = self.members.get(&name) else { return Vec::new() };
        let offset = self.members_clock_ms;
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let nonce = format!("{:016x}", crate::mix("a look", &n.to_string()));
        let answer = m.room.sync_answer(&nonce, now - 500);
        let mut out = vec![Body {
            v: VERSION,
            from: format!("{:016x}", crate::mix("gone's session", &n.to_string())),
            mid: format!("{:016x}", crate::mix("gone", &n.to_string()))[..16].to_owned(),
            ctr: 0,
            t: now - 500 + offset,
            st: m.status.clone(),
            m: answer,
        }];
        self.look_nonce = Some(nonce.clone());
        out.push(Body {
            v: VERSION,
            from: format!("{:016x}", crate::mix("a look's session", &n.to_string())),
            mid: format!("{:016x}", crate::mix("a look's member", &n.to_string()))[..16]
                .to_owned(),
            ctr: 1,
            t: now - 600 + offset,
            st: Status::default(),
            m: Message::SyncReq { nonce, peek: true },
        });
        for m in self.members.values() {
            for ago in [12_000, 8_000, 5_000] {
                out.push(Body {
                    v: VERSION,
                    from: m.session.clone(),
                    mid: m.mid.clone(),
                    ctr: 0,
                    t: now - ago + offset,
                    st: m.status.clone(),
                    m: Message::Heartbeat,
                });
            }
        }
        out
    }
}

struct Bus {
    state: Mutex<BusState>,
    clock: Clock,
    /// The runtime the bus was made on: a test's engine and its fake share one, and each test
    /// has its own, while the fake's network is the whole process's (see
    /// [`FakeRoom::relays_down_everywhere`]).
    runtime: Option<tokio::runtime::Id>,
}

impl Bus {
    fn new(clock: Clock) -> Arc<Self> {
        let handle = tokio::runtime::Handle::try_current().ok();
        let runtime = handle.as_ref().map(tokio::runtime::Handle::id);
        let bus = Arc::new(Self { state: Mutex::new(BusState::default()), clock, runtime });
        let weak = Arc::downgrade(&bus);
        if let Some(handle) = handle {
            handle.spawn(heartbeats(weak));
        }
        bus
    }

    fn now(&self) -> i64 {
        (self.clock)()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BusState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn subscribe(self: &Arc<Self>, secret: [u8; 16], relays: Vec<String>) -> Link {
        let here = runtime();
        let like_a_pool = net(|net| here.is_some_and(|id| net.pool_like.contains(&id)));
        let refreshes = net(|net| here.is_some_and(|id| net.refresh_like.contains(&id)));
        let (tx, heard) = mpsc::unbounded_channel();
        let (out, mut rx) = mpsc::unbounded_channel::<Out>();
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        {
            let mut state = self.lock();
            if state.relays.is_empty() {
                state.relays = relays
                    .iter()
                    .map(|url| RelayState { url: url.clone(), healthy: true, rtt_ms: Some(40) })
                    .collect();
            }
            let _ = tx.send(Heard::Relays(state.relays.clone()));
            let up = state.relays.iter().filter(|r| r.healthy).count() as u32;
            // A pool says its count once before any socket is open: none.
            if like_a_pool {
                let _ = tx.send(Heard::Up { relays_up: 0 });
            }
            let _ = tx.send(Heard::Up { relays_up: up });
            let now = self.now();
            let mut backlog = state.join_backlog(now);
            // A newcomer's request, after the answer that ends the device's wait.
            let at = backlog.len().min(1);
            for (i, age_ms) in state.join_asks.clone().into_iter().enumerate() {
                let (body, nonce) = stranger_ask(now - age_ms + state.members_clock_ms);
                state.stranger_nonces.push(nonce);
                backlog.insert(at + i, body);
            }
            for body in backlog.into_iter().chain(state.replayed(now)) {
                let _ = tx.send(Heard::Body(Box::new(body)));
            }
            let now = self.now();
            for body in state.looked(now) {
                let _ = tx.send(Heard::Body(Box::new(body)));
            }
            state.devices.insert(id, Device { tx, mid: None, session: None });
        }
        let bus = Arc::clone(self);
        let spawned = tokio::runtime::Handle::try_current().map(|handle| {
            handle.spawn(async move {
                while let Some(out) = rx.recv().await {
                    match out {
                        Out::Body(body) => {
                            // A slow sender's answer comes late on its own (F88b): answers sent
                            // together, as the held ones a device answers on taking its place,
                            // each arrive that much later, not one after another (F88c: queued,
                            // the second came 3 s late, after the next device took its own
                            // place). A Status (F90) or Hello (F88c) comes late and what it
                            // sends after waits behind it.
                            let (statuses, answers, hellos) = {
                                let state = bus.lock();
                                (
                                    state.statuses_late_ms,
                                    state.device_answers_late_ms,
                                    state.device_hellos_late_ms,
                                )
                            };
                            let late = match body.m {
                                Message::Status => statuses,
                                Message::Hello { .. } => hellos,
                                _ => 0,
                            };
                            if matches!(body.m, Message::SyncAns { .. }) && answers > 0 {
                                let bus = Arc::clone(&bus);
                                tokio::spawn(async move {
                                    let late = std::time::Duration::from_millis(answers);
                                    tokio::time::sleep(late).await;
                                    bus.take_from_device(id, body);
                                });
                            } else {
                                if late > 0 {
                                    let late = std::time::Duration::from_millis(late);
                                    tokio::time::sleep(late).await;
                                }
                                bus.take_from_device(id, body);
                            }
                        }
                        Out::Flush(body) => {
                            bus.take_from_device(id, body);
                            if let Some(device) = bus.lock().devices.get(&id) {
                                let _ = device.tx.send(Heard::Flushed);
                            }
                        }
                        Out::Rekey(secret) => {
                            net(|net| net.buses.insert(secret, Arc::clone(&bus)));
                        }
                        Out::Refresh => {
                            bus.lock().refreshes += 1;
                            if !refreshes {
                                continue;
                            }
                            // A pool's refresh: every socket closes at once, and each opens again
                            // a moment later. What was sent meanwhile still goes.
                            let Some(tx) = bus.lock().devices.get(&id).map(|d| d.tx.clone())
                            else {
                                continue;
                            };
                            let relays = bus.lock().relays.clone();
                            let down = relays
                                .iter()
                                .map(|r| RelayState {
                                    healthy: false,
                                    rtt_ms: None,
                                    ..r.clone()
                                })
                                .collect();
                            let _ = tx.send(Heard::Relays(down));
                            let _ = tx.send(Heard::Up { relays_up: 0 });
                            let bus = Arc::clone(&bus);
                            tokio::spawn(async move {
                                tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                                let relays = bus.lock().relays.clone();
                                let up = relays.iter().filter(|r| r.healthy).count() as u32;
                                let _ = tx.send(Heard::Relays(relays));
                                let _ = tx.send(Heard::Up { relays_up: up });
                            });
                        }
                        Out::Relays(_) => {}
                    }
                }
                bus.lock().devices.remove(&id);
            })
        });
        drop(spawned);
        Link {
            out,
            heard,
            relays,
            session: Arc::new(crate::keys::Session::new()),
            room_id: crate::keys::RoomKeys::new(secret).room_id(),
            offset: Arc::default(),
        }
    }

    fn take_from_device(&self, id: u64, body: Body) {
        {
            let mut state = self.lock();
            if let Some(device) = state.devices.get_mut(&id) {
                device.mid = Some(body.mid.clone());
                device.session = Some(body.from.clone());
            }
            if matches!(body.m, Message::Hello { .. }) {
                state.hellos.push(body.st.clone());
            }
            if matches!(body.m, Message::SyncReq { .. }) {
                state.sync_asks += 1;
            }
            if let Message::SyncAns { nonce, .. } = &body.m
                && let Some(name) =
                    state.member_asks.iter().find(|(_, n)| n == nonce).map(|(m, _)| m.clone())
            {
                *state.member_answers.entry(name).or_default() += 1;
            }
            if let Message::SyncAns { nonce, .. } = &body.m
                && state.stranger_nonces.contains(nonce)
            {
                state.stranger_answers += 1;
            }
            if state.offline_writes_lost
                && state.offline.is_some()
                && matches!(body.m, Message::Playhead(_))
            {
                return;
            }
            if matches!(body.m, Message::SyncAns { .. }) {
                state.device_answers += 1;
            }
            if let Message::SyncAns { nonce, .. } = &body.m
                && state.look_nonce.as_ref() == Some(nonce)
            {
                state.look_answered += 1;
            }
            if state.offline_writes_kept.is_some()
                && state.offline.is_some()
                && matches!(body.m, Message::Playhead(_))
            {
                state.kept.push(body);
                return;
            }
            if state.replaced {
                if matches!(body.m, Message::SyncReq { .. })
                    && let Some(device) = state.devices.get(&id)
                {
                    let _ = device.tx.send(Heard::KeyReplaced);
                }
                return;
            }
            if state.replaced_just_now {
                if matches!(body.m, Message::SyncReq { .. })
                    && let Some(device) = state.devices.get(&id)
                {
                    let now = self.now();
                    let body = |ctr: u64, t: i64, m: Message| Body {
                        v: VERSION,
                        from: "a".repeat(64),
                        mid: "a1a1a1a1a1a1a1a1".into(),
                        ctr,
                        t,
                        st: Status::default(),
                        m,
                    };
                    let hello = Message::Hello {
                        name: "Ada".into(),
                        app: "0.6".into(),
                        caps: vec![],
                        idpk: String::new(),
                        idsig: String::new(),
                    };
                    let _ = device.tx.send(Heard::Body(Box::new(body(1, now - 1_000, hello))));
                    let rekey = Message::Rekey { seq: 1, to: Vec::new() };
                    let _ = device.tx.send(Heard::Body(Box::new(body(2, now - 500, rekey))));
                }
                return;
            }
            if state.swallow_chat && matches!(body.m, Message::Chat { .. }) {
                return;
            }
            let late = state.own_echoes_late_ms;
            if late > 0
                && state.offline.is_none()
                && matches!(body.m, Message::Chat { .. } | Message::React { .. })
                && let Some(device) = state.devices.get(&id)
            {
                let tx = device.tx.clone();
                let echo = body.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(late)).await;
                    let _ = tx.send(Heard::Body(Box::new(echo)));
                });
                drop(state);
                self.deliver_except(body, Some(id));
                return;
            }
            if matches!(body.m, Message::Leave)
                && let Some(device) = state.devices.get_mut(&id)
            {
                device.mid = None;
            }
        }
        self.deliver(body);
    }

    /// Hand `body` to every device as heard on the room's retired key, and to no member.
    fn to_devices_retired(&self, body: &Body) {
        for device in self.lock().devices.values() {
            let _ = device.tx.send(Heard::Retired(Box::new(body.clone())));
        }
    }

    /// Hand `body` to every device (its sender's echo included) and every scripted member, and
    /// whatever the members answer after it.
    fn deliver(&self, body: Body) {
        self.deliver_except(body, None);
    }

    /// [`Self::deliver`], with device `except` left out of the first body's delivery.
    fn deliver_except(&self, body: Body, mut except: Option<u64>) {
        let mut queue = vec![body];
        while let Some(body) = queue.pop() {
            let skip = except.take();
            let now = self.now();
            let mut state = self.lock();
            let scripted = state.members.values().any(|m| m.mid == body.mid);
            let mut heard = body.clone();
            if scripted {
                heard.t += state.members_clock_ms;
                if state.writes_late_ms > 0 && matches!(heard.m, Message::Playhead(_)) {
                    heard.t -= state.writes_late_ms;
                }
            }
            let unheard = scripted
                && ((state.writes_unheard && matches!(heard.m, Message::Playhead(_)))
                    || (state.answers_unheard && matches!(heard.m, Message::SyncAns { .. })));
            if let Some(backlog) = state.offline.as_mut() {
                if !unheard {
                    backlog.push(heard.clone());
                }
            } else if let Some(together) = state.together.as_mut() {
                if !unheard {
                    together.push(heard.clone());
                }
            } else if scripted
                && state.answers_late_ms > 0
                && matches!(heard.m, Message::SyncAns { .. })
            {
                // A relay holds the answer, as written, while the device's sockets come up.
                let late = std::time::Duration::from_millis(state.answers_late_ms as u64);
                let txs: Vec<_> = state
                    .devices
                    .iter()
                    .filter(|(id, _)| !unheard && Some(**id) != skip)
                    .map(|(_, device)| device.tx.clone())
                    .collect();
                let held = heard.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(late);
                    for tx in txs {
                        let _ = tx.send(Heard::Body(Box::new(held.clone())));
                    }
                });
            } else {
                for (_, device) in
                    state.devices.iter().filter(|(id, _)| !unheard && Some(**id) != skip)
                {
                    let _ = device.tx.send(Heard::Body(Box::new(heard.clone())));
                }
            }
            let mut answered_sync = false;
            let names: Vec<String> = state.members.keys().cloned().collect();
            for name in names {
                let member = state.members.get_mut(&name).expect("listed");
                if member.mid == body.mid || member.silent {
                    continue;
                }
                let happened = member.room.receive(body.clone(), now);
                for happening in happened {
                    match happening {
                        crate::Happening::SyncRequested { nonce, .. }
                            if !answered_sync && !member.no_answers =>
                        {
                            answered_sync = true;
                            let answer = member.room.sync_answer(&nonce, now);
                            queue.push(member.body(answer, now));
                        }
                        crate::Happening::Playhead { old, new } => {
                            let (old, new) = (old.as_deref(), *new);
                            let new_wait = old.is_none_or(|o| o.wseq != new.wseq);
                            if new_wait && member.auto_ready && member.status.s.player_open() {
                                member.status.ep = Some(new.ep.clone());
                                member.status.rdy = Some(new.wseq);
                                member.status.s = StateCode::Watching;
                                member.status.play = new.play;
                                member.touch(now);
                                queue.push(member.body(Message::Status, now));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    fn device_mid(&self, name_or_you: &str) -> Option<(Mid, String)> {
        let state = self.lock();
        if name_or_you == YOU {
            return state
                .devices
                .values()
                .find_map(|d| Some((d.mid.clone()?, d.session.clone().unwrap_or_default())));
        }
        state.members.get(name_or_you).map(|m| (m.mid.clone(), m.session.clone()))
    }
}

/// Every scripted member's kind of device, which its Hello says.
const KIND: &str = "computer";

/// Every 10 s each scripted member that isn't dropped says it's there.
async fn heartbeats(bus: Weak<Bus>) {
    loop {
        tokio::time::sleep(Duration::from_secs(10)).await;
        let Some(bus) = bus.upgrade() else { return };
        let now = bus.now();
        let bodies: Vec<Body> = {
            let mut state = bus.lock();
            state
                .members
                .values_mut()
                .filter(|m| !m.silent)
                .map(|m| m.body(Message::Heartbeat, now))
                .collect()
        };
        for body in bodies {
            bus.deliver(body);
        }
    }
}

impl Scripted {
    fn body(&mut self, m: Message, now: i64) -> Body {
        self.ctr += 1;
        let mut st = self.status.clone();
        st.age = (now - self.status_at).max(0) as u32;
        st.dg = [self.room.seq(), self.room.relays_seq(), self.room.epoch().0];
        Body {
            v: VERSION,
            from: self.session.clone(),
            mid: self.mid.clone(),
            ctr: self.ctr,
            t: now,
            st,
            m,
        }
    }

    fn touch(&mut self, now: i64) {
        self.status_at = now;
        self.room.set_status(self.status.clone(), now);
    }

    /// Ready for the room's current wait, watching its episode.
    fn watch(&mut self, now: i64) {
        let head = self.room.playhead().cloned();
        self.status.s = StateCode::Watching;
        self.status.ep = head.as_ref().map(|h| h.ep.clone());
        self.status.rdy = head.as_ref().map(|h| h.wseq);
        self.status.play = head.as_ref().is_some_and(|h| h.play);
        self.status.pos = self.room.position(now);
        self.status.rejoin = false;
        self.status.dw = false;
        self.status.bg = false;
        self.status.hb = 15;
        self.touch(now);
    }
}

/// The name the device goes by in [`FakeRoom`]'s member lists: "you".
pub const YOU: &str = "you";

/// A room with scripted members. Cheap to hold; dropping it leaves the room as it is.
pub struct FakeRoom {
    secret: [u8; 16],
    bus: Arc<Bus>,
    relays: Vec<String>,
    /// The runtime it was started on: its test's engine's.
    runtime: Option<tokio::runtime::Id>,
}

impl FakeRoom {
    /// A fresh room, empty, on three fake relays. New rooms this process starts go to the same
    /// fake relays from now on. Call inside a tokio runtime: the members' heartbeats run on it.
    pub fn start(clock: Clock) -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let relays: Vec<String> = ["one", "two", "three"]
            .iter()
            .map(|r| format!("ws://localhost/fake-{n}-relay-{r}.example"))
            .collect();
        let secret = fresh_secret();
        let bus = Bus::new(clock.clone());
        let runtime = runtime();
        net(|net| {
            net.relays.extend(relays.iter().cloned());
            net.latest = Some(relays.clone());
            if let Some(id) = runtime {
                net.latest_by.insert(id, relays.clone());
            }
            net.clock = Some(clock);
            net.buses.insert(secret, Arc::clone(&bus));
        });
        Self { secret, bus, relays, runtime }
    }

    pub fn secret(&self) -> [u8; 16] {
        self.secret
    }

    pub fn relays(&self) -> Vec<String> {
        self.relays.clone()
    }

    fn now(&self) -> i64 {
        self.bus.now()
    }

    /// Act as `name`, then send what it says.
    fn act(&self, name: &str, act: impl FnOnce(&mut Scripted, i64) -> Option<Message>) {
        let now = self.now();
        let body = {
            let mut state = self.bus.lock();
            let Some(member) = state.members.get_mut(name) else { return };
            let message = act(member, now);
            message.map(|m| member.body(m, now))
        };
        if let Some(body) = body {
            self.bus.deliver(body);
        }
    }

    /// `name` comes into the room, watching what it watches.
    pub fn add_member(&self, name: &str) {
        let now = self.now();
        let mid = fake_mid(name, NEXT.fetch_add(1, Ordering::Relaxed));
        let keys = crate::keys::Session::new();
        let session = keys.pubkey();
        let mut room = Room::new(&mid, name, &session, now);
        room.set_my_kind(KIND);
        // It knows the room as the others do.
        let answer = {
            let state = self.bus.lock();
            state.members.values().next().map(|m| m.room.sync_answer("fake", now))
        };
        if let Some(answer) = answer {
            let body = Body {
                v: VERSION,
                from: String::new(),
                mid: "fake-sync".into(),
                ctr: 0,
                t: now,
                st: Status::default(),
                m: answer,
            };
            room.asking("fake");
            room.receive(body, now);
        }
        let mut member = Scripted {
            mid,
            session,
            keys,
            room,
            status: Status::default(),
            status_at: now,
            ctr: 0,
            auto_ready: true,
            silent: false,
            no_answers: false,
        };
        member.watch(now);
        let hello = member.body(
            Message::Hello {
                name: name.to_owned(),
                app: "0.6".into(),
                caps: vec![format!("{}{KIND}", crate::wire::CAP_KIND)],
                idpk: String::new(),
                idsig: String::new(),
            },
            now,
        );
        self.bus.lock().members.insert(name.to_owned(), member);
        self.bus.deliver(hello);
    }

    /// `name` starts the room on `ep`, playing or waiting for Play for everyone, with `next` as
    /// Up next. Add the member first.
    pub fn member_starts(&self, name: &str, ep: Ep, next: Option<Ep>, play: bool) {
        self.act(name, |m, now| {
            let head = m.room.write(
                now,
                now,
                |h| {
                    h.play = play;
                    h.next = next;
                    h.cause = Cause::Episode;
                },
                Some(ep),
            )?;
            m.watch(now);
            Some(Message::Playhead(head))
        });
        // Its own status, ready for the wait it started.
        self.act(name, |_, _| Some(Message::Status));
    }

    /// `name` has the room playing `ep` from `at` seconds, as a room that has been watching for
    /// a while: no wait and no count before play. For scenes of a room past its start.
    pub fn member_started(&self, name: &str, ep: Ep, next: Option<Ep>, at: f64) {
        self.act(name, |m, now| {
            let head = m.room.write(
                now,
                now,
                |h| {
                    h.play = true;
                    h.next = next;
                    h.cause = Cause::Play;
                    h.pos = at;
                    h.wseq = 0;
                },
                Some(ep),
            )?;
            m.watch(now);
            Some(Message::Playhead(head))
        });
        self.act(name, |_, _| Some(Message::Status));
    }

    fn write(&self, name: &str, change: impl FnOnce(&mut Playhead)) {
        self.act(name, |m, now| m.room.write(now, now, change, None).map(Message::Playhead));
    }

    pub fn member_pauses(&self, name: &str) {
        self.write(name, |h| {
            h.play = false;
            h.cause = Cause::Pause;
        });
    }

    /// `name` pressed play (or pause) at the same moment as the room's last write: its write
    /// has the same seq and an earlier time, so it wins the tie everywhere.
    pub fn member_ties(&self, name: &str, play: bool) {
        self.act(name, |m, now| {
            let mut head = m.room.playhead()?.clone();
            head.play = play;
            head.cause = if play { Cause::Play } else { Cause::Pause };
            head.paused_by = (!play).then(|| m.mid.clone());
            head.by = m.mid.clone();
            head.pk = m.session.clone();
            head.t -= 1;
            m.room.apply(head.clone(), now);
            Some(Message::Playhead(head))
        });
    }

    /// `name` started Up next's count at the same moment as the room's last write, a quarter
    /// second on in its own place: the same change, tied, winning.
    pub fn member_ties_up_next(&self, name: &str) {
        self.act(name, |m, now| {
            let mut head = m.room.playhead()?.clone();
            let crate::wire::Up::Counting { from_pos } = head.up else { return None };
            head.up = crate::wire::Up::Counting { from_pos: from_pos + 0.26 };
            head.cause = Cause::UpNext;
            head.by = m.mid.clone();
            head.pk = m.session.clone();
            head.t -= 1;
            m.room.apply(head.clone(), now);
            Some(Message::Playhead(head))
        });
    }

    pub fn member_plays(&self, name: &str) {
        self.write(name, |h| {
            h.play = true;
            h.cause = Cause::Play;
        });
    }

    /// A seek to `to` seconds: the room waits for everyone to catch up.
    pub fn member_seeks(&self, name: &str, to: f64) {
        // Ready for its own wait in the playhead's own status, as the engine's write is: a
        // Status after it would leave a moment where the room waits for the seeker.
        self.act(name, |m, now| {
            let head = m.room.write(
                now,
                now,
                |h| {
                    h.pos = to;
                    h.cause = Cause::Seek;
                },
                None,
            )?;
            m.watch(now);
            Some(Message::Playhead(head))
        });
    }

    pub fn member_skips_opening(&self, name: &str, to: f64) {
        // Ready for its own wait in the playhead's own status, as the engine's write is: a
        // Status after it would leave a moment where the room waits for the seeker.
        self.act(name, |m, now| {
            let head = m.room.write(
                now,
                now,
                |h| {
                    h.pos = to;
                    h.cause = Cause::SkipOpening;
                },
                None,
            )?;
            m.watch(now);
            Some(Message::Playhead(head))
        });
    }

    /// Carry on without whoever the room waits for.
    pub fn member_carries_on(&self, name: &str) {
        self.act(name, |m, now| {
            let waited: Vec<Mid> = m.room.waited(now).into_iter().map(|w| w.mid).collect();
            let head = m.room.write(
                now,
                now,
                |h| {
                    h.play = true;
                    h.cause = Cause::CarryOn;
                    h.carry.extend(waited);
                },
                None,
            )?;
            Some(Message::Playhead(head))
        });
    }

    /// `name` carried on without someone this device never met (one who left before it came):
    /// as a joiner hears a carry-on from the room's recent history.
    pub fn member_carries_on_without_a_stranger(&self, name: &str) {
        self.act(name, |m, now| {
            let head = m.room.write(
                now,
                now,
                |h| {
                    h.play = true;
                    h.cause = Cause::CarryOn;
                    h.carry.push("5a5a5a5a5a5a5a5a".into());
                },
                None,
            )?;
            Some(Message::Playhead(head))
        });
    }

    /// The room's episode changes to `ep`.
    pub fn member_changes_episode(&self, name: &str, ep: Ep, next: Option<Ep>) {
        self.act(name, |m, now| {
            let head = m.room.write(
                now,
                now,
                |h| {
                    h.next = next;
                    h.cause = Cause::Episode;
                    h.pos = 0.0;
                },
                Some(ep),
            )?;
            m.watch(now);
            Some(Message::Playhead(head))
        });
        self.act(name, |_, _| Some(Message::Status));
    }

    /// `name`'s Up next count ended: it moves the room on to `ep`, as the engine does, from
    /// the room as it holds it (one that already moved there repeats the move a seq later).
    pub fn member_moves_on(&self, name: &str, ep: Ep, next: Option<Ep>) {
        self.act(name, |m, now| {
            let head = m.room.write(
                now,
                now,
                |h| {
                    h.cause = Cause::MoveOn;
                    h.pos = 0.0;
                    h.play = true;
                    h.up = crate::wire::Up::None;
                    h.next = next;
                },
                Some(ep),
            )?;
            m.watch(now);
            Some(Message::Playhead(head))
        });
    }

    /// `name`'s own Up next point came; once everyone's has, the count starts.
    pub fn member_reaches_up_next(&self, name: &str) {
        self.act(name, |m, now| {
            m.status.ue = true;
            m.touch(now);
            Some(Message::Status)
        });
    }

    /// Up next counts from the room's place, for everyone.
    pub fn member_counts_up_next(&self, name: &str) {
        self.act(name, |m, now| {
            let from_pos = m.room.position(now).unwrap_or(0.0);
            let head = m.room.write(
                now,
                now,
                |h| {
                    h.cause = Cause::UpNext;
                    h.up = Up::Counting { from_pos };
                },
                None,
            )?;
            Some(Message::Playhead(head))
        });
    }

    pub fn member_cancels_up_next(&self, name: &str) {
        self.write(name, |h| {
            h.cause = Cause::UpNextCancel;
            h.up = Up::Cancelled;
        });
    }

    fn set(&self, name: &str, change: impl FnOnce(&mut Status)) {
        self.act(name, |m, now| {
            change(&mut m.status);
            m.touch(now);
            Some(Message::Status)
        });
    }

    /// `name` has been opening the episode for `seconds`: the room waits for it until
    /// [`FakeRoom::member_ready`].
    pub fn member_loads(&self, name: &str, seconds: f64) {
        self.act(name, |m, now| {
            m.auto_ready = false;
            let ep = m.room.playhead().map(|h| h.ep.clone());
            m.status.s = StateCode::Loading;
            m.status.ep = ep;
            m.status.rdy = None;
            m.touch(now);
            m.status_at = now - (seconds * 1000.0) as i64;
            Some(Message::Status)
        });
    }

    /// `name`'s player is ready: it watches with the room.
    pub fn member_ready(&self, name: &str) {
        self.act(name, |m, now| {
            m.auto_ready = true;
            m.watch(now);
            Some(Message::Status)
        });
    }

    /// `name` has stalled for `seconds` mid-episode. In a room of 5 or fewer it holds the room.
    pub fn member_stalls(&self, name: &str, seconds: f64) {
        self.act(name, |m, now| {
            m.auto_ready = false;
            m.status.s = StateCode::Buffering;
            m.touch(now);
            m.status_at = now - (seconds * 1000.0) as i64;
            Some(Message::Status)
        });
        let small = self
            .bus
            .lock()
            .members
            .get(name)
            .is_some_and(|m| m.room.stall_may_wait(self.now()));
        if small {
            self.write(name, |h| h.cause = Cause::Stall);
        }
    }

    /// `name` is `seconds` behind the room.
    pub fn member_behind(&self, name: &str, seconds: f64) {
        self.act(name, |m, now| {
            m.watch(now);
            m.status.s = StateCode::Behind;
            m.status.pos = m.room.position(now).map(|p| (p - seconds).max(0.0));
            m.touch(now);
            Some(Message::Status)
        });
    }

    /// `name` is watching with the room again.
    pub fn member_watches(&self, name: &str) {
        self.member_ready(name);
    }

    /// `name` has another episode open.
    pub fn member_on_episode(&self, name: &str, ep: Ep) {
        self.set(name, |s| {
            s.s = StateCode::Watching;
            s.ep = Some(ep);
        });
    }

    pub fn member_chooses_source(&self, name: &str) {
        self.set(name, |s| s.s = StateCode::Choosing);
    }

    pub fn member_has_no_source(&self, name: &str) {
        self.set(name, |s| s.s = StateCode::NoSource);
    }

    pub fn member_closes_player(&self, name: &str) {
        self.set(name, |s| s.s = StateCode::PlayerClosed);
    }

    /// `name`'s app went to the background: Player closed, heartbeats every 30 s.
    pub fn member_backgrounds(&self, name: &str) {
        self.set(name, |s| {
            s.s = StateCode::PlayerClosed;
            s.bg = true;
            s.hb = 30;
        });
    }

    /// `name`'s device stops answering. Devices read Reconnecting at once (the fake moves their
    /// last word 41 s back), and Left after 3 minutes.
    /// `name` answers no sync request from now on, and is still there (F92).
    pub fn member_answers_none(&self, name: &str) {
        if let Some(m) = self.bus.lock().members.get_mut(name) {
            m.no_answers = true;
        }
    }

    /// `name`'s app is launched afresh (a new home): a new member joins under the same name and
    /// kind, and the script calls it `name` from now on. `old_lives`: the old one goes on too, as
    /// `{name} (before)` (two people with one name); else it went quiet 25 s before the join
    /// (0.6.1 E17).
    pub fn member_relaunches_fresh(&self, name: &str, old_lives: bool) {
        let mid = {
            let mut state = self.bus.lock();
            let Some(old) = state.members.remove(name) else { return };
            let mid = old.mid.clone();
            if old_lives {
                state.members.insert(format!("{name} (before)"), old);
            } else {
                state.relaunched.push(mid.clone());
            }
            mid
        };
        if !old_lives {
            for device in self.bus.lock().devices.values() {
                let _ = device.tx.send(Heard::Backdate { mid: mid.clone(), ms: 25_000 });
            }
        }
        self.add_member(name);
    }

    /// The old members [`FakeRoom::member_relaunches_fresh`] left quiet are silent past the Left
    /// timeout now.
    pub fn relaunched_go_past_left(&self) {
        let state = self.bus.lock();
        for mid in &state.relaunched {
            for device in state.devices.values() {
                let _ = device
                    .tx
                    .send(Heard::Backdate { mid: mid.clone(), ms: crate::room::LEFT_AFTER });
            }
        }
    }

    /// `name`'s device freezes: it sends nothing and readies for no wait, and the others still
    /// heard it lately (no Reconnecting yet). [`FakeRoom::member_returns`] thaws it.
    pub fn member_freezes(&self, name: &str) {
        let mut state = self.bus.lock();
        let Some(m) = state.members.get_mut(name) else { return };
        m.silent = true;
        m.auto_ready = false;
    }

    /// `name` went quiet `secs` ago and stays so: frozen, its last word backdated, short of
    /// Reconnecting while `secs` is under its limit.
    pub fn member_quiet_for(&self, name: &str, secs: f64) {
        let mut state = self.bus.lock();
        let Some(m) = state.members.get_mut(name) else { return };
        m.silent = true;
        m.auto_ready = false;
        let mid = m.mid.clone();
        for device in state.devices.values() {
            let _ = device
                .tx
                .send(Heard::Backdate { mid: mid.clone(), ms: (secs * 1000.0) as i64 });
        }
    }

    pub fn member_drops(&self, name: &str) {
        let mut state = self.bus.lock();
        let Some(m) = state.members.get_mut(name) else { return };
        m.silent = true;
        let mid = m.mid.clone();
        for device in state.devices.values() {
            let _ = device.tx.send(Heard::Backdate { mid: mid.clone(), ms: 41_000 });
        }
    }

    /// A heartbeat from `name` written `secs` ago reaches the devices only now, as a socket's
    /// own retries deliver one after a network gap.
    pub fn member_late_heartbeat(&self, name: &str, secs: f64) {
        let now = self.now();
        let body = {
            let mut state = self.bus.lock();
            let Some(member) = state.members.get_mut(name) else { return };
            member.body(Message::Heartbeat, now - (secs * 1000.0) as i64)
        };
        for device in self.bus.lock().devices.values() {
            let _ = device.tx.send(Heard::Body(Box::new(body.clone())));
        }
    }

    /// `name`'s device went silent long enough ago to be Left now (past [`crate::room::LEFT_AFTER`]),
    /// with no word: a member who died, or a ghost.
    pub fn member_dies(&self, name: &str) {
        let mut state = self.bus.lock();
        let Some(m) = state.members.get_mut(name) else { return };
        m.silent = true;
        let mid = m.mid.clone();
        for device in state.devices.values() {
            let _ = device.tx.send(Heard::Backdate {
                mid: mid.clone(),
                ms: crate::room::LEFT_AFTER + 1_000,
            });
        }
    }

    /// `name` comes back after a drop.
    /// `name` comes back to the room on its player, its Hello saying it isn't ready for the
    /// room's wait yet; the Status that would say it is never arrives (session F20). Later waits
    /// it readies for as before.
    pub fn member_rejoins_with_lost_status(&self, name: &str) {
        self.act(name, |m, now| {
            m.watch(now);
            m.status.rdy = None;
            Some(Message::Hello {
                name: name.to_owned(),
                app: "0.6".into(),
                caps: vec![],
                idpk: String::new(),
                idsig: String::new(),
            })
        });
    }

    /// `name` comes back after a drop or a freeze. Back, a device asks where the room is: it
    /// takes the newest playhead a member who stayed holds, so it readies for the room's wait
    /// now, not for one it missed.
    pub fn member_returns(&self, name: &str) {
        let now = self.now();
        let mut state = self.bus.lock();
        let latest = state
            .members
            .iter()
            .filter(|(other, o)| other.as_str() != name && !o.silent)
            .filter_map(|(_, o)| o.room.playhead().cloned())
            .max_by_key(|h| h.seq);
        if let Some(m) = state.members.get_mut(name) {
            m.silent = false;
            if let Some(head) = latest {
                m.room.apply(head, now);
            }
        }
        drop(state);
        self.act(name, |_, _| Some(Message::Status));
    }

    /// `name` says Hello again as `to`, as after changing its name in Settings. The script
    /// calls it `to` from now on.
    pub fn member_renames(&self, name: &str, to: &str) {
        self.act(name, |m, _| {
            m.room.rename_me(to);
            Some(Message::Hello {
                name: to.to_owned(),
                app: "0.6".into(),
                caps: vec![],
                idpk: String::new(),
                idsig: String::new(),
            })
        });
        let mut state = self.bus.lock();
        if let Some(member) = state.members.remove(name) {
            state.members.insert(to.to_owned(), member);
        }
    }

    pub fn member_says(&self, name: &str, text: &str) {
        let id = format!("c{}", NEXT.fetch_add(1, Ordering::Relaxed));
        self.act(name, |_, _| Some(Message::Chat { id, text: text.to_owned() }));
    }

    pub fn member_reacts(&self, name: &str, reaction: Reaction, at: f64) {
        let id = format!("r{}", NEXT.fetch_add(1, Ordering::Relaxed));
        self.act(name, |_, _| Some(Message::React { id, reaction, at }));
    }

    /// `name` says `text` on the room's retired key: a member still on it just after a rekey.
    pub fn member_says_on_retired_key(&self, name: &str, text: &str) {
        let now = self.now();
        let id = format!("c{}", NEXT.fetch_add(1, Ordering::Relaxed));
        let body = {
            let mut state = self.bus.lock();
            let Some(member) = state.members.get_mut(name) else { return };
            member.body(Message::Chat { id, text: text.to_owned() }, now)
        };
        self.bus.to_devices_retired(&body);
    }

    /// Someone with the old invite of a room whose key was retired joins by it: its Hello and
    /// sync ask reach the devices on the retired key, and no member here answers.
    pub fn newcomer_on_retired_key(&self, name: &str) {
        let now = self.now();
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let session = crate::keys::Session::new().pubkey();
        let body = |ctr: u64, m: Message| Body {
            v: VERSION,
            from: session.clone(),
            mid: format!("{:016x}", crate::mix(name, &n.to_string())),
            ctr,
            t: now,
            st: Status::default(),
            m,
        };
        let hello = Message::Hello {
            name: name.to_owned(),
            app: "0.6".into(),
            caps: vec![],
            idpk: String::new(),
            idsig: String::new(),
        };
        self.bus.to_devices_retired(&body(
            1,
            Message::SyncReq { nonce: "old".into(), peek: false },
        ));
        self.bus.to_devices_retired(&body(2, hello));
    }

    pub fn member_leaves(&self, name: &str) {
        self.act(name, |_, _| Some(Message::Leave));
        self.bus.lock().members.remove(name);
    }

    /// `name` makes a new invite: the room's key rotates and everyone present moves with it.
    pub fn member_new_invite(&self, name: &str) {
        let secret = fresh_secret();
        net(|net| net.buses.insert(secret, Arc::clone(&self.bus)));
        let devices: Vec<String> =
            self.bus.lock().devices.values().filter_map(|d| d.session.clone()).collect();
        self.act(name, |m, _| {
            let to = devices
                .iter()
                .filter_map(|pk| {
                    Some((
                        crate::keys::pk8(pk),
                        m.keys.seal_to(pk, base64url(&secret).as_bytes())?,
                    ))
                })
                .collect();
            let seq = m.room.epoch().0 + 1;
            Some(Message::Rekey { seq, to })
        });
    }

    /// `name` moves the room to a new one, taking `take` (member names, or [`YOU`] for the
    /// device). Returns the offer's id.
    pub fn member_moves(&self, name: &str, take: &[&str]) -> String {
        let id = format!("m{}", NEXT.fetch_add(1, Ordering::Relaxed));
        let secret = fresh_secret();
        let to: Vec<MoveTo> = take
            .iter()
            .filter_map(|who| self.bus.device_mid(who))
            .map(|(mid, session)| {
                let payload = {
                    let state = self.bus.lock();
                    let now = self.now();
                    state.members.get(name).and_then(|m| {
                        let head = m.room.playhead()?;
                        Some(MovePayload {
                            secret: base64url(&secret),
                            relays: self.relays.clone(),
                            by: name.to_owned(),
                            ep: head.ep.clone(),
                            now_pos: m.room.position(now).unwrap_or(0.0),
                            playing: m.room.playing(),
                        })
                    })
                };
                let plain = payload.map(|p| serde_json::to_vec(&p).unwrap_or_default());
                let sealed = {
                    let state = self.bus.lock();
                    state
                        .members
                        .get(name)
                        .zip(plain)
                        .and_then(|(m, plain)| m.keys.seal_to(&session, &plain))
                };
                MoveTo {
                    mid,
                    pk8: crate::keys::pk8(&session),
                    sealed: sealed.unwrap_or_default(),
                }
            })
            .collect();
        let to_send = to.clone();
        let (ep, playing) = {
            let state = self.bus.lock();
            let m = state.members.get(name);
            (
                m.and_then(|m| m.room.playhead().map(|h| (h.ep.clone(), h.next.clone()))),
                m.is_some_and(|m| m.room.playing()),
            )
        };
        self.act(name, |_, _| Some(Message::Move { id: id.clone(), to: to_send }));
        // The mover goes first: an ordinary Leave here, and the new room's first member there.
        self.member_leaves(name);
        let clock = self.bus.clock.clone();
        let new_bus = Bus::new(clock);
        net(|net| net.buses.insert(secret, Arc::clone(&new_bus)));
        let new = FakeRoom {
            secret,
            bus: Arc::clone(&new_bus),
            relays: self.relays.clone(),
            runtime: self.runtime,
        };
        new.add_member(name);
        if let Some((ep, next)) = ep {
            new.member_starts(name, ep, next, playing);
        }
        self.bus.lock().moved_to = Some(new_bus);
        id
    }

    /// `name`, ticked in a move, goes along (`go`) and leaves this room, or stays.
    pub fn member_answers_move(&self, name: &str, go: bool) {
        if go {
            self.member_leaves(name);
            let moved = self.bus.lock().moved_to.clone();
            if let Some(bus) = moved {
                let new = FakeRoom {
                    secret: [0; 16],
                    bus,
                    relays: self.relays.clone(),
                    runtime: self.runtime,
                };
                new.add_member(name);
            }
        }
    }

    /// Relay `i` stops answering here, or answers again.
    /// Links opened from now on say their relays as a real pool does: none up at first, then
    /// the ones that are, heard by a starter after its Hello (session F67).
    pub fn relays_open_like_a_pool(&self) {
        if let Some(id) = self.runtime {
            net(|net| net.pool_like.insert(id));
        }
    }

    /// Links opened from now on refresh as a real pool does (the app back in the foreground, a
    /// network path change): none up at once, then every relay again 400 ms on (0.6.1 A4, E22).
    pub fn relays_refresh_like_a_pool(&self) {
        if let Some(id) = self.runtime {
            net(|net| net.refresh_like.insert(id));
        }
    }

    /// How many times a device refreshed this room's relays.
    pub fn refreshes(&self) -> u32 {
        self.bus.lock().refreshes
    }

    /// Every relay of every room on this fake's network stops answering, or answers again: a
    /// room this device started has a bus of its own, out of [`FakeRoom::relay_down`]'s reach.
    /// Only this test's rooms, those made on its runtime: the network is the whole process's,
    /// and another test's room going silent read Reconnecting there (F74's tests and F67's lone
    /// starter, run side by side).
    pub fn relays_down_everywhere(&self, down: bool) {
        let ours = self.bus.runtime;
        let buses: Vec<Arc<Bus>> = net(|net| {
            net.buses
                .values()
                .filter(|bus| ours.is_some() && bus.runtime == ours)
                .cloned()
                .collect()
        });
        for bus in buses {
            let n = bus.lock().relays.len();
            for i in 0..n {
                bus.relay_down(i, down);
            }
        }
    }

    pub fn relay_down(&self, i: usize, down: bool) {
        self.bus.relay_down(i, down);
    }
}

impl Bus {
    fn relay_down(&self, i: usize, down: bool) {
        let mut state = self.lock();
        if let Some(relay) = state.relays.get_mut(i) {
            relay.healthy = !down;
            relay.rtt_ms = if down { None } else { Some(40) };
        }
        let relays = state.relays.clone();
        let up = relays.iter().filter(|r| r.healthy).count() as u32;
        for device in state.devices.values() {
            let _ = device.tx.send(Heard::Relays(relays.clone()));
            let _ = device.tx.send(Heard::Up { relays_up: up });
        }
    }
}

impl FakeRoom {
    /// Relay `i` refuses this device's events with `reason` (`rate-limited:`, `blocked:`).
    pub fn relay_refuses(&self, i: usize, reason: &str) {
        let _ = reason;
        self.relay_down(i, true);
    }

    /// The devices go offline (`true`), or come back (session F54): back, the relays answer
    /// again, and then hand over what was said meanwhile, newest first, as relays send stored
    /// events, sync answers written for someone else's ask among it.
    pub fn devices_offline(&self, offline: bool) {
        if offline {
            self.bus.lock().offline.get_or_insert_with(Vec::new);
            self.all_relays_down(true);
            return;
        }
        self.all_relays_down(false);
        // What the devices wrote meanwhile goes out now, or a while after (`offline_writes_kept`).
        let (kept, after) = {
            let mut state = self.bus.lock();
            (std::mem::take(&mut state.kept), state.offline_writes_kept.unwrap_or(0))
        };
        if !kept.is_empty() {
            let bus = Arc::clone(&self.bus);
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(after));
                for body in kept {
                    bus.deliver(body);
                }
            });
        }
        let mut backlog = self.bus.lock().offline.take().unwrap_or_default();
        backlog.sort_by_key(|b| std::cmp::Reverse(b.t));
        let devices: Vec<_> = self.bus.lock().devices.values().map(|d| d.tx.clone()).collect();
        // A few ms apart, as each relay's frames come: not one burst the engine takes at once.
        std::thread::spawn(move || {
            for body in backlog {
                for tx in &devices {
                    let _ = tx.send(Heard::Body(Box::new(body.clone())));
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        });
    }

    /// `name` asks the room where it is, as a member back from a gap does: another member
    /// answers.
    pub fn member_asks_sync(&self, name: &str) {
        let nonce = format!("ask-{}-{}", self.now(), NEXT.fetch_add(1, Ordering::Relaxed));
        self.bus.lock().member_asks.push((name.to_owned(), nonce.clone()));
        self.act(name, move |_, _| Some(Message::SyncReq { nonce, peek: false }));
    }

    /// How many answers the devices gave `name`'s own sync requests (session F96).
    pub fn member_was_answered(&self, name: &str) -> usize {
        self.bus.lock().member_answers.get(name).copied().unwrap_or(0)
    }

    /// Every relay down: the device reads Reconnecting.
    pub fn all_relays_down(&self, down: bool) {
        for i in 0..3 {
            self.relay_down(i, down);
        }
    }

    /// None of this room's relays answers a device that joins from now on: "Couldn't reach this
    /// room's relays".
    pub fn unreachable(&self, dead: bool) {
        net(|net| {
            net.dead.retain(|r| !self.relays.contains(r));
            if dead {
                net.dead.extend(self.relays.iter().cloned());
            }
        });
    }

    /// The device's own player is in `s`, begun `seconds` ago, on `ep` (the room's when `None`),
    /// `behind` seconds behind: for scenes of the device's own states.
    pub fn pose_you(
        &self,
        s: StateCode,
        seconds: f64,
        ep: Option<Ep>,
        behind: Option<f64>,
        ue: bool,
    ) {
        self.pose(s, seconds, ep, behind, ue, false);
    }

    /// [`FakeRoom::pose_you`], held: the device stays in `s` whatever its own player reports,
    /// until the next pose. For scenes of your own state, which the app's real player would
    /// otherwise overwrite as it opens.
    pub fn hold_you(&self, s: StateCode, seconds: f64, ep: Option<Ep>, behind: Option<f64>) {
        self.pose(s, seconds, ep, behind, false, true);
    }

    fn pose(
        &self,
        s: StateCode,
        seconds: f64,
        ep: Option<Ep>,
        behind: Option<f64>,
        ue: bool,
        hold: bool,
    ) {
        let state = self.bus.lock();
        for device in state.devices.values() {
            let _ = device.tx.send(Heard::Pose {
                s,
                ms_ago: (seconds * 1000.0) as i64,
                ep: ep.clone(),
                behind,
                ue,
                hold,
            });
        }
    }

    /// The room takes chat and sends it to no one: a send is never echoed.
    pub fn swallow_chat(&self, swallow: bool) {
        self.bus.lock().swallow_chat = swallow;
    }

    /// A device's own chat and reactions come back to it `ms` late (0: at once); the room hears
    /// them at once. Past 5 s the line reads "Couldn't send", then shows when its echo comes.
    pub fn own_echoes_late(&self, ms: u64) {
        self.bus.lock().own_echoes_late_ms = ms;
    }

    /// While the devices are offline, their playhead writes are lost (`true`): no member hears
    /// them and no relay echoes them.
    pub fn offline_writes_lost(&self, lost: bool) {
        self.bus.lock().offline_writes_lost = lost;
    }

    /// While the devices are offline their playhead writes wait for a relay, and go out
    /// `after_ms` after they are back (`Some`), as the pool keeps and then sends them: `None`,
    /// heard at once.
    pub fn offline_writes_kept(&self, after_ms: Option<u64>) {
        self.bus.lock().offline_writes_kept = after_ms;
    }

    /// The relays replay to the devices a Hello `name` wrote `secs` ago, before they came: one
    /// who has since left, as a replaced invite's room replays.
    pub fn replay_old_hello(&self, name: &str, secs: f64) {
        let now = self.now();
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let body = Body {
            v: VERSION,
            from: crate::keys::Session::new().pubkey(),
            mid: format!("{:016x}", crate::mix(name, &n.to_string())),
            ctr: 1,
            t: now - (secs * 1000.0) as i64,
            st: Status::default(),
            m: Message::Hello {
                name: name.to_owned(),
                app: "0.6".into(),
                caps: vec![],
                idpk: String::new(),
                idsig: String::new(),
            },
        };
        for device in self.bus.lock().devices.values() {
            let _ = device.tx.send(Heard::Body(Box::new(body.clone())));
        }
    }

    /// The members' playhead writes don't reach the devices while `on`.
    pub fn writes_unheard(&self, on: bool) {
        self.bus.lock().writes_unheard = on;
    }

    /// The members' playhead writes reach the devices `ms` after they were written.
    pub fn writes_late(&self, ms: i64) {
        self.bus.lock().writes_late_ms = ms;
    }

    /// `name` pauses and plays again at once: both heard together. Sent one by one, the engine
    /// could wake between the two and take them as two bursts, cueing the player twice (F25b's
    /// test failed 1 run in 20 on that).
    pub fn member_pauses_and_plays(&self, name: &str) {
        self.bus.lock().together = Some(Vec::new());
        self.member_pauses(name);
        self.member_plays(name);
        let state = &mut *self.bus.lock();
        let together = state.together.take().unwrap_or_default();
        for device in state.devices.values() {
            for body in &together {
                let _ = device.tx.send(Heard::Body(Box::new(body.clone())));
            }
        }
    }

    /// The members' sync answers reach the devices `ms` after they were written: a relay holds
    /// them that long.
    pub fn answers_late(&self, ms: i64) {
        self.bus.lock().answers_late_ms = ms;
    }

    /// The members' sync answers don't reach the devices while `on`: a joiner's relays
    /// dropped just as the room answered it.
    /// The devices' sync answers reach the others `ms` after they were sent (0: at once).
    pub fn device_answers_late(&self, ms: u64) {
        self.bus.lock().device_answers_late_ms = ms;
    }

    /// The devices' Hellos reach the others `ms` after they were sent (0: at once).
    pub fn device_hellos_late(&self, ms: u64) {
        self.bus.lock().device_hellos_late_ms = ms;
    }

    pub fn answers_unheard(&self, on: bool) {
        self.bus.lock().answers_unheard = on;
    }

    /// A device coming from now on hears, in its join backlog, a newcomer's sync request written
    /// `secs` before it came (session F88): another joiner a moment before it, or one long
    /// since answered.
    pub fn replay_join_ask(&self, secs: f64) {
        self.bus.lock().join_asks.push((secs * 1000.0) as i64);
    }

    /// A newcomer the room hasn't heard yet asks it where it is, now.
    pub fn stranger_asks(&self) {
        let now = self.now();
        let mut state = self.bus.lock();
        let (body, nonce) = stranger_ask(now + state.members_clock_ms);
        state.stranger_nonces.push(nonce);
        for device in state.devices.values() {
            let _ = device.tx.send(Heard::Body(Box::new(body.clone())));
        }
    }

    /// How many newcomers' requests ([`Self::replay_join_ask`], [`Self::stranger_asks`]) a
    /// device answered.
    pub fn stranger_answers(&self) -> usize {
        self.bus.lock().stranger_answers
    }

    /// How many sync answers the devices have sent in the room with `secret`, one a device
    /// started on these relays as much as this fake's own.
    pub fn device_answers_in(secret: [u8; 16]) -> usize {
        net(|net| net.buses.get(&secret).cloned()).map_or(0, |bus| bus.lock().device_answers)
    }

    /// A device coming from now on hears the room's last seconds replayed as on the R2 joins
    /// (session F81): first `answerer`'s answer to someone else's sync request, a second old,
    /// then `hello`'s Hello written `hello_secs` before it came and `answerer`'s older answer,
    /// written `answer_secs` before. `answerer` stands for the starter, who never says Hello.
    pub fn replay_join_backlog(
        &self,
        hello: &str,
        hello_secs: f64,
        answerer: &str,
        answer_secs: f64,
    ) {
        self.bus.lock().join_backlog = Some(JoinBacklog {
            hello: hello.to_owned(),
            hello_ms: (hello_secs * 1000.0) as i64,
            answerer: answerer.to_owned(),
            answer_ms: (answer_secs * 1000.0) as i64,
        });
    }

    /// The devices' Status bodies reach the members `ms` after they were sent (0: at once),
    /// and what a device sends after one waits behind it.
    pub fn statuses_late(&self, ms: u64) {
        self.bus.lock().statuses_late_ms = ms;
    }

    /// A device coming from now on hears, replayed by the relays, `name`'s answer to someone
    /// else's sync request written `secs` before it came (with a heartbeat `name` wrote 10 s
    /// before that). The answer's place is right; its playhead's lies `behind` seconds back,
    /// where the answerer's run last stopped.
    pub fn replay_stale_answer(&self, name: &str, secs: f64, behind: f64) {
        self.bus.lock().replays.push(StaleReplay {
            name: name.to_owned(),
            age_ms: (secs * 1000.0) as i64,
            behind,
        });
    }

    /// `name` answers someone else's sync request from an old view of the room, `behind`
    /// seconds back and paused, its wait not over: a phone back from minutes offline.
    pub fn member_answers_from_old_view(&self, name: &str, behind: f64) {
        let now = self.now();
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let nonce = format!("{:016x}", crate::mix("someone else", &n.to_string()));
        self.act(name, |m, now_| {
            let mut answer = m.room.sync_answer(&nonce, now_);
            if let Message::SyncAns { playhead, now_pos, playing_now, wait_over, .. } =
                &mut answer
            {
                let there = m.room.position(now).map(|p| (p - behind).max(0.0));
                *now_pos = there;
                *playing_now = false;
                *wait_over = false;
                if let (Some(head), Some(there)) = (playhead.as_mut(), there) {
                    head.pos = there;
                }
            }
            Some(answer)
        });
    }

    /// How many sync requests the devices have sent.
    /// The device that comes next looked into the room by link just before (session F74).
    pub fn replay_a_look_before_join(&self, name: &str) {
        self.bus.lock().looked_before = Some(name.to_owned());
    }

    /// How many times a device answered the look replayed to it ([`Self::replay_a_look_before_join`]).
    pub fn look_answered(&self) -> usize {
        self.bus.lock().look_answered
    }

    /// How many sync answers the devices have sent, to anyone.
    pub fn device_answers(&self) -> usize {
        self.bus.lock().device_answers
    }

    pub fn sync_asks(&self) -> usize {
        self.bus.lock().sync_asks
    }

    /// Where `name`'s room is now, by its own view.
    pub fn member_room_position(&self, name: &str) -> Option<f64> {
        let now = self.now();
        self.bus.lock().members.get(name).and_then(|m| m.room.position(now))
    }

    /// Whether `name`'s room plays, by the last write it heard (`None`: no write yet).
    pub fn member_room_playing(&self, name: &str) -> Option<bool> {
        self.bus.lock().members.get(name).and_then(|m| m.room.playhead().map(|h| h.play))
    }

    /// What `name`'s room reads for member `mid` now (`None`: not a member there).
    pub fn member_sees(&self, name: &str, mid: &str) -> Option<crate::Word> {
        let now = self.now();
        let state = self.bus.lock();
        let room = &state.members.get(name)?.room;
        room.member(mid).map(|m| room.word(m, now))
    }

    /// The name `name`'s room knows member `mid` by (`None`: not a member there).
    pub fn member_sees_name(&self, name: &str, mid: &str) -> Option<String> {
        self.bus.lock().members.get(name)?.room.member(mid).map(|m| m.name.clone())
    }

    /// The members' clocks run `ms` from the devices' (see `BusState::members_clock_ms`).
    pub fn members_clock(&self, ms: i64) {
        self.bus.lock().members_clock_ms = ms;
    }

    /// `name` reads Reconnecting on the devices at once, but keeps talking.
    pub fn member_seems_gone(&self, name: &str) {
        let state = self.bus.lock();
        let Some(m) = state.members.get(name) else { return };
        for device in state.devices.values() {
            let _ = device.tx.send(Heard::Backdate { mid: m.mid.clone(), ms: 41_000 });
        }
    }

    /// The members stop hearing this device: its last word is 41 s old in their rooms, the
    /// mirror of [`FakeRoom::member_seems_gone`]. A wait open for it ends at their next
    /// [`FakeRoom::tick`] (session F113).
    pub fn device_seems_gone(&self) {
        let Some((mid, _)) = self.bus.device_mid(YOU) else { return };
        for m in self.bus.lock().members.values_mut() {
            m.room.backdate(&mid, 41_000);
        }
    }

    /// The invite was replaced a moment ago: see `BusState::replaced_just_now`.
    pub fn invite_replaced_just_now(&self, on: bool) {
        self.bus.lock().replaced_just_now = on;
    }

    /// The invite devices come by was replaced by a new one (see `BusState::replaced`).
    pub fn invite_replaced(&self, replaced: bool) {
        self.bus.lock().replaced = replaced;
    }

    /// The status the device's last Hello carried.
    pub fn last_hello(&self) -> Option<Status> {
        self.bus.lock().hellos.last().cloned()
    }

    /// The device's member id, once it said Hello.
    pub fn you(&self) -> Option<Mid> {
        self.bus.device_mid(YOU).map(|(mid, _)| mid)
    }

    /// The scripted members' names.
    pub fn names(&self) -> Vec<String> {
        self.bus.lock().members.keys().cloned().collect()
    }

    /// Where the room is, as the first scripted member sees it.
    pub fn position(&self) -> Option<f64> {
        let now = self.now();
        self.bus.lock().members.values().next().and_then(|m| m.room.position(now))
    }

    /// The room plays, as the first scripted member sees it.
    pub fn playing(&self) -> bool {
        self.bus.lock().members.values().next().is_some_and(|m| m.room.playing())
    }

    /// Settle every member's room on the clock (the count before play, Up next).
    pub fn tick(&self) {
        let now = self.now();
        for m in self.bus.lock().members.values_mut() {
            m.room.settle(now);
        }
    }
}

fn base64url(bytes: &[u8]) -> String {
    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..=chunk.len() {
            out.push(char::from(B64[((n >> (18 - 6 * i)) & 63) as usize]));
        }
    }
    out
}

/// A scripted member's id: its join counter first, then a hash. A device's room lists members by
/// join time and breaks ties on the id, and the fake adds its members back to back, often in one
/// millisecond: with the counter first, they keep the order the scene added them (Mika, then Ren),
/// rather than one a hash picks per run.
fn fake_mid(name: &str, n: u64) -> String {
    format!("{:04x}{:012x}", n & 0xffff, crate::mix(name, &n.to_string()) & 0xffff_ffff_ffff)
}

#[cfg(test)]
#[path = "fake/order_tests.rs"]
mod order_tests;

#[cfg(test)]
#[path = "fake/iso_tests.rs"]
mod iso_tests;

#[cfg(test)]
#[path = "fake/late_tests.rs"]
mod late_tests;
