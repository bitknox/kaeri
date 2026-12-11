//! Settings: the sidebar's last destination. An inner split with the panes down its start as a
//! navigation sidebar and the pane as a preferences page; on narrow windows the pane list is a
//! page and a pane is pushed over it. Rows follow the engine's settings view: switches, combo
//! rows for the settings with a fixed set of values, entry rows for typed ones.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use adw::prelude::*;
use gtk::{gio, glib};
use kaeri_core::settings::SettingValue;
use kaeri_i18n::t;
use kaeri_model::{
    command::Command,
    event::Event,
    playback::SkipFindPause,
    proxy::ProxyView,
    settings::{SettingChange, SettingKey, SettingRow},
    updates::UpdateStatus,
};

use crate::{
    catalog,
    hub::Known,
    pages::{
        settings_preview::{self as preview, Topic},
        torrents,
    },
    prefs::CloseChoice,
    updates::Step,
    widgets,
    window::{Ctx, Size},
};

use SettingKey as K;

/// A group of rows under a heading in a pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Titles,
    Controller,
    Watching,
    Player,
    Picture,
    Files,
    Ahead,
    NewEpisodes,
    Torrents,
    Seeding,
    Discord,
    Discussions,
    Updates,
    Mpv,
    Subtitles,
    Crashes,
    Feed,
}

impl Group {
    fn title(self) -> String {
        match self {
            Self::Titles => t::settings_group_titles(),
            Self::Controller => t::settings_group_controller(),
            Self::Watching => t::settings_group_watching(),
            Self::Player => t::settings_group_player(),
            Self::Picture => t::settings_group_picture(),
            Self::Files => t::settings_group_files(),
            Self::Ahead => t::settings_group_ahead(),
            Self::NewEpisodes => t::settings_new_episodes(),
            Self::Torrents => t::torrents_title(),
            Self::Seeding => t::downloads_seeding_title(),
            Self::Discord => t::settings_discord(),
            Self::Discussions => t::discussion_settings_group(),
            Self::Updates => t::updates_title(),
            // The player's own name.
            Self::Subtitles => t::settings_group_subtitles(),
            Self::Crashes => t::settings_group_crashes(),
            Self::Feed => t::settings_opds_feed(),
            Self::Mpv => "mpv".to_owned(), // i18n-skip
        }
    }
}

/// A pane: its name, its icon and its groups of rows.
struct Pane {
    name: &'static str,
    icon: &'static str,
    groups: &'static [(Group, &'static [SettingKey])],
}

const PANES: [Pane; 13] = [
    Pane {
        name: "general",
        icon: "preferences-system-symbolic", // i18n-skip
        groups: &[
            (Group::Titles, &[K::Titles, K::Trailers, K::HoverCards]),
            (Group::Controller, &[K::ControllerInput, K::SwapFaceButtons]),
        ],
    },
    Pane {
        name: "playback",
        icon: "media-playback-start-symbolic", // i18n-skip
        groups: &[
            (Group::Watching, &[K::Translation, K::Quality, K::Subtitles, K::CommitThreshold]),
            (
                Group::Player,
                &[
                    K::AutoNext,
                    K::UpNextCountdown,
                    K::PreloadMetered,
                    K::SkipOpening,
                    K::SkipRecap,
                    K::SkipFiller,
                    K::MarkChapters,
                    K::SkipButton,
                    K::FindSkipTimes,
                    K::AskWasOpening,
                    K::ShareSkipTimes,
                    K::Fullscreen,
                    K::PlayerUi,
                ],
            ),
            (Group::Picture, &[K::Upscaling, K::NightMode, K::SpoilerProtection, K::Motion]),
            (
                Group::Subtitles,
                &[
                    K::SubtitleSize,
                    K::SubtitleFont,
                    K::SubtitleColour,
                    K::SubtitleEdge,
                    K::SubtitleThickness,
                    K::SubtitleBackground,
                    K::SubtitleOpacity,
                    K::SubtitleRaise,
                    K::StyledSubtitles,
                ],
            ),
        ],
    },
    Pane {
        name: "reading",
        icon: "accessories-dictionary-symbolic", // i18n-skip
        groups: &[
            // The pane is Reading already, so its downloads group says what it is about.
            (Group::Ahead, &[K::KeepChaptersReady, K::DeleteAfterReading, K::ShowVolumes]),
            (Group::Feed, &[K::OpdsFeed, K::OpdsPort, K::OpdsPassword]),
        ],
    },
    Pane {
        name: "downloads",
        icon: "folder-download-symbolic", // i18n-skip
        groups: &[
            (
                Group::Files,
                &[K::DownloadDir, K::DownloadQuality, K::MergeSubtitles, K::DownloadHook],
            ),
            (Group::Ahead, &[K::KeepNextEpisodes]),
        ],
    },
    Pane {
        name: "notifications",
        icon: "preferences-system-notifications-symbolic", // i18n-skip
        groups: &[(Group::NewEpisodes, &[K::EpisodeNotifications])],
    },
    Pane {
        name: "sources",
        icon: "network-server-symbolic", // i18n-skip
        groups: &[
            // Laid out by `torrents_group`: the switch, the proxy switch, the proxy check and
            // the casting row.
            (Group::Torrents, &[K::Torrents, K::TorrentProxy]),
            (Group::Seeding, &[K::KeepSeeding, K::SeedRatio, K::SeedHours, K::UploadLimit]),
        ],
    },
    Pane { name: "accounts", icon: "avatar-default-symbolic", groups: &[] }, // i18n-skip
    Pane { name: "devices", icon: "computer-symbolic", groups: &[] },        // i18n-skip
    Pane { name: "profiles", icon: "system-users-symbolic", groups: &[] },   // i18n-skip
    Pane { name: "hidden", icon: "view-conceal-symbolic", groups: &[] },     // i18n-skip
    Pane {
        name: "integrations",
        icon: "application-x-addon-symbolic", // i18n-skip
        groups: &[
            (Group::Discord, &[K::Presence, K::PresenceTitle]),
            (Group::Discussions, &[K::EpisodeDiscussions, K::CommentImages]),
            (Group::Updates, &[K::UpdateCheck, K::UpdateBeta]),
        ],
    },
    Pane {
        name: "advanced",
        icon: "preferences-other-symbolic", // i18n-skip
        groups: &[(Group::Mpv, &[K::MpvOptions])],
    },
    Pane {
        name: "about",
        icon: "help-about-symbolic", // i18n-skip
        groups: &[(Group::Crashes, &[K::SaveCrashReports, K::AskAfterCrash])],
    },
];

/// The pane a setting sits in, when this app shows it. The theme is dark only in this version,
/// and tracker tokens live in the system's secret store, so neither is a row.
pub fn pane_of(key: SettingKey) -> Option<&'static str> {
    PANES.iter().find(|p| p.groups.iter().any(|(_, keys)| keys.contains(&key))).map(|p| p.name)
}

/// The rows that only mean something while `switch` is on.
fn follows(switch: SettingKey) -> Option<&'static [SettingKey]> {
    match switch {
        K::Presence => Some(&[K::PresenceTitle]),
        K::EpisodeDiscussions => Some(&[K::CommentImages]),
        K::AutoNext => Some(&[K::UpNextCountdown, K::PreloadMetered]),
        _ => None,
    }
}

/// What a screen reader hears on a row that follows `switch` while the switch is off, for the
/// rows that dim to 45% rather than libadwaita's own insensitive look.
fn follows_hint(switch: SettingKey) -> Option<String> {
    match switch {
        K::AutoNext => Some(t::settings_preload_a11y_dimmed()),
        _ => None,
    }
}

/// A row that follows its switch: disabled while the switch is off and, with a hint, dimmed to
/// 45% with the hint as its description.
fn follow_switch(row: &gtk::Widget, on: bool, hint: Option<&str>) {
    row.set_sensitive(on);
    let Some(hint) = hint else { return };
    if on {
        row.remove_css_class("follows-off");
        row.reset_property(gtk::AccessibleProperty::Description);
    } else {
        row.add_css_class("follows-off");
        row.update_property(&[gtk::accessible::Property::Description(hint)]);
    }
}

/// The line under Preload video on metered connections, with the torrent sentence while
/// torrent playback is on.
fn preload_line(torrents: bool) -> String {
    if torrents {
        format!("{} {}", t::settings_preload_detail_metered(), t::settings_preload_torrents())
    } else {
        t::settings_preload_detail_metered()
    }
}

/// The line under Find skip times from the audio: why it is paused or can't run, by Linux's name
/// for power saving, or what it does.
fn find_skips_line(paused: Option<SkipFindPause>) -> String {
    match paused {
        // The reason joins what the row says it does; an app that can't find at all says only that.
        Some(SkipFindPause::LowPower) => {
            format!(
                "{} {}",
                t::settings_find_skips_detail(),
                t::player_skip_paused_power_saver()
            )
        }
        Some(SkipFindPause::Storage) => {
            format!("{} {}", t::settings_find_skips_detail(), t::player_skip_paused_storage())
        }
        Some(SkipFindPause::Unavailable) => t::player_skip_unavailable(),
        None => t::settings_find_skips_detail(),
    }
}

/// The subtitle languages listed by name, as the Mac lists them.
const SUBTITLE_LANGUAGES: [&str; 12] =
    ["en", "ja", "es", "pt", "fr", "de", "it", "ru", "ar", "id", "ko", "zh"];

/// The codes the subtitle row offers: the common ones, and `current` after them when it names
/// none of them ("eng" is English, "pol" another).
fn subtitle_codes(current: &str) -> Vec<String> {
    let mut codes: Vec<String> = SUBTITLE_LANGUAGES.iter().map(|c| (*c).to_owned()).collect();
    let name = crate::say::language(current);
    if !current.trim().is_empty()
        && !SUBTITLE_LANGUAGES.iter().any(|c| crate::say::language(c) == name)
    {
        codes.push(current.trim().to_owned());
    }
    codes
}

/// Where `current` stands among `codes`, by the language they name.
fn subtitle_at(codes: &[String], current: &str) -> u32 {
    let name = crate::say::language(current.trim());
    codes.iter().position(|c| crate::say::language(c) == name).unwrap_or(0) as u32
}

/// A pane's title, from the catalogue.
pub fn pane_title(name: &str) -> String {
    match name {
        "general" => t::settings_group_general(),
        "playback" => t::settings_group_playback(),
        "reading" => t::settings_group_reading(),
        "downloads" => t::downloads_title(),
        "notifications" => t::settings_group_notifications(),
        "sources" => t::sources_title(),
        "accounts" => t::accounts_title(),
        "devices" => t::devices_title(),
        "profiles" => t::profiles_title(),
        "hidden" => t::settings_hidden_titles(),
        "integrations" => t::settings_group_integrations(),
        "advanced" => t::settings_group_advanced(),
        "about" => t::about_title(),
        _ => t::settings_title(),
    }
}

/// The Settings destination.
pub struct SettingsPage {
    pub page: adw::NavigationPage,
    inner: Rc<Inner>,
}

/// A row on screen, and how it shows a new value without answering itself.
struct Shown {
    key: SettingKey,
    update: Box<dyn Fn(&SettingRow)>,
}

struct Inner {
    ctx: Rc<Ctx>,
    split: adw::NavigationSplitView,
    list: gtk::ListBox,
    content: adw::NavigationPage,
    rows: RefCell<Vec<Shown>>,
    /// Set while rows take the engine's values, so a row does not send what it was told.
    quiet: Cell<bool>,
    pane: RefCell<&'static str>,
    built: RefCell<Option<&'static str>>,
    /// The preview column on the pane's end, while the pane has one.
    aside: RefCell<Option<gtk::Box>>,
    topic: Cell<Topic>,
    /// The buttons that open a row's preview on a page of its own, hidden while the column
    /// shows it.
    openers: RefCell<Vec<gtk::Button>>,
    /// Shows the proxy check's verdict again, while Sources is on screen.
    guard: RefCell<Option<Rc<dyn Fn()>>>,
    /// Shows the update check's word again, while a pane with it is on screen.
    update: RefCell<Option<Rc<dyn Fn()>>>,
}

pub fn build(ctx: &Rc<Ctx>) -> SettingsPage {
    let list = gtk::ListBox::new();
    list.add_css_class("navigation-sidebar");
    for pane in &PANES {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        line.append(&gtk::Image::from_icon_name(pane.icon));
        let label = gtk::Label::new(Some(&pane_title(pane.name)));
        label.set_xalign(0.0);
        line.append(&label);
        let row = gtk::ListBoxRow::builder().child(&line).build();
        row.set_widget_name(pane.name);
        if pane.name == "reading" {
            row.set_visible(crate::reading::available(&ctx.hub));
            ctx.hub.listen({
                let (row, hub) = (row.downgrade(), Rc::downgrade(&ctx.hub));
                move |event| {
                    if matches!(event, Event::Medium(_))
                        && let (Some(row), Some(hub)) = (row.upgrade(), hub.upgrade())
                    {
                        row.set_visible(crate::reading::available(&hub));
                    }
                }
            });
        }
        list.append(&row);
    }
    let header = adw::HeaderBar::new();
    header.pack_start(&widgets::sidebar_button(&ctx.split));
    header.pack_start(&crate::window::tv_session_button(ctx));
    header.pack_end(&crate::tv::button::cast_button(ctx));
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&list)
        .build();
    let sidebar = widgets::page(&t::settings_title(), &header, &scroll);

    let content =
        adw::NavigationPage::builder().title(pane_title("general")).tag("pane").build();
    let split = adw::NavigationSplitView::builder()
        .sidebar(&sidebar)
        .content(&content)
        .min_sidebar_width(220.0)
        .max_sidebar_width(220.0)
        .show_content(true)
        .build();

    let inner = Rc::new(Inner {
        ctx: Rc::clone(ctx),
        split: split.clone(),
        list: list.clone(),
        content,
        rows: RefCell::default(),
        quiet: Cell::new(false),
        pane: RefCell::new("general"),
        built: RefCell::default(),
        aside: RefCell::default(),
        topic: Cell::new(Topic::Pane("general")),
        openers: RefCell::default(),
        guard: RefCell::default(),
        update: RefCell::default(),
    });
    list.connect_row_selected({
        let inner = Rc::downgrade(&inner);
        move |_, row| {
            let (Some(inner), Some(row)) = (inner.upgrade(), row) else { return };
            let name = row.widget_name();
            if let Some(pane) = PANES.iter().find(|p| p.name == name) {
                inner.show(pane.name);
            }
        }
    });
    list.connect_row_activated({
        let split = split.clone();
        move |_, _| split.set_show_content(true)
    });
    ctx.on_size({
        let inner = Rc::downgrade(&inner);
        move |size| {
            let Some(inner) = inner.upgrade() else { return };
            let narrow = size == Size::Narrow;
            inner.split.set_collapsed(narrow);
            if narrow {
                inner.list.set_selection_mode(gtk::SelectionMode::None);
                inner.split.set_show_content(false);
            } else {
                inner.list.set_selection_mode(gtk::SelectionMode::Single);
                let pane = *inner.pane.borrow();
                inner.select_row(pane);
            }
        }
    });
    ctx.hub.listen({
        let inner = Rc::downgrade(&inner);
        move |event| {
            if let Some(inner) = inner.upgrade() {
                inner.heard(event);
            }
        }
    });
    // The app's own update moves on between the engine's words: the row follows it.
    ctx.updater.on_change({
        let inner = Rc::downgrade(&inner);
        move || {
            let shown = inner.upgrade().and_then(|inner| inner.update.borrow().clone());
            if let Some(shown) = shown {
                shown();
            }
        }
    });
    inner.show("general");
    inner.select_row("general");

    let page = adw::NavigationPage::builder().title(t::settings_title()).child(&split).build();
    SettingsPage { page, inner }
}

impl SettingsPage {
    /// Settings on `pane`: "accounts" from the sidebar's account row.
    pub fn select(&self, pane: &str) {
        let Some(pane) = PANES.iter().find(|p| p.name == pane) else { return };
        self.inner.show(pane.name);
        self.inner.select_row(pane.name);
        self.inner.split.set_show_content(true);
    }
}

impl SettingsPage {
    /// Upscaling on its own page.
    pub fn upscaling(&self) {
        self.inner.push_upscaling();
    }
}

impl Inner {
    fn select_row(&self, name: &str) {
        if self.split.is_collapsed() {
            return;
        }
        let mut child = self.list.first_child();
        while let Some(widget) = child {
            if let Some(row) = widget.downcast_ref::<gtk::ListBoxRow>()
                && row.widget_name() == name
            {
                self.list.select_row(Some(row));
            }
            child = widget.next_sibling();
        }
    }

    fn heard(self: &Rc<Self>, event: &Event) {
        match event {
            Event::Settings(view) => {
                self.quiet.set(true);
                for shown in self.rows.borrow().iter() {
                    if let Some(row) =
                        view.rows.iter().chain(&view.native_rows).find(|r| r.key == shown.key)
                    {
                        (shown.update)(row);
                    }
                }
                self.quiet.set(false);
                self.refresh_aside();
                if self.built.borrow().is_none() {
                    let pane = *self.pane.borrow();
                    self.show(pane);
                }
            }
            Event::Update(_) | Event::Connectivity { .. }
                if *self.pane.borrow() != "accounts" =>
            {
                let shown = self.update.borrow().clone();
                if let Some(shown) = shown {
                    shown();
                }
            }
            Event::TorrentProxy(_) => {
                let shown = self.guard.borrow().clone();
                if let Some(shown) = shown {
                    shown();
                }
            }
            Event::SyncStatus(_) | Event::Profiles(_)
                if matches!(*self.pane.borrow(), "devices" | "profiles") =>
            {
                let pane = *self.pane.borrow();
                self.built.replace(None);
                self.show(pane);
            }
            // A sync note's title came in.
            Event::Cards(cards)
                if *self.pane.borrow() == "devices"
                    && crate::sync::devices::waits_for(cards) =>
            {
                let pane = *self.pane.borrow();
                self.built.replace(None);
                self.show(pane);
            }
            Event::Sync(_)
            | Event::Authorize { .. }
            | Event::DeviceCode(_)
            | Event::JobDone(_)
            | Event::Connectivity { .. }
                if *self.pane.borrow() == "accounts" =>
            {
                self.built.replace(None);
                self.show("accounts");
            }
            _ => {}
        }
    }

    fn show(self: &Rc<Self>, name: &'static str) {
        self.pane.replace(name);
        if *self.built.borrow() == Some(name) {
            return;
        }
        let Some(pane) = PANES.iter().find(|p| p.name == name) else { return };
        self.rows.borrow_mut().clear();
        self.openers.borrow_mut().clear();
        self.guard.replace(None);
        self.update.replace(None);
        self.topic.set(Topic::Pane(name));
        let page = adw::PreferencesPage::new();
        match name {
            "accounts" => self.accounts(&page),
            "devices" => crate::sync::devices::fill(&self.ctx, &page),
            "profiles" => crate::sync::profiles::fill(&self.ctx, &page),
            "hidden" => hidden_pane(&self.ctx, &page),
            "about" => {
                about_pane(&page);
                let group = adw::PreferencesGroup::builder().title(t::updates_title()).build();
                self.update_rows(&group);
                page.add(&group);
            }
            "general" => page.add(&self.language_group()),
            "reading" => {
                page.add(&crate::reading::medium::settings_group(&self.ctx));
                page.add(&crate::reading::reader_defaults_group(&self.ctx));
            }
            // The TVs paired for Play on TV moved to Devices; whether it lists TVs with
            // Chromecast built in stays with the integrations.
            "integrations" => {
                let cast_tvs = self.ctx.hub.known.borrow().setting(K::CastTvs);
                if let Some(row) = cast_tvs {
                    let group = adw::PreferencesGroup::builder().title(t::tv_play_on()).build();
                    group.add(&self.row(&row));
                    page.add(&group);
                }
            }
            _ => {}
        }
        let known = self.ctx.hub.known.borrow();
        let ready = known.settings.is_some();
        for (title, keys) in pane.groups {
            if name == "sources" && *title == Group::Torrents {
                if let Some(group) = self.torrents_group(&known) {
                    page.add(&group);
                }
                continue;
            }
            let mut group = adw::PreferencesGroup::builder().title(title.title()).build();
            if *title == Group::Seeding {
                // Seeding only says anything once torrents are on.
                let on = known.setting(K::Torrents).is_some_and(|r| catalog::is_on(&r));
                group.set_visible(on);
                group.set_description(Some(t::settings_seeding_open_only().as_str()));
                self.keep(K::Torrents, {
                    let group = group.clone();
                    move |row| group.set_visible(catalog::is_on(row))
                });
            }
            let mut any = false;
            let mut added = Vec::new();
            for key in *keys {
                let Some(row) = known.setting(*key) else { continue };
                let widget = self.row(&row);
                group.add(&widget);
                added.push((*key, widget));
                any = true;
            }
            if *title == Group::Controller {
                self.controller_rows(&group, &added);
                any = true;
            }
            // A row that only means something while its switch is on follows that switch.
            if let Some((parent, _)) = added.first()
                && let Some(children) = follows(*parent)
            {
                let children: Vec<gtk::Widget> = added
                    .iter()
                    .filter(|(key, _)| children.contains(key))
                    .map(|(_, widget)| widget.clone())
                    .collect();
                let hint = follows_hint(*parent);
                let on = known.setting(*parent).is_some_and(|r| catalog::is_on(&r));
                for child in &children {
                    follow_switch(child, on, hint.as_deref());
                }
                self.keep(*parent, move |row| {
                    for child in &children {
                        follow_switch(child, catalog::is_on(row), hint.as_deref());
                    }
                });
            }
            if *title == Group::Discord
                && known.settings.as_ref().is_some_and(|v| !v.presence_available)
            {
                // A build without the presence has nothing to switch on.
                continue;
            }
            if *title == Group::Updates {
                // Flatpak updates the app: no switch for a check of its own, and nothing to
                // check now.
                if crate::updates::flatpak() {
                    group = adw::PreferencesGroup::builder().title(title.title()).build();
                }
                self.update_rows(&group);
                any = true;
            }
            if name == "playback" && *title == Group::Player {
                group.add(&self.clear_skips_row());
                any = true;
            }
            if name == "downloads" && *title == Group::Files {
                group.add(&self.close_choice());
                any = true;
            }
            if *title == Group::Subtitles && any {
                group.add(&subtitle_preview());
                let reset = adw::ButtonRow::builder().title(t::settings_subs_reset()).build();
                reset.connect_activated({
                    let ctx = Rc::clone(&self.ctx);
                    move |_| {
                        let before = ctx
                            .hub
                            .known
                            .borrow()
                            .settings
                            .as_ref()
                            .and_then(|s| s.subtitle_style.clone());
                        ctx.hub.known.borrow_mut().style_before_reset = before;
                        ctx.hub.send(Command::ResetSubtitleStyle);
                    }
                });
                group.add(&reset);
            }
            if *title == Group::Crashes {
                group.set_description(Some(t::settings_crash_save_detail().as_str()));
                group.add(
                    &adw::ButtonRow::builder()
                        .title(t::about_report_bug())
                        .action_name("win.report-bug")
                        .build(),
                );
            }
            if any {
                page.add(&group);
            }
            if name == "playback" && *title == Group::Player {
                page.add(&self.room_group());
            }
        }
        if name == "sources" {
            let come_from = adw::PreferencesGroup::builder()
                .description(t::settings_sources_come_from())
                .build();
            page.add(&come_from);
        }
        let has_aside = preview::content(Topic::Pane(name), &known).is_some();
        drop(known);
        let header = adw::HeaderBar::new();
        crate::private::badge_on(&header);
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&self.with_aside(&page, has_aside)));
        self.content.set_child(Some(&view));
        self.content.set_title(&pane_title(pane.name));
        if ready || pane.groups.is_empty() {
            self.built.replace(Some(name));
        } else {
            self.built.replace(None);
        }
    }

    /// The controller group's own rows: swapping A and B once a controller has been seen, and
    /// which controller is in use.
    fn controller_rows(
        self: &Rc<Self>,
        group: &adw::PreferencesGroup,
        added: &[(SettingKey, gtk::Widget)],
    ) {
        let seen = self.ctx.prefs.controller_seen();
        for (key, widget) in added {
            if *key == K::SwapFaceButtons {
                widget.set_visible(seen);
            }
        }
        let device = self.ctx.controller_device.borrow().clone();
        let row = adw::ActionRow::builder()
            .title(t::settings_controller_device())
            .subtitle(match &device {
                // The controller's own name, and the library that reads it.
                Some(name) => format!("{name} · libmanette"), // i18n-skip
                None => t::settings_controller_none(),
            })
            .build();
        row.set_subtitle_selectable(false);
        group.add(&row);
    }

    /// The row for one setting, and where the preview column follows it.
    fn row(self: &Rc<Self>, row: &SettingRow) -> gtk::Widget {
        let widget = self.row_for(row);
        if let Some(topic) = preview::topic_of(row.key) {
            let focus = gtk::EventControllerFocus::new();
            let inner = Rc::downgrade(self);
            focus.connect_enter(move |_| {
                if let Some(inner) = inner.upgrade() {
                    inner.follow(topic);
                }
            });
            widget.add_controller(focus);
            let click = gtk::GestureClick::new();
            click.set_propagation_phase(gtk::PropagationPhase::Capture);
            let inner = Rc::downgrade(self);
            click.connect_pressed(move |_, _, _, _| {
                if let Some(inner) = inner.upgrade() {
                    inner.follow(topic);
                }
            });
            widget.add_controller(click);
        }
        if row.key == K::Upscaling
            && let Some(line) = widget.downcast_ref::<adw::ComboRow>()
        {
            let open = gtk::Button::from_icon_name("go-next-symbolic");
            open.add_css_class("flat");
            open.set_valign(gtk::Align::Center);
            open.set_tooltip_text(Some(&t::settings_preview()));
            let inner = Rc::downgrade(self);
            open.connect_clicked(move |_| {
                if let Some(inner) = inner.upgrade() {
                    inner.push_upscaling();
                }
            });
            line.add_suffix(&open);
            self.openers.borrow_mut().push(open);
        }
        widget
    }

    /// Watch together: your name in rooms, Hide chat in rooms, and the relays new rooms use.
    /// The group's description is the name's privacy line (room name board, Linux).
    fn room_group(self: &Rc<Self>) -> adw::PreferencesGroup {
        let group = adw::PreferencesGroup::builder()
            .title(t::room_settings_group())
            .description(t::room_name_line())
            .build();
        group.add(&crate::room::naming::settings_row(&self.ctx));
        group.add(&self.hide_chat_row());
        group.add(&super::relays::row(&self.ctx));
        group
    }

    /// Hide chat in rooms: this device stops showing chat and reactions over the video. The
    /// room keeps it too, for the room this device is in.
    fn hide_chat_row(self: &Rc<Self>) -> adw::SwitchRow {
        let row = adw::SwitchRow::builder()
            .title(t::room_settings_hide_chat())
            .subtitle(t::room_settings_hide_chat_line())
            .active(self.ctx.prefs.hide_chat())
            .build();
        let ctx = Rc::downgrade(&self.ctx);
        row.connect_active_notify({
            let ctx = ctx.clone();
            move |row| {
                if let Some(ctx) = ctx.upgrade() {
                    ctx.prefs.set_hide_chat(row.is_active());
                    ctx.hub.send(kaeri_model::command::Command::Room(
                        kaeri_model::room::RoomCommand::HideChat { hidden: row.is_active() },
                    ));
                }
            }
        });
        // Read again each time the pane is shown, in case it changed elsewhere.
        row.connect_map(move |row| {
            if let Some(ctx) = ctx.upgrade()
                && row.is_active() != ctx.prefs.hide_chat()
            {
                row.set_active(ctx.prefs.hide_chat());
            }
        });
        row
    }

    /// Clear skip times you marked: the engine answers with a notice of how many it forgot.
    fn clear_skips_row(self: &Rc<Self>) -> adw::ActionRow {
        let row = adw::ActionRow::builder().title(t::settings_clear_skips()).build();
        let clear = gtk::Button::with_label(&t::player_skip_clear());
        clear.set_valign(gtk::Align::Center);
        let ctx = Rc::downgrade(&self.ctx);
        clear.connect_clicked(move |_| {
            if let Some(ctx) = ctx.upgrade() {
                ctx.hub.send(Command::ClearSkipMarks);
            }
        });
        row.add_suffix(&clear);
        row
    }

    /// The row for one setting, by the kind of value it takes.
    fn row_for(self: &Rc<Self>, row: &SettingRow) -> gtk::Widget {
        let key = row.key;
        // In General, under Titles, the row says which language.
        let title =
            if key == K::Titles { t::settings_title_language() } else { catalog::label(key) };
        let overridden = self
            .ctx
            .hub
            .known
            .borrow()
            .settings
            .as_ref()
            .and_then(|v| v.overridden.iter().find(|o| o.key == key).map(|o| o.shows));
        let subtitle = overridden.map(|n| t::settings_overridden(n as i64)).or_else(|| {
            // The footnote: what trailers are, and when they do not play.
            match key {
                K::Trailers => Some(t::settings_note_trailers_linux()),
                K::FindSkipTimes => Some(find_skips_line(self.find_paused())),
                K::AskWasOpening => Some(t::settings_ask_was_opening_detail()),
                K::ShareSkipTimes => Some(t::settings_share_skips_detail()),
                K::CastTvs => Some(t::settings_note_cast_tvs_computer()),
                K::ShowVolumes => Some(t::settings_show_volumes_note()),
                K::PreloadMetered => Some(preload_line(
                    self.ctx
                        .hub
                        .known
                        .borrow()
                        .setting(K::Torrents)
                        .is_some_and(|r| catalog::is_on(&r)),
                )),
                K::TorrentsWhileCasting => {
                    Some(t::settings_note_torrents_while_casting_computer())
                }
                K::UdpTrackersWithProxy => Some(t::torrents_proxy_udp_trackers_detail()),
                _ => None,
            }
        });

        if !catalog::editable(row) {
            let line = adw::ActionRow::builder().title(&title).build();
            let value = widgets::haze(&catalog::display(row), "");
            value.set_valign(gtk::Align::Center);
            line.add_suffix(&value);
            self.keep(key, {
                let value = value.clone();
                move |row| value.set_label(&catalog::display(row))
            });
            return line.upcast();
        }

        if catalog::is_switch(key) {
            let line =
                adw::SwitchRow::builder().title(&title).active(catalog::is_on(row)).build();
            if let Some(subtitle) = &subtitle {
                line.set_subtitle(subtitle);
            }
            line.connect_active_notify({
                let inner = Rc::downgrade(self);
                move |line| {
                    let Some(inner) = inner.upgrade() else { return };
                    inner.set(key, SettingValue::Bool(line.is_active()));
                }
            });
            self.keep(key, {
                let line = line.clone();
                let hub = Rc::downgrade(&self.ctx.hub);
                move |row| {
                    line.set_active(catalog::is_on(row));
                    // Why finding skip times is paused changes with the device, not the row.
                    if key == K::FindSkipTimes
                        && let Some(hub) = hub.upgrade()
                    {
                        let paused = hub
                            .known
                            .borrow()
                            .settings
                            .as_ref()
                            .and_then(|v| v.skip_find_paused);
                        line.set_subtitle(&find_skips_line(paused));
                    }
                }
            });
            if key == K::PreloadMetered && overridden.is_none() {
                // The torrent sentence joins the line while torrent playback is on.
                self.keep(K::Torrents, {
                    let line = line.clone();
                    move |row| line.set_subtitle(&preload_line(catalog::is_on(row)))
                });
            }
            return line.upcast();
        }

        let choices = catalog::choices(key);
        if !choices.is_empty() {
            let labels: Vec<String> = choices.iter().map(catalog::Choice::label).collect();
            let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
            let line = adw::ComboRow::builder()
                .title(&title)
                .model(&gtk::StringList::new(&refs))
                .build();
            if let Some(subtitle) = &subtitle {
                line.set_subtitle(subtitle);
            }
            // A value none of the choices says, which another device can save, selects none
            // rather than leaving the first or the last one standing.
            let stands = |row: &SettingRow| {
                catalog::current(row).map_or(gtk::INVALID_LIST_POSITION, |at| at as u32)
            };
            line.set_selected(stands(row));
            line.connect_selected_notify({
                let inner = Rc::downgrade(self);
                move |line| {
                    let Some(inner) = inner.upgrade() else { return };
                    if let Some(choice) = choices.get(line.selected() as usize) {
                        inner.set(key, choice.value.clone());
                    }
                }
            });
            self.keep(key, {
                let line = line.clone();
                move |row| {
                    if line.selected() != stands(row) {
                        line.set_selected(stands(row));
                    }
                }
            });
            return line.upcast();
        }

        if let Some(text) = catalog::typed(row) {
            if key == K::DownloadDir {
                return self.folder_row(&title, text);
            }
            if key == K::Subtitles {
                return self.subtitles_row(&title, text);
            }
            // The feed's password is typed hidden, and never shown back.
            let line: adw::EntryRow = if key == K::OpdsPassword {
                adw::PasswordEntryRow::builder()
                    .title(&title)
                    .show_apply_button(true)
                    .build()
                    .upcast()
            } else {
                adw::EntryRow::builder()
                    .title(&title)
                    .text(text)
                    .show_apply_button(true)
                    .build()
            };
            line.connect_apply({
                let inner = Rc::downgrade(self);
                move |line| {
                    if let Some(inner) = inner.upgrade() {
                        inner.set(key, SettingValue::Str(line.text().trim().to_owned()));
                    }
                }
            });
            self.keep(key, {
                let line = line.clone();
                move |row| {
                    if let Some(text) = catalog::typed(row)
                        && line.text() != text
                    {
                        line.set_text(text);
                    }
                }
            });
            return line.upcast();
        }

        // A ladder this app has no list of values for: back and forward along it.
        let line = adw::ActionRow::builder().title(&title).build();
        let value = widgets::haze(&catalog::display(row), "");
        value.set_valign(gtk::Align::Center);
        line.add_suffix(&value);
        for (icon, delta, tip) in [
            ("go-previous-symbolic", -1, t::settings_previous_value()), // i18n-skip
            ("go-next-symbolic", 1, t::settings_next_value()),          // i18n-skip
        ] {
            let button = gtk::Button::from_icon_name(icon);
            button.add_css_class("flat");
            button.set_valign(gtk::Align::Center);
            button.set_tooltip_text(Some(&tip));
            let hub = Rc::downgrade(&self.ctx.hub);
            button.connect_clicked(move |_| {
                if let Some(hub) = hub.upgrade() {
                    hub.send(Command::StepSetting { key, delta });
                }
            });
            line.add_suffix(&button);
        }
        if let SettingChange::Steps { .. } = row.change {
            self.keep(key, {
                let value = value.clone();
                move |row| value.set_label(&catalog::display(row))
            });
        }
        line.upcast()
    }

    /// The app's own language: following the system, or one the build ships. The choice is
    /// written to the config file's `language` key, which the terminal app reads too, and applies
    /// from the next start.
    fn language_group(self: &Rc<Self>) -> adw::PreferencesGroup {
        let group = adw::PreferencesGroup::new();
        let languages = kaeri_i18n::languages();
        let draft = t::language_draft_label();
        let mut names = vec![t::language_follow_system()];
        names.extend(languages.iter().map(|l| {
            if l.draft { format!("{} · {draft}", l.name) } else { l.name.to_owned() } // i18n-skip
        }));
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let saved = self.ctx.prefs.language();
        let at = saved
            .as_deref()
            .and_then(|tag| languages.iter().position(|l| l.tag.eq_ignore_ascii_case(tag)))
            .map_or(0, |i| i + 1);
        let line = adw::ComboRow::builder()
            .title(t::settings_language())
            .model(&gtk::StringList::new(&names))
            .selected(at as u32)
            .build();
        // The flag of each name, beside it in the closed row and in the list. The terminal shows
        // none. Following the system has no flag.
        let flags: HashMap<String, &'static str> = languages
            .iter()
            .zip(names.iter().skip(1))
            .filter_map(|(l, name)| Some(((*name).to_owned(), l.flag?)))
            .collect();
        line.set_factory(Some(&flagged_names(flags)));
        // The note under the row: that a draft may be wrong, and that a restart applies a change.
        let note = {
            let languages = languages.clone();
            move |at: u32, changed: bool| {
                let draft = at
                    .checked_sub(1)
                    .and_then(|i| languages.get(i as usize))
                    .is_some_and(|l| l.draft);
                let mut lines = Vec::new();
                if draft {
                    lines.push(t::language_draft_note());
                }
                if changed {
                    lines.push(t::language_restart_note());
                }
                lines.join("\n")
            }
        };
        line.set_subtitle(&note(at as u32, false));
        let ctx = Rc::downgrade(&self.ctx);
        line.connect_selected_notify(move |line| {
            let Some(ctx) = ctx.upgrade() else { return };
            let at = line.selected();
            let tag = match at.checked_sub(1).and_then(|i| languages.get(i as usize)) {
                Some(language) => language.tag,
                None => "system", // i18n-skip
            };
            if ctx.prefs.set_language(tag) {
                line.set_subtitle(&note(at, true));
            }
        });
        group.add(&line);
        group
    }

    /// The subtitle language: the common ones by name, and one typed in the file beside them.
    fn subtitles_row(self: &Rc<Self>, title: &str, code: &str) -> gtk::Widget {
        let codes = Rc::new(RefCell::new(subtitle_codes(code)));
        let names = gtk::StringList::new(&[]);
        for code in codes.borrow().iter() {
            names.append(&crate::say::language(code));
        }
        let line = adw::ComboRow::builder().title(title).model(&names).build();
        line.set_selected(subtitle_at(&codes.borrow(), code));
        line.connect_selected_notify({
            let (inner, codes) = (Rc::downgrade(self), Rc::clone(&codes));
            move |line| {
                let Some(inner) = inner.upgrade() else { return };
                if let Some(code) = codes.borrow().get(line.selected() as usize) {
                    inner.set(K::Subtitles, SettingValue::Str(code.clone()));
                }
            }
        });
        self.keep(K::Subtitles, {
            let line = line.clone();
            move |row| {
                let Some(code) = catalog::typed(row) else { return };
                let wanted = subtitle_codes(code);
                if *codes.borrow() != wanted {
                    let shown: Vec<String> =
                        wanted.iter().map(|c| crate::say::language(c)).collect();
                    let shown: Vec<&str> = shown.iter().map(String::as_str).collect();
                    names.splice(0, names.n_items(), &shown);
                    codes.replace(wanted);
                }
                let at = subtitle_at(&codes.borrow(), code);
                if line.selected() != at {
                    line.set_selected(at);
                }
            }
        });
        line.upcast()
    }

    /// The download folder, picked through the file chooser portal.
    fn folder_row(self: &Rc<Self>, title: &str, path: &str) -> gtk::Widget {
        let line = adw::ActionRow::builder().title(title).subtitle(path).build();
        line.add_css_class("property");
        let choose = gtk::Button::with_label(&t::settings_choose());
        choose.set_valign(gtk::Align::Center);
        let inner = Rc::downgrade(self);
        choose.connect_clicked(move |_| {
            let Some(inner) = inner.upgrade() else { return };
            let dialog =
                gtk::FileDialog::builder().title(t::downloads_folder()).modal(true).build();
            let weak = Rc::downgrade(&inner);
            dialog.select_folder(
                Some(&inner.ctx.window),
                gio::Cancellable::NONE,
                move |picked| {
                    let (Some(inner), Ok(folder)) = (weak.upgrade(), picked) else { return };
                    if let Some(path) = folder.path() {
                        inner.set(
                            K::DownloadDir,
                            SettingValue::Str(path.to_string_lossy().into_owned()),
                        );
                    }
                },
            );
        });
        line.add_suffix(&choose);
        self.keep(K::DownloadDir, {
            let line = line.clone();
            move |row| line.set_subtitle(catalog::typed(row).unwrap_or(&row.value))
        });
        line.upcast()
    }

    /// What closing the window while downloads run does: this app's own, kept beside the
    /// window's size.
    fn close_choice(&self) -> adw::ComboRow {
        let labels: Vec<String> = CloseChoice::ALL.iter().map(|c| c.label()).collect();
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let line = adw::ComboRow::builder()
            .title(t::downloads_background_title())
            .model(&gtk::StringList::new(&labels))
            .build();
        let kept = |prefs: &crate::prefs::Prefs| {
            let now = prefs.close_choice();
            CloseChoice::ALL.iter().position(|c| *c == now).unwrap_or(0) as u32
        };
        line.set_selected(kept(&self.ctx.prefs));
        let prefs = Rc::clone(&self.ctx.prefs);
        line.connect_selected_notify(move |line| {
            if let Some(choice) = CloseChoice::ALL.get(line.selected() as usize)
                && prefs.close_choice() != *choice
            {
                prefs.set_close_choice(*choice);
            }
        });
        // The close dialog's Don't ask again sets it too: read again each time the pane is shown.
        let prefs = Rc::clone(&self.ctx.prefs);
        line.connect_map(move |line| {
            if line.selected() != kept(&prefs) {
                line.set_selected(kept(&prefs));
            }
        });
        line
    }

    /// `page` with the preview column on its end, shown while the content is 800 wide or more:
    /// 1280 and wider for the window.
    fn with_aside(&self, page: &adw::PreferencesPage, has_aside: bool) -> gtk::Widget {
        self.aside.replace(None);
        if !has_aside {
            return page.clone().upcast();
        }
        let aside = gtk::Box::new(gtk::Orientation::Vertical, 0);
        aside.add_css_class("settings-preview");
        aside.set_size_request(280, -1);
        aside.set_valign(gtk::Align::Start);
        aside.set_margin_top(24);
        aside.set_margin_end(24);
        aside.set_visible(false);
        page.set_hexpand(true);
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        line.append(page);
        // The clamp keeps the frames' own width from widening the column.
        line.append(&adw::Clamp::builder().maximum_size(320).child(&aside).build());
        let bin = adw::BreakpointBin::new();
        bin.set_size_request(280, 240);
        bin.set_child(Some(&line));
        let wide = adw::Breakpoint::new(
            adw::BreakpointCondition::parse("min-width: 800sp").expect("a condition"),
        );
        wide.add_setter(&aside, "visible", Some(&true.to_value()));
        for open in self.openers.borrow().iter() {
            wide.add_setter(open, "visible", Some(&false.to_value()));
        }
        bin.add_breakpoint(wide);
        self.aside.replace(Some(aside));
        self.refresh_aside();
        bin.upcast()
    }

    /// The column on `topic`, when a row with an effect of its own is chosen.
    fn follow(&self, topic: Topic) {
        if self.topic.get() != topic {
            self.topic.set(topic);
            self.refresh_aside();
        }
    }

    fn refresh_aside(&self) {
        let Some(aside) = self.aside.borrow().clone() else { return };
        while let Some(child) = aside.first_child() {
            aside.remove(&child);
        }
        if let Some(content) = preview::content(self.topic.get(), &self.ctx.hub.known.borrow())
        {
            aside.append(&content);
        }
    }

    /// Upscaling on a page of its own, for windows too small for the column: the frame over
    /// the modes to pick from.
    fn push_upscaling(self: &Rc<Self>) {
        let Some(nav) = self.ctx.nav() else { return };
        let column = gtk::Box::new(gtk::Orientation::Vertical, 18);
        let shown = gtk::Box::new(gtk::Orientation::Vertical, 0);
        column.append(&shown);
        let list = widgets::boxed_list();
        column.append(&list);
        let mut checks = Vec::new();
        let mut group: Option<gtk::CheckButton> = None;
        // Set while the checks take the engine's value, so a check does not send it back.
        let quiet = Rc::new(Cell::new(false));
        for choice in catalog::choices(K::Upscaling) {
            let check = gtk::CheckButton::new();
            check.set_group(group.as_ref());
            group.get_or_insert_with(|| check.clone());
            let line = adw::ActionRow::builder()
                .title(choice.label())
                .activatable_widget(&check)
                .build();
            line.add_prefix(&check);
            list.append(&line);
            let hub = Rc::downgrade(&self.ctx.hub);
            let value = choice.value.clone();
            let still = Rc::clone(&quiet);
            check.connect_toggled(move |check| {
                if check.is_active()
                    && !still.get()
                    && let Some(hub) = hub.upgrade()
                {
                    hub.send(Command::SetSetting { key: K::Upscaling, value: value.clone() });
                }
            });
            checks.push(check);
        }
        let header = adw::HeaderBar::new();
        let page =
            widgets::page(&t::player_upscaling(), &header, &widgets::column_page(&column, 640));
        let fill = {
            let hub = Rc::downgrade(&self.ctx.hub);
            let shown = shown.downgrade();
            move || {
                let (Some(hub), Some(shown)) = (hub.upgrade(), shown.upgrade()) else { return };
                let row = hub.known.borrow().setting(K::Upscaling);
                let value = row.as_ref().map(|r| r.value.clone()).unwrap_or_default();
                while let Some(child) = shown.first_child() {
                    shown.remove(&child);
                }
                shown.append(&preview::upscaling(&value));
                if let Some(at) = row.as_ref().and_then(catalog::current)
                    && let Some(check) = checks.get(at)
                    && !check.is_active()
                {
                    quiet.set(true);
                    check.set_active(true);
                    quiet.set(false);
                }
            }
        };
        fill();
        let listening = self.ctx.hub.listen(move |event| {
            if matches!(event, Event::Settings(_)) {
                fill();
            }
        });
        let hub = Rc::downgrade(&self.ctx.hub);
        page.connect_destroy(move |_| {
            if let Some(hub) = hub.upgrade() {
                hub.forget(listening);
            }
        });
        nav.push(&page);
    }

    /// Why finding skip times from the audio is paused, as the engine last said.
    fn find_paused(&self) -> Option<SkipFindPause> {
        self.ctx.hub.known.borrow().settings.as_ref().and_then(|v| v.skip_find_paused)
    }

    fn keep(&self, key: SettingKey, update: impl Fn(&SettingRow) + 'static) {
        self.rows.borrow_mut().push(Shown { key, update: Box::new(update) });
    }

    fn set(&self, key: SettingKey, value: SettingValue) {
        if !self.quiet.get() {
            self.ctx.hub.send(Command::SetSetting { key, value });
        }
    }

    /// Torrents: the switch, the optional proxy and, once torrents are on, how they connect, the
    /// proxy's last check and whether a cast plays them. Turning the proxy on opens the form
    /// that checks it first.
    fn torrents_group(self: &Rc<Self>, known: &Known) -> Option<adw::PreferencesGroup> {
        let row = known.setting(K::Torrents)?;
        let on = catalog::is_on(&row);
        let torrent = known.settings.as_ref().map(|v| (*v.torrent).clone()).unwrap_or_default();
        let note = |on: bool, proxy: Option<&ProxyView>| {
            if on { torrents::on_note(proxy) } else { torrents::off_note() }
        };
        let group = adw::PreferencesGroup::builder()
            .title(t::torrents_title())
            .description(note(on, torrent.proxy.as_ref()))
            .build();
        group.add(&self.row(&row));
        let mut while_on: Vec<gtk::Widget> = Vec::new();

        // Route torrent traffic through a proxy: on opens the form, off removes the proxy.
        let route = adw::SwitchRow::builder()
            .title(t::torrents_proxy_route())
            .subtitle(t::torrents_proxy_route_detail())
            .active(torrent.proxy.is_some())
            .build();
        let edit = gtk::Button::with_label(&t::settings_edit_proxy());
        edit.set_valign(gtk::Align::Center);
        edit.set_visible(torrent.proxy.is_some());
        edit.connect_clicked({
            let inner = Rc::downgrade(self);
            move |_| {
                if let Some(inner) = inner.upgrade() {
                    torrents::edit_proxy(&inner.ctx);
                }
            }
        });
        route.add_suffix(&edit);
        route.connect_active_notify({
            let inner = Rc::downgrade(self);
            move |route| {
                let Some(inner) = inner.upgrade() else { return };
                if inner.quiet.get() {
                    return;
                }
                let has_proxy = torrents::current(&inner.ctx).proxy.is_some();
                if route.is_active() == has_proxy {
                    return;
                }
                if route.is_active() {
                    // The switch stays off until the proxy passes its check and is saved.
                    let put_back = {
                        let (inner, route) = (Rc::downgrade(&inner), route.clone());
                        move || {
                            let Some(inner) = inner.upgrade() else { return };
                            inner.quiet.set(true);
                            route.set_active(torrents::current(&inner.ctx).proxy.is_some());
                            inner.quiet.set(false);
                        }
                    };
                    inner.quiet.set(true);
                    route.set_active(false);
                    inner.quiet.set(false);
                    torrents::setup(&inner.ctx, Rc::new(put_back));
                } else {
                    inner.ctx.hub.send(Command::SetTorrentProxy { proxy: None });
                }
            }
        });
        group.add(&route);

        // The proxy check: how it went, and Check now. Only with a proxy set and torrents on.
        let check = adw::ActionRow::builder().title(t::torrents_last_check()).build();
        let glyph = gtk::Label::new(Some("\u{25CF}"));
        glyph.add_css_class("error");
        glyph.set_valign(gtk::Align::Center);
        glyph.set_accessible_role(gtk::AccessibleRole::Presentation);
        check.add_suffix(&glyph);
        let verdict = widgets::haze("", "");
        verdict.set_valign(gtk::Align::Center);
        check.add_suffix(&verdict);
        let again = gtk::Button::with_label(&t::torrents_check_now());
        again.set_valign(gtk::Align::Center);
        again.connect_clicked({
            let hub = Rc::downgrade(&self.ctx.hub);
            move |_| {
                if let Some(hub) = hub.upgrade() {
                    hub.send(Command::CheckProxy);
                }
            }
        });
        check.add_suffix(&again);
        // UDP trackers bypass the proxy, so through one they are skipped unless this lets them
        // through. Shown while a proxy is set.
        let udp = known.setting(K::UdpTrackersWithProxy).map(|row| self.row(&row));
        let shown: Rc<dyn Fn()> = Rc::new({
            let (hub, check, verdict, udp) =
                (Rc::downgrade(&self.ctx.hub), check.clone(), verdict.clone(), udp.clone());
            move || {
                let Some(hub) = hub.upgrade() else { return };
                let known = hub.known.borrow();
                let proxied =
                    known.settings.as_ref().is_some_and(|v| v.torrent.proxy.is_some());
                if let Some(udp) = &udp {
                    udp.set_visible(proxied);
                }
                let torrents_on =
                    known.setting(K::Torrents).is_some_and(|r| catalog::is_on(&r));
                let words = if proxied && torrents_on {
                    torrents::check_words(known.proxy)
                } else {
                    None
                };
                check.set_visible(words.is_some());
                let Some((note, word, failed)) = words else { return };
                check.set_subtitle(&note);
                verdict.set_label(&word);
                glyph.set_visible(failed);
            }
        });
        shown();
        self.guard.replace(Some(Rc::clone(&shown)));
        group.add(&check);
        if let Some(udp) = &udp {
            group.add(udp);
        }

        // Whether a cast plays torrents, which this computer then serves to the TV.
        if let Some(casting) = known.setting(K::TorrentsWhileCasting) {
            let widget = self.row(&casting);
            group.add(&widget);
            while_on.push(widget);
        }

        for widget in &while_on {
            widget.set_visible(on);
        }
        let sync = {
            let (group, inner, route, edit, shown) = (
                group.clone(),
                Rc::downgrade(self),
                route.clone(),
                edit.clone(),
                Rc::clone(&shown),
            );
            move |row: &SettingRow| {
                let on = catalog::is_on(row);
                for widget in &while_on {
                    widget.set_visible(on);
                }
                let Some(inner) = inner.upgrade() else { return };
                let known = inner.ctx.hub.known.borrow();
                let Some(view) = known.settings.as_ref() else { return };
                group.set_description(Some(&note(on, view.torrent.proxy.as_ref())));
                route.set_active(view.torrent.proxy.is_some());
                edit.set_visible(view.torrent.proxy.is_some());
                drop(known);
                shown();
            }
        };
        let sync = Rc::new(sync);
        self.keep(K::Torrents, {
            let sync = Rc::clone(&sync);
            move |row| sync(row)
        });
        // The proxy changes without the switch: the same rows follow it.
        self.keep(K::TorrentProxy, {
            let (inner, sync) = (Rc::downgrade(self), sync);
            move |_| {
                let Some(inner) = inner.upgrade() else { return };
                let row = inner.ctx.hub.known.borrow().setting(K::Torrents);
                if let Some(row) = row {
                    sync(&row);
                }
            }
        });
        Some(group)
    }

    /// The update check and the app's own update: where they stand, a bar while the AppImage
    /// downloads, and the step to take next, which is Check Now, Download Update, Cancel,
    /// Restart to Update or Try Again, with the release page beside it while a version is out.
    /// Under Flatpak, only what the check found: Flatpak installs it.
    fn update_rows(self: &Rc<Self>, group: &adw::PreferencesGroup) {
        let flatpak = crate::updates::flatpak();
        let row = adw::ActionRow::builder()
            .title(format!("Kaeri {}", kaeri_engine::updates::CURRENT)) // i18n-skip
            .build();
        let spinner = adw::Spinner::new();
        spinner.set_size_request(16, 16);
        spinner.set_valign(gtk::Align::Center);
        row.add_suffix(&spinner);
        group.add(&row);
        // The bar and the buttons on a row of their own, so the line above keeps its width.
        let steps = gtk::Box::new(gtk::Orientation::Vertical, 10);
        steps.set_margin_top(10);
        steps.set_margin_bottom(10);
        steps.set_margin_start(12);
        steps.set_margin_end(12);
        let bar = gtk::ProgressBar::new();
        bar.update_property(&[gtk::accessible::Property::Label(&t::updates_progress_label())]);
        steps.append(&bar);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        buttons.set_halign(gtk::Align::End);
        let view = gtk::Button::with_label(&t::updates_view_version());
        view.set_action_name(Some("win.release-page"));
        buttons.append(&view);
        let check = gtk::Button::with_label(&t::action_check_now());
        check.set_action_name(Some("win.check-updates"));
        buttons.append(&check);
        let next = gtk::Button::new();
        buttons.append(&next);
        steps.append(&buttons);
        let actions = adw::PreferencesRow::builder()
            .activatable(false)
            .selectable(false)
            .title(t::action_update())
            .child(&steps)
            .build();
        group.add(&actions);
        let shown: Rc<dyn Fn()> = Rc::new({
            let (ctx, row) = (Rc::downgrade(&self.ctx), row.clone());
            move || {
                let Some(ctx) = ctx.upgrade() else { return };
                let known = ctx.hub.known.borrow();
                let status = known.update.as_ref();
                let progress = ctx.updater.progress();
                let release = match status {
                    Some(UpdateStatus::Available { release, .. }) => Some(release),
                    _ => None,
                };
                let installs = release.is_some_and(|r| ctx.updater.installs(r));
                let checking = matches!(status, Some(UpdateStatus::Checking));
                row.set_subtitle(&crate::updates::line(
                    status,
                    &progress,
                    known.offline,
                    flatpak,
                    installs,
                ));
                let idle = progress.step == Step::Idle;
                spinner.set_visible(
                    (checking && idle)
                        || matches!(progress.step, Step::Verifying | Step::Installing),
                );
                bar.set_visible(matches!(progress.step, Step::Downloading { .. }));
                bar.set_fraction(progress.fraction().unwrap_or(0.0));
                // The one step to take next, accented when it moves the update on.
                let step = match &progress.step {
                    Step::Downloading { .. } | Step::Verifying => {
                        Some((t::action_cancel(), "win.update-cancel", false, true)) // i18n-skip
                    }
                    Step::Ready(_) => {
                        Some((t::updates_restart(), "win.update-install", true, true)) // i18n-skip
                    }
                    Step::Saved(_) => {
                        Some((t::settings_show_in_files(), "win.update-show", true, true)) // i18n-skip
                    }
                    Step::Installing => {
                        Some((t::updates_restart(), "win.update-install", true, false)) // i18n-skip
                    }
                    Step::Failed(_) => {
                        Some((t::action_try_again(), "win.update-download", false, true)) // i18n-skip
                    }
                    Step::Idle if installs => {
                        Some((t::updates_download(), "win.update-download", true, true)) // i18n-skip
                    }
                    Step::Idle => None,
                };
                next.set_visible(step.is_some());
                if let Some((label, action, accent, sensitive)) = &step {
                    next.set_label(label);
                    next.set_action_name(Some(action));
                    next.set_sensitive(*sensitive);
                    if *accent {
                        next.add_css_class("suggested-action");
                    } else {
                        next.remove_css_class("suggested-action");
                    }
                }
                let page = !flatpak && crate::updates::page(status).is_some();
                view.set_visible(page);
                // Accented while it is the way to the new version.
                if step.is_none() {
                    view.add_css_class("suggested-action");
                } else {
                    view.remove_css_class("suggested-action");
                }
                check.set_visible(!flatpak && idle && !installs);
                check.set_sensitive(!checking && !known.offline);
                actions.set_visible(
                    bar.is_visible() || next.is_visible() || page || check.is_visible(),
                );
            }
        });
        shown();
        self.update.replace(Some(shown));
    }

    /// Accounts: the trackers, each signed in or not.
    fn accounts(self: &Rc<Self>, page: &adw::PreferencesPage) {
        let inner = Rc::downgrade(self);
        let rebuild: Rc<dyn Fn()> = Rc::new(move || {
            if let Some(inner) = inner.upgrade() {
                inner.built.replace(None);
                inner.show("accounts");
            }
        });
        crate::pages::accounts::fill(&self.ctx, page, rebuild);
    }
}

/// The sample the subtitle rows act on: two lines of dialogue over a dark frame, drawn by the
/// player's own options once mpv takes them. Here it shows the choice's words.
fn subtitle_preview() -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(t::settings_subs_preview())
        .subtitle(format!(
            "{}\n{}",
            t::settings_subs_preview_line(),
            t::settings_subs_preview_line_2()
        )) // i18n-skip
        .build();
    row.set_subtitle_lines(2);
    row
}

/// Settings, Hidden titles: what was marked Not interested, each with Restore.
fn hidden_pane(ctx: &Rc<Ctx>, page: &adw::PreferencesPage) {
    let group = adw::PreferencesGroup::builder()
        .title(t::settings_hidden_titles())
        .description(t::settings_hidden_titles_body())
        .build();
    page.add(&group);
    let shown: Rc<RefCell<Vec<adw::ActionRow>>> = Rc::default();
    let fill = {
        let (group, shown, hub) = (group.downgrade(), shown.clone(), ctx.hub.clone());
        move |titles: &[kaeri_model::home::HiddenTitle]| {
            let Some(group) = group.upgrade() else { return };
            for row in shown.take() {
                group.remove(&row);
            }
            let mut rows = Vec::new();
            if titles.is_empty() {
                let row = adw::ActionRow::builder().title(t::settings_hidden_empty()).build();
                row.add_css_class("property");
                rows.push(row);
            }
            for hidden in titles {
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&hidden.entry.title))
                    .build();
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs() as i64);
                let mut lines = Vec::new();
                lines.extend(hidden.hidden_line(now));
                if hidden.until_airs {
                    lines.push(t::settings_hidden_until_airs());
                }
                if !lines.is_empty() {
                    row.set_subtitle(&lines.join(" · ")); // i18n-skip
                }
                row.add_prefix(&widgets::cover(&hub, &hidden.entry, 40, 60));
                let restore = gtk::Button::with_label(&t::settings_restore());
                restore.set_valign(gtk::Align::Center);
                restore.add_css_class("flat");
                let id = hidden.entry.id;
                let hub = hub.clone();
                restore.connect_clicked(move |_| hub.send(Command::RestoreUpNext { id }));
                row.add_suffix(&restore);
                rows.push(row);
            }
            for row in &rows {
                group.add(row);
            }
            shown.replace(rows);
        }
    };
    let id = ctx.hub.listen(move |event| {
        if let Event::HiddenTitles(titles) = event {
            fill(titles);
        }
    });
    widgets::keep(&group, super::home_page::ForgetOnDrop(Rc::clone(&ctx.hub), id));
    ctx.hub.send(Command::LoadHiddenTitles);
}

/// The legal and contact page, which About opens.
const LEGAL_URL: &str = "https://kaeri.app/legal/";

/// About as a pane: the version, the legal line with Legal and contact, and the notices. The
/// About dialog is the same.
fn about_pane(page: &adw::PreferencesPage) {
    let group = adw::PreferencesGroup::new();
    let version = adw::ActionRow::builder()
        .title("Kaeri") // i18n-skip
        .subtitle(version())
        .build();
    version.add_prefix(&crate::nagare::picture(2));
    group.add(&version);
    let legal = adw::ActionRow::builder().title(t::legal_hosts_no_content()).build();
    group.add(&legal);
    let legal_link =
        adw::ActionRow::builder().title(t::about_legal_link()).activatable(true).build();
    legal_link.add_suffix(&gtk::Image::from_icon_name("adw-external-link-symbolic"));
    legal_link.connect_activated(|row| {
        if let Some(window) = row.root().and_downcast::<gtk::Window>() {
            crate::portal::open_uri(&window, LEGAL_URL, || {});
        }
    });
    group.add(&legal_link);
    let about =
        adw::ButtonRow::builder().title(t::about_title_app()).action_name("win.about").build();
    group.add(&about);
    page.add(&group);
}

fn version() -> String {
    let current = kaeri_engine::updates::CURRENT;
    if crate::updates::RUNNING_BETA.load(std::sync::atomic::Ordering::Relaxed) {
        t::about_version(&t::updates_version_beta(current))
    } else {
        t::about_version(current)
    }
}

/// The About dialog: the app icon, the version, the legal line and the notices.
/// The release of the system, from os-release: "13" for Debian 13.
fn os_version() -> String {
    std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|text| {
            text.lines()
                .find_map(|line| line.strip_prefix("VERSION_ID="))
                .map(|v| v.trim_matches('"').to_owned())
        })
        .unwrap_or_default()
}

pub fn about(ctx: &Ctx) {
    if ctx.window.visible_dialog().is_some_and(|d| d.widget_name() == "about") {
        return;
    }
    let report = kaeri_model::bug_report::BugReport {
        app_version: kaeri_engine::updates::CURRENT.to_owned(),
        platform: "Linux".to_owned(), // i18n-skip
        os_version: os_version(),
        device: kaeri_model::bug_report::DeviceClass::Computer,
        build: if cfg!(feature = "fixtures") { "fixtures" } else { "release" }.to_owned(), // i18n-skip
        providers: ctx.hub.known.borrow().providers.clone(),
        ..Default::default()
    };
    let dialog = adw::AboutDialog::builder()
        .name("about") // i18n-skip
        .issue_url(kaeri_model::bug_report::issue_url(&report))
        .application_name("Kaeri") // i18n-skip
        .application_icon("app.kaeri.desktop") // i18n-skip
        .version(kaeri_engine::updates::CURRENT)
        .comments(t::legal_hosts_no_content())
        .license_type(gtk::License::MitX11)
        .build();
    dialog.add_link(&t::about_legal_link(), LEGAL_URL);
    dialog.add_legal_section(
        "Zen Kaku Gothic New", // i18n-skip
        None,
        gtk::License::Custom,
        Some(&t::about_font_licence()),
    );
    dialog.add_legal_section(
        &t::settings_artwork(),
        None,
        gtk::License::Custom,
        Some(&t::about_artwork()),
    );
    dialog.add_legal_section("libmpv", None, gtk::License::Lgpl21, None); // i18n-skip
    crate::widgets::present_light_dismiss(&dialog, &ctx.window);
}

/// List items for the language picker: a flag from `flags` (by the item's text) and the name. The
/// row keeps its height, as the label sets it, and the flag has no role for the screen reader.
fn flagged_names(flags: HashMap<String, &'static str>) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let line = gtk::Box::builder().spacing(8).build();
        line.append(&gtk::Label::builder().xalign(0.0).build());
        item.set_child(Some(&line));
    });
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let Some(line) = item.child().and_downcast::<gtk::Box>() else { return };
        let Some(name) = item.item().and_downcast::<gtk::StringObject>().map(|o| o.string())
        else {
            return;
        };
        if let Some(label) = line.last_child().and_downcast::<gtk::Label>() {
            label.set_label(&name);
        }
        // The flag, if the item has one, is the first child; a recycled item drops the old one.
        if line.first_child() != line.last_child()
            && let Some(old) = line.first_child()
        {
            line.remove(&old);
        }
        if let Some(flag) =
            flags.get(name.as_str()).and_then(|code| crate::flags::picture(code))
        {
            line.prepend(&flag);
        }
    });
    factory
}

/// Undo of Reset subtitle style: every subtitle setting sent back as it was.
pub fn restore_subtitle_style(ctx: &Rc<Ctx>) {
    let Some(style) = ctx.hub.known.borrow_mut().style_before_reset.take() else { return };
    let name = |s: &str| SettingValue::Str(s.to_owned());
    let rows = [
        (K::SubtitleSize, SettingValue::Int(i64::from(style.size))),
        (K::SubtitleFont, name(style.font.name())),
        (K::SubtitleColour, name(style.colour.name())),
        (K::SubtitleEdge, name(style.edge.name())),
        (K::SubtitleThickness, name(style.thickness.name())),
        (K::SubtitleBackground, name(style.background.name())),
        (K::SubtitleOpacity, SettingValue::Int(i64::from(style.opacity))),
        (K::SubtitleRaise, SettingValue::Int(i64::from(style.raise))),
        (K::StyledSubtitles, name(style.styled.name())),
    ];
    for (key, value) in rows {
        ctx.hub.send(Command::SetSetting { key, value });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_subtitle_row_names_a_language_by_either_code_and_keeps_an_uncommon_one() {
        let codes = subtitle_codes("eng");
        assert_eq!(codes.len(), SUBTITLE_LANGUAGES.len());
        assert_eq!(subtitle_at(&codes, "eng"), 0);
        assert_eq!(subtitle_at(&codes, "spa"), 2);
        let codes = subtitle_codes("pol");
        assert_eq!(codes.last().map(String::as_str), Some("pol"));
        assert_eq!(subtitle_at(&codes, "pol") as usize, codes.len() - 1);
    }

    #[test]
    fn title_language_sits_in_general_and_the_rows_that_follow_a_switch_share_its_pane() {
        assert_eq!(pane_of(K::Titles), Some("general"));
        assert_eq!(PANES[0].name, "general");
        for switch in [K::Presence, K::AutoNext] {
            for child in follows(switch).unwrap_or_default() {
                assert_eq!(pane_of(*child), pane_of(switch));
            }
        }
    }

    #[test]
    fn picture_in_picture_when_leaving_has_no_row_with_no_floating_window() {
        assert_eq!(pane_of(K::PictureInPictureOnLeave), None);
    }

    #[test]
    fn preload_sits_under_up_next_countdown_needs_auto_play_next_and_names_torrents_when_on() {
        let player = PANES
            .iter()
            .flat_map(|p| p.groups.iter())
            .find(|(group, _)| *group == Group::Player)
            .map(|(_, keys)| *keys)
            .unwrap_or_default();
        let at = player.iter().position(|k| *k == K::PreloadMetered);
        assert_eq!(at, player.iter().position(|k| *k == K::UpNextCountdown).map(|at| at + 1));
        assert_eq!(player.first(), Some(&K::AutoNext));
        let children = follows(K::AutoNext).unwrap_or_default();
        assert!(
            children.contains(&K::UpNextCountdown) && children.contains(&K::PreloadMetered)
        );
        assert_eq!(follows_hint(K::AutoNext), Some(t::settings_preload_a11y_dimmed()));
        assert!(follows_hint(K::Presence).is_none());
        assert_eq!(preload_line(false), t::settings_preload_detail_metered());
        assert!(preload_line(true).ends_with(&t::settings_preload_torrents()));
        assert!(crate::catalog::is_switch(K::PreloadMetered));
    }
}
