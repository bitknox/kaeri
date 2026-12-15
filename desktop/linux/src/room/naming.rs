//! Your name in rooms (room name board, Linux frames): the alert dialog that edits it from the
//! room, the field it and Settings' entry row share the rules of, and the words around it.
//!
//! One name per device, for every room. The engine cleans and keeps it (`RoomCommand::Rename`)
//! and says it back as [`RoomNameView`]: the name chosen, or none, and this device's kind
//! ("Linux computer"), which is what the others see while none is chosen. The field clamps
//! as people type or paste, with the engine's own cleaning; Save sends the field's text and
//! the engine trims it. Saving an empty field is allowed: it clears the name.

use std::{cell::Cell, rc::Rc};

use adw::prelude::*;
use gtk::glib;
use kaeri_i18n::t;
pub use kaeri_model::room::RoomNameView;
use kaeri_model::{command::Command, room::RoomCommand};

use crate::widgets;

/// The counter shows from this many characters.
const COUNT_FROM: usize = 20;

/// What others see: the name chosen, or the device's kind.
pub fn shown(view: &RoomNameView) -> &str {
    view.chosen.as_deref().unwrap_or(&view.device)
}

/// The engine's cleaning as people type, for the field to clamp as they type or paste: a
/// space at the end stays for the next word. Save sends the field and the engine trims it.
pub fn clean(text: &str) -> String {
    kaeri_room::name::clean_typing(text)
}

/// The face's initial: the first grapheme, upper-cased where the script has case.
pub fn initial(name: &str) -> String {
    kaeri_room::name::initial(name)
}

/// How many characters `text` has as people see them: grapheme clusters, the way the engine
/// clamps.
pub fn count(text: &str) -> usize {
    use unicode_segmentation::UnicodeSegmentation;
    text.graphemes(true).count()
}

/// `text` with `name` in it as markup: everything else escaped, the name in Silk and bold.
/// `words` is the catalogue's sentence with the name in place.
pub fn with_name(words: impl Fn(&str) -> String, name: &str) -> String {
    const MARK: &str = "\u{E000}";
    let sentence = glib::markup_escape_text(&words(MARK)).to_string();
    let name = format!(
        "<span foreground=\"{}\" weight=\"600\">{}</span>", // i18n-skip
        crate::style::silk(),
        glib::markup_escape_text(name)
    );
    sentence.replacen(MARK, &name, 1)
}

/// The name field: a text in an entry's frame, the device's kind as its placeholder, and the
/// counter inside it from 20 characters, Silk at the limit. It clamps live: past the limit a
/// key beeps and a paste is cut. Labelled Name, with the privacy line as its description.
pub struct Field {
    pub widget: gtk::Box,
    pub text: gtk::Text,
    counter: gtk::Label,
    /// "Left empty, others see Linux computer.", under the field while it is empty.
    pub empty: gtk::Label,
}

impl Field {
    pub fn new(view: &RoomNameView) -> Rc<Self> {
        let text = gtk::Text::builder()
            .placeholder_text(&view.device)
            .hexpand(true)
            .activates_default(true)
            .build();
        text.update_property(&[
            gtk::accessible::Property::Label(&t::room_name_field()),
            gtk::accessible::Property::Description(&t::room_name_line()),
        ]);
        let counter = gtk::Label::new(None);
        counter.add_css_class("caption");
        counter.add_css_class("numeric");
        counter.set_visible(false);
        let widget = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        widget.add_css_class("room-name-field");
        widget.append(&text);
        widget.append(&counter);
        let empty = widgets::haze(&t::room_name_empty(&view.device), "caption");
        empty.set_xalign(0.0);
        empty.set_wrap(true);
        empty.add_css_class("room-name-empty");
        let field = Rc::new(Self { widget, text, counter, empty });
        let weak = Rc::downgrade(&field);
        clamp(&field.text, view.max as usize, &field.counter, move |typed| {
            if let Some(field) = weak.upgrade() {
                field.empty.set_visible(typed.trim().is_empty());
            }
        });
        field
    }

    pub fn set(&self, name: &str) {
        self.text.set_text(name);
        self.text.set_position(-1);
    }
}

/// The counter's words: as shown ("24 / 24"), and as a screen reader says them ("24 of 24
/// characters").
fn counter_words(n: usize, max: usize) -> (String, String) {
    (t::room_name_count(n as i64, max as i64), t::room_name_count_spoken(n as i64, max as i64))
}

/// The field's live rules on `text`: cleaned and clamped as people type or paste (a key past
/// the limit beeps), and `counter` from 20 characters, Silk at the limit and announced once
/// as it gets there. `changed` hears the text after each change.
fn clamp(text: &gtk::Text, max: usize, counter: &gtk::Label, changed: impl Fn(&str) + 'static) {
    let at_limit = Rc::new(Cell::new(false));
    let count_now = {
        let counter = counter.clone();
        move |text: &gtk::Text| {
            let typed = text.text();
            let n = count(&typed);
            counter.set_visible(n >= COUNT_FROM);
            let (shown, spoken) = counter_words(n, max);
            counter.set_label(&shown);
            counter.update_property(&[gtk::accessible::Property::Label(&spoken)]);
            if n >= max {
                counter.remove_css_class("haze");
            } else {
                counter.add_css_class("haze");
            }
            let full = n >= max;
            if full && !at_limit.get() {
                text.announce(&spoken, gtk::AccessibleAnnouncementPriority::Medium);
            }
            at_limit.set(full);
            changed(&typed);
        }
    };
    count_now(text);
    text.connect_changed(move |text| {
        let typed = text.text().to_string();
        let cleaned = clean(&typed);
        if cleaned != typed {
            // What fits stays; setting it comes back here once, clean.
            if count(&typed) > max {
                text.error_bell();
                // A paste cut to fit is said in words, once (board B3).
                if count(&typed) > count(&cleaned) + 1 {
                    text.announce(
                        &t::room_name_cut(max as i64),
                        gtk::AccessibleAnnouncementPriority::Medium,
                    );
                }
            }
            text.set_text(&cleaned);
            text.set_position(-1);
            return;
        }
        count_now(text);
    });
}

/// Settings ▸ Playback ▸ Watch together's first row: an entry row titled Your name in rooms,
/// the device's kind as its placeholder, the counter from 20 and the apply button, which
/// renames this device for every room. The engine's word is read again each time it shows.
pub fn settings_row(ctx: &Rc<crate::window::Ctx>) -> adw::EntryRow {
    let row =
        adw::EntryRow::builder().title(t::room_name_title()).show_apply_button(true).build();
    let text = row.delegate().and_downcast::<gtk::Text>();
    let counter = gtk::Label::new(None);
    counter.add_css_class("caption");
    counter.add_css_class("numeric");
    counter.set_valign(gtk::Align::Center);
    counter.set_visible(false);
    row.add_suffix(&counter);
    if let Some(text) = &text {
        // Labelled as the row reads, Your name in rooms (board B3).
        text.update_property(&[
            gtk::accessible::Property::Label(&t::room_name_title()),
            gtk::accessible::Property::Description(&t::room_name_line()),
        ]);
        clamp(text, kaeri_room::name::MAX, &counter, |_| {});
    }
    // The engine's word: the name chosen in the row, the device's kind as its placeholder.
    // Never over what is being typed.
    let said = {
        let row = row.downgrade();
        let text = text.clone();
        move |view: &RoomNameView| {
            let Some(row) = row.upgrade() else { return };
            if let Some(text) = &text {
                text.set_placeholder_text(Some(&view.device));
            }
            if row.has_focus() || text.as_ref().is_some_and(|t| t.has_focus()) {
                return;
            }
            let chosen = view.chosen.as_deref().unwrap_or("");
            if row.text() != chosen {
                // Set from the engine, not typed: no apply button for it.
                row.set_show_apply_button(false);
                row.set_text(chosen);
                row.set_show_apply_button(true);
            }
        }
    };
    let said = Rc::new(said);
    if let Some(view) = ctx.hub.known.borrow().room_name.clone() {
        said(&view);
    }
    let listening = ctx.hub.listen({
        let said = Rc::clone(&said);
        move |event| {
            if let kaeri_model::event::Event::RoomName(view) = event {
                said(view);
            }
        }
    });
    let hub = Rc::downgrade(&ctx.hub);
    row.connect_destroy(move |_| {
        if let Some(hub) = hub.upgrade() {
            hub.forget(listening);
        }
    });
    row.connect_map({
        let hub = Rc::downgrade(&ctx.hub);
        move |_| {
            if let Some(hub) = hub.upgrade() {
                hub.send(Command::Room(RoomCommand::LoadName));
            }
        }
    });
    row.connect_apply({
        let hub = Rc::downgrade(&ctx.hub);
        move |row| {
            if let Some(hub) = hub.upgrade() {
                hub.send(Command::Room(RoomCommand::Rename { name: row.text().to_string() }));
            }
        }
    });
    row
}

/// The dialog that changes your name, from the room or its invite: Your name in rooms, the
/// privacy line, the field with the name as it is, and Cancel and Save. Return saves; Save is
/// the suggested response and is never refused.
pub fn editor(
    parent: &impl IsA<gtk::Widget>,
    view: &RoomNameView,
    save: impl Fn(String) + 'static,
) -> adw::AlertDialog {
    let dialog = adw::AlertDialog::new(Some(&t::room_name_title()), Some(&t::room_name_line()));
    let field = Field::new(view);
    field.set(view.chosen.as_deref().unwrap_or(""));
    let body = gtk::Box::new(gtk::Orientation::Vertical, 6);
    body.append(&field.widget);
    body.append(&field.empty);
    dialog.set_extra_child(Some(&body));
    dialog.add_response("cancel", &t::action_cancel());
    dialog.add_response("save", &t::room_name_save());
    dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("save"));
    dialog.set_close_response("cancel");
    dialog.set_focus(Some(&field.text));
    dialog.connect_response(None, {
        let field = Rc::clone(&field);
        move |_, response| {
            if response == "save" {
                save(field.text.text().to_string());
            }
        }
    });
    dialog.present(Some(parent));
    dialog
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grapheme_counts_once() {
        assert_eq!(count(""), 0);
        assert_eq!(count("Ada"), 3);
        // e + combining acute, and a flag of two regional indicators.
        assert_eq!(count("e\u{301}"), 1);
        assert_eq!(count("\u{1F1EF}\u{1F1F5}"), 1);
    }

    /// Board B3: the counter reads "24 / 24" and is named "24 of 24 characters" for a screen
    /// reader, shown from 20 characters; the Settings field is labelled Your name in rooms.
    #[test]
    fn the_counter_is_named_in_words_and_shows_from_twenty() {
        assert_eq!(
            counter_words(24, 24),
            ("24 / 24".to_owned(), "24 of 24 characters".to_owned())
        );
        crate::gtk_test::run(|| {
            let field = Field::new(&RoomNameView {
                device: "Linux computer".into(),
                max: 24,
                ..RoomNameView::default()
            });
            field.set(&"a".repeat(19));
            assert!(!field.counter.is_visible(), "19: no count");
            field.set(&"a".repeat(20));
            assert!(field.counter.is_visible(), "20: the count");
            assert!(
                gtk::test_accessible_has_property(
                    &field.counter,
                    gtk::AccessibleProperty::Label
                ),
                "the counter has a spoken name"
            );
        });
    }

    #[test]
    fn the_name_sits_in_the_sentence_as_markup() {
        let markup = with_name(|n| format!("Others see you as {n} & more"), "A<b>");
        assert!(markup.starts_with("Others see you as <span"));
        assert!(markup.contains("A&lt;b&gt;"));
        assert!(markup.ends_with("&amp; more"));
    }
}
