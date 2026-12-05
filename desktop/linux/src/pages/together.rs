//! Watch together: the place in the main window. What it is, your room while you are in one
//! (Open the player, Leave…), and Join a room with an invite link. A room starts from an
//! episode, never empty: Watch together in the player or on a title's page.
//!
//! Recent rooms: the last ten, kept on this device; Rejoin joins one again without an invite.

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use kaeri_i18n::t;
use kaeri_model::{
    command::Command,
    event::Event,
    room::{RoomCommand, RoomLeftWhy, RoomRecent},
};

use crate::{
    room::{
        copy, dialogs,
        model::RoomView,
        place::{self, Place, PlaceAct, Recent},
        words,
    },
    widgets,
    window::Ctx,
};

struct Page {
    ctx: Rc<Ctx>,
    holder: gtk::Box,
    /// The invite joined from this page, until the room answers.
    joining: RefCell<Option<String>>,
    /// The pasted invite whose relays didn't answer.
    failed: RefCell<Option<String>>,
    /// The last ten rooms, newest first, as the engine last listed them.
    recent: RefCell<Vec<RoomRecent>>,
    /// The recent room being rejoined, until the room answers.
    rejoining: RefCell<Option<String>>,
    /// The recent room whose Rejoin nobody answered.
    rejoin_failed: RefCell<Option<String>>,
    /// What the last look into each recent room found, by room id.
    here: RefCell<std::collections::HashMap<String, String>>,
    /// What the place last drew, so a tick of the room's clock doesn't rebuild it.
    shown: RefCell<Option<String>>,
    /// Your room's card as drawn: its words and faces follow the room's clock in place.
    card: RefCell<Option<place::RoomCard>>,
}

pub fn build(ctx: &Rc<Ctx>) -> adw::NavigationPage {
    let holder = gtk::Box::new(gtk::Orientation::Vertical, 0);
    holder.set_vexpand(true);
    let page = Rc::new(Page {
        ctx: Rc::clone(ctx),
        holder: holder.clone(),
        joining: RefCell::default(),
        failed: RefCell::default(),
        recent: RefCell::default(),
        rejoining: RefCell::default(),
        rejoin_failed: RefCell::default(),
        here: RefCell::default(),
        shown: RefCell::default(),
        card: RefCell::default(),
    });
    page.refresh();
    // The failed invite's hint carries the haze in markup: drawn again when High Contrast
    // changes.
    crate::style::on_contrast_change(&holder, {
        let weak = Rc::downgrade(&page);
        move || {
            if let Some(page) = weak.upgrade() {
                page.shown.replace(None);
                page.refresh();
            }
        }
    });
    // Back on the place, the player closed and any invite it looked at went with it: a late
    // answer for that look no longer belongs to the form.
    holder.connect_map({
        let weak = Rc::downgrade(&page);
        move |_| {
            if let Some(page) = weak.upgrade() {
                page.joining.replace(None);
            }
        }
    });
    let weak = Rc::downgrade(&page);
    ctx.hub.listen(move |event| {
        let Some(page) = weak.upgrade() else { return };
        match event {
            Event::RoomJoined(_) => {
                page.joining.replace(None);
                page.failed.replace(None);
                page.rejoining.replace(None);
                page.rejoin_failed.replace(None);
            }
            Event::RoomLeft { why } => {
                // A Rejoin that never got in. Join on an invite is a look, answered below.
                let rejoined = page.rejoining.take();
                let failed =
                    matches!(why, RoomLeftWhy::Unreachable | RoomLeftWhy::Failed { .. });
                if failed && rejoined.is_some() {
                    page.rejoin_failed.replace(rejoined);
                }
                // A room left is a recent room now, or a newer one.
                page.ctx.hub.send(Command::Room(RoomCommand::LoadRecent));
            }
            // A look found nothing: shown only for the look waited on, the invite pasted here
            // or the recent room's Rejoin.
            Event::RoomLookFailed { invite: Some(invite), .. } => {
                if page.joining.borrow().as_deref() != Some(invite.as_str()) {
                    return;
                }
                let joined = page.joining.take();
                page.failed.replace(joined);
            }
            // A Rejoin or a look-in that found nobody: the row says so, with Try again.
            Event::RoomLookFailed { room_id, invite: None, .. } => {
                let rejoined = page.rejoining.borrow().as_deref() == Some(room_id.as_str());
                let looked = page.recent.borrow().iter().any(|r| &r.room_id == room_id);
                if !rejoined && !looked {
                    return;
                }
                page.rejoining.replace(None);
                page.here.borrow_mut().remove(room_id);
                page.rejoin_failed.replace(Some(room_id.clone()));
            }
            // A look into a recent room: who is there now. A failed Rejoin's row returns to
            // Rejoin on the next look-in.
            Event::RoomGlimpse(glimpse) => {
                // The pasted invite's look came back: it reached the room, so it didn't fail.
                if let Some(invite) = &glimpse.invite {
                    if page.joining.borrow().as_deref() == Some(invite.as_str()) {
                        page.joining.replace(None);
                    }
                    return;
                }
                let Some(room_id) = &glimpse.room_id else { return };
                let names: Vec<&str> = glimpse
                    .members
                    .iter()
                    .filter(|m| !m.you)
                    .map(|m| m.name.as_str())
                    .collect();
                page.here.borrow_mut().insert(room_id.clone(), copy::here(&names));
                if page.rejoin_failed.borrow().as_deref() == Some(room_id.as_str()) {
                    page.rejoin_failed.replace(None);
                }
            }
            Event::RoomRecent(rooms) => {
                page.recent.replace(rooms.clone());
            }
            Event::RoomState(_) | Event::RoomMembers(_) => {}
            _ => return,
        }
        page.refresh();
    });
    // The page lives as long as its widget (session F58). Everything above holds it weakly, so
    // it went at the end of `build`: the page heard nothing after its first drawing, and Recent
    // rooms stayed empty while the engine listed the room. Let go of when the widget goes.
    holder.connect_destroy({
        let page = RefCell::new(Some(Rc::clone(&page)));
        move |_| {
            page.borrow_mut().take();
        }
    });
    ctx.hub.send(Command::Room(RoomCommand::LoadRecent));
    let header = adw::HeaderBar::new();
    widgets::content_page(&t::together_title(), &header, &holder)
}

impl Page {
    fn now_ms() -> i64 {
        gtk::glib::real_time() / 1000
    }

    /// The place as the room stands, rebuilt only when what it says changed.
    fn refresh(self: &Rc<Self>) {
        let room = {
            let known = self.ctx.hub.known.borrow();
            known.room.as_ref().map(|view| RoomView::from_engine(view, &known.room_members))
        };
        let now = Self::now_ms();
        let failed = self.rejoin_failed.borrow().clone();
        let rejoining = self.rejoining.borrow().clone();
        let recent = self
            .recent
            .borrow()
            .iter()
            .map(|r| Recent {
                title: r.title.clone(),
                line: recent_line(r, now / 1000),
                cover: r.cover_url.clone(),
                here: self.here.borrow().get(&r.room_id).cloned(),
                failed: failed.as_deref() == Some(r.room_id.as_str()),
                rejoining: rejoining.as_deref() == Some(r.room_id.as_str()),
            })
            .collect();
        let place = Place { room, join_failed: self.failed.borrow().clone(), recent };
        let key = shown_key(&place, now);
        if self.shown.borrow().as_ref() == Some(&key) {
            // Only the clock moved: the card's words follow it, and the field, focus and menus
            // stay as they are.
            if let (Some(card), Some(view)) = (self.card.borrow().as_ref(), place.room.as_ref())
            {
                card.show(view, now);
            }
            return;
        }
        self.shown.replace(Some(key));
        while let Some(child) = self.holder.first_child() {
            self.holder.remove(&child);
        }
        let weak = Rc::downgrade(self);
        let (content, card) = place::build_live(&self.ctx.hub, &place, now, move |act| {
            if let Some(page) = weak.upgrade() {
                page.act(act);
            }
        });
        self.card.replace(card);
        content.set_vexpand(true);
        self.holder.append(&content);
    }

    fn act(self: &Rc<Self>, act: PlaceAct) {
        match act {
            PlaceAct::OpenPlayer => self.ctx.hub.send(Command::Room(RoomCommand::OpenPlayer)),
            PlaceAct::Leave => {
                let ctx = Rc::clone(&self.ctx);
                dialogs::leave(&self.ctx.window, false, move |answer| {
                    if answer == dialogs::LeaveAnswer::Leave {
                        ctx.hub.send(Command::Room(RoomCommand::Leave));
                    }
                });
            }
            PlaceAct::Join(link) => {
                let link = link.trim().to_owned();
                if link.is_empty() {
                    return;
                }
                // Only an invite the room will look at waits for its answer; the window says
                // what is wrong with any other.
                // A link the window turns away clears the wait for an earlier one.
                self.joining.replace(looks_into(&link));
                if self.failed.take().is_some() {
                    self.shown.replace(None);
                    self.refresh();
                }
                let _ = WidgetExt::activate_action(
                    &self.ctx.window,
                    "win.join-room",
                    Some(&link.to_variant()),
                );
            }
            PlaceAct::Rejoin(i) => {
                let Some(room_id) = self.recent.borrow().get(i).map(|r| r.room_id.clone())
                else {
                    return;
                };
                self.rejoining.replace(Some(room_id.clone()));
                self.rejoin_failed.take();
                // The row's Rejoin says Joining… until the room answers.
                self.refresh();
                self.ctx.hub.send(Command::Room(RoomCommand::Rejoin { room_id }));
            }
            PlaceAct::LookIn(i) => {
                if let Some(room_id) = self.recent.borrow().get(i).map(|r| r.room_id.clone()) {
                    self.ctx.hub.send(Command::Room(RoomCommand::LookIn { room_id }));
                }
            }
            PlaceAct::Forget(i) => {
                let Some(room_id) = self.recent.borrow().get(i).map(|r| r.room_id.clone())
                else {
                    return;
                };
                self.here.borrow_mut().remove(&room_id);
                self.ctx.hub.send(Command::Room(RoomCommand::ForgetRoom { room_id }));
                self.ctx.hub.send(Command::Room(RoomCommand::LoadRecent));
            }
        }
    }
}

/// The invite the window looks into for `link`, as the look names it; `None` for one it turns
/// away.
fn looks_into(link: &str) -> Option<String> {
    kaeri_model::room::RoomTarget::parse(link).filter(|t| t.old.is_none()).map(|t| t.link)
}

/// What the place is built of: your room and who is in it, the failed invite and the recent
/// rooms. The room's line and each person's word move with its clock and are drawn in place,
/// so a playing room doesn't build the page again each second.
fn shown_key(place: &Place, _now_ms: i64) -> String {
    let room = place.room.as_ref().map(|view| {
        let people: Vec<&str> =
            words::ordered(view).into_iter().map(|m| m.name.as_str()).collect();
        format!("{}|{}", view.title, people.join(",")) // i18n-skip
    });
    format!("{room:?}|{:?}|{:?}", place.join_failed, place.recent) // i18n-skip
}

/// "Episode 4 · with Mika and Ren · 19:25": when is the time today, the weekday this week, and
/// the date before that.
fn recent_line(room: &RoomRecent, now_s: i64) -> String {
    let when = when(room.last_at, now_s);
    if room.names.is_empty() {
        t::room_recent_row_alone(&room.episode, &when)
    } else {
        t::room_recent_row(
            &room.episode,
            &words::join_names(&room.names.iter().map(String::as_str).collect::<Vec<_>>()),
            &when,
        )
    }
}

fn when(at_s: i64, now_s: i64) -> String {
    use gtk::glib::DateTime;
    let (Ok(at), Ok(now)) = (DateTime::from_unix_local(at_s), DateTime::from_unix_local(now_s))
    else {
        return String::new();
    };
    let days = now.ymd() != at.ymd();
    let format = if !days {
        "%H:%M" // i18n-skip
    } else if (now_s - at_s) < 6 * 86_400 {
        "%A" // i18n-skip
    } else {
        "%-d %B" // i18n-skip
    };
    at.format(format).map(|s| s.to_string()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use adw::prelude::*;
    use kaeri_core::ids::AnilistId;
    use kaeri_model::{event::Event, room::RoomRecent};

    use super::{Place, RoomView, looks_into, shown_key};
    use crate::{gtk_test::run, room::copy, window::Ctx};

    /// Every label's text under `widget`, buttons' included.
    fn texts(widget: &gtk::Widget) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(label) = widget.downcast_ref::<gtk::Label>() {
            out.push(label.text().to_string());
        }
        let mut child = widget.first_child();
        while let Some(at) = child {
            out.extend(texts(&at));
            child = at.next_sibling();
        }
        out
    }

    fn recent(room_id: &str, title: &str) -> RoomRecent {
        RoomRecent {
            room_id: room_id.into(),
            id: AnilistId::new(900_001),
            title: title.into(),
            episode: "3".into(),
            names: vec!["Mika".into()],
            last_at: 1_796_000_000,
            cover_url: None,
        }
    }

    /// Session F58: Recent rooms read empty on Linux while the store held the room. The page went
    /// at the end of its build, its listener holding it weakly, and the engine's list was never
    /// drawn. The rooms the engine lists are drawn, after the page is built.
    #[test]
    fn the_recent_rooms_the_engine_lists_are_drawn() {
        run(|| {
            let runtime = tokio::runtime::Runtime::new().expect("a runtime");
            let dir = tempfile::tempdir().expect("a scratch directory");
            let ctx = Ctx::for_tests(runtime.handle(), dir.path());
            let page = super::build(&ctx);
            assert!(!texts(page.upcast_ref()).iter().any(|t| t == "Made-up Show"));
            ctx.hub.take(vec![Event::RoomRecent(vec![recent("a1", "Made-up Show")])]);
            let shown = texts(page.upcast_ref());
            assert!(
                shown.iter().any(|t| t == "Made-up Show"),
                "no recent room's row: {shown:?}"
            );
        });
    }

    /// F58: the page's other answers from the hub land too. A recent room nobody answered (a
    /// look-in, or a Rejoin that got no answer) offers Try again on its row.
    #[test]
    fn a_recent_room_nobody_answered_offers_try_again() {
        run(|| {
            let runtime = tokio::runtime::Runtime::new().expect("a runtime");
            let dir = tempfile::tempdir().expect("a scratch directory");
            let ctx = Ctx::for_tests(runtime.handle(), dir.path());
            let page = super::build(&ctx);
            ctx.hub.take(vec![Event::RoomRecent(vec![recent("a1", "Made-up Show")])]);
            assert!(!texts(page.upcast_ref()).contains(&copy::try_again()));
            ctx.hub.take(vec![Event::RoomLookFailed {
                room_id: "a1".into(),
                reason: kaeri_model::Msg::RoomLookUnreachable,
                invite: None,
                why: None,
            }]);
            let shown = texts(page.upcast_ref());
            assert!(shown.contains(&copy::try_again()), "no Try again on the row: {shown:?}");
        });
    }

    /// A room playing on, as the engine's tick sends it each second.
    #[test]
    fn a_playing_room_s_clock_does_not_rebuild_the_place() {
        let view = RoomView {
            title: "Made-up Show".into(),
            episode: "3".into(),
            playing: true,
            position: 100.0,
            position_at_ms: 1_000_000,
            ..RoomView::default()
        };
        let place = Place { room: Some(view), ..Place::default() };
        assert_eq!(
            shown_key(&place, 1_000_000),
            shown_key(&place, 1_001_000),
            "the field, focus and menus would go every second"
        );
    }

    #[test]
    fn only_a_room_invite_waits_for_an_answer() {
        assert_eq!(looks_into("not a link"), None);
        assert_eq!(looks_into("https://example.example/room"), None);
    }
}
