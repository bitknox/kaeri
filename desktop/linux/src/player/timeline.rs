//! The timeline's extras: the opening and ending marked as segments on the track, read from
//! the chapters mpv has (the stream's own, or the ones the engine writes), and the seek preview,
//! a second mpv core on the same stream that shows the frame under the pointer.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use gtk::gdk;
use kaeri_i18n::t;
use kaeri_model::{
    room::RoomReactionMark,
    subtitle_lift::{SubtitleFrame, SubtitlePlacement, subtitle_lift},
    subtitle_style::{SubtitleStyle, mpv_subtitle_options},
};
use kaeri_mpv_host::Mpv;
use serde_json::{Value, json};

use crate::{fit::Fit, say, video};

/// A stretch of the timeline the chapters name.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Opening,
    Ending,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    pub kind: Kind,
    pub start: f64,
    pub end: f64,
}

/// What a chapter's name says it is, as the Mac reads it: "Opening", "OP", "NCOP1", "Intro".
fn kind(title: &str) -> Option<Kind> {
    let name = title.trim().to_lowercase();
    if ["op", "opening", "intro"].contains(&name.as_str()) || name.starts_with("ncop") {
        Some(Kind::Opening)
    } else if ["ed", "ending", "outro"].contains(&name.as_str()) || name.starts_with("nced") {
        Some(Kind::Ending)
    } else {
        None
    }
}

/// mpv's `chapter-list`, as names and times.
pub fn chapters(list: &Value) -> Vec<(String, f64)> {
    list.as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|c| {
                    let time = c.get("time")?.as_f64()?;
                    let title = c.get("title").and_then(Value::as_str).unwrap_or_default();
                    Some((title.to_owned(), time))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The engine's openings and endings as segments.
pub fn from_marks(marks: &[kaeri_model::playback::TimelineMark]) -> Vec<Segment> {
    use kaeri_model::playback::SkipKind;
    marks
        .iter()
        .map(|m| Segment {
            kind: match m.kind {
                // A recap is drawn in water as the opening is.
                SkipKind::Opening | SkipKind::Recap => Kind::Opening,
                SkipKind::Ending => Kind::Ending,
            },
            start: m.start,
            end: m.end,
        })
        .collect()
}

/// The openings and endings, each running to the next chapter or the end.
pub fn segments(chapters: &[(String, f64)], duration: f64) -> Vec<Segment> {
    if duration <= 0.0 {
        return Vec::new();
    }
    let mut sorted: Vec<_> = chapters.iter().filter(|(_, t)| *t < duration).collect();
    sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
    sorted
        .iter()
        .enumerate()
        .filter_map(|(at, (title, start))| {
            let kind = kind(title)?;
            let end = sorted.get(at + 1).map_or(duration, |next| next.1);
            Some(Segment { kind, start: *start, end })
        })
        .collect()
}

/// The scale's trough, where the track is drawn: its bounds in `within`'s coordinates.
fn trough(scale: &gtk::Scale, within: &impl IsA<gtk::Widget>) -> Option<gtk::graphene::Rect> {
    let mut child = scale.first_child();
    while let Some(widget) = child {
        if widget.css_name() == "trough" {
            return widget.compute_bounds(within);
        }
        child = widget.next_sibling();
    }
    None
}

/// The seek line's colours: silk, amber and water, the palette's.
const SILK: (f64, f64, f64) = (228.0 / 255.0, 224.0 / 255.0, 214.0 / 255.0);
const AMBER: (f64, f64, f64) = (242.0 / 255.0, 166.0 / 255.0, 75.0 / 255.0);
/// The unplayed line: the palette's control edge, 3.94:1 on the ground.
const EDGE: (f64, f64, f64) = (114.0 / 255.0, 120.0 / 255.0, 146.0 / 255.0);
const HAZE: (f64, f64, f64) = (163.0 / 255.0, 169.0 / 255.0, 196.0 / 255.0);
const WATER: (f64, f64, f64) = (127.0 / 255.0, 199.0 / 255.0, 217.0 / 255.0);
/// The line's thickness at rest and under the pointer, and the knob's radius.
const LINE: f64 = 4.0;
const LINE_HOVER: f64 = 6.0;
const KNOB: f64 = 6.0;

/// One stretch of the line between marks' edges: from, to, and whether a mark covers it.
pub fn pieces(segments: &[Segment], length: f64) -> Vec<(f64, f64, bool)> {
    if length <= 0.0 {
        return Vec::new();
    }
    let mut cuts: Vec<f64> = vec![0.0, length];
    for segment in segments {
        cuts.extend([segment.start.clamp(0.0, length), segment.end.clamp(0.0, length)]);
    }
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    cuts.windows(2)
        .map(|pair| {
            let middle = (pair[0] + pair[1]) / 2.0;
            let marked = segments.iter().any(|s| middle >= s.start && middle < s.end);
            (pair[0], pair[1], marked)
        })
        .collect()
}

/// A rounded bar from `x` `w` wide, on the line's middle at `cy`, `t` thick.
fn bar(cr: &gtk::cairo::Context, x: f64, cy: f64, w: f64, t: f64) {
    let r = (t / 2.0).min(w / 2.0).max(0.0);
    let (top, bottom) = (cy - t / 2.0, cy + t / 2.0);
    cr.new_sub_path();
    cr.arc(x + w - r, top + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
    cr.arc(x + w - r, bottom - r, r, 0.0, std::f64::consts::FRAC_PI_2);
    cr.arc(x + r, bottom - r, r, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
    cr.arc(x + r, top + r, r, std::f64::consts::PI, 3.0 * std::f64::consts::FRAC_PI_2);
    cr.close_path();
}

/// The timeline, drawn whole over a scale that keeps the input and what a screen reader hears:
/// silk at 22% split into stretches at each mark's edges with 2 px between them, what mpv holds
/// ahead in silk at 45%, played time amber, and openings and endings in water on top of all of
/// it, so a mark reads the same played or not. The line is 4 px, 6 px under the pointer, and the
/// knob shows only while the pointer is on it, a drag runs or the keyboard has it.
pub struct Marked {
    pub widget: gtk::Overlay,
    marks: gtk::DrawingArea,
    segments: Rc<RefCell<(Vec<Segment>, f64)>>,
    /// What the engine says is buffered, in seconds of the file.
    buffered: Rc<RefCell<Vec<(f64, f64)>>>,
    /// The stretch being marked, in seconds, drawn at half water until it is saved.
    provisional: Rc<Cell<Option<(f64, f64)>>>,
    /// Where the room reacted, as ticks over the line, and the line's width the last time it
    /// was drawn.
    reactions: Rc<RefCell<Vec<RoomReactionMark>>>,
    drawn_width: Rc<Cell<f64>>,
}

/// A reaction tick on the seek bar: where, and who reacted there.
#[derive(Debug, Clone, PartialEq)]
pub struct Tick {
    pub at: f64,
    pub names: Vec<String>,
}

impl Tick {
    /// The seek bar's label with the pointer near it at `clock`: "12:04 · Ren and Mika". The
    /// pointer's time, which the frame shows and a press goes to, with who reacted there, as a
    /// chapter adds its name; a merged tick spans several seconds (F55). The feed keeps each
    /// reaction's own moment.
    pub fn label_at(&self, clock: &str) -> String {
        let (first, rest) =
            self.names.split_first().map_or(("", &[][..]), |(f, r)| (f.as_str(), r));
        let names = match rest {
            [] => first.to_owned(),
            [second] => t::room_names_two(first, second),
            [second, third] => t::room_names_three(first, second, third),
            [second, more @ ..] => t::room_names_others(first, second, more.len() as i64),
        };
        t::room_tick_label(clock, &names)
    }
}

/// The reactions' marks as ticks on a line `width` px wide for an episode `duration` long:
/// marks within `near` px of the tick before them share it.
pub fn ticks(marks: &[RoomReactionMark], duration: f64, width: f64, near: f64) -> Vec<Tick> {
    if duration <= 0.0 || width <= 0.0 {
        return Vec::new();
    }
    let mut sorted: Vec<&RoomReactionMark> = marks.iter().collect();
    sorted.sort_by(|a, b| a.at.total_cmp(&b.at));
    let mut out: Vec<Tick> = Vec::new();
    for mark in sorted {
        // Your own reaction's tick names you: "12:04 · You and Ren".
        let name = if mark.you { crate::room::copy::you() } else { mark.from.clone() };
        let joins =
            out.last().is_some_and(|last| (mark.at - last.at) / duration * width <= near);
        if joins {
            let last = out.last_mut().expect("checked");
            if !last.names.contains(&name) {
                // You come first, as everywhere the room names you with others.
                if mark.you {
                    last.names.insert(0, name);
                } else {
                    last.names.push(name);
                }
            }
        } else {
            out.push(Tick { at: mark.at, names: vec![name] });
        }
    }
    out
}

impl Marked {
    pub fn new(scale: &gtk::Scale) -> Self {
        let marks = gtk::DrawingArea::new();
        marks.set_can_target(false);
        let segments: Rc<RefCell<(Vec<Segment>, f64)>> = Rc::default();
        let widget = gtk::Overlay::new();
        widget.set_hexpand(true);
        widget.set_child(Some(scale));
        widget.add_overlay(&marks);
        let buffered: Rc<RefCell<Vec<(f64, f64)>>> = Rc::default();
        let provisional: Rc<Cell<Option<(f64, f64)>>> = Rc::default();
        let reactions: Rc<RefCell<Vec<RoomReactionMark>>> = Rc::default();
        let drawn_width: Rc<Cell<f64>> = Rc::default();
        let thickness = Rc::new(Cell::new(LINE));
        let hovered = Rc::new(Cell::new(false));
        marks.set_draw_func({
            let segments = Rc::clone(&segments);
            let buffered = Rc::clone(&buffered);
            let provisional = Rc::clone(&provisional);
            let thickness = Rc::clone(&thickness);
            let hovered = Rc::clone(&hovered);
            let reactions = Rc::clone(&reactions);
            let drawn_width = Rc::clone(&drawn_width);
            let scale = scale.downgrade();
            move |area, cr, _, _| {
                let Some(scale) = scale.upgrade() else { return };
                let Some(track) = trough(&scale, area) else { return };
                let (x, w) = (f64::from(track.x()), f64::from(track.width()));
                let cy = f64::from(track.y()) + f64::from(track.height()) / 2.0;
                let t = thickness.get();
                let adjustment = scale.adjustment();
                let length = adjustment.upper() - adjustment.lower();
                let played = scale.value() - adjustment.lower();
                let at = |seconds: f64| x + w * (seconds / length.max(0.001)).clamp(0.0, 1.0);
                let rgba = |(r, g, b): (f64, f64, f64), a: f64| cr.set_source_rgba(r, g, b, a);
                let (segments, _) = &*segments.borrow();
                let mut stretches = pieces(segments, length);
                if stretches.is_empty() {
                    stretches.push((0.0, 1.0, false));
                }
                let last = stretches.len() - 1;
                for (index, (start, end, marked)) in stretches.iter().copied().enumerate() {
                    // A pixel off each inner edge: 2 px between two stretches.
                    let from = if length > 0.0 { at(start) } else { x };
                    let to = if length > 0.0 { at(end) } else { x + w };
                    let from = if index > 0 { from + 1.0 } else { from };
                    let to = if index < last { to - 1.0 } else { to };
                    if to - from < 0.5 {
                        continue;
                    }
                    let _ = cr.save();
                    bar(cr, from, cy, to - from, t);
                    cr.clip();
                    rgba(EDGE, 1.0);
                    let _ = cr.paint();
                    if length > 0.0 {
                        rgba(SILK, 0.45);
                        for (b_start, b_end) in buffered.borrow().iter() {
                            let (b_from, b_to) = (
                                at(*b_start - adjustment.lower()),
                                at(*b_end - adjustment.lower()),
                            );
                            if b_to > b_from {
                                cr.rectangle(b_from, cy - t, b_to - b_from, t * 2.0);
                                let _ = cr.fill();
                            }
                        }
                        let played_to = at(played);
                        if played_to > from {
                            rgba(AMBER, 1.0);
                            cr.rectangle(from, cy - t, played_to - from, t * 2.0);
                            let _ = cr.fill();
                        }
                    }
                    if marked {
                        rgba(WATER, 1.0);
                        let _ = cr.paint();
                    }
                    let _ = cr.restore();
                }
                if let Some((from, to)) = provisional.get()
                    && length > 0.0
                    && at(to) - at(from) >= 0.5
                {
                    let _ = cr.save();
                    bar(cr, at(from), cy, at(to) - at(from), t);
                    cr.clip();
                    rgba(WATER, 0.5);
                    let _ = cr.paint();
                    let _ = cr.restore();
                }
                // The room's reactions: haze ticks 2 by 5 px, 3 px above the line, ticks within
                // 4 px of each other as one.
                drawn_width.set(w);
                if length > 0.0 {
                    rgba(HAZE, 1.0);
                    for tick in ticks(&reactions.borrow(), length, w, 4.0) {
                        let tx = at(tick.at - adjustment.lower()).round();
                        cr.rectangle(tx - 1.0, cy - t - 3.0 - 5.0, 2.0, 5.0);
                        let _ = cr.fill();
                    }
                }
                let flags = scale.state_flags();
                let knob = hovered.get()
                    || flags.contains(gtk::StateFlags::ACTIVE)
                    || flags.contains(gtk::StateFlags::FOCUS_VISIBLE);
                if knob && length > 0.0 {
                    rgba(SILK, 1.0);
                    cr.arc(at(played), cy, KNOB, 0.0, std::f64::consts::TAU);
                    let _ = cr.fill();
                }
            }
        });
        // The line thickens under the pointer, with the quick spring, and the knob shows.
        let hover = gtk::EventControllerMotion::new();
        let grow = {
            let (marks, thickness, hovered) =
                (marks.clone(), Rc::clone(&thickness), Rc::clone(&hovered));
            let running: Rc<RefCell<Option<adw::SpringAnimation>>> = Rc::default();
            move |on: bool| {
                hovered.set(on);
                if let Some(old) = running.take() {
                    old.pause();
                }
                let target = adw::CallbackAnimationTarget::new({
                    let (marks, thickness) = (marks.clone(), Rc::clone(&thickness));
                    move |value| {
                        thickness.set(value);
                        marks.queue_draw();
                    }
                });
                let to = if on { LINE_HOVER } else { LINE };
                let animation = crate::motion::quick(&marks, thickness.get(), to, target);
                animation.play();
                running.replace(Some(animation));
            }
        };
        let grow = Rc::new(grow);
        hover.connect_enter({
            let grow = Rc::clone(&grow);
            move |_, _, _| grow(true)
        });
        hover.connect_leave(move |_| grow(false));
        scale.add_controller(hover);
        scale.connect_value_changed({
            let marks = marks.clone();
            move |_| marks.queue_draw()
        });
        scale.connect_state_flags_changed({
            let marks = marks.clone();
            move |_, _| marks.queue_draw()
        });
        Self { widget, marks, segments, buffered, provisional, reactions, drawn_width }
    }

    /// The played part moved: drawn again.
    pub fn moved(&self) {
        self.marks.queue_draw();
    }

    /// Draw `ranges` as what the player holds, whole, replacing what was drawn.
    pub fn set_buffered(&self, ranges: Vec<(f64, f64)>) {
        if *self.buffered.borrow() != ranges {
            self.buffered.replace(ranges);
            self.marks.queue_draw();
        }
    }

    /// Where the room reacted: drawn as ticks over the line.
    pub fn set_reactions(&self, marks: Vec<RoomReactionMark>) {
        if *self.reactions.borrow() != marks {
            self.reactions.replace(marks);
            self.marks.queue_draw();
        }
    }

    /// The tick within 6 px of `seconds` on a line `duration` long.
    pub fn tick_near(&self, seconds: f64, duration: f64) -> Option<Tick> {
        let width = self.drawn_width.get();
        if duration <= 0.0 || width <= 0.0 {
            return None;
        }
        tick_within_reach(
            ticks(&self.reactions.borrow(), duration, width, 4.0),
            seconds,
            duration,
            width,
        )
    }
}

/// Of `ticks` on a line `duration` long and `width` px wide, the nearest within 6 px of
/// `seconds`: not the first, which hid a closer tick behind it (F73).
fn tick_within_reach(
    ticks: Vec<Tick>,
    seconds: f64,
    duration: f64,
    width: f64,
) -> Option<Tick> {
    ticks
        .into_iter()
        .map(|tick| ((tick.at - seconds).abs() / duration * width, tick))
        .filter(|(px, _)| *px <= 6.0)
        .min_by(|(a, _), (b, _)| a.total_cmp(b))
        .map(|(_, tick)| tick)
}

/// A press and drag on the seek bar. Solo, every value it passes through seeks, and the
/// picture follows the thumb. In a room each seek is the room's, so a drag moves only the line
/// and the preview, and where it is let go is its one seek (F44).
#[derive(Debug, Default)]
pub struct Scrub {
    held: bool,
    pending: Option<f64>,
}

impl Scrub {
    /// The bar was pressed.
    pub fn press(&mut self) {
        self.held = true;
        self.pending = None;
    }

    /// The bar's value moved to `value`: the seek to send now, if any. In a room while held,
    /// none: it waits for the release.
    pub fn value(&mut self, value: f64, in_room: bool) -> Option<f64> {
        if in_room && self.held {
            self.pending = Some(value);
            None
        } else {
            Some(value)
        }
    }

    /// The bar was let go: the drag's one seek, when it held one back.
    pub fn release(&mut self) -> Option<f64> {
        self.held = false;
        self.pending.take()
    }
}

/// What the seek preview shows for the pointer at `seconds`: always the pointer's frame, and
/// near a tick its label at the pointer's time ("0:12 · You"), so the label, the frame and
/// where a press lands are one moment (F55).
pub fn preview_at(seconds: f64, tick: Option<&Tick>) -> (f64, Option<String>) {
    (seconds, tick.map(|tick| tick.label_at(&say::clock(seconds))))
}

impl Marked {
    /// Draw the stretch being marked, or nothing.
    pub fn set_provisional(&self, stretch: Option<(f64, f64)>) {
        if self.provisional.replace(stretch) != stretch {
            self.marks.queue_draw();
        }
    }

    /// Mark `segments` on a timeline `duration` long.
    pub fn set(&self, segments: Vec<Segment>, duration: f64) {
        let changed = {
            let now = self.segments.borrow();
            now.0 != segments || (now.1 - duration).abs() > 0.5
        };
        if changed {
            self.segments.replace((segments, duration));
            self.marks.queue_draw();
        }
    }

    /// Which segment `seconds` falls in, for the preview's line.
    pub fn at(&self, seconds: f64) -> Option<Kind> {
        let segments = self.segments.borrow();
        segments.0.iter().find(|s| seconds >= s.start && seconds < s.end).map(|s| s.kind)
    }
}

/// A stream's address and the per-file options it was opened with.
type Stream = (String, Vec<(String, String)>);

/// The seek preview: a popover over the timeline with the frame under the pointer and its time.
/// The preview's seeks. Keyframe seeks as the pointer moves, at most every 80 ms: fast, near
/// the place. The preview's mpv runs `hr-seek=no` for that speed, so a keyframe seek alone shows
/// the frame of the keyframe before the place: 0:59 showed 0:58. Once the pointer rests, one
/// exact seek to the newest place, never to one the pointer has left (F36).
#[derive(Debug, Default)]
pub struct PreviewSeeks {
    keyframe_at: Option<Instant>,
    newest: Option<(f64, Instant)>,
}

impl PreviewSeeks {
    /// How long the pointer rests before the exact seek.
    pub const REST: Duration = Duration::from_millis(180);
    const EVERY: Duration = Duration::from_millis(80);

    /// The pointer is at `seconds` at `now`: the keyframe seek to send now, if any.
    pub fn moved(&mut self, seconds: f64, now: Instant) -> Option<f64> {
        self.newest = Some((seconds, now));
        if self.keyframe_at.is_some_and(|at| now - at < Self::EVERY) {
            return None;
        }
        self.keyframe_at = Some(now);
        Some(seconds)
    }

    /// At `now`: the exact seek owed to the newest place, once the pointer has rested there.
    pub fn rested(&mut self, now: Instant) -> Option<f64> {
        let (seconds, at) = self.newest?;
        if now - at < Self::REST {
            return None;
        }
        self.newest = None;
        Some(seconds)
    }

    /// The preview went: nothing is owed.
    pub fn gone(&mut self) {
        self.newest = None;
    }
}

pub struct Preview {
    popover: gtk::Popover,
    time: gtk::Label,
    /// The preview's own mpv, drawn on the main thread like the player's: its commands go to
    /// its worker, never run here, where they could wait on a core waiting for a frame (F38).
    work: Option<std::sync::mpsc::Sender<PreviewJob>>,
    /// The stream it has open, and the options it was opened with.
    loaded: RefCell<Option<String>>,
    source: RefCell<Option<Stream>>,
    /// Its seeks: keyframe ones as the pointer moves, an exact one where it rests.
    seeks: Rc<RefCell<PreviewSeeks>>,
}

impl Preview {
    pub fn new(scale: &gtk::Scale, hwdec: bool) -> Rc<Self> {
        let options = [
            ("vo", "libmpv"),
            ("pause", "yes"),
            ("aid", "no"),
            ("sid", "no"),
            ("ao", "null"),
            ("audio", "no"),
            ("hr-seek", "no"),
            ("keep-open", "yes"),
            ("idle", "yes"),
            ("osc", "no"),
            ("ytdl", "no"),
            ("input-default-bindings", "no"),
            ("hwdec", if hwdec { "auto-safe" } else { "no" }),
            ("vd-lavc-fast", "yes"),
            ("vd-lavc-skiploopfilter", "all"),
            ("demuxer-readahead-secs", "2"),
            ("cache-pause", "no"),
        ];
        let mpv = match Mpv::new(options, "warn") {
            Ok(mpv) => Some(mpv),
            Err(e) => {
                tracing::warn!(error = %e, "no second mpv for the seek preview");
                None
            }
        };
        let frame = gtk::Box::new(gtk::Orientation::Vertical, 6);
        frame.add_css_class("seek-preview");
        if let Some(mpv) = &mpv {
            let area = video::video_area(mpv.clone(), || {});
            frame.append(&Fit::new(&area.widget, 16.0 / 9.0, 160, true, 0));
        }
        let time = gtk::Label::new(Some("0:00"));
        time.add_css_class("numeric");
        time.add_css_class("caption");
        frame.append(&time);
        let popover = gtk::Popover::builder()
            .child(&frame)
            .position(gtk::PositionType::Top)
            .autohide(false)
            .has_arrow(false)
            .can_target(false)
            .build();
        popover.add_css_class("osd");
        popover.set_parent(scale);
        Rc::new(Self {
            popover,
            time,
            work: mpv.map(preview_worker),
            loaded: RefCell::default(),
            source: RefCell::default(),
            seeks: Rc::default(),
        })
    }

    /// The stream playing, and the options it was opened with: what the preview opens.
    pub fn stream(&self, url: &str, options: Vec<(String, String)>) {
        self.source.replace(Some((url.to_owned(), options)));
    }

    /// Frames from `url` instead, for a torrent: what has downloaded so far.
    pub fn thumbnails(&self, url: Option<&str>) {
        if let Some(url) = url {
            let options =
                self.source.borrow().as_ref().map(|s| s.1.clone()).unwrap_or_default();
            self.source.replace(Some((url.to_owned(), options)));
        }
    }

    pub fn forget(&self) {
        self.popover.popdown();
        self.source.replace(None);
        if self.loaded.take().is_some()
            && let Some(work) = &self.work
        {
            let _ = work.send(PreviewJob::Command(vec!["stop".into()]));
        }
    }

    /// The frame and time at `seconds`, over the timeline at `x`, labelled `segment` if it is
    /// in one.
    pub fn show(&self, x: f64, seconds: f64, segment: Option<Kind>, tick: Option<String>) {
        let clock = say::clock(seconds);
        self.time.set_label(&match segment {
            _ if tick.is_some() => tick.unwrap_or_default(),
            Some(Kind::Opening) => t::player_time_opening(&clock),
            Some(Kind::Ending) => t::player_time_ending(&clock),
            None => clock,
        });
        self.popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, 0, 1, 1)));
        if !self.popover.is_visible() {
            self.popover.popup();
        }
        let Some(work) = &self.work else { return };
        let Some((url, options)) = self.source.borrow().clone() else { return };
        let seek = |seconds: f64, how: &str| {
            PreviewJob::Command(vec!["seek".into(), format!("{seconds:.2}"), how.into()])
        };
        if self.loaded.borrow().as_deref() != Some(url.as_str()) {
            let mut map = serde_json::Map::new();
            for (name, value) in options {
                // The resume point is the main player's; the preview seeks for itself.
                if name != "start" {
                    map.insert(name, Value::String(value));
                }
            }
            map.insert("start".into(), Value::String(format!("{seconds:.1}")));
            let load =
                json!({ "name": "loadfile", "url": url, "flags": "replace", "options": map });
            let _ = work.send(PreviewJob::Load(load));
            self.loaded.replace(Some(url));
            // It opens at the keyframe before the place, as a keyframe seek would: the exact
            // frame comes once the pointer rests, here too.
            let _ = self.seeks.borrow_mut().moved(seconds, Instant::now());
        } else if let Some(seconds) = self.seeks.borrow_mut().moved(seconds, Instant::now()) {
            let _ = work.send(seek(seconds, "absolute+keyframes"));
        }
        // Where the pointer rests, the exact frame: the newest place only.
        let seeks = Rc::downgrade(&self.seeks);
        let work = work.clone();
        gtk::glib::timeout_add_local_once(
            PreviewSeeks::REST + Duration::from_millis(10),
            move || {
                let Some(seeks) = seeks.upgrade() else { return };
                if let Some(seconds) = seeks.borrow_mut().rested(Instant::now()) {
                    let _ = work.send(seek(seconds, "absolute+exact"));
                }
            },
        );
    }

    /// The popover, while it shows, and where its top left is over `window`: centred on the
    /// point it points at, just above the timeline.
    pub fn placed(&self, window: &impl IsA<gtk::Widget>) -> Option<(gtk::Widget, f32, f32)> {
        if !self.popover.is_visible() {
            return None;
        }
        let scale = self.popover.parent()?;
        let at = self.popover.pointing_to().1;
        let origin =
            scale.compute_point(window, &gtk::graphene::Point::new(at.x() as f32, 0.0))?;
        let (width, height) = (self.popover.width() as f32, self.popover.height() as f32);
        Some((self.popover.clone().upcast(), origin.x() - width / 2.0, origin.y() - height))
    }

    pub fn hide(&self) {
        self.seeks.borrow_mut().gone();
        self.popover.popdown();
    }
}

/// Where on the timeline `x` is, as a time: by the trough, as the scale itself reads it.
pub fn time_at(scale: &gtk::Scale, x: f64) -> Option<f64> {
    let track = trough(scale, scale)?;
    let adjustment = scale.adjustment();
    let fraction =
        ((x - f64::from(track.x())) / f64::from(track.width()).max(1.0)).clamp(0.0, 1.0);
    Some(adjustment.lower() + fraction * (adjustment.upper() - adjustment.lower()))
}

/// Where on the timeline `fraction` of the way along is, in the scale's coordinates.
pub fn x_at(scale: &gtk::Scale, fraction: f64) -> Option<f64> {
    let track = trough(scale, scale)?;
    Some(f64::from(track.x()) + f64::from(track.width()) * fraction.clamp(0.0, 1.0))
}

/// What the seek preview's worker does with its mpv.
enum PreviewJob {
    Command(Vec<String>),
    Load(serde_json::Value),
}

/// The seek preview's worker: its mpv's commands, in order, off the main thread.
fn preview_worker(mpv: Mpv) -> std::sync::mpsc::Sender<PreviewJob> {
    let (tx, rx) = std::sync::mpsc::channel::<PreviewJob>();
    let spawned = std::thread::Builder::new().name("preview-mpv".into()).spawn(move || {
        for job in rx {
            match job {
                PreviewJob::Command(args) => {
                    let _ = mpv.command(&args.iter().map(String::as_str).collect::<Vec<_>>());
                }
                PreviewJob::Load(node) => {
                    if let Err(e) = mpv.command_node(&node) {
                        tracing::debug!(error = %e, "the seek preview did not open the stream");
                    }
                }
            }
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "no thread for the seek preview");
    }
    tx
}

/// Raise the subtitles clear of a bottom bar `bar` tall over a picture `height` tall, or put them
/// back with zero, over the viewer's own raise: the engine's `sub-pos` for both, at once, with no
/// animation. `placed` is mpv's `osd-dimensions` and where the track's lines rest.
pub fn lift_subtitles(
    player: &kaeri_mpv_host::Player,
    bar: i32,
    height: i32,
    style: Option<&SubtitleStyle>,
    placed: (Option<&SubtitleFrame>, &SubtitlePlacement),
) {
    let position = subtitle_position(bar, height, style, placed);
    // Set on the host's own thread, never on this one (F38).
    player.set_later("sub-pos", json!(position));
}

/// The `sub-pos` for [`lift_subtitles`]: the engine's lift, only as far as the subtitles need to
/// clear the bar.
fn subtitle_position(
    bar: i32,
    height: i32,
    style: Option<&SubtitleStyle>,
    (frame, placement): (Option<&SubtitleFrame>, &SubtitlePlacement),
) -> f64 {
    let controls = if height > 0 { f64::from(bar.max(0)) / f64::from(height) } else { 0.0 };
    let style = style.cloned().unwrap_or_default();
    let lift = subtitle_lift(&style, None, controls, frame, placement);
    mpv_subtitle_options(&style, None, lift)
        .into_iter()
        .find(|option| option.name == "sub-pos")
        .and_then(|option| option.value.parse().ok())
        .unwrap_or(100.0)
}

/// Every option that draws subtitles in `style`, the engine's own `mpv_subtitle_options`. Linux
/// has no system caption style, so none is handed in.
pub fn style_subtitles(player: &kaeri_mpv_host::Player, style: &SubtitleStyle, lift: f64) {
    // The bundled Zen Kaku Gothic New, which libass cannot find by itself. Each set on the
    // host's own thread, never on this one (F38).
    let fonts = crate::style::fonts_dir();
    if fonts.is_dir() {
        player.set_later("sub-fonts-dir", json!(fonts.display().to_string()));
    }
    for option in mpv_subtitle_options(style, None, lift) {
        player.set_later(&option.name, json!(option.value));
    }
}

#[cfg(test)]
mod tests {
    /// F36 (Linux): the preview's mpv runs keyframe seeks only (`hr-seek=no`), and nothing
    /// sought exactly once the pointer stopped, so 0:59 showed 0:58. Where it rests 180 ms, one
    /// exact seek, to the newest place only.
    #[test]
    fn a_resting_pointer_gets_one_exact_seek_to_the_newest_place() {
        use super::PreviewSeeks;
        use std::time::{Duration, Instant};
        let ms = |n: u64| Duration::from_millis(n);
        let t0 = Instant::now();
        let mut seeks = PreviewSeeks::default();
        // Moving: keyframe seeks at most every 80 ms, and no exact one yet.
        assert_eq!(seeks.moved(57.0, t0), Some(57.0));
        assert_eq!(seeks.moved(58.0, t0 + ms(40)), None);
        assert_eq!(seeks.rested(t0 + ms(100)), None, "not rested yet");
        assert_eq!(seeks.moved(59.0, t0 + ms(120)), Some(59.0));
        // Rested 180 ms at 0:59: exact there, once; never at a place the pointer left.
        assert_eq!(seeks.rested(t0 + ms(250)), None);
        assert_eq!(seeks.rested(t0 + ms(310)), Some(59.0));
        assert_eq!(seeks.rested(t0 + ms(400)), None, "once");
        // Hidden before it rests: nothing owed.
        assert_eq!(seeks.moved(80.0, t0 + ms(500)), Some(80.0));
        seeks.gone();
        assert_eq!(seeks.rested(t0 + ms(900)), None);
    }

    /// F44: in a room every seek is the room's, so a drag seeked at every value it passed:
    /// each spot was a viewer seek for everyone. In a room a drag seeks once, where it is let
    /// go; solo it still seeks as it goes.
    #[test]
    fn a_drag_in_a_room_seeks_once_where_it_is_let_go() {
        use super::Scrub;
        let mut scrub = Scrub::default();
        // Solo: every value seeks.
        scrub.press();
        assert_eq!(scrub.value(10.0, false), Some(10.0));
        assert_eq!(scrub.value(20.0, false), Some(20.0));
        assert_eq!(scrub.release(), None);
        // In a room: nothing while held, then the last value once.
        scrub.press();
        assert_eq!(scrub.value(30.0, true), None);
        assert_eq!(scrub.value(42.5, true), None);
        assert_eq!(scrub.release(), Some(42.5));
        assert_eq!(scrub.release(), None, "once");
        // A press let go without moving seeks nothing; a key's step (no press) seeks at once.
        scrub.press();
        assert_eq!(scrub.release(), None);
        assert_eq!(scrub.value(50.0, true), Some(50.0));
    }
    /// F73: the pointer took the first tick within 6 px, not the nearest, so in R1 the iPhone's
    /// tick 0.5 px away hid behind Ada's 5.8 px away. Two ticks 5 px apart: each is reached.
    #[test]
    fn the_pointer_takes_the_nearest_tick_within_reach() {
        use super::{Tick, tick_within_reach};
        let tick = |at: f64, name: &str| Tick { at, names: vec![name.into()] };
        // 1440 s over 960 px: 1.5 s a pixel, so Ada's and Ren's ticks are 5 px apart.
        let two = || vec![tick(720.0, "Ada"), tick(727.5, "Ren")];
        let near = |seconds: f64| {
            tick_within_reach(two(), seconds, 1440.0, 960.0).map(|t| t.names[0].clone())
        };
        assert_eq!(near(727.0).as_deref(), Some("Ren"), "Ren 0.3 px away, Ada 4.7 px");
        assert_eq!(near(721.0).as_deref(), Some("Ada"), "Ada 0.7 px away, Ren 4.3 px");
        assert_eq!(near(735.0).as_deref(), Some("Ren"), "only Ren within 6 px");
        assert_eq!(near(740.0), None, "none within 6 px");
    }

    #[test]
    fn marks_within_four_pixels_share_one_tick() {
        use super::{RoomReactionMark, ticks};
        let mark = |at: f64, from: &str| RoomReactionMark {
            at,
            from: from.into(),
            reaction: kaeri_model::room::Reaction::Laugh,
            clock: kaeri_model::room::clock(at),
            you: false,
        };
        // 1440 s over 960 px: 1.5 s a pixel.
        let marks =
            [mark(724.0, "Ren"), mark(204.0, "Sol"), mark(726.0, "Mika"), mark(468.0, "Ren")];
        let found = ticks(&marks, 1440.0, 960.0, 4.0);
        assert_eq!(found.len(), 3);
        assert_eq!(found[2].names, ["Ren", "Mika"]);
        assert_eq!(found[2].label_at("12:04"), "12:04 \u{b7} Ren and Mika");
        let apart = ticks(&marks, 1440.0, 960.0, 0.5);
        assert_eq!(apart.len(), 4);
    }

    /// F55: over a merged tick the label read its first reaction's time ("13:56 · You") while
    /// the pointer was at 14:02. The label, the frame and a press are the pointer's moment, and
    /// the tick adds who reacted there.
    #[test]
    fn near_a_tick_the_preview_is_the_pointers_moment_with_who_reacted() {
        use super::{Tick, preview_at};
        let tick = Tick { at: 836.0, names: vec!["Ren".into(), "Mika".into()] };
        let (at, label) = preview_at(842.4, Some(&tick));
        assert_eq!(at, 842.4, "the pointer's frame");
        assert_eq!(
            label.as_deref(),
            Some(
                kaeri_i18n::t::room_tick_label(
                    "14:02",
                    &kaeri_i18n::t::room_names_two("Ren", "Mika")
                )
                .as_str()
            )
        );
        assert_eq!(preview_at(12.0, None), (12.0, None));
    }

    /// F115: a merged tick with your own reaction in the middle read "19:15 · Android, You and
    /// Ada". You come first, as everywhere a room names you with others; the rest keep their order.
    #[test]
    fn a_merged_tick_names_you_first() {
        use super::{RoomReactionMark, ticks};
        let mark = |at: f64, from: &str, you: bool| RoomReactionMark {
            at,
            from: from.into(),
            reaction: kaeri_model::room::Reaction::Laugh,
            clock: kaeri_model::room::clock(at),
            you,
        };
        let you = crate::room::copy::you();
        let marks = [
            mark(1155.0, "Android", false),
            mark(1156.0, "Linux", true),
            mark(1157.0, "Ada", false),
        ];
        let found = ticks(&marks, 1440.0, 960.0, 4.0);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].names, [you.as_str(), "Android", "Ada"]);
    }

    #[test]
    fn your_own_mark_says_you() {
        use super::{RoomReactionMark, ticks};
        let mark = |at: f64, from: &str, you: bool| RoomReactionMark {
            at,
            from: from.into(),
            reaction: kaeri_model::room::Reaction::Laugh,
            clock: kaeri_model::room::clock(at),
            you,
        };
        let you = crate::room::copy::you();
        let alone = ticks(&[mark(724.0, "Ada", true)], 1440.0, 960.0, 4.0);
        assert_eq!(alone[0].label_at("12:04"), kaeri_i18n::t::room_tick_label("12:04", &you));
        let with =
            ticks(&[mark(724.0, "Ada", true), mark(725.0, "Ren", false)], 1440.0, 960.0, 4.0);
        assert_eq!(
            with[0].label_at("12:04"),
            kaeri_i18n::t::room_tick_label(
                "12:04",
                &kaeri_i18n::t::room_names_two(&you, "Ren")
            )
        );
    }

    use super::*;

    #[test]
    fn subtitles_already_clear_of_the_bar_stay_put() {
        let frame = SubtitleFrame { width: 1280.0, height: 720.0, ..SubtitleFrame::default() };
        // A bar 90 px tall over 720: plain subtitles rise by all of it, as before.
        let plain = subtitle_position(90, 720, None, (Some(&frame), &SubtitlePlacement::Plain));
        assert_eq!(plain, 88.0);
        // ASS placed high, 133 px up: nothing moves. Placed low: part of the way.
        let high = SubtitlePlacement::Styled { margin: 200.0, play_height: 1080.0 };
        assert_eq!(subtitle_position(90, 720, None, (Some(&frame), &high)), 100.0);
        let low = SubtitlePlacement::Styled { margin: 90.0, play_height: 1080.0 };
        let partly = subtitle_position(90, 720, None, (Some(&frame), &low));
        assert!(partly > 88.0 && partly < 100.0, "{partly}");
        // Not known yet: the whole bar.
        assert_eq!(subtitle_position(90, 720, None, (None, &SubtitlePlacement::Unknown)), 88.0);
        // The bar away: mpv's own place, with the viewer's raise.
        let raised = SubtitleStyle { raise: 6, ..SubtitleStyle::default() };
        assert_eq!(subtitle_position(0, 720, Some(&raised), (Some(&frame), &low)), 94.0);
    }

    #[test]
    fn the_engines_marks_become_segments() {
        use kaeri_model::playback::{SkipKind, TimelineMark};
        let marks = [
            TimelineMark { kind: SkipKind::Opening, start: 5.0, end: 90.0, origin: None },
            TimelineMark { kind: SkipKind::Ending, start: 1300.0, end: 1390.0, origin: None },
        ];
        assert_eq!(
            from_marks(&marks),
            [
                Segment { kind: Kind::Opening, start: 5.0, end: 90.0 },
                Segment { kind: Kind::Ending, start: 1300.0, end: 1390.0 },
            ]
        );
        assert!(from_marks(&[]).is_empty());
    }

    #[test]
    fn the_line_splits_at_each_marks_edges() {
        let marks = [
            Segment { kind: Kind::Opening, start: 90.0, end: 180.0 },
            Segment { kind: Kind::Ending, start: 1300.0, end: 1420.0 },
        ];
        assert_eq!(
            pieces(&marks, 1420.0),
            [
                (0.0, 90.0, false),
                (90.0, 180.0, true),
                (180.0, 1300.0, false),
                (1300.0, 1420.0, true)
            ]
        );
        assert_eq!(pieces(&[], 60.0), [(0.0, 60.0, false)]);
        assert!(pieces(&marks, 0.0).is_empty());
    }

    #[test]
    fn openings_and_endings_run_to_the_next_chapter() {
        let list = json!([
            { "title": "Episode", "time": 0.0 },
            { "title": "Opening", "time": 90.0 },
            { "title": "Episode", "time": 180.0 },
            { "title": "ED", "time": 1300.0 },
        ]);
        let chapters = chapters(&list);
        assert_eq!(
            segments(&chapters, 1420.0),
            [
                Segment { kind: Kind::Opening, start: 90.0, end: 180.0 },
                Segment { kind: Kind::Ending, start: 1300.0, end: 1420.0 },
            ]
        );
        assert!(segments(&chapters, 0.0).is_empty());
        assert_eq!(kind("NCOP1"), Some(Kind::Opening));
        assert_eq!(kind("Part B"), None);
    }
}
