//! The room's bar under the pages (L3): while this device is in a room with the player closed
//! (Keep the room), every page but Watch together, which has the room's own card, shows what
//! the room watches, Open the player and Leave…, as the Windows app's bar does. Without it only
//! Resume led back into a kept room.

use std::rc::Rc;

use adw::prelude::*;
use kaeri_i18n::t;
use kaeri_model::{
    command::Command,
    event::Event,
    room::{MemberState, RoomCommand, RoomMember, RoomView},
};

use super::{copy as c, dialogs};
use crate::{pages::Dest, window::Ctx};

/// The bar's words: the show, and "Episode 9 · 3 in the room".
#[derive(Debug, Clone, PartialEq)]
pub struct Words {
    pub title: String,
    pub line: String,
}

/// Whether the bar shows: in a room, with the player closed, and away from Watch together.
pub fn shows(in_room: bool, player_open: bool, dest: Option<Dest>) -> bool {
    in_room && !player_open && dest != Some(Dest::Together)
}

/// What the bar says for `view`, with `members` as the room last listed them.
pub fn words(view: &RoomView, members: &[RoomMember]) -> Words {
    match &view.room_episode {
        Some(ep) => {
            let here = members.iter().filter(|m| m.state != MemberState::Left).count();
            Words {
                title: ep.title.clone(),
                line: t::room_header_line(&ep.episode, here as i64),
            }
        }
        None => Words { title: c::room_title(), line: String::new() },
    }
}

/// The bar, in the main window under the pages, kept up with the room, the page on screen and
/// whether the player is open (`top` showing "player").
pub fn attach(ctx: &Rc<Ctx>, top: &gtk::Stack) {
    let Some(pages) = ctx.cast_sheet.content() else { return };
    let title = gtk::Label::new(None);
    title.add_css_class("heading");
    title.set_xalign(0.0);
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let line = crate::widgets::haze("", "caption");
    line.set_xalign(0.0);
    line.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let texts = gtk::Box::new(gtk::Orientation::Vertical, 2);
    texts.set_hexpand(true);
    texts.set_valign(gtk::Align::Center);
    texts.append(&title);
    texts.append(&line);
    let open = gtk::Button::with_label(&t::room_open_player());
    open.add_css_class("suggested-action");
    open.set_valign(gtk::Align::Center);
    let leave = gtk::Button::with_label(&t::room_leave_ellipsis());
    leave.set_valign(gtk::Align::Center);
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    bar.add_css_class("room-bar");
    bar.append(&texts);
    bar.append(&open);
    bar.append(&leave);
    bar.update_property(&[gtk::accessible::Property::Label(&t::room_settings_group())]);
    let revealer = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::SlideUp)
        .child(&bar)
        .reveal_child(false)
        .build();
    let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
    ctx.cast_sheet.set_content(None::<&gtk::Widget>);
    // Under the pages, whose own header bars carry the window's buttons.
    column.append(&pages);
    column.append(&revealer);
    pages.set_vexpand(true);
    ctx.cast_sheet.set_content(Some(&column));

    open.connect_clicked({
        let ctx = Rc::downgrade(ctx);
        move |_| {
            if let Some(ctx) = ctx.upgrade() {
                ctx.hub.send(Command::Room(RoomCommand::OpenPlayer));
            }
        }
    });
    leave.connect_clicked({
        let ctx = Rc::downgrade(ctx);
        move |_| {
            let Some(ctx) = ctx.upgrade() else { return };
            let hub = Rc::clone(&ctx.hub);
            dialogs::leave(&ctx.window, false, move |answer| {
                if answer == dialogs::LeaveAnswer::Leave {
                    hub.send(Command::Room(RoomCommand::Leave));
                }
            });
        }
    });

    let update: Rc<dyn Fn()> = Rc::new({
        let ctx = Rc::downgrade(ctx);
        let top = top.downgrade();
        move || {
            let (Some(ctx), Some(top)) = (ctx.upgrade(), top.upgrade()) else { return };
            let player_open = top.visible_child_name().as_deref() == Some("player");
            let known = ctx.hub.known.borrow();
            let show = shows(known.room.is_some(), player_open, ctx.current_dest());
            if let (true, Some(view)) = (show, known.room.as_ref()) {
                let said = words(view, &known.room_members);
                title.set_label(&said.title);
                line.set_label(&said.line);
                line.set_visible(!said.line.is_empty());
            }
            if revealer.reveals_child() != show {
                revealer.set_reveal_child(show);
            }
        }
    });
    ctx.hub.listen({
        let update = Rc::clone(&update);
        move |event| {
            if matches!(
                event,
                Event::RoomJoined(_)
                    | Event::RoomState(_)
                    | Event::RoomMembers(_)
                    | Event::RoomLeft { .. }
            ) {
                update();
            }
        }
    });
    ctx.on_dest_changed({
        let update = Rc::clone(&update);
        move |_| update()
    });
    top.connect_visible_child_name_notify(move |_| update());
}

#[cfg(test)]
mod tests {
    use kaeri_model::room::RoomEpisodeInfo;

    use super::*;

    fn member(name: &str, state: MemberState) -> RoomMember {
        RoomMember {
            id: format!("mid-{}", name.to_lowercase()),
            name: name.into(),
            you: false,
            state,
            since_ms: None,
            behind_s: None,
            episode: None,
            paused_room: false,
            waited: false,
            background: false,
            muted: false,
        }
    }

    /// L3: a kept room shows its bar on Home and every other page once the player closes,
    /// never over the player nor on Watch together, which has the room's card.
    #[test]
    fn a_kept_room_has_its_bar_on_home_with_the_player_closed() {
        assert!(shows(true, false, Some(Dest::Home)));
        assert!(shows(true, false, Some(Dest::Library)));
        assert!(!shows(true, true, Some(Dest::Home)), "the player is open");
        assert!(!shows(true, false, Some(Dest::Together)), "the room's own card");
        assert!(!shows(false, false, Some(Dest::Home)), "no room");
    }

    #[test]
    fn the_bar_says_the_show_its_episode_and_who_is_still_in() {
        let view = RoomView {
            room_episode: Some(RoomEpisodeInfo {
                id: kaeri_core::ids::AnilistId::new(1),
                episode: "9".into(),
                title: "Stardust Wayfarer".into(),
                name: None,
                banner_url: None,
                cover_url: None,
            }),
            ..RoomView::default()
        };
        let members = [
            member("Ada", MemberState::Watching),
            member("Mika", MemberState::Watching),
            member("Ren", MemberState::Left),
        ];
        let said = words(&view, &members);
        assert_eq!(said.title, "Stardust Wayfarer");
        assert_eq!(said.line, "Episode 9 · 2 in the room");
        let none = words(&RoomView::default(), &members);
        assert_eq!(none.line, "");
    }
}
