//! Applying other devices' ops, the projection they leave, and compaction.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{OptionalExtension, Transaction, params};

use super::{
    Applied, Effect, LeadCandidate, Op, OpBody, ReceivedWatch, Stamp, Store, SyncNote,
    VersionVector, lead_device, log,
    op::{self, kinds},
};
use crate::Result;

/// Whether `(stamp, device)` beats what the register holds.
pub(crate) fn beats(
    tx: &Transaction<'_>,
    kind: &str,
    key: &str,
    stamp: Stamp,
    device: &str,
) -> rusqlite::Result<bool> {
    let held: Option<(i64, String)> = tx
        .query_row(
            "SELECT stamp, device FROM sync_reg WHERE kind = ?1 AND key = ?2",
            [kind, key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(held.is_none_or(|(s, d)| (stamp, device) > (s as u64, d.as_str())))
}

pub(crate) fn set_reg(
    tx: &Transaction<'_>,
    kind: &str,
    key: &str,
    stamp: Stamp,
    device: &str,
    value: Option<&str>,
) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO sync_reg (kind, key, stamp, device, value) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(kind, key) DO UPDATE SET
            stamp = excluded.stamp, device = excluded.device, value = excluded.value",
        params![kind, key, stamp as i64, device, value],
    )?;
    Ok(())
}

/// The effective stamp of an event, for those recorded before sync was on.
const EFFECTIVE: &str = "COALESCE(stamp, at * 65536000)";

/// Rebuild a title's projection from its events: the resume point is the newest event by stamp
/// (a tracker's adopted count never is, unless it is all there is), and hidden is whether the
/// title was hidden after its newest watch.
pub(crate) fn refresh_title(tx: &Transaction<'_>, anilist_id: u32) -> rusqlite::Result<()> {
    let done: u32 = tx.query_row(
        &format!(
            "SELECT COUNT(DISTINCT episode) FROM watch_event WHERE anilist_id = ?1 AND {}",
            crate::history::FINISHED
        ),
        [anilist_id],
        |r| r.get(0),
    )?;
    let newest: Option<(String, f64, Option<f64>, i64, i64)> = tx
        .query_row(
            &format!(
                "SELECT episode, position_secs, duration_secs, at, {EFFECTIVE} FROM watch_event
                  WHERE anilist_id = ?1
                  ORDER BY (provider_id IS 'tracker'), {EFFECTIVE} DESC, CAST(episode AS REAL) DESC,
                          COALESCE(uid, '') DESC
                  LIMIT 1"
            ),
            [anilist_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((episode, position, duration, at, _)) = newest else {
        tx.execute("DELETE FROM watch_progress WHERE anilist_id = ?1", [anilist_id])?;
        return Ok(());
    };
    // Updated-at is the newest event's, whichever kind: the rail orders by it.
    let updated: i64 = tx.query_row(
        &format!("SELECT MAX({EFFECTIVE}) / 65536000 FROM watch_event WHERE anilist_id = ?1"),
        [anilist_id],
        |r| r.get(0),
    )?;
    let newest_watch: i64 = tx.query_row(
        &format!(
            "SELECT COALESCE(MAX({EFFECTIVE}), 0) FROM watch_event
              WHERE anilist_id = ?1 AND provider_id IS NOT 'tracker'"
        ),
        [anilist_id],
        |r| r.get(0),
    )?;
    let hidden: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sync_reg WHERE kind = 'hide' AND key = ?1
                         AND value IS NOT NULL AND stamp > ?2)",
        params![anilist_id.to_string(), newest_watch],
        |r| r.get(0),
    )?;
    let _ = at;
    tx.execute(
        "INSERT INTO watch_progress
           (anilist_id, last_episode, last_position, last_duration, episodes_done, updated_at, hidden)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(anilist_id) DO UPDATE SET
            last_episode = excluded.last_episode, last_position = excluded.last_position,
            last_duration = excluded.last_duration, episodes_done = excluded.episodes_done,
            updated_at = excluded.updated_at, hidden = excluded.hidden",
        params![anilist_id, episode, position, duration, done, updated, hidden],
    )?;
    Ok(())
}

/// Whether sync is on, read in the transaction that is about to write.
pub(crate) fn is_on(tx: &rusqlite::Connection) -> rusqlite::Result<bool> {
    Ok(log::device(tx)?.is_some())
}

/// A device: id, name, public key, removed.
pub type PeerRow = (String, Option<String>, Option<String>, bool);

impl Store {
    /// A watch recorded here (row `rowid`): its op, its id and stamp, and the projection. `false`
    /// when sync is off, and the caller keeps its own projection.
    pub(crate) fn sync_local_watch(
        &self,
        tx: &Transaction<'_>,
        rowid: i64,
        event: &crate::WatchEvent,
        queued_for: Vec<String>,
    ) -> Result<bool> {
        let body = OpBody::Watch {
            anilist_id: event.anilist_id.get(),
            episode: event.episode.clone(),
            position_secs: event.position_secs,
            duration_secs: event.duration_secs,
            watched_secs: event.watched_secs,
            provider_id: event.provider_id.clone(),
            translation: event.translation.map(|t| t.as_str().to_owned()),
            completed: event.completed,
            at: event.at,
            queued_for,
            seen_unwatch: if event.completed {
                tx.query_row(
                    "SELECT stamp FROM sync_unwatch WHERE anilist_id = ?1 AND episode = ?2",
                    params![event.anilist_id.get(), event.episode],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?
                .unwrap_or(0) as u64
            } else {
                0
            },
        };
        let Some(op) = self.emit(tx, body)? else { return Ok(false) };
        tx.execute(
            "UPDATE watch_event SET uid = ?2, stamp = ?3 WHERE id = ?1",
            params![rowid, format!("{}:{}", op.device, op.seq), op.stamp as i64],
        )?;
        refresh_title(tx, event.anilist_id.get())?;
        Ok(true)
    }

    /// A device joined the group, with its public key.
    pub fn sync_device_add(&self, device: &str, name: &str, pubkey: &str) -> Result<()> {
        self.local_device_op(OpBody::DeviceAdd {
            device: device.to_owned(),
            name: name.to_owned(),
            pubkey: pubkey.to_owned(),
        })
    }

    /// A device was removed from the group. Wins over any later add of the same device.
    pub fn sync_device_remove(&self, device: &str) -> Result<()> {
        self.local_device_op(OpBody::DeviceRemove { device: device.to_owned() })
    }

    fn local_device_op(&self, body: OpBody) -> Result<()> {
        let now = self.sync.wall_ms() / 1000;
        self.with_personal_tx(|tx| {
            if let Some(op) = self.emit(tx, body)? {
                apply_one(
                    tx,
                    &op,
                    now,
                    &mut Applied::default(),
                    &mut BTreeSet::new(),
                    &mut BTreeSet::new(),
                )?;
            }
            Ok(())
        })
    }

    /// The group's devices as the log has them: `(device, name, public key, removed)`.
    pub fn sync_peers(&self) -> Result<Vec<PeerRow>> {
        self.with_personal(|c| {
            let mut stmt = c.prepare(
                "SELECT device, name, pubkey, removed FROM sync_peer ORDER BY device",
            )?;
            Ok(stmt
                .query_map([], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0))
                })?
                .collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Of `ids`, the titles another device of the group played last, at or after `since` (Unix
    /// seconds): that device's name, by title. The play is the one the resume point comes from
    /// (see `refresh_title`); a count adopted from a tracker was played nowhere. Empty with sync
    /// off, and a title this device played last is left out.
    pub fn sync_last_devices(&self, ids: &[u32], since: i64) -> Result<BTreeMap<u32, String>> {
        self.with_personal(|c| {
            let mut out = BTreeMap::new();
            let Some(me) = log::device(c)? else { return Ok(out) };
            let mut newest = c.prepare(&format!(
                "SELECT uid, provider_id IS 'tracker', at FROM watch_event
                  WHERE anilist_id = ?1
                  ORDER BY (provider_id IS 'tracker'), {EFFECTIVE} DESC, CAST(episode AS REAL) DESC,
                          COALESCE(uid, '') DESC
                  LIMIT 1"
            ))?;
            let mut name =
                c.prepare("SELECT name FROM sync_peer WHERE device = ?1 AND removed = 0")?;
            for &id in ids {
                let row: Option<(Option<String>, bool, i64)> = newest
                    .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                    .optional()?;
                let Some((Some(uid), false, at)) = row else { continue };
                // An event's id is `device:seq`.
                let Some((device, _)) = uid.rsplit_once(':') else { continue };
                if device == me || at < since {
                    continue;
                }
                let named: Option<Option<String>> =
                    name.query_row([device], |r| r.get(0)).optional()?;
                if let Some(named) = named.flatten().filter(|n| !n.trim().is_empty()) {
                    out.insert(id, named);
                }
            }
            Ok(out)
        })
    }

    /// A kept-watch note, as a pass through the folder would leave one: for a fixture build
    /// that shows the note without a second device writing it.
    pub fn sync_fixture_note(
        &self,
        anilist_id: u32,
        episode: &str,
        unwatch_device: &str,
        watch_device: &str,
        at: i64,
    ) -> Result<()> {
        self.with_personal_tx(|tx| {
            note(
                tx,
                &mut Applied::default(),
                anilist_id,
                episode,
                unwatch_device,
                watch_device,
                at,
            )?;
            Ok(())
        })
    }

    /// The devices as the lead rule sees them.
    /// An id no device writes under any more counts as removed: it never leads.
    pub fn sync_lead_candidates(&self) -> Result<Vec<LeadCandidate>> {
        self.with_personal(|c| {
            let retired = retired(c)?;
            let mut stmt =
                c.prepare("SELECT device, trackers, last_seen, removed FROM sync_peer")?;
            Ok(stmt
                .query_map([], |r| {
                    let trackers: String = r.get(1)?;
                    let device: String = r.get(0)?;
                    Ok(LeadCandidate {
                        removed: r.get::<_, i64>(3)? != 0 || retired.contains(&device),
                        device,
                        trackers: serde_json::from_str(&trackers).unwrap_or_default(),
                        last_seen: r.get(2)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?)
        })
    }

    /// The ids no device writes under any more, for Devices to leave out: see [`retired`].
    pub fn sync_retired_ids(&self) -> Result<BTreeSet<String>> {
        self.with_personal(|c| Ok(retired(c)?))
    }

    /// Say which trackers this device is signed in to, so the others can work out the lead.
    pub fn sync_set_my_trackers(&self, trackers: &[String]) -> Result<()> {
        let Some(me) = self.sync_device()? else { return Ok(()) };
        let json = serde_json::to_string(trackers)
            .map_err(|source| crate::StoreError::Encode { what: "trackers", source })?;
        if self.sync_reg_value(kinds::DEVICE_TRACKERS, &me)?.as_deref() == Some(json.as_str()) {
            return Ok(());
        }
        self.sync_register(kinds::DEVICE_TRACKERS, &me, Some(&json), None)
    }

    /// Say what this device keeps for the cloud (the engine's JSON), so the others can show it and
    /// know what they can ask it for. Written only when it changed.
    pub fn sync_set_my_cloud(&self, json: &str) -> Result<()> {
        let Some(me) = self.sync_device()? else { return Ok(()) };
        if self.sync_reg_value(kinds::DEVICE_CLOUD, &me)?.as_deref() == Some(json) {
            return Ok(());
        }
        self.sync_register(kinds::DEVICE_CLOUD, &me, Some(json), None)
    }

    /// Rename this device in the group: the name every device lists it under, kept as the
    /// `device_name` register so the latest rename wins wherever it arrives.
    pub fn sync_rename_me(&self, name: &str) -> Result<()> {
        let Some(me) = self.sync_device()? else { return Ok(()) };
        if self.sync_reg_value(kinds::DEVICE_NAME, &me)?.as_deref() == Some(name) {
            return Ok(());
        }
        self.sync_register(kinds::DEVICE_NAME, &me, Some(name), None)?;
        self.with_personal(|c| {
            c.execute("UPDATE sync_peer SET name = ?2 WHERE device = ?1", params![me, name])?;
            Ok(())
        })
    }

    /// Set a register about this device (its kind, its remote's key) when it changed.
    pub fn sync_set_mine(&self, kind: &str, value: &str) -> Result<()> {
        let Some(me) = self.sync_device()? else { return Ok(()) };
        if self.sync_reg_value(kind, &me)?.as_deref() == Some(value) {
            return Ok(());
        }
        self.sync_register(kind, &me, Some(value), None)
    }

    /// Whether the group holds back from `device`: its Sync switch is off.
    pub fn sync_device_paused(&self, device: &str) -> bool {
        self.sync_reg_value(kinds::DEVICE_SYNC, device).ok().flatten().as_deref() == Some("off")
    }

    /// Of the watches that arrived, the `(tracker, title)` pairs this device must fill: a tracker
    /// the watching device was not queued for, that this device is signed in to, that no device
    /// has reached the episode on, and whose lead (see [`lead_device`]) is this device. Anything
    /// else is somebody else's to send, or already sent.
    pub fn sync_tracker_gaps(
        &self,
        my_trackers: &[String],
        watches: &[ReceivedWatch],
        now: i64,
    ) -> Result<Vec<(String, u32)>> {
        let Some(me) = self.sync_device()? else { return Ok(Vec::new()) };
        // This device knows its own trackers first-hand, and is always present.
        let mut devices = self.sync_lead_candidates()?;
        devices.retain(|d| d.device != me);
        devices.push(LeadCandidate {
            device: me.clone(),
            trackers: my_trackers.to_vec(),
            last_seen: Some(now),
            removed: false,
        });
        let mut out = Vec::new();
        for tracker in my_trackers {
            if lead_device(tracker, &me, &devices, now) != Some(me.as_str()) {
                continue;
            }
            for watch in watches {
                if watch.queued_for.iter().any(|t| t == tracker) {
                    continue;
                }
                let reached = watch.episode.parse::<u32>().ok();
                let marked = self.sync_tracker_mark_for(tracker, watch.anilist_id)?;
                if matches!((marked, reached), (Some(m), Some(e)) if m >= e) {
                    continue;
                }
                let pair = (tracker.clone(), watch.anilist_id);
                if !out.contains(&pair) {
                    out.push(pair);
                }
            }
        }
        Ok(out)
    }

    /// A tracker's count adopted while sync is on: one op, and an event for every episode up to
    /// it (ids named by the op), so that every device holds the same events and an unwatch can
    /// name them. Returns how many episodes were newly marked, as the plain path does.
    pub(crate) fn adopt_synced(
        &self,
        tx: &Transaction<'_>,
        _device: &str,
        anilist_id: kaeri_core::ids::AnilistId,
        upto: u32,
        at: i64,
    ) -> Result<u32> {
        let id = anilist_id.get();
        let newly: u32 = tx.query_row(
            &format!(
                "WITH RECURSIVE series(n) AS (
                     SELECT 1 UNION ALL SELECT n + 1 FROM series WHERE n < ?2
                 )
                 SELECT COUNT(*) FROM series WHERE NOT EXISTS (
                     SELECT 1 FROM watch_event
                      WHERE anilist_id = ?1 AND episode = CAST(n AS TEXT) AND {})",
                crate::history::FINISHED
            ),
            params![id, upto],
            |r| r.get(0),
        )?;
        let Some(op) = self.emit(tx, OpBody::Adopt { anilist_id: id, upto, at })? else {
            return Ok(0);
        };
        insert_adopted(tx, id, upto, at, op.stamp, &format!("a:{}:{}", op.device, op.seq))?;
        refresh_title(tx, id)?;
        Ok(newly)
    }

    /// The ids of an episode's events, for naming them in an unwatch.
    pub(crate) fn sync_event_uids(
        tx: &Transaction<'_>,
        anilist_id: u32,
        episode: &str,
        completed_only: bool,
    ) -> rusqlite::Result<Vec<String>> {
        let mut stmt = tx.prepare(&format!(
            "SELECT uid FROM watch_event WHERE anilist_id = ?1 AND episode = ?2
               AND uid IS NOT NULL {}",
            if completed_only { "AND completed = 1" } else { "" }
        ))?;
        let uids = stmt
            .query_map(params![anilist_id, episode], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        twins::with_twins(tx, uids)
    }

    /// An unwatch made here, after its deletes: the op, and tombstones so that a relayed copy of
    /// an event removed here is not put back.
    pub(crate) fn sync_local_unwatch(
        &self,
        tx: &Transaction<'_>,
        anilist_id: u32,
        episode: &str,
        removes: Vec<String>,
    ) -> Result<()> {
        let body = OpBody::Unwatch {
            anilist_id,
            episode: episode.to_owned(),
            removes: removes.clone(),
        };
        let Some(op) = self.emit(tx, body)? else { return Ok(()) };
        for uid in &removes {
            tx.execute(
                "INSERT OR IGNORE INTO sync_tomb (uid, stamp) VALUES (?1, ?2)",
                params![uid, op.stamp as i64],
            )?;
            twins::unplay(tx, twins::Plays::Watch, uid, &anilist_id.to_string(), episode)?;
        }
        tx.execute(
            "INSERT INTO sync_unwatch (anilist_id, episode, stamp, device) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(anilist_id, episode) DO UPDATE SET stamp = excluded.stamp,
                device = excluded.device",
            params![anilist_id, episode, op.stamp as i64, op.device],
        )?;
        Ok(())
    }

    /// Apply ops from other devices, in one transaction. Idempotent and order-independent across
    /// devices; ops of one device apply in number order, and one that skips a number waits.
    pub fn apply_ops(&self, mut ops: Vec<Op>) -> Result<Applied> {
        ops.sort_by(|a, b| (&a.device, a.seq).cmp(&(&b.device, b.seq)));
        let now_secs = self.sync.wall_ms() / 1000;
        let mut report = self.with_personal_tx(|tx| {
            if !is_on(tx)? {
                return Err(crate::StoreError::Missing("sync is turned on".into()));
            }
            let mut report = Applied::default();
            let mut have: BTreeMap<String, u64> = BTreeMap::new();
            let mut titles: BTreeSet<u32> = BTreeSet::new();
            let mut works: BTreeSet<String> = BTreeSet::new();
            if log::meta(tx, HELD_UNKNOWN)?.is_some() {
                apply_held(tx, now_secs, &mut report, &mut titles, &mut works)?;
            }
            let me = log::device(tx)?;
            for op in ops {
                if me.as_deref() == Some(op.device.as_str()) {
                    match own_op(tx, &op)? {
                        Own::Same => {
                            let confirmed =
                                log::meta(tx, CONFIRMED)?.and_then(|v| v.parse().ok());
                            if confirmed.is_some_and(|c: u64| op.seq == c + 1) {
                                log::set_meta(tx, CONFIRMED, &op.seq.to_string())?;
                            }
                            report.duplicates += 1;
                            continue;
                        }
                        Own::Differs => {
                            // Another copy of this device wrote this number. Kept until this
                            // device moves to a new id, when it takes the number in place of
                            // this device's own op.
                            let key = format!("{FORK}{}", op.seq);
                            if log::meta(tx, &key)?.is_none() {
                                let json = serde_json::to_string(&op).map_err(|source| {
                                    crate::StoreError::Encode { what: "sync op", source }
                                })?;
                                log::set_meta(tx, &key, &json)?;
                            }
                            report.second_copy = true;
                            report.duplicates += 1;
                            continue;
                        }
                        // Only this device writes under its id: an op it never wrote is another
                        // copy's. Taken like any other, as the group holds it.
                        Own::NotHeld => {
                            log::set_meta(tx, &format!("{FORK}seen"), "1")?;
                            report.second_copy = true;
                        }
                    }
                }
                let held = match have.get(&op.device) {
                    Some(h) => *h,
                    None => {
                        let h: Option<i64> = tx.query_row(
                            "SELECT MAX(seq) FROM sync_op WHERE device = ?1",
                            [&op.device],
                            |r| r.get(0),
                        )?;
                        h.unwrap_or(0) as u64
                    }
                };
                if op.seq <= held {
                    have.insert(op.device.clone(), held);
                    report.duplicates += 1;
                    continue;
                }
                if op.seq != held + 1 {
                    have.insert(op.device.clone(), held);
                    report.gaps += 1;
                    continue;
                }
                have.insert(op.device.clone(), op.seq);
                let json = serde_json::to_string(&op.body)
                    .map_err(|source| crate::StoreError::Encode { what: "sync op", source })?;
                let known = op.body.is_known();
                tx.execute(
                    "INSERT INTO sync_op (device, seq, stamp, body, received)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        op.device,
                        op.seq as i64,
                        op.stamp as i64,
                        json,
                        if known { RECEIVED } else { RECEIVED_UNKNOWN }
                    ],
                )?;
                log::raise_hlc(tx, op.stamp)?;
                if known {
                    apply_one(tx, &op, now_secs, &mut report, &mut titles, &mut works)?;
                    report.ops += 1;
                } else {
                    // Held, so it is relayed and its number counts, but a newer version applies it.
                    log::set_meta(tx, HELD_UNKNOWN, "1")?;
                    report.unknown += 1;
                }
            }
            for id in &titles {
                refresh_title(tx, *id)?;
            }
            for work in &works {
                crate::reading::refresh_work(tx, work)?;
            }
            report.titles = titles.into_iter().collect();
            report.works = works.into_iter().collect();
            Ok(report)
        })?;
        self.device_writes(std::mem::take(&mut report.device))?;
        Ok(report)
    }

    /// Writes to this device's own tables that applying asked for, outside the sync
    /// transaction.
    fn device_writes(&self, device: Vec<super::op::DeviceWrite>) -> Result<()> {
        if device.is_empty() {
            return Ok(());
        }
        self.with_conn(|c| {
                for write in &device {
                    match write {
                        super::op::DeviceWrite::ClearResolution { anilist_id, provider_id } => {
                            c.execute(
                                "DELETE FROM mapping_resolution
                                  WHERE anilist_id = ?1 AND provider_id = ?2",
                                params![anilist_id, provider_id],
                            )?;
                        }
                        super::op::DeviceWrite::LetGo { anilist_id, episode, at: Some(at) } => {
                            c.execute(
                                "INSERT OR REPLACE INTO download_dismissed (anilist_id, episode, at)
                                 VALUES (?1, ?2, ?3)",
                                params![anilist_id, episode, at],
                            )?;
                        }
                        super::op::DeviceWrite::LetGo { anilist_id, episode, at: None } => {
                            c.execute(
                                "DELETE FROM download_dismissed
                                  WHERE anilist_id = ?1 AND episode = ?2",
                                params![anilist_id, episode],
                            )?;
                        }
                    }
                }
                Ok(())
            })?;
        Ok(())
    }

    /// Replace superseded register ops that every device has acknowledged (`acked`, the smallest
    /// vector among them) with no-ops that keep their numbers, so what is kept stays small.
    /// Watch events are never touched. Returns how many ops were rewritten.
    pub fn compact(&self, acked: &VersionVector) -> Result<usize> {
        self.with_personal_tx(|tx| {
            let mut changed = 0;
            let candidates: Vec<Op> = {
                let mut stmt = tx.prepare(
                    "SELECT device, seq, stamp, body FROM sync_op WHERE body LIKE '%\"k\":\"reg\"%'",
                )?;
                stmt.query_map([], log::row_to_op)?.collect::<rusqlite::Result<_>>()?
            };
            for op in candidates {
                if op.seq > acked.get(&op.device).copied().unwrap_or(0) {
                    continue;
                }
                let OpBody::Reg { kind, key, .. } = &op.body else { continue };
                let current: Option<(i64, String)> = tx
                    .query_row(
                        "SELECT stamp, device FROM sync_reg WHERE kind = ?1 AND key = ?2",
                        [kind, key],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?;
                let live = current.is_some_and(|(s, d)| s as u64 == op.stamp && d == op.device);
                if !live {
                    tx.execute(
                        "UPDATE sync_op SET body = '{\"k\":\"noop\"}' WHERE device = ?1 AND seq = ?2",
                        params![op.device, op.seq as i64],
                    )?;
                    changed += 1;
                }
            }
            Ok(changed)
        })
    }

    /// Watches kept against an unwatch they had not seen, newer than `since` (unix seconds).
    pub fn sync_notes(&self, since: i64) -> Result<Vec<SyncNote>> {
        self.with_personal(|c| {
            let mut stmt = c.prepare(
                "SELECT id, anilist_id, episode, unwatch_device, watch_device, at
                   FROM sync_note WHERE at >= ?1 ORDER BY id",
            )?;
            Ok(stmt
                .query_map([since], |r| {
                    Ok(SyncNote {
                        id: r.get(0)?,
                        anilist_id: r.get(1)?,
                        episode: r.get(2)?,
                        unwatch_device: r.get(3)?,
                        watch_device: r.get(4)?,
                        at: r.get(5)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?)
        })
    }

    pub fn dismiss_sync_note(&self, id: i64) -> Result<()> {
        self.with_personal(|c| {
            Ok(c.execute("DELETE FROM sync_note WHERE id = ?1", [id]).map(|_| ())?)
        })
    }

    /// What other devices hold downloaded: `(device, anilist id, episode)`.
    pub fn remote_downloads(&self) -> Result<Vec<(String, u32, String)>> {
        self.with_personal(|c| {
            let mut stmt = c.prepare(
                "SELECT device, anilist_id, episode FROM sync_remote_download
                  WHERE done = 1 ORDER BY device, anilist_id, episode",
            )?;
            Ok(stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<_>>()?)
        })
    }

    /// The highest episode any device saw a tracker hold for a title.
    pub fn sync_tracker_mark_for(&self, tracker: &str, anilist_id: u32) -> Result<Option<u32>> {
        self.with_personal(|c| {
            Ok(c.query_row(
                "SELECT episode FROM sync_mark WHERE tracker = ?1 AND anilist_id = ?2",
                params![tracker, anilist_id],
                |r| r.get(0),
            )
            .optional()?)
        })
    }
}

fn parse_key(key: &str) -> Option<(u32, &str)> {
    let (id, rest) = key.split_once('/')?;
    Some((id.parse().ok()?, rest))
}

/// The ids no device writes under any more. When both copies of a device notice each other,
/// both move to new ids with the key they share, and the old id stays in the group's list with
/// nothing behind it. Such an id is known by its key: two ids that started later carry it. Its
/// events keep its id, and its name, which the moved copies took with them, still names them.
/// This device's own id is never one: a third copy may still write under an old id, and then only
/// its row in Devices is missing.
fn retired(c: &rusqlite::Connection) -> rusqlite::Result<BTreeSet<String>> {
    let me = log::device(c)?;
    let mut by_key: BTreeMap<String, Vec<String>> = BTreeMap::new();
    {
        let mut stmt = c.prepare(
            "SELECT device, pubkey FROM sync_peer
              WHERE removed = 0 AND pubkey IS NOT NULL AND pubkey != ''",
        )?;
        for row in
            stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        {
            let (device, key) = row?;
            by_key.entry(key).or_default().push(device);
        }
    }
    let mut out = BTreeSet::new();
    let mut first =
        c.prepare("SELECT stamp FROM sync_op WHERE device = ?1 ORDER BY seq LIMIT 1")?;
    for ids in by_key.into_values().filter(|ids| ids.len() >= 3) {
        // When each id started writing: its first op held, which for a moved id is the add that
        // announced it. An id with none held here is taken as the oldest.
        let mut started = Vec::new();
        for id in ids {
            let at: Option<i64> = first.query_row([&id], |r| r.get(0)).optional()?;
            started.push((id, at.unwrap_or(0)));
        }
        for (id, at) in &started {
            let later = started.iter().filter(|(_, other)| other > at).count();
            if later >= 2 && me.as_deref() != Some(id.as_str()) {
                out.insert(id.clone());
            }
        }
    }
    Ok(out)
}

/// `sync_meta` key: the highest number under this device's id that another device has sent back
/// as this device wrote it. Said as this device's own number to a device nearby, so it sends
/// back what it holds after it, and an op another copy wrote under the same number shows.
pub(crate) const CONFIRMED: &str = "confirmed";
/// `sync_meta` key prefix: an op another copy of this device wrote under a number this device
/// used too, by number, kept until [`Store::sync_take_new_id`].
const FORK: &str = "fork.";

enum Own {
    Same,
    Differs,
    NotHeld,
}

/// How an op under this device's own id compares with the one held under its number. A
/// compacted op keeps its stamp and loses its body, on either side.
fn own_op(tx: &Transaction<'_>, op: &Op) -> Result<Own> {
    let held: Option<(i64, String)> = tx
        .query_row(
            "SELECT stamp, body FROM sync_op WHERE device = ?1 AND seq = ?2",
            params![op.device, op.seq as i64],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((stamp, body)) = held else { return Ok(Own::NotHeld) };
    let body: OpBody = serde_json::from_str(&body).unwrap_or(OpBody::Noop);
    let same = stamp as u64 == op.stamp
        && (body == op.body || body == OpBody::Noop || op.body == OpBody::Noop);
    Ok(if same { Own::Same } else { Own::Differs })
}

impl Store {
    /// Whether another copy of this device has written under its id: a backup restored, or the
    /// install copied, while the original goes on. Seen in what arrived, so far.
    pub fn sync_second_copy_seen(&self) -> Result<bool> {
        self.with_personal(|c| {
            let forks: i64 = c.query_row(
                "SELECT COUNT(*) FROM sync_meta WHERE key LIKE 'fork.%'",
                [],
                |r| r.get(0),
            )?;
            Ok(forks > 0)
        })
    }

    /// The version vector to say to a device nearby: this device's own number is the one last
    /// sent back as written here, so the other sends back what it holds after it.
    pub fn sync_vector_to_say(&self) -> Result<VersionVector> {
        let mut vector = self.version_vector()?;
        self.with_personal_tx(|tx| {
            let Some(me) = log::device(tx)? else { return Ok(()) };
            let mine = vector.get(&me).copied().unwrap_or(0);
            match log::meta(tx, CONFIRMED)?.and_then(|v| v.parse::<u64>().ok()) {
                Some(confirmed) if confirmed < mine => {
                    vector.insert(me, confirmed);
                }
                Some(_) => {}
                // Kept from here: what was written before is taken as the group holds it.
                None => log::set_meta(tx, CONFIRMED, &mine.to_string())?,
            }
            Ok(())
        })?;
        Ok(vector)
    }

    /// Carry on as `new_id` in the same group, after another copy of this device wrote under its
    /// id. The new id joins the group's list with `pubkey` and the name the old one had. Each of
    /// this device's ops whose number the other copy also used is written again under the new
    /// id, and the other copy's op takes the number here, as the others may hold either. Nothing
    /// else changes: the old id's ops stay, and the others go on reading them.
    pub fn sync_take_new_id(&self, new_id: &str, pubkey: &str) -> Result<()> {
        let now_secs = self.sync.wall_ms() / 1000;
        let wall = self.sync.wall_ms();
        let mut report = Applied::default();
        self.with_personal_tx(|tx| {
            let Some(old) = log::device(tx)? else { return Ok(()) };
            if old == new_id {
                return Ok(());
            }
            let theirs: Vec<Op> = {
                let mut stmt =
                    tx.prepare("SELECT value FROM sync_meta WHERE key LIKE 'fork.%'")?;
                let rows: Vec<String> =
                    stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
                let mut ops: Vec<Op> =
                    rows.iter().filter_map(|j| serde_json::from_str(j).ok()).collect();
                ops.sort_by_key(|o| o.seq);
                ops
            };
            let name: Option<String> = tx
                .query_row("SELECT name FROM sync_peer WHERE device = ?1", [&old], |r| r.get(0))
                .optional()?
                .flatten();
            log::set_meta(tx, "device", new_id)?;
            log::set_meta(tx, "seq", "0")?;
            tx.execute("DELETE FROM sync_meta WHERE key = ?1", [CONFIRMED])?;
            let (mut titles, mut works) = (BTreeSet::new(), BTreeSet::new());
            let add = OpBody::DeviceAdd {
                device: new_id.to_owned(),
                name: name.unwrap_or_default(),
                pubkey: pubkey.to_owned(),
            };
            let stamp = op::tick(log::hlc(tx)?, wall);
            let op = log::push_op(tx, new_id, stamp, &add)?;
            apply_one(tx, &op, now_secs, &mut report, &mut titles, &mut works)?;
            for theirs in theirs.into_iter().filter(|o| o.device == old) {
                let ours: Option<(i64, String)> = tx
                    .query_row(
                        "SELECT stamp, body FROM sync_op
                          WHERE device = ?1 AND seq = ?2 AND received = 0",
                        params![old, theirs.seq as i64],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?;
                let Some((stamp, body)) = ours else { continue };
                let body: OpBody = serde_json::from_str(&body).unwrap_or(OpBody::Noop);
                if body != OpBody::Noop {
                    let again = log::push_op(tx, new_id, stamp as u64, &body)?;
                    let (was, now) =
                        (format!("{old}:{}", theirs.seq), format!("{new_id}:{}", again.seq));
                    tx.execute("UPDATE watch_event SET uid = ?2 WHERE uid = ?1", [&was, &now])?;
                    tx.execute("UPDATE read_event SET uid = ?2 WHERE uid = ?1", [&was, &now])?;
                }
                tx.execute(
                    "DELETE FROM sync_op WHERE device = ?1 AND seq = ?2",
                    params![old, theirs.seq as i64],
                )?;
                let json = serde_json::to_string(&theirs.body)
                    .map_err(|source| crate::StoreError::Encode { what: "sync op", source })?;
                let known = theirs.body.is_known();
                tx.execute(
                    "INSERT INTO sync_op (device, seq, stamp, body, received)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        theirs.device,
                        theirs.seq as i64,
                        theirs.stamp as i64,
                        json,
                        if known { RECEIVED } else { RECEIVED_UNKNOWN }
                    ],
                )?;
                log::raise_hlc(tx, theirs.stamp)?;
                if known {
                    apply_one(tx, &theirs, now_secs, &mut report, &mut titles, &mut works)?;
                } else {
                    log::set_meta(tx, HELD_UNKNOWN, "1")?;
                }
            }
            tx.execute("DELETE FROM sync_meta WHERE key LIKE 'fork.%'", [])?;
            for id in &titles {
                refresh_title(tx, *id)?;
            }
            for work in &works {
                crate::reading::refresh_work(tx, work)?;
            }
            Ok(())
        })?;
        self.device_writes(std::mem::take(&mut report.device))
    }
}

/// One play held under two ids. A device that moved to a new id writes its ops again there with
/// the stamps they had, so a device that held them under the old id gets each a second time. A
/// play counts once: the event keeps the id it arrived under first, and the other is noted as its
/// twin (`twin.<id>` in `sync_meta`) so an unwatch or unread made here names both. Taking one back
/// takes the play back under every id, in whatever order its ops arrive (`sync_tomb` keeps the
/// play itself as `~<stamp>:<title>:<episode>`).
pub(crate) mod twins {
    use rusqlite::{OptionalExtension, Transaction, params};

    use super::{OpBody, Stamp, log};

    /// A table of plays: watches or reads.
    #[derive(Clone, Copy)]
    pub(crate) enum Plays {
        Watch,
        Read,
    }

    impl Plays {
        /// The table, and the columns naming what was played: the title or work, and the episode
        /// or chapter.
        fn table(self) -> (&'static str, &'static str, &'static str) {
            match self {
                Plays::Watch => ("watch_event", "anilist_id", "episode"),
                Plays::Read => ("read_event", "work", "chapter"),
            }
        }

        /// What an op played, when it is a play of this kind.
        fn of(self, body: &OpBody) -> Option<(String, String)> {
            match (self, body) {
                (Plays::Watch, OpBody::Watch { anilist_id, episode, .. }) => {
                    Some((anilist_id.to_string(), episode.clone()))
                }
                (Plays::Read, OpBody::Read { work, chapter, .. }) => {
                    Some((work.clone(), chapter.clone()))
                }
                _ => None,
            }
        }
    }

    fn gone(stamp: Stamp, what: &str, part: &str) -> String {
        format!("~{stamp}:{what}:{part}")
    }

    /// Before a received play is inserted as `uid`: whether to leave it out, as taken back or as
    /// held already under another id.
    pub(crate) fn settle(
        tx: &Transaction<'_>,
        plays: Plays,
        uid: &str,
        stamp: Stamp,
        what: &str,
        part: &str,
    ) -> crate::Result<bool> {
        let (table, a, b) = plays.table();
        let tomb = |id: &str| -> rusqlite::Result<bool> {
            tx.query_row("SELECT EXISTS(SELECT 1 FROM sync_tomb WHERE uid = ?1)", [id], |r| {
                r.get(0)
            })
        };
        if tomb(uid)? {
            take_back(tx, plays, stamp, what, part)?;
            return Ok(true);
        }
        if tomb(&gone(stamp, what, part))? {
            return Ok(true);
        }
        let twin: Option<String> = tx
            .query_row(
                &format!(
                    "SELECT uid FROM {table} WHERE {a} = ?1 AND {b} = ?2 AND stamp = ?3
                       AND uid IS NOT NULL AND uid != ?4 LIMIT 1"
                ),
                params![what, part, stamp as i64, uid],
                |r| r.get(0),
            )
            .optional()?;
        let Some(twin) = twin else { return Ok(false) };
        log::set_meta(tx, &format!("twin.{uid}"), &twin)?;
        Ok(true)
    }

    /// A play named in a received unwatch or unread as `uid`, of `what` and `part`: its events
    /// under every id go, and so does any copy of it arriving later.
    pub(crate) fn unplay(
        tx: &Transaction<'_>,
        plays: Plays,
        uid: &str,
        what: &str,
        part: &str,
    ) -> rusqlite::Result<()> {
        let Some((device, seq)) = uid.split_once(':') else { return Ok(()) };
        let Ok(seq) = seq.parse::<i64>() else { return Ok(()) };
        let held: Option<(i64, String)> = tx
            .query_row(
                "SELECT stamp, body FROM sync_op WHERE device = ?1 AND seq = ?2",
                params![device, seq],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((stamp, body)) = held else { return Ok(()) };
        let Ok(body) = serde_json::from_str::<OpBody>(&body) else { return Ok(()) };
        // Two copies of a device may have used one number for different plays.
        if plays.of(&body).is_some_and(|(w, p)| w == what && p == part) {
            take_back(tx, plays, stamp as Stamp, what, part)?;
        }
        Ok(())
    }

    fn take_back(
        tx: &Transaction<'_>,
        plays: Plays,
        stamp: Stamp,
        what: &str,
        part: &str,
    ) -> rusqlite::Result<()> {
        let (table, a, b) = plays.table();
        tx.execute(
            "INSERT OR IGNORE INTO sync_tomb (uid, stamp) VALUES (?1, ?2)",
            params![gone(stamp, what, part), stamp as i64],
        )?;
        tx.execute(
            &format!("DELETE FROM {table} WHERE {a} = ?1 AND {b} = ?2 AND stamp = ?3"),
            params![what, part, stamp as i64],
        )?;
        Ok(())
    }

    /// `uids` and the twins noted for them, for naming in an unwatch or unread.
    pub(crate) fn with_twins(
        tx: &Transaction<'_>,
        mut uids: Vec<String>,
    ) -> rusqlite::Result<Vec<String>> {
        let mut stmt = tx.prepare(
            "SELECT substr(key, 6) FROM sync_meta WHERE key LIKE 'twin.%' AND value = ?1",
        )?;
        let mut twins = Vec::new();
        for uid in &uids {
            for twin in stmt.query_map([uid], |r| r.get::<_, String>(0))? {
                twins.push(twin?);
            }
        }
        uids.extend(twins);
        Ok(uids)
    }
}

/// `sync_op.received` for an op another device made, applied here.
const RECEIVED: i64 = 1;
/// `sync_op.received` for an op another device made whose kind this version did not know when it
/// arrived: held and relayed, but not applied.
const RECEIVED_UNKNOWN: i64 = 2;
/// Set in `sync_meta` while ops of [`RECEIVED_UNKNOWN`] are held.
const HELD_UNKNOWN: &str = "held_unknown";

/// Apply the held ops that arrived as unknown and whose kind this version knows: what a device
/// received before it was updated to a version that knows them. The rest stay held.
fn apply_held(
    tx: &Transaction<'_>,
    now_secs: i64,
    report: &mut Applied,
    titles: &mut BTreeSet<u32>,
    works: &mut BTreeSet<String>,
) -> Result<()> {
    let held: Vec<Op> = {
        let mut stmt = tx.prepare(
            "SELECT device, seq, stamp, body FROM sync_op WHERE received = ?1
              ORDER BY device, seq",
        )?;
        stmt.query_map([RECEIVED_UNKNOWN], log::row_to_op)?.collect::<rusqlite::Result<_>>()?
    };
    let mut still = 0;
    for op in held {
        if !op.body.is_known() {
            still += 1;
            continue;
        }
        apply_one(tx, &op, now_secs, report, titles, works)?;
        tx.execute(
            "UPDATE sync_op SET received = ?1 WHERE device = ?2 AND seq = ?3",
            params![RECEIVED, op.device, op.seq as i64],
        )?;
        report.ops += 1;
    }
    if still == 0 {
        tx.execute("DELETE FROM sync_meta WHERE key = ?1", [HELD_UNKNOWN])?;
    }
    Ok(())
}

fn apply_one(
    tx: &Transaction<'_>,
    op: &Op,
    now_secs: i64,
    report: &mut Applied,
    titles: &mut BTreeSet<u32>,
    works: &mut BTreeSet<String>,
) -> Result<()> {
    let at_of = |stamp: Stamp| op::secs_of_stamp(stamp);
    match &op.body {
        OpBody::Noop | OpBody::Unknown(_) => {}
        OpBody::Watch {
            anilist_id,
            episode,
            position_secs,
            duration_secs,
            watched_secs,
            provider_id,
            translation,
            completed,
            at,
            seen_unwatch,
            queued_for,
        } => {
            let uid = format!("{}:{}", op.device, op.seq);
            let twin = twins::settle(
                tx,
                twins::Plays::Watch,
                &uid,
                op.stamp,
                &anilist_id.to_string(),
                episode,
            )?;
            let inserted = if twin {
                0
            } else {
                tx.execute(
                    "INSERT OR IGNORE INTO watch_event
                   (anilist_id, episode, position_secs, duration_secs, watched_secs,
                    provider_id, translation, completed, at, uid, stamp)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11
                  WHERE NOT EXISTS (SELECT 1 FROM sync_tomb WHERE uid = ?10)",
                    params![
                        anilist_id,
                        episode,
                        position_secs,
                        duration_secs,
                        watched_secs,
                        provider_id,
                        translation,
                        *completed as i32,
                        at,
                        uid,
                        op.stamp as i64
                    ],
                )?
            };
            titles.insert(*anilist_id);
            if inserted > 0 && *completed {
                report.watches.push(ReceivedWatch {
                    device: op.device.clone(),
                    anilist_id: *anilist_id,
                    episode: episode.clone(),
                    queued_for: queued_for.clone(),
                });
                // An unwatch another device wrote, later than this watch, that did not name it.
                let unwatch: Option<(i64, String)> = tx
                    .query_row(
                        "SELECT stamp, device FROM sync_unwatch WHERE anilist_id = ?1 AND episode = ?2",
                        params![anilist_id, episode],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?;
                if let Some((stamp, device)) = unwatch
                    && stamp as u64 > *seen_unwatch
                    && device != op.device
                {
                    note(tx, report, *anilist_id, episode, &device, &op.device, now_secs)?;
                }
            }
        }
        OpBody::Unwatch { anilist_id, episode, removes } => {
            for uid in removes {
                tx.execute(
                    "INSERT OR IGNORE INTO sync_tomb (uid, stamp) VALUES (?1, ?2)",
                    params![uid, op.stamp as i64],
                )?;
                tx.execute(
                    "DELETE FROM watch_event WHERE uid = ?1 AND anilist_id = ?2 AND episode = ?3",
                    params![uid, anilist_id, episode],
                )?;
                twins::unplay(tx, twins::Plays::Watch, uid, &anilist_id.to_string(), episode)?;
            }
            tx.execute(
                "INSERT INTO sync_unwatch (anilist_id, episode, stamp, device) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(anilist_id, episode) DO UPDATE SET stamp = excluded.stamp,
                    device = excluded.device
                  WHERE excluded.stamp > sync_unwatch.stamp",
                params![anilist_id, episode, op.stamp as i64, op.device],
            )?;
            // Completed watches by other devices that this unwatch never named.
            let kept: Vec<(String, i64)> = {
                let mut stmt = tx.prepare(&format!(
                    "SELECT uid, {EFFECTIVE} FROM watch_event
                      WHERE anilist_id = ?1 AND episode = ?2 AND completed = 1
                        AND uid IS NOT NULL AND uid NOT LIKE 'a:%'"
                ))?;
                stmt.query_map(params![anilist_id, episode], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<_>>()?
            };
            for (uid, _) in kept {
                let watcher = uid.split_once(':').map_or("", |(d, _)| d).to_owned();
                if watcher != op.device && watch_seen_unwatch(tx, &uid)? < op.stamp {
                    note(tx, report, *anilist_id, episode, &op.device, &watcher, now_secs)?;
                }
            }
            titles.insert(*anilist_id);
        }
        OpBody::Adopt { anilist_id, upto, at } => {
            insert_adopted(
                tx,
                *anilist_id,
                *upto,
                *at,
                op.stamp,
                &format!("a:{}:{}", op.device, op.seq),
            )?;
            titles.insert(*anilist_id);
        }
        OpBody::Reg { kind, key, value } => {
            if beats(tx, kind, key, op.stamp, &op.device)? {
                set_reg(tx, kind, key, op.stamp, &op.device, value.as_deref())?;
                apply_reg(
                    tx,
                    kind,
                    key,
                    value.as_deref(),
                    at_of(op.stamp),
                    report,
                    titles,
                    works,
                )?;
            }
        }
        OpBody::TrackerMark { tracker, anilist_id, episode } => {
            tx.execute(
                "INSERT INTO sync_mark (tracker, anilist_id, episode) VALUES (?1, ?2, ?3)
                 ON CONFLICT(tracker, anilist_id) DO UPDATE SET episode = MAX(episode, ?3)",
                params![tracker, anilist_id, episode],
            )?;
        }
        OpBody::DownloadState { anilist_id, episode, done } => {
            tx.execute(
                "INSERT INTO sync_remote_download (device, anilist_id, episode, done, stamp)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(device, anilist_id, episode) DO UPDATE SET
                    done = excluded.done, stamp = excluded.stamp
                  WHERE excluded.stamp > sync_remote_download.stamp",
                params![op.device, anilist_id, episode, *done as i32, op.stamp as i64],
            )?;
        }
        OpBody::Read { .. }
        | OpBody::Unread { .. }
        | OpBody::ReadAdopt { .. }
        | OpBody::ReadReset { .. }
        | OpBody::ReadMark { .. } => {
            if let Some(work) =
                crate::reading::apply_read_op(tx, op, now_secs, &mut report.read_notes)?
            {
                works.insert(work);
            }
        }
        OpBody::DeviceAdd { device, name, pubkey } => {
            tx.execute(
                "INSERT INTO sync_peer (device, name, pubkey, added_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(device) DO UPDATE SET pubkey = excluded.pubkey,
                    name = COALESCE(name, excluded.name)",
                params![device, name, pubkey, now_secs],
            )?;
        }
        OpBody::DeviceRemove { device } => {
            // Sticky: no later add brings it back.
            tx.execute(
                "INSERT INTO sync_peer (device, removed) VALUES (?1, 1)
                 ON CONFLICT(device) DO UPDATE SET removed = 1",
                [device],
            )?;
        }
    }
    Ok(())
}

/// The unwatch a watch's device had seen, read from the op that made the event.
fn watch_seen_unwatch(tx: &Transaction<'_>, uid: &str) -> rusqlite::Result<Stamp> {
    let Some((device, seq)) = uid.split_once(':') else { return Ok(0) };
    let body: Option<String> = tx
        .query_row(
            "SELECT body FROM sync_op WHERE device = ?1 AND seq = ?2",
            params![device, seq.parse::<i64>().unwrap_or(0)],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match body.and_then(|b| serde_json::from_str::<OpBody>(&b).ok()) {
        Some(OpBody::Watch { seen_unwatch, .. }) => seen_unwatch,
        _ => 0,
    })
}

fn note(
    tx: &Transaction<'_>,
    report: &mut Applied,
    anilist_id: u32,
    episode: &str,
    unwatch_device: &str,
    watch_device: &str,
    now: i64,
) -> rusqlite::Result<()> {
    let added = tx.execute(
        "INSERT OR IGNORE INTO sync_note (anilist_id, episode, unwatch_device, watch_device, at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![anilist_id, episode, unwatch_device, watch_device, now],
    )?;
    if added > 0 {
        report.notes.push(SyncNote {
            id: tx.last_insert_rowid(),
            anilist_id,
            episode: episode.to_owned(),
            unwatch_device: unwatch_device.to_owned(),
            watch_device: watch_device.to_owned(),
            at: now,
        });
    }
    Ok(())
}

/// Insert a completed event for each of `1..=upto`, ids `<prefix>:<n>`, skipping tombstoned ones.
pub(crate) fn insert_adopted(
    tx: &Transaction<'_>,
    anilist_id: u32,
    upto: u32,
    at: i64,
    stamp: Stamp,
    prefix: &str,
) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO watch_event
           (anilist_id, episode, position_secs, duration_secs, watched_secs,
            provider_id, translation, completed, at, uid, stamp)
         WITH RECURSIVE series(n) AS (
             SELECT 1 UNION ALL SELECT n + 1 FROM series WHERE n < ?2
         )
         SELECT ?1, CAST(n AS TEXT), 0.0, NULL, 0.0, 'tracker', NULL, 1, ?3,
                ?5 || ':' || n, ?4
           FROM series
          WHERE NOT EXISTS (SELECT 1 FROM sync_tomb WHERE uid = ?5 || ':' || n)",
        params![anilist_id, upto, at, stamp as i64, prefix],
    )?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn apply_reg(
    tx: &Transaction<'_>,
    kind: &str,
    key: &str,
    value: Option<&str>,
    at: i64,
    report: &mut Applied,
    titles: &mut BTreeSet<u32>,
    works: &mut BTreeSet<String>,
) -> Result<()> {
    match kind {
        kinds::READ_SERIES
        | kinds::READ_STATUS
        | kinds::READ_SCORE
        | kinds::READ_HIDE
        | kinds::READ_BOOKMARK
        | kinds::READ_TRACK_MAP
        | kinds::READ_CREDIT_KEEP
        | kinds::BOOK_MATCH => {
            if let Some(work) = crate::reading::apply_read_reg(tx, kind, key, value, at)? {
                works.insert(work);
            }
        }
        kinds::HIDE => {
            if let Ok(id) = key.parse() {
                titles.insert(id);
            }
        }
        kinds::STATUS | kinds::SCORE => {}
        kinds::SHOW_SETTING => {
            if let Some((id, setting)) = parse_key(key) {
                match value {
                    Some(v) => tx.execute(
                        "INSERT INTO show_setting (anilist_id, setting, value, updated_at)
                         VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT(anilist_id, setting) DO UPDATE SET
                            value = excluded.value, updated_at = excluded.updated_at",
                        params![id, setting, v, at],
                    )?,
                    None => tx.execute(
                        "DELETE FROM show_setting WHERE anilist_id = ?1 AND setting = ?2",
                        params![id, setting],
                    )?,
                };
            }
        }
        kinds::TRACK_MEMORY => {
            if let Some((id, translation)) = parse_key(key) {
                match value {
                    Some(v) => tx.execute(
                        "INSERT INTO track_memory (anilist_id, translation, memory, updated_at)
                         VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT(anilist_id, translation) DO UPDATE SET
                            memory = excluded.memory, updated_at = excluded.updated_at",
                        params![id, translation, v, at],
                    )?,
                    None => tx.execute(
                        "DELETE FROM track_memory WHERE anilist_id = ?1 AND translation = ?2",
                        params![id, translation],
                    )?,
                };
            }
        }
        kinds::PIN => {
            if let Ok(id) = key.parse::<u32>() {
                match value.and_then(|v| serde_json::from_str::<serde_json::Value>(v).ok()) {
                    Some(v) => {
                        tx.execute(
                            "INSERT INTO provider_preference
                                (anilist_id, provider_id, created_at, release_id, release_title)
                             VALUES (?1, ?2, ?3, ?4, ?5)
                             ON CONFLICT(anilist_id) DO UPDATE SET
                                provider_id = excluded.provider_id,
                                release_id = excluded.release_id,
                                release_title = excluded.release_title,
                                created_at = excluded.created_at",
                            params![
                                id,
                                v["p"].as_str().unwrap_or_default(),
                                at,
                                v["r"].as_str(),
                                v["t"].as_str()
                            ],
                        )?;
                    }
                    None => {
                        tx.execute(
                            "DELETE FROM provider_preference WHERE anilist_id = ?1",
                            [id],
                        )?;
                    }
                }
            }
        }
        kinds::MATCH => {
            if let Some((id, provider)) = parse_key(key) {
                match value.and_then(|v| serde_json::from_str::<serde_json::Value>(v).ok()) {
                    Some(v) => {
                        tx.execute(
                            "INSERT INTO mapping_override
                                (anilist_id, provider_id, provider_key, created_at, title)
                             VALUES (?1, ?2, ?3, ?4, ?5)
                             ON CONFLICT(anilist_id, provider_id) DO UPDATE SET
                                provider_key = excluded.provider_key,
                                created_at = excluded.created_at, title = excluded.title",
                            params![
                                id,
                                provider,
                                v["k"].as_str().unwrap_or_default(),
                                at,
                                v["t"].as_str()
                            ],
                        )?;
                    }
                    None => {
                        tx.execute(
                            "DELETE FROM mapping_override WHERE anilist_id = ?1 AND provider_id = ?2",
                            params![id, provider],
                        )?;
                        report.device.push(super::op::DeviceWrite::ClearResolution {
                            anilist_id: i64::from(id),
                            provider_id: provider.to_owned(),
                        });
                    }
                }
            }
        }
        kinds::LET_GO => {
            if let Some((id, episode)) = parse_key(key) {
                report.device.push(super::op::DeviceWrite::LetGo {
                    anilist_id: i64::from(id),
                    episode: episode.to_owned(),
                    at: value.map(|_| at),
                });
            }
        }
        kinds::DEVICE_NAME => {
            tx.execute(
                "INSERT INTO sync_peer (device, name) VALUES (?1, ?2)
                 ON CONFLICT(device) DO UPDATE SET name = excluded.name",
                params![key, value],
            )?;
        }
        kinds::DEVICE_TRACKERS => {
            tx.execute(
                "INSERT INTO sync_peer (device, trackers) VALUES (?1, ?2)
                 ON CONFLICT(device) DO UPDATE SET trackers = excluded.trackers",
                params![key, value.unwrap_or("[]")],
            )?;
        }
        // The engine reads these from the register when it needs them.
        kinds::DEVICE_CLOUD
        | kinds::DEVICE_KIND
        | kinds::DEVICE_REMOTE_KEY
        | kinds::DEVICE_SYNC
        | kinds::DEVICE_REMOTE => {}
        other => report.effects.push(Effect {
            kind: other.to_owned(),
            key: key.to_owned(),
            value: value.map(str::to_owned),
        }),
    }
    Ok(())
}
