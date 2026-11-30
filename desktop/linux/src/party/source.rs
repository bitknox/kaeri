//! A party's episode that none of this device's sources found: the viewer is in the room with
//! nothing playing. The alert says why and offers what fits: nothing to choose before the
//! episode airs, Open sources when there are none, and Choose source otherwise, which lists
//! what each source has for the episode, the one picked playing with the room. Not now stays in
//! the room, and Leave watch party leaves it.

use std::{cell::Cell, rc::Rc};

use adw::prelude::*;
use kaeri_core::{ids::AnilistId, traits::SourceCandidate};
use kaeri_i18n::t;
use kaeri_model::{
    command::Command,
    event::Event,
    party::NoSourceWhy,
    starting::{ListingMiss, MissedListing, SourceHold},
};

use crate::{
    widgets,
    window::{Ctx, Size},
};

/// The alert for an episode none of the sources has.
pub fn open(ctx: &Rc<Ctx>, id: AnilistId, episode: &str, why: NoSourceWhy, reason: &str) {
    let (heading, body) = words(ctx, id, episode, why, reason);
    let dialog = adw::AlertDialog::new(Some(&heading), Some(&body));
    dialog.add_responses(&[("later", &t::party_not_now()), ("leave", &t::party_leave())]);
    dialog.set_close_response("later");
    match why {
        NoSourceWhy::NotAired => dialog.set_default_response(Some("later")),
        NoSourceWhy::NoSources => {
            dialog.add_response("providers", &t::party_open_sources());
            dialog.set_response_appearance("providers", adw::ResponseAppearance::Suggested);
            dialog.set_default_response(Some("providers"));
        }
        NoSourceWhy::NotFound | NoSourceWhy::NoConnection => {
            dialog.add_response("choose", &t::player_choose_source());
            dialog.set_response_appearance("choose", adw::ResponseAppearance::Suggested);
            dialog.set_default_response(Some("choose"));
        }
    }
    let episode = episode.to_owned();
    dialog.connect_response(None, {
        let ctx = Rc::downgrade(ctx);
        move |_, response| {
            let Some(ctx) = ctx.upgrade() else { return };
            match response {
                "leave" => ctx.hub.send(Command::PartyLeave),
                "providers" => {
                    let _ = WidgetExt::activate_action(
                        &ctx.window,
                        "win.go",
                        Some(&"providers".to_variant()),
                    );
                }
                "choose" => choose(&ctx, id, &episode),
                _ => {}
            }
        }
    });
    close_on_leaving(ctx, dialog.upcast_ref());
    dialog.present(Some(&ctx.window));
}

/// The alert's heading and body, by why the episode has no source.
fn words(
    ctx: &Ctx,
    id: AnilistId,
    episode: &str,
    why: NoSourceWhy,
    reason: &str,
) -> (String, String) {
    let place = match ctx.hub.known.borrow().party.as_ref() {
        Some(party) => t::party_in_room_idle(&party.room, &party.server),
        None => t::party_in_room_idle_plain(),
    };
    let what = super::episode_of(ctx, id, episode);
    match why {
        // The schedule's own words lead: "Episode 6 airs Tuesday at 13:05", or the episode not
        // out yet with when the next one is.
        NoSourceWhy::NotAired => (
            reason.trim_end_matches('.').to_owned(),
            [place.as_str(), &t::party_nosource_unaired_plain()].join(" "),
        ),
        NoSourceWhy::NoSources => (
            t::party_nosource_none_title(),
            [place.as_str(), &t::party_nosource_none_detail(&what)].join(" "),
        ),
        NoSourceWhy::NotFound | NoSourceWhy::NoConnection => (
            t::party_nosource_missing_title(),
            [
                place.as_str(),
                &t::party_nosource_missing_detail(reason.trim_end_matches('.'), &what),
            ]
            .join(" "),
        ),
    }
}

/// Close `dialog` when the party ends.
fn close_on_leaving(ctx: &Rc<Ctx>, dialog: &adw::Dialog) {
    let weak = dialog.downgrade();
    let listening = ctx.hub.listen(move |event| {
        if matches!(event, Event::PartyLeft { .. })
            && let Some(dialog) = weak.upgrade()
        {
            dialog.force_close();
        }
    });
    let hub = Rc::downgrade(&ctx.hub);
    dialog.connect_closed(move |_| {
        if let Some(hub) = hub.upgrade() {
            hub.forget(listening);
        }
    });
}

/// What each source lists for the episode, loading in place; the one picked plays with the
/// room.
struct Choose {
    ctx: Rc<Ctx>,
    dialog: adw::Dialog,
    id: AnilistId,
    episode: String,
    spinner: adw::Spinner,
    mark: gtk::Image,
    line: gtk::Label,
    list: gtk::ListBox,
    again: gtk::Button,
    providers: gtk::Button,
    /// Waiting on the list: an alert in the meantime is why it found nothing.
    looking: Cell<bool>,
}

/// The second step: the sources' list for the episode.
pub fn choose(ctx: &Rc<Ctx>, id: AnilistId, episode: &str) {
    let header = adw::HeaderBar::new();
    header.set_show_end_title_buttons(false);
    header.set_show_start_title_buttons(false);
    let cancel = gtk::Button::with_label(&t::action_cancel());
    header.pack_start(&cancel);
    let again = gtk::Button::with_label(&t::action_try_again());
    again.add_css_class("suggested-action");
    again.set_visible(false);
    header.pack_end(&again);
    let providers = gtk::Button::with_label(&t::party_open_sources());
    providers.add_css_class("suggested-action");
    providers.set_visible(false);
    header.pack_end(&providers);

    let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
    column.set_margin_top(12);
    column.set_margin_bottom(24);
    column.set_margin_start(18);
    column.set_margin_end(18);
    let what = gtk::Label::new(Some(&super::episode_of(ctx, id, episode)));
    what.add_css_class("heading");
    what.set_xalign(0.0);
    what.set_wrap(true);
    column.append(&what);
    let spinner = adw::Spinner::new();
    spinner.set_size_request(16, 16);
    let mark = gtk::Image::from_icon_name("dialog-error-symbolic");
    mark.add_css_class("error");
    mark.set_visible(false);
    let line = widgets::haze(&t::party_looking_sources(), "");
    line.set_hexpand(true);
    let waiting = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    waiting.append(&spinner);
    waiting.append(&mark);
    waiting.append(&line);
    column.append(&waiting);
    let list = widgets::boxed_list();
    list.set_visible(false);
    list.update_property(&[gtk::accessible::Property::Label(&t::party_sources_label())]);
    column.append(&list);
    if ctx.size() != Size::Narrow {
        column.set_size_request(460, -1);
    }
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .max_content_height(520)
        .child(&column)
        .build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&scroll));
    let dialog = adw::Dialog::builder()
        .title(t::party_choose_a_source())
        .follows_content_size(true)
        .child(&view)
        .build();

    let state = Rc::new(Choose {
        ctx: Rc::clone(ctx),
        dialog: dialog.clone(),
        id,
        episode: episode.to_owned(),
        spinner,
        mark,
        line,
        list,
        again: again.clone(),
        providers: providers.clone(),
        looking: Cell::new(false),
    });
    cancel.connect_clicked({
        let dialog = dialog.clone();
        move |_| {
            dialog.close();
        }
    });
    again.connect_clicked({
        let weak = Rc::downgrade(&state);
        move |_| {
            if let Some(state) = weak.upgrade() {
                state.look();
            }
        }
    });
    providers.connect_clicked({
        let weak = Rc::downgrade(&state);
        move |_| {
            let Some(state) = weak.upgrade() else { return };
            state.dialog.close();
            let _ = WidgetExt::activate_action(
                &state.ctx.window,
                "win.go",
                Some(&"providers".to_variant()),
            );
        }
    });
    let listening = ctx.hub.listen({
        let weak = Rc::downgrade(&state);
        move |event| {
            let Some(state) = weak.upgrade() else { return };
            match event {
                Event::Sources { id, episode, candidates, missed }
                    if state.looking.get() && *id == state.id && *episode == state.episode =>
                {
                    state.listed(candidates, missed);
                }
                // The listing could not even start: the engine says why with its end. Its alert
                // is a toast like any other, and another alert says nothing of this listing.
                Event::SourcesFailed { id, episode, why }
                    if state.looking.get() && *id == state.id && *episode == state.episode =>
                {
                    state.failed(&crate::say::msg(why));
                }
                _ => {}
            }
        }
    });
    let hub = Rc::downgrade(&ctx.hub);
    dialog.connect_closed(move |_| {
        if let Some(hub) = hub.upgrade() {
            hub.forget(listening);
        }
    });
    close_on_leaving(ctx, &dialog);
    widgets::keep(&dialog, Rc::clone(&state));
    state.look();
    dialog.present(Some(&ctx.window));
}

#[cfg(feature = "fixtures")]
pub use choose as rehearse_choose;

impl Choose {
    fn look(&self) {
        self.looking.set(true);
        self.again.set_visible(false);
        self.providers.set_visible(false);
        self.spinner.set_visible(true);
        self.mark.set_visible(false);
        self.line.add_css_class("haze");
        self.line.set_label(&t::party_looking_sources());
        self.list.set_visible(false);
        self.ctx.hub.send(Command::LoadSources { id: self.id, episode: self.episode.clone() });
    }

    fn failed(&self, why: &str) {
        self.looking.set(false);
        self.spinner.set_visible(false);
        self.mark.set_visible(true);
        // The reason in silk beside the mark.
        self.line.remove_css_class("haze");
        self.line.set_label(why);
        self.again.set_visible(true);
    }

    fn listed(self: &Rc<Self>, found: &[SourceCandidate], missed: &[MissedListing]) {
        self.looking.set(false);
        self.spinner.set_visible(false);
        while let Some(row) = self.list.first_child() {
            self.list.remove(&row);
        }
        if found.is_empty() && !missed.is_empty() {
            // What each source said: one that failed or was held back is not one without the
            // episode, and Try again asks it anew. The line over them claims only what the
            // sources that answered said.
            self.line.set_label(&none_lists_line(missed, &self.episode));
            for miss in missed {
                let row = adw::ActionRow::builder()
                    .title(gtk::glib::markup_escape_text(&missed_line(miss, &self.episode)))
                    .activatable(false)
                    .build();
                row.set_title_lines(2);
                self.list.append(&row);
            }
            self.list.set_visible(true);
            let reachable = missed.iter().any(|m| unreached(&m.miss));
            self.again.set_visible(reachable);
            self.providers.set_visible(!reachable);
            return;
        }
        if found.is_empty() {
            self.line.set_label(&t::party_sources_none_listed(super::number(&self.episode)));
            self.providers.set_visible(true);
            return;
        }
        self.line.set_label(&t::party_sources_found_line(found.len() as i64));
        for candidate in found {
            let row = adw::ActionRow::builder()
                .title(gtk::glib::markup_escape_text(&candidate.title))
                .subtitle(gtk::glib::markup_escape_text(&detail(candidate)))
                .activatable(true)
                .build();
            row.set_title_lines(1);
            row.set_subtitle_lines(1);
            row.add_suffix(&widgets::chevron());
            let pick = candidate.clone();
            let weak = Rc::downgrade(self);
            row.connect_activated(move |_| {
                let Some(state) = weak.upgrade() else { return };
                // In the room already: this play plays with it.
                state.ctx.hub.send(Command::PlaySource {
                    id: state.id,
                    episode: state.episode.clone(),
                    provider_id: pick.provider_id.clone(),
                    source_id: pick.id.clone(),
                });
                state.dialog.close();
            });
            self.list.append(&row);
        }
        self.list.set_visible(true);
        crate::motion::fade_in(&self.list);
    }
}

/// Whether a source's miss was one where it gave no real answer: Try again may reach it.
/// The line over the reasons when no source lists the episode: "No source lists episode 7."
/// only when every source answered, "No source that answered lists episode 7." when any failed,
/// took too long or wasn't asked.
pub(crate) fn none_lists_line(missed: &[MissedListing], episode: &str) -> String {
    if missed.iter().any(|m| unreached(&m.miss)) {
        t::source_picker_none_answered_lists(episode)
    } else {
        t::source_picker_none_lists(episode)
    }
}

fn unreached(miss: &ListingMiss) -> bool {
    matches!(miss, ListingMiss::Failed | ListingMiss::TimedOut | ListingMiss::HeldBack { .. })
}

/// Why one source listed no release: its name once, as it goes by.
pub(crate) fn missed_line(missed: &MissedListing, episode: &str) -> String {
    let name = missed.name.as_str();
    match &missed.miss {
        ListingMiss::NoMatch => t::player_start_miss_no_match(name),
        ListingMiss::Ambiguous => t::player_start_miss_ambiguous(name),
        ListingMiss::NoEpisode => t::player_start_miss_no_episode(name, episode),
        ListingMiss::Failed => t::player_start_miss_failed(name),
        ListingMiss::TimedOut => t::player_start_miss_timed_out(name),
        ListingMiss::HeldBack { why } => match why {
            SourceHold::TorrentsOff => t::source_picker_held_torrents_off(name),
            SourceHold::TorrentsStarting => t::source_picker_held_torrents_starting(name),
            SourceHold::TorrentsFailed => t::source_picker_held_torrents_failed(name),
            SourceHold::ProxyCheck => t::source_picker_held_proxy(name),
            SourceHold::Cellular => t::source_picker_held_cellular(name),
            SourceHold::Other => t::source_picker_held_other(name),
        },
    }
}

/// The name a release's source goes by, and its id when the engine gave none.
fn source_name(candidate: &SourceCandidate) -> String {
    if candidate.provider_name.is_empty() {
        candidate.provider_id.clone()
    } else {
        candidate.provider_name.clone()
    }
}

/// "Sample Source · 1080p · 1.4 GiB · 12 seeders", the last being the source's own label.
fn detail(candidate: &SourceCandidate) -> String {
    let mut parts = vec![source_name(candidate)];
    if let Some(quality) = candidate.quality {
        parts.push(format!("{quality}p"));
    }
    if let Some(size) = candidate.size.as_deref().filter(|s| !s.is_empty()) {
        parts.push(size.to_owned());
    }
    if let Some(label) = candidate.label.as_deref().filter(|l| !l.is_empty()) {
        parts.push(label.to_owned());
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Labels under `widget` that read `text`, shown as far as `widget`. Each widget's own flag:
    /// the test window is never shown, so `is_visible` is false throughout.
    fn says(widget: &gtk::Widget, text: &str) -> bool {
        if !widget.get_visible() {
            return false;
        }
        if widget.downcast_ref::<gtk::Label>().is_some_and(|l| l.label() == text) {
            return true;
        }
        let mut child = widget.first_child();
        while let Some(next) = child {
            if says(&next, text) {
                return true;
            }
            child = next.next_sibling();
        }
        false
    }

    /// Choose source whose listing the engine could not even start (no source set up, or the
    /// episode not aired) ends its wait with the reason and Try again, not "Looking" for ever,
    /// on the listing's own end: an alert about something else leaves it looking.
    #[test]
    fn choose_source_ends_its_wait_when_the_sources_fail() {
        crate::gtk_test::run(|| {
            let runtime = tokio::runtime::Runtime::new().expect("a runtime");
            let dir = tempfile::tempdir().expect("a scratch directory");
            let ctx = Ctx::for_tests(runtime.handle(), dir.path());
            let id = AnilistId(1);
            choose(&ctx, id, "7");
            let dialog = ctx.window.visible_dialog().expect("the picker is open");
            // The test window is never shown, so the dialog has not taken its content in yet:
            // look from the content itself.
            let content = dialog.child().expect("the picker's content");
            assert!(says(&content, &t::party_looking_sources()));
            // An alert from anything else, and another episode's listing failing, say nothing of
            // this one: it keeps looking.
            let other = kaeri_model::Msg::verbatim("The download stopped."); // i18n-skip
            let why = kaeri_model::Msg::verbatim("No source is set up."); // i18n-skip
            ctx.hub.take(vec![
                Event::Toast(kaeri_model::notice::Notice::alert(other.clone())),
                Event::SourcesFailed { id, episode: "8".into(), why: other.clone() },
            ]);
            crate::gtk_test::pump(50);
            assert!(says(&content, &t::party_looking_sources()), "still looking");
            assert!(!says(&content, &crate::say::msg(&other)));
            // The end of this listing alone ends the wait: the alert beside it is the window's.
            ctx.hub.take(vec![Event::SourcesFailed {
                id,
                episode: "7".into(),
                why: why.clone(),
            }]);
            crate::gtk_test::pump(50);
            assert!(says(&content, &crate::say::msg(&why)), "the reason shows");
            assert!(says(&content, &t::action_try_again()), "with Try again");
            assert!(!says(&content, &t::party_looking_sources()));
            dialog.force_close();
        });
    }

    fn miss(name: &str, miss: ListingMiss) -> MissedListing {
        MissedListing { name: name.into(), miss }
    }

    #[test]
    fn the_line_over_the_reasons_claims_only_what_the_sources_that_answered_said() {
        let answered =
            [miss("Brook", ListingMiss::NoEpisode), miss("Kumo", ListingMiss::NoMatch)];
        assert_eq!(none_lists_line(&answered, "7"), "No source lists episode 7.");
        let failed =
            [miss("Alpha", ListingMiss::Failed), miss("Brook", ListingMiss::NoEpisode)];
        assert_eq!(none_lists_line(&failed, "7"), "No source that answered lists episode 7.");
        let held = [
            miss("Brook", ListingMiss::NoEpisode),
            miss("Harbor", ListingMiss::HeldBack { why: SourceHold::TorrentsOff }),
        ];
        assert_eq!(none_lists_line(&held, "7"), "No source that answered lists episode 7.");
    }
}
