//! Navigation state: the rail, the stage stack and the overlay stack.
//!
//! The model is a persistent rail as the spine, with the stage as a stack. The rail is
//! always reachable so you cannot get lost; the stage pushes deeper (Title → Episodes →
//! Sources) and pops back. That avoids both the top-tab-bar default and the disorientation
//! of a pure view stack.
//!
//! Overlays live on their own stack *above* the stage. The ordering matters and is the
//! subtlest rule here: `Esc` must dismiss an overlay before it pops the stage, or closing a
//! dialog would also navigate you backwards — losing a screen you never asked to leave.

use std::fmt;

/// A rail section. Always one keystroke away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    Home,
    Calendar,
    Seasonal,
    Search,
    Library,
    Downloads,
    Providers,
    /// Tracker sign-in and sync state.
    ///
    /// A section rather than an overlay. It was a modal, which was fine for one account and stops
    /// being fine at two — sync state, outbox depth, token storage and per-tracker errors are
    /// something you *inspect*, and an overlay you have to dismiss to see anything else is the
    /// wrong container for that.
    Accounts,
    Settings,
    /// Watch parties: the one this device is in, a line to join another, and the last rooms.
    Together,
    /// Reading's Home, in the rail beside the shows' while Kaeri is for both. It has no jump key:
    /// the ten keys stay on the ten sections every answer shares.
    Read,
}

impl Section {
    pub const ALL: [Self; 10] = [
        Self::Home,
        Self::Calendar,
        Self::Seasonal,
        Self::Search,
        Self::Library,
        Self::Downloads,
        Self::Providers,
        Self::Accounts,
        Self::Settings,
        Self::Together,
    ];

    /// Label as rendered in the rail, in sentence case and *not* letterspaced.
    ///
    /// Tracking is for eyebrows and metadata. Applied to eight stacked navigation labels it
    /// nearly doubles their width and makes the one piece of chrome you read most often the
    /// hardest thing on the screen to read — measured on a real terminal, not theorised.
    pub fn label(self) -> &'static str {
        use kaeri_i18n::t;
        crate::keymap::said(match self {
            Self::Home => t::home_title(),
            Self::Calendar => t::nav_section_calendar(),
            Self::Seasonal => t::nav_section_seasonal(),
            Self::Search => t::nav_section_search(),
            Self::Library => t::nav_section_library(),
            Self::Downloads => t::nav_section_downloads(),
            Self::Providers => t::sources_title(),
            Self::Accounts => t::nav_section_accounts(),
            Self::Settings => t::nav_section_settings(),
            Self::Together => t::tui_together_section(),
            Self::Read => t::nav_read(),
        })
    }

    /// The section's mark, shown beside the label in the rail and alone when it collapses.
    ///
    /// Not an icon set bolted on for decoration, and deliberately not a nerd font — every
    /// glyph here is plain Unicode from the same blocks the rest of the design already uses.
    /// The four browse sections share one family of ruled squares whose ruling *is* that
    /// screen's own layout: rows for the day-by-day calendar, a grid for the cover grid,
    /// vertical rules for the library's spines on a shelf. So the mark encodes something
    /// true about where it takes you rather than illustrating the word next to it.
    pub const fn glyph(self) -> char {
        match self {
            Self::Home => '▸',     // resume — a playhead
            Self::Calendar => '▤', // ruled rows — the airing timeline
            Self::Seasonal => '▦', // the cover grid
            Self::Search => '/',   // the key that opens it, and idiomatic everywhere
            Self::Library => '▥',  // spines on a shelf
            Self::Downloads => '↓',
            Self::Providers => '◇',
            Self::Accounts => '◎',
            Self::Settings => '≡', // sliders; the gear draws two cells wide in many fonts
            Self::Together => '⇄', // two ways: everyone's playhead, kept in step
            Self::Read => '¶',     // a paragraph mark: text to read
        }
    }

    /// Whether this section's content needs the stage at full width.
    ///
    /// No section does. Downloads and Providers used to, on the theory that their tables needed the
    /// columns — but the rail jumping between widths as you arrow past two of eight sections reads
    /// as a glitch, not as chrome yielding to content, and neither table is actually wide enough to
    /// justify it. Only *pushed* views collapse the rail now, where the transition is the result of
    /// a deliberate step deeper rather than a side effect of moving the cursor.
    pub const fn wants_wide_stage(self) -> bool {
        false
    }

    /// Index for the `1`–`9` jump keys.
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }

    pub fn from_index(index: usize) -> Option<Self> {
        Self::ALL.get(index).copied()
    }
}

/// A view pushed onto the stage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StageView {
    /// The section's own content.
    Section(Section),
    /// A title's detail screen.
    Title(kaeri_core::ids::AnilistId),
    /// The timing-sheet episode table.
    Episodes(kaeri_core::ids::AnilistId),
    /// mpv control surface.
    NowPlaying,
    /// Plugin stores this machine has joined, reached from Providers.
    Stores,
    /// One store's plugins and what can be done there. Named by the store's id.
    Store(String),
    /// Who has joined a store, for its owner.
    StoreMembers(String),
    /// This device, the others it syncs with, the cloud folder, and the profiles when there are
    /// two or more. Reached from Settings.
    Devices,
    /// A reading series' page: its header and its chapters. Reached from reading's Home and
    /// Search.
    Series(kaeri_core::books::WorkId),
    /// The reader on a work, over the whole window. Reached from a Continue line and the series
    /// page; Back returns there with the cursor where it was.
    Reader(kaeri_core::books::WorkId),
}

impl StageView {
    /// Whether this view needs the rail out of the way.
    pub const fn wants_wide_stage(&self) -> bool {
        match self {
            Self::Episodes(_) | Self::NowPlaying | Self::Reader(_) => true,
            Self::Section(s) => s.wants_wide_stage(),
            Self::Title(_)
            | Self::Series(_)
            | Self::Stores
            | Self::Store(_)
            | Self::StoreMembers(_)
            | Self::Devices => false,
        }
    }

    /// Whether the rail should be hidden entirely rather than merely collapsed.
    pub const fn hides_rail(&self) -> bool {
        matches!(self, Self::NowPlaying | Self::Reader(_))
    }
}

/// A modal overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Overlay {
    CommandPalette,
    Help,
    /// The reader's settings, `,` in the reader.
    ReaderSettings,
    /// The number of a page to go to, from the reader's palette.
    ReaderGoTo,
    Sources,
    SourceProvider,
    /// Which release of the pinned source to use, for a source that offers several.
    SourceRelease,
    Disambiguate,
    ManualQuery,
    WatchOrder,
    Recommendations,
    DownloadRange,
    EditSetting,
    ListStatus,
    Rate,
    SearchFilters,
    /// Kitsu sign-in, step one: who.
    KitsuUsername,
    /// Kitsu sign-in, step two: the password, rendered masked and kept only long
    /// enough to exchange for a token.
    KitsuPassword,
    Accounts,
    Conflicts,
    Logs,
    /// Paste an invite link.
    JoinStore,
    /// Paste a room's invite link.
    JoinRoom,
    /// Say something to the room.
    Say,
    /// Leave the room? Asked first, always.
    LeaveRoom,
    /// Your name in rooms: the one name every room sees.
    RoomName,
    /// A store action that needs a yes: joining, leaving, removing someone.
    StoreConfirm,
    /// What can be done with one of a store's plugins.
    PluginAction,
    /// Who an invite is for.
    InviteName,
    /// A freshly made invite link, to copy and send.
    InviteLink,
    /// A store's open link, which anyone can join with, to copy and share.
    OpenLink,
    /// Which local plugin to publish to a store.
    PublishPick,
    /// Watch, read or both: the question the engine asks once, and the choice in Settings.
    Medium,
    /// Turning watching or reading off: whether its downloads go too.
    MediumOff,
    /// The first launch with only the demo to play: play it, paste an invite, or skip.
    FirstRun,
    /// Report a bug, with the crash reports saved on this device to add.
    BugReport,
    /// How sync shares: with a device nearby, or through a cloud folder.
    SyncRoad,
    /// Pair with a device nearby: show a code, or enter one.
    SyncNearby,
    /// Which cloud folder to sync through.
    SyncClouds,
    /// A cloud sign-in running in the browser.
    SyncWait,
    /// A folder's address: a Nextcloud or WebDAV server's, or a path on this computer.
    SyncAddress,
    /// The user name a WebDAV or Nextcloud server signs in with.
    SyncUser,
    /// Its password, drawn masked and kept only until it is sent.
    SyncPassword,
    /// The recovery key, shown once it is made or asked for.
    SyncRecoveryKey,
    /// The recovery key of a folder that already holds a group, to join it.
    SyncRestore,
    /// Starting over without the key: the old history being deleted, the folder set up again,
    /// or why it could not be.
    SyncStartOver,
    /// Removing a device, or turning sync off here.
    SyncConfirm,
    /// One device of the group: its switches, copying its sign-ins, removing it.
    SyncDevice,
    /// This device's new name.
    SyncName,
    /// A pairing code this device shows, with its address.
    SyncPairShow,
    /// The pairing code another device shows.
    SyncPairCode,
    /// That device's address, the second step of entering a code.
    SyncPairAddress,
    /// A new profile's name.
    ProfileName,
    /// Whether the new profile is a kids profile.
    ProfileKind,
}

impl Overlay {
    pub fn title(&self) -> &'static str {
        use kaeri_i18n::t;
        crate::keymap::said(match self {
            Self::CommandPalette => t::nav_overlay_palette(),
            Self::Help => t::nav_overlay_help(),
            Self::ReaderSettings => t::tui_reader_action_settings(),
            Self::ReaderGoTo => t::tui_reader_action_go_to_page(),
            Self::Sources => t::sources_title(),
            Self::SourceProvider => t::source_picker_title(),
            Self::SourceRelease => t::nav_overlay_release_for_title(),
            Self::Disambiguate => t::nav_overlay_disambiguate(),
            Self::ManualQuery => t::nav_overlay_manual_query(),
            Self::WatchOrder => t::nav_overlay_watch_order(),
            Self::Recommendations => t::nav_overlay_recommendations(),
            Self::DownloadRange => t::nav_overlay_download_range(),
            Self::EditSetting => t::nav_overlay_edit_setting(),
            Self::ListStatus => t::nav_overlay_list_status(),
            Self::Rate => t::nav_overlay_rate(),
            Self::SearchFilters => t::nav_overlay_filters(),
            Self::KitsuUsername => t::nav_overlay_kitsu_username(),
            Self::KitsuPassword => t::nav_overlay_kitsu_password(),
            Self::Accounts => t::nav_overlay_accounts(),
            Self::Conflicts => t::nav_overlay_conflicts(),
            Self::Logs => t::nav_overlay_logs(),
            Self::JoinStore => t::nav_overlay_join_store(),
            Self::JoinRoom => t::room_place_join(),
            Self::LeaveRoom => t::room_leave_title(),
            Self::Say => t::keys_hint_say(),
            Self::RoomName => t::room_name_title(),
            Self::StoreConfirm => t::nav_overlay_store_confirm(),
            Self::PluginAction => t::nav_overlay_plugin_action(),
            Self::InviteName => t::nav_overlay_invite_name(),
            Self::InviteLink => t::nav_overlay_invite_link(),
            Self::OpenLink => t::nav_overlay_open_link(),
            Self::PublishPick => t::nav_overlay_publish_pick(),
            Self::FirstRun => t::onboarding_welcome(),
            Self::Medium => t::onboarding_medium_title(),
            Self::MediumOff => t::settings_kaeri_is_for(),
            Self::BugReport => t::report_title(),
            Self::SyncRoad => t::sync_road_title(),
            Self::SyncNearby => t::devices_add(),
            Self::SyncClouds => t::cloud_pick_title(),
            Self::SyncWait => t::sync_tui_signing_in(),
            Self::SyncAddress => t::cloud_nextcloud_address(),
            Self::SyncUser => t::sync_tui_user(),
            Self::SyncPassword => t::sync_tui_password(),
            Self::SyncRecoveryKey => t::rkey_title(),
            Self::SyncRestore => t::rkey_enter_title(),
            Self::SyncStartOver => t::rkey_clearing(),
            Self::SyncConfirm => t::devices_title(),
            Self::SyncDevice => t::devices_title(),
            Self::SyncName => t::devices_name(),
            Self::SyncPairShow => t::pair_show_title(),
            Self::SyncPairCode => t::pair_code_field(),
            Self::SyncPairAddress => t::sync_tui_pair_address(),
            Self::ProfileName => t::profiles_new(),
            Self::ProfileKind => t::profiles_add(),
        })
    }

    /// Whether this is one of the Devices screen's questions.
    pub const fn is_devices(&self) -> bool {
        matches!(
            self,
            Self::SyncRoad
                | Self::SyncNearby
                | Self::SyncClouds
                | Self::SyncWait
                | Self::SyncAddress
                | Self::SyncUser
                | Self::SyncPassword
                | Self::SyncRecoveryKey
                | Self::SyncRestore
                | Self::SyncStartOver
                | Self::SyncConfirm
                | Self::SyncDevice
                | Self::SyncName
                | Self::SyncPairShow
                | Self::SyncPairCode
                | Self::SyncPairAddress
                | Self::ProfileName
                | Self::ProfileKind
        )
    }

    /// Whether this overlay takes text input, which suppresses single-key bindings.
    pub const fn takes_text_input(&self) -> bool {
        matches!(
            self,
            Self::CommandPalette
                | Self::ManualQuery
                | Self::DownloadRange
                | Self::ReaderGoTo
                | Self::EditSetting
                | Self::KitsuUsername
                | Self::KitsuPassword
                | Self::JoinStore
                | Self::JoinRoom
                | Self::Say
                | Self::RoomName
                | Self::InviteName
                | Self::SyncAddress
                | Self::SyncUser
                | Self::SyncPassword
                | Self::SyncRestore
                | Self::SyncName
                | Self::SyncPairCode
                | Self::SyncPairAddress
                | Self::ProfileName
        )
    }
}

/// How much horizontal room the rail occupies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RailWidth {
    Expanded,
    /// Obi plus the section's mark.
    Collapsed,
    Hidden,
}

impl RailWidth {
    pub const fn cells(self) -> u16 {
        match self {
            Self::Expanded => 28,
            Self::Collapsed => 3,
            Self::Hidden => 0,
        }
    }
}

impl fmt::Display for RailWidth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Self::Expanded => kaeri_i18n::t::nav_rail_expanded(),
            Self::Collapsed => kaeri_i18n::t::nav_rail_collapsed(),
            Self::Hidden => kaeri_i18n::t::nav_rail_hidden(),
        };
        f.write_str(&s)
    }
}

/// Which pane has keyboard focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Rail,
    Stage,
}

/// The whole navigation state.
#[derive(Debug, Clone)]
pub struct Nav {
    section: Section,
    /// Always non-empty; index 0 is the current section's own view.
    stage: Vec<StageView>,
    overlays: Vec<Overlay>,
    focus: Focus,
    /// Set when the user has overridden the automatic rail width with `Tab`.
    rail_override: Option<RailWidth>,
}

impl Default for Nav {
    fn default() -> Self {
        Self::new()
    }
}

impl Nav {
    pub fn new() -> Self {
        Self {
            section: Section::Home,
            stage: vec![StageView::Section(Section::Home)],
            overlays: Vec::new(),
            focus: Focus::Rail,
            rail_override: None,
        }
    }

    pub fn section(&self) -> Section {
        self.section
    }

    pub fn focus(&self) -> Focus {
        self.focus
    }

    /// The view currently on top of the stage stack.
    pub fn current(&self) -> &StageView {
        // The stack is never emptied — `pop` refuses to remove the root.
        self.stage.last().unwrap_or(&StageView::Section(Section::Home))
    }

    /// The view under the one on top, which Back returns to.
    pub fn under(&self) -> Option<&StageView> {
        self.stage.len().checked_sub(2).and_then(|i| self.stage.get(i))
    }

    pub fn depth(&self) -> usize {
        self.stage.len()
    }

    pub fn overlay(&self) -> Option<&Overlay> {
        self.overlays.last()
    }

    pub fn has_overlay(&self) -> bool {
        !self.overlays.is_empty()
    }

    /// Whether `overlay` is open, on top or under another.
    pub fn overlay_open(&self, overlay: &Overlay) -> bool {
        self.overlays.contains(overlay)
    }

    /// Effective rail width: an explicit `Tab` override wins, otherwise the current view
    /// decides.
    pub fn rail_width(&self) -> RailWidth {
        if self.current().hides_rail() {
            return RailWidth::Hidden;
        }
        if let Some(override_width) = self.rail_override {
            return override_width;
        }
        if self.current().wants_wide_stage() {
            RailWidth::Collapsed
        } else {
            RailWidth::Expanded
        }
    }

    /// Jump to a rail section, resetting the stage, with the keyboard in it.
    ///
    /// Also clears any manual rail override: the user asked for a different place, so the
    /// automatic width for that place is the right starting point.
    ///
    /// Focus lands on the stage for every section. A jump names where you want to be, and
    /// Search has to land there or the first letters typed would be swallowed as navigation —
    /// so the other sections landing on the rail made `4` behave unlike every other number,
    /// and left `j` walking the rail away from the section just jumped to. Stepping the rail
    /// with the arrows keeps the rail focused; that is the caller's to say.
    pub fn go_to(&mut self, section: Section) {
        // Overlays go with the stage they were opened over. An overlay asks a question about
        // one title — "which release?", "what status?" — and the answer is applied to whatever
        // is selected when Enter arrives. Left open across a jump, it kept its heading and its
        // rows while the list underneath became a different section, so answering it wrote to a
        // title the user never opened it for.
        self.overlays.clear();
        self.section = section;
        self.stage = vec![StageView::Section(section)];
        self.rail_override = None;
        self.focus = Focus::Stage;
    }

    /// Push a view onto the stage.
    pub fn push(&mut self, view: StageView) {
        // Pushing the view already on top is a no-op rather than a duplicate, so a double
        // keypress does not require two pops to undo.
        if self.current() == &view {
            return;
        }
        self.stage.push(view);
        self.rail_override = None;
        self.focus = Focus::Stage;
    }

    /// Pop one level of the stage. Refuses to remove the root view.
    ///
    /// Returns whether anything moved, so the caller can distinguish "went back" from
    /// "already at the root" — the latter should hand focus to the rail rather than quit.
    pub fn pop(&mut self) -> bool {
        if self.stage.len() <= 1 {
            // At the root, popping means "return to the rail" rather than exiting. Quitting
            // from a back key would be a nasty surprise.
            if self.focus == Focus::Stage {
                self.focus = Focus::Rail;
                return true;
            }
            return false;
        }
        self.stage.pop();
        self.rail_override = None;
        true
    }

    pub fn open_overlay(&mut self, overlay: Overlay) {
        // Re-opening the same overlay should not stack it.
        if self.overlays.last() == Some(&overlay) {
            return;
        }
        self.overlays.push(overlay);
    }

    pub fn close_overlay(&mut self) -> bool {
        self.overlays.pop().is_some()
    }

    pub fn close_all_overlays(&mut self) {
        self.overlays.clear();
    }

    /// Handle the back/dismiss key.
    ///
    /// **Overlays first.** Dismissing a dialog must not also navigate backwards, or the
    /// user loses a screen they never asked to leave.
    pub fn back(&mut self) -> BackOutcome {
        if self.close_overlay() {
            return BackOutcome::ClosedOverlay;
        }
        if self.pop() { BackOutcome::Popped } else { BackOutcome::AtRoot }
    }

    /// Cycle the rail width manually.
    pub fn toggle_rail(&mut self) {
        // Never toggle into a state the current view forbids.
        if self.current().hides_rail() {
            return;
        }
        let next = match self.rail_width() {
            RailWidth::Expanded => RailWidth::Collapsed,
            RailWidth::Collapsed | RailWidth::Hidden => RailWidth::Expanded,
        };
        self.rail_override = Some(next);
    }

    /// Move focus between rail and stage.
    pub fn focus_stage(&mut self) {
        self.focus = Focus::Stage;
    }

    pub fn focus_rail(&mut self) {
        if !matches!(self.rail_width(), RailWidth::Hidden) {
            self.focus = Focus::Rail;
        }
    }
}

/// What the back key actually did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackOutcome {
    ClosedOverlay,
    Popped,
    /// Nothing left to go back to.
    AtRoot,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rail is a grid: a glyph two cells wide in some fonts pushes its label and the divider
    /// out of line. Misc Symbols and Dingbats are where fonts swap in emoji, so none come from
    /// there or the emoji planes.
    #[test]
    fn every_section_glyph_takes_one_cell_in_any_font() {
        use unicode_width::UnicodeWidthChar;
        for section in Section::ALL.into_iter().chain([Section::Read]) {
            let g = section.glyph();
            assert_eq!(g.width(), Some(1), "{section:?}'s {g:?} is one cell");
            let code = g as u32;
            assert!(
                !(0x2600..=0x27BF).contains(&code),
                "{section:?}'s {g:?} can draw as emoji"
            );
            assert!(code < 0x1F000, "{section:?}'s {g:?} is in the emoji planes");
        }
    }
    use kaeri_core::ids::AnilistId;

    const HOSHIKUZU: AnilistId = AnilistId::new(154_587);

    #[test]
    fn starts_on_home_with_the_rail_focused_and_expanded() {
        let nav = Nav::new();
        assert_eq!(nav.section(), Section::Home);
        assert_eq!(nav.focus(), Focus::Rail);
        assert_eq!(nav.rail_width(), RailWidth::Expanded);
        assert_eq!(nav.depth(), 1);
    }

    #[test]
    fn a_section_jump_takes_its_overlays_with_it() {
        // An overlay asks a question about the title underneath it, and the answer lands on
        // whatever is selected when Enter arrives. Surviving a jump, it kept its own heading
        // and rows while the list beneath became another section — so confirming the list
        // status picked for one show wrote it to whichever title happened to be row 0 of the
        // calendar. A silent wrong write to the user's tracker.
        let mut nav = Nav::new();
        nav.push(StageView::Title(HOSHIKUZU));
        nav.open_overlay(Overlay::ListStatus);
        nav.open_overlay(Overlay::Sources);

        nav.go_to(Section::Calendar);

        assert_eq!(nav.overlay(), None, "an overlay outlived the screen it was asked about");
        assert_eq!(nav.current(), &StageView::Section(Section::Calendar));
    }

    #[test]
    fn escape_closes_an_overlay_before_it_pops_the_stage() {
        // The subtlest rule in the whole navigation model: dismissing a dialog must not
        // also navigate backwards.
        let mut nav = Nav::new();
        nav.push(StageView::Title(HOSHIKUZU));
        nav.open_overlay(Overlay::Sources);

        assert_eq!(nav.back(), BackOutcome::ClosedOverlay);
        assert_eq!(nav.current(), &StageView::Title(HOSHIKUZU), "stage must not have moved");

        assert_eq!(nav.back(), BackOutcome::Popped);
        assert_eq!(nav.current(), &StageView::Section(Section::Home));
    }

    #[test]
    fn overlays_pop_one_at_a_time_in_reverse_order() {
        let mut nav = Nav::new();
        nav.open_overlay(Overlay::Sources);
        nav.open_overlay(Overlay::Disambiguate);
        assert_eq!(nav.overlay(), Some(&Overlay::Disambiguate));
        nav.back();
        assert_eq!(nav.overlay(), Some(&Overlay::Sources));
        nav.back();
        assert!(!nav.has_overlay());
    }

    #[test]
    fn popping_past_the_root_lands_on_the_rail_rather_than_exiting() {
        // A back key that quits the application would be a nasty surprise.
        let mut nav = Nav::new();
        nav.focus_stage();
        assert_eq!(nav.back(), BackOutcome::Popped, "first back returns focus to the rail");
        assert_eq!(nav.focus(), Focus::Rail);
        assert_eq!(nav.back(), BackOutcome::AtRoot, "and then reports there is nowhere to go");
        assert_eq!(nav.depth(), 1, "the root view is never removed");
    }

    #[test]
    fn the_rail_collapses_entering_episodes_and_restores_on_pop() {
        let mut nav = Nav::new();
        nav.push(StageView::Title(HOSHIKUZU));
        assert_eq!(nav.rail_width(), RailWidth::Expanded, "title screen keeps the rail");

        nav.push(StageView::Episodes(HOSHIKUZU));
        assert_eq!(
            nav.rail_width(),
            RailWidth::Collapsed,
            "the timing-sheet table needs the columns"
        );

        nav.pop();
        assert_eq!(nav.rail_width(), RailWidth::Expanded, "and gets them back on the way out");
    }

    #[test]
    fn now_playing_hides_the_rail_entirely() {
        let mut nav = Nav::new();
        nav.push(StageView::NowPlaying);
        assert_eq!(nav.rail_width(), RailWidth::Hidden);
        assert_eq!(RailWidth::Hidden.cells(), 0);
    }

    #[test]
    fn tab_overrides_the_automatic_width_until_you_navigate() {
        let mut nav = Nav::new();
        nav.toggle_rail();
        assert_eq!(nav.rail_width(), RailWidth::Collapsed);
        nav.toggle_rail();
        assert_eq!(nav.rail_width(), RailWidth::Expanded);

        // Navigating clears the override — the new destination's own preference applies.
        nav.toggle_rail();
        nav.push(StageView::Episodes(HOSHIKUZU));
        nav.pop();
        assert_eq!(nav.rail_width(), RailWidth::Expanded);
    }

    #[test]
    fn tab_cannot_reveal_the_rail_where_a_view_forbids_it() {
        let mut nav = Nav::new();
        nav.push(StageView::NowPlaying);
        nav.toggle_rail();
        assert_eq!(nav.rail_width(), RailWidth::Hidden);
    }

    #[test]
    fn jumping_to_a_section_resets_the_stage() {
        let mut nav = Nav::new();
        nav.push(StageView::Title(HOSHIKUZU));
        nav.push(StageView::Episodes(HOSHIKUZU));
        assert_eq!(nav.depth(), 3);

        nav.go_to(Section::Seasonal);
        assert_eq!(nav.depth(), 1);
        assert_eq!(nav.current(), &StageView::Section(Section::Seasonal));
        assert_eq!(nav.section(), Section::Seasonal);
    }

    #[test]
    fn a_jump_lands_on_the_stage_for_every_section() {
        // Search has to — landing on the rail would swallow the first keystrokes as
        // navigation — and every other section lands the same way, so a number key means one
        // thing wherever it is pressed.
        for section in Section::ALL {
            let mut nav = Nav::new();
            nav.go_to(section);
            assert_eq!(nav.focus(), Focus::Stage, "{section:?}");
        }
    }

    #[test]
    fn pushing_the_same_view_twice_is_a_no_op() {
        // Otherwise a double keypress needs two pops to undo.
        let mut nav = Nav::new();
        nav.push(StageView::Title(HOSHIKUZU));
        nav.push(StageView::Title(HOSHIKUZU));
        assert_eq!(nav.depth(), 2);
    }

    #[test]
    fn reopening_the_same_overlay_does_not_stack_it() {
        let mut nav = Nav::new();
        nav.open_overlay(Overlay::Help);
        nav.open_overlay(Overlay::Help);
        nav.close_overlay();
        assert!(!nav.has_overlay());
    }

    #[test]
    fn every_section_is_reachable_by_index_and_round_trips() {
        for (i, section) in Section::ALL.iter().enumerate() {
            assert_eq!(Section::from_index(i), Some(*section));
            assert_eq!(section.index(), i);
        }
        assert_eq!(Section::ALL.len(), 10, "the 1-9 and 0 jump keys must cover every section");
        assert!(Section::from_index(10).is_none());
    }

    #[test]
    fn section_marks_are_distinct_and_single_cell() {
        // A duplicate mark would make the collapsed rail ambiguous, and a wide or emoji
        // glyph would shunt the label a column right on that row alone.
        let mut marks: Vec<char> =
            Section::ALL.iter().chain([&Section::Read]).map(|s| s.glyph()).collect();
        let count = marks.len();
        for mark in &marks {
            assert!(
                (*mark as u32) < 0x1F000,
                "{mark:?} is in the emoji planes and will break the character grid"
            );
        }
        marks.sort_unstable();
        marks.dedup();
        assert_eq!(marks.len(), count, "collapsed-rail marks must be unique");
    }

    #[test]
    fn focus_cannot_move_to_a_hidden_rail() {
        let mut nav = Nav::new();
        nav.push(StageView::NowPlaying);
        nav.focus_rail();
        assert_eq!(nav.focus(), Focus::Stage, "there is no rail to focus");
    }

    #[test]
    fn text_input_overlays_are_identified() {
        // Single-key bindings must be suppressed while typing, or "d" would trigger
        // download instead of entering a letter.
        assert!(Overlay::CommandPalette.takes_text_input());
        assert!(Overlay::ManualQuery.takes_text_input());
        assert!(!Overlay::Help.takes_text_input());
        assert!(!Overlay::Sources.takes_text_input());
    }
}
