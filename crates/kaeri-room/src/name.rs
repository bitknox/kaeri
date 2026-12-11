//! The name a member goes by: cleaned the same way when this device saves or sends it and when
//! it hears one, in a Hello, a sync answer's list or an invite's `by`.
//!
//! A name goes out over public relays and shows on everyone's screen, so it keeps no control
//! characters, no line breaks and no direction overrides (which could turn the lines it sits in
//! around), one space between words, and at most [`MAX`] grapheme clusters: what a person sees
//! as one character, an emoji with its skin tone or a letter with its accents.

use unicode_segmentation::UnicodeSegmentation;

/// The most grapheme clusters a name keeps.
pub const MAX: usize = 24;

/// Whether `c` never belongs in a name: controls (C0, DEL, C1), line and paragraph separators,
/// and the marks, embeddings, overrides and isolates that change the text's direction.
fn unwanted(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{2028}' | '\u{2029}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
        )
}

/// The name as a person types it: unwanted characters gone, each run of white space one space,
/// none at the start, cut to [`MAX`]. A space at the end stays, for the next word.
pub fn clean_typing(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut space = false;
    for c in raw.chars() {
        if c.is_whitespace() {
            space = !out.is_empty();
        } else if !unwanted(c) {
            if space {
                out.push(' ');
                space = false;
            }
            out.push(c);
        }
    }
    if space {
        out.push(' ');
    }
    match out.grapheme_indices(true).nth(MAX) {
        Some((cut, _)) => out[..cut].to_owned(),
        None => out,
    }
}

/// The name as it is saved, sent and shown: [`clean_typing`], with no space at the end. Empty
/// when nothing is left.
pub fn clean(raw: &str) -> String {
    let mut out = clean_typing(raw);
    out.truncate(out.trim_end().len());
    out
}

/// The letter on a face: the name's first grapheme cluster, in capitals where its script has
/// them. Empty for an empty name.
pub fn initial(name: &str) -> String {
    clean(name).graphemes(true).next().map(str::to_uppercase).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_keeps_a_plain_name() {
        assert_eq!(clean("Ada"), "Ada");
    }

    #[test]
    fn clean_folds_white_space_and_trims() {
        assert_eq!(clean("  Ada \t\n  Lovelace  "), "Ada Lovelace");
        assert_eq!(clean("   "), "");
        assert_eq!(clean(""), "");
    }

    #[test]
    fn clean_drops_controls_and_direction_marks() {
        assert_eq!(clean("A\u{0}d\u{7}a\u{85}"), "Ada");
        assert_eq!(clean("\u{202E}adA"), "adA");
        assert_eq!(clean("Ada\u{2066}\u{2069}\u{200F}\u{200E}"), "Ada");
        assert_eq!(clean("Ada\u{2028}Mika\u{2029}"), "Ada Mika");
    }

    #[test]
    fn clean_cuts_at_24_graphemes_not_bytes() {
        let long = "abcdefghijklmnopqrstuvwxyz";
        assert_eq!(clean(long), &long[..24]);
        // A family emoji is one grapheme of several code points.
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        let name = family.repeat(30);
        assert_eq!(clean(&name), family.repeat(24));
        let accented = "e\u{301}".repeat(30);
        assert_eq!(clean(&accented).graphemes(true).count(), 24);
    }

    #[test]
    fn clean_typing_keeps_one_space_at_the_end() {
        assert_eq!(clean_typing("Ada  "), "Ada ");
        assert_eq!(clean_typing("  Ada"), "Ada");
        assert_eq!(clean_typing(" "), "");
    }

    #[test]
    fn initial_is_the_first_grapheme_in_capitals() {
        assert_eq!(initial("ada"), "A");
        assert_eq!(initial("  émile"), "É");
        assert_eq!(initial("\u{1F44B}\u{1F3FD} hi"), "\u{1F44B}\u{1F3FD}");
        assert_eq!(initial("和子"), "和");
        assert_eq!(initial(""), "");
    }
}
