//! The Settings rows' values: which settings are switches, the values a choice takes in its
//! ladder's order, and which of them a row stands on. The engine's rows say a value in words
//! ("natural · ArtCNN", "1080p"); the choices here are the same words, so a row finds its choice
//! by them, as the Android app's catalog does.

use kaeri_core::settings::SettingValue;
use kaeri_i18n::t;
use kaeri_model::settings::{SettingChange, SettingKey, SettingRow};

use crate::say;

/// One value a choice row offers: what is written, and what the row says.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub value: SettingValue,
    /// The engine's words for it, which the row's value is matched against. Never shown.
    pub words: String,
    label: String,
}

impl Choice {
    fn new(value: SettingValue, words: impl Into<String>, label: impl Into<String>) -> Self {
        Self { value, words: words.into(), label: label.into() }
    }

    /// The choice as a row says it, from the catalogue: "Natural · ArtCNN", "Off".
    pub fn label(&self) -> String {
        self.label.clone()
    }
}

/// A setting's row title, from the catalogue.
pub fn label(key: SettingKey) -> String {
    use SettingKey as K;
    match key {
        K::Theme => t::settings_label_theme(),
        K::Motion => t::settings_label_motion(),
        K::Titles => t::settings_label_titles(),
        K::Trailers => t::settings_label_trailers(),
        K::Translation => t::settings_label_translation(),
        K::Quality => t::settings_label_quality(),
        K::Subtitles => t::settings_label_subtitles(),
        K::CommitThreshold => t::settings_label_commit_threshold(),
        K::AutoNext => t::settings_label_auto_next(),
        K::SkipOpening => t::settings_label_skip_opening(),
        K::SkipRecap => t::settings_skip_recap(),
        K::AskWasOpening => t::settings_ask_was_opening(),
        K::ShareSkipTimes => t::settings_share_skips(),
        K::SkipFiller => t::settings_label_skip_filler(),
        K::MarkChapters => t::settings_label_mark_chapters(),
        K::SkipButton => t::settings_label_skip_button(),
        K::Fullscreen => t::settings_label_fullscreen(),
        K::Upscaling => t::settings_label_upscaling(),
        K::PlayerUi => t::settings_label_player_ui(),
        K::NightMode => t::settings_label_night_mode(),
        K::DownloadDir => t::settings_label_download_dir(),
        K::MergeSubtitles => t::settings_label_merge_subtitles(),
        K::KeepSeeding => t::settings_label_keep_seeding(),
        K::DownloadHook => t::settings_label_download_hook(),
        K::UpdateCheck => t::settings_label_update_check(),
        K::UpdateBeta => t::updates_beta(),
        K::Presence => t::settings_label_presence(),
        K::PresenceTitle => t::settings_label_presence_title(),
        K::PresenceRich => t::settings_label_presence_rich(),
        K::Torrents => t::settings_label_torrents(),
        K::SeedRatio => t::settings_label_seed_ratio(),
        K::SeedHours => t::settings_label_seed_hours(),
        K::UploadLimit => t::settings_label_upload_limit(),
        K::TorrentProxy => t::settings_label_torrent_proxy(),
        K::UdpTrackersWithProxy => t::torrents_proxy_udp_trackers(),
        K::TokenStorage => t::settings_label_token_storage(),
        K::SourceOrder => t::settings_label_source_order(),
        K::UpNextCountdown => t::settings_label_up_next_countdown(),
        K::PreloadMetered => t::settings_preload_metered(),
        K::SpoilerProtection => t::settings_label_spoiler_protection(),
        K::PictureInPictureOnLeave => t::settings_label_picture_in_picture_on_leave(),
        K::DownloadQuality => t::settings_label_download_quality(),
        K::KeepNextEpisodes => t::settings_label_keep_next_episodes(),
        K::DownloadsOnCellular => t::settings_label_downloads_on_cellular(),
        K::TorrentsOnCellular => t::settings_label_torrents_on_cellular(),
        K::ChapterDownloadsOnCellular => t::settings_chapter_downloads_cellular(),
        K::KeepChaptersReady => t::settings_keep_chapters_ready(),
        K::DeleteAfterReading => t::settings_delete_after_reading(),
        K::ShowVolumes => t::settings_show_volumes(),
        K::OpdsFeed => t::settings_opds_feed(),
        K::OpdsPassword => t::settings_opds_password(),
        K::OpdsPort => t::settings_opds_port(),
        K::SeriesChoicesFollow => t::settings_series_choices_follow(),
        K::LookFollows => t::settings_look_follows(),
        K::NewChapters => t::settings_new_chapters_download(),
        K::WebtoonMode => t::settings_reader_webtoons(),
        K::SendProgressAfter => t::settings_send_progress_after(),
        K::WhenTrackersDisagree => t::settings_when_trackers_disagree(),
        K::CountsAsRead => t::settings_counts_read(),
        K::ChapterNotifications => t::settings_chapter_notifications(),
        K::DownloadsFinished => t::settings_downloads_finished(),
        K::OpenAt => t::settings_open_at(),
        K::AdultTitles => t::settings_label_adult_titles(),
        K::EpisodeNotifications => t::settings_label_episode_notifications(),
        K::MpvOptions => t::settings_label_mpv_options(),
        K::ControllerInput => t::settings_label_controller_input(),
        K::SwapFaceButtons => t::settings_label_swap_face_buttons(),
        K::EpisodeDiscussions => t::settings_label_episode_discussions(),
        K::CommentImages => t::settings_label_comment_images(),
        K::ShowFollowing => t::settings_anilist_following(),
        K::CalendarMine => t::settings_label_calendar_mine(),
        K::CastTvs => t::settings_label_cast_tvs(),
        K::TorrentsWhileCasting => t::settings_label_torrents_while_casting(),
        K::HoverCards => t::settings_label_hover_cards(),
        K::FindSkipTimes => t::settings_find_skips(),
        K::SubtitleSize => t::settings_subs_size(),
        K::SubtitleFont => t::settings_subs_font(),
        K::SubtitleColour => t::settings_subs_colour(),
        K::SubtitleEdge => t::settings_subs_edge(),
        K::SubtitleThickness => t::settings_subs_thickness(),
        K::SubtitleBackground => t::settings_subs_background(),
        K::SubtitleOpacity => t::settings_subs_opacity(),
        K::SubtitleRaise => t::settings_subs_raise(),
        K::StyledSubtitles => t::settings_subs_styled(),
        K::FollowSystemCaptions => t::settings_system_captions(),
        K::SaveCrashReports => t::settings_crash_save(),
        K::AskAfterCrash => t::settings_crash_ask(),
    }
}

/// A row's value as the row says it, from the catalogue: the choice it stands on, or the
/// engine's value for a row that has no list of choices (a typed one, a read-only one).
pub fn display(row: &SettingRow) -> String {
    if let Some(at) = current(row) {
        return choices(row.key)[at].label();
    }
    match (row.key, row.value.as_str()) {
        (SettingKey::PlayerUi, "kaeri") => t::settings_value_player_ui_kaeri(),
        (SettingKey::PlayerUi, "your mpv setup") => t::settings_value_player_ui_mpv(), // i18n-skip
        (_, "on") => t::value_on(),
        (_, "off") => t::value_off(),
        (_, "") => t::value_none(),
        (_, value) => value.to_owned(),
    }
}

/// A value as a row says it, in sentence case, sub and dub in full. Engine words only: rows say
/// their own values through [`display`].
pub fn shown(words: &str) -> String {
    match words {
        "sub" => t::audio_subbed(),
        "dub" => t::audio_dubbed(),
        _ => {
            let mut chars = words.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => String::new(),
            }
        }
    }
}

/// The settings with two states, on and off, that a switch shows.
pub fn is_switch(key: SettingKey) -> bool {
    use SettingKey as K;
    matches!(
        key,
        K::Motion
            | K::AutoNext
            | K::PreloadMetered
            | K::SkipOpening
            | K::SkipRecap
            | K::AskWasOpening
            | K::ShareSkipTimes
            | K::SkipFiller
            | K::MarkChapters
            | K::SkipButton
            | K::Fullscreen
            | K::NightMode
            | K::SaveCrashReports
            | K::AskAfterCrash
            | K::MergeSubtitles
            | K::KeepSeeding
            | K::Presence
            | K::PresenceTitle
            | K::Torrents
            | K::UpdateCheck
            | K::UpdateBeta
            | K::SpoilerProtection
            | K::PictureInPictureOnLeave
            | K::DownloadsOnCellular
            | K::TorrentsOnCellular
            | K::ChapterDownloadsOnCellular
            | K::KeepChaptersReady
            | K::DeleteAfterReading
            | K::ShowVolumes
            | K::OpdsFeed
            | K::SeriesChoicesFollow
            | K::LookFollows
            | K::ChapterNotifications
            | K::DownloadsFinished
            | K::EpisodeNotifications
            | K::ControllerInput
            | K::SwapFaceButtons
            | K::EpisodeDiscussions
            | K::CommentImages
            | K::ShowFollowing
            | K::CastTvs
            | K::TorrentsWhileCasting
            | K::UdpTrackersWithProxy
            | K::HoverCards
            | K::FindSkipTimes
    )
}

/// The values `key` takes, in its ladder's order.
pub fn choices(key: SettingKey) -> Vec<Choice> {
    use SettingKey as K;
    use SettingValue as V;
    use kaeri_core::config::SubtitlesConfig;
    let ints = |values: &[i64], words: &dyn Fn(i64) -> (String, String)| {
        values
            .iter()
            .map(|v| {
                let (words, label) = words(*v);
                Choice::new(V::Int(*v), words, label)
            })
            .collect()
    };
    let strs = |triples: &[(&str, &str, String)]| {
        triples
            .iter()
            .map(|(v, w, label)| Choice::new(V::Str((*v).into()), *w, label.clone()))
            .collect()
    };
    // A value the engine says as a number and unit: the same words, nothing to translate.
    let plain = |text: String| (text.clone(), text);
    match key {
        K::Titles => strs(&[
            ("anilist", "AniList's choice", t::settings_value_titles_anilist()), // i18n-skip
            ("english", "English", t::settings_value_titles_english()),          // i18n-skip
            ("romaji", "Romaji", t::settings_value_titles_romaji()),             // i18n-skip
        ]),
        K::Trailers => strs(&[
            ("always", "always", t::settings_value_trailers_always()), // i18n-skip
            ("wifi-only", "Wi-Fi only", t::settings_value_trailers_wifi_only()), // i18n-skip
            ("off", "off", t::value_off()),
        ]),
        K::Quality => ints(&[480, 720, 1080, 2160], &|q| plain(format!("{q}p"))),
        K::CommitThreshold => [70, 80, 85, 90, 95]
            .into_iter()
            .map(|p| {
                Choice::new(
                    V::Float(f64::from(p) / 100.0),
                    format!("{p}%"),
                    say::percent(f64::from(p)),
                )
            })
            .collect(),
        K::Upscaling => strs(&[
            ("off", "off", t::value_off()),
            // Linux's renderer runs no ArtCNN (F91): the look alone, no shader named.
            ("natural", "natural · ArtCNN", t::settings_upscaling_natural_plain()), // i18n-skip
            ("sharp", "sharp · Anime4K", t::settings_value_upscaling_sharp()),      // i18n-skip
        ]),
        K::Translation => {
            strs(&[("sub", "sub", t::audio_subbed()), ("dub", "dub", t::audio_dubbed())])
        }
        K::UpNextCountdown => ints(&[0, 5, 10, 15, 20, 30], &|s| {
            if s == 0 {
                ("off".into(), t::value_off())
            } else {
                (format!("{s} s"), t::duration_seconds(s))
            }
        }),
        K::SeedRatio => [0, 5, 10, 15, 20]
            .into_iter()
            .map(|tenths| {
                let ratio = f64::from(tenths) / 10.0;
                if tenths > 0 {
                    Choice::new(
                        V::Float(ratio),
                        format!("until ratio {ratio:.1}"), // i18n-skip
                        t::settings_value_seed_ratio(&format!("{ratio:.1}")),
                    )
                } else {
                    Choice::new(V::Float(ratio), "off", t::value_off())
                }
            })
            .collect(),
        K::SeedHours => {
            ints(&[1, 6, 12, 24, 72], &|h| (format!("{h} h"), t::duration_hours(h)))
        }
        K::UploadLimit => ints(&[0, 256, 512, 1024, 2048, 5120], &|kib| {
            if kib == 0 {
                ("unlimited".into(), t::settings_value_unlimited())
            } else {
                let bytes = kib as u64 * 1024;
                (format!("{}/s", kaeri_model::wording::human_bytes(bytes)), say::rate(bytes))
            }
        }),
        K::DownloadQuality => strs(&[
            ("standard", "standard", t::settings_quality_standard()),
            ("higher", "higher", t::settings_quality_higher()),
        ]),
        K::KeepNextEpisodes => ints(&[0, 1, 2, 3, 5, 10], &|n| {
            if n == 0 {
                ("off".into(), t::value_off())
            } else {
                (kaeri_model::wording::plural(n as usize, "episode"), t::episodes_count(n))
            }
        }),
        // The engine's own ladders, so a size or raise set on another device or in the
        // terminal is one of the choices here.
        K::SubtitleSize => {
            let (low, high, by) = SubtitlesConfig::SIZES;
            let sizes: Vec<i64> = (low..=high).step_by(by as usize).map(i64::from).collect();
            ints(&sizes, &|p| (format!("{p}%"), t::settings_subs_size_value(p)))
        }
        K::SubtitleFont => strs(&[
            ("default", "default", t::settings_subs_font_default()), // i18n-skip
            ("zen-kaku-gothic-new", "Zen Kaku Gothic New", "Zen Kaku Gothic New".into()), // i18n-skip
            ("serif", "serif", t::settings_subs_font_serif()), // i18n-skip
            ("monospace", "monospace", t::settings_subs_font_mono()), // i18n-skip
        ]),
        K::SubtitleColour => strs(&[
            ("white", "white", t::settings_subs_colour_white()), // i18n-skip
            ("yellow", "yellow", t::settings_subs_colour_yellow()), // i18n-skip
            ("cyan", "cyan", t::settings_subs_colour_cyan()),    // i18n-skip
            ("green", "green", t::settings_subs_colour_green()), // i18n-skip
        ]),
        K::SubtitleEdge => strs(&[
            ("outline", "outline", t::settings_subs_edge_outline()), // i18n-skip
            ("drop-shadow", "drop shadow", t::settings_subs_edge_shadow()), // i18n-skip
            ("none", "none", t::settings_subs_edge_none()),          // i18n-skip
        ]),
        K::SubtitleThickness => strs(&[
            ("thin", "thin", t::settings_subs_thin()), // i18n-skip
            ("medium", "medium", t::settings_subs_medium()), // i18n-skip
            ("thick", "thick", t::settings_subs_thick()), // i18n-skip
        ]),
        K::SubtitleBackground => strs(&[
            ("none", "none", t::settings_subs_background_none()), // i18n-skip
            ("each-line", "behind each line", t::settings_subs_background_line()), // i18n-skip
            ("all-lines", "behind all lines", t::settings_subs_background_all()), // i18n-skip
        ]),
        K::SubtitleOpacity => {
            let opacities: Vec<i64> =
                SubtitlesConfig::OPACITIES.iter().copied().map(i64::from).collect();
            ints(&opacities, &|p| (format!("{p}%"), say::percent(p as f64)))
        }
        K::SubtitleRaise => {
            let raises: Vec<i64> =
                (0..=SubtitlesConfig::MAX_RAISE).step_by(2).map(i64::from).collect();
            ints(&raises, &|p| {
                (format!("{p}% of the picture"), t::settings_subs_raise_value(p)) // i18n-skip
            })
        }
        K::StyledSubtitles => strs(&[
            ("keep", "keep their look", t::settings_subs_styled_keep()), // i18n-skip
            ("restyle", "restyle", t::settings_subs_styled_restyle()),   // i18n-skip
            ("strip", "remove all styling", t::settings_subs_styled_strip()), // i18n-skip
        ]),
        K::OpenAt => {
            strs(&[("watch", "watch", t::nav_watch()), ("read", "read", t::nav_read())])
        }
        K::NewChapters => strs(&[
            ("off", "off", t::value_off()),
            ("reading", "reading", t::settings_new_chapters_reading()),
        ]),
        K::WebtoonMode => strs(&[
            ("strip", "strip", t::settings_reader_strip()),
            ("paged", "paged", t::settings_reader_pages()),
        ]),
        K::SendProgressAfter => strs(&[
            ("chapter", "chapter", t::settings_progress_chapter()),
            ("close", "close", t::settings_progress_close()),
        ]),
        K::WhenTrackersDisagree => strs(&[
            ("furthest", "furthest", t::settings_disagree_furthest()),
            ("latest", "latest", t::settings_disagree_latest()),
        ]),
        K::CountsAsRead => strs(&[
            ("last-page", "last-page", t::settings_counts_read_value()),
            ("moving-on", "moving-on", t::settings_counts_read_moving_on()),
            ("marked", "marked", t::settings_counts_read_marked()),
        ]),
        _ if is_switch(key) => vec![
            Choice::new(V::Bool(false), "off", t::value_off()),
            Choice::new(V::Bool(true), "on", t::value_on()),
        ],
        _ => Vec::new(),
    }
}

/// Which of `key`'s choices the row stands on, by its words. Sub or dub, and the theme, say
/// the saved choice first with the session's beside it, and stand on the saved one.
pub fn current(row: &SettingRow) -> Option<usize> {
    let saved = match row.key {
        SettingKey::Translation | SettingKey::Theme => {
            row.value.split(" · ").next().unwrap_or(&row.value)
        }
        _ => row.value.as_str(),
    };
    choices(row.key).iter().position(|c| c.words == saved)
}

/// Whether a switch's row says it is on.
pub fn is_on(row: &SettingRow) -> bool {
    row.value == "on"
}

/// Whether the row can be changed from here.
pub fn editable(row: &SettingRow) -> bool {
    row.change.editable()
}

/// The text a typed row edits.
pub fn typed(row: &SettingRow) -> Option<&str> {
    match &row.change {
        SettingChange::Typed { text } => Some(text),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kaeri_model::settings::SettingsView;

    fn row(view: &SettingsView, key: SettingKey) -> SettingRow {
        view.rows
            .iter()
            .chain(&view.native_rows)
            .find(|r| r.key == key)
            .cloned()
            .unwrap_or_else(|| panic!("{key:?} has a row"))
    }

    #[test]
    fn every_choice_row_finds_its_value_among_its_choices_on_the_defaults() {
        let view = SettingsView::default();
        for r in view.rows.iter().chain(&view.native_rows) {
            if choices(r.key).is_empty() || r.key == SettingKey::Theme {
                continue;
            }
            assert!(
                current(r).is_some(),
                "{:?} says {:?}, which no choice says",
                r.key,
                r.value
            );
        }
    }

    /// Every size and raise the engine takes has its choice, so one set on the Mac, Windows or
    /// in the terminal is shown, not the choice that was there before.
    #[test]
    fn subtitle_size_and_raise_offer_every_step_the_engine_takes() {
        use kaeri_model::settings::{SettingChange, SettingKey as K};
        let words = |key| choices(key).into_iter().map(|c| c.words).collect::<Vec<_>>();
        let sizes = words(K::SubtitleSize);
        for p in (50..=200).step_by(10) {
            assert!(sizes.contains(&format!("{p}%")), "size {p}% has a choice");
        }
        assert_eq!(sizes.len(), 16);
        let raises = words(K::SubtitleRaise);
        for p in (0..=20).step_by(2) {
            assert!(
                raises.contains(&format!("{p}% of the picture")),
                "raise {p}% has a choice"
            );
        }
        assert_eq!(raises.len(), 11);
        let at = |key, value: &str| {
            current(&SettingRow { key, value: value.into(), change: SettingChange::Fixed })
        };
        assert!(at(K::SubtitleSize, "130%").is_some());
        assert!(at(K::SubtitleRaise, "6% of the picture").is_some());
        // An odd raise, which the Mac's stepper can set, stands on no choice.
        assert_eq!(at(K::SubtitleRaise, "7% of the picture"), None);
    }

    #[test]
    fn switches_read_on_and_off() {
        let view = SettingsView::default();
        assert!(is_on(&row(&view, SettingKey::AutoNext)));
        assert!(!is_on(&row(&view, SettingKey::Torrents)));
    }

    #[test]
    fn natural_names_no_shader_on_linux() {
        // F91: Linux's renderer runs no ArtCNN, so Natural's label names none; the engine's
        // row still says "natural · ArtCNN", and finds the choice by it.
        let labels: Vec<String> =
            choices(SettingKey::Upscaling).iter().map(Choice::label).collect();
        assert!(labels.iter().all(|l| !l.contains("ArtCNN")), "{labels:?}");
        assert!(labels.contains(&"Natural".to_owned()), "{labels:?}");
    }

    #[test]
    fn values_show_in_sentence_case_with_sub_and_dub_as_the_catalogue_says_them() {
        assert_eq!(shown("natural · ArtCNN"), "Natural · ArtCNN");
        assert_eq!(shown("sub"), "Subbed");
        assert_eq!(shown("1080p"), "1080p");
    }
}
