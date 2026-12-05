//! Your name in rooms: the one name every room knows this device by, set from Settings or from
//! your own row in a room.

use kaeri_model::{
    command::Command,
    room::{RoomCommand, RoomNameView},
};
use unicode_segmentation::UnicodeSegmentation;

use super::{App, Field};
use crate::nav::Overlay;

/// The longest a name is, in characters, until the engine has said.
const MAX: usize = 24;

/// A name as the field may hold it: no control or direction characters, single spaces, no
/// leading space, at most 24 characters. A trailing space stays while typing; the engine trims
/// on save.
///
/// SHIM (room-name-tui): the engine's `room_name_clean` replaces this once its branch merges.
pub(crate) fn clean(name: &str) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{2028}' | '\u{2029}' | '\u{200E}' | '\u{200F}')
            || ('\u{202A}'..='\u{202E}').contains(&c)
            || ('\u{2066}'..='\u{2069}').contains(&c)
    };
    let mut out = String::with_capacity(name.len());
    for c in name.chars().filter(|c| !hidden(*c)) {
        if c.is_whitespace() {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
        } else {
            out.push(c);
        }
    }
    out.graphemes(true).take(MAX).collect()
}

/// How many characters a name takes, as the counter counts them.
pub fn length(name: &str) -> usize {
    name.graphemes(true).count()
}

impl App {
    /// The name the room sees: the chosen one, or the word for this device.
    pub fn room_name_shown(&self) -> Option<&str> {
        let view = self.room_name.as_ref()?;
        Some(view.chosen.as_deref().unwrap_or(&view.device))
    }

    /// Whether a name was chosen. Not known until the engine has said is not chosen.
    pub fn room_name_chosen(&self) -> bool {
        self.room_name.as_ref().is_some_and(|v| v.chosen.is_some())
    }

    /// The longest a name is.
    pub fn room_name_max(&self) -> usize {
        self.room_name.as_ref().map_or(MAX, |v| v.max as usize)
    }

    /// The editor, opened on the name as it is. Asks the engine for it too, in case it changed.
    pub(super) fn open_room_name(&mut self) -> Option<Command> {
        let chosen = self.room_name.as_ref().and_then(|v| v.chosen.clone()).unwrap_or_default();
        self.field_mut(Field::RoomName).set(chosen);
        self.nav.open_overlay(Overlay::RoomName);
        Some(Command::Room(RoomCommand::LoadName))
    }

    /// Save: the field's text goes to the engine, which trims, cleans and saves it, and renames
    /// this device in the room it is in. Empty clears the name.
    pub(super) fn submit_room_name(&mut self) -> Option<Command> {
        let name = self.field_mut(Field::RoomName).take();
        self.nav.close_overlay();
        Some(Command::Room(RoomCommand::Rename { name }))
    }

    /// The engine's word on the name.
    pub(super) fn set_room_name(&mut self, view: RoomNameView) {
        self.room_name = Some(view);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fixtures::*;
    use kaeri_model::event::Event;

    #[test]
    fn a_name_is_cleaned_and_clamped_as_it_is_typed() {
        assert_eq!(clean("  Ada"), "Ada");
        assert_eq!(clean("Ada  Lovelace "), "Ada Lovelace ");
        assert_eq!(clean("A\u{202E}d\u{0007}a\nB"), "Ada B");
        assert_eq!(length(&clean(&"x".repeat(40))), 24);
        assert_eq!(length(&clean(&"🇸🇪".repeat(30))), 24, "a flag is one character");
    }

    fn named(chosen: Option<&str>) -> Event {
        Event::RoomName(RoomNameView {
            chosen: chosen.map(Into::into),
            device: "Computer".into(),
            max: 24,
        })
    }

    #[test]
    fn the_editor_opens_on_the_name_and_save_sends_what_was_typed() {
        let mut a = app();
        a.apply(named(Some("Ada")));
        assert_eq!(a.room_name_shown(), Some("Ada"));
        assert_eq!(a.open_room_name(), Some(Command::Room(RoomCommand::LoadName)));
        assert_eq!(a.nav.overlay(), Some(&Overlay::RoomName));
        assert_eq!(a.text(Field::RoomName), "Ada");
        for _ in 0..3 {
            a.backspace();
        }
        a.paste("  Mika\u{202E}  Ren");
        assert_eq!(a.text(Field::RoomName), "Mika Ren", "cleaned as pasted");
        assert_eq!(
            a.handle(crate::keymap::Action::Open, 5),
            Some(Command::Room(RoomCommand::Rename { name: "Mika Ren".into() }))
        );
        assert_eq!(a.nav.overlay(), None);
    }

    #[test]
    fn an_emptied_field_clears_the_name_and_esc_changes_nothing() {
        let mut a = app();
        a.apply(named(None));
        assert_eq!(a.room_name_shown(), Some("Computer"));
        a.open_room_name();
        assert!(a.text(Field::RoomName).is_empty(), "the device word is not typed in");
        assert_eq!(
            a.handle(crate::keymap::Action::Open, 5),
            Some(Command::Room(RoomCommand::Rename { name: String::new() }))
        );
        a.open_room_name();
        a.type_char('A');
        assert_eq!(a.handle(crate::keymap::Action::Back, 5), None);
        assert_eq!(a.nav.overlay(), None);
        assert!(a.text(Field::RoomName).is_empty(), "nothing kept");
    }
}
