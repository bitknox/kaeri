//! One file's playback, from the load to its end: mpv's events and the viewer's controls
//! interleaved, fed to the tracker and the track policy, with the first frame, a stall and
//! the picture watched as it plays.

use std::time::Duration;

use kaeri_core::{
    media::Translation,
    stream::{Stream, StreamKind},
};
use kaeri_model::{
    Msg,
    command::PlayerCommand,
    event::Event,
    hosted::TrackKind as TrackChoice,
    notice::{Notice, NoticeHint},
    playback::{SourceSwitch, SwitchTo},
    starting::StartStep,
};
use kaeri_playback::{
    Action, Choice, PlaybackEvent, PlaybackTracker, ScriptEvent, SkipInterval, SkipKind,
    TrackInput,
};
use kaeri_store::ServerFailure;
use tokio::sync::mpsc;

use super::{
    FileOutcome, Run,
    companion_state::fetch_still,
    controls::{aimed, apply_command},
    presence::{Playhead, Rpc},
    skips::{offered, skip_target},
    stats::{Playing, StatsWatch, sampled},
    subtitles::LateSubtitles,
    upscaling::read_source,
};
use crate::playback::{
    link::{LinkError, Overlay, PlayerLink},
    seat::{SeatCue, SeatReport},
    shaders::{self, Look},
    slot::Player,
    switch::SwitchNews,
};

/// How long mpv may go without reporting a position before we say something.
///
/// Generous, because a torrent legitimately takes a while to find peers and fill a buffer — the
/// measured happy path is half a second, so twenty is far past "slow" and firmly in "wrong".
const FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(20);

/// A seek or a pause the player makes this soon after the room cued one is the room's.
const CUED_FOR_MS: u64 = 10_000;
/// A player is still opening until its first room cue has had this long, or, with no cue yet,
/// until it has played this long since its first frame: its own start seeks (to where it was
/// told to open, or late) are never the viewer's.
const OPENING_FOR_MS: u64 = 3_000;
/// A seek this soon after a place within [`END_SECONDS`] of the file's end is its loop or restart.
const LOOPED_WITHIN_MS: u64 = 2_000;
/// The file's last moments, for [`LOOPED_WITHIN_MS`].
const END_SECONDS: f64 = 1.5;

/// How long a mid-episode stall lasts before the player offers another stream.
const STALL_PROMPT: Duration = Duration::from_secs(8);

/// How often the battery is asked about during playback.
const BATTERY_POLL: Duration = Duration::from_secs(60);

/// How often a party hears where the player is while it plays. A pause, a resume or a new speed
/// is said at once.
const SEAT_REPORTS: Duration = Duration::from_millis(200);

/// What goes on beside one file as it plays.
pub(super) struct Beside {
    /// Subtitle tracks still being fetched as the file opened, added as each arrives.
    pub late: Option<LateSubtitles>,
    /// The capture finding the file's skip times from its audio, when they are found.
    pub finder: Option<super::found::Finder>,
    /// The window played another file before this one, and may still say where that one was.
    pub reused: bool,
}

impl Run<'_> {
    /// Play one file to its end, feeding the tracker and answering the viewer.
    pub(super) async fn file(
        &mut self,
        player: &mut Player,
        stream: &Stream,
        streams: &[Stream],
        index: usize,
        commands: &mut mpsc::UnboundedReceiver<PlayerCommand>,
        beside: Beside,
    ) -> FileOutcome {
        let Beside { mut late, mut finder, reused } = beside;
        let context = self.context;
        let settings = self.settings;
        let tx = self.tx;
        let link = player.link.as_ref();
        // The file is loading: the time to its first frame is counted from here.
        self.servers.begin();

        let mut tracker =
            PlaybackTracker::new(settings.threshold, self.given(), settings.auto_skip)
                .with_marks(self.marks.clone())
                .skipping_recaps(settings.auto_skip_recap)
                .marking_chapters(settings.mark_chapters);
        self.marking.file_opened();
        // Found times kept for this episode, used once the file's length says they fit it, and
        // whether this show's found times are skipped by themselves.
        let mut found_kept = self.found_opened(&mut tracker).await;

        // Presence is connected here rather than at startup: it should exist for exactly as
        // long as something is playing, and holding a socket open while idle would claim a
        // session that is not happening. `None` covers both "turned off" and "Discord is not
        // running", which need no distinction.
        let mut rpc = Rpc::start(&settings.presence, context, settings.privacy.holds()).await;
        // Told to a media server, when this stream is one's.
        let mut report = settings.reports.open(stream);

        // What the UI is currently showing, so a repaint is only asked for when it would differ.
        let mut shown_second = f64::NAN;
        let mut shown_duration = false;
        // Progress is queued once per episode. The tracker emits several completed rows —
        // crossing the threshold, then pausing, then ending — and the outbox would coalesce
        // duplicates anyway, but queueing once keeps the badge honest.
        let mut committed = false;
        // Whether mpv has ever reported a position. A successful load is not playback: mpv can
        // accept the URL and then sit there forever with no data — which is exactly what a
        // stalled torrent looks like, and it produced no error of any kind because nothing was
        // watching for the *absence* of events.
        let mut ever_played = false;
        // Whether the "still nothing after 20s" warning has been said, kept apart from
        // `ever_played` so the warning cannot be mistaken for playback.
        let mut warned = false;
        // An exit the viewer asked for must never fall over to another stream: pressing `x`
        // on a stream that had not started yet means "stop", not "try the next one".
        let mut stopped = false;
        // What the tracker concluded, held back until it is known whether this attempt is the
        // one the viewer keeps.
        let mut ending: Option<bool> = None;
        // The last automatic skip, so Undo knows which segment to stop skipping.
        let mut last_skip: Option<SkipKind> = None;
        // A mid-episode stall: when it began, and whether the viewer said to keep waiting.
        let mut stalled_since: Option<tokio::time::Instant> = None;
        let mut stall_shown = false;
        let mut stall_dismissed = false;
        let mut stall_tick = tokio::time::interval(Duration::from_secs(1));
        let mut still_fetch = self.still_fetch.take();
        // The starting screen's Skip, heard until the first frame: with another stream to go to,
        // in the pool or from the sources beyond it, the file is let go for it.
        let mut skipping = self.skipping.take();
        // What the engine says of a release it finds for this playback: heard while the file
        // plays, which plays on until the release is found.
        let mut news = self.news.take();
        // The picture: what the file is, and what the GPU is saying about the chain.
        let mut source: Option<shaders::Source> = None;
        let mut video_params = serde_json::Value::Null;
        let mut video_track: Option<serde_json::Value> = None;
        let mut drops = 0_u64;
        let mut seeking = false;
        let mut buffering = false;
        // The seek bar's marks as last said, and the pace for what the player holds.
        let mut marked: Option<Vec<SkipInterval>> = None;
        let mut buffered = super::timeline::Buffered::default();
        let clock = tokio::time::Instant::now();
        let mut picture_tick = tokio::time::interval(Duration::from_secs(1));
        // Until the first frame, once a second: how fast data arrives, for the starting screen.
        let mut pace_tick = tokio::time::interval(Duration::from_secs(1));
        // A file a switch loads, or the one a failed switch goes back to, plays behind the held
        // picture with no starting screen: its steps would land on the screen the episode
        // started with, and show that start's peers and clock on the next one.
        let quiet = self.switching.is_some() || self.restoring.is_some();
        let say = |step, line| {
            if quiet {
                return;
            }
            crate::playback::starting::say(
                tx,
                context.anilist_id,
                &context.episode,
                step,
                line,
            );
        };
        // The governor keeps its steps across episodes in this window, but its evidence is
        // per file.
        player.picture.governor.new_file();
        self.hdr = None;

        // The watch party's seat, when there is a party: this file's while it plays, taken at
        // the start or the moment a party opens.
        let mut seat = self.seat.take().or_else(|| settings.party.seat());
        let mut parties = settings.party.changes();
        parties.borrow_and_update();
        let mut parties_open = true;
        self.in_party = seat.is_some();
        if let Some(seat) = &seat {
            seat.report(self.seat_playing(None));
        }
        let mut seat_sent: Option<tokio::time::Instant> = None;
        // A place held back by the 200 ms between reports, said once they are up: a paused
        // player says nothing more, and a seek just after a pause would otherwise go unsaid
        // (session F42).
        let mut seat_owed = false;
        let mut seat_length = false;
        // When the player last said its place: a sample said later carries the place it has
        // played on to since (session F108).
        let mut placed_at = tokio::time::Instant::now();

        // Whether the file has loaded, which a track has to wait for before it can be added.
        let mut loaded = false;
        // The room's seek for a wait, until the player has its first frame there: its cue and
        // target.
        let mut room_cue: Option<(u64, f64)> = None;
        // The room's own seek and pause, when last cued: the player's seek or pause that
        // follows is the room's. Any other is the viewer's, said with the next sample.
        let mut cued_seek: Option<(f64, tokio::time::Instant)> = None;
        // Where the seek under way was cued to, when it was taken for the room's.
        let mut seeking_to: Option<f64> = None;
        // The room's seek taken for the seek under way, and where the player was when it began:
        // where it lands says whose it was (session F121).
        let mut seeking_cue: Option<(f64, tokio::time::Instant, f64)> = None;
        // The viewer's seek that outran a room's seek still on its way to the player, and where
        // it landed: the later move wins, so the player goes back there once the room's lands.
        let mut outran: Option<f64> = None;
        // The room's pauses and plays cued and not yet echoed by the player, oldest first: a
        // pause and a play cued within moments each have an echo to come (session F109).
        let mut cued_pauses: Vec<(bool, tokio::time::Instant)> = Vec::new();
        let mut viewer_seeked = false;
        // The viewer's seek came from the app's controls (`PlayerCommand::Seek`/`SeekTo`).
        let mut viewer_asked = false;
        // When the room's first cue reached this player: before then, and just after, it is
        // still opening.
        let mut first_cue: Option<tokio::time::Instant> = None;
        // When the player showed its first frame: a seated player the room never had to cue
        // (opened at the room's place) is done opening this long after it.
        let mut first_frame: Option<tokio::time::Instant> = None;
        // The room came to a player already playing (Watch together from the player): it has no
        // opening left to wait out.
        let mut seated_playing = false;
        // When the player last reported a place in the file's last moments: a seek just after
        // is the file looping or restarting at its end, never the viewer's.
        let mut near_end: Option<tokio::time::Instant> = None;
        let mut viewer_pressed = false;
        let mut waiting: Vec<kaeri_core::stream::Subtitle> = Vec::new();
        // Stats for nerds, open as the window left it.
        let mut stats = StatsWatch::new(player.stats);
        // What the stats are made from beside the player's figures, as it stands now.
        macro_rules! playing {
            () => {
                Playing {
                    picture: &player.picture,
                    source: source.as_ref(),
                    stream,
                    streams,
                    index,
                    paused: tracker.is_paused(),
                    buffering,
                }
            };
        }

        let outcome = loop {
            // Controls and events are interleaved rather than polled in turn: a keystroke must
            // not wait on the next position tick, and a position tick must not wait on a
            // keystroke.
            let event = tokio::select! {
                event = player.events.recv() => match event {
                    Some(event) => event,
                    // The channel closing means mpv exited.
                    None => break FileOutcome::Ended {
                        watched: ending,
                        complete: false,
                        exited: true,
                        stopped,
                        quit: link.has_quit(),
                        no_frames: !ever_played,
                        errored: false,
                        at: tracker.position(),
                        duration: tracker.duration(),
                    },
                },
                // Only armed until the first frame arrives, so this cannot fire mid-episode
                // during a legitimate pause — mpv keeps reporting `time-pos` while paused.
                _ = tokio::time::sleep(FIRST_FRAME_TIMEOUT), if !ever_played && !warned => {
                    // How to stop it is the front end's to say: the terminal's `x`.
                    let notice = Notice::alert(Msg::NoticePlayerNotPlaying {
                        seconds: FIRST_FRAME_TIMEOUT.as_secs() as i64,
                    });
                    let _ = tx.send(Event::Toast(notice.with_hint(NoticeHint::StopPlayback)));
                    // Deliberately not a stop. mpv may still be buffering a slow torrent, and
                    // killing it would turn a wait into a failure; the user now knows and can
                    // stop it.
                    warned = true;
                    self.servers.late();
                    continue;
                }
                skipped = async { skipping.as_mut().expect("guarded").changed().await },
                    if skipping.is_some() && !ever_played =>
                {
                    match skipped {
                        // The engine has gone on to a newer playback: no skip is coming.
                        Err(_) => skipping = None,
                        Ok(()) if streams.len() > 1 || settings.further.beyond(streams) => {
                            tracing::info!(provider = %stream.provider_id, "skipped before its first frame");
                            break FileOutcome::Skipped;
                        }
                        Ok(()) => tracing::info!("a skip with no other stream to go to"),
                    }
                    continue;
                }
                heard = async { news.as_mut().expect("guarded").recv().await }, if news.is_some() => {
                    match heard {
                        // The engine let go of this playback's door: no switch is coming.
                        None => news = None,
                        Some(SwitchNews::Finding(to)) => {
                            self.say_switch(SourceSwitch::Finding { to: to.clone() });
                            self.finding = Some(to);
                        }
                        // Only the release asked for last: one asked past is let go.
                        Some(SwitchNews::Found(to, found)) if self.finding.as_ref() == Some(&to) => {
                            self.finding = None;
                            if !found.is_empty() {
                                let at = ever_played.then(|| tracker.position());
                                break FileOutcome::Swap { to, streams: found, at };
                            }
                        }
                        Some(SwitchNews::Failed(to, reason)) if self.finding.as_ref() == Some(&to) => {
                            self.finding = None;
                            tracing::info!(provider = %to.provider_id, "a switch found nothing; playing on");
                            let text = self.switch_failed(&to, stream);
                            let at = tracker.position();
                            self.say_switch(SourceSwitch::Failed { to, at, text, reason: Some(reason) });
                        }
                        Some(_) => {}
                    }
                    continue;
                }
                fetched = async { still_fetch.as_mut().expect("guarded").await },
                    if still_fetch.is_some() =>
                {
                    still_fetch = None;
                    self.still = fetched.ok().flatten();
                    if let Some(next) = self.up_next() {
                        let _ = link.overlay(next).await;
                    }
                    continue;
                }
                _ = pace_tick.tick(), if !ever_played => {
                    if stream.kind == StreamKind::TorrentHttp {
                        if let Some(pace) = settings.swarm.pace(&stream.url) {
                            say(
                                StartStep::Swarm {
                                    peers: pace.peers,
                                    bytes_per_second: pace.bytes_per_second,
                                },
                                None,
                            );
                        }
                    } else {
                        // Answered as a sampled figure, which is said below.
                        let _ = link.sample(vec!["cache-speed".to_owned()]).await;
                    }
                    continue;
                }
                _ = picture_tick.tick() => {
                    // What the player holds and the pace kept back, now due: when nothing
                    // more arrives, as once the whole file is held.
                    let now = clock.elapsed().as_secs_f64();
                    if let Some(ranges) = buffered.due(now, tracker.is_paused()) {
                        let _ = link.overlay(Overlay::Buffered(ranges)).await;
                    }
                    let picture = &mut player.picture;
                    let mut changed = false;
                    // Battery about once a minute: cheap, but a subprocess on macOS.
                    if picture.battery_checked.is_none_or(|t| t.elapsed() >= BATTERY_POLL) {
                        picture.battery_checked = Some(tokio::time::Instant::now());
                        let power = std::sync::Arc::clone(&self.power);
                        let on = tokio::task::spawn_blocking(move || power.on_battery())
                            .await
                            .ok()
                            .flatten()
                            .unwrap_or(false);
                        changed |= std::mem::replace(&mut picture.on_battery, on) != on;
                    }
                    // Fed once a second, and only while a chain runs: drops with no shaders
                    // are not ours to fix.
                    if !picture.applied.is_empty() && ever_played {
                        let time = picture.clock.elapsed().as_secs_f64();
                        let held = tracker.is_paused() || buffering || seeking;
                        changed |= picture.watch(time, drops, held, tracker.position());
                    }
                    if changed {
                        self.apply_picture(&mut player.picture, link, source.as_ref(), streams, index, true).await;
                    }
                    // The TV's summary, said as it changes; the open panel says it with its rows.
                    if !stats.is_open() {
                        let said = self.stats(&stats, &playing!(), false);
                        if stats.summary_changed(&said) {
                            let _ = link.overlay(Overlay::Stats(said)).await;
                        }
                    }
                    continue;
                }
                _ = tokio::time::sleep_until(
                    seat_sent.map_or_else(tokio::time::Instant::now, |sent| sent + SEAT_REPORTS),
                ), if seat_owed && !seeking && ever_played =>
                {
                    seat_owed = false;
                    if let Some(seat) = &seat {
                        seat_sent = Some(tokio::time::Instant::now());
                        seat.report(SeatReport::Sample {
                            position: place_now(&tracker, placed_at, buffering || seeking),
                            paused: tracker.is_paused(),
                            speed: tracker.speed(),
                            seeked: std::mem::take(&mut viewer_seeked),
                            pressed: std::mem::take(&mut viewer_pressed),
                            asked: std::mem::take(&mut viewer_asked),
                            last: false,
                        });
                    }
                    continue;
                }
                // The open panel: the player asked for its figures, then the rows said.
                _ = tokio::time::sleep_until(stats.due().unwrap_or_else(tokio::time::Instant::now)),
                    if stats.is_open() =>
                {
                    if stats.turn() {
                        let _ = link.sample(sampled()).await;
                    } else {
                        let said = self.stats(&stats, &playing!(), true);
                        stats.summary_changed(&said);
                        let _ = link.overlay(Overlay::Stats(said)).await;
                    }
                    continue;
                }
                _ = stall_tick.tick(), if stalled_since.is_some() => {
                    let held = stalled_since.map(|t| t.elapsed()).unwrap_or_default();
                    if held >= STALL_PROMPT && !stall_dismissed {
                        let _ = link.overlay(Overlay::Stall { seconds: held.as_secs() }).await;
                        stall_shown = true;
                    }
                    continue;
                }
                // A subtitle track that arrived after the file opened: given to the player now,
                // or as the file loads, which it has to be loaded for.
                subtitle = async {
                    match late.as_mut() {
                        Some(late) => late.next().await,
                        None => None,
                    }
                }, if late.is_some() => {
                    match subtitle {
                        Some(subtitle) if loaded => add_subtitle(link, &subtitle).await,
                        Some(subtitle) => waiting.push(subtitle),
                        None => late = None,
                    }
                    continue;
                }
                found = async { finder.as_mut().expect("guarded").next().await },
                    if finder.as_ref().is_some_and(super::found::Finder::is_open) =>
                {
                    if let Some(found) = found {
                        self.found.retain(|s| s.kind != found.interval.kind);
                        self.found.push(found.interval);
                        tracker.set_found(self.found.clone());
                    }
                    continue;
                }
                // The room's cues wait in their queue until the file has loaded: a seek or a pause
                // before then fails in the player, and its own start would undo it.
                cue = async { seat.as_mut().expect("guarded").cue().await }, if seat.is_some() && (loaded || ever_played) => {
                    match cue {
                        Some(cue) => {
                            // Only while the player is still opening: a chat line minutes in
                            // never opens it again.
                            let opening = first_frame.is_none_or(|at| {
                                at.elapsed() < Duration::from_millis(OPENING_FOR_MS)
                            });
                            if opening {
                                first_cue.get_or_insert_with(tokio::time::Instant::now);
                            }
                            if let SeatCue::Seek { to, cue: Some(id) } = &cue {
                                room_cue = Some((*id, *to));
                                // Paused at the target already: no frame will come to say it
                                // (session F51), so it is ready now.
                                if ever_played
                                    && !seeking
                                    && !buffering
                                    && tracker.is_paused()
                                    && (tracker.position() - to).abs() <= 1.5
                                    && let Some(seat) = &seat
                                {
                                    room_cue = None;
                                    seat.report(SeatReport::Ready { cue: Some(*id) });
                                }
                            }
                            match &cue {
                                SeatCue::Seek { to, .. } => {
                                    cued_seek = Some((*to, tokio::time::Instant::now()));
                                    outran = None;
                                }
                                // A pause the player will already be in says nothing back:
                                // nothing to wait for. "Already" is after the cues still to be
                                // echoed, not the player's last word (session F109: the room's
                                // wait paused and played 33 ms apart; the play found the player
                                // still playing, forgot the pause, and both echoes went out as
                                // the viewer's presses, to every seat and back).
                                SeatCue::Pause(p) => {
                                    cued_pauses.retain(|(_, at)| {
                                        at.elapsed() < Duration::from_millis(CUED_FOR_MS)
                                    });
                                    let will_be = cued_pauses
                                        .last()
                                        .map_or_else(|| tracker.is_paused(), |(q, _)| *q);
                                    if will_be != *p {
                                        cued_pauses.push((*p, tokio::time::Instant::now()));
                                    }
                                }
                                SeatCue::Speed(rate) => player.room_speed = *rate != 1.0,
                                _ => {}
                            }
                            apply_cue(link, cue).await;
                        }
                        // The party is over: this plays on as a private session, from here.
                        None => {
                            seat = None;
                            self.in_party = false;
                            if std::mem::take(&mut player.room_speed) {
                                let _ = link.set("speed", 1.0.into()).await;
                            }
                            // Nothing the room cued is waited on any more; a next room starts
                            // afresh.
                            (room_cue, cued_seek, seeking_to, first_cue) = (None, None, None, None);
                            (seeking_cue, outran) = (None, None);
                            cued_pauses.clear();
                            (viewer_seeked, viewer_pressed) = (false, false);
                        }
                    }
                    continue;
                }
                opened = parties.changed(), if seat.is_none() && parties_open => {
                    if opened.is_err() {
                        parties_open = false;
                        continue;
                    }
                    #[cfg(feature = "testing")]
                    if let Some(late) = crate::playback::seat::seat_late(
                        context.anilist_id.get(),
                        &context.episode,
                    ) {
                        tokio::time::sleep(late).await;
                    }
                    seat = settings.party.seat();
                    self.in_party = seat.is_some();
                    seated_playing = ever_played;
                    if let Some(seat) = &seat {
                        seat.report(self.seat_playing(tracker.duration()));
                        seat_length = tracker.duration().is_some();
                        if ever_played {
                            seat.report(SeatReport::Sample {
                                position: place_now(&tracker, placed_at, buffering || seeking),
                                paused: tracker.is_paused(),
                                speed: tracker.speed(),
                                seeked: false,
                                pressed: false,
                                asked: false,
                                last: false,
                            });
                        }
                    }
                    continue;
                }
                command = commands.recv(), if self.controls_open => {
                    match command {
                        Some(PlayerCommand::Handover(successor)) => {
                            // Flush what was watched before the window changes hands.
                            self.record_actions(&mut tracker, &PlaybackEvent::Ended { complete: false }, stream, ever_played, &mut committed, &mut ending).await;
                            let _ = tx.send(Event::EpisodeLeft {
                                id: context.anilist_id,
                                episode: context.episode.clone(),
                                position: tracker.position(),
                                duration: tracker.duration(),
                                watched: ending.unwrap_or(false),
                            });
                            break FileOutcome::Handover(successor);
                        }
                        Some(PlayerCommand::Episodes { rows, next }) => {
                            if let Some(url) = self.learn_episodes(rows, next)
                                && still_fetch.is_none()
                                && self.still.is_none()
                            {
                                still_fetch = Some(tokio::spawn(fetch_still(
                                    self.http.clone(),
                                    url,
                                    self.scratch.clone(),
                                )));
                            }
                            let info = context.episode_info(&self.episodes);
                            let _ = link.overlay(Overlay::Episode(info)).await;
                            if let Some(next) = self.up_next() {
                                let _ = link.overlay(next).await;
                            }
                            let menus = self.menus(streams, index);
                            let _ = link.overlay(Overlay::Menus(menus)).await;
                            continue;
                        }
                        Some(PlayerCommand::Step(delta)) => {
                            self.step(delta, link, true).await;
                            continue;
                        }
                        // A pick in a hosted player's own menus: the engine selects it and
                        // keeps it, rather than waiting to read it back.
                        Some(PlayerCommand::ChooseTrack { kind, id }) => {
                            let kind = match kind {
                                TrackChoice::Audio => kaeri_playback::tracks::TrackKind::Audio,
                                TrackChoice::Subtitle => kaeri_playback::tracks::TrackKind::Sub,
                            };
                            for action in player.tracks.viewer_chose(kind, id) {
                                self.apply_track(action, link).await;
                            }
                            continue;
                        }
                        Some(PlayerCommand::SubtitleDelay { seconds }) => {
                            let now = std::time::Instant::now();
                            for action in player.tracks.viewer_delay(seconds, now) {
                                self.apply_track(action, link).await;
                            }
                            continue;
                        }
                        Some(PlayerCommand::Stats(open)) => {
                            player.stats = open;
                            stats.open(open);
                            if !open {
                                let said = self.stats(&stats, &playing!(), false);
                                let _ = link.overlay(Overlay::Stats(said)).await;
                            }
                            continue;
                        }
                        // Read as the panel stands, so the copy is what the viewer sees.
                        Some(PlayerCommand::CopyStats { about }) => {
                            let said = self.stats(&stats, &playing!(), true);
                            let text = crate::playback::stats::copy_text(&said.rows, &about);
                            let _ = tx.send(Event::Clipboard { text });
                            continue;
                        }
                        // The server this is read from was bound again: the same stream, opened
                        // again where it plays, as a switch in place would.
                        Some(PlayerCommand::Reload) => {
                            break FileOutcome::Switch { to: index, at: tracker.position() };
                        }
                        // Marking skip times. What it changes of the skips is said as any change
                        // is, after an event; said here too, as a paused player sends none.
                        Some(command) if super::marking::is_marking(&command) => {
                            self.mark_command(command, link, &mut tracker).await;
                            if marked.as_deref() != Some(tracker.skips()) {
                                marked = Some(tracker.skips().to_vec());
                                let _ = link.overlay(Overlay::Timeline(tracker.skips().to_vec())).await;
                            }
                            continue;
                        }
                        // What the viewer did in a hosted player's own interface: read as the
                        // companion's word for the same is.
                        Some(command) => match from_the_player(command) {
                            Ok(script) => PlaybackEvent::Script(script),
                            Err(command) => {
                                stopped |= matches!(command, PlayerCommand::Stop);
                                let position = tracker.position();
                                // A skip by hand, which may have been past an opening.
                                if loaded {
                                    match command {
                                        PlayerCommand::Seek(by) => self.sought(position, position + by),
                                        PlayerCommand::SeekTo(to) => self.sought(position, to),
                                        _ => {}
                                    }
                                }
                                // The viewer's own seek, said by the app's controls: the room's,
                                // whatever the player then says or leaves out. A cued seek the
                                // player never said `seeking` for would otherwise take it for the
                                // room's own for 10 s (`CUED_FOR_MS`), and the room would pull
                                // the player back.
                                if loaded
                                    && seat.is_some()
                                    && matches!(command, PlayerCommand::Seek(_) | PlayerCommand::SeekTo(_))
                                {
                                    viewer_seeked = true;
                                    viewer_asked = true;
                                    cued_seek = None;
                                }
                                if let Some(command) =
                                    aimed(command, loaded, position, tracker.duration())
                                {
                                    apply_command(link, command).await;
                                }
                                continue;
                            }
                        },
                        // The UI is going away. mpv keeps playing until it ends on its own.
                        None => {
                            self.controls_open = false;
                            continue;
                        }
                    }
                }
            };

            // A window that played another file reports its positions until it is told to load
            // this one, and those reports can still be on their way when this playback takes
            // the window: the last episode's place at the end, or where Next was pressed. Read
            // as this file's, they wrote this episode as finished at the last one's position and
            // kept it finished until its playback ended. A position is this file's once it has
            // loaded; a window that played nothing before has no other file to hear from, and
            // its load can come before the reader attaches.
            if reused && !loaded && matches!(event, PlaybackEvent::Progress { .. }) {
                continue;
            }

            // The stats take their figures from what the player says; what is read for them
            // alone goes no further.
            stats.observe(&event);
            if let PlaybackEvent::Sampled { name, value } = &event {
                if !ever_played
                    && name == "cache-speed"
                    && stream.kind != StreamKind::TorrentHttp
                    && let Some(speed) = value.as_f64().filter(|s| s.is_finite() && *s >= 0.0)
                {
                    say(StartStep::Speed { bytes_per_second: speed as u64 }, None);
                }
                continue;
            }

            // Tracks first, and for every event: the policy reads the clock off each one.
            let track_input = match &event {
                PlaybackEvent::TrackList(list) => {
                    Some(TrackInput::TrackList(kaeri_playback::tracks::parse_track_list(list)))
                }
                PlaybackEvent::Aid(id) => Some(TrackInput::Aid(*id)),
                PlaybackEvent::Sid(id) => Some(TrackInput::Sid(*id)),
                PlaybackEvent::SubDelay(delay) => Some(TrackInput::SubDelay(*delay)),
                PlaybackEvent::Loaded => Some(TrackInput::FileLoaded),
                PlaybackEvent::Ended { .. } | PlaybackEvent::Replaced => {
                    Some(TrackInput::EndFile)
                }
                PlaybackEvent::Progress { .. } => Some(TrackInput::Tick),
                _ => None,
            };
            if let Some(input) = track_input {
                for action in player.tracks.observe(&input, std::time::Instant::now()) {
                    self.apply_track(action, link).await;
                }
            }

            match &event {
                PlaybackEvent::VideoParams(_) | PlaybackEvent::VideoTrack(_) => {
                    match &event {
                        PlaybackEvent::VideoParams(params) => video_params = params.clone(),
                        PlaybackEvent::VideoTrack(track) => video_track = Some(track.clone()),
                        _ => {}
                    }
                    // Only a change in size or kind matters; HDR10+ restates video-params with
                    // fresh scene metadata on every frame.
                    let fresh = read_source(&video_params, video_track.as_ref());
                    if fresh.is_some() && fresh != source {
                        source = fresh;
                        self.hdr = source.and_then(|s| s.hdr);
                        self.apply_picture(
                            &mut player.picture,
                            link,
                            source.as_ref(),
                            streams,
                            index,
                            false,
                        )
                        .await;
                    }
                    continue;
                }
                PlaybackEvent::Display {
                    width,
                    height,
                    compute,
                    software,
                    older_renderer,
                    ..
                } => {
                    player.picture.display = Some(shaders::Display {
                        width: *width,
                        height: *height,
                        compute: *compute,
                        software: *software,
                        older_renderer: *older_renderer,
                    });
                    self.apply_picture(
                        &mut player.picture,
                        link,
                        source.as_ref(),
                        streams,
                        index,
                        false,
                    )
                    .await;
                    continue;
                }
                PlaybackEvent::FrameDrops(count) => {
                    drops = *count;
                    continue;
                }
                // The renderer gave up on a hook of the chain: the chain does not run as chosen.
                // The file the hook belongs to is remembered for the app's run, and the chooser
                // passes over every chain with it, here and in any later window (F78). A hook no
                // shader here describes is put down to the chain's lead network, once per
                // window: it may be late news of a chain already replaced. A hook of a chain
                // replaced since is late news, and changes nothing.
                PlaybackEvent::HookDisabled(hook) => {
                    let picture = &mut player.picture;
                    let running = |file: &str| {
                        picture.applied.iter().any(|path| {
                            std::path::Path::new(path).file_name().is_some_and(|n| n == file)
                        })
                    };
                    let ours = match shaders::hook_file(hook) {
                        Some(file) => running(file),
                        None => !picture.applied.is_empty() && picture.failed.is_none(),
                    };
                    if !ours || picture.failed.as_ref() == Some(&picture.applied) {
                        continue;
                    }
                    let file = shaders::hook_file(hook)
                        .or_else(|| shaders::lead_network(&picture.applied));
                    let eased = match file {
                        Some(file) => {
                            picture.renderer.refuse(file);
                            true
                        }
                        // Nothing to name: the window steps down as the governor steps it.
                        None => picture.governor.step_down().is_some(),
                    };
                    if eased {
                        tracing::warn!(%hook, ?file, "the renderer disabled a shader hook; easing");
                        picture.failed = Some(picture.applied.clone());
                        self.apply_picture(
                            &mut player.picture,
                            link,
                            source.as_ref(),
                            streams,
                            index,
                            true,
                        )
                        .await;
                    }
                    continue;
                }
                PlaybackEvent::Seeking(now) => {
                    seeking = *now;
                    // Opening ends with the first cue's window, or, when the room never had to
                    // cue this player, its first frame's.
                    let opening_from = first_cue.or(first_frame);
                    let opened = ever_played
                        && (seated_playing
                            || opening_from.is_some_and(|at| {
                                at.elapsed() >= Duration::from_millis(OPENING_FOR_MS)
                            }));
                    let looped = near_end.is_some_and(|at| {
                        at.elapsed() < Duration::from_millis(LOOPED_WITHIN_MS)
                    });
                    // A seek the room cued moments ago is the room's; any other, the viewer's.
                    if *now {
                        let taken = cued_seek.take().filter(|(_, at)| {
                            at.elapsed() < Duration::from_millis(CUED_FOR_MS)
                        });
                        let cued = taken.is_some();
                        seeking_to = taken.map(|(to, _)| to);
                        seeking_cue = taken.map(|(to, at)| (to, at, tracker.position()));
                        viewer_seeked |= !cued && opened && !looped;
                    }
                    // Taken for the room's, a seek that landed away from both the room's place
                    // and where it began was the viewer's, let go in the moment before the
                    // player took the room's own (session F121: the scrub's `seeking` came
                    // first, and the room's seek after it read as the viewer's, on the room's
                    // place: the scrub was lost). The room's seek is still to come. A place not
                    // yet said is where the seek began, and decides nothing.
                    let mut viewers_landing = false;
                    if !*now && let Some((to, at, from)) = seeking_cue.take() {
                        let here = tracker.position();
                        if (here - to).abs() > 1.5
                            && (here - from).abs() > 1.5
                            && opened
                            && !looped
                        {
                            viewer_seeked = true;
                            viewers_landing = true;
                            cued_seek = Some((to, at));
                            outran = Some(here);
                        } else if let Some(back) = outran.take() {
                            // The room's seek, landed after the viewer's: back to theirs, as the
                            // room's own move, never a seek of the viewer's again.
                            cued_seek = Some((back, tokio::time::Instant::now()));
                            if let Err(e) = link.seek(back, true).await {
                                tracing::debug!(error = %e, "the player did not take the viewer's place back");
                            }
                        }
                    }
                    if !*now {
                        seeking_to = None;
                    }
                    // The viewer's seek landed: its place is owed even with no tick after it.
                    seat_owed |= !*now && viewer_seeked && seat.is_some();
                    // The seek landed: ready for the room's wait at its first frame there.
                    if !*now
                        && !buffering
                        && !viewers_landing
                        && let Some(seat) = &seat
                        && let Some((id, _)) = room_cue.take()
                    {
                        seat.report(SeatReport::Ready { cue: Some(id) });
                    }
                    continue;
                }
                PlaybackEvent::Script(ScriptEvent::Choose(Choice::Upscaling(id))) => {
                    if let Some(look) = Look::from_id(id) {
                        self.look = look;
                        // A look picked starts at full budget and tries every shader again,
                        // those the renderer refused this run too: the GPU or its driver may
                        // have changed. The governor earns its steps again.
                        player.picture.governor.reset();
                        player.picture.failed = None;
                        player.picture.renderer.clear();
                        self.apply_picture(
                            &mut player.picture,
                            link,
                            source.as_ref(),
                            streams,
                            index,
                            false,
                        )
                        .await;
                        let _ = tx.send(Event::PlayerUpscaling(id.clone()));
                    }
                    continue;
                }
                PlaybackEvent::Script(ScriptEvent::Choose(Choice::ToneMapping(id))) => {
                    let _ = link.set("tone-mapping", id.clone().into()).await;
                    self.tone_mapping = id.clone();
                    let _ = link.overlay(Overlay::Menus(self.menus(streams, index))).await;
                    let _ = tx.send(Event::PlayerToneMapping(id.clone()));
                    continue;
                }
                PlaybackEvent::Script(script) => {
                    if let Some(outcome) = self
                        .answer(script, link, &mut tracker, &mut last_skip, streams, index)
                        .await
                    {
                        break outcome;
                    }
                    match script {
                        ScriptEvent::StallWait => {
                            stall_dismissed = true;
                            let _ = link.overlay(Overlay::StallCleared).await;
                        }
                        // With no other stream in the pool, the sources beyond it are asked, and
                        // with none of those, the same stream opens again where it was.
                        ScriptEvent::StallSwitch => {
                            let stalled = ServerFailure::Stalled;
                            self.servers.failed(self.store, &streams[index], stalled);
                            break FileOutcome::Stalled { at: tracker.position() };
                        }
                        _ => {}
                    }
                    continue;
                }
                PlaybackEvent::Loaded => {
                    // A cast took them with the file: its tracks are fixed at the load.
                    if !link.subtitles_with_load()
                        && let Err(e) =
                            add_subtitles(link, stream, settings.subtitle_language.as_deref())
                                .await
                    {
                        tracing::debug!(error = %e, "could not attach external subtitles");
                    }
                    loaded = true;
                    // The speed a party left the window at is never this file's.
                    if std::mem::take(&mut player.room_speed) {
                        let _ = link.set("speed", 1.0.into()).await;
                    }
                    for subtitle in waiting.drain(..) {
                        add_subtitle(link, &subtitle).await;
                    }
                }
                PlaybackEvent::Buffering(held) => {
                    buffering = *held;
                    if ever_played && let Some(seat) = &seat {
                        seat.report(SeatReport::Stalled(*held));
                    }
                    if *held && ever_played {
                        stalled_since.get_or_insert_with(tokio::time::Instant::now);
                    } else if !*held {
                        stalled_since = None;
                        stall_dismissed = false;
                        if std::mem::take(&mut stall_shown) {
                            let _ = link.overlay(Overlay::StallCleared).await;
                        }
                    }
                }
                // A number only while playback waits on the cache, which before the first frame
                // a torrent's start does (the player is told to fill it first).
                PlaybackEvent::BufferFill(percent) => {
                    if buffering && !ever_played {
                        say(
                            StartStep::Buffering { percent: u32::from(*percent) },
                            Some(Msg::StartBuffering),
                        );
                    }
                }
                PlaybackEvent::Cached(ranges) => {
                    let now = clock.elapsed().as_secs_f64();
                    if let Some(ranges) =
                        buffered.offer(ranges.clone(), now, tracker.is_paused())
                    {
                        let _ = link.overlay(Overlay::Buffered(ranges)).await;
                    }
                    continue;
                }
                // Our own `loadfile` ending the file it replaced; nothing to record.
                PlaybackEvent::Replaced => continue,
                PlaybackEvent::Progress { position, duration } => {
                    placed_at = tokio::time::Instant::now();
                    if duration.is_some_and(|length| *position >= length - END_SECONDS) {
                        near_end = Some(tokio::time::Instant::now());
                    }
                    if let Some(next) = duration.and_then(|length| self.learn_length(length)) {
                        let _ = link.overlay(next).await;
                    }
                    self.maybe_prefetch(*position, *duration);
                    if let Some(length) = *duration {
                        // The tail is tapped once the length places it.
                        if let Some(windows) = finder.as_mut().and_then(|f| f.length(length)) {
                            let windows = serde_json::Value::String(windows);
                            let _ = link.set("demuxer-audio-tap-windows", windows).await;
                        }
                        if let Some(kept) = found_kept.take() {
                            self.use_kept_found(kept, length, &mut tracker);
                        }
                    }
                    if !ever_played {
                        ever_played = true;
                        first_frame = Some(tokio::time::Instant::now());
                        // A switch lands with this frame, or one that failed is back on what
                        // played before.
                        if let Some(switching) = self.switching.take() {
                            // A release or the other version replaces the streams that played:
                            // Sources lists its own.
                            let version = switching.to.translation;
                            if switching.to.release.is_some() || version.is_some() {
                                self.pool_from = switching.streams.start;
                                // The torrents it replaced are let go now, not when this file
                                // is over: they would go on fetching beside it.
                                let replaced = &streams[..switching.streams.start];
                                for old in replaced.iter().filter(|old| {
                                    old.kind == StreamKind::TorrentHttp && old.url != stream.url
                                }) {
                                    settings.swarm.let_go(&old.url);
                                }
                                let menus = self.menus(streams, index);
                                let _ = link.overlay(Overlay::Menus(menus)).await;
                            }
                            self.said_source.clone_from(&switching.to.provider_id);
                            self.say_switch(SourceSwitch::Landed {
                                to: switching.to,
                                at: switching.at,
                            });
                            if let Some(version) = version {
                                let said = match version {
                                    Translation::Sub => Msg::NoticeAudioNowSubbed,
                                    Translation::Dub => Msg::NoticeAudioNowDubbed,
                                };
                                let _ = tx.send(Event::Toast(Notice::info(said)));
                            }
                        }
                        if let Some(failed) = self.restoring.take() {
                            self.say_switch(failed);
                        }
                        // The engine moved on to another source by itself: a stream that showed
                        // no video, broke off or stalled. What names the source playing follows.
                        if stream.provider_id != self.said_source {
                            self.said_source.clone_from(&stream.provider_id);
                            self.say_switch(SourceSwitch::Landed {
                                to: SwitchTo {
                                    provider_id: stream.provider_id.clone(),
                                    name: self.source_name(stream),
                                    stream: Some(index.to_string()),
                                    ..SwitchTo::default()
                                },
                                at: *position,
                            });
                        }
                        // A skip from here on is not this file's: the screen offers none.
                        if let Some(skipping) = skipping.as_mut() {
                            skipping.mark_unchanged();
                        }
                        let _ = link.overlay(Overlay::Playing).await;
                        self.servers.served(self.store, &streams[index]);
                        // Beside the server's first frame, the time from the roll-on.
                        self.settings.ahead.landed();
                        // A stream that took over from one that broke off says so as it lands.
                        if let Some(from) = self.failed_over_from.take() {
                            let source = self.source_name(stream);
                            let said = if from == stream.provider_id {
                                Msg::NoticeFailedOverSameSource { source }
                            } else {
                                Msg::NoticeFailedOver { source }
                            };
                            let _ = tx.send(Event::Toast(Notice::info(said)));
                        }
                    }
                    // Mirror position to the UI so Now Playing can render without querying mpv —
                    // but only when the rendered value would actually change. mpv reports
                    // `time-pos` about thirty times a second (measured), and every update redraws
                    // the terminal.
                    let whole = position.floor();
                    if whole != shown_second || duration.is_some() != shown_duration {
                        shown_second = whole;
                        shown_duration = duration.is_some();
                        let _ = tx.send(Event::Playback {
                            position: *position,
                            duration: *duration,
                            paused: tracker.is_paused(),
                        });
                        // Rides the same whole-second throttle, and the presence paces itself
                        // beyond it: Discord rate-limits updates, and a bar that is still right
                        // needs none.
                        // Private, a media server is told nothing of it, as a tracker is not.
                        let held = settings.privacy.holds();
                        if let Some(report) = report.as_mut().filter(|_| !held) {
                            report.observe(*position, tracker.is_paused());
                        }
                        let head = Playhead {
                            position: *position,
                            duration: *duration,
                            speed: tracker.speed(),
                            paused: tracker.is_paused(),
                            buffering,
                        };
                        rpc.observe(head, held).await;
                    }
                }
                _ => {}
            }

            // A pause the player says it is already in changed nothing: no press, and no echo of
            // a cue (a player may say its state again, unasked: session F109, t1's scrub during a
            // wait, a play said while playing counted as the viewer's, and its sample ended the
            // room's wait).
            let pause_changed =
                !matches!(event, PlaybackEvent::Paused(p) if p == tracker.is_paused());
            let file_ended = matches!(event, PlaybackEvent::Ended { .. });
            for action in tracker.observe(&event) {
                match action {
                    Action::OfferSkip { kind, to } => {
                        let to = skip_target(to, tracker.duration());
                        // Personal auto-skip stays off in a room: its seek would move everyone.
                        if tracker.auto_skips_kind(kind) && !self.in_party {
                            let from = tracker.position();
                            let _ = link.seek(to, true).await;
                            let _ = link.overlay(Overlay::Skipped { kind, from, to }).await;
                            last_skip = Some(kind);
                            self.skipped(kind, to, &tracker).await;
                        } else if settings.skip_button {
                            // On the video, not the terminal: the viewer is looking at it.
                            let _ = link.overlay(Overlay::SkipOffer { kind, to }).await;
                        } else {
                            // No button wanted, and no skip on its own: nothing to say.
                            continue;
                        }
                        let _ = tx.send(Event::SkipAvailable { kind: offered(kind), to });
                    }
                    Action::ClearSkip => {
                        let _ = link.overlay(Overlay::SkipCleared).await;
                        let _ = tx.send(Event::SkipCleared);
                    }
                    // A file that never played says nothing of where the episode was left: a
                    // cast stopped before it loaded would write its start over the position
                    // kept.
                    Action::Record { completed: false, .. } if !ever_played => {}
                    other => {
                        let watched_secs = tracker.watched_secs();
                        self.act(
                            other,
                            watched_secs,
                            link,
                            stream,
                            &mut committed,
                            &mut ending,
                        )
                        .await;
                    }
                }
            }

            // The party hears where the player is: a pause, a resume or a new speed at once, and
            // the position as it plays, a few times a second. Not before the first frame, when
            // the position is only where the player was asked to start.
            if let Some(seat) = &seat
                && ever_played
            {
                if !seat_length && tracker.duration().is_some() {
                    seat_length = true;
                    seat.report(self.seat_playing(tracker.duration()));
                }
                let now = tokio::time::Instant::now();
                let due = match event {
                    PlaybackEvent::Paused(_) | PlaybackEvent::Speed(_) => true,
                    PlaybackEvent::Progress { .. } => {
                        seat_sent.is_none_or(|sent| now.duration_since(sent) >= SEAT_REPORTS)
                    }
                    _ => false,
                };
                seat_owed |= !due && matches!(event, PlaybackEvent::Progress { .. });
                // An in-buffer seek can land without a `seeking` change: a frame at the target is
                // the room's Ready too.
                // A frame at the room's seek target with no `seeking`: it landed quietly, and
                // the viewer's next seek is theirs.
                // At once: a paused player says its new place once and then nothing. Should
                // its `seeking` still follow, the seek it then reads as the viewer's goes toward
                // the room's place, which is never taken for theirs.
                if let Some((to, _)) = cued_seek
                    && matches!(event, PlaybackEvent::Progress { .. })
                    && !seeking
                    && (tracker.position() - to).abs() <= 1.5
                {
                    cued_seek = None;
                }
                // A pause at the target is its last word there too: a paused player sends no
                // frame (session F51).
                if let Some((id, to)) = room_cue
                    && matches!(
                        event,
                        PlaybackEvent::Progress { .. } | PlaybackEvent::Paused(true)
                    )
                    && !seeking
                    && !buffering
                    && (tracker.position() - to).abs() <= 1.5
                {
                    room_cue = None;
                    seat.report(SeatReport::Ready { cue: Some(id) });
                }
                // The player's word of the state before a cued pause can still be on its way:
                // while the cue is fresh, neither that word nor the cued one is the viewer's.
                // An echo of a cued state takes it and any cued before it off the list (the player
                // may say only the last of a quick pair).
                if let PlaybackEvent::Paused(p) = &event
                    && pause_changed
                {
                    cued_pauses
                        .retain(|(_, at)| at.elapsed() < Duration::from_millis(CUED_FOR_MS));
                    if cued_pauses.is_empty() {
                        viewer_pressed = true;
                    } else if let Some(i) = cued_pauses.iter().position(|(want, _)| want == p) {
                        cued_pauses.drain(..=i);
                    }
                }
                if due {
                    seat_owed = false;
                    seat_sent = Some(now);
                    seat.report(SeatReport::Sample {
                        position: tracker.position(),
                        paused: tracker.is_paused(),
                        speed: tracker.speed(),
                        seeked: std::mem::take(&mut viewer_seeked),
                        pressed: std::mem::take(&mut viewer_pressed),
                        asked: std::mem::take(&mut viewer_asked),
                        last: false,
                    });
                }
            }

            // A pause, a stall or a new speed is said at once, where the position has not moved
            // to bring the next tick: the tracker has just taken it in.
            if matches!(
                event,
                PlaybackEvent::Paused(_)
                    | PlaybackEvent::Speed(_)
                    | PlaybackEvent::Buffering(_)
            ) {
                let head = Playhead {
                    position: tracker.position(),
                    duration: tracker.duration(),
                    speed: tracker.speed(),
                    paused: tracker.is_paused(),
                    buffering,
                };
                rpc.observe(head, settings.privacy.holds()).await;
            }

            // The file's own chapters arrive once it is playing, and outrank aniskip's times.
            // Up Next and the look-ahead for the next episode both hang off where the ending
            // starts, so they move with it.
            if tracker.skips() != self.skips.as_slice() {
                self.skips = tracker.skips().to_vec();
                if let Some(next) = self.up_next() {
                    let _ = link.overlay(next).await;
                }
            }
            if matches!(event, PlaybackEvent::Progress { .. }) {
                self.mark_progress(link, &tracker).await;
            }
            // The seek bar marks the same segments: said for the file once, then as they change.
            if marked.as_deref() != Some(tracker.skips()) {
                marked = Some(tracker.skips().to_vec());
                let _ = link.overlay(Overlay::Timeline(tracker.skips().to_vec())).await;
            }
            // Play carrying on says what the player came to hold while paused.
            if matches!(event, PlaybackEvent::Paused(false))
                && let Some(ranges) = buffered.resumed(clock.elapsed().as_secs_f64())
            {
                let _ = link.overlay(Overlay::Buffered(ranges)).await;
            }

            if let PlaybackEvent::Ended { complete } = event
                && file_ended
            {
                // In a room, the last word of where the player was: at its file's end. A seek
                // straight to the end goes from seeking to end-file, and the samples held while
                // it sought never went (session F71): this one carries the viewer's seek to the
                // room, and the place the seat ended at.
                if complete
                    && ever_played
                    && let Some(seat) = &seat
                {
                    let at = tracker.position();
                    // A seek taken for the room's that ended the file, cued anywhere but its
                    // end, was the viewer's to the end (t26 on F71: a drag to the end within
                    // moments of a pause the room cued a seek for was lost, and the seat read
                    // Player closed).
                    let to_the_end = seeking
                        && seeking_to
                            .zip(tracker.duration())
                            .is_some_and(|(to, length)| to < length - END_SECONDS);
                    seat.report(SeatReport::Sample {
                        position: tracker.duration().map_or(at, |d| d.max(at)),
                        paused: tracker.is_paused(),
                        speed: tracker.speed(),
                        seeked: std::mem::take(&mut viewer_seeked) || to_the_end,
                        pressed: std::mem::take(&mut viewer_pressed),
                        asked: std::mem::take(&mut viewer_asked),
                        last: true,
                    });
                }
                // `end-file` for a quit arrives before the socket closes, so the window is
                // already as good as gone when mpv says it is quitting.
                break FileOutcome::Ended {
                    watched: ending,
                    complete,
                    exited: !link.is_alive() || link.has_quit(),
                    stopped,
                    quit: link.has_quit(),
                    no_frames: !ever_played,
                    errored: link.ended_in_error(),
                    at: tracker.position(),
                    duration: tracker.duration(),
                };
            }
        };

        // An unfinished fetch carries over to the next stream this playback tries, and the seat
        // with it.
        self.still_fetch = still_fetch;
        self.seat = seat;
        self.skipping = skipping;
        self.news = news;
        // Cleared before anything else, so quitting never leaves a stale "watching" up.
        rpc.finish().await;
        if let Some(report) = report.filter(|_| !settings.privacy.holds()) {
            report.finish(tracker.position());
        }
        let _ = link.overlay(Overlay::SkipCleared).await;
        outcome
    }
}

impl Run<'_> {
    /// What the party is told plays: the episode and its title, from which the party writes the
    /// name the room sees, never the stream's address.
    fn seat_playing(&self, duration: Option<f64>) -> SeatReport {
        let context = self.context;
        SeatReport::Playing {
            id: context.anilist_id,
            episode: context.episode.clone(),
            name: context.title.clone(),
            duration,
        }
    }
}

/// Where a player that last said its place at `placed_at` is now: that place, and what it has
/// played since unless paused or `held` (seeking, buffering). A sample sent between the
/// player's own reports would otherwise give the room a place as old as the last one (session
/// F108: a room started from the player sat that far behind it for good).
fn place_now(tracker: &PlaybackTracker, placed_at: tokio::time::Instant, held: bool) -> f64 {
    if tracker.is_paused() || held {
        return tracker.position();
    }
    tracker.position() + placed_at.elapsed().as_secs_f64() * tracker.speed()
}

/// Do what the party asks of the player.
async fn apply_cue(link: &dyn PlayerLink, cue: SeatCue) {
    let done = match cue {
        SeatCue::Pause(paused) => link.set("pause", paused.into()).await,
        SeatCue::Seek { to, .. } => link.seek(to, true).await,
        SeatCue::Speed(speed) => link.set("speed", speed.into()).await,
        SeatCue::Notice(text) => {
            // The room's own line: an app keeps it from taking the player's alert's place.
            let level = kaeri_playback::companion::Level::Info;
            link.overlay(Overlay::Toast { text, level, from_room: true }).await
        }
        SeatCue::Chat { who, you, text, notice } => {
            link.overlay(Overlay::ChatLine { who, you, text, notice }).await
        }
        SeatCue::Reaction { who, reaction } => {
            link.overlay(Overlay::Reaction { who, reaction }).await
        }
        SeatCue::ChatCleared => link.overlay(Overlay::ChatCleared).await,
    };
    if let Err(e) = done {
        tracing::debug!(error = %e, "the player did not take what the party asked");
    }
}

/// What the viewer did in a player's own interface, when `command` says so, as mpv's companion
/// would have said it; any other command back as it was.
fn from_the_player(command: PlayerCommand) -> Result<ScriptEvent, PlayerCommand> {
    use kaeri_model::hosted::PlayerChoice;
    Ok(match command {
        PlayerCommand::TakeSkip => ScriptEvent::Skip,
        PlayerCommand::UndoSkip { to } => ScriptEvent::UndoSkip { to },
        PlayerCommand::PlayNext => ScriptEvent::PlayNext,
        PlayerCommand::CancelNext => ScriptEvent::CancelNext,
        PlayerCommand::StallSwitch => ScriptEvent::StallSwitch,
        PlayerCommand::StallWait => ScriptEvent::StallWait,
        PlayerCommand::NightMode(on) => ScriptEvent::Choose(Choice::NightMode(on)),
        PlayerCommand::Upscaling(id) => ScriptEvent::Choose(Choice::Upscaling(id)),
        PlayerCommand::Choose(choice) => ScriptEvent::Choose(match choice {
            PlayerChoice::Episode(number) => Choice::Episode(number),
            PlayerChoice::Source(id) => Choice::Source(id),
            PlayerChoice::Translation(translation) => {
                Choice::Translation(translation.as_str().to_owned())
            }
            PlayerChoice::ToneMapping(id) => Choice::ToneMapping(id),
        }),
        other => return Err(other),
    })
}

/// Attach one external subtitle track that arrived late to the loaded file.
async fn add_subtitle(link: &dyn PlayerLink, subtitle: &kaeri_core::stream::Subtitle) {
    let language = (!subtitle.language.is_empty()).then(|| subtitle.language.clone());
    if let Err(e) = link.add_subtitle(&subtitle.url, language.clone(), language).await {
        tracing::debug!(error = %e, "could not attach a late subtitle");
    }
}

/// Attach a stream's external subtitle tracks to the loaded file, the preferred language first:
/// with nothing better to go on, a player selects the first track it is given.
async fn add_subtitles(
    link: &dyn PlayerLink,
    stream: &Stream,
    subtitle_language: Option<&str>,
) -> Result<(), LinkError> {
    for subtitle in
        kaeri_playback::protocol::subtitle_order(&stream.subtitles, subtitle_language)
    {
        let language = (!subtitle.language.is_empty()).then(|| subtitle.language.clone());
        link.add_subtitle(&subtitle.url, language.clone(), language).await?;
    }
    Ok(())
}
