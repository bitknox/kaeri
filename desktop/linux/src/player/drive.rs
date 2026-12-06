//! The cross-device room session's driver, in Fixtures builds only. `--drive <socket>` takes one
//! verb per connection and answers one line: `OK <verb> <epoch ms> [detail]` or
//! `FAIL <verb> <reason>`. Each verb does what a person would: it presses the room's own button,
//! types in its chat field or drags the seek bar, and waits for the app to show the result.
//! `session-drive` (the shell script beside the session's notes) launches the app, takes shots,
//! copies the logs and cuts the network; the rest it hands to this socket.

use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixListener,
    path::PathBuf,
    rc::{Rc, Weak},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use adw::prelude::*;
use gtk::glib;
use kaeri_core::ids::AnilistId;

use crate::{room::copy as c, window::Shell};

/// The room's title and episode unless the starter picks another: the same ids on every client.
const TITLE: u32 = 900_001;
const EPISODE: &str = "7";

type Ask = (String, std::sync::mpsc::Sender<String>);

/// Answer the session's verbs on `path`, on the main loop, one at a time.
pub fn listen(path: PathBuf, shell: Weak<Shell>) {
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(listener) => listener,
        Err(e) => {
            tracing::warn!(%e, path = %path.display(), "the session driver's socket");
            return;
        }
    };
    let (tx, rx) = async_channel::unbounded::<Ask>();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut line = String::new();
            if BufReader::new(&stream).read_line(&mut line).is_err() {
                continue;
            }
            let line = line.trim().to_owned();
            let verb = line.split_whitespace().next().unwrap_or_default().to_owned();
            let (reply, answer) = std::sync::mpsc::channel();
            if tx.send_blocking((line, reply)).is_err() {
                break;
            }
            let out = answer
                .recv_timeout(Duration::from_secs(25))
                .unwrap_or_else(|_| format!("FAIL {verb} no answer in 25 s")); // i18n-skip
            let _ = (&stream).write_all(format!("{out}\n").as_bytes());
        }
    });
    glib::MainContext::default().spawn_local(async move {
        while let Ok((line, reply)) = rx.recv().await {
            let (verb, arg) = line.split_once(' ').unwrap_or((line.as_str(), ""));
            let out = match shell.upgrade() {
                Some(shell) => run(&shell, verb, arg.trim()).await,
                None => Err("the window is gone".into()), // i18n-skip
            };
            let _ = reply.send(match out {
                Ok(detail) => format!("OK {verb} {} {detail}", now_ms()).trim_end().to_owned(), // i18n-skip
                Err(why) => format!("FAIL {verb} {why}"), // i18n-skip
            });
        }
    });
}

fn now_ms() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis())
}

async fn run(shell: &Rc<Shell>, verb: &str, arg: &str) -> Result<String, String> {
    let p = &shell.player;
    let root: gtk::Widget = shell.ctx.window.clone().upcast();
    match verb {
        // Watch together on the title's page: the episode plays and the room starts from it.
        "start" => {
            if p.room.in_room() {
                return Err("already in a room".into()); // i18n-skip
            }
            p.start_room(AnilistId::new(TITLE), EPISODE.into());
            if !until(20, || p.room.link().is_some()).await {
                return Err("no room with an invite in 20 s".into()); // i18n-skip
            }
            Ok(p.room.link().unwrap_or_default())
        }
        // The episode on its own, outside any room: Play on the title's page.
        "watch" => {
            if p.room.in_room() {
                return Err("in a room".into()); // i18n-skip
            }
            shell.ctx.hub.send(kaeri_model::command::Command::Play {
                id: AnilistId::new(TITLE),
                episode: EPISODE.into(),
                from_start: true,
                translation: None,
            });
            if !until(20, || p.state.borrow().position.is_some()).await {
                return Err("nothing playing after 20 s".into()); // i18n-skip
            }
            Ok(position(p))
        }
        // The invite as the system hands a link over, then Join the room.
        "join" => {
            if arg.is_empty() {
                return Err("join needs the invite".into()); // i18n-skip
            }
            shell.open_link(arg);
            let join = [c::join_room(), c::join_anyway()];
            if !until(20, || button(&root, &join).is_some()).await {
                return Err("no Join the room in 20 s".into()); // i18n-skip
            }
            if let Some(b) = button(&root, &join) {
                b.emit_clicked();
            }
            if !until(20, || p.room.joined()).await {
                return Err("Join pressed, not in the room after 20 s".into()); // i18n-skip
            }
            Ok(String::new())
        }
        "play" | "pause" => {
            let want = verb == "pause"; // i18n-skip
            if p.state.borrow().paused == want {
                return Ok("already".into()); // i18n-skip
            }
            p.ui.play.emit_clicked();
            if !until(6, || p.state.borrow().paused == want).await {
                return Err(format!("pressed, still {} after 6 s", says(want))); // i18n-skip
            }
            Ok(position(p))
        }
        // A drag on the seek bar, let go at `secs`.
        "seek" => {
            let secs: f64 = arg.parse().map_err(|_| "seek needs seconds".to_owned())?; // i18n-skip
            seek(p, secs);
            if !until(6, || near(p, secs)).await {
                return Err(format!("not near {secs} after 6 s: {}", position(p))); // i18n-skip
            }
            Ok(position(p))
        }
        "dont-wait" => press(p, &root, &[c::dont_wait()]).await.map(|()| String::new()),
        "chat" => {
            if p.room.chat_hidden() {
                return Err("chat is hidden in rooms".into()); // i18n-skip
            }
            // A line kept in the field after a refusal is the person's: never typed over.
            let (kept, wait) = p.room.column.field();
            if !kept.is_empty() {
                return Err(format!("Send waits {wait} s, the field keeps {kept:?}")); // i18n-skip
            }
            if !p.room.column.say(arg) {
                p.room.toggle.set_active(true);
                until(2, || p.room.column.say(arg)).await;
            }
            // The engine takes the line or refuses it at once; a refused one comes back.
            glib::timeout_future(Duration::from_millis(300)).await;
            let (kept, wait) = p.room.column.field();
            if !kept.is_empty() {
                return Err(format!("not sent: Send waits {wait} s, the line is kept")); // i18n-skip
            }
            Ok(if wait > 0 { format!("sent; Send waits {wait} s") } else { String::new() }) // i18n-skip
        }
        // Send pressed on the line the field keeps, as a person does once the wait is over.
        "send" => {
            let (kept, wait) = p.room.column.field();
            if kept.is_empty() {
                return Err("the field is empty".into()); // i18n-skip
            }
            if wait > 0 {
                return Err(format!("Send waits {wait} s")); // i18n-skip
            }
            p.room.column.send_kept();
            glib::timeout_future(Duration::from_millis(300)).await;
            let (kept, wait) = p.room.column.field();
            if !kept.is_empty() {
                return Err(format!("not sent: Send waits {wait} s, the line is kept")); // i18n-skip
            }
            Ok(String::new())
        }
        // A room's Up next on Linux counts down and plays by itself, with no Play now: the
        // player goes to 12 s before the end, where the episode rolls on.
        "next" => {
            let Some(end) = p.state.borrow().duration else {
                return Err("no episode playing".into()); // i18n-skip
            };
            seek(p, (end - 12.0).max(0.0));
            Ok("Up next plays by itself after the end".into()) // i18n-skip
        }
        "new-invite" => {
            let before = p.room.link();
            p.room.column.invite.popup();
            let renew = [c::new_invite()];
            until(2, || button(&root, &renew).is_some()).await;
            let Some(b) = button(&root, &renew) else {
                p.room.column.invite.popdown();
                return Err("no New invite in the invite popover".into()); // i18n-skip
            };
            b.emit_clicked();
            let changed =
                until(20, || p.room.link().is_some() && p.room.link() != before).await;
            p.room.column.invite.popdown();
            if !changed {
                return Err("the invite did not change in 20 s".into()); // i18n-skip
            }
            Ok(p.room.link().unwrap_or_default())
        }
        "leave" => {
            let leave = [c::room_leave()];
            if in_dialog(&root, &leave).is_none() {
                press(p, &root, &leave).await?;
            }
            if !until(3, || in_dialog(&root, &leave).is_some()).await {
                return Err("no Leave the room? dialog".into()); // i18n-skip
            }
            if let Some(b) = in_dialog(&root, &leave) {
                b.emit_clicked();
            }
            if !until(10, || !p.room.in_room()).await {
                return Err("still in the room after 10 s".into()); // i18n-skip
            }
            Ok(String::new())
        }
        // No window manager runs under Xvfb, so the window can't be minimized: it is hidden
        // (unmapped, as a minimized X11 window is) and shown again after `secs`.
        "background" => {
            let secs: u32 = arg.parse().unwrap_or(0);
            shell.ctx.window.set_visible(false);
            if secs > 0 {
                let window = shell.ctx.window.clone();
                glib::timeout_add_seconds_local_once(secs, move || window.present());
            }
            Ok(format!("hidden for {secs} s")) // i18n-skip
        }
        "foreground" => {
            shell.ctx.window.present();
            Ok(String::new())
        }
        // Ctrl+2: the Episodes and Sources panel on Sources.
        "sources" => {
            p.section_shortcut(2);
            if !until(3, || p.ui.side.is_open()).await {
                return Err("the panel didn't open".into()); // i18n-skip
            }
            Ok(String::new())
        }
        // A laugh, as the reactions' button sends it.
        "react" => {
            shell.ctx.hub.send(kaeri_model::command::Command::Room(
                kaeri_model::room::RoomCommand::React {
                    reaction: kaeri_model::room::Reaction::Laugh,
                },
            ));
            Ok(position(p))
        }
        "pos" => Ok(format!("{} {}", position(p), mpv_props(p).await)),
        // Where `secs` is on the seek bar, in the window's coordinates, with the controls up:
        // what `session-drive hover` moves the pointer to.
        "where" => {
            let secs: f64 = arg.parse().map_err(|_| "where needs seconds".to_owned())?; // i18n-skip
            let Some(duration) = p.state.borrow().duration.filter(|d| *d > 0.0) else {
                return Err("no episode playing".into()); // i18n-skip
            };
            p.wake();
            until(2, || p.ui.timeline.is_mapped()).await;
            let x = super::timeline::x_at(&p.ui.timeline, secs / duration)
                .ok_or_else(|| "no seek bar on screen".to_owned())?; // i18n-skip
            let y = f64::from(p.ui.timeline.height()) / 2.0;
            let at =
                p.ui.timeline
                    .compute_point(
                        &shell.ctx.window,
                        &gtk::graphene::Point::new(x as f32, y as f32),
                    )
                    .ok_or_else(|| "the seek bar is not in the window".to_owned())?; // i18n-skip
            // The window draws inside its surface past a frame and shadow: the pointer moves
            // in the surface's coordinates.
            let (dx, dy) = shell.ctx.window.surface_transform();
            Ok(format!("{:.0} {:.0}", f64::from(at.x()) + dx, f64::from(at.y()) + dy)) // i18n-skip
        }
        "link" => p.room.link().ok_or_else(|| "not in a room".into()), // i18n-skip
        // The room's conversation: its scroll, whether it follows, and its last row (F112).
        "feed" => Ok(p.room.column.feed_dump().to_string()),
        _ => Err("this verb is the script's, or unknown".into()), // i18n-skip
    }
}

fn says(paused: bool) -> &'static str {
    if paused { "playing" } else { "paused" } // i18n-skip
}

fn position(p: &super::PlayerView) -> String {
    let s = p.state.borrow();
    let room = p.room.in_room();
    // The speed button's text, and the rate mpv plays at (a room's nudge shows only in this).
    let shown = p.ui.speed.label().map(|l| l.to_string()).unwrap_or_default();
    let rate = s.speed.map_or("-".to_owned(), |r| format!("{r}"));
    let speed = format!("speed-shown={shown} rate={rate}"); // i18n-skip
    match s.position {
        Some(at) => format!("pos={at:.3} paused={} room={room} {speed}", s.paused), // i18n-skip
        None => format!("pos=- paused={} room={room} {speed}", s.paused),           // i18n-skip
    }
}

/// mpv's mute (`--muted`) and its clocks (F29), read on the host's thread and never on this one,
/// which draws mpv's frames (F38): `mute=Bool(true) time-pos=... audio-pts=... avsync=...`.
async fn mpv_props(p: &super::PlayerView) -> String {
    let Some(player) = p.player.as_ref() else { return String::new() };
    let mut said = Vec::new();
    for name in ["mute", "time-pos", "audio-pts", "avsync"] {
        let (tx, rx) = async_channel::bounded(1);
        player.get_answered(name, move |v| {
            let _ = tx.send_blocking(v);
        });
        let value = rx.recv().await.ok().flatten();
        said.push(format!("{name}={}", value.map_or("-".to_owned(), |v| format!("{v:?}")))); // i18n-skip
    }
    said.join(" ")
}

fn near(p: &super::PlayerView, secs: f64) -> bool {
    p.state.borrow().position.is_some_and(|at| (at - secs).abs() < 2.0)
}

/// What a drag on the seek bar does when it lets go at `secs`.
fn seek(p: &super::PlayerView, secs: f64) {
    let _ =
        p.ui.timeline.emit_by_name::<bool>("change-value", &[&gtk::ScrollType::Jump, &secs]);
}

/// The room's button labelled one of `labels`, on the status line or in the column, opening the
/// column when only it has the button.
async fn press(
    p: &super::PlayerView,
    root: &gtk::Widget,
    labels: &[String],
) -> Result<(), String> {
    if button(root, labels).is_none() {
        p.room.toggle.set_active(true);
        until(2, || button(root, labels).is_some()).await;
    }
    let b = button(root, labels).ok_or_else(|| format!("no {} on screen", labels[0]))?; // i18n-skip
    b.emit_clicked();
    Ok(())
}

/// A button on screen and enabled under `root`, labelled one of `labels`.
fn button(root: &gtk::Widget, labels: &[String]) -> Option<gtk::Button> {
    buttons(root, labels).next()
}

/// Such a button in a dialog over the window: an alert's answer.
fn in_dialog(root: &gtk::Widget, labels: &[String]) -> Option<gtk::Button> {
    buttons(root, labels).find(|b| b.ancestor(adw::Dialog::static_type()).is_some())
}

fn buttons(root: &gtk::Widget, labels: &[String]) -> impl Iterator<Item = gtk::Button> {
    let labels = labels.to_vec();
    widgets(root).into_iter().filter_map(|w| w.downcast::<gtk::Button>().ok()).filter(
        move |b| {
            b.is_mapped()
                && b.is_sensitive()
                && b.label().is_some_and(|l| labels.iter().any(|want| *want == l.as_str()))
        },
    )
}

fn widgets(root: &gtk::Widget) -> Vec<gtk::Widget> {
    let mut all = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(w) = stack.pop() {
        let mut child = w.first_child();
        while let Some(c) = child {
            child = c.next_sibling();
            stack.push(c);
        }
        all.push(w);
    }
    all
}

async fn until(secs: u64, f: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        if f() {
            return true;
        }
        if Instant::now() > end {
            return false;
        }
        glib::timeout_future(Duration::from_millis(100)).await;
    }
}
