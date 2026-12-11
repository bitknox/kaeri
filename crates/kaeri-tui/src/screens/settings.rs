//! The Settings screen: every setting under its category, with a note on the focused one — the
//! rows that can be changed are, and the rest say why not.

use ratatui::{buffer::Buffer, layout::Rect, style::Modifier, widgets::Widget};

use crate::{
    app::App,
    keymap::Action,
    theme::{Role, glyph},
    widgets::{Cells, Hairline, truncate, wrap},
};

use super::chrome::mark_selected;

/// Settings, which you can actually change.
///
/// It listed values and did nothing, which made it a status page under a settings page's name.
/// Every row that can be cycled here is; the rest say why not, rather than looking identical to
/// the editable ones and quietly ignoring the key.
/// One visual line of the Settings screen: rows grouped under category headings.
enum SettingsLine {
    Blank,
    /// What Kaeri is for on this computer, above the groups. Not a row the cursor stops on.
    Medium,
    /// Category name at text weight, ruled to the right edge — the calendar's grammar.
    Heading(String),
    Row(usize),
}

pub(super) fn render_settings(buf: &mut Buffer, app: &App, area: Rect) {
    if area.height == 0 || area.width < 24 {
        return;
    }
    let rows = app.setting_rows();
    let focused = app.nav.focus() == crate::nav::Focus::Stage;
    // The value column, with room for the label to its left.
    let value_x = area.left() + (area.width / 2).clamp(14, 30);

    // Lay the list out as lines first: a heading every time the category changes. This is
    // a visual split, not tabs — Up/Down walk straight through every group, and Left/Right
    // keep cycling the selected value.
    let mut lines = Vec::with_capacity(rows.len() + 14);
    if app.medium_changeable() {
        lines.push(SettingsLine::Medium);
        lines.push(SettingsLine::Blank);
    }
    let mut category = "";
    for (i, row) in rows.iter().enumerate() {
        if row.category != category {
            if !lines.is_empty() {
                lines.push(SettingsLine::Blank);
            }
            lines.push(SettingsLine::Heading(row.category.clone()));
            category = &row.category;
        }
        lines.push(SettingsLine::Row(i));
    }

    // Scroll so the selected row stays visible at any height — the grouped list is taller
    // than the old flat one, and clipping the tail would hide whole categories.
    let selected_line = lines
        .iter()
        .position(|l| matches!(l, SettingsLine::Row(i) if *i == app.cursors.settings.selected))
        .unwrap_or(0);
    // The bottom rows are kept for the focused row's note whenever there is height to
    // spare them. The note used to wait for the whole list to fit above it, which the grouped
    // list never does at an ordinary size — so no note was ever shown. Kept whether or not
    // the row has one, or the list would jump two rows as the cursor passed a row without.
    // A second line when some row's note needs one and the screen has the height, so an
    // explanation is read whole rather than cut at the first line. Sized by every note, not the
    // selected one, for the same reason the room is kept at all.
    let note_width = area.width.saturating_sub(4) as usize;
    let longest = rows
        .iter()
        .filter_map(|row| row.note.as_deref())
        .map(|note| wrap(note, note_width, 2).len())
        .max()
        .unwrap_or(1);
    let note_lines: u16 = if area.height >= 12 && longest > 1 { 2 } else { 1 };
    let reserved = if area.height >= 8 { 1 + note_lines } else { 0 };
    let visible = (area.height - reserved) as usize;
    let offset = selected_line.saturating_sub(visible.saturating_sub(1));

    for (slot, line) in lines.iter().skip(offset).take(visible).enumerate() {
        let y = area.top() + slot as u16;
        match line {
            SettingsLine::Blank => {}
            SettingsLine::Medium => {
                let answer = app.medium.as_ref().map_or_else(String::new, |view| {
                    crate::app::medium::answer_words(view.answer)
                });
                buf.set_string(
                    area.left() + 2,
                    y,
                    truncate(
                        &kaeri_i18n::t::settings_kaeri_is_for(),
                        (value_x - area.left()).saturating_sub(3) as usize,
                    ),
                    app.palette.style(Role::TextDim),
                );
                let room = area.right().saturating_sub(value_x) as usize;
                let hint =
                    kaeri_i18n::t::tui_medium_settings_hint(&app.key_for(Action::ChooseMedium));
                let value = truncate(&answer, room);
                buf.set_string(value_x, y, &value, app.palette.style(Role::Text));
                let hint_x = value_x + value.cells() as u16 + 2;
                let left = area.right().saturating_sub(hint_x) as usize;
                if left > 0 {
                    buf.set_string(
                        hint_x,
                        y,
                        truncate(&hint, left),
                        app.palette.style(Role::TextDim),
                    );
                }
            }
            SettingsLine::Heading(name) => {
                // Label at full text weight with the hairline running to the edge — the
                // dim caps of the first cut sat at the same weight as a read-only value
                // and disappeared.
                let label = truncate(name, area.width as usize);
                buf.set_string(area.left(), y, &label, app.palette.style(Role::Text));
                let from = area.left() + label.cells() as u16 + 2;
                for x in from..area.right().saturating_sub(1) {
                    buf[(x, y)]
                        .set_char(glyph::RULE_H)
                        .set_style(app.palette.style(Role::Rule));
                }
            }
            SettingsLine::Row(i) => {
                let row = &rows[*i];
                let selected = *i == app.cursors.settings.selected;
                if selected {
                    mark_selected(buf, app, area.left(), y, focused);
                }

                let label_room = value_x.saturating_sub(area.left() + 3) as usize;
                buf.set_string(
                    area.left() + 2,
                    y,
                    truncate(&row.label, label_room),
                    if selected && !row.dimmed {
                        app.palette.style(Role::Text)
                    } else {
                        app.palette.style(Role::TextDim)
                    },
                );

                // A read-only row is dimmed rather than shown in the text role: the value is
                // still legible, but it no longer looks like something an arrow will change.
                // The room name's row: the word others see while no name is set, dim.
                let unset = row.key.is_none() && !app.room_name_chosen();
                let value_style = match (row.editable && !row.dimmed && !unset, selected) {
                    (false, _) => app.palette.style(Role::TextDim),
                    (true, true) => app.palette.style(Role::Text).add_modifier(Modifier::BOLD),
                    (true, false) => app.palette.style(Role::Text),
                };
                let value_room = area.right().saturating_sub(value_x) as usize;
                buf.set_string(value_x, y, truncate(&row.value, value_room), value_style);
            }
        }
    }

    // One note at a time, for the selected row only. Printing every caveat beside every row
    // would turn a twelve-line screen into a wall and bury the values it exists to show.
    if let Some(note) = rows.get(app.cursors.settings.selected).and_then(|r| r.note.as_deref())
    {
        let note_lines = if reserved > 0 { note_lines } else { 1 };
        let note_y = area.bottom().saturating_sub(note_lines);
        let drawn = lines.len().saturating_sub(offset).min(visible);
        if reserved > 0 || note_y > area.top() + drawn as u16 + 1 {
            Hairline::new(&app.palette)
                .render(Rect { y: note_y.saturating_sub(1), height: 1, ..area }, buf);
            let width = area.width.saturating_sub(4) as usize;
            for (i, text) in wrap(note, width, note_lines as usize).iter().enumerate() {
                buf.set_string(
                    area.left() + 2,
                    note_y + i as u16,
                    truncate(text, width),
                    app.palette.style(Role::TextDim),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {

    use kaeri_i18n::t;
    use kaeri_model::catalog::ContentList;

    use crate::{
        nav::Section,
        screens::{
            fixtures::{app_with, text_of},
            render_to_buffer,
        },
    };

    #[test]
    fn settings_shows_the_live_configuration() {
        let mut app = app_with(ContentList::Empty);
        app.go_to_section(Section::Settings);
        // Tall enough for every group — scrolling has its own test below.
        let text = text_of(&render_to_buffer(&mut app, 120, 72));
        assert!(text.contains("Adaptive"), "theme mode");
        assert!(text.contains("1080p"));
        assert!(text.contains("85%"), "commit threshold");
        assert!(text.contains("Off"), "torrenting is off by default");
        // The list is grouped under category headings, not one undifferentiated run.
        for heading in ["Appearance", "Playback", "Downloads", "Sources", "Integrations"] {
            assert!(text.contains(heading), "missing the {heading} heading:\n{text}");
        }
    }

    #[test]
    fn a_short_terminal_scrolls_the_selected_setting_into_view() {
        // The grouped list is taller than the screen at modest heights; the selection must
        // scroll into view rather than living below the fold.
        let mut app = app_with(ContentList::Empty);
        app.go_to_section(Section::Settings);
        app.set_cursor(app.setting_rows().len() - 1);
        let text = text_of(&render_to_buffer(&mut app, 120, 12));
        assert!(text.contains("Ask after a crash"), "the last row must be visible:\n{text}");

        // The room name's row, under its own Watch together heading, with its note.
        let at = app.setting_rows().iter().position(|row| row.key.is_none()).unwrap();
        app.set_cursor(at);
        let text = text_of(&render_to_buffer(&mut app, 120, 12));
        assert!(text.contains(&t::room_name_title()), "the room name's row:\n{text}");
        assert!(text.contains(&t::room_settings_group()), "its heading:\n{text}");
        let note: String = t::room_name_line().chars().take(24).collect();
        assert!(text.contains(&note), "its note:\n{text}");
    }

    #[test]
    fn the_focused_settings_note_shows_at_an_ordinary_size() {
        let mut app = app_with(ContentList::Empty);
        app.go_to_section(Section::Settings);
        app.nav.focus_stage();
        let night = app.setting_position(kaeri_model::settings::SettingKey::NightMode);
        app.set_cursor(night);
        let text = text_of(&render_to_buffer(&mut app, 120, 34));
        assert!(text.contains("Evens out quiet dialogue"), "{text}");
        assert!(text.contains("Night mode"), "the row itself is still in view:\n{text}");
    }
}
