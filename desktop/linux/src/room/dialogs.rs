//! The room's dialogs, as libadwaita alert dialogs: Leave asks always; closing the player asks
//! Leave, Keep the room or Cancel; Move to a new room ticks who is asked to come along.

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;

use super::{copy as c, model::MoveCandidate, words};

/// How a Leave question was answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeaveAnswer {
    Leave,
    KeepRoom,
    Cancel,
}

/// Leave the room? With `closing`, the player is closing and Keep the room is offered too.
pub fn leave(
    parent: &impl IsA<gtk::Widget>,
    closing: bool,
    answer: impl Fn(LeaveAnswer) + 'static,
) -> adw::AlertDialog {
    let dialog = adw::AlertDialog::new(
        Some(&c::leave_title()),
        Some(&if closing { c::leave_close_body() } else { c::leave_body() }),
    );
    dialog.add_response("cancel", &c::cancel());
    if closing {
        dialog.add_response("keep", &c::keep_room());
        dialog.set_prefer_wide_layout(false);
    }
    dialog.add_response("leave", &c::room_leave());
    dialog.set_response_appearance("leave", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some(if closing { "keep" } else { "cancel" }));
    dialog.set_close_response("cancel");
    dialog.connect_response(None, move |_, response| {
        answer(match response {
            "leave" => LeaveAnswer::Leave,
            "keep" => LeaveAnswer::KeepRoom,
            _ => LeaveAnswer::Cancel,
        })
    });
    dialog.present(Some(parent));
    dialog
}

/// An invite opened here whose relays didn't answer: an alert over where you were, with Close
/// and Try again.
/// `answer` hears true for Try again, false for Close.
pub fn unreachable(
    parent: &impl IsA<gtk::Widget>,
    answer: impl Fn(bool) + 'static,
) -> adw::AlertDialog {
    let dialog = adw::AlertDialog::new(
        Some(&kaeri_i18n::t::room_error_unreachable_title()),
        Some(&kaeri_i18n::t::room_error_ask_new_invite()),
    );
    dialog.add_response("close", &kaeri_i18n::t::action_close());
    dialog.add_response("again", &c::try_again());
    dialog.set_response_appearance("again", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("again"));
    dialog.set_close_response("close");
    dialog.connect_response(None, move |_, response| answer(response == "again"));
    dialog.present(Some(parent));
    dialog
}

/// A join that failed for a reason other than the network, as a title and the advice under
/// it: the invite was replaced, or no one in the room answered. `None` for any other reason.
/// Couldn't reach is only ever the network's ([`unreachable`]).
pub fn join_failure(reason: &kaeri_model::Msg) -> Option<(String, String)> {
    use kaeri_i18n::t;
    match reason {
        kaeri_model::Msg::RoomLookReplaced => {
            Some((t::room_error_replaced_title(), t::room_error_replaced_line()))
        }
        kaeri_model::Msg::RoomLookNoAnswer => {
            Some((t::room_error_no_answer_title(), t::room_error_nobody_answered_line()))
        }
        _ => None,
    }
}

/// That failure, as the same alert as the network's, with Close.
pub fn join_failed(
    parent: &impl IsA<gtk::Widget>,
    (title, line): (String, String),
) -> adw::AlertDialog {
    let dialog = adw::AlertDialog::new(Some(&title), Some(&line));
    dialog.add_response("close", &kaeri_i18n::t::action_close());
    dialog.set_default_response(Some("close"));
    dialog.set_close_response("close");
    dialog.present(Some(parent));
    dialog
}

/// Move to a new room: everyone present, ticked unless muted; you always go. The button counts
/// the others ticked, and answers with their ids.
pub fn move_room(
    parent: &impl IsA<gtk::Widget>,
    you: &str,
    candidates: &[MoveCandidate],
    position: f64,
    answer: impl Fn(Vec<String>) + 'static,
) -> adw::AlertDialog {
    let dialog = adw::AlertDialog::new(Some(&c::move_title()), Some(&c::move_body()));
    let list = crate::widgets::boxed_list();
    let ticked: Rc<RefCell<Vec<(String, bool)>>> =
        Rc::new(RefCell::new(candidates.iter().map(|m| (m.id.clone(), m.ticked)).collect()));
    let face_row = |name: &str, title: &str, note: Option<String>| {
        let face = super::face::FaceView::new(24);
        face.show(
            name,
            &words::Face {
                word: String::new(),
                ring: words::Ring::Water,
                dim: 1.0,
                badge: false,
                error: false,
                loud: false,
            },
        );
        let row = adw::ActionRow::builder().title(title).use_markup(false).build();
        if let Some(note) = note {
            row.set_subtitle(&note);
        }
        row.add_prefix(&face.widget);
        row
    };
    let me = face_row(you, &c::you(), Some(c::move_always()));
    let always = gtk::CheckButton::new();
    always.set_active(true);
    always.set_sensitive(false);
    always.set_valign(gtk::Align::Center);
    me.add_suffix(&always);
    list.append(&me);
    let go = c::move_with(candidates.iter().filter(|m| m.ticked).count());
    dialog.add_response("cancel", &c::cancel());
    dialog.add_response("move", &go);
    dialog.set_response_appearance("move", adw::ResponseAppearance::Suggested);
    dialog.set_response_enabled("move", candidates.iter().any(|m| m.ticked));
    for m in candidates {
        let row = face_row(&m.name, &m.name, m.muted.then(c::move_muted));
        let check = gtk::CheckButton::new();
        check.set_active(m.ticked);
        check.set_valign(gtk::Align::Center);
        row.add_suffix(&check);
        row.set_activatable_widget(Some(&check));
        check.connect_toggled({
            let ticked = Rc::clone(&ticked);
            let dialog = dialog.clone();
            let id = m.id.clone();
            move |check| {
                let mut t = ticked.borrow_mut();
                if let Some(e) = t.iter_mut().find(|(i, _)| *i == id) {
                    e.1 = check.is_active();
                }
                let n = t.iter().filter(|(_, on)| *on).count();
                dialog.set_response_label("move", &c::move_with(n));
                dialog.set_response_enabled("move", n > 0);
            }
        });
        list.append(&row);
    }
    let foot = crate::widgets::haze(&c::move_foot(&words::mmss(position)), "caption");
    foot.set_justify(gtk::Justification::Center);
    foot.set_xalign(0.5);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 10);
    body.append(&list);
    body.append(&foot);
    dialog.set_extra_child(Some(&body));
    dialog.set_close_response("cancel");
    dialog.connect_response(None, move |_, response| {
        if response == "move" {
            answer(
                ticked
                    .borrow()
                    .iter()
                    .filter(|(_, on)| *on)
                    .map(|(id, _)| id.clone())
                    .collect(),
            );
        }
    });
    dialog.present(Some(parent));
    dialog
}

#[cfg(test)]
mod failure_tests {
    use kaeri_i18n::t;
    use kaeri_model::Msg;

    use super::join_failure;

    #[test]
    fn a_join_s_failure_is_titled_by_its_reason() {
        assert_eq!(
            join_failure(&Msg::RoomLookReplaced),
            Some((t::room_error_replaced_title(), t::room_error_replaced_line()))
        );
        assert_eq!(
            join_failure(&Msg::RoomLookNoAnswer),
            Some((t::room_error_no_answer_title(), t::room_error_nobody_answered_line()))
        );
        assert_eq!(join_failure(&Msg::RoomLookUnreachable), None, "the network's own alert");
    }
}
