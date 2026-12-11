//! The room column beside the video (room board, Linux frame): a header bar with Watch
//! together, Invite, Details and Leave; the room's line with the one button the moment needs;
//! the people in a boxed list, each a face and a word; and the conversation with the linked
//! entry and Send. 336 px wide on the sidebar fill, in the player's split view.
//!
//! It draws the [`RoomView`] it is handed and says what was pressed through `act`; the player
//! sends the commands.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use adw::prelude::*;
use gtk::glib;

use super::{
    copy as c,
    face::FaceView,
    model::{ConvLine, MemberState, RoomView},
    words::{self, LineButtons, Moves},
};

/// The column's width, from the board.
pub const WIDTH: i32 = 336;
/// More people than this scroll in the list.
const ROWS: i32 = 5;
/// The least a row is: two lines and the 28 px face. The list measures its rows for the real one.
const ROW_HEIGHT: i32 = 54;

/// A handler of the room's buttons, and the cell that holds one.
pub type ActFn = Rc<dyn Fn(Act)>;
pub type ActCell = Rc<RefCell<Option<ActFn>>>;

/// What the column asks the player to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    CarryOn,
    DontWait,
    Join,
    NotNow,
    GoAlong,
    Stay,
    Leave,
    CopyLink,
    NewInvite,
    /// Move to a new room…: the dialog.
    MoveRoom,
    /// Move with these member ids.
    Move(Vec<String>),
    SaveRelays(Vec<String>),
    Say(String),
    PlayForEveryone,
    PlayInRoom(usize),
    /// The room's Up next: Cancel, for everyone.
    CancelUpNext,
    /// The room's Up next: Play next now, the room moving on at once.
    PlayNextNow,
    OpenSources,
    SearchTitles,
    /// The invite shown went without a room to show instead (Not now, or Close on its
    /// unreachable alert): the player has nothing to show for it.
    InviteGone,
    /// Why a look at the invite shown found nothing, for the player to say as a notice.
    Notice(String),
    /// Your own row, its menu, Set a name or the invite's Change: the name dialog.
    ChangeName,
}

struct Row {
    row: gtk::ListBoxRow,
    face: FaceView,
    name: crate::motion::SwapLabel,
    word: gtk::Label,
    trail: gtk::Label,
}

pub struct Column {
    pub widget: adw::ToolbarView,
    line_stack: gtk::Stack,
    lines: [(gtk::Label, gtk::Label); 2],
    front: Cell<usize>,
    buttons: gtk::Box,
    list: gtk::ListBox,
    list_scroll: gtk::ScrolledWindow,
    rows: RefCell<HashMap<String, Row>>,
    conv: gtk::Box,
    conv_scroll: gtk::ScrolledWindow,
    /// Whether the conversation follows new lines: see `Column::new`. Read by the driver's dump.
    #[cfg(any(feature = "fixtures", test))]
    follow: Rc<Cell<bool>>,
    /// Send's wait: "Wait 3 s" at the field's end (three lines in five seconds at most).
    send_wait: Rc<SendWait>,
    /// The chat field: away with Hide chat in rooms, and while an invite shows.
    field: gtk::Box,
    /// "The chat opens when you join", in the field's place while an invite shows (F84).
    chat_opens: gtk::Label,
    /// Whether an invite shows, and whether Hide chat in rooms is on: the field shows when neither.
    invited: Cell<bool>,
    chat_hidden: Cell<bool>,
    pub invite: gtk::MenuButton,
    pub details: gtk::MenuButton,
    /// Leave in the header: away while an invite shows, which Not now answers.
    leave: gtk::Button,
    /// The header's heading: Watch together, or Invitation while an invite shows.
    heading: gtk::Label,
    /// Join the room (or Join anyway) as drawn, with its label, and whether a join is under way.
    join: RefCell<Option<(gtk::Button, String)>>,
    joining: Cell<bool>,
    invite_pop: super::popovers::Invite,
    details_pop: super::popovers::Details,
    act: ActCell,
    shown: RefCell<Option<(String, String, LineButtons)>>,
    conv_shown: RefCell<Vec<ConvLine>>,
    /// The one local line while no name is chosen: what others see, and Set a name.
    hint: gtk::Box,
    hint_words: crate::motion::SwapLabel,
    hint_on: Cell<bool>,
    /// On an invite, under Join the room: "Others see you as Linux computer · Change".
    seen_as: crate::motion::SwapLabel,
    /// Your own row's id, and the menu its secondary click opens.
    you_id: RefCell<Option<String>>,
    own_menu: gtk::PopoverMenu,
    /// The conversation's last row while a line of yours went unechoed: Couldn't send, with
    /// Try again (F60).
    failed_row: RefCell<Option<gtk::Widget>>,
}

impl Column {
    pub fn new() -> Rc<Self> {
        let act: ActCell = Rc::default();
        let send = {
            let act = Rc::clone(&act);
            move |a: Act| {
                let f = act.borrow().clone();
                if let Some(f) = f {
                    f(a);
                }
            }
        };
        let send = Rc::new(send);

        let title = gtk::Label::new(Some(&c::room_title()));
        title.add_css_class("heading");
        // No line limit at any size (board B1): long words or large text wrap onto more lines,
        // never cut, and the column keeps its width.
        title.set_wrap(true);
        title.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        title.set_natural_wrap_mode(gtk::NaturalWrapMode::None);
        title.set_width_chars(1);
        title.set_xalign(0.0);
        title.set_hexpand(true);
        let header = adw::HeaderBar::new();
        header.add_css_class("room-header");
        header.set_show_title(false);
        // Only close, as the board's header bar: the column stays at its width.
        header.set_decoration_layout(Some(":close"));
        header.pack_start(&title);
        let leave = gtk::Button::with_label(&c::room_leave());
        leave.set_valign(gtk::Align::Center);
        leave.connect_clicked({
            let send = Rc::clone(&send);
            move |_| send(Act::Leave)
        });
        let invite_pop = super::popovers::Invite::new({
            let send = Rc::clone(&send);
            move |a| send(a)
        });
        let details_pop = super::popovers::Details::new({
            let send = Rc::clone(&send);
            move |a| send(a)
        });
        let invite = gtk::MenuButton::builder()
            .icon_name("contact-new-symbolic")
            .tooltip_text(c::room_invite())
            .valign(gtk::Align::Center)
            .popover(&invite_pop.popover)
            .build();
        invite.update_property(&[gtk::accessible::Property::Label(&c::room_invite())]);
        let details = gtk::MenuButton::builder()
            .icon_name("info-outline-symbolic")
            .tooltip_text(c::room_details())
            .valign(gtk::Align::Center)
            .popover(&details_pop.popover)
            .build();
        details.update_property(&[gtk::accessible::Property::Label(&c::room_details())]);
        header.pack_end(&leave);
        header.pack_end(&details);
        header.pack_end(&invite);

        // The room's line: two copies in a crossfading stack, so a change of words fades in
        // over the old ones and the column never goes empty.
        let make_line = || {
            let title = gtk::Label::new(None);
            title.add_css_class("room-line");
            title.set_xalign(0.0);
            title.set_wrap(true);
            let sub = crate::widgets::haze("", "room-line-sub");
            sub.add_css_class("numeric");
            let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
            b.append(&title);
            b.append(&sub);
            (b, title, sub)
        };
        let (b0, t0, s0) = make_line();
        let (b1, t1, s1) = make_line();
        let line_stack = gtk::Stack::new();
        line_stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        line_stack.set_transition_duration(200);
        line_stack.set_interpolate_size(true);
        line_stack.set_vhomogeneous(false);
        line_stack.add_named(&b0, Some("0"));
        line_stack.add_named(&b1, Some("1"));
        line_stack.update_property(&[gtk::accessible::Property::Label(&c::room_title())]);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        buttons.set_margin_top(10);
        buttons.set_visible(false);
        let seen_as = crate::motion::SwapLabel::new(|label| {
            label.set_xalign(0.0);
            label.set_wrap(true);
            label.add_css_class("haze");
            label.add_css_class("caption");
            label.add_css_class("room-seen-as");
            label.connect_activate_link({
                let send = Rc::clone(&send);
                move |_, _| {
                    send(Act::ChangeName);
                    glib::Propagation::Stop
                }
            });
        });
        seen_as.widget.set_margin_top(12);
        seen_as.widget.set_visible(false);

        // Your own row's menu: Change your name….
        let menu = gtk::gio::Menu::new();
        menu.append(Some(&c::name_change()), Some("room.rename"));
        let own_menu = gtk::PopoverMenu::from_model(Some(&menu));
        own_menu.set_has_arrow(false);
        own_menu.set_halign(gtk::Align::Start);
        let actions = gtk::gio::SimpleActionGroup::new();
        let rename = gtk::gio::SimpleAction::new("rename", None);
        rename.connect_activate({
            let send = Rc::clone(&send);
            move |_, _| send(Act::ChangeName)
        });
        actions.add_action(&rename);

        // The one-time line: the name in Silk, and Set a name under it.
        let hint_words = crate::motion::SwapLabel::new(|label| {
            label.set_xalign(0.0);
            label.set_wrap(true);
            label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            label.add_css_class("haze");
            label.add_css_class("room-sys");
        });
        let set_name = gtk::Button::with_label(&c::chat_set_name());
        set_name.add_css_class("room-hint-button");
        set_name.set_halign(gtk::Align::Start);
        set_name.connect_clicked({
            let send = Rc::clone(&send);
            move |_| send(Act::ChangeName)
        });
        let hint = gtk::Box::new(gtk::Orientation::Vertical, 6);
        hint.add_css_class("room-hint");
        hint.append(&hint_words.widget);
        hint.append(&set_name);

        let list = crate::widgets::boxed_list();
        list.add_css_class("room-people");
        list.update_property(&[gtk::accessible::Property::Label(&c::room_people())]);
        let list_scroll = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(ROWS * ROW_HEIGHT + 2)
            .build();
        list_scroll.set_margin_top(12);

        let conv = gtk::Box::new(gtk::Orientation::Vertical, 6);
        conv.set_valign(gtk::Align::End);
        conv.add_css_class("room-conv");
        let conv_scroll = gtk::ScrolledWindow::builder()
            .child(&conv)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        conv_scroll.set_margin_top(12);
        // Whether the conversation follows new lines: it does until the reader scrolls up, and
        // again once they scroll back to the end. Only a scroll changes it, never the view
        // growing or shrinking under it (the members list taking a row, F53).
        let follow = Rc::new(Cell::new(true));
        let adj = conv_scroll.vadjustment();
        adj.connect_value_changed({
            let follow = Rc::clone(&follow);
            move |a| {
                follow.set(at_end(a.value(), a.page_size(), a.upper()));
                feed_trace("value_changed", a, follow.get());
            }
        });
        // New lines, or a view resized: while following, the end stays in view. Moved once the
        // allocation that changed the sizes is over: a value set inside it is kept, but the view
        // isn't drawn there again until something else moves it. At HIGH_IDLE, above GTK's
        // redraw: an ordinary idle never runs while a playing video keeps a frame due (F112).
        adj.connect_changed({
            let follow = Rc::clone(&follow);
            move |a| {
                feed_trace("changed", a, follow.get());
                if follow.get() {
                    let a = a.clone();
                    let follow = Rc::clone(&follow);
                    glib::idle_add_local_full(glib::Priority::HIGH_IDLE, move || {
                        feed_trace("end set before", &a, follow.get()); // i18n-skip
                        a.set_value(a.upper() - a.page_size());
                        feed_trace("end set after", &a, follow.get()); // i18n-skip
                        glib::ControlFlow::Break
                    });
                }
            }
        });

        let entry = gtk::Entry::builder().placeholder_text(c::room_say()).hexpand(true).build();
        entry.update_property(&[gtk::accessible::Property::Label(&c::room_say())]);
        let send_button = gtk::Button::with_label(&kaeri_i18n::t::room_chat_send());
        send_button.set_sensitive(false);
        let field = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        field.add_css_class("linked");
        field.set_margin_top(12);
        field.set_margin_bottom(14);
        let wait = gtk::Label::new(None);
        wait.add_css_class("dim-label");
        wait.add_css_class("numeric");
        wait.set_margin_start(8);
        wait.set_margin_end(8);
        wait.set_visible(false);
        field.append(&entry);
        field.append(&wait);
        field.append(&send_button);
        let send_wait = Rc::new(SendWait {
            entry: entry.clone(),
            button: send_button.clone(),
            label: wait.clone(),
            left: Cell::new(0),
            max: Cell::new(kaeri_model::room::CHAT_MAX_LENGTH),
            told_left: Cell::new(false),
            sent: RefCell::default(),
            tick: RefCell::default(),
        });
        entry.set_max_length(kaeri_model::room::CHAT_MAX_LENGTH as i32);
        entry.connect_changed({
            let send_wait = Rc::clone(&send_wait);
            move |_| send_wait.redraw()
        });
        // While Send waits, Return and Send keep the line in the field, as it was typed.
        let submit = {
            let send = Rc::clone(&send);
            let send_wait = Rc::clone(&send_wait);
            move || {
                let text = send_wait.entry.text().trim().to_owned();
                if !text.is_empty() && send_wait.left.get() == 0 {
                    send_wait.sent.replace(Some(text.clone()));
                    send(Act::Say(text));
                    send_wait.entry.set_text("");
                }
            }
        };
        let submit = Rc::new(submit);
        entry.connect_activate({
            let submit = Rc::clone(&submit);
            move |_| submit()
        });
        send_button.connect_clicked(move |_| submit());

        let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
        body.set_margin_start(16);
        body.set_margin_end(16);
        body.set_margin_top(4);
        body.append(&line_stack);
        body.append(&buttons);
        body.append(&seen_as.widget);
        body.append(&list_scroll);
        body.append(&conv_scroll);
        body.append(&field);
        let chat_opens = gtk::Label::new(Some(&kaeri_i18n::t::room_chat_opens()));
        chat_opens.add_css_class("dim-label");
        chat_opens.set_xalign(0.0);
        chat_opens.set_wrap(true);
        chat_opens.set_margin_top(12);
        chat_opens.set_margin_bottom(14);
        chat_opens.set_visible(false);
        body.append(&chat_opens);

        let widget = adw::ToolbarView::new();
        widget.add_css_class("room-column");
        widget.add_top_bar(&header);
        widget.set_content(Some(&body));
        widget.set_width_request(WIDTH);
        widget.insert_action_group("room", Some(&actions));

        Rc::new(Self {
            widget,
            line_stack,
            lines: [(t0, s0), (t1, s1)],
            front: Cell::new(0),
            buttons,
            list,
            list_scroll,
            rows: RefCell::default(),
            conv,
            conv_scroll,
            #[cfg(any(feature = "fixtures", test))]
            follow,
            send_wait,
            field,
            chat_opens,
            invited: Cell::new(false),
            chat_hidden: Cell::new(false),
            invite,
            details,
            leave: leave.clone(),
            heading: title.clone(),
            join: RefCell::default(),
            joining: Cell::new(false),
            invite_pop,
            details_pop,
            act,
            shown: RefCell::default(),
            conv_shown: RefCell::default(),
            hint,
            hint_words,
            hint_on: Cell::new(false),
            seen_as,
            you_id: RefCell::default(),
            own_menu,
            failed_row: RefCell::default(),
        })
        .with_own_row()
    }

    /// Your own row opens the name dialog on a click or Return, and its menu on a secondary
    /// click or a long press.
    fn with_own_row(self: Rc<Self>) -> Rc<Self> {
        self.list.connect_row_activated({
            let me = Rc::downgrade(&self);
            move |_, row| {
                if let Some(me) = me.upgrade()
                    && me.is_own(row)
                {
                    me.act(Act::ChangeName);
                }
            }
        });
        let menu_at = {
            let me = Rc::downgrade(&self);
            move |x: f64, y: f64| {
                let Some(me) = me.upgrade() else { return false };
                let Some(row) = me.list.row_at_y(y as i32).filter(|r| me.is_own(r)) else {
                    return false;
                };
                me.open_own_menu(&row, x, y);
                true
            }
        };
        let menu_at = Rc::new(menu_at);
        let secondary = gtk::GestureClick::builder().button(gtk::gdk::BUTTON_SECONDARY).build();
        secondary.connect_pressed({
            let menu_at = Rc::clone(&menu_at);
            move |g, _, x, y| {
                if menu_at(x, y) {
                    g.set_state(gtk::EventSequenceState::Claimed);
                }
            }
        });
        self.list.add_controller(secondary);
        let long = gtk::GestureLongPress::new();
        long.set_touch_only(true);
        long.connect_pressed(move |g, x, y| {
            if menu_at(x, y) {
                g.set_state(gtk::EventSequenceState::Claimed);
            }
        });
        self.list.add_controller(long);
        self
    }

    fn is_own(&self, row: &gtk::ListBoxRow) -> bool {
        let you = self.you_id.borrow();
        you.as_ref().and_then(|id| self.rows.borrow().get(id).map(|r| &r.row == row))
            == Some(true)
    }

    /// Your own row's menu, at the point in the list it was asked for.
    fn open_own_menu(&self, row: &gtk::ListBoxRow, x: f64, y: f64) {
        if self.own_menu.parent().as_ref() != Some(self.list.upcast_ref()) {
            if self.own_menu.parent().is_some() {
                self.own_menu.unparent();
            }
            self.own_menu.set_parent(&self.list);
        }
        let _ = row;
        self.own_menu
            .set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        self.own_menu.popup();
    }

    /// The engine refused the line just sent (three lines in five seconds at most): it goes
    /// back in the field, unless something new was typed there, and Send waits `seconds`.
    pub fn chat_refused(&self, seconds: u32) {
        let w = &self.send_wait;
        if let Some(line) = w.sent.take()
            && w.entry.text().is_empty()
        {
            w.entry.set_text(&line);
            w.entry.set_position(-1);
        }
        w.wait(seconds);
    }

    /// How long Send waits now, as the engine counts it. A refusal comes before this, so the
    /// line sent last went.
    pub fn chat_wait(&self, seconds: u32) {
        self.send_wait.sent.replace(None);
        self.send_wait.wait(seconds);
    }

    /// The longest line the room takes: the field takes no more, and counts down the last 20.
    pub fn chat_max_length(&self, max: u32) {
        let w = &self.send_wait;
        if max > 0 && w.max.get() != max {
            w.max.set(max);
            w.entry.set_max_length(i32::try_from(max).unwrap_or(i32::MAX));
            w.redraw();
        }
    }

    /// The session driver: `text` typed in the chat field and sent with Return, when the field
    /// is on screen.
    #[cfg(feature = "fixtures")]
    pub fn say(&self, text: &str) -> bool {
        if !self.send_wait.entry.is_mapped() {
            return false;
        }
        self.send_wait.entry.set_text(text);
        self.send_wait.entry.emit_activate();
        true
    }

    /// The session driver: Send pressed on what the field holds.
    #[cfg(feature = "fixtures")]
    pub fn send_kept(&self) {
        self.send_wait.button.emit_clicked();
    }

    /// The session driver: what the field holds and how long Send waits, so a kept line is
    /// never typed over.
    #[cfg(feature = "fixtures")]
    pub fn field(&self) -> (String, u32) {
        (self.send_wait.entry.text().to_string(), self.send_wait.left.get())
    }

    pub fn on_act(&self, f: impl Fn(Act) + 'static) {
        self.act.replace(Some(Rc::new(f)));
    }

    fn act(&self, a: Act) {
        let f = self.act.borrow().clone();
        if let Some(f) = f {
            f(a);
        }
    }

    /// Draw `view` as it stands at `now_ms`.
    pub fn show(self: &Rc<Self>, view: &RoomView, moves: &Moves, now_ms: i64) {
        let line = words::line(view, moves, now_ms);
        self.show_line(&line);
        self.show_people(view, now_ms);
        self.invite_pop.show(view);
        self.details_pop.show(view);
        let joined = view.invited_by.is_none();
        // Before joining there is no chat to write in: the field gives way to the line that says
        // when it opens, as on Android and Apple (F84).
        self.invited.set(!joined);
        self.show_field();
        self.invite.set_sensitive(joined);
        // Leave would leave the room under the invite, or nothing: Not now answers an invite.
        self.leave.set_visible(joined);
        self.heading.set_label(&if joined { c::room_title() } else { c::invitation() });
        self.show_name(view, joined);
    }

    /// Your name where the room shows it to you: on an invite, what others will see with
    /// Change; in a room, the one local line while no name is chosen.
    fn show_name(&self, view: &RoomView, joined: bool) {
        let invited = !joined && !view.name.is_empty();
        if invited {
            let change = format!(
                "<a href=\"change\">{}</a>", // i18n-skip
                glib::markup_escape_text(&c::invited_as_change())
            );
            let seen = super::naming::with_name(c::invited_as, &view.name);
            self.seen_as.set_markup(&format!("{seen} · {change}")); // i18n-skip
        }
        self.seen_as.widget.set_visible(invited);
        let want = joined && !view.name_chosen && !view.name.is_empty();
        if want {
            self.hint_words.set_markup(&super::naming::with_name(c::chat_seen_as, &view.name));
        }
        if want != self.hint_on.get() {
            self.hint_on.set(want);
            if want {
                self.hint.set_opacity(1.0);
                self.place_hint();
            } else if self.hint.parent().is_some() {
                // A name was set: the line fades out where it is.
                let hint = self.hint.clone();
                crate::motion::fade_away(&self.hint, move || {
                    if let Some(parent) = hint.parent().and_downcast::<gtk::Box>() {
                        parent.remove(&hint);
                    }
                    hint.set_opacity(1.0);
                });
            }
        }
    }

    /// The one-time line sits under the room's first line, or alone before there is one.
    fn place_hint(&self) {
        if !self.hint_on.get() {
            return;
        }
        if let Some(parent) = self.hint.parent().and_downcast::<gtk::Box>() {
            parent.remove(&self.hint);
        }
        let first = self.conv.first_child();
        self.conv.insert_child_after(&self.hint, first.as_ref());
    }

    fn show_line(self: &Rc<Self>, line: &words::Line) {
        let mut shown = self.shown.borrow_mut();
        let same_words =
            shown.as_ref().is_some_and(|(t, _, b)| *t == line.title && *b == line.buttons);
        let front = self.front.get();
        if same_words {
            // The seconds count in place.
            self.lines[front].1.set_label(&line.sub);
            self.lines[front].1.set_visible(!line.sub.is_empty());
        } else {
            let back = if shown.is_none() { front } else { 1 - front };
            self.lines[back].0.set_label(&line.title);
            self.lines[back].1.set_label(&line.sub);
            // No line under the title takes no room: an invite's, which the card says.
            self.lines[back].1.set_visible(!line.sub.is_empty());
            self.line_stack.set_visible_child_name(if back == 0 { "0" } else { "1" });
            self.front.set(back);
            self.show_buttons(&line.buttons);
        }
        *shown = Some((line.title.clone(), line.sub.clone(), line.buttons.clone()));
    }

    fn show_buttons(self: &Rc<Self>, buttons: &LineButtons) {
        while let Some(child) = self.buttons.first_child() {
            self.buttons.remove(&child);
        }
        self.join.replace(None);
        let add = |label: &str, pri: bool, a: Act| {
            let b = gtk::Button::with_label(label);
            b.add_css_class("pill");
            b.add_css_class("room-button");
            if pri {
                b.add_css_class("suggested-action");
            }
            let me = Rc::downgrade(self);
            b.connect_clicked(move |_| {
                if let Some(me) = me.upgrade() {
                    me.act(a.clone());
                }
            });
            self.buttons.append(&b);
            b
        };
        match buttons {
            LineButtons::None => {}
            LineButtons::CarryOn(label) => {
                let b = add(label, true, Act::CarryOn);
                crate::motion::once_mapped(&b, {
                    let b = b.clone();
                    move || {
                        crate::motion::fade_in(&b);
                    }
                });
            }
            LineButtons::DontWait => {
                add(&c::dont_wait(), false, Act::DontWait);
            }
            LineButtons::Join { anyway } => {
                let label = if *anyway { c::join_anyway() } else { c::join_room() };
                let b = add(&label, true, Act::Join);
                self.join.replace(Some((b, label)));
                self.show_joining();
                add(&c::not_now(), false, Act::NotNow);
            }
            LineButtons::Move => {
                add(&c::go_along(), true, Act::GoAlong);
                add(&c::stay_here(), false, Act::Stay);
            }
        }
        self.buttons.set_visible(*buttons != LineButtons::None);
    }

    /// A join under way, from Join the room until the room answers or the join fails.
    pub fn set_joining(&self, on: bool) {
        self.joining.set(on);
        self.show_joining();
    }

    fn show_joining(&self) {
        if let Some((b, label)) = self.join.borrow().as_ref() {
            crate::widgets::joining(b, label, self.joining.get());
        }
    }

    fn show_people(&self, view: &RoomView, now_ms: i64) {
        let members = words::ordered(view);
        let mut rows = self.rows.borrow_mut();
        rows.retain(|id, row| {
            let keep = members.iter().any(|m| &m.id == id);
            if !keep {
                self.list.remove(&row.row);
            }
            keep
        });
        for (i, m) in members.iter().enumerate() {
            let look = words::face(view, m, now_ms);
            let row = rows.entry(m.id.clone()).or_insert_with(|| {
                let r = new_row();
                self.list.insert(&r.row, i as i32);
                crate::motion::once_mapped(&r.row, {
                    let w = r.row.clone();
                    move || {
                        crate::motion::fade_in(&w);
                    }
                });
                r
            });
            if row.row.index() != i as i32 {
                self.list.remove(&row.row);
                self.list.insert(&row.row, i as i32);
            }
            row.face.show(&m.name, &look);
            if m.you {
                self.you_id.replace(Some(m.id.clone()));
            }
            row.row.set_activatable(m.you && view.invited_by.is_none());
            let name = if m.you {
                format!(
                    "{} <span weight=\"normal\" foreground=\"{}\">{}</span>", // i18n-skip
                    glib::markup_escape_text(&m.name),
                    crate::style::haze(),
                    glib::markup_escape_text(&c::you_tag())
                )
            } else {
                glib::markup_escape_text(&m.name).to_string()
            };
            row.name.set_markup(&name);
            row.word.set_label(&look.word);
            if look.loud {
                row.word.remove_css_class("haze");
            } else {
                row.word.add_css_class("haze");
            }
            let trail = (m.state == MemberState::Behind && !m.you)
                .then(|| words::mmss(view.position - f64::from(m.behind_s.unwrap_or(0.0))));
            row.trail.set_visible(trail.is_some());
            row.trail.set_label(trail.as_deref().unwrap_or(""));
            row.row.set_opacity(if m.state == MemberState::Left { 0.6 } else { 1.0 });
            if m.you {
                // Your own row is a button: "Mac, you, Watching. Change your name".
                row.row.update_property(&[
                    gtk::accessible::Property::Label(&c::own_row_label(&m.name, &look.word)),
                    gtk::accessible::Property::Description(&c::name_own_hint()),
                ]);
                row.row.set_tooltip_text(Some(&c::name_own_hint()));
            } else {
                row.row.update_property(&[gtk::accessible::Property::Label(
                    &kaeri_i18n::t::room_face_label(&m.name, &look.word),
                )]);
                row.row.set_tooltip_text(None);
            }
        }
        let many = members.len() as i32 > ROWS;
        // Five whole rows, as tall as a row draws at this font, then the list scrolls.
        if many && let Some(first) = self.list.row_at_index(0) {
            let (_, natural, _, _) = first.measure(gtk::Orientation::Vertical, WIDTH);
            let row = natural.max(ROW_HEIGHT) + 1;
            self.list_scroll.set_max_content_height(ROWS * row + 2);
        }
        self.list_scroll.set_vscrollbar_policy(if many {
            gtk::PolicyType::Automatic
        } else {
            gtk::PolicyType::Never
        });
    }

    /// Hide chat in rooms: the conversation and the field go; the people stay.
    pub fn set_chat_hidden(&self, hidden: bool) {
        self.conv_scroll.set_visible(!hidden);
        self.chat_hidden.set(hidden);
        self.show_field();
    }

    /// The chat field while joined (unless Hide chat in rooms is on), and its opening line in
    /// its place while an invite shows, as Android's.
    fn show_field(&self) {
        let invited = self.invited.get();
        self.field.set_visible(!invited && !self.chat_hidden.get());
        self.chat_opens.set_visible(invited);
    }

    /// The conversation, newest last, scrolled to its end.
    /// The conversation drawn again as it stands: its colours follow High Contrast.
    pub fn redraw_conversation(&self) {
        let lines = self.conv_shown.take();
        self.show_conversation(&lines);
    }

    pub fn show_conversation(&self, lines: &[ConvLine]) {
        let shown = self.conv_shown.borrow().clone();
        if shown == lines {
            return;
        }
        // Reading back stays where it is; following, the view keeps the end in view as the
        // lines grow it (`follow`, kept by the scroll itself).
        // New lines after the ones shown are added under them; anything else draws again.
        let from = if lines.starts_with(&shown) {
            shown.len()
        } else {
            while let Some(child) = self.conv.first_child() {
                self.conv.remove(&child);
            }
            0
        };
        tracing::debug!(target: FEED, from, count = lines.len(), "show_conversation");
        for line in &lines[from..] {
            let label = conv_label(line);
            // Lines added under the ones shown fade in; a conversation drawn afresh just shows.
            if from > 0 {
                crate::motion::once_mapped(&label, {
                    let label = label.clone();
                    move || {
                        crate::motion::fade_in(&label);
                    }
                });
            }
            self.conv.append(&label);
        }
        self.place_hint();
        self.conv_shown.replace(lines.to_vec());
    }

    /// A line of yours no relay echoed (the engine's `failed`): one row at the end of the
    /// conversation, Couldn't send with Try again, which says it again; gone once it clears.
    pub fn show_failed(self: &Rc<Self>, failed: Option<&str>) {
        // Drawn again from nothing, the conversation took the old row with it.
        if let Some(old) = self.failed_row.take()
            && old.parent().as_ref() == Some(self.conv.upcast_ref())
        {
            self.conv.remove(&old);
        }
        let Some(text) = failed else { return };
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.add_css_class("room-failed");
        let said = crate::widgets::haze(&c::not_sent(), "");
        said.set_valign(gtk::Align::Center);
        row.append(&said);
        let again = gtk::Button::with_label(&c::try_again());
        again.add_css_class("flat");
        again.set_valign(gtk::Align::Center);
        let me = Rc::downgrade(self);
        let text = text.to_owned();
        again.connect_clicked(move |_| {
            if let Some(me) = me.upgrade() {
                me.act(Act::Say(text.clone()));
            }
        });
        row.append(&again);
        self.conv.append(&row);
        self.failed_row.replace(Some(row.upcast()));
    }

    /// Whether the one-time line with Set a name shows, for tests.
    #[cfg(test)]
    pub fn hint_shown(&self) -> bool {
        self.hint_on.get()
    }

    /// What the invite says others see you as, for tests: the line and every parent up to the
    /// column marked visible (the test window is never shown, so `is_visible` can't say).
    #[cfg(test)]
    pub fn seen_as(&self) -> Option<String> {
        let top = self.widget.clone().upcast::<gtk::Widget>();
        let mut at = Some(self.seen_as.widget.clone().upcast::<gtk::Widget>());
        while let Some(w) = at {
            if !w.get_visible() {
                return None;
            }
            if w == top {
                return Some(self.seen_as.text());
            }
            at = w.parent();
        }
        None
    }

    /// Your own row's menu, for shots to draw.
    pub fn own_menu(&self) -> gtk::PopoverMenu {
        self.own_menu.clone()
    }

    /// For a shot: your own row's menu, as a secondary click on it opens it.
    #[cfg(feature = "fixtures")]
    pub fn shot_own_menu(&self) {
        let id = self.you_id.borrow().clone();
        let row = id.and_then(|id| self.rows.borrow().get(&id).map(|r| r.row.clone()));
        if let Some(row) = row
            && let Some(at) = row.compute_bounds(&self.list)
        {
            self.open_own_menu(
                &row,
                f64::from(at.x() + 60.0),
                f64::from(at.y() + at.height() / 2.0),
            );
        }
    }

    /// For a shot: open the Invite or Details popover, or Details' relay editor.
    #[cfg(feature = "fixtures")]
    pub fn shot_popover(&self, which: &str) {
        match which {
            "invite" => self.invite.popup(),
            "details" => self.details.popup(),
            "edit-relays" => {
                self.details_pop.edit(true);
                self.details.popup();
            }
            _ => {}
        }
    }
}

fn new_row() -> Row {
    let face = FaceView::new(28);
    let name = crate::motion::SwapLabel::new(|name| {
        name.add_css_class("room-name");
        name.set_xalign(0.0);
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    });
    let word = gtk::Label::new(None);
    word.add_css_class("caption");
    word.add_css_class("numeric");
    word.set_xalign(0.0);
    word.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let texts = gtk::Box::new(gtk::Orientation::Vertical, 0);
    texts.set_valign(gtk::Align::Center);
    texts.set_hexpand(true);
    texts.append(&name.widget);
    texts.append(&word);
    let trail = crate::widgets::haze("", "caption");
    trail.add_css_class("numeric");
    trail.set_visible(false);
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    b.set_margin_start(12);
    b.set_margin_end(12);
    b.set_height_request(ROW_HEIGHT);
    b.append(&face.widget);
    b.append(&texts);
    b.append(&trail);
    let row = gtk::ListBoxRow::new();
    row.set_activatable(false);
    row.set_child(Some(&b));
    Row { row, face, name, word, trail }
}

/// Whether a scrolled view shows its end, within a few pixels.
fn at_end(value: f64, page: f64, upper: f64) -> bool {
    value + page >= upper - 4.0
}

/// The feed's debug target, for a capture of a feed that stopped following (F112): off unless
/// RUST_LOG (the session's SESSION_LOG) names it.
const FEED: &str = "kaeri_desktop::room::feed";

fn feed_trace(what: &str, a: &gtk::Adjustment, follow: bool) {
    tracing::debug!(
        target: FEED,
        value = a.value(),
        page = a.page_size(),
        upper = a.upper(),
        follow,
        "{what}"
    );
}

/// The conversation's state as the session driver's `feed` verb reports it (F112).
#[cfg(any(feature = "fixtures", test))]
#[derive(Debug, Clone, PartialEq)]
pub struct FeedDump {
    pub value: f64,
    pub page: f64,
    pub upper: f64,
    pub follow: bool,
    /// The conversation's rows, a Couldn't send row included.
    pub rows: usize,
    /// The last row's text: a line's, or the widget's type for a row of another kind.
    pub last: String,
    /// The last row's top and bottom where it is drawn in the scroller, in px; none while it
    /// has no bounds.
    pub last_y: Option<(f32, f32)>,
    /// Its top and bottom where the scroll's value puts them: in the content (a feed shorter
    /// than the view sits at its bottom), less the value. Apart from `last_y`, the view isn't
    /// drawn where the value says.
    pub last_due: Option<(f32, f32)>,
    pub last_mapped: bool,
    pub last_opacity: f64,
}

#[cfg(any(feature = "fixtures", test))]
impl std::fmt::Display for FeedDump {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let span = |y: Option<(f32, f32)>| {
            y.map_or_else(|| "none".into(), |(t, b)| format!("{t:.0}..{b:.0}")) // i18n-skip
        };
        write!(
            f,
            "value={:.1} page={:.1} upper={:.1} follow={} rows={} last={:?} last_y={} last_due={} mapped={} opacity={:.2}", // i18n-skip
            self.value,
            self.page,
            self.upper,
            self.follow,
            self.rows,
            self.last,
            span(self.last_y),
            span(self.last_due),
            self.last_mapped,
            self.last_opacity
        )
    }
}

#[cfg(any(feature = "fixtures", test))]
impl Column {
    /// The conversation as it stands, for the driver's `feed` verb.
    pub fn feed_dump(&self) -> FeedDump {
        let adj = self.conv_scroll.vadjustment();
        let mut rows = 0;
        let mut child = self.conv.first_child();
        while let Some(widget) = child {
            rows += 1;
            child = widget.next_sibling();
        }
        let last = self.conv.last_child();
        FeedDump {
            value: adj.value(),
            page: adj.page_size(),
            upper: adj.upper(),
            follow: self.follow.get(),
            rows,
            last: last.as_ref().map_or_else(String::new, |w| {
                match w.downcast_ref::<gtk::Label>() {
                    Some(label) => label.text().to_string(),
                    None => w.type_().name().to_owned(),
                }
            }),
            last_y: last
                .as_ref()
                .and_then(|w| w.compute_bounds(&self.conv_scroll))
                .map(|b| (b.y(), b.y() + b.height())),
            last_due: last.as_ref().and_then(|w| w.compute_bounds(&self.conv)).map(|b| {
                // The conversation is aligned to the end of a taller view.
                let low = (adj.page_size() as f32 - self.conv.height() as f32).max(0.0);
                let value = adj.value() as f32;
                (low + b.y() - value, low + b.y() + b.height() - value)
            }),
            last_mapped: last.as_ref().is_some_and(gtk::prelude::WidgetExt::is_mapped),
            last_opacity: last.as_ref().map_or(0.0, gtk::prelude::WidgetExt::opacity),
        }
    }
}

/// One line of the conversation.
fn conv_label(line: &ConvLine) -> gtk::Label {
    let label = gtk::Label::new(None);
    label.set_xalign(0.0);
    label.set_wrap(true);
    label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    match line {
        ConvLine::System(text) => {
            label.set_label(text);
            label.add_css_class("haze");
            label.add_css_class("room-sys");
            label.add_css_class("numeric");
        }
        ConvLine::Said { who, text, you } => {
            let who = glib::markup_escape_text(who);
            let text = glib::markup_escape_text(text);
            label.set_markup(&if *you {
                format!(
                    "<span weight=\"600\" foreground=\"{}\">{who}</span>  {text}", // i18n-skip
                    crate::style::haze()
                )
            } else {
                format!("<span weight=\"600\">{who}</span>  {text}") // i18n-skip
            });
            label.add_css_class("room-said");
        }
    }
    label
}

/// Send's wait: the seconds left at the field's end, counted down here between the engine's
/// own counts, with Send off until they run out.
struct SendWait {
    entry: gtk::Entry,
    button: gtk::Button,
    label: gtk::Label,
    left: Cell<u32>,
    /// The line sent last, until the engine takes or refuses it.
    sent: RefCell<Option<String>>,
    tick: RefCell<Option<glib::SourceId>>,
    /// The longest line the room takes.
    max: Cell<u32>,
    /// Whether "20 characters left" was spoken for the line being typed.
    told_left: Cell<bool>,
}

/// Characters left from which the field counts them.
const COUNT_FROM: u32 = 20;

impl SendWait {
    fn wait(self: &Rc<Self>, seconds: u32) {
        if let Some(tick) = self.tick.take() {
            tick.remove();
        }
        let started = seconds > 0 && self.left.get() == 0;
        self.left.set(seconds);
        if started {
            self.entry.announce(
                &kaeri_i18n::t::room_chat_wait_spoken(i64::from(seconds)),
                gtk::AccessibleAnnouncementPriority::Medium,
            );
        }
        if seconds > 0 {
            let me = Rc::downgrade(self);
            let tick = glib::timeout_add_seconds_local(1, move || {
                let Some(me) = me.upgrade() else { return glib::ControlFlow::Break };
                let left = me.left.get().saturating_sub(1);
                me.left.set(left);
                me.redraw();
                if left == 0 {
                    me.tick.replace(None);
                    glib::ControlFlow::Break
                } else {
                    glib::ControlFlow::Continue
                }
            });
            self.tick.replace(Some(tick));
        }
        self.redraw();
    }

    /// The end of the field: the wait while Send waits, else the characters left once there
    /// are 20 or fewer.
    fn redraw(&self) {
        let left = self.left.get();
        let typed = u32::try_from(self.entry.text().chars().count()).unwrap_or(u32::MAX);
        let chars_left = self.max.get().saturating_sub(typed);
        let counting = chars_left <= COUNT_FROM;
        if left > 0 {
            self.label.set_label(&kaeri_i18n::t::room_chat_wait(i64::from(left)));
        } else if counting {
            self.label.set_label(&chars_left.to_string());
        }
        self.label.set_visible(left > 0 || counting);
        if counting && !self.told_left.get() {
            self.entry.announce(
                &kaeri_i18n::t::room_chat_characters_left(i64::from(chars_left)),
                gtk::AccessibleAnnouncementPriority::Medium,
            );
        }
        self.told_left.set(counting);
        self.button.set_sensitive(left == 0 && !self.entry.text().trim().is_empty());
    }
}

#[cfg(test)]
mod tests {
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    use gtk::{glib, prelude::*};
    use kaeri_model::{
        event::Event,
        room::{RoomChatRefusal, RoomChatState},
    };

    use super::{Act, ConvLine};
    use crate::{gtk_test::run, room::Room};

    /// A room in a window of its own, with what its chat field sends.
    fn room() -> (Rc<Room>, Rc<RefCell<Vec<String>>>, gtk::Window) {
        let room =
            Room::new(&gtk::Box::new(gtk::Orientation::Vertical, 0), &gtk::Overlay::new());
        let window = gtk::Window::new();
        window.set_child(Some(&room.widget));
        let said: Rc<RefCell<Vec<String>>> = Rc::default();
        room.on_act({
            let said = Rc::clone(&said);
            move |a| {
                if let Act::Say(text) = a {
                    said.borrow_mut().push(text);
                }
            }
        });
        (room, said, window)
    }

    fn type_and_send(room: &Room, text: &str) {
        room.column.send_wait.entry.set_text(text);
        room.column.send_wait.entry.emit_activate();
    }

    fn wait_state(seconds: u32) -> Event {
        Event::RoomChatState(RoomChatState {
            max_length: 500,
            muted: Vec::new(),
            wait_seconds: seconds,
            react_wait_seconds: 0,
            hidden: false,
        })
    }

    #[test]
    fn a_refused_line_stays_in_the_field_with_the_wait() {
        run(|| {
            let (room, said, _window) = room();
            type_and_send(&room, "fourth line");
            assert_eq!(*said.borrow(), ["fourth line"]);
            room.heard(&Event::RoomChatRefused(RoomChatRefusal::Wait { seconds: 3 }));
            let column = &room.column;
            assert_eq!(
                column.send_wait.entry.text(),
                "fourth line",
                "the refused line is kept"
            );
            assert!(
                column.send_wait.label.property::<bool>("visible"),
                "Send waits, and says so"
            );
            assert_eq!(column.send_wait.label.label(), kaeri_i18n::t::room_chat_wait(3));
            assert!(!column.send_wait.button.is_sensitive(), "Send is off while it waits");
            // Return while it waits keeps the line and sends nothing.
            column.send_wait.entry.emit_activate();
            assert_eq!(said.borrow().len(), 1);
            assert_eq!(column.send_wait.entry.text(), "fourth line");
        });
    }

    #[test]
    fn a_line_typed_while_send_waits_is_kept_and_not_sent() {
        run(|| {
            let (room, said, _window) = room();
            room.heard(&wait_state(4));
            type_and_send(&room, "too soon");
            assert!(said.borrow().is_empty(), "nothing goes while Send waits");
            assert_eq!(room.column.send_wait.entry.text(), "too soon");
            assert_eq!(room.column.send_wait.label.label(), kaeri_i18n::t::room_chat_wait(4));
            room.heard(&wait_state(0));
            assert!(
                !room.column.send_wait.label.property::<bool>("visible"),
                "the wait is over"
            );
            assert!(room.column.send_wait.button.is_sensitive());
            room.column.send_wait.entry.emit_activate();
            assert_eq!(*said.borrow(), ["too soon"]);
            assert_eq!(
                room.column.send_wait.entry.text(),
                "",
                "a line that went clears the field"
            );
        });
    }

    #[test]
    fn the_field_takes_the_room_s_longest_line_and_counts_the_last_20() {
        run(|| {
            let (room, _, _window) = room();
            let column = &room.column;
            assert_eq!(
                column.send_wait.entry.max_length(),
                500,
                "the engine would cut a longer paste"
            );
            column.send_wait.entry.set_text(&"a".repeat(479));
            assert!(!column.send_wait.label.property::<bool>("visible"), "21 left: no count");
            column.send_wait.entry.set_text(&"a".repeat(485));
            assert!(column.send_wait.label.property::<bool>("visible"));
            assert_eq!(column.send_wait.label.label(), "15");
            column.send_wait.entry.set_text(&"a".repeat(600));
            assert_eq!(column.send_wait.entry.text().chars().count(), 500);
            assert_eq!(column.send_wait.label.label(), "0");
        });
    }

    #[test]
    fn leave_is_away_while_an_invite_shows() {
        run(|| {
            let (room, _, _window) = room();
            room.heard(&Event::RoomJoined(kaeri_model::room::RoomView {
                room_id: "r1".into(),
                ..kaeri_model::room::RoomView::default()
            }));
            assert!(room.column.leave.property::<bool>("visible"), "in a room, Leave is there");
            room.peek("kaeri://room#k");
            room.heard(&Event::RoomGlimpse(kaeri_model::room::RoomGlimpse {
                room_id: None,
                by: None,
                members: Vec::new(),
                room_episode: None,
                playing: false,
                full: false,
                invite: Some("kaeri://room#k".into()),
            }));
            assert!(
                !room.column.leave.property::<bool>("visible"),
                "over the room, Leave would leave the room, not the invite"
            );
            assert_eq!(room.column.heading.label(), kaeri_i18n::t::room_invitation());
        });
    }

    #[test]
    fn reading_back_is_left_where_it_is() {
        assert!(super::at_end(400.0, 200.0, 600.0));
        assert!(super::at_end(397.0, 200.0, 600.0), "a few pixels off is still the end");
        assert!(!super::at_end(100.0, 200.0, 600.0));
    }

    /// F112's capture: the driver's `feed` dump reads a fed conversation as it is, following at
    /// the end, and not following once the reader scrolls back.
    #[test]
    fn the_feed_dump_reads_a_fed_conversation() {
        run(|| {
            let (room, _, window) = room();
            window.set_default_size(360, 600);
            window.present();
            let column = &room.column;
            // Two lines: the feed sits at the view's end.
            let short: Vec<ConvLine> =
                (0..2).map(|n| ConvLine::System(format!("Ada paused at 0:{n:02}"))).collect();
            column.show_conversation(&short);
            crate::gtk_test::pump(300);
            let dump = column.feed_dump();
            let (_, bottom) = dump.last_due.expect("the last line has bounds");
            assert!(
                (bottom - dump.page as f32).abs() <= 0.5,
                "a short feed at the end: {dump}"
            );
            let lines: Vec<ConvLine> =
                (0..40).map(|n| ConvLine::System(format!("Ada paused at 0:{n:02}"))).collect();
            column.show_conversation(&lines);
            crate::gtk_test::pump(300);
            let dump = column.feed_dump();
            assert_eq!(dump.rows, 40);
            assert_eq!(dump.last, "Ada paused at 0:39");
            assert!(dump.follow, "following: {dump}");
            assert!(super::at_end(dump.value, dump.page, dump.upper), "at the end: {dump}");
            let (top, bottom) = dump.last_due.expect("the last line has bounds");
            assert!(
                top >= 0.0 && bottom <= dump.page as f32 + 0.5,
                "the last line in view: {dump}"
            );
            assert!(dump.to_string().contains("rows=40 last=\"Ada paused at 0:39\""), "{dump}");
            column.conv_scroll.vadjustment().set_value(0.0);
            crate::gtk_test::pump(50);
            let back = column.feed_dump();
            assert!(!back.follow, "reading back: {back}");
            assert_eq!(back.value, 0.0);
            window.destroy();
        });
    }

    #[test]
    fn the_last_line_stays_in_view_when_the_members_list_grows() {
        run(|| {
            let (room, _, window) = room();
            window.set_default_size(360, 600);
            window.present();
            let column = &room.column;
            let said = |n: usize| ConvLine::Said {
                who: "Mika".into(),
                text: format!("line {n}"),
                you: false,
            };
            let mut lines: Vec<ConvLine> = (0..40).map(said).collect();
            column.show_conversation(&lines);
            crate::gtk_test::pump(200);
            let adj = column.conv_scroll.vadjustment();
            let end = |adj: &gtk::Adjustment| {
                super::at_end(adj.value(), adj.page_size(), adj.upper())
            };
            assert!(end(&adj), "the newest line in view");
            // The members list takes a row (someone joins): the view shrinks under the reader.
            // As in a room: the row and the line arrive in the same turn of the main loop.
            column.list.set_size_request(-1, column.list.height() + 120);
            lines.push(said(40));
            column.show_conversation(&lines);
            crate::gtk_test::pump(200);
            assert!(end(&adj), "still following after the view shrank (F53)");
            // Reading back: a new line leaves the reader where they are.
            adj.set_value(0.0);
            crate::gtk_test::pump(50);
            lines.push(said(41));
            column.show_conversation(&lines);
            crate::gtk_test::pump(200);
            assert_eq!(adj.value(), 0.0, "reading back stays put");
            window.destroy();
        });
    }

    /// F112: while a video plays, the window draws a frame on every tick, and GTK's redraw
    /// outranks an ordinary idle. The feed's end-follow still lands while frames keep coming.
    #[test]
    fn the_feed_follows_new_lines_while_a_video_plays() {
        run(|| {
            let (room, _, window) = room();
            window.set_default_size(360, 600);
            window.present();
            let column = &room.column;
            let said = |n: usize| ConvLine::Said {
                who: "Mika".into(),
                text: format!("line {n}"),
                you: false,
            };
            let mut lines: Vec<ConvLine> = (0..40).map(said).collect();
            column.show_conversation(&lines);
            crate::gtk_test::pump(200);
            let adj = column.conv_scroll.vadjustment();
            let end = |adj: &gtk::Adjustment| {
                super::at_end(adj.value(), adj.page_size(), adj.upper())
            };
            assert!(end(&adj), "the newest line in view");
            // A playing video: a frame is always due, and GTK's redraw (GDK_PRIORITY_REDRAW,
            // HIGH_IDLE + 20) is ready on every turn of the main loop, so nothing below it runs.
            let playing = Rc::new(Cell::new(true));
            glib::idle_add_local_full(
                glib::Priority::from(glib::ffi::G_PRIORITY_HIGH_IDLE + 20),
                {
                    let playing = Rc::clone(&playing);
                    move || {
                        std::thread::sleep(std::time::Duration::from_millis(4));
                        if playing.get() {
                            glib::ControlFlow::Continue
                        } else {
                            glib::ControlFlow::Break
                        }
                    }
                },
            );
            crate::gtk_test::pump(100);
            for n in 40..44 {
                lines.push(said(n));
                column.show_conversation(&lines);
                crate::gtk_test::pump(150);
            }
            let followed = crate::gtk_test::pump_until(1_000, || end(&adj));
            playing.set(false);
            assert!(followed, "the newest line in view while the video plays (F112)");
            window.destroy();
        });
    }

    /// The conversation's last row: a line of yours no relay echoed, with Try again (F60).
    #[test]
    fn a_line_no_relay_echoed_says_so_with_try_again() {
        run(|| {
            let (room, said, _window) = room();
            let conversation = |failed: Option<&str>| {
                Event::RoomChat(kaeri_model::room::RoomConversation {
                    lines: Vec::new(),
                    marks: Vec::new(),
                    failed: failed.map(str::to_owned),
                })
            };
            room.heard(&conversation(Some("see you at the end")));
            let last = room.column.conv.last_child().expect("a row for the failed line");
            let mut labels = Vec::new();
            let mut again = None;
            let mut stack = vec![last];
            while let Some(w) = stack.pop() {
                if let Some(l) = w.downcast_ref::<gtk::Label>() {
                    labels.push(l.label().to_string());
                }
                if let Some(b) = w.downcast_ref::<gtk::Button>()
                    && b.label().as_deref() == Some(kaeri_i18n::t::action_try_again().as_str())
                {
                    again = Some(b.clone());
                }
                let mut child = w.first_child();
                while let Some(c) = child {
                    child = c.next_sibling();
                    stack.push(c);
                }
            }
            assert!(
                labels.contains(&kaeri_i18n::t::room_chat_not_sent()),
                "it says Couldn't send: {labels:?}"
            );
            let again = again.expect("Try again");
            again.emit_clicked();
            assert_eq!(*said.borrow(), ["see you at the end"], "Try again sends it again");
            room.heard(&conversation(None));
            assert!(room.column.conv.last_child().is_none(), "sent: the row goes");
        });
    }

    #[test]
    fn new_lines_are_added_under_the_ones_shown() {
        run(|| {
            let (room, _, _window) = room();
            let column = &room.column;
            let said =
                |t: &str| ConvLine::Said { who: "Mika".into(), text: t.into(), you: false };
            column.show_conversation(&[said("one"), said("two")]);
            let first = column.conv.first_child();
            column.show_conversation(&[said("one"), said("two"), said("three")]);
            assert_eq!(column.conv.first_child(), first, "the lines shown stay as they are");
            let mut n = 0;
            let mut child = column.conv.first_child();
            while let Some(c) = child {
                n += 1;
                child = c.next_sibling();
            }
            assert_eq!(n, 3);
        });
    }

    #[test]
    fn a_line_that_went_is_not_put_back_by_a_later_wait() {
        run(|| {
            let (room, said, _window) = room();
            type_and_send(&room, "third line");
            room.heard(&wait_state(5));
            assert_eq!(*said.borrow(), ["third line"]);
            assert_eq!(
                room.column.send_wait.entry.text(),
                "",
                "the third line went: the field stays clear"
            );
        });
    }

    /// Whether `root` shows a label reading `text`: it and every parent up to `root` marked visible (the window is never shown).
    fn shows_text(root: &gtk::Widget, text: &str) -> bool {
        let mut next = root.first_child();
        while let Some(w) = next {
            if w.get_visible()
                && (w.downcast_ref::<gtk::Label>().is_some_and(|l| l.label() == text)
                    || shows_text(&w, text))
            {
                return true;
            }
            next = w.next_sibling();
        }
        false
    }

    /// F84: before joining, the invitation shows "The chat opens when you join" where the chat
    /// field goes, as Android's and Apple's; joined, the field is back.
    #[test]
    fn an_invitation_says_the_chat_opens_on_join_in_place_of_the_field() {
        use crate::room::{fixture, words::Moves};
        run(|| {
            let (room, _, _window) = room();
            let column = &room.column;
            let root = column.widget.clone().upcast::<gtk::Widget>();
            let opens = kaeri_i18n::t::room_chat_opens();
            column.show(&fixture::view("invited"), &Moves::default(), fixture::NOW);
            assert!(!column.field.get_visible(), "no chat field before joining");
            assert!(shows_text(&root, &opens), "the line says when the chat opens");
            column.set_chat_hidden(true);
            assert!(shows_text(&root, &opens), "with Hide chat too, as Android's");
            column.set_chat_hidden(false);
            column.show(&fixture::view(""), &Moves::default(), fixture::NOW);
            assert!(column.field.get_visible(), "joined: the field is back");
            assert!(!shows_text(&root, &opens));
        });
    }
}
