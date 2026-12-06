//! Golden screens: what the terminal draws, saved as text and compared cell for cell.
//!
//! The renderer and the reducer are about to be split by feature and moved across crates, and
//! these files are the proof that the moves change nothing on screen. So every scenario is drawn
//! at two sizes — 120×34, where lists carry their preview, and 80×24, where the rail collapses and
//! the help table pages — and every file records the style of each cell as well as its text: a
//! renderer moved without its bold or its colour must fail here, not in someone's terminal.
//!
//! **Deterministic by construction.** The clock is stopped mid-minute on a Monday and reads dates
//! in a fixed zone, so nothing depends on when or where the test runs; graphics are off, so no
//! cover is decoded; the palette is chosen rather than detected, so neither the terminal nor
//! `NO_COLOR` or `COLORTERM` reach it. Each scenario drives a fresh [`App`] the way the event
//! loop does — fixture updates in, keys pressed, a frame drawn after each — and the frame left at
//! the end is the golden.
//!
//! **The file format** (`goldens/<scenario>@<width>x<height>.txt`): the text grid first, one line
//! per row with trailing spaces trimmed; then a separator line; then the colour legend, and one
//! line per run of identically styled cells in a row — `r03 c12-27 fg=text bg=ground mod=BOLD`
//! — with cells in the terminal's default style left out. Colours that are the dark palette's
//! roles are written by role name, and the legend line says which colour each name stands for, so
//! a palette change shows once per file and a role change shows on the run it touches.
//!
//! An intended change is re-blessed with `KAERI_BLESS=1 cargo test -p kaeri-tui --test
//! goldens`, in its own commit, and reviewed as the `git diff` of these files.

use std::{fmt::Write as _, path::PathBuf, time::Duration};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kaeri_core::{
    config::Config,
    ids::{AnilistId, ProviderKey},
    traits::SourceCandidate,
};
use kaeri_model::{
    Msg,
    browsing::DubKnown,
    catalog::{
        Aired, AiringFact, AiringStatus, ContentList, Entry, FuzzyDate, LibrarySegment,
        RelatedTitle, ResumePoint, Season,
    },
    command::Command,
    downloads::{DownloadRow, DownloadState, SeedRow},
    episodes::{EpisodeKind, EpisodeRow},
    event::Event,
    home::{
        HomeAction, HomeEnd, HomeItem, HomeSection, HomeView, Playable, SectionKind, Spotlight,
        SpotlightCase,
    },
    jobs::JobId,
    missing::{CheckOutcome, EpisodeCheck},
    playback::SkipKind,
    present::SeasonYear,
    progress::TitleProgress,
    settings::{self, SettingsView},
    sources::{MatchCandidate, MatchQuestion, MetaSourceRow, ProviderRow, SourceOption},
    stores::{
        AnonymousDeviceRow, InviteLinkView, InvitePreview, InvitedStore, LocalPluginRow,
        OpenJoinView, Secret, StoreInviteRow, StoreMemberRow, StorePluginRow,
        StorePluginStatus, StoreRow, StoreState,
    },
    sync::{ConflictRow, DeviceCodePrompt, PullError, SyncState},
};
use kaeri_model::{
    group::{
        CloudUnavailable, SyncCloudView, SyncCloudWay, SyncCommand, SyncDeviceView,
        SyncFolderKind, SyncFolderView, SyncNoteView, SyncProblem, SyncSignInStep, SyncStatus,
    },
    profiles::{ProfileView, ProfilesView},
};
use kaeri_tui::{
    Action, App, Clock, Keymap, Overlay, Palette, Role, Zone,
    app::DeviceLine,
    eyecatch::{FRAME_MS, QUIET_HOLD_FRAMES, SWEEP_FRAMES},
    screens::{render_to_buffer, visible_rows},
};
use ratatui::{
    buffer::{Buffer, Cell},
    layout::Rect,
    style::{Color, Modifier},
};
use unicode_width::UnicodeWidthStr;

// ── The harness ────────────────────────────────────────────────────────────────────────────────

/// Both sizes every scenario is drawn at: a roomy terminal, and the classic one.
const SIZES: [(u16, u16); 2] = [(120, 34), (80, 24)];

/// Set to `1` to write the goldens instead of comparing against them.
const BLESS: &str = "KAERI_BLESS";

/// The line between a golden's text grid and its styles. Nothing on screen draws it.
const SEPARATOR: &str = "=== styles ===";

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// Monday 2026-10-19, 12:37:23 UTC. Mid-minute, so no countdown, clock time or elapsed time is
/// read on the edge of rolling over.
const NOW: i64 = 1_792_411_200 + 37 * MINUTE + 23;

/// The zone most scenarios read dates in: nine hours east, where `NOW` is 21:37 and a broadcast
/// three hours off is already tomorrow — which UTC would say differently, so the zone is pinned.
fn tokyo() -> Zone {
    Zone::hours_east(9).expect("nine hours is a zone")
}

/// One app, driven the way the event loop drives it, at one terminal size.
///
/// Every step draws a frame and throws it away, as the loop does between events: two pieces of
/// state only a frame can find out — how many pages the help table runs to, and where a list
/// overlay's window sits — come back from it to the app, and a key pressed before any frame
/// would read their defaults.
struct Screen {
    app: App,
    width: u16,
    height: u16,
}

impl Screen {
    fn new(width: u16, height: u16) -> Self {
        kaeri_i18n::set_language("en");
        let mut app = App::new(SettingsView::default(), Palette::dark(), Keymap::new());
        // Stopped before anything can start a job, so every job's running time is measured
        // against this clock's own instant.
        app.clock = Clock::fixed(NOW, tokyo());
        let mut screen = Self { app, width, height };
        screen.draw();
        screen
    }

    fn area(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }

    /// What the loop passes as the visible rows: the stage's height for the section on screen.
    fn rows(&self) -> usize {
        visible_rows(self.area(), self.app.nav.section())
    }

    /// A frame, drawn as the loop draws one: what it reports goes back to the app.
    fn draw(&mut self) -> Buffer {
        render_to_buffer(&mut self.app, self.width, self.height)
    }

    /// An action, as a bound key resolves to it. The work it asks for is not run: what the
    /// work would answer arrives as the fixture updates that follow.
    fn act(&mut self, action: Action) -> Option<Command> {
        let task = self.app.handle(action, self.rows());
        self.draw();
        task
    }

    /// Keys written the way the bindings are: `j`, `G`, `esc`, `enter`, `ctrl+k`.
    fn press(&mut self, keys: &[&str]) {
        for spec in keys {
            self.app.press(key(spec), self.rows());
            self.draw();
        }
    }

    /// Typed into whichever field has the keyboard, a key at a time.
    fn type_text(&mut self, text: &str) {
        for ch in text.chars() {
            self.app.press(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE), self.rows());
        }
        self.draw();
    }

    fn apply(&mut self, update: Event) {
        self.app.apply(update);
        self.draw();
    }

    /// The settings the engine answers a change with: `effective` in effect, `saved` in the file.
    fn settings(&mut self, effective: &Config, saved: &Config) {
        self.apply(Event::Settings(settings::view(effective, saved)));
    }

    /// A caption for the list on screen, sent before it as the binary sends one.
    fn caption(&mut self, text: &str) {
        let view = self.app.content_view().expect("a list on screen to caption");
        self.apply(Event::Caption { view, text: text.into() });
    }

    /// The answer to the list on screen.
    fn list(&mut self, entries: Vec<Entry>) {
        self.content(ContentList::Entries(entries));
    }

    fn content(&mut self, content: ContentList) {
        let update = self.app.content_here(content);
        self.apply(update);
    }

    /// Pasted into whichever field has the keyboard, arriving whole as bracketed paste does.
    fn paste(&mut self, text: &str) {
        self.app.paste(text);
        self.draw();
    }

    /// The open title's episode table, as its load answers.
    fn episodes(&mut self, rows: Vec<EpisodeRow>) {
        let update = self.app.episodes_here(rows);
        self.apply(update);
    }

    /// Start the job the loop would start for `task` as it runs it: the job's clock starts now.
    fn start(&mut self, task: &Command) -> JobId {
        let job = self.app.begin_job(task).expect("work someone waits on");
        self.draw();
        job
    }

    /// Time passes on the stopped clock.
    fn wait(&mut self, by: Duration) {
        self.app.clock.advance(by);
        self.draw();
    }

    /// The animation tick, `n` times, with the clock moved on as far as the frames take.
    fn frames(&mut self, n: u16) {
        for _ in 0..n {
            self.app.tick_animation();
            self.app.clock.advance(Duration::from_millis(FRAME_MS));
            self.draw();
        }
    }

    /// The idle tick, `n` times: toasts age, a settled rail step fetches, the pulse moves.
    fn idle(&mut self, n: usize) {
        for _ in 0..n {
            self.app.tick_toasts();
        }
        self.draw();
    }
}

/// One key, written the way the bindings are.
fn key(spec: &str) -> KeyEvent {
    let code = match spec {
        "esc" => KeyCode::Esc,
        "tab" => KeyCode::Tab,
        "enter" => KeyCode::Enter,
        "down" => KeyCode::Down,
        "up" => KeyCode::Up,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "backspace" => KeyCode::Backspace,
        _ => {
            if let Some(ch) = spec.strip_prefix("ctrl+") {
                let ch = ch.chars().next().expect("a key after ctrl+");
                return KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL);
            }
            KeyCode::Char(spec.chars().next().expect("a key"))
        }
    };
    KeyEvent::new(code, KeyModifiers::NONE)
}

/// Draw `scenario` afresh at each size and compare the frame it ends on with its golden.
fn check(name: &str, scenario: fn(&mut Screen)) {
    for (width, height) in SIZES {
        let mut screen = Screen::new(width, height);
        scenario(&mut screen);
        golden(name, &screen.draw());
    }
}

/// Compare `buffer` with the golden named for it and its size, or write it under
/// `KAERI_BLESS=1`.
fn golden(name: &str, buffer: &Buffer) {
    if let Err(failure) = compare(name, buffer) {
        panic!("{failure}");
    }
}

fn compare(name: &str, buffer: &Buffer) -> Result<(), String> {
    let file = format!("{name}@{}x{}.txt", buffer.area.width, buffer.area.height);
    let path = goldens_dir().join(&file);
    let actual = snapshot(buffer);
    let saved = std::fs::read_to_string(&path).ok();
    if saved.as_deref() == Some(actual.as_str()) {
        return Ok(());
    }
    if blessing() {
        std::fs::create_dir_all(goldens_dir()).expect("create the goldens directory");
        std::fs::write(&path, &actual).expect("write a golden");
        return Ok(());
    }
    let hint = "KAERI_BLESS=1 cargo test -p kaeri-tui --test goldens";
    Err(match saved {
        None => format!("no golden {file} yet; it would be:\n{actual}\nwrite it with {hint}"),
        Some(saved) => format!(
            "{file} differs from what was drawn:\n{}\nif the change is intended: {hint}",
            diff(&saved, &actual)
        ),
    })
}

fn blessing() -> bool {
    std::env::var_os(BLESS).is_some_and(|value| value == "1")
}

fn goldens_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("goldens")
}

/// The changed stretch between `saved` and `actual`, unified-diff style: a little context, the
/// saved lines with `-`, the drawn ones with `+`. One hunk, from the first line that differs to
/// the last, capped so a screen that changed wholesale stays readable in a test log.
fn diff(saved: &str, actual: &str) -> String {
    const CONTEXT: usize = 2;
    const SHOWN: usize = 24;
    let old: Vec<&str> = saved.lines().collect();
    let new: Vec<&str> = actual.lines().collect();
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let from = prefix.saturating_sub(CONTEXT);
    let mut out = format!("--- saved\n+++ drawn\n@@ line {} @@\n", prefix + 1);
    for line in &old[from..prefix] {
        let _ = writeln!(out, " {line}");
    }
    for (sign, lines) in
        [('-', &old[prefix..old.len() - suffix]), ('+', &new[prefix..new.len() - suffix])]
    {
        for line in lines.iter().take(SHOWN) {
            let _ = writeln!(out, "{sign}{line}");
        }
        if lines.len() > SHOWN {
            let _ = writeln!(out, "{sign}… {} more", lines.len() - SHOWN);
        }
    }
    for line in old[old.len() - suffix..].iter().take(CONTEXT) {
        let _ = writeln!(out, " {line}");
    }
    out
}

/// A buffer as a golden: the text grid, the separator, the legend, the style runs.
fn snapshot(buffer: &Buffer) -> String {
    let Rect { width, height, .. } = buffer.area;
    let mut out = String::new();
    for y in 0..height {
        // A wide character's second cell is written as nothing, the way a terminal shows it,
        // so a row of native script reads at its true width.
        let mut row = String::new();
        let mut x = 0;
        while x < width {
            let symbol = buffer[(x, y)].symbol();
            row.push_str(symbol);
            x += UnicodeWidthStr::width(symbol).max(1) as u16;
        }
        out.push_str(row.trim_end());
        out.push('\n');
    }
    out.push_str(SEPARATOR);
    out.push('\n');
    out.push_str(&legend());
    out.push('\n');
    for y in 0..height {
        let mut x = 0;
        while x < width {
            let style = style_of(&buffer[(x, y)]);
            let start = x;
            while x < width && style_of(&buffer[(x, y)]) == style {
                x += 1;
            }
            if !style.is_empty() {
                let _ = writeln!(out, "r{y:02} c{start:02}-{:02} {style}", x - 1);
            }
        }
    }
    out
}

/// The names colours are written by: the dark palette's roles, and the ground an overlay band
/// is cleared to.
fn named_colours() -> Vec<(&'static str, Color)> {
    let palette = Palette::dark();
    let mut names: Vec<(&'static str, Color)> =
        Role::ALL.iter().map(|role| (role.name(), palette.color(*role))).collect();
    names.push(("ground", palette.ground_ref().to_ratatui()));
    names
}

fn legend() -> String {
    let names: Vec<String> = named_colours()
        .into_iter()
        .map(|(name, colour)| format!("{name}={}", hex(colour)))
        .collect();
    format!("colours {}", names.join(" "))
}

fn hex(colour: Color) -> String {
    match colour {
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        other => format!("{other:?}").to_lowercase(),
    }
}

fn colour_name(colour: Color) -> String {
    named_colours()
        .into_iter()
        .find(|(_, named)| *named == colour)
        .map_or_else(|| hex(colour), |(name, _)| name.to_owned())
}

/// A cell's style as a run is written: `fg=… bg=… mod=…`, each part only when it is not the
/// terminal's default, and nothing at all for a cell in the default style.
fn style_of(cell: &Cell) -> String {
    let mut parts = Vec::new();
    if cell.fg != Color::Reset {
        parts.push(format!("fg={}", colour_name(cell.fg)));
    }
    if cell.bg != Color::Reset {
        parts.push(format!("bg={}", colour_name(cell.bg)));
    }
    if !cell.modifier.is_empty() {
        parts.push(format!("mod={}", modifiers(cell.modifier)));
    }
    parts.join(" ")
}

/// Modifier names in a fixed order, so the text never depends on how a set prints itself.
fn modifiers(set: Modifier) -> String {
    const NAMES: [(Modifier, &str); 9] = [
        (Modifier::BOLD, "BOLD"),
        (Modifier::DIM, "DIM"),
        (Modifier::ITALIC, "ITALIC"),
        (Modifier::UNDERLINED, "UNDERLINED"),
        (Modifier::SLOW_BLINK, "SLOW_BLINK"),
        (Modifier::RAPID_BLINK, "RAPID_BLINK"),
        (Modifier::REVERSED, "REVERSED"),
        (Modifier::HIDDEN, "HIDDEN"),
        (Modifier::CROSSED_OUT, "CROSSED_OUT"),
    ];
    let names: Vec<&str> =
        NAMES.iter().filter(|(flag, _)| set.contains(*flag)).map(|(_, name)| *name).collect();
    names.join("|")
}

/// Every scenario, by name: a test each, and the list the stale-file check reads.
#[path = "golden_scenes/series.rs"]
mod series_scenes;
use series_scenes::{series_chapters_loading, series_failed, series_offline, series_page};
#[path = "golden_scenes/reader.rs"]
mod reader_scenes;
use reader_scenes::{
    reader_blocks_after_resumed, reader_chapter_failed, reader_end_caught_up,
    reader_end_extras, reader_end_finished, reader_end_not_out, reader_end_offline,
    reader_end_page, reader_fit_width, reader_go_to_page, reader_help, reader_images_off,
    reader_manga_settings, reader_novel, reader_novel_help, reader_novel_settings,
    reader_novel_small, reader_one_page, reader_opening, reader_page_failed,
    reader_page_loading, reader_spread_bare, reader_strip, reader_strip_gap, reader_strip_help,
    reader_two_pages, reader_two_pages_blocks, reader_two_pages_wide, reader_zoom,
};

macro_rules! scenarios {
    ($($name:ident),+ $(,)?) => {
        const SCENARIOS: &[&str] = &[$(stringify!($name)),+];

        /// Every scenario with the function that sets it up.
        const SCENARIO_FNS: &[(&str, fn(&mut Screen))] = &[$((stringify!($name), $name)),+];

        mod golden {
            $(
                #[test]
                fn $name() {
                    super::check(stringify!($name), super::$name);
                }
            )+
        }
    };
}

scenarios! {
    home_watching,
    home_native,
    home_long,
    home_first_run,
    read_home_first_run,
    read_home_demo_only,
    read_home_history,
    read_search_mid,
    read_search_failed,
    read_search_sources_only,
    read_search_nothing,
    read_search_filters,
    read_keys,
    series_page,
    series_offline,
    series_chapters_loading,
    series_failed,
    both_home_shows,
    both_home_reading,
    medium_first_run,
    medium_turn_off,
    settings_kaeri_is_for,
    home_offline,
    home_next_section,
    home_not_found,
    home_undo,
    continue_loading,
    calendar,
    seasonal,
    search_results,
    search_counts,
    search_trending_week,
    library,
    downloads,
    providers,
    accounts,
    settings,
    immersive,
    title,
    title_not_started,
    title_missing,
    title_missing_checking,
    title_missing_still,
    title_missing_no_answer,
    title_missing_found,
    title_missing_after,
    title_missing_long_ago,
    title_missing_offline,
    title_missing_light,
    episodes,
    episodes_long_filtered,
    episodes_go_typing,
    episodes_go_to,
    episodes_go_none,
    episodes_from_anilist,
    now_playing,
    now_playing_paused_skip,
    eyecatch_starting,
    eyecatch_covering,
    eyecatch_held,
    eyecatch_still_resolving,
    activity_and_toasts,
    help,
    help_last_page,
    command_palette,
    accounts_overlay,
    conflicts,
    list_status,
    rate,
    search_filters,
    logs,
    disambiguate,
    sources,
    source_provider,
    source_provider_missing,
    watch_order,
    watch_order_long,
    recommendations,
    download_range,
    edit_setting,
    manual_query,
    kitsu_username,
    kitsu_password,
    plugin_stores,
    plugin_store,
    store_members,
    join_store,
    store_confirm,
    store_confirm_named,
    plugin_action,
    invite_name,
    invite_link,
    publish_pick,
    open_store_confirm,
    open_store_members,
    open_link,
    open_link_confirm,
    continue_empty,
    continue_all_hidden,
    continue_failed,
    calendar_empty,
    search_empty,
    search_unsent,
    search_loading,
    search_no_matches,
    search_failed,
    library_no_account,
    library_failed,
    episodes_loading,
    episodes_no_source,
    episodes_none_listed,
    episodes_not_aired,
    episodes_filtered_out,
    downloads_empty,
    providers_none,
    accounts_none,
    together_empty,
    together_lobby,
    together_chat,
    together_chat_hidden,
    together_recent,
    together_first_room,
    together_renamed,
    join_room_seen_as,
    settings_room_name,
    settings_room_name_set,
    room_name_empty,
    room_name_typed,
    room_name_full,
    stores_none_joined,
    store_empty,
    members_loading,
    logs_empty,
    devices_off,
    devices_road,
    devices_clouds,
    devices_wait,
    devices_nextcloud_wait,
    devices_webdav_password,
    devices_folder,
    devices_on,
    devices_alone,
    devices_setting_up,
    devices_signed_out,
    devices_problem,
    recovery_key,
    recovery_key_qr,
    restore_wrong_key,
    start_over_restore,
    start_over_focused,
    start_over_confirm,
    start_over_clearing,
    start_over_setting_up,
    start_over_key,
    start_over_failed,
    start_over_offline,
    start_over_failed_after_close,
    start_over_cancel,
    started_over_elsewhere,
    started_over_restore,
    pair_show,
    pair_expired,
    pair_enter_code,
    pair_address_error,
    remove_device_confirm,
    device_page,
    device_rename,
    new_key_confirm,
    devices_notes,
    turn_off_confirm,
    profiles_two,
    add_profile,
    private_notice,
    private_chip,
    private_palette,
    private_title,
    private_title_always,
    private_title_palette,
    private_accounts,
    private_accounts_on,
    reader_opening,
    reader_two_pages,
    reader_two_pages_blocks,
    reader_blocks_after_resumed,
    reader_one_page,
    reader_images_off,
    reader_page_loading,
    reader_page_failed,
    reader_chapter_failed,
    reader_end_page,
    reader_end_caught_up,
    reader_end_not_out,
    reader_end_offline,
    reader_end_extras,
    reader_end_finished,
    reader_help,
    reader_go_to_page,
    reader_fit_width,
    reader_zoom,
    reader_strip,
    reader_strip_gap,
    reader_strip_help,
    reader_two_pages_wide,
    reader_spread_bare,
    reader_novel,
    reader_novel_small,
    reader_novel_settings,
    reader_novel_help,
    reader_manga_settings,
}

/// The reader's scenes at the size the board draws them, where that is neither of the two.
#[test]
fn reader_scenes_at_the_board_s_sizes() {
    for (name, scenario, (width, height)) in reader_scenes::BOARD {
        let mut screen = Screen::new(*width, *height);
        scenario(&mut screen);
        golden(name, &screen.draw());
    }
}

/// The window can shrink to almost nothing between frames. Every reader screen, set up at a
/// normal size, then drawn at 1x1, 2x2 and just under the smallest it shows a page in, draws
/// without a panic.
#[test]
fn reader_screens_draw_in_a_tiny_window() {
    let scenes = SCENARIO_FNS
        .iter()
        .filter(|(name, _)| name.starts_with("reader_"))
        .map(|(name, scenario)| (*name, *scenario))
        .chain(reader_scenes::BOARD.iter().map(|(name, scenario, _)| (*name, *scenario)));
    for (name, scenario) in scenes {
        let mut screen = Screen::new(120, 34);
        scenario(&mut screen);
        for (width, height) in [(1, 1), (2, 2), (39, 11), (120, 34)] {
            screen.width = width;
            screen.height = height;
            let drawn =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| screen.draw()));
            assert!(drawn.is_ok(), "{name} panicked at {width}x{height}");
        }
    }
}

/// A golden left behind by a renamed or removed scenario is a file nothing checks, and reads as
/// coverage that is not there. Removed under `KAERI_BLESS=1`.
#[test]
fn every_golden_belongs_to_a_scenario() {
    let wanted: Vec<String> = SCENARIOS
        .iter()
        .flat_map(|name| SIZES.iter().map(move |(w, h)| format!("{name}@{w}x{h}.txt")))
        .chain(
            reader_scenes::BOARD.iter().map(|(name, _, (w, h))| format!("{name}@{w}x{h}.txt")),
        )
        .collect();
    let Ok(dir) = std::fs::read_dir(goldens_dir()) else { return };
    let mut stale = Vec::new();
    for entry in dir {
        let path = entry.expect("a directory entry").path();
        let file = path.file_name().and_then(|f| f.to_str()).unwrap_or_default().to_owned();
        // Goldens only: the directory also holds the attributes that keep their line endings.
        if file.ends_with(".txt") && !wanted.contains(&file) {
            if blessing() {
                std::fs::remove_file(&path).expect("remove a stale golden");
            } else {
                stale.push(file);
            }
        }
    }
    assert!(
        stale.is_empty(),
        "goldens with no scenario: {stale:?} — remove them with {BLESS}=1"
    );
}

/// The format itself: text, legend, runs, and the default style left out.
#[test]
fn a_golden_records_text_and_every_styled_run() {
    let palette = Palette::dark();
    let mut buffer = Buffer::empty(Rect::new(0, 0, 12, 2));
    buffer.set_string(0, 0, "Kaze", palette.style(Role::Text).add_modifier(Modifier::BOLD));
    buffer.set_string(5, 0, "no", palette.style(Role::TextDim));
    buffer.set_string(2, 1, "▌", palette.fill(Role::Obi).fg(Color::Rgb(1, 2, 3)));
    let text = snapshot(&buffer);
    let expected = format!(
        "Kaze no\n  ▌\n{SEPARATOR}\n{}\nr00 c00-03 fg=text mod=BOLD\nr00 c05-06 fg=text-dim\n\
         r01 c02-02 fg=#010203 bg=obi\n",
        legend()
    );
    assert_eq!(text, expected);
    assert!(legend().starts_with("colours text=#e4e0d6 text-dim=#a8aec9 "), "{}", legend());
}

/// A changed golden fails with the lines that changed, between the lines around them.
#[test]
fn a_changed_screen_fails_with_its_diff() {
    let saved = "a\nb\nc\nd\ne\n";
    let drawn = "a\nb\nC\nd\ne\n";
    assert_eq!(
        diff(saved, drawn),
        "--- saved\n+++ drawn\n@@ line 3 @@\n a\n b\n-c\n+C\n d\n e\n"
    );
}

// ── Fixtures ───────────────────────────────────────────────────────────────────────────────────
//
// Invented titles, studios, people and `*.example` hosts throughout. Times are relative to `NOW`
// and never land on a minute, so what a countdown rounds to is never in doubt.

fn id(n: u32) -> AnilistId {
    AnilistId::new(n)
}

fn hoshikuzu() -> Entry {
    Entry {
        secondary: Some("The Stardust Traveller".into()),
        format: Some("TV".into()),
        episodes: Some(12),
        year: Some(2026),
        score: Some(84),
        studio: Some("Studio Kawasemi".into()),
        synopsis: "A lamplighter on a dying comet rides the last mail coach between the \
                   stars, delivering letters to towns that may no longer exist. Each stop is a \
                   world, and each letter a reason to keep the lamps lit one more night."
            .into(),
        cover_url: Some("https://img.example/cover/hoshikuzu.jpg".into()),
        banner_url: Some("https://img.example/banner/hoshikuzu.jpg".into()),
        genres: vec!["Adventure".into(), "Fantasy".into(), "Slice of Life".into()],
        available_on: vec!["Hikari Library".into(), "Nami TV".into()],
        progress: Some(TitleProgress { done: 3, next: 4 }),
        resume: Some(ResumePoint { position: 812.0, fraction: Some(0.57) }),
        last_aired: Some(Aired { episode: 4, ago: 2 * DAY + 3 * HOUR + 7 * MINUTE + 41 }),
        next_episode: Some(5),
        next_airing_in: Some(4 * DAY + 20 * HOUR + 13 * MINUTE + 27),
        airing_in: Some(4 * DAY + 20 * HOUR + 13 * MINUTE + 27),
        ..Entry::new(id(101), "Hoshikuzu no Tabibito")
    }
}

fn kaze() -> Entry {
    Entry {
        secondary: Some("Letters on the Wind".into()),
        format: Some("TV".into()),
        episodes: Some(24),
        year: Some(2026),
        score: Some(79),
        studio: Some("Atelier Hotaru".into()),
        synopsis: "A postwoman in a hill town reads the wind for letters nobody sent.".into(),
        genres: vec!["Drama".into(), "Romance".into()],
        progress: Some(TitleProgress { done: 6, next: 7 }),
        last_aired: Some(Aired { episode: 9, ago: DAY + 2 * HOUR + 4 * MINUTE + 13 }),
        next_episode: Some(10),
        next_airing_in: Some(5 * DAY + 21 * HOUR + 22 * MINUTE + 47),
        airing_in: Some(5 * DAY + 21 * HOUR + 22 * MINUTE + 47),
        ..Entry::new(id(102), "Kaze no Tegami")
    }
}

fn yoru() -> Entry {
    Entry {
        secondary: Some("The Night Library".into()),
        format: Some("TV".into()),
        episodes: Some(13),
        year: Some(2026),
        score: Some(88),
        studio: Some("Studio Kawasemi".into()),
        synopsis: "The city library opens only after midnight, and only to readers who have \
                   lost something."
            .into(),
        genres: vec!["Mystery".into(), "Supernatural".into()],
        progress: Some(TitleProgress { done: 5, next: 6 }),
        last_aired: Some(Aired { episode: 5, ago: 5 * DAY + 21 * HOUR + 18 * MINUTE + 51 }),
        next_episode: Some(6),
        next_airing_in: Some(2 * HOUR + 41 * MINUTE + 9),
        airing_in: Some(2 * HOUR + 41 * MINUTE + 9),
        ..Entry::new(id(103), "Yoru no Toshokan")
    }
}

fn tsuki() -> Entry {
    Entry {
        secondary: Some("Song of the Moon Whale".into()),
        format: Some("TV".into()),
        episodes: Some(12),
        year: Some(2025),
        score: Some(91),
        studio: Some("Kumo Pictures".into()),
        synopsis: "Every hundred years a whale crosses the moon, and a girl in a \
                   lighthouse is the only one who hears it sing."
            .into(),
        genres: vec!["Drama".into(), "Fantasy".into()],
        progress: Some(TitleProgress { done: 7, next: 8 }),
        ..Entry::new(id(104), "Tsuki to Kujira no Uta")
    }
}

/// A list of invented titles, scored, for the long lists. Past the twenty-four names the titles
/// come round again as second seasons.
fn catalogue(n: usize) -> Vec<Entry> {
    const TITLES: [&str; 24] = [
        "Hoshikuzu no Tabibito",
        "Kaze no Tegami",
        "Yoru no Toshokan",
        "Tsuki to Kujira no Uta",
        "Hanabi Shoutengai",
        "Kitsune Ekiben",
        "Umibe no Kissaten",
        "Mori no Kajiya",
        "Ginga Yuubinkyoku",
        "Komorebi Ryokan",
        "Tetsu no Hanazono",
        "Ame Furu Machi no Robotto",
        "Kumo no Ue no Gakkou",
        "Shiosai Radio Kyoku",
        "Fuyu no Shika to Tabi",
        "Natsukusa Tanteisha",
        "Hotaru Line Kaisoku",
        "Kagami Kissa Ruri",
        "Sakanaya no Musume",
        "Tanuki Densha Monogatari",
        "Yuki Usagi Biyori",
        "Kirin Koubou",
        "Uta no Tou no Majo",
        "Akari Shokudou",
    ];
    TITLES
        .iter()
        .cycle()
        .take(n)
        .enumerate()
        .map(|(i, title)| {
            let n = i as u32;
            let title =
                if i < TITLES.len() { (*title).to_owned() } else { format!("{title} II") };
            Entry {
                format: Some(if n % 5 == 4 { "MOVIE" } else { "TV" }.into()),
                episodes: Some(if n % 5 == 4 { 1 } else { 12 + n % 3 * 12 }),
                year: Some(2026),
                score: Some(92 - n),
                studio: Some(
                    ["Studio Kawasemi", "Atelier Hotaru", "Kumo Pictures"][i % 3].into(),
                ),
                genres: vec![["Adventure", "Comedy", "Drama", "Mystery"][i % 4].into()],
                synopsis: format!("{title}: a story told in twelve evenings."),
                ..Entry::new(id(200 + n), title)
            }
        })
        .collect()
}

/// Two plugins ready and torrents off, as the binary reports them once sources are up.
fn sources_ready() -> Event {
    Event::Providers(vec![
        ProviderRow {
            id: "yamabiko".into(),
            kind: "plugin".into(),
            state: "ready".into(),
            latency_ms: Some(182),
            last_error: None,
            usable: true,
            held_back: false,
            ..Default::default()
        },
        ProviderRow {
            id: "tsubame".into(),
            kind: "plugin".into(),
            state: "ready".into(),
            latency_ms: Some(431),
            last_error: None,
            usable: true,
            held_back: false,
            ..Default::default()
        },
    ])
}

/// AniList signed in as an invented reader, with two changes waiting to go out.
fn anilist_signed_in() -> Event {
    Event::Sync(Box::new(SyncState {
        tracker: "anilist".into(),
        connected: true,
        user: Some("tsubame_reads".into()),
        storage: Some("OS keychain".into()),
        outbox: 2,
        last: Some("pulled 214 titles".into()),
        ..SyncState::new("anilist")
    }))
}

/// The app as it stands once sources and the tracker have reported, on a section.
fn settled_on(s: &mut Screen, section: u8) -> Option<Command> {
    s.apply(sources_ready());
    s.apply(anilist_signed_in());
    s.act(Action::JumpSection(section))
}

// ── Sections ───────────────────────────────────────────────────────────────────────────────────

/// Home's items, from the made-up titles: `(entry, action, line, reason, because, starts)` rows.
fn home_item(entry: Entry, action: HomeAction, line: Option<Msg>) -> HomeItem {
    HomeItem {
        entry,
        action,
        line,
        episode: None,
        resume: None,
        progress: None,
        new: false,
        airs_at: None,
        day: None,
        reason: None,
        starts: None,
        playable: Playable::Unknown,
        because: None,
        last_device: None,
    }
}

fn home_section(kind: SectionKind, title: Msg, items: Vec<HomeItem>) -> HomeSection {
    HomeSection { kind, title, total: items.len() as u32, items, view_all: None }
}

/// A suggestion: the engine's short reason in `line`, and the finished title for a recommendation.
fn suggestion(
    entry: Entry,
    reason: kaeri_model::up_next::UpNextReason,
    line: Msg,
    because: Option<&str>,
) -> HomeItem {
    HomeItem {
        reason: Some(reason),
        because: because.map(Into::into),
        episode: Some(1),
        ..home_item(entry, HomeAction::Play, Some(line))
    }
}

/// A week entry: the day counted from today, and when the episode airs.
fn broadcast(entry: Entry, day: u32, episode: u32, at: i64) -> HomeItem {
    HomeItem {
        episode: Some(episode),
        day: Some(day),
        airs_at: Some(at),
        ..home_item(entry, HomeAction::Nothing, None)
    }
}

fn home_view(
    spotlight: Option<Spotlight>,
    sections: Vec<HomeSection>,
    end: HomeEnd,
) -> HomeView {
    HomeView {
        spotlight,
        sections,
        pending: Vec::new(),
        end: Some(end),
        offline: false,
        offline_since: None,
        failed: false,
        season: Some(SeasonYear { season: Season::Fall, year: 2026 }),
    }
}

fn continuing(entry: Entry, episode: u32, minutes: i64) -> Spotlight {
    Spotlight {
        case: SpotlightCase::Continuing,
        label: Msg::HomeSpotlightContinuing,
        entry,
        episode,
        action: HomeAction::Resume,
        reason: None,
        resume: None,
        starts: None,
        playable: Playable::Unknown,
        line: Some(Msg::HomeTimeLeft { episode: i64::from(episode), minutes }),
        because: None,
        last_device: None,
    }
}

/// Home in the first case, as on the board: the spotlight is the show being watched, Continue,
/// the week, the suggestions, the season and a taste shelf.
fn watching_view() -> HomeView {
    use kaeri_model::up_next::UpNextReason::{NewSeason, Planning, Recommended};
    let pick = |at: usize| catalogue(24).swap_remove(at);
    let progress = |entry: Entry, line: Msg| HomeItem {
        episode: Some(5),
        ..home_item(entry, HomeAction::Resume, Some(line))
    };
    let continue_ = home_section(
        SectionKind::Continue,
        Msg::HomeContinue,
        vec![
            HomeItem { new: true, ..progress(kaze(), Msg::HomeEpisodeOutToday { episode: 5 }) },
            progress(pick(5), Msg::HomeTimeLeft { episode: 9, minutes: 21 }),
            progress(pick(8), Msg::HomeEpisodeOut { episode: 2 }),
            progress(yoru(), Msg::HomeTimeLeft { episode: 8, minutes: 3 }),
        ],
    );
    let week = home_section(
        SectionKind::ThisWeek,
        Msg::HomeThisWeek,
        vec![
            broadcast(pick(4), 0, 8, NOW + 5 * HOUR),
            broadcast(hoshikuzu(), 1, 9, NOW + DAY + 9 * HOUR),
            broadcast(pick(6), 3, 11, NOW + 3 * DAY + 2 * HOUR),
        ],
    );
    let up_next = home_section(
        SectionKind::UpNext,
        Msg::HomeUpNext,
        vec![
            suggestion(pick(9), NewSeason, Msg::HomeReasonNewSeason, None),
            suggestion(tsuki(), Planning, Msg::HomeReasonPlanning, None),
            suggestion(
                pick(10),
                Recommended,
                Msg::HomeReasonRecommended,
                Some("Kumo no Ue no Toshokan"),
            ),
        ],
    );
    let season = home_section(
        SectionKind::ThisSeason,
        Msg::HomeThisSeason,
        vec![
            HomeItem {
                episode: Some(5),
                ..home_item(
                    pick(11),
                    HomeAction::Play,
                    Some(Msg::HomeEpisodeOutShort { episode: 5 }),
                )
            },
            HomeItem {
                episode: Some(4),
                ..home_item(
                    pick(12),
                    HomeAction::Play,
                    Some(Msg::HomeEpisodeOutShort { episode: 4 }),
                )
            },
        ],
    );
    let because = home_section(
        SectionKind::Because,
        Msg::HomeBecause { title: "Kumo no Ue no Toshokan".into() },
        vec![suggestion(
            pick(13),
            Recommended,
            Msg::HomeReasonRecommended,
            Some("Kumo no Ue no Toshokan"),
        )],
    );
    home_view(
        Some(continuing(hoshikuzu(), 3, 12)),
        vec![continue_, week, up_next, season, because],
        HomeEnd::Everything,
    )
}

/// Home, the first screen: a resumable episode on top, then Continue, the week, suggestions, the
/// season and a taste shelf, each a ruled heading with one line per title.
fn home_watching(s: &mut Screen) {
    settled_on(s, 1);
    s.apply(Event::Home(Box::new(watching_view())));
}

/// Home with titles in Japanese script, two cells a character: each is cut at its column, never
/// running into the trailing text, and the long one ends in an ellipsis.
fn home_native(s: &mut Screen) {
    settled_on(s, 1);
    let named = |entry: Entry, title: &str| Entry { title: title.into(), ..entry };
    let mut view = watching_view();
    view.spotlight = Some(continuing(named(hoshikuzu(), "星屑の旅人"), 3, 12));
    let names = ["風の手紙", "夜の図書館と眠らない司書たちの長い長い夜の物語", "月と鯨の歌"];
    for (item, name) in view.sections[0].items.iter_mut().zip(names) {
        item.entry = named(item.entry.clone(), name);
    }
    s.apply(Event::Home(Box::new(view)));
}

/// Continue at its limit with the shelves under it, the cursor on the last suggestion: the window
/// follows it down and keeps the heading of the group it enters.
fn home_long(s: &mut Screen) {
    settled_on(s, 1);
    let mut view = watching_view();
    let cards = catalogue(16);
    let mut shown: Vec<HomeItem> = cards
        .iter()
        .map(|entry| HomeItem {
            episode: Some(2),
            ..home_item(
                entry.clone(),
                HomeAction::Resume,
                Some(Msg::HomeTimeLeft { episode: 2, minutes: 11 }),
            )
        })
        .collect();
    shown.truncate(12);
    view.sections[0].total = 16;
    view.sections[0].items = shown;
    let rows: usize =
        view.sections.iter().map(|section| section.items.len()).sum::<usize>() + 1;
    s.apply(Event::Home(Box::new(view)));
    s.press(&vec!["j"; rows - 4]);
}

/// A first run, signed out: nothing watched, so the spotlight is a popular pick and what airs
/// today stands in for the week; the closing line asks for a tracker.
fn home_first_run(s: &mut Screen) {
    settled_on(s, 1);
    let pick = |at: usize| catalogue(24).swap_remove(at);
    let spotlight = Spotlight {
        case: SpotlightCase::Popular,
        label: Msg::HomeSpotlightPopular,
        action: HomeAction::Play,
        line: None,
        ..continuing(pick(11), 1, 0)
    };
    let today = home_section(
        SectionKind::AiringToday,
        Msg::HomeAiringToday,
        vec![
            HomeItem {
                airs_at: Some(NOW + 3 * HOUR),
                episode: Some(8),
                ..home_item(
                    kaze(),
                    HomeAction::Play,
                    Some(Msg::HomeEpisodeOutShort { episode: 8 }),
                )
            },
            HomeItem {
                airs_at: Some(NOW + 6 * HOUR),
                episode: Some(4),
                ..home_item(
                    pick(6),
                    HomeAction::Play,
                    Some(Msg::HomeEpisodeOutShort { episode: 4 }),
                )
            },
        ],
    );
    let season = home_section(
        SectionKind::ThisSeason,
        Msg::HomeThisSeason,
        vec![home_item(
            pick(12),
            HomeAction::Play,
            Some(Msg::HomeEpisodeOutShort { episode: 4 }),
        )],
    );
    s.apply(Event::Home(Box::new(home_view(
        Some(spotlight),
        vec![today, season],
        HomeEnd::SignIn,
    ))));
}

/// Offline with a kept Home: the line at the top says when the oldest part was loaded.
fn home_offline(s: &mut Screen) {
    settled_on(s, 1);
    let mut view = watching_view();
    view.offline = true;
    view.offline_since = Some(NOW - 23 * MINUTE);
    s.apply(Event::Home(Box::new(view)));
}

/// Tab on Home jumps to the first row of the next group.
fn home_next_section(s: &mut Screen) {
    settled_on(s, 1);
    s.apply(Event::Home(Box::new(watching_view())));
    s.press(&["tab"]);
}

/// The sources check found nothing for the highlighted suggestion: the row says so.
fn home_not_found(s: &mut Screen) {
    settled_on(s, 1);
    let view = watching_view();
    let id = view.section(SectionKind::UpNext).expect("up next").items[0].entry.id;
    s.apply(Event::Home(Box::new(view)));
    s.press(&["tab", "tab", "tab"]);
    s.apply(Event::TitlePlayable { id, playable: Playable::NotFound });
}

/// After Not interested the first suggestion is gone and the status line offers Undo.
fn home_undo(s: &mut Screen) {
    settled_on(s, 1);
    s.apply(Event::Home(Box::new(watching_view())));
    s.press(&["tab", "tab", "tab", "x"]);
}

/// The first frame after launch: Continue asked for, nothing back yet, the skeleton's shimmer a
/// few ticks down its rows.
fn continue_loading(s: &mut Screen) {
    s.idle(7);
}

/// The calendar a week either side of today, in a zone where one broadcast three hours off is
/// already tomorrow. Aired episodes of tracked shows carry the state role.
fn calendar(s: &mut Screen) {
    settled_on(s, 2);
    let airing = |entry: Entry, episode: u32, secs: i64| Entry {
        airing_episode: Some(episode),
        airing_in: Some(secs),
        airing_at: Some(NOW + secs),
        ..entry
    };
    let pick = |at: usize| catalogue(9).swap_remove(at);
    let (kitsune, umibe, mori) = (pick(5), pick(6), pick(7));
    s.list(vec![
        airing(kaze(), 9, -(DAY + 2 * HOUR + 4 * MINUTE + 13)),
        airing(kitsune, 3, -(DAY + 3 * HOUR + 51 * MINUTE + 7)),
        airing(yoru(), 5, -(5 * HOUR + 22 * MINUTE + 41)),
        airing(umibe, 2, 2 * HOUR + 41 * MINUTE + 9),
        airing(mori, 7, DAY + 4 * HOUR + 2 * MINUTE + 51),
        airing(hoshikuzu(), 5, 4 * DAY + 20 * HOUR + 13 * MINUTE + 27),
    ]);
}

/// Seasonal, captioned with its season, the cursor far enough down a list longer than either
/// screen that the window has scrolled under the caption it holds.
fn seasonal(s: &mut Screen) {
    settled_on(s, 3);
    s.caption("fall 2026");
    s.list(catalogue(40));
    s.press(&["j"; 33]);
}

/// A search with two filters set, run, and the keyboard moved down into its results.
fn search_results(s: &mut Screen) {
    settled_on(s, 4);
    s.type_text("no");
    s.act(Action::FilterSearch);
    // Genre to the first, then the year down from next year to this one.
    s.press(&["right", "down", "right", "right", "esc"]);
    s.press(&["enter"]);
    s.caption("first 50 — narrow the search for the rest");
    s.list(catalogue(24).into_iter().filter(|e| e.title.contains("no")).collect());
    s.press(&["down", "down"]);
}

/// A made-up title for the count scenarios: a TV series of `episodes`, scored.
fn counted(n: u32, title: &str, episodes: Option<u32>, score: Option<u32>) -> Entry {
    Entry {
        format: Some("TV".into()),
        episodes,
        year: Some(2026),
        score,
        genres: vec!["Drama".into()],
        synopsis: format!("{title}: a story told in twelve evenings."),
        ..Entry::new(id(300 + n), title)
    }
}

/// Still airing: `out` episodes out.
fn airing(entry: Entry, out: u32) -> Entry {
    Entry { next_episode: Some(out + 1), status: Some(AiringStatus::Releasing), ..entry }
}

/// A dub a source said the title has, to episode `through` or with no count.
fn dubbed(entry: Entry, through: Option<u32>) -> Entry {
    Entry { dub: Some(DubKnown { through, complete: false }), ..entry }
}

fn movie(entry: Entry) -> Entry {
    Entry { format: Some("MOVIE".into()), episodes: Some(1), ..entry }
}

fn not_out(entry: Entry, start: Option<FuzzyDate>) -> Entry {
    Entry { status: Some(AiringStatus::NotYetReleased), start_date: start, ..entry }
}

/// A search with words, its results counted: a dub to an episode, a dub with no count, airing
/// with and without a total, movies, a start date, and one not out with none.
fn search_counts(s: &mut Screen) {
    settled_on(s, 4);
    s.type_text("lantern");
    s.press(&["enter"]);
    let keeper = Entry {
        synopsis:
            "A lamp keeper's daughter takes over the harbour light the winter her father \
                   loses his sight."
                .into(),
        ..dubbed(counted(2, "The Lantern Keeper's Daughter", Some(12), Some(86)), Some(12))
    };
    s.list(vec![
        dubbed(
            airing(counted(1, "Lantern Street Casebook", Some(412), Some(88)), 402),
            Some(64),
        ),
        keeper,
        dubbed(movie(counted(3, "Paper Lantern Express", None, Some(84))), None),
        airing(counted(4, "Lanterns of Hoshimi", Some(24), Some(81)), 5),
        not_out(
            counted(5, "Lantern Festival Club", Some(12), None),
            Some(FuzzyDate { year: 2027, month: Some(1), day: Some(9) }),
        ),
        counted(6, "The Lantern Room", Some(26), Some(79)),
        dubbed(counted(7, "Ninth Lantern", Some(13), Some(77)), None),
        counted(8, "Lanternfish Diary", Some(24), Some(74)),
        airing(counted(9, "Kitsune Lantern Radio", None, Some(72)), 5),
        movie(counted(10, "One Lantern Left", None, Some(70))),
        dubbed(counted(11, "Lantern Bearers of Kiri", Some(12), Some(69)), Some(6)),
        not_out(counted(12, "Lanternlight Shrine", None, None), None),
    ]);
    s.press(&["down", "down"]);
}

/// Browse with nothing typed, sorted by Trending this week from the filters: the period at the
/// far end of the prompt, and `z` offered for a pick from the list's filters.
fn search_trending_week(s: &mut Screen) {
    settled_on(s, 4);
    s.act(Action::FilterSearch);
    s.press(&["down"; 5]);
    // Popularity, Score, Trending today, Trending this week.
    s.press(&["right"; 4]);
    s.press(&["enter"]);
    s.list(vec![
        dubbed(counted(21, "Ginga Mail Line", Some(24), Some(83)), None),
        dubbed(airing(counted(22, "Natsukaze Relay", Some(24), Some(90)), 5), Some(3)),
        airing(counted(1, "Lantern Street Casebook", Some(412), Some(88)), 402),
        dubbed(airing(counted(23, "Snowline Orchestra", Some(12), Some(87)), 11), Some(9)),
        counted(24, "Kitsune Radio Hour", Some(12), Some(80)),
        airing(counted(25, "Saltwind Academy", Some(12), Some(78)), 3),
        airing(counted(26, "Iron Tea Garden", Some(13), Some(76)), 8),
        dubbed(airing(counted(27, "Paper Crane Courier", Some(24), Some(75)), 6), Some(2)),
        airing(counted(28, "Moss and Mortar", Some(12), Some(74)), 5),
        airing(counted(29, "Hoshimi Kissa", Some(10), Some(71)), 4),
    ]);
    s.press(&["down"]);
}

/// The Library on a segment past the first, so the strip's obi is not where the rail's is.
fn library(s: &mut Screen) {
    settled_on(s, 5);
    s.list(vec![]);
    s.press(&["right", "right", "right"]);
    assert_eq!(s.app.library_segment, LibrarySegment::Paused);
    let paused = |entry: Entry| Entry { list_status: Some(LibrarySegment::Paused), ..entry };
    s.list(vec![paused(kaze()), paused(tsuki()), paused(catalogue(9).swap_remove(8))]);
    s.press(&["j"]);
}

/// The download queue in every state a row can be in, the failed one highlighted so its reason
/// is spelled out, and two watched episodes still seeding underneath.
fn downloads(s: &mut Screen) {
    settled_on(s, 6);
    let row =
        |n: i64, title: &str, episode: &str, state: DownloadState, done: u64, total: u64| {
            DownloadRow {
                id: n,
                anilist_id: id(300 + n as u32),
                title: title.into(),
                episode: episode.into(),
                state,
                fraction: if total > 0 { done as f64 / total as f64 } else { 0.0 },
                downloaded: done,
                total,
                error: None,
                path: None,
                ahead: false,
                private: false,
            }
        };
    s.apply(Event::Downloads(vec![
        row(1, "Hoshikuzu no Tabibito", "4", DownloadState::Active, 512_300_000, 1_380_000_000),
        row(2, "Hoshikuzu no Tabibito", "5", DownloadState::Queued, 0, 0),
        row(3, "Kaze no Tegami", "9", DownloadState::Paused, 201_400_000, 1_120_000_000),
        DownloadRow {
            error: Some("the swarm went quiet — no peers for 10 minutes".into()),
            ..row(4, "Yoru no Toshokan", "5", DownloadState::Failed, 88_200_000, 1_240_000_000)
        },
        DownloadRow {
            path: Some("/media/anime/Tsuki to Kujira no Uta/07.mkv".into()),
            ..row(
                5,
                "Tsuki to Kujira no Uta",
                "7",
                DownloadState::Done,
                1_310_000_000,
                1_310_000_000,
            )
        },
    ]));
    s.apply(Event::Seeding(vec![
        SeedRow {
            name: "Tsuki to Kujira no Uta - 06".into(),
            uploaded_bytes: 734_000_000,
            ratio: 0.6,
            goal: 1.0,
            left_secs: 5 * HOUR as u64 + 17 * 60 + 9,
        },
        SeedRow {
            name: "Kaze no Tegami - 08".into(),
            uploaded_bytes: 1_402_000_000,
            ratio: 1.3,
            goal: 2.0,
            left_secs: 41 * 60 + 33,
        },
    ]));
    s.press(&["j", "j", "j"]);
}

/// Providers: a working source, a failing one with its error, plugin stores with an update,
/// and the metadata ladder resting on its fallback — which puts the alert chip in the header.
fn providers(s: &mut Screen) {
    settled_on(s, 7);
    let plugin = |id: &str, state: &str, latency: Option<u64>, usable: bool| ProviderRow {
        id: id.into(),
        kind: "plugin".into(),
        state: state.into(),
        latency_ms: latency,
        last_error: None,
        usable,
        held_back: false,
        ..Default::default()
    };
    s.apply(Event::Providers(vec![
        plugin("yamabiko", "ready", Some(182), true),
        ProviderRow {
            last_error: Some("search timed out after 8 s".into()),
            ..plugin("tsubame", "failing", None, false)
        },
        plugin("kawasemi", "ready", Some(1_204), true),
    ]));
    s.apply(Event::MetaStatus(vec![
        MetaSourceRow {
            source: "anilist".into(),
            state: "resting".into(),
            healthy: false,
            active: false,
            detail: Some("rate limited".into()),
            retry_at: Some(NOW + 7 * MINUTE + 13),
        },
        MetaSourceRow {
            source: "tenrai".into(),
            state: "answering".into(),
            healthy: true,
            active: true,
            detail: Some("serving from the mirror".into()),
            retry_at: None,
        },
    ]));
    s.apply(Event::Stores(two_stores()));
    s.press(&["j"]);
}

/// Accounts: a device code waiting to be typed, a tracker signed in with work queued, one
/// signed out, and one whose token was refused, with the pull that failed this evening.
fn accounts(s: &mut Screen) {
    settled_on(s, 8);
    s.apply(Event::Sync(Box::new(SyncState {
        storage: Some("0600 file".into()),
        storage_degraded: true,
        ..SyncState::new("kitsu")
    })));
    s.apply(Event::Sync(Box::new(SyncState {
        connected: true,
        user: Some("hotaru_watches".into()),
        needs_reauth: true,
        storage: Some("OS keychain".into()),
        pull_error: Some(PullError {
            reason: "the token was refused".into(),
            at: NOW - 2 * HOUR - 13 * MINUTE - 4,
        }),
        ..SyncState::new("mal")
    })));
    s.apply(Event::DeviceCode(Some(DeviceCodePrompt {
        tracker: "mal".into(),
        code: "KTQ7-M2WD".into(),
        url: "https://auth.example/device".into(),
        expires_at: Some(NOW + 14 * MINUTE + 32),
    })));
    // Past the private mode switch, onto the second tracker.
    s.press(&["j", "j", "j"]);
}

/// Settings scrolled to a row with a note, sub and dub switched for this session only — which
/// the row marks — under a config file that did not load, which the status line says first.
fn settings(s: &mut Screen) {
    settled_on(s, 9);
    s.app.notice = Some(
        "config.toml line 12: unknown field `playbak` — using the defaults until it is fixed"
            .into(),
    );
    s.act(Action::ToggleTranslation);
    // Dub for the session, and the file as it was.
    let mut session = Config::default();
    session.playback.translation = kaeri_core::media::Translation::Dub;
    s.settings(&session, &Config::default());
    // Down to upscaling, past the titles, trailers, preload, skip recap, the opening question,
    // sharing and the skip button rows too.
    s.press(&["j"; 18]);
}

/// The immersive theme, switched on from Settings: the painted ground under everything.
fn immersive(s: &mut Screen) {
    settled_on(s, 9);
    s.press(&["right"]);
    // Written, and in effect.
    let mut immersive = Config::default();
    immersive.theme.mode = kaeri_core::config::ThemeMode::Immersive;
    s.settings(&immersive, &immersive);
    s.act(Action::JumpSection(1));
    s.list(vec![hoshikuzu(), kaze(), yoru()]);
}

/// Two joined stores: one this machine owns, with an update that adds a host, and one it is a
/// member of.
fn two_stores() -> Vec<StoreRow> {
    let plugin = |id: &str, name: &str, version: &str, hosts: &[&str], status| StorePluginRow {
        id: id.into(),
        name: name.into(),
        version: version.into(),
        hosts: hosts.iter().map(|h| (*h).to_owned()).collect(),
        status,
        books: false,
        media: Vec::new(),
    };
    vec![
        StoreRow {
            id: "aaaa".into(),
            name: "Hearth plugins".into(),
            url: "https://plugins.example".into(),
            host: "plugins.example".into(),
            checked_at: None,
            owners: Vec::new(),
            open: false,
            anonymous: false,
            fingerprint: "489f 49ea 0372 41ac".into(),
            member: "Mirei".into(),
            owner: true,
            state: StoreState::Ready,
            plugins: vec![
                plugin(
                    "yamabiko",
                    "Yamabiko",
                    "1.4.0",
                    &["api.yamabiko.example"],
                    StorePluginStatus::Installed,
                ),
                plugin(
                    "kawasemi",
                    "Kawasemi",
                    "2.1.0",
                    &["kawasemi.example", "img.kawasemi.example"],
                    StorePluginStatus::Update {
                        from: "2.0.3".into(),
                        new_hosts: vec!["img.kawasemi.example".into()],
                    },
                ),
                plugin(
                    "hotaru",
                    "Hotaru",
                    "0.3.0",
                    &["subs.example"],
                    StorePluginStatus::Available,
                ),
            ],
        },
        StoreRow {
            id: "bbbb".into(),
            name: "Rin's sources".into(),
            url: "https://rin.example".into(),
            host: "rin.example".into(),
            checked_at: None,
            owners: Vec::new(),
            open: false,
            anonymous: false,
            fingerprint: "0c41 77de 1a2b 9f3c".into(),
            member: "Mirei".into(),
            owner: false,
            state: StoreState::Ready,
            plugins: vec![plugin(
                "tsubame",
                "Tsubame",
                "1.0.0",
                &["tsubame.example"],
                StorePluginStatus::Available,
            )],
        },
    ]
}

// ── Title and episodes ─────────────────────────────────────────────────────────────────────────

/// Kaze no Tegami's full record, as the detail fetch answers: relations, recommendations and a
/// trailer ride it, and the synopsis is long enough to be worth expanding.
fn kaze_detail() -> Entry {
    let related = |n: u32, title: &str, relation: &str, format: &str| RelatedTitle {
        id: id(n),
        title: title.into(),
        relation: relation.into(),
        format: Some(format.into()),
    };
    Entry {
        synopsis: "A postwoman in a hill town reads the wind for letters nobody sent. When one \
                   arrives addressed to her in her own hand, dated ten years from now, she starts \
                   delivering the future one envelope at a time — and learns that every letter \
                   she carries changes who will be there to write the next. Adapted from the \
                   serial in Kumo Monthly, with the town's old station rebuilt shot for shot."
            .into(),
        banner_url: Some("https://img.example/banner/kaze.jpg".into()),
        available_on: vec!["Hikari Library".into()],
        season: Some(Season::Summer),
        airing: Some(AiringFact::Airing {
            since: Some(FuzzyDate { year: 2026, month: Some(7), day: Some(3) }),
        }),
        trailer_url: Some("https://video.example/kaze-pv".into()),
        related: vec![
            related(110, "Kaze no Tegami: Hajimari no Fuukei", "prequel", "OVA"),
            related(111, "Kaze no Tegami Season 2", "sequel", "TV"),
        ],
        recommended: vec![
            related(103, "Yoru no Toshokan", "", "TV"),
            related(104, "Tsuki to Kujira no Uta", "", "TV"),
            related(212, "Kumo no Ue no Gakkou", "", "TV"),
        ],
        ..kaze()
    }
}

/// From Continue into a title page with its full record: banner plate, the synopsis expanded,
/// where it streams, and progress with the next episode.
fn title(s: &mut Screen) {
    settled_on(s, 1);
    s.list(vec![hoshikuzu(), kaze(), yoru()]);
    s.press(&["j", "enter"]);
    s.apply(Event::Detail(Box::new(kaze_detail())));
    s.apply(Event::ProviderPreference(None));
    s.act(Action::ToggleSynopsis);
}

/// A title nothing has been watched of: where the progress meter would be, the broadcast line.
fn title_not_started(s: &mut Screen) {
    settled_on(s, 3);
    let umibe = Entry {
        secondary: Some("The Seaside Café".into()),
        last_aired: Some(Aired { episode: 2, ago: 6 * DAY + 2 * HOUR + 11 * MINUTE + 5 }),
        next_episode: Some(3),
        next_airing_in: Some(17 * HOUR + 48 * MINUTE + 31),
        ..catalogue(7).swap_remove(6)
    };
    s.list(vec![umibe]);
    s.press(&["enter"]);
}

/// Kumo no Ue no Toshokan, airing, episodes 1 to 5 watched: its record says episode 6 aired 25
/// minutes ago.
fn kumo() -> Entry {
    Entry {
        secondary: Some("The Library Above the Clouds".into()),
        format: Some("TV".into()),
        episodes: Some(12),
        year: Some(2026),
        score: Some(81),
        studio: Some("Paper Lantern Works".into()),
        synopsis: "A librarian on a floating island lends books to the weather. When a storm \
                   returns one overdue and soaked through, she sets out to find who wrote in its \
                   margins."
            .into(),
        genres: vec!["Fantasy".into(), "Slice of Life".into()],
        banner_url: Some("https://img.example/banner/kumo.jpg".into()),
        season: Some(Season::Fall),
        airing: Some(AiringFact::Airing {
            since: Some(FuzzyDate { year: 2026, month: Some(10), day: Some(3) }),
        }),
        progress: Some(TitleProgress { done: 5, next: 6 }),
        last_aired: Some(Aired { episode: 6, ago: 25 * MINUTE }),
        next_episode: Some(7),
        next_airing_in: Some(7 * DAY - 25 * MINUTE),
        ..Entry::new(id(900_002), "Kumo no Ue no Toshokan")
    }
}

/// Kumo no Ue no Toshokan's table: episodes 1 to 5 watched a week apart, 6 aired `ago` before
/// now, listed by a source when `listed`, and 7 a week after it.
fn kumo_table(ago: i64, listed: bool) -> Vec<EpisodeRow> {
    (1..=7)
        .map(|n| {
            let aired = NOW - ago - (6 - n as i64) * 7 * DAY;
            let row = EpisodeRow { airs_at: Some(aired), ..episode(n, &format!("Volume {n}")) };
            match n {
                1..=5 => watched(row),
                6 => EpisodeRow { unsourced: !listed, ..row },
                _ => EpisodeRow { unsourced: aired <= NOW, ..row },
            }
        })
        .collect()
}

/// Kumo no Ue no Toshokan's page from Continue, `ago` after episode 6 aired, its table in.
fn on_kumo(s: &mut Screen, ago: i64) {
    settled_on(s, 1);
    s.list(vec![kumo(), hoshikuzu()]);
    s.press(&["enter"]);
    let aired = Aired { episode: 6, ago };
    s.apply(Event::Detail(Box::new(Entry { last_aired: Some(aired), ..kumo() })));
    s.apply(Event::ProviderPreference(None));
    s.episodes(kumo_table(ago, false));
}

/// What a check of episode 6 came to.
fn kumo_checked(s: &mut Screen, outcome: CheckOutcome) {
    s.apply(Event::EpisodeChecked(EpisodeCheck {
        id: id(900_002),
        episode: 6,
        outcome,
        asked: true,
    }));
}

/// Episode 6 aired 25 minutes ago and no source lists it: the status under the meter, with `r`
/// to check again and Space for episode 5.
fn title_missing(s: &mut Screen) {
    on_kumo(s, 25 * MINUTE);
}

/// Check again, past the 600 ms wait: the status line says it is checking.
fn title_missing_checking(s: &mut Screen) {
    on_kumo(s, 25 * MINUTE);
    s.press(&["r"]);
    s.wait(Duration::from_millis(700));
}

/// The check came back without it.
fn title_missing_still(s: &mut Screen) {
    on_kumo(s, 40 * MINUTE);
    s.press(&["r"]);
    s.wait(Duration::from_millis(1_400));
    kumo_checked(s, CheckOutcome::Missing);
}

/// No source answered the check.
fn title_missing_no_answer(s: &mut Screen) {
    on_kumo(s, 40 * MINUTE);
    s.press(&["r"]);
    kumo_checked(s, CheckOutcome::NoAnswer);
}

/// The check found it: the table relisted with episode 6, the status gone and Space plays it.
fn title_missing_found(s: &mut Screen) {
    on_kumo(s, 40 * MINUTE);
    s.press(&["r"]);
    s.wait(Duration::from_millis(1_400));
    s.episodes(kumo_table(40 * MINUTE, true));
    kumo_checked(s, CheckOutcome::Found);
}

/// Past the six hours Kaeri looks by itself: the date, "still", and Check again stays.
fn title_missing_after(s: &mut Screen) {
    on_kumo(s, 2 * DAY + 3 * HOUR);
}

/// Thirteen days on: other words, a hollow dot, and no Check again.
fn title_missing_long_ago(s: &mut Screen) {
    on_kumo(s, 13 * DAY);
}

/// Checked while offline: the answer comes at once, and says Kaeri looks once back online.
fn title_missing_offline(s: &mut Screen) {
    on_kumo(s, 25 * MINUTE);
    s.press(&["r"]);
    kumo_checked(s, CheckOutcome::Offline);
}

/// The just-aired status on the light palette.
fn title_missing_light(s: &mut Screen) {
    s.app.palette = Palette::light();
    on_kumo(s, 25 * MINUTE);
}

/// One episode row of a 24-minute show.
fn episode(number: u32, title: &str) -> EpisodeRow {
    EpisodeRow {
        number: number.to_string(),
        title: Some(title.into()),
        thumbnail: None,
        description: None,
        duration_secs: Some(1_435),
        watched: 0.0,
        completed: false,
        kind: None,
        skippable: false,
        airs_at: None,
        delayed_from: None,
        metadata_only: false,
        source: None,
        unsourced: false,
        past_progress: false,
        spoiler_ahead: false,
        synopsis_pending: false,
        followed: Vec::new(),
    }
}

fn watched(row: EpisodeRow) -> EpisodeRow {
    EpisodeRow { watched: 1.0, completed: true, ..row }
}

fn kind(row: EpisodeRow, kind: EpisodeKind) -> EpisodeRow {
    EpisodeRow { kind: Some(kind), skippable: kind == EpisodeKind::Filler, ..row }
}

/// Hoshikuzu no Tabibito's twelve episodes: three watched, the fourth part-way, a mixed and a
/// filler episode later on, one runtime not yet known, and stills and synopses from the source.
fn hoshikuzu_episodes() -> Vec<EpisodeRow> {
    let still = |row: EpisodeRow, about: &str| EpisodeRow {
        thumbnail: Some(format!("https://img.example/still/hoshikuzu-{}.jpg", row.number)),
        description: Some(about.into()),
        ..row
    };
    vec![
        watched(still(episode(1, "The Last Mail Coach"), "The comet's last coach leaves.")),
        watched(still(episode(2, "A Town Under Glass"), "A letter for a town of glass.")),
        watched(still(episode(3, "Lamplight, Lamplight"), "The lamps go out one by one.")),
        EpisodeRow {
            watched: 0.57,
            ..still(
                episode(4, "The Cartographer's Daughter"),
                "A girl who draws maps of places that are not there yet asks for passage, \
                 and the coach takes a road nobody has charted.",
            )
        },
        still(episode(5, "Rain on the Rails"), "Rain on a world that has never had rain."),
        kind(episode(6, "Two Letters, One Name"), EpisodeKind::Mixed),
        kind(episode(7, "The Festival of Small Stars"), EpisodeKind::Filler),
        episode(8, "Where the Road Ends"),
        episode(9, "Postmarked Yesterday"),
        episode(10, "The Comet's Wake"),
        episode(11, "Every Lamp at Once"),
        EpisodeRow { duration_secs: None, ..episode(12, "The Stardust Traveller") },
    ]
}

/// The episode table, opened from the title page: the cursor lands on the first unwatched
/// episode, and the still panel beside the table carries its synopsis where there is room.
fn episodes(s: &mut Screen) {
    settled_on(s, 1);
    s.list(vec![kaze(), hoshikuzu()]);
    s.press(&["j", "e"]);
    s.episodes(hoshikuzu_episodes());
}

/// A long-running show deep into its run, filler hidden — which the header row says — and the
/// cursor far enough down that the table has scrolled at both sizes.
fn episodes_long_filtered(s: &mut Screen) {
    settled_on(s, 1);
    let tanuki = Entry {
        episodes: Some(48),
        progress: Some(TitleProgress { done: 6, next: 7 }),
        ..catalogue(20).swap_remove(19)
    };
    s.list(vec![tanuki]);
    s.press(&["e"]);
    let rows = (1..=48)
        .map(|n| {
            let row = episode(n, &format!("Station No. {n}"));
            match n {
                1..=6 => watched(row),
                7 => EpisodeRow { watched: 0.21, ..row },
                20..=24 => kind(row, EpisodeKind::Filler),
                25 => kind(row, EpisodeKind::Mixed),
                _ => kind(row, EpisodeKind::Canon),
            }
        })
        .collect();
    s.episodes(rows);
    s.press(&["f", "f"]);
    s.press(&["j"; 25]);
}

/// Lantern Street Casebook's 412 episodes, the first 305 watched.
fn casebook_episodes() -> Vec<EpisodeRow> {
    const TITLES: [&str; 27] = [
        "The Weathervane Points North",
        "A Receipt in the Hymn Book",
        "Two Clocks, One Hour",
        "The Ferryman's Day Off",
        "Every Lamp on Lantern Street",
        "The Quiet Bell",
        "Ink on the Station Clock",
        "A Parcel for No One",
        "The Night Porter's Key",
        "Salt in the Sugar Bowl",
        "The Cartographer Returns",
        "Footprints in Flour",
        "A Room Above the Tram",
        "The Glovemaker's Guest",
        "Lanterns Out at Nine",
        "A Coat Left on the Tram",
        "The Pawnbroker's Ledger",
        "Steam on the Window",
        "The Lighthouse Clerk",
        "A Map Folded Twice",
        "The Fifth Witness",
        "Rain at the Ticket Office",
        "The Silent Auction",
        "An Hour Taken Back",
        "The Harbourmaster's Cat",
        "A Lamp Lit Twice",
        "The Last Tram Home",
    ];
    (1..=412)
        .map(|n: u32| {
            let title = match n {
                296..=308 => TITLES[(n - 296) as usize],
                379..=392 => TITLES[(n - 379 + 13) as usize],
                _ => TITLES[(n % 27) as usize],
            };
            let row = episode(n, title);
            if n <= 305 { watched(row) } else { row }
        })
        .collect()
}

/// The episode table of a 412-episode show, opened on its next episode.
fn on_casebook_episodes(s: &mut Screen) {
    settled_on(s, 1);
    s.list(vec![counted(1, "Lantern Street Casebook", Some(412), Some(88))]);
    s.press(&["e"]);
    s.episodes(casebook_episodes());
}

/// Digits typed on the episode table: the number in the status line with the key that takes it,
/// and a heading line where the fourth hundred begins.
fn episodes_go_typing(s: &mut Screen) {
    on_casebook_episodes(s);
    s.press(&["3", "8", "2"]);
}

/// `382G`: the cursor on episode 382, in the table's top third.
fn episodes_go_to(s: &mut Screen) {
    on_casebook_episodes(s);
    s.press(&["3", "8", "2", "G"]);
}

/// `537G` on a show of 412: why, in the status line in the alert colour, and the cursor stays.
fn episodes_go_none(s: &mut Screen) {
    on_casebook_episodes(s);
    s.press(&["5", "3", "7", "G"]);
}

// ── Playback and the status rule ───────────────────────────────────────────────────────────────

/// Enter on episode 4 of Hoshikuzu no Tabibito: the eyecatch starts its sweep over a Now Playing
/// that has nothing to report yet, and the loop starts the job that finds the stream.
fn play_hoshikuzu(s: &mut Screen) {
    settled_on(s, 1);
    s.list(vec![kaze(), hoshikuzu()]);
    s.press(&["j", "e"]);
    s.episodes(hoshikuzu_episodes());
    s.press(&["enter"]);
    let play = Command::play(id(101), "4");
    s.start(&play);
}

/// Now Playing once mpv reports: resumed where it was left, the stream's provider named, and the
/// wipe gone.
fn now_playing(s: &mut Screen) {
    play_hoshikuzu(s);
    s.frames(3);
    s.apply(Event::ActiveProvider("yamabiko".into()));
    s.apply(Event::Resumed { position: 812.0 });
    s.apply(Event::Playback { position: 815.4, duration: Some(1_435.0), paused: false });
    s.apply(Event::JobDone(job_for_play(s)));
    s.frames(2 * SWEEP_FRAMES);
    assert!(s.app.eyecatch.is_none(), "the wipe has finished");
}

/// Paused in the opening at a quicker speed, with the skip offered — the one prompt Now Playing
/// carries, and the meter dimmed.
fn now_playing_paused_skip(s: &mut Screen) {
    play_hoshikuzu(s);
    s.apply(Event::Playback { position: 61.8, duration: Some(1_435.0), paused: false });
    s.apply(Event::JobDone(job_for_play(s)));
    s.frames(2 * SWEEP_FRAMES);
    s.apply(Event::SkipAvailable { kind: SkipKind::Opening, to: 151.3 });
    s.apply(Event::PlaybackSpeed(1.25));
    s.press(&[" "]);
    s.apply(Event::Playback { position: 63.1, duration: Some(1_435.0), paused: true });
}

/// The play job's id: the only job running when a scenario asks.
fn job_for_play(s: &Screen) -> JobId {
    let [job] = s.app.jobs.as_slice() else { panic!("one job running: {:?}", s.app.jobs) };
    job.id
}

/// Four frames into the sweep: a band too narrow yet to carry its label.
fn eyecatch_starting(s: &mut Screen) {
    play_hoshikuzu(s);
    s.frames(4);
}

/// Six frames into the sweep: the band two thirds across, carrying its label, Now Playing still
/// showing through on its right.
fn eyecatch_covering(s: &mut Screen) {
    play_hoshikuzu(s);
    s.frames(6);
}

/// The sweep complete and the band holding, labelled, before the wait is long enough to admit.
fn eyecatch_held(s: &mut Screen) {
    play_hoshikuzu(s);
    s.frames(SWEEP_FRAMES);
}

/// A resolve that is taking a while: the band holds and admits how long, and the activity
/// caption under it names the work.
fn eyecatch_still_resolving(s: &mut Screen) {
    play_hoshikuzu(s);
    s.frames(SWEEP_FRAMES + QUIET_HOLD_FRAMES + 70);
}

/// The status rule busy at both ends: three jobs running, the newest held up and counting its
/// wait down, the others their running time; and an alert over an earlier message.
fn activity_and_toasts(s: &mut Screen) {
    let check = settled_on(s, 7).expect("Providers checks its sources");
    s.start(&check);
    s.wait(Duration::from_millis(58_300));
    let load = s.act(Action::JumpSection(3)).expect("Seasonal loads");
    s.start(&load);
    s.wait(Duration::from_millis(7_400));
    let sync = s.act(Action::ForceResync).expect("a sync");
    let job = s.start(&sync);
    s.apply(Event::JobNote {
        job,
        note: kaeri_model::Msg::verbatim("AniList asked for a pause"),
        wait: Some(Duration::from_millis(42_600)),
    });
    s.wait(Duration::from_millis(900));
    s.apply(Event::Toast(kaeri_tui::app::info("saved upscaling")));
    s.apply(Event::Toast(kaeri_tui::app::alert("tsubame: search timed out after 8 s")));
}

// ── Overlays ───────────────────────────────────────────────────────────────────────────────────

/// The key reference over Continue: at 80×24 it pages, and says so.
fn help(s: &mut Screen) {
    home_watching(s);
    s.press(&["?"]);
}

/// The key reference's last page.
fn help_last_page(s: &mut Screen) {
    help(s);
    s.press(&["G"]);
}

/// The palette with a query typed and the highlight moved off the top match.
fn command_palette(s: &mut Screen) {
    home_watching(s);
    s.press(&[":"]);
    s.type_text("go to");
    s.press(&["down", "down"]);
}

/// Three trackers in three conditions, as the binary reports them at startup and after a pull.
fn three_trackers(s: &mut Screen) {
    s.apply(Event::Sync(Box::new(SyncState {
        tracker: "anilist".into(),
        connected: true,
        user: Some("tsubame_reads".into()),
        storage: Some("OS keychain".into()),
        outbox: 3,
        deferred: 1,
        last: Some("pulled 214 titles".into()),
        ..SyncState::new("anilist")
    })));
    s.apply(Event::Sync(Box::new(SyncState {
        storage: Some("0600 file".into()),
        storage_degraded: true,
        ..SyncState::new("kitsu")
    })));
    s.apply(Event::Sync(Box::new(SyncState {
        connected: true,
        user: Some("hotaru_watches".into()),
        needs_reauth: true,
        pull_error: Some(PullError {
            reason: "the token was refused".into(),
            at: NOW - 3 * DAY - 4 * HOUR - 9 * MINUTE,
        }),
        ..SyncState::new("mal")
    })));
}

/// The Accounts overlay. No key opens it any more — Accounts became a section — so it is
/// opened the one way left, on the navigation itself, over Continue.
fn accounts_overlay(s: &mut Screen) {
    home_watching(s);
    three_trackers(s);
    s.app.nav.open_overlay(Overlay::Accounts);
    s.press(&["j"]);
}

/// Disagreements a library pull refused to guess at, announced and then opened.
fn conflicts(s: &mut Screen) {
    home_watching(s);
    let conflict = |n: u32, title: &str, field: &str, local: &str, remote: &str| ConflictRow {
        anilist_id: id(n),
        title: title.into(),
        field: field.into(),
        local: local.into(),
        remote: remote.into(),
    };
    s.apply(Event::Conflicts(vec![
        conflict(101, "Hoshikuzu no Tabibito", "progress", "3", "5"),
        conflict(102, "Kaze no Tegami", "status", "watching", "paused"),
        conflict(104, "Tsuki to Kujira no Uta", "score", "9", "8"),
    ]));
    s.act(Action::ShowConflicts);
    s.press(&["j"]);
}

/// A title page, opened from Continue, with its full record.
fn on_kaze(s: &mut Screen) {
    settled_on(s, 1);
    s.list(vec![hoshikuzu(), kaze(), yoru()]);
    s.press(&["j", "enter"]);
    s.apply(Event::Detail(Box::new(kaze_detail())));
}

/// The list-status picker on a title with progress, so "completed" says what it will do.
fn list_status(s: &mut Screen) {
    on_kaze(s);
    s.press(&["a", "j", "j"]);
}

/// The rating picker from a Continue row, two steps down.
fn rate(s: &mut Screen) {
    home_watching(s);
    s.press(&["*", "j", "j"]);
}

/// Every search filter set, the cursor on the last.
fn search_filters(s: &mut Screen) {
    settled_on(s, 4);
    s.act(Action::FilterSearch);
    s.press(&["right", "right", "right", "down", "right", "right", "down"]);
    s.press(&["right", "right", "right", "right", "down", "right", "down", "right"]);
    s.press(&["down", "right", "right"]);
}

/// The log, with repeats folded into counts and alerts marked, the highlight one line down.
fn logs(s: &mut Screen) {
    home_watching(s);
    for toast in [
        kaeri_tui::app::info("saved upscaling"),
        kaeri_tui::app::alert("cover unavailable"),
        kaeri_tui::app::alert("cover unavailable"),
        kaeri_tui::app::alert("cover unavailable"),
        kaeri_tui::app::alert("tsubame: search timed out after 8 s"),
        kaeri_tui::app::info("now using dub for this session"),
        kaeri_tui::app::info("resumed at 13:32"),
    ] {
        s.apply(Event::Toast(toast));
    }
    s.act(Action::ShowLogs);
    s.press(&["j"]);
}

/// The match ladder could not choose: three candidates, two ruled out and saying why.
fn disambiguate(s: &mut Screen) {
    on_kaze(s);
    let candidate = |title: &str, similarity: f64, rejected: Option<Msg>| MatchCandidate {
        title: title.into(),
        key: ProviderKey::new(title.to_lowercase().replace(' ', "-")),
        similarity,
        rejected,
        year: None,
        episodes: None,
        format: None,
    };
    s.apply(Event::MatchChoices {
        id: id(102),
        provider_id: "yamabiko".into(),
        candidates: vec![
            candidate("Kaze no Tegami", 0.62, None),
            candidate("Kaze no Tegami (2019)", 0.61, Some(Msg::MatchRuledOutYear)),
            candidate("Kaze no Tegami Recap", 0.44, Some(Msg::MatchRuledOutFormat)),
        ],
        answers: MatchQuestion::Ladder,
        source: "Yamabiko".into(),
    });
}

/// The releases for an episode, from its table: three from a source that names torrents, each
/// with its own line, and a direct stream with none.
fn sources(s: &mut Screen) {
    episodes(s);
    s.press(&["s"]);
    let release = |title: &str, provider: &str, label: Option<&str>, size: Option<&str>| {
        SourceCandidate {
            id: title.to_lowercase(),
            provider_id: provider.into(),
            provider_name: String::new(),
            title: title.into(),
            quality: Some(1080),
            label: label.map(Into::into),
            size: size.map(Into::into),
            dual_audio: false,
            dubbed: false,
            auto_pick: false,
        }
    };
    let candidates = vec![
        SourceCandidate {
            auto_pick: true,
            ..release(
                "Hoshikuzu no Tabibito 04 (1080p)",
                "index",
                Some("212 peers"),
                Some("1.4 GiB"),
            )
        },
        SourceCandidate {
            dual_audio: true,
            ..release(
                "Hoshikuzu no Tabibito 04 (dual audio)",
                "index",
                Some("14 peers"),
                Some("2.1 GiB"),
            )
        },
        release("Hoshikuzu no Tabibito 04 (720p)", "index", Some("3 peers"), Some("0.9 GiB")),
        SourceCandidate {
            dubbed: true,
            ..release("Hoshikuzu no Tabibito — episode 4 (dub)", "yamabiko", None, None)
        },
    ];
    let update = s.app.sources_here(candidates);
    s.apply(update);
    s.press(&["j"]);
}

/// The source picker on a title pinned to a plugin, which the row in use says.
fn source_provider(s: &mut Screen) {
    on_kaze(s);
    s.apply(Event::ProviderPreference(Some("tsubame".into())));
    s.act(Action::PickProvider);
}

/// Source for this title on Kumo no Ue no Toshokan's page while episode 6 is missing: what each
/// source has, in a column of its own.
fn source_provider_missing(s: &mut Screen) {
    on_kumo(s, 25 * MINUTE);
    s.act(Action::PickProvider);
    let option = |id: &str, covered: u32, last: u32, lacking: Vec<u32>| SourceOption {
        provider_id: id.into(),
        name: id.into(),
        covered,
        of: 6,
        pinned: false,
        note: None,
        releases: Vec::new(),
        pinned_release: None,
        first: Some(1),
        last: Some(last),
        lacking,
        lacking_since: Some(NOW - 25 * MINUTE),
    };
    s.apply(Event::SourceOptions {
        id: id(900_002),
        options: vec![option("yamabiko", 4, 4, vec![5, 6]), option("tsubame", 5, 5, vec![6])],
    });
}

/// The watch order around a title: its prequel and sequel.
fn watch_order(s: &mut Screen) {
    on_kaze(s);
    s.act(Action::WatchOrder);
}

/// The watch order on the ninth season of a twelve-season franchise: the other eleven, numbered as
/// every one of their pages numbers them, then the OVA, opened on the season after this one.
fn watch_order_long(s: &mut Screen) {
    settled_on(s, 1);
    s.list(vec![hoshikuzu(), kaze(), yoru()]);
    s.press(&["j", "enter"]);
    let season = |n: u32| kaeri_model::catalog::LinkedTitle {
        id: if n == 9 { id(102) } else { id(120 + n) },
        title: if n == 1 {
            "Kaze no Tegami".into()
        } else {
            format!("Kaze no Tegami Season {n}")
        },
        title_romaji: None,
        title_english: None,
        title_native: None,
        relation: None,
        format: Some("TV".into()),
        cover_url: None,
        cover_color: None,
        season: None,
        year: Some(2017 + n as u16),
        list_status: None,
    };
    let mut page = kaze_detail();
    // Its own prequel and sequel are the eighth and the tenth, which the picker has; the OVA is not.
    page.related.retain(|related| related.format.as_deref() != Some("TV"));
    page.related.push(RelatedTitle {
        id: id(128),
        title: "Kaze no Tegami Season 8".into(),
        relation: "prequel".into(),
        format: Some("TV".into()),
    });
    page.related.push(RelatedTitle {
        id: id(130),
        title: "Kaze no Tegami Season 10".into(),
        relation: "sequel".into(),
        format: Some("TV".into()),
    });
    page.detail = Some(kaeri_model::catalog::TitleDetail {
        seasons: Some((1..=12).map(season).collect()),
        ..Default::default()
    });
    s.apply(Event::Detail(Box::new(page)));
    s.act(Action::WatchOrder);
}

/// What people who liked a title rated highest.
fn recommendations(s: &mut Screen) {
    on_kaze(s);
    s.act(Action::Recommendations);
    s.press(&["j"]);
}

/// A range of episodes typed into the download prompt.
fn download_range(s: &mut Screen) {
    episodes(s);
    s.press(&["D"]);
    s.type_text("5-9");
}

/// A text setting's editor, its old value erased and a new one half typed.
fn edit_setting(s: &mut Screen) {
    settled_on(s, 9);
    // Down past theme, motion, titles, trailers, translation and quality to the subtitles.
    s.press(&["j", "j", "j", "j", "j", "j", "enter"]);
    s.press(&["backspace", "backspace", "backspace"]);
    s.type_text("spa,en");
}

/// "This matched the wrong thing": the manual search prompt with a query typed.
fn manual_query(s: &mut Screen) {
    on_kaze(s);
    s.act(Action::FixMapping);
    s.type_text("kaze no tegami 2026");
}

/// Kitsu's sign-in, step one, from its Accounts row.
fn kitsu_username(s: &mut Screen) {
    settled_on(s, 8);
    three_trackers(s);
    // Past the private mode switch and AniList, onto Kitsu.
    s.press(&["j", "j", "enter"]);
    s.type_text("hotaru@mail.example");
}

/// Step two: the password, drawn as one dot a character.
fn kitsu_password(s: &mut Screen) {
    kitsu_username(s);
    s.press(&["enter"]);
    s.type_text("lanterns");
}

// ── Plugin stores ──────────────────────────────────────────────────────────────────────────────

/// The store list, reached from Providers: the two joined stores and two in trouble — one
/// unreachable, showing its last list, and one that no longer accepts this device.
fn on_stores(s: &mut Screen, stores: Vec<StoreRow>) {
    settled_on(s, 7);
    s.apply(Event::Stores(stores));
    s.press(&["enter"]);
}

fn four_stores() -> Vec<StoreRow> {
    let mut stores = two_stores();
    stores.push(StoreRow {
        id: "cccc".into(),
        name: "Kumo club".into(),
        url: "https://kumo.example".into(),
        host: "kumo.example".into(),
        checked_at: None,
        owners: Vec::new(),
        open: false,
        anonymous: false,
        fingerprint: "77c2 0e19 b4d5 a610".into(),
        member: "Mirei".into(),
        owner: false,
        state: StoreState::Offline("no answer after 10 s".into()),
        plugins: Vec::new(),
    });
    stores.push(StoreRow {
        id: "dddd".into(),
        name: "Old lab".into(),
        url: "https://lab.example".into(),
        host: "lab.example".into(),
        checked_at: None,
        owners: Vec::new(),
        open: false,
        anonymous: false,
        fingerprint: "9a03 51fe 66b0 c2d4".into(),
        member: "Mirei".into(),
        owner: false,
        state: StoreState::Revoked,
        plugins: Vec::new(),
    });
    stores
}

/// The stores this machine has joined, the offline one highlighted so its reason shows.
fn plugin_stores(s: &mut Screen) {
    on_stores(s, four_stores());
    s.press(&["j", "j"]);
}

/// Into the store this machine owns, on the plugin whose update adds a host — which the footer
/// warns about in the alert role.
fn on_owned_store(s: &mut Screen) {
    on_stores(s, two_stores());
    s.press(&["enter"]);
}

fn plugin_store(s: &mut Screen) {
    on_owned_store(s);
    s.press(&["j"]);
}

/// Who has joined the owned store and which invites are still open, the cursor on a member.
fn store_members(s: &mut Screen) {
    on_owned_store(s);
    s.press(&["j"; 5]);
    s.press(&["enter"]);
    let member = |id: &str, name: &str, owner: bool, devices: u32, last_seen, you| {
        StoreMemberRow { id: id.into(), name: name.into(), owner, devices, last_seen, you }
    };
    s.apply(Event::StoreMembers {
        store: "aaaa".into(),
        members: vec![
            member("1", "Mirei", true, 2, Some(NOW - 12 * MINUTE - 7), true),
            member("2", "Rin", false, 1, Some(NOW - 9 * DAY - 3 * HOUR - 41), false),
            member("3", "Sora", false, 3, None, false),
        ],
        invites: vec![
            StoreInviteRow {
                id: "4".into(),
                name: "Kai".into(),
                device: false,
                expires_at: NOW + DAY + 5 * HOUR + 13,
                ..Default::default()
            },
            StoreInviteRow {
                id: "5".into(),
                name: "Mirei".into(),
                device: true,
                expires_at: NOW + 3 * HOUR + 19 * MINUTE,
                ..Default::default()
            },
        ],
        ended: Vec::new(),
        invite_choices: true,
        contact: None,
    });
    s.press(&["j"]);
}

const INVITE: &str =
    "https://plugins.example/join/k3Vb9TqLwX2mPz8RfYc4Hn#Qe7Ga1Ud5Js0Lo6Wi2Ty9Rb3Np8";

/// The join prompt from the store list's last row, with an invite link pasted in — longer than
/// the band, so its end is what shows.
fn join_store(s: &mut Screen) {
    on_stores(s, two_stores());
    s.press(&["G", "enter"]);
    s.paste(INVITE);
}

/// What the pasted link leads to, waiting for a yes.
fn store_confirm(s: &mut Screen) {
    join_store(s);
    s.press(&["enter"]);
    s.apply(Event::StorePreview(InvitePreview::Store(InvitedStore {
        link: Secret(INVITE.into()),
        name: "Rin's sources".into(),
        url: "https://rin.example".into(),
        host: "rin.example".into(),
        fingerprint: "0c41 77de 1a2b 9f3c".into(),
        already_joined: true,
        owners: Vec::new(),
        plugins: Vec::new(),
        open: false,
        anonymous: false,
        device_label: "Computer".into(),
        names_joiner: false,
    })));
}

/// The same confirmation, with the name the store will call this device typed over.
fn store_confirm_named(s: &mut Screen) {
    store_confirm(s);
    s.press(&["backspace"; 8]);
    s.type_text("Studio");
}

/// The plugin overlay for an update that adds a host: the facts first, then the choices.
fn plugin_action(s: &mut Screen) {
    plugin_store(s);
    s.press(&["enter", "j"]);
}

/// Who an invite is for, half typed.
fn invite_name(s: &mut Screen) {
    on_owned_store(s);
    s.press(&["j"; 4]);
    s.press(&["enter"]);
    s.type_text("Kai Nakam");
}

/// A fresh invite link, cut into rows the width of the band, copied, and expiring in a week.
fn invite_link(s: &mut Screen) {
    on_owned_store(s);
    s.apply(Event::InviteLink(InviteLinkView {
        store: "aaaa".into(),
        link: Secret(INVITE.into()),
        for_whom: Some("Kai".into()),
        expires_at: NOW + 6 * DAY + 23 * HOUR + 58 * MINUTE,
        max: 1,
        until: None,
    }));
    s.app.invite_copied = true;
}

/// The local plugins an owner could publish: one new, one already up, one replacing an older
/// version.
fn publish_pick(s: &mut Screen) {
    on_owned_store(s);
    s.press(&["j"; 7]);
    s.press(&["enter"]);
    let local = |id: &str, name: &str, version: &str, published: Option<&str>| LocalPluginRow {
        id: id.into(),
        name: name.into(),
        version: version.into(),
        hosts: vec![format!("{id}.example")],
        published: published.map(Into::into),
        books: false,
        media: Vec::new(),
    };
    s.apply(Event::LocalPlugins {
        store: "aaaa".into(),
        plugins: vec![
            local("shirasagi", "Shirasagi", "0.1.0", None),
            local("yamabiko", "Yamabiko", "1.4.0", Some("1.4.0")),
            local("kawasemi", "Kawasemi", "2.2.0", Some("2.1.0")),
        ],
    });
    s.press(&["j", "j"]);
}

const OPEN_LINK: &str =
    "https://plugins.example/join/Wd3Kp8Lq2Zx7Nv5Rt1Yb0g?open#Qe7Ga1Ud5Js0Lo6Wi2Ty9Rb3Np8";

/// The owned store, open to anyone with its link: its page says so on the line under its name.
fn on_open_store(s: &mut Screen) {
    let mut stores = two_stores();
    stores[0].open = true;
    on_stores(s, stores);
    s.press(&["enter"]);
}

/// Asked before the owned store lets anyone with its link join, from the row that says who can.
fn open_store_confirm(s: &mut Screen) {
    on_owned_store(s);
    s.press(&["j"; 6]);
    s.press(&["enter"]);
}

/// The open store's members: the people, then its link and the devices that joined with it,
/// counted and never named, the cursor on one of them.
fn open_store_members(s: &mut Screen) {
    on_open_store(s);
    s.press(&["j"; 5]);
    s.press(&["enter"]);
    let member = |id: &str, name: &str, owner: bool, devices: u32, last_seen, you| {
        StoreMemberRow { id: id.into(), name: name.into(), owner, devices, last_seen, you }
    };
    s.apply(Event::StoreMembers {
        store: "aaaa".into(),
        members: vec![
            member("1", "Mirei", true, 2, Some(NOW - 12 * MINUTE - 7), true),
            member("2", "Rin", false, 1, Some(NOW - 9 * DAY - 3 * HOUR - 41), false),
        ],
        invites: Vec::new(),
        ended: Vec::new(),
        invite_choices: true,
        contact: None,
    });
    let device = |id: &str, joined_at, last_seen| AnonymousDeviceRow {
        id: id.into(),
        joined_at,
        last_seen,
    };
    s.apply(Event::OpenJoin {
        store: "aaaa".into(),
        view: OpenJoinView {
            open: true,
            link: Some(Secret(OPEN_LINK.into())),
            devices: 14,
            recent: vec![
                device("a", NOW - 2 * HOUR, Some(NOW - 20 * MINUTE)),
                device("b", NOW - 3 * DAY, Some(NOW - DAY - HOUR)),
                device("c", NOW - 6 * DAY, None),
            ],
        },
    });
    s.press(&["j", "j", "j"]);
}

/// The open link, shown to copy, as it is when chosen from the members screen.
fn open_link(s: &mut Screen) {
    open_store_members(s);
    s.press(&["k", "enter"]);
    s.app.open_link_copied = true;
}

/// What the link leads to when someone pastes it: who runs the store, what it offers and where
/// each plugin stands here, and that anyone can join, without a name.
fn open_link_confirm(s: &mut Screen) {
    join_store(s);
    s.press(&["enter"]);
    s.apply(Event::StorePreview(InvitePreview::Store(InvitedStore {
        link: Secret(OPEN_LINK.into()),
        name: "Hearth plugins".into(),
        url: "https://plugins.example".into(),
        host: "plugins.example".into(),
        fingerprint: "489f 49ea 0372 41ac".into(),
        already_joined: false,
        owners: vec!["Mirei".into()],
        plugins: vec![
            StorePluginRow {
                id: "yamabiko".into(),
                name: "Yamabiko".into(),
                version: "1.4.0".into(),
                hosts: vec!["api.yamabiko.example".into()],
                status: StorePluginStatus::Installed,
                books: false,
                media: Vec::new(),
            },
            StorePluginRow {
                id: "hotaru".into(),
                name: "Hotaru".into(),
                version: "0.3.0".into(),
                hosts: vec!["subs.example".into()],
                status: StorePluginStatus::Available,
                books: false,
                media: Vec::new(),
            },
        ],
        open: true,
        anonymous: true,
        device_label: String::new(),
        names_joiner: false,
    })));
}

// ── Empty, failed and loading ──────────────────────────────────────────────────────────────────
//
// Continue, Calendar and Seasonal draw these through one path, so each state is held once on
// the screen whose words differ: loading and failing on Continue, "nothing here yet" on the
// calendar. Search and the Library draw them under chrome of their own, so they are held there
// too.

/// Nothing watched yet: the mark above the message where there is room, and the ways on.
fn continue_empty(s: &mut Screen) {
    settled_on(s, 1);
    s.content(ContentList::Empty);
}

/// History, all of it hidden from Continue — not the same as nothing watched.
fn continue_all_hidden(s: &mut Screen) {
    settled_on(s, 1);
    s.list(vec![]);
}

/// The list could not load, and says why, wrapped.
fn continue_failed(s: &mut Screen) {
    settled_on(s, 1);
    s.content(ContentList::Failed(
        "AniList did not answer within 20 s — the request will be tried again on the next \
         refresh, and the library on disk is untouched"
            .into(),
    ));
}

fn calendar_empty(s: &mut Screen) {
    settled_on(s, 2);
    s.list(vec![]);
}

/// Search as it opens: the field, waiting.
fn search_empty(s: &mut Screen) {
    settled_on(s, 4);
}

/// A query typed and not yet run.
fn search_unsent(s: &mut Screen) {
    settled_on(s, 4);
    s.type_text("hoshikuzu");
}

/// The search running: the skeleton under the query it answers.
fn search_loading(s: &mut Screen) {
    search_unsent(s);
    s.press(&["enter"]);
    s.idle(3);
}

fn search_no_matches(s: &mut Screen) {
    search_unsent(s);
    s.press(&["enter"]);
    s.list(vec![]);
}

fn search_failed(s: &mut Screen) {
    search_unsent(s);
    s.press(&["enter"]);
    s.content(ContentList::Failed("AniList answered 500 Internal Server Error".into()));
}

/// The Library with its tracker signed out: a setup state, saying where to sign in.
fn library_no_account(s: &mut Screen) {
    s.apply(sources_ready());
    s.apply(Event::Sync(Box::new(SyncState::new("anilist"))));
    s.act(Action::JumpSection(5));
    s.list(vec![]);
}

/// A failed pull, under the segment strip.
fn library_failed(s: &mut Screen) {
    settled_on(s, 5);
    s.content(ContentList::Failed(
        "the token was refused — sign in again from Accounts".into(),
    ));
}

/// The episode table waiting on its provider: the skeleton, not the last title's rows.
fn episodes_loading(s: &mut Screen) {
    settled_on(s, 1);
    s.list(vec![kaze(), hoshikuzu()]);
    s.press(&["j", "e"]);
    s.idle(5);
}

/// No source is ready, and AniList lists none of the title's episodes yet either.
fn episodes_no_source(s: &mut Screen) {
    s.apply(anilist_signed_in());
    s.act(Action::JumpSection(1));
    s.list(vec![kaze(), hoshikuzu()]);
    s.press(&["j", "e"]);
    s.episodes(vec![]);
}

/// No source is set up: the episodes are AniList's, watched as any are, the next one to air
/// with when it airs, and Enter goes to add a source rather than playing.
fn episodes_from_anilist(s: &mut Screen) {
    s.apply(anilist_signed_in());
    s.act(Action::JumpSection(1));
    s.list(vec![kaze(), hoshikuzu()]);
    s.press(&["e"]);
    let rows = (1..=10)
        .map(|n| {
            let row = EpisodeRow {
                duration_secs: Some(24 * 60),
                metadata_only: true,
                source: None,
                unsourced: false,
                past_progress: false,
                spoiler_ahead: false,
                synopsis_pending: false,
                followed: Vec::new(),
                ..episode(n, &format!("Letter No. {n}"))
            };
            match n {
                1..=6 => watched(row),
                10 => EpisodeRow {
                    title: None,
                    airs_at: Some(NOW + 3 * HOUR + 2 * MINUTE),
                    ..row
                },
                _ => row,
            }
        })
        .collect();
    s.episodes(rows);
}

/// A source answered and listed nothing.
fn episodes_none_listed(s: &mut Screen) {
    settled_on(s, 1);
    s.list(vec![kaze(), hoshikuzu()]);
    s.press(&["j", "e"]);
    s.episodes(vec![]);
}

/// A title that has not started airing: the table says when it will.
fn episodes_not_aired(s: &mut Screen) {
    settled_on(s, 3);
    let upcoming = Entry {
        next_episode: Some(1),
        next_airing_in: Some(3 * DAY + 7 * HOUR + 22 * MINUTE + 9),
        ..catalogue(9).swap_remove(8)
    };
    s.list(vec![upcoming]);
    s.press(&["e"]);
    s.episodes(vec![]);
}

/// The unwatched filter over a season watched to the end: nothing matches, and it says how to
/// get the rows back.
fn episodes_filtered_out(s: &mut Screen) {
    settled_on(s, 1);
    s.list(vec![tsuki()]);
    s.press(&["e"]);
    s.episodes((1..=12).map(|n| watched(episode(n, &format!("Verse {n}")))).collect());
    s.press(&["f"]);
}

fn downloads_empty(s: &mut Screen) {
    settled_on(s, 6);
    s.apply(Event::Downloads(vec![]));
}

/// No source registered, and no store joined: the screen says why and where to get one.
fn providers_none(s: &mut Screen) {
    s.apply(anilist_signed_in());
    s.act(Action::JumpSection(7));
}

/// No tracker enabled in the config at all.
fn accounts_none(s: &mut Screen) {
    s.apply(sources_ready());
    s.act(Action::JumpSection(8));
}

/// No room and no rooms kept: what Together offers, and the Join line to start with.
fn together_empty(s: &mut Screen) {
    s.apply(sources_ready());
    s.act(Action::JumpSection(10));
    s.apply(Event::RoomRecent(Vec::new()));
}

/// The last rooms, newest first, with the Join line above them; none is joined.
fn together_recent(s: &mut Screen) {
    s.apply(sources_ready());
    s.act(Action::JumpSection(10));
    s.apply(Event::RoomRecent(vec![
        recent_room("room-1", "Natsukaze Relay", "8", &["Mika", "Ren"], NOW - 3 * HOUR),
        recent_room("room-2", "Lantern Harbour", "3", &["Mika"], NOW - 2 * DAY),
        recent_room("room-3", "Glass Orchard", "1", &[], NOW - 9 * DAY),
    ]));
    s.press(&["j"]);
}

/// In a room before play: three people, two ready, one still loading, this device's sources
/// checked.
fn together_lobby(s: &mut Screen) {
    use kaeri_model::room::MemberState;
    s.apply(sources_ready());
    s.act(Action::JumpSection(10));
    s.apply(Event::RoomRecent(vec![recent_room(
        "room-1",
        "Natsukaze Relay",
        "9",
        &["Mika", "Ren"],
        NOW - 60,
    )]));
    s.apply(Event::RoomJoined(room_view()));
    s.apply(Event::RoomMembers(vec![
        room_member("Ada", MemberState::Ready, true, false),
        room_member("Mika", MemberState::Ready, false, false),
        room_member("Ren", MemberState::Loading, false, false),
    ]));
    // Your own row is the first now: the cursor on Mika, as before it, where M mutes.
    s.press(&["j"]);
}

/// In a room with a conversation going: a reaction, the room's own word, a muted member, the
/// cursor on that member, and the Say line open with something typed. The board's "Together,
/// typing".
fn together_chat(s: &mut Screen) {
    use kaeri_model::room::{
        MemberState, Reaction, RoomChatBody, RoomChatLine, RoomChatState, RoomConversation,
        RoomMessage, RoomMessageKind,
    };
    together_lobby(s);
    s.apply(Event::RoomState(kaeri_model::room::RoomView {
        before_play: false,
        playing: true,
        position: Some(724.0),
        position_at_ms: NOW * 1000,
        ..room_view()
    }));
    s.apply(Event::RoomMembers(vec![
        room_member("Ada", MemberState::Watching, true, false),
        room_member("Mika", MemberState::Watching, false, false),
        room_member("Ren", MemberState::Watching, false, false),
        room_member("Sol", MemberState::Watching, false, true),
    ]));
    let said = |id: u64, from: &str, text: &str| RoomChatLine {
        id,
        from: from.into(),
        you: from == "Ada",
        body: RoomChatBody::Said { text: text.into() },
        muted: from == "Sol",
        clock: None,
    };
    s.apply(Event::RoomChat(RoomConversation {
        lines: vec![
            said(1, "Mika", "ok starting"),
            RoomChatLine {
                id: 2,
                from: String::new(),
                you: false,
                body: RoomChatBody::Room {
                    message: RoomMessage {
                        kind: RoomMessageKind::Joined { name: "Sol".into() },
                        text: "Sol joined".into(),
                    },
                },
                muted: false,
                clock: None,
            },
            said(3, "Ren", "the handoff in the rain, I knew it"),
            RoomChatLine {
                id: 4,
                from: "Ren".into(),
                you: false,
                body: RoomChatBody::Reacted {
                    reaction: Reaction::Laugh,
                    at: 724.0,
                    with: vec!["Mika".into()],
                },
                muted: false,
                clock: Some("12:04".into()),
            },
            said(5, "Sol", "wait, who is the new runner"),
            said(6, "Ada", "back in 2, pause if it gets good"),
            said(
                7,
                "Mika",
                "this part again, the long leg before the relay station where it all turns",
            ),
        ],
        marks: Vec::new(),
        failed: None,
    }));
    s.apply(Event::RoomChatState(RoomChatState {
        max_length: 500,
        muted: vec!["Sol".into()],
        wait_seconds: 0,
        react_wait_seconds: 0,
        hidden: false,
    }));
    // From Mika's row, where the lobby left the cursor, to Sol's.
    s.press(&["j", "j"]);
    s.press(&["m"]);
    s.type_text("the soundtrack is great");
}

/// The name rooms know this device by, as the engine says it.
fn room_name(chosen: Option<&str>) -> Event {
    Event::RoomName(kaeri_model::room::RoomNameView {
        chosen: chosen.map(Into::into),
        device: "Computer".into(),
        max: 24,
    })
}

/// A room's own line in the conversation, worded as the engine words it.
fn room_line(
    id: u64,
    kind: kaeri_model::room::RoomMessageKind,
    text: &str,
) -> kaeri_model::room::RoomChatLine {
    use kaeri_model::room::{RoomChatBody, RoomChatLine, RoomMessage};
    RoomChatLine {
        id,
        from: String::new(),
        you: false,
        body: RoomChatBody::Room { message: RoomMessage { kind, text: text.into() } },
        muted: false,
        clock: None,
    }
}

/// The first room with no name set: the room knows this device as "Computer", and the
/// conversation's one local line offers Set a name under the room's first line. The cursor is
/// on your own row, where Enter sets it.
fn together_first_room(s: &mut Screen) {
    use kaeri_model::room::{MemberState, RoomConversation, RoomMessageKind};
    s.apply(room_name(None));
    s.apply(sources_ready());
    s.act(Action::JumpSection(10));
    s.apply(Event::RoomRecent(Vec::new()));
    s.apply(Event::RoomJoined(kaeri_model::room::RoomView {
        name: "Computer".into(),
        name_chosen: false,
        ..room_view()
    }));
    s.apply(Event::RoomMembers(vec![
        room_member("Computer", MemberState::Ready, true, false),
        room_member("Mika", MemberState::Ready, false, false),
    ]));
    s.apply(Event::RoomChat(RoomConversation {
        lines: vec![
            room_line(
                1,
                RoomMessageKind::Joined { name: "Computer".into() },
                "Computer joined",
            ),
            room_line(2, RoomMessageKind::Joined { name: "Mika".into() }, "Mika joined"),
        ],
        marks: Vec::new(),
        failed: None,
    }));
}

/// After Save in a room, and someone else's rename: "You're now Ada" here, "Mac is now Ren" for
/// the other, and the rows under the new names. The local line is gone.
fn together_renamed(s: &mut Screen) {
    use kaeri_model::room::{MemberState, RoomConversation, RoomMessageKind};
    together_first_room(s);
    s.apply(room_name(Some("Ada")));
    s.apply(Event::RoomState(room_view()));
    s.apply(Event::RoomMembers(vec![
        room_member("Ada", MemberState::Ready, true, false),
        room_member("Mika", MemberState::Ready, false, false),
        room_member("Ren", MemberState::Ready, false, false),
    ]));
    s.apply(Event::RoomChat(RoomConversation {
        lines: vec![
            room_line(
                1,
                RoomMessageKind::Joined { name: "Computer".into() },
                "Computer joined",
            ),
            room_line(2, RoomMessageKind::Joined { name: "Mika".into() }, "Mika joined"),
            room_line(3, RoomMessageKind::YouRenamed { name: "Ada".into() }, "You're now Ada"),
            room_line(4, RoomMessageKind::Joined { name: "Mac".into() }, "Mac joined"),
            room_line(
                5,
                RoomMessageKind::NameChanged { old: "Mac".into(), name: "Ren".into() },
                "Mac is now Ren",
            ),
        ],
        marks: Vec::new(),
        failed: None,
    }));
}

/// The Join prompt with no name set: who the room will see.
fn join_room_seen_as(s: &mut Screen) {
    s.apply(room_name(None));
    together_empty(s);
    s.press(&["enter"]);
}

/// Settings with the cursor on Your name in rooms, none set: the device's word, dim, and the
/// privacy line as its note.
fn settings_room_name(s: &mut Screen) {
    settled_on(s, 9);
    s.apply(room_name(None));
    let at = s.app.room_name_position();
    for _ in 0..at {
        s.press(&["j"]);
    }
}

/// The same row once a name is set.
fn settings_room_name_set(s: &mut Screen) {
    settings_room_name(s);
    s.apply(room_name(Some("Ada")));
}

/// The editor opened from Settings with nothing typed: what others see instead.
fn room_name_empty(s: &mut Screen) {
    settings_room_name(s);
    s.press(&["enter"]);
}

/// The editor with a name typed.
fn room_name_typed(s: &mut Screen) {
    room_name_empty(s);
    s.type_text("Ada");
}

/// The editor at 24 characters: the count, and nothing more is taken.
fn room_name_full(s: &mut Screen) {
    room_name_empty(s);
    s.type_text("Ada of the Stardust Wayfarer");
}

/// Hide chat on: the conversation says so, and the status line offers Show chat.
fn together_chat_hidden(s: &mut Screen) {
    use kaeri_model::room::RoomChatState;
    together_lobby(s);
    s.apply(Event::RoomChatState(RoomChatState {
        max_length: 500,
        muted: Vec::new(),
        wait_seconds: 0,
        react_wait_seconds: 0,
        hidden: true,
    }));
}

fn recent_room(
    room_id: &str,
    title: &str,
    episode: &str,
    names: &[&str],
    last_at: i64,
) -> kaeri_model::room::RoomRecent {
    kaeri_model::room::RoomRecent {
        room_id: room_id.into(),
        id: AnilistId::new(104_321),
        title: title.into(),
        episode: episode.into(),
        names: names.iter().map(|n| (*n).to_owned()).collect(),
        last_at,
        cover_url: None,
    }
}

fn room_member(
    name: &str,
    state: kaeri_model::room::MemberState,
    you: bool,
    muted: bool,
) -> kaeri_model::room::RoomMember {
    kaeri_model::room::RoomMember {
        id: name.into(),
        name: name.into(),
        you,
        state,
        since_ms: Some((NOW - 4) * 1000),
        behind_s: None,
        episode: None,
        paused_room: false,
        waited: false,
        background: false,
        muted,
    }
}

fn room_view() -> kaeri_model::room::RoomView {
    use kaeri_model::room::{
        RelayHealth, RoomConnection, RoomEpisodeInfo, RoomSources, RoomView,
    };
    let relay = |url: &str| RelayHealth { url: url.into(), healthy: true, rtt_ms: Some(40) };
    RoomView {
        room_id: "room-1".into(),
        name: "Ada".into(),
        connection: RoomConnection::Connected,
        room_episode: Some(RoomEpisodeInfo {
            id: AnilistId::new(104_321),
            episode: "9".into(),
            title: "Natsukaze Relay".into(),
            name: None,
            banner_url: None,
            cover_url: None,
        }),
        link: Some("https://kaeri.app/party#v=3&k=BwcHBwcHBwcHBwcHBwcHBw&by=Mika".into()),
        before_play: true,
        sources: Some(RoomSources::Found),
        relays: vec![relay("wss://relay-a.example"), relay("wss://relay-b.example")],
        latency_ms: Some(42),
        name_chosen: true,
        ..Default::default()
    }
}

/// The store list once it has loaded and holds nothing.
fn stores_none_joined(s: &mut Screen) {
    on_stores(s, vec![]);
}

/// A store this machine owns that offers nothing yet.
fn store_empty(s: &mut Screen) {
    let mut stores = two_stores();
    stores[0].plugins.clear();
    on_stores(s, stores);
    s.press(&["enter"]);
}

/// A store's members asked for and not yet answered.
fn members_loading(s: &mut Screen) {
    on_owned_store(s);
    s.press(&["j"; 5]);
    s.press(&["enter"]);
}

fn logs_empty(s: &mut Screen) {
    home_watching(s);
    s.act(Action::ShowLogs);
}

// ── Devices ───────────────────────────────────────────────────────────────────────────────────

fn sync_cloud(
    service: SyncFolderKind,
    way: SyncCloudWay,
    signed_in: bool,
    account: Option<&str>,
) -> SyncCloudView {
    SyncCloudView { service, way, signed_in, account: account.map(Into::into) }
}

/// The drives this build offers: Dropbox has no client id, so the picker leaves it out.
fn sync_clouds(google_signed_in: bool) -> Vec<SyncCloudView> {
    vec![
        sync_cloud(
            SyncFolderKind::GoogleDrive,
            SyncCloudWay::Browser,
            google_signed_in,
            google_signed_in.then_some("kim@mail.example"),
        ),
        sync_cloud(
            SyncFolderKind::Dropbox,
            SyncCloudWay::Unavailable { reason: CloudUnavailable::NoClientId },
            false,
            None,
        ),
        sync_cloud(SyncFolderKind::OneDrive, SyncCloudWay::Browser, false, None),
    ]
}

fn sync_device(
    id: &str,
    name: &str,
    this_device: bool,
    last_seen: Option<i64>,
) -> SyncDeviceView {
    SyncDeviceView {
        id: id.into(),
        name: name.into(),
        this_device,
        last_seen,
        trackers: Vec::new(),
        sign_ins: Vec::new(),
        folder: None,
        asked: Vec::new(),
        kind: None,
        paused: false,
        remote_key: None,
        remote_off: false,
    }
}

fn sync_off() -> SyncStatus {
    SyncStatus { clouds: sync_clouds(false), ..SyncStatus::default() }
}

/// Sync on with a phone and a TV, through Google Drive.
fn sync_on() -> SyncStatus {
    SyncStatus {
        enabled: true,
        device_name: Some("Kim's laptop".into()),
        folder: Some(SyncFolderView {
            kind: SyncFolderKind::GoogleDrive,
            label: "Kaeri".into(),
            account: Some("kim@mail.example".into()),
        }),
        devices: vec![
            sync_device("a", "Kim's laptop", true, Some(NOW)),
            sync_device("b", "Kim's iPhone", false, Some(NOW - 4 * MINUTE)),
            sync_device("c", "Living room TV", false, Some(NOW - 9 * DAY)),
        ],
        last_synced: Some(NOW - 4 * MINUTE),
        clouds: sync_clouds(true),
        recovery_key: true,
        recovery_key_made: Some(NOW - 15 * DAY),
        ..SyncStatus::default()
    }
}

/// Settings, then `d`, with sync as `status` says.
fn devices_with(s: &mut Screen, status: SyncStatus) {
    settled_on(s, 9);
    s.app.set_device_name("Kim's laptop".into());
    s.press(&["d"]);
    s.apply(Event::SyncStatus(status));
    // On the first row under the name, where the scenarios start.
    s.app.cursors.devices.selected = 1;
    s.draw();
}

/// The cursor on the first row of `line`.
fn devices_cursor(s: &mut Screen, line: DeviceLine) {
    let at = s.app.device_lines().iter().position(|l| *l == line).expect("the row is there");
    s.app.cursors.devices.selected = at;
    s.draw();
}

/// The cloud picker, at `kind`.
fn devices_pick(s: &mut Screen, kind: SyncFolderKind) {
    devices_with(s, sync_off());
    s.press(&["enter", "j", "enter"]);
    let at = s.app.cloud_choices().iter().position(|k| *k == kind).expect("offered");
    for _ in 0..at {
        s.press(&["j"]);
    }
}

/// Sync is off: what it does, and the way to turn it on.
fn devices_off(s: &mut Screen) {
    devices_with(s, sync_off());
}

/// The two roads: a device nearby, or a cloud folder.
fn devices_road(s: &mut Screen) {
    devices_with(s, sync_off());
    s.press(&["enter"]);
}

/// The cloud folders this build can use, Dropbox left out for want of a client id.
fn devices_clouds(s: &mut Screen) {
    devices_with(s, sync_off());
    s.press(&["enter", "j", "enter", "j"]);
}

/// Google Drive's page is open in the browser; Enter opens it again.
fn devices_wait(s: &mut Screen) {
    devices_pick(s, SyncFolderKind::GoogleDrive);
    s.press(&["enter"]);
    s.apply(Event::SyncSignIn {
        service: SyncFolderKind::GoogleDrive,
        step: Some(SyncSignInStep::Browser {
            url: "https://accounts.example/o/oauth2/auth?client_id=kaeri.example&state=7f3a9c"
                .into(),
        }),
    });
}

/// Nextcloud's login page is open, with an app password as the other way.
fn devices_nextcloud_wait(s: &mut Screen) {
    devices_pick(s, SyncFolderKind::Nextcloud);
    s.press(&["enter"]);
    s.type_text("https://cloud.example");
    s.press(&["enter"]);
    s.apply(Event::SyncSignIn {
        service: SyncFolderKind::Nextcloud,
        step: Some(SyncSignInStep::Page {
            url: "https://cloud.example/index.php/login/v2/flow/a8c2".into(),
        }),
    });
}

/// A WebDAV server's password, drawn as dots.
fn devices_webdav_password(s: &mut Screen) {
    devices_pick(s, SyncFolderKind::WebDav);
    s.press(&["enter"]);
    s.type_text("https://dav.example/kaeri");
    s.press(&["enter"]);
    s.type_text("kim");
    s.press(&["enter"]);
    s.type_text("hunter22");
}

/// A folder on this computer, sent and waiting on the engine.
fn devices_folder(s: &mut Screen) {
    devices_pick(s, SyncFolderKind::Directory);
    s.press(&["enter"]);
    s.type_text("/home/kim/Sync/Kaeri");
    s.press(&["enter"]);
}

/// Sync on: a phone seen minutes ago, a TV not for days, the folder, its key and the way off.
fn devices_on(s: &mut Screen) {
    devices_with(s, sync_on());
    s.press(&["j"]);
}

/// On with no other device and no cloud folder yet.
fn devices_alone(s: &mut Screen) {
    let mut status = sync_on();
    status.devices.truncate(1);
    status.folder = None;
    status.last_synced = None;
    status.recovery_key = false;
    status.recovery_key_made = None;
    status.clouds = sync_clouds(false);
    devices_with(s, status);
}

/// Signed in to Google Drive; the folder is being set up.
fn devices_setting_up(s: &mut Screen) {
    devices_pick(s, SyncFolderKind::GoogleDrive);
    s.press(&["enter"]);
    s.apply(Event::SyncSignIn {
        service: SyncFolderKind::GoogleDrive,
        step: Some(SyncSignInStep::Finishing),
    });
}

/// Google Drive signed this device out: the folder row asks to sign in again.
fn devices_signed_out(s: &mut Screen) {
    let mut status = sync_on();
    status.problem = Some(SyncProblem::SignInNeeded { service: SyncFolderKind::GoogleDrive });
    status.clouds = sync_clouds(false);
    devices_with(s, status);
    devices_cursor(s, DeviceLine::Folder);
}

/// A WebDAV server that could not be reached.
fn devices_problem(s: &mut Screen) {
    let mut status = sync_on();
    status.folder = Some(SyncFolderView {
        kind: SyncFolderKind::WebDav,
        label: "dav.example".into(),
        account: None,
    });
    status.clouds = sync_clouds(false);
    status.problem = Some(SyncProblem::Unreachable);
    devices_with(s, status);
    devices_cursor(s, DeviceLine::Folder);
}

/// The recovery key, shown once, copied.
fn recovery_key(s: &mut Screen) {
    devices_with(s, sync_on());
    s.apply(Event::SyncRecoveryKey("K7QM4XR9DH2VT8NB3CWZ6PLF".into()));
    s.press(&["c"]);
    s.app.clipboard_went(true);
    s.draw();
}

/// The key as a QR code, where the window is tall enough for one.
fn recovery_key_qr(s: &mut Screen) {
    devices_with(s, sync_on());
    s.apply(Event::SyncRecoveryKey("K7QM4XR9DH2VT8NB3CWZ6PLF".into()));
    s.press(&["v"]);
}

/// The folder belongs to another group; the key entered does not open it.
fn restore_wrong_key(s: &mut Screen) {
    devices_pick(s, SyncFolderKind::Directory);
    s.press(&["enter"]);
    s.type_text("/home/kim/Sync/Kaeri");
    s.press(&["enter"]);
    s.apply(Event::SyncProblem(SyncProblem::GroupExists));
    s.type_text("K7QM 4XR9 DH2V T8NB 3CWZ 6PLX");
    s.press(&["enter"]);
    s.apply(Event::SyncProblem(SyncProblem::WrongRecoveryKey));
    s.type_text("K7QM");
}

/// Google Drive holds another group of two devices: the restore overlay, its field with the
/// keyboard and Start over under the note.
fn start_over_restore(s: &mut Screen) {
    devices_pick(s, SyncFolderKind::GoogleDrive);
    s.press(&["enter"]);
    s.apply(Event::SyncSignIn {
        service: SyncFolderKind::GoogleDrive,
        step: Some(SyncSignInStep::Finishing),
    });
    s.apply(Event::SyncProblem(SyncProblem::GroupExists));
    // The sign-in that found the group ends after the restore overlay is up.
    s.apply(Event::SyncSignIn { service: SyncFolderKind::GoogleDrive, step: None });
    s.apply(Event::SyncStatus(SyncStatus { restore_devices: 2, ..sync_off() }));
}

/// Tab gives the keyboard to Start over.
fn start_over_focused(s: &mut Screen) {
    start_over_restore(s);
    s.press(&["tab"]);
}

/// Enter on Start over asks first.
fn start_over_confirm(s: &mut Screen) {
    start_over_focused(s);
    s.press(&["enter"]);
}

/// Confirmed: the restore content holds 600 ms, then the old history is being deleted.
fn start_over_clearing(s: &mut Screen) {
    start_over_confirm(s);
    let task = s.act(Action::Open);
    assert!(
        matches!(task, Some(Command::SyncGroup(SyncCommand::ClearFolderAndStart { .. }))),
        "{task:?}"
    );
    s.apply(Event::SyncSignIn {
        service: SyncFolderKind::GoogleDrive,
        step: Some(SyncSignInStep::Clearing),
    });
    s.wait(Duration::from_millis(600));
    s.idle(2);
}

/// The folder is set up again, after the deleting has had its 400 ms.
fn start_over_setting_up(s: &mut Screen) {
    start_over_clearing(s);
    s.apply(Event::SyncSignIn {
        service: SyncFolderKind::GoogleDrive,
        step: Some(SyncSignInStep::Finishing),
    });
    s.wait(Duration::from_millis(400));
    s.idle(1);
}

/// Done: the new key, with the line that says sync started over.
fn start_over_key(s: &mut Screen) {
    start_over_setting_up(s);
    s.apply(Event::SyncRecoveryKey("K7QM4XR9DH2VT8NB3CWZ6PLF".into()));
    s.apply(Event::SyncStatus(SyncStatus {
        devices: vec![sync_device("a", "Kim's laptop", true, Some(NOW))],
        last_synced: Some(NOW),
        recovery_key_made: Some(NOW),
        ..sync_on()
    }));
    s.wait(Duration::from_millis(400));
    s.idle(1);
    s.apply(Event::SyncSignIn { service: SyncFolderKind::GoogleDrive, step: None });
}

/// Google Drive refused to delete the old history.
fn start_over_failed(s: &mut Screen) {
    start_over_clearing(s);
    s.apply(Event::SyncProblem(SyncProblem::ClearRefused));
    s.apply(Event::SyncStatus(sync_off()));
    s.wait(Duration::from_millis(400));
    s.idle(1);
}

/// Google Drive could not be reached, said at once when nothing of the work had shown.
fn start_over_offline(s: &mut Screen) {
    start_over_confirm(s);
    s.press(&["enter"]);
    s.apply(Event::SyncProblem(SyncProblem::Unreachable));
    s.apply(Event::SyncStatus(sync_off()));
}

/// Closed with Esc while the old history was being deleted, then refused: the failure page
/// opens again, with Try again.
fn start_over_failed_after_close(s: &mut Screen) {
    start_over_clearing(s);
    s.press(&["esc"]);
    s.apply(Event::SyncProblem(SyncProblem::ClearRefused));
    s.apply(Event::SyncStatus(sync_off()));
    s.wait(Duration::from_millis(400));
    s.idle(1);
}

/// Esc on the failure page: back to the key field, with Start over under the note.
fn start_over_cancel(s: &mut Screen) {
    start_over_failed(s);
    s.press(&["esc"]);
}

/// Another device started sync over in Google Drive: this one joins with the new key.
fn started_over_elsewhere(s: &mut Screen) {
    let mut status = sync_on();
    status.devices[2].last_seen = Some(NOW - 2 * MINUTE);
    status.problem = Some(SyncProblem::GroupReplaced);
    status.recovery_key = false;
    status.recovery_key_made = None;
    devices_with(s, status);
    devices_cursor(s, DeviceLine::Folder);
}

/// Enter on the folder's row: the restore overlay, to join with the new key.
fn started_over_restore(s: &mut Screen) {
    started_over_elsewhere(s);
    s.press(&["enter"]);
}

/// A pairing code on show, twelve seconds in.
fn pair_show(s: &mut Screen) {
    devices_with(s, sync_on());
    devices_cursor(s, DeviceLine::ShowCode);
    s.press(&["enter"]);
    s.app.set_lan_address(Some("192.168.1.20".into()));
    s.apply(Event::SyncInvite { code: "042917".into(), port: 47811, seconds: 120 });
    s.wait(Duration::from_secs(12));
}

/// The code ran out: Enter shows a new one.
fn pair_expired(s: &mut Screen) {
    pair_show(s);
    s.wait(Duration::from_secs(200));
}

/// Entering another device's code, four digits in.
fn pair_enter_code(s: &mut Screen) {
    devices_with(s, sync_on());
    devices_cursor(s, DeviceLine::EnterCode);
    s.press(&["enter"]);
    s.type_text("0429");
}

/// No device answered at the address given.
fn pair_address_error(s: &mut Screen) {
    devices_with(s, sync_off());
    s.press(&["enter", "enter", "j", "enter"]);
    s.type_text("042917");
    s.press(&["enter"]);
    s.type_text("192.168.1.31:47811");
    s.press(&["enter"]);
    s.apply(Event::SyncProblem(SyncProblem::Unreachable));
}

/// Removing the phone asks first.
fn remove_device_confirm(s: &mut Screen) {
    devices_with(s, sync_on());
    s.press(&["enter", "G", "enter"]);
}

/// A device's page: its switches, with the Remote switch for a TV paired as a remote.
fn device_page(s: &mut Screen) {
    let mut status = sync_on();
    status.devices[2].remote_key = Some("ab12cd34".into());
    status.devices[2].sign_ins = vec![SyncFolderKind::Nextcloud];
    status.devices[2].trackers = vec!["anilist".into()];
    devices_with(s, status);
    s.press(&["j", "enter"]);
}

/// Changing this device's name.
fn device_rename(s: &mut Screen) {
    devices_with(s, sync_on());
    devices_cursor(s, DeviceLine::Name);
    s.press(&["enter"]);
}

/// A new recovery key asks first.
fn new_key_confirm(s: &mut Screen) {
    devices_with(s, sync_on());
    devices_cursor(s, DeviceLine::NewKey);
    s.press(&["enter"]);
}

/// A kept watch another device marked unwatched, with the way to undo it.
fn devices_notes(s: &mut Screen) {
    let mut status = sync_on();
    status.notes = vec![SyncNoteView {
        id: 7,
        anilist_id: 900_001,
        episode: "5".into(),
        watch_device: "Kim's laptop".into(),
        unwatch_device: "Kim's iPhone".into(),
        at: NOW - DAY,
    }];
    devices_with(s, status);
    s.app.devices.note_titles.insert(900_001, "Lantern Harbor".into());
    s.draw();
    let at = s.app.device_lines().iter().position(|l| matches!(l, DeviceLine::Note(_)));
    s.app.cursors.devices.selected = at.expect("the note is there");
    s.draw();
}

/// Turning sync off asks first.
fn turn_off_confirm(s: &mut Screen) {
    devices_with(s, sync_on());
    devices_cursor(s, DeviceLine::TurnOff);
    s.press(&["enter"]);
}

fn profile_view(id: &str, name: &str, active: bool, kids: bool) -> ProfileView {
    ProfileView { id: id.into(), name: name.into(), initials: name[..1].into(), kids, active }
}

/// Two profiles, one of them a kids profile, with sync off.
fn profiles_two(s: &mut Screen) {
    devices_with(s, sync_off());
    s.apply(Event::Profiles(ProfilesView {
        profiles: vec![
            profile_view("p1", "Kim", true, false),
            profile_view("p2", "Sam", false, true),
        ],
    }));
    devices_cursor(s, DeviceLine::Profile(1));
}

/// A new profile's name given; the kind to add it as.
fn add_profile(s: &mut Screen) {
    profiles_two(s);
    devices_cursor(s, DeviceLine::AddProfile);
    s.press(&["enter"]);
    s.type_text("Alex");
    s.press(&["enter", "j"]);
}

fn medium_view(
    answer: kaeri_model::medium::KaeriIsFor,
    ask: Option<kaeri_model::medium::MediumAsk>,
) -> Event {
    Event::Medium(kaeri_model::medium::MediumView {
        answer,
        edition: kaeri_model::medium::AppEdition::Full,
        fixed: false,
        reading_available: true,
        ask,
        account: None,
    })
}

// ── Reading ────────────────────────────────────────────────────────────────────────────────────

mod read {
    use kaeri_core::{books::WorkId, media::Medium};
    use kaeri_model::{
        Msg, ReadingMsg,
        book_sources::{
            BookFolderRow, BookFolderScan, BookPluginRow, BookServerKind, BookServerRow,
            BookSourceEvent, BookSourcesView,
        },
        event::Event,
        reading::{
            ReadAnilistState, ReadHomeEnd, ReadHomeRow, ReadRowFormat, ReadRowKind,
            ReadSearchQuery, ReadSourceGroup, ReadSourceJoin, ReadSourceKind, ReadSourceSearch,
            ReadSourceState, ReadingEvent, ReadingFailure, ReadingHomeView, WorkTile,
            count_words, kind_words, status_words,
        },
    };

    /// A made-up series: its title, kind and facts as the engine words them.
    pub fn tile(
        id: &str,
        title: &str,
        medium: Medium,
        format: &str,
        origin: &str,
        status: Option<&str>,
        volumes: Option<u32>,
    ) -> WorkTile {
        let mut facts = vec![kind_words(Some(format), medium, Some(origin))];
        facts.extend(status.and_then(status_words));
        facts.extend(volumes.and_then(|v| count_words(medium, None, Some(v))));
        WorkTile {
            work: WorkId::new(id),
            title: title.into(),
            medium,
            cover: None,
            format_label: Some(format.into()),
            progress: None,
            next: None,
            new_chapter: false,
            adult: false,
            facts,
            demo: false,
            not_in_sources: false,
            origin: origin_words(origin),
            amount: None,
            started: None,
        }
    }

    /// The country AniList names, as the engine words it.
    fn origin_words(code: &str) -> Option<Msg> {
        Some(Msg::Reading(match code {
            "JP" => ReadingMsg::ReadingOriginJapan,
            "KR" => ReadingMsg::ReadingOriginKorea,
            "CN" => ReadingMsg::ReadingOriginChina,
            "TW" => ReadingMsg::ReadingOriginTaiwan,
            _ => return None,
        }))
    }

    /// A source's hit: no facts, and how much the source holds when it says.
    pub fn hit(id: &str, title: &str, medium: Medium, amount: Option<ReadingMsg>) -> WorkTile {
        WorkTile {
            facts: Vec::new(),
            origin: None,
            amount: amount.map(Msg::Reading),
            ..tile(id, title, medium, "manga", "JP", None, None)
        }
    }

    /// The person's sources: a server, the folders, a plugin.
    pub fn sources() -> Event {
        Event::BookSources(BookSourceEvent::View(BookSourcesView {
            folders: vec![BookFolderRow {
                id: "comics".into(),
                name: "Comics".into(),
                scan: BookFolderScan::Done,
                path: None,
                series: 12,
                removed: false,
                files: 40,
                skipped: 0,
            }],
            servers: vec![BookServerRow {
                id: "home-library".into(),
                kind: BookServerKind::Komga,
                name: "Home library".into(),
                address: "https://books.example".into(),
                series: 80,
                report_progress: true,
                off: false,
                signed_out: false,
                libraries: 2,
                empty: false,
                rechecks_at: None,
                key_last4: None,
                progress_pending: 0,
                progress_sending: false,
                progress_saved_at: None,
                progress_problem: None,
                progress_problem_at: None,
            }],
            plugins: vec![BookPluginRow {
                id: "northwind".into(),
                name: "Northwind".into(),
                version: "1.0.0".into(),
                media: vec![Medium::Manga, Medium::Novel],
                languages: vec!["en".into()],
                off: false,
                store: None,
            }],
            ..Default::default()
        }))
    }

    pub fn anilist() -> Vec<WorkTile> {
        vec![
            tile(
                "anilist:1",
                "Lantern Street Notes",
                Medium::Novel,
                "novel",
                "JP",
                Some("releasing"),
                None,
            ),
            tile(
                "anilist:2",
                "Lantern Street Notes",
                Medium::Manga,
                "manga",
                "JP",
                Some("releasing"),
                None,
            ),
            tile(
                "anilist:3",
                "The Lantern Keeper's Apprentice",
                Medium::Manga,
                "manga",
                "JP",
                Some("finished"),
                Some(12),
            ),
            tile(
                "anilist:4",
                "Lanterns Upriver",
                Medium::Manga,
                "webtoon",
                "KR",
                Some("releasing"),
                None,
            ),
        ]
    }

    /// AniList's only page: its count is known.
    pub fn search(query: &ReadSearchQuery, tiles: Vec<WorkTile>) -> Event {
        let total = Some(tiles.len() as u32);
        Event::Reading(ReadingEvent::Search {
            query: query.clone(),
            page: 0,
            tiles,
            has_more: false,
            other_scope: None,
            total,
        })
    }

    /// AniList's first page with more to come: its count is not known yet.
    pub fn search_first_page(query: &ReadSearchQuery, tiles: Vec<WorkTile>) -> Event {
        Event::Reading(ReadingEvent::Search {
            query: query.clone(),
            page: 0,
            tiles,
            has_more: true,
            other_scope: None,
            total: None,
        })
    }

    fn group(
        id: &str,
        name: &str,
        kind: Option<ReadSourceKind>,
        state: ReadSourceState,
        tiles: Vec<WorkTile>,
        joined: u32,
    ) -> ReadSourceGroup {
        ReadSourceGroup {
            source_id: id.into(),
            source_name: name.into(),
            kind,
            state,
            tiles,
            joined,
        }
    }

    /// Every source's group, Northwind standing as `northwind`.
    pub fn groups(
        query: &ReadSearchQuery,
        anilist: ReadAnilistState,
        northwind: ReadSourceState,
    ) -> Event {
        let done = !matches!(northwind, ReadSourceState::Asking);
        Event::Reading(ReadingEvent::SourceSearch(Box::new(ReadSourceSearch {
            query: query.clone(),
            anilist,
            groups: vec![
                group(
                    "home-library",
                    "Home library",
                    Some(ReadSourceKind::Server),
                    ReadSourceState::Hits,
                    vec![
                        hit(
                            "home-library:7",
                            "Lantern Street Notes, Side Stories",
                            Medium::Novel,
                            Some(ReadingMsg::ReadingVolumes { count: 2 }),
                        ),
                        hit("home-library:9", "Paper Lantern Recipes", Medium::Manga, None),
                    ],
                    1,
                ),
                // The folders are one source the engine names from the catalogue, with no kind.
                group(
                    "folders",
                    "Folders",
                    None,
                    ReadSourceState::Hits,
                    vec![hit(
                        "folders:3",
                        "Lantern Festival Sketchbook",
                        Medium::Manga,
                        Some(ReadingMsg::ReadHitFilesFormat { count: 1, format: "CBZ".into() }),
                    )],
                    0,
                ),
                group(
                    "northwind",
                    "Northwind",
                    Some(ReadSourceKind::Plugin),
                    northwind,
                    Vec::new(),
                    0,
                ),
                group("demo", "Demo", None, ReadSourceState::Nothing, Vec::new(), 0),
            ],
            joins: if anilist == ReadAnilistState::Answered {
                vec![ReadSourceJoin {
                    work: WorkId::new("anilist:1"),
                    source_ids: vec!["home-library".into()],
                    source_names: vec!["Home library".into()],
                }]
            } else {
                Vec::new()
            },
            done,
        })))
    }

    /// Every source found nothing.
    pub fn nothing(query: &ReadSearchQuery) -> Event {
        let none = |id: &str, name: &str| {
            group(id, name, None, ReadSourceState::Nothing, Vec::new(), 0)
        };
        Event::Reading(ReadingEvent::SourceSearch(Box::new(ReadSourceSearch {
            query: query.clone(),
            anilist: ReadAnilistState::Answered,
            groups: vec![
                none("home-library", "Home library"),
                none("folders", "Folders"),
                none("northwind", "Northwind"),
                none("demo", "Demo"),
            ],
            joins: Vec::new(),
            done: true,
        })))
    }

    pub fn failed() -> ReadSourceState {
        ReadSourceState::Failed { failure: ReadingFailure::Offline }
    }

    fn row(
        id: &str,
        kind: ReadRowKind,
        format: Option<ReadRowFormat>,
        title: Msg,
        side: Option<Msg>,
        tiles: Vec<WorkTile>,
        view_all: bool,
    ) -> ReadHomeRow {
        let pending = tiles.is_empty();
        ReadHomeRow {
            id: id.into(),
            kind,
            format,
            title,
            side,
            tiles,
            view_all: view_all.then(|| ReadSearchQuery {
                sort: Some("TRENDING_DESC".into()),
                formats: vec!["manga".into()],
                ..Default::default()
            }),
            view_all_title: view_all
                .then_some(Msg::Reading(ReadingMsg::ReadViewAllTrendingManga)),
            pending,
        }
    }

    fn shelf(
        prefix: &str,
        names: &[&str],
        medium: Medium,
        format: &str,
        origin: &str,
    ) -> Vec<WorkTile> {
        names
            .iter()
            .enumerate()
            .map(|(n, name)| {
                tile(
                    &format!("{prefix}:{n}"),
                    name,
                    medium,
                    format,
                    origin,
                    Some("releasing"),
                    None,
                )
            })
            .collect()
    }

    fn trending_manga() -> Vec<WorkTile> {
        shelf(
            "tm",
            &[
                "Iron Kite Brigade",
                "Saltwind Diary",
                "Moss and Iron",
                "Foxfire Ledger",
                "Second Floor Swordsmith",
                "Kujira Post Office",
            ],
            Medium::Manga,
            "manga",
            "JP",
        )
    }

    fn trending_webtoons() -> Vec<WorkTile> {
        shelf(
            "tw",
            &[
                "Rooftop Herbalist",
                "Wren and the Iron Bridge",
                "Seventh Platform Bookshop",
                "Sandglass Atelier",
            ],
            Medium::Manga,
            "webtoon",
            "KR",
        )
    }

    fn trending_novels() -> Vec<WorkTile> {
        shelf(
            "tn",
            &["Tidebell Cartographer", "Snowfield Grimoire", "Letters on the Wind"],
            Medium::Novel,
            "novel",
            "JP",
        )
    }

    /// A first run: Trending of each format, New manga still on its way.
    pub fn home_first_run() -> Event {
        let r = Msg::Reading;
        Event::Reading(ReadingEvent::Home(Box::new(ReadingHomeView {
            rows: vec![
                row(
                    "trending-manga",
                    ReadRowKind::Trending,
                    Some(ReadRowFormat::Manga),
                    r(ReadingMsg::ReadHomeTrendingManga),
                    None,
                    trending_manga(),
                    true,
                ),
                row(
                    "trending-webtoons",
                    ReadRowKind::Trending,
                    Some(ReadRowFormat::Webtoons),
                    r(ReadingMsg::ReadHomeTrendingWebtoons),
                    None,
                    trending_webtoons(),
                    true,
                ),
                row(
                    "trending-novels",
                    ReadRowKind::Trending,
                    Some(ReadRowFormat::Novels),
                    r(ReadingMsg::ReadHomeTrendingNovels),
                    None,
                    trending_novels(),
                    true,
                ),
                row(
                    "new-manga",
                    ReadRowKind::New,
                    Some(ReadRowFormat::Manga),
                    r(ReadingMsg::ReadHomeNewManga),
                    Some(r(ReadingMsg::ReadHomeNewSide)),
                    Vec::new(),
                    true,
                ),
            ],
            ..Default::default()
        })))
    }

    /// With history: Continue and Up next, then the rows the reading mix picks, one title the
    /// sources did not have.
    pub fn home_history() -> Event {
        let r = Msg::Reading;
        let mut reading = shelf(
            "cr",
            &["Harbor Light Recipes", "Glasswing Courier"],
            Medium::Manga,
            "manga",
            "JP",
        );
        reading[0].next = Some(r(ReadingMsg::ReadingNextChapter { chapter: "14".into() }));
        reading[0].new_chapter = true;
        reading[1].next = Some(r(ReadingMsg::ReadingNextChapter { chapter: "3".into() }));
        let mut manga = trending_manga();
        manga[1].not_in_sources = true;
        Event::Reading(ReadingEvent::Home(Box::new(ReadingHomeView {
            continue_reading: reading,
            up_next: shelf("un", &["Orchard of Small Hours"], Medium::Manga, "manga", "JP"),
            rows: vec![
                row(
                    "trending-manga",
                    ReadRowKind::Trending,
                    Some(ReadRowFormat::Manga),
                    r(ReadingMsg::ReadHomeTrendingManga),
                    None,
                    manga,
                    true,
                ),
                row(
                    "because",
                    ReadRowKind::Because,
                    None,
                    Msg::HomeBecause { title: "Harbor Light Recipes".into() },
                    None,
                    shelf(
                        "bc",
                        &["Lamplight Bakery", "Quiet Ferry Days"],
                        Medium::Manga,
                        "manga",
                        "JP",
                    ),
                    false,
                ),
                row(
                    "new-manga",
                    ReadRowKind::New,
                    Some(ReadRowFormat::Manga),
                    r(ReadingMsg::ReadHomeNewManga),
                    Some(r(ReadingMsg::ReadHomeNewSide)),
                    shelf(
                        "nm",
                        &["Copper Moth Station", "Thistle Road"],
                        Medium::Manga,
                        "manga",
                        "JP",
                    ),
                    true,
                ),
                row(
                    "genre",
                    ReadRowKind::MoreGenre,
                    None,
                    Msg::HomeMoreGenre { genre: "Romance".into() },
                    None,
                    shelf(
                        "gr",
                        &["Paper Umbrella Letters", "Two Lamps Apart"],
                        Medium::Manga,
                        "manga",
                        "JP",
                    ),
                    true,
                ),
                row(
                    "finished-manga",
                    ReadRowKind::Finished,
                    Some(ReadRowFormat::Manga),
                    r(ReadingMsg::ReadHomeFinishedManga),
                    Some(r(ReadingMsg::ReadHomeFinishedSide)),
                    shelf("fm", &["Lantern Ferry Timetables"], Medium::Manga, "manga", "JP"),
                    true,
                ),
            ],
            end: Some(ReadHomeEnd::Everything),
            ..Default::default()
        })))
    }
}

/// A computer set to reading alone, its sources known, on `section`.
fn reading_on(s: &mut Screen, section: u8) {
    settled_on(s, section);
    s.apply(medium_view(kaeri_model::medium::KaeriIsFor::Read, None));
    s.apply(read::sources());
}

/// Reading's Home on a first run: Trending of each format, New manga held for its titles.
fn read_home_first_run(s: &mut Screen) {
    reading_on(s, 1);
    s.apply(read::home_first_run());
    s.wait(Duration::from_secs(1));
}

/// Reading's Home on a true first run: only the demo, no source of the person's own, so the end
/// says where sources are added.
fn read_home_demo_only(s: &mut Screen) {
    settled_on(s, 1);
    s.apply(medium_view(kaeri_model::medium::KaeriIsFor::Read, None));
    use kaeri_model::{
        book_sources::{BookSourceEvent, BookSourcesView},
        reading::ReadingEvent,
    };
    s.apply(Event::BookSources(BookSourceEvent::View(BookSourcesView::default())));
    let Event::Reading(ReadingEvent::Home(mut view)) = read::home_first_run() else {
        unreachable!("Home")
    };
    view.no_sources = true;
    view.rows.truncate(2);
    s.apply(Event::Reading(ReadingEvent::Home(view)));
}

/// Reading's Home with history: the person's shelves, then the rows, one title not found.
fn read_home_history(s: &mut Screen) {
    reading_on(s, 1);
    s.apply(read::home_history());
    s.press(&["j", "j", "j", "j"]);
}

/// "lantern" typed and asked: AniList's first page in with more to come, so no count yet,
/// Northwind still asking. The sources' part comes first, as the engine sends it.
fn read_search_mid(s: &mut Screen) {
    reading_on(s, 4);
    s.type_text("lantern");
    s.press(&["enter"]);
    let query = s.app.read_query();
    s.apply(read::groups(
        &query,
        kaeri_model::reading::ReadAnilistState::Answered,
        kaeri_model::reading::ReadSourceState::Asking,
    ));
    s.apply(read::search_first_page(&query, read::anilist()));
    s.wait(Duration::from_secs(1));
}

/// Every source in, Northwind gave no answer in time, the cursor in the results.
fn read_search_failed(s: &mut Screen) {
    reading_on(s, 4);
    s.type_text("lantern");
    s.press(&["enter"]);
    let query = s.app.read_query();
    s.apply(read::groups(
        &query,
        kaeri_model::reading::ReadAnilistState::Answered,
        kaeri_model::reading::ReadSourceState::TimedOut { seconds: 15 },
    ));
    s.apply(read::search(&query, read::anilist()));
    s.press(&["down"]);
}

/// `s` in the results: Your sources only, AniList skipped, Northwind offline.
fn read_search_sources_only(s: &mut Screen) {
    reading_on(s, 4);
    s.type_text("lantern");
    s.press(&["enter"]);
    let query = s.app.read_query();
    s.apply(read::search(&query, read::anilist()));
    s.press(&["down", "s"]);
    let query = s.app.read_query();
    s.apply(read::groups(
        &query,
        kaeri_model::reading::ReadAnilistState::Skipped,
        read::failed(),
    ));
}

/// Nothing anywhere for the words.
fn read_search_nothing(s: &mut Screen) {
    reading_on(s, 4);
    s.type_text("quillmarsh");
    s.press(&["enter"]);
    let query = s.app.read_query();
    s.apply(read::search(&query, Vec::new()));
    s.apply(read::nothing(&query));
}

/// The key reference while reading is all this computer is for: reading's keys first.
fn read_keys(s: &mut Screen) {
    reading_on(s, 1);
    s.apply(read::home_first_run());
    s.press(&["?"]);
}

/// Kaeri is for both: the shows' Home, the status line naming it and the key to reading's.
fn both_home_shows(s: &mut Screen) {
    home_watching(s);
    s.apply(medium_view(kaeri_model::medium::KaeriIsFor::Both, None));
    s.apply(read::sources());
}

/// Kaeri is for both, `W` pressed on Home: Read, beside Watch in the rail, the cursor on a
/// discovery row's title.
fn both_home_reading(s: &mut Screen) {
    settled_on(s, 1);
    s.apply(medium_view(kaeri_model::medium::KaeriIsFor::Both, None));
    s.apply(read::sources());
    s.press(&["W"]);
    s.apply(read::home_first_run());
    s.press(&["j"]);
    s.wait(Duration::from_secs(1));
}

/// Reading's search filters, the format set to manga.
fn read_search_filters(s: &mut Screen) {
    reading_on(s, 4);
    s.press(&["ctrl+f", "right"]);
}

/// The first run's second question, nothing chosen and no way to skip it.
fn medium_first_run(s: &mut Screen) {
    settled_on(s, 1);
    s.apply(medium_view(
        kaeri_model::medium::KaeriIsFor::Watch,
        Some(kaeri_model::medium::MediumAsk::FirstRun),
    ));
}

/// Settings with the line that says what Kaeri is for.
fn settings_kaeri_is_for(s: &mut Screen) {
    settled_on(s, 9);
    s.apply(medium_view(kaeri_model::medium::KaeriIsFor::Both, None));
}

/// Turning reading off on a computer set to both: the confirmation, downloads kept by default.
fn medium_turn_off(s: &mut Screen) {
    settled_on(s, 1);
    s.apply(medium_view(kaeri_model::medium::KaeriIsFor::Both, None));
    s.apply(Event::Reading(kaeri_model::reading::ReadingEvent::Downloads(
        kaeri_model::reading::BookDownloadsView {
            meter: kaeri_model::reading::StorageMeter {
                used: 412_000_000,
                ..Default::default()
            },
            ..Default::default()
        },
    )));
    s.act(Action::ChooseMedium);
    // From Both up to Watch, which turns reading off.
    s.act(Action::Up);
    s.act(Action::Up);
    s.act(Action::Open);
}

/// Ctrl+P on Home, once the engine says the mode is on: the chip leads the header and the
/// status line says what the mode does.
fn private_notice(s: &mut Screen) {
    home_watching(s);
    s.press(&["ctrl+p"]);
    s.apply(Event::Private(true));
}

/// The notice gone after its 8 s: the chip alone, and the key in the hints.
fn private_chip(s: &mut Screen) {
    private_notice(s);
    s.idle(80);
}

/// The palette while private, with the mode's state beside its key. Off a title page there is
/// no Always private entry.
fn private_palette(s: &mut Screen) {
    home_watching(s);
    s.apply(Event::Private(true));
    s.press(&[":"]);
    s.type_text("priv");
}

/// A title page while private: the line under the progress line.
fn private_title(s: &mut Screen) {
    title(s);
    s.apply(Event::Private(true));
}

/// A title kept always private, with the mode off: the line says so, and there is no chip.
fn private_title_always(s: &mut Screen) {
    title(s);
    s.apply(Event::AlwaysPrivate {
        title: kaeri_model::private::PrivateTitle::Show { id: id(102) },
        on: true,
    });
}

/// The palette on a title page: Always private for this show is listed, with its state.
fn private_title_palette(s: &mut Screen) {
    title(s);
    s.press(&[":"]);
    s.type_text("priv");
}

/// Accounts with the private mode switch highlighted, off, above the trackers.
fn private_accounts(s: &mut Screen) {
    settled_on(s, 8);
    s.apply(Event::Sync(Box::new(SyncState::new("kitsu"))));
}

/// The switch turned on with Enter: on in the state colour, the chip in the header, and no
/// notice, since the description is beside it.
fn private_accounts_on(s: &mut Screen) {
    private_accounts(s);
    s.press(&["enter"]);
    s.apply(Event::Private(true));
}
