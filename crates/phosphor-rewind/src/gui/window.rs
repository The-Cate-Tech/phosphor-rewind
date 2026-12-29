// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
use crate::theme::Themer;
use crate::{dialogs, files, system, with_window, work};
use adw::prelude::*;
use gtk::{gio, glib};
use phosphor_rewind::bus::{self, Bus, Request};
use phosphor_rewind::settings::Settings;
use phosphor_rewind::timeline::{Moment, Timeline};
use phosphor_rewind::{backup, demo, log, APP_ID, BYLINE, VERSION};
use rewind_core::etc::Store;
use rewind_core::text::{day, now};
use rewind_core::undo;
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub struct Window {
    pub app: adw::Application,
    pub win: adw::ApplicationWindow,
    pub toasts: adw::ToastOverlay,
    pub settings: RefCell<Settings>,
    pub themer: Themer,
    pub bus: RefCell<Option<Bus>>,
    pub time: RefCell<Rc<Timeline>>,
    /// Something is being changed right now. The window stays until it's done.
    pub busy: Cell<bool>,
    pub views: adw::ViewStack,
    pub split: adw::NavigationSplitView,
    pub list: gtk::ListBox,
    pub detail: gtk::ScrolledWindow,
    pub detail_page: adw::NavigationPage,
    pub files: gtk::ScrolledWindow,
    pub running: RefCell<Option<files::Running>>,
    empty: gtk::Stack,
}

pub fn text(s: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(s).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).build();
    class.split(' ').filter(|c| !c.is_empty()).for_each(|c| l.add_css_class(c));
    l
}

pub fn dot(class: &str) -> gtk::Box {
    let d = gtk::Box::builder().valign(gtk::Align::Center).halign(gtk::Align::Center).build();
    d.add_css_class("dot");
    d.add_css_class(class);
    d
}

pub fn button(label: &str, class: &str, f: impl Fn(&gtk::Button) + 'static) -> gtk::Button {
    let b = gtk::Button::with_label(label);
    class.split(' ').filter(|c| !c.is_empty()).for_each(|c| b.add_css_class(c));
    b.connect_clicked(f);
    b
}

/// The page every part of the window scrolls in.
pub fn page() -> (adw::Clamp, gtk::Box) {
    let b = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_start(22)
        .margin_end(22)
        .margin_top(18)
        .margin_bottom(26)
        .build();
    (adw::Clamp::builder().maximum_size(760).child(&b).build(), b)
}

impl Window {
    pub fn new(app: &adw::Application) -> Rc<Window> {
        let (settings, trouble) = if demo::on() {
            (demo::settings(), None)
        } else {
            match Settings::read() {
                Ok(s) => (s, None),
                Err(e) => (Settings::default(), Some(e)),
            }
        };
        let themer = Themer::install();
        themer.apply(&settings.look);

        let win = adw::ApplicationWindow::builder()
            .application(app)
            .title("Phosphor Rewind")
            .default_width(1060)
            .default_height(740)
            .width_request(360)
            .height_request(420)
            .build();
        let views = adw::ViewStack::new();
        let header = adw::HeaderBar::new();
        let switch = adw::ViewSwitcher::builder().stack(&views).policy(adw::ViewSwitcherPolicy::Wide).build();
        header.set_title_widget(Some(&switch));
        let menu = gio::Menu::new();
        let part = |rows: &[(&str, &str)]| {
            let m = gio::Menu::new();
            rows.iter().for_each(|(l, a)| m.append(Some(l), Some(a)));
            m
        };
        menu.append_section(
            None,
            &part(&[("Save the settings now\u{2026}", "win.save"), ("Look again", "win.reload"), ("What Rewind changed", "win.history")]),
        );
        menu.append_section(None, &part(&[("Settings", "win.settings"), ("Keyboard shortcuts", "win.keys"), ("About Phosphor Rewind", "win.about")]));
        header.pack_end(&gtk::MenuButton::builder().icon_name("open-menu-symbolic").menu_model(&menu).primary(true).tooltip_text("Menu").build());

        // Your system: the timeline, and one moment of it.
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).build();
        list.add_css_class("navigation-sidebar");
        list.set_header_func(|r, before| {
            let d = |r: &gtk::ListBoxRow| r.widget_name().split('|').nth(1).unwrap_or("").to_string();
            let mine = d(r);
            r.set_header((before.map(d).as_ref() != Some(&mine)).then(|| text(&mine.to_uppercase(), "day")).as_ref());
        });
        let detail = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
        let back = gtk::Button::builder()
            .label("Back to the timeline")
            .halign(gtk::Align::Start)
            .visible(false)
            .margin_start(10)
            .margin_top(8)
            .css_classes(["flat"])
            .build();
        let right = gtk::Box::new(gtk::Orientation::Vertical, 0);
        right.append(&back);
        right.append(&detail);
        let detail_page = adw::NavigationPage::builder().title("Details").child(&right).build();
        let side = gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
        let split = adw::NavigationSplitView::builder()
            .sidebar(&adw::NavigationPage::builder().title("Timeline").child(&side).build())
            .content(&detail_page)
            .min_sidebar_width(280.0)
            .max_sidebar_width(400.0)
            .sidebar_width_fraction(0.36)
            .build();
        split.bind_property("collapsed", &back, "visible").sync_create().build();
        let s = split.clone();
        back.connect_clicked(move |_| s.set_show_content(false));
        let empty = gtk::Stack::new();
        empty.add_named(&adw::StatusPage::builder().title("Reading the update history\u{2026}").icon_name(APP_ID).build(), Some("wait"));
        empty.add_named(&split, Some("time"));
        let files = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
        views.add_titled_with_icon(&empty, Some("system"), "Your system", "document-open-recent-symbolic");
        views.add_titled_with_icon(&files, Some("files"), "Your files", "folder-symbolic");

        let foot = gtk::Box::builder().spacing(8).margin_start(8).margin_end(12).margin_top(2).margin_bottom(3).build();
        let version = gtk::Button::builder()
            .label(format!("Phosphor Rewind {VERSION}"))
            .tooltip_text("Check for updates")
            .css_classes(["flat", "by-line"])
            .build();
        dialogs::update_button(&version);
        foot.append(&version);
        let by = text(BYLINE, "by-line");
        by.set_hexpand(true);
        by.set_halign(gtk::Align::End);
        by.set_wrap(false);
        by.set_ellipsize(gtk::pango::EllipsizeMode::End);
        foot.append(&by);

        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&views));
        view.add_bottom_bar(&foot);
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&view));
        win.set_content(Some(&toasts));
        let narrow = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 720sp").unwrap());
        narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
        narrow.add_setter(&switch, "policy", Some(&adw::ViewSwitcherPolicy::Narrow.to_value()));
        win.add_breakpoint(narrow);

        let w = Rc::new(Window {
            app: app.clone(),
            win,
            toasts,
            settings: RefCell::new(settings),
            themer,
            bus: RefCell::default(),
            time: RefCell::default(),
            busy: Cell::new(false),
            views,
            split,
            list,
            detail,
            detail_page,
            files,
            running: RefCell::default(),
            empty,
        });
        w.wire();
        w.reload(None);
        files::fill(&w);
        if let Some(e) = trouble {
            dialogs::tell(&w, "The settings can't be read", &format!("{e}\n\nBackups don't run until that's solved. Rewind left the file as it is."));
        } else if w.settings.borrow().bus {
            if let Err(e) = w.link(true) {
                w.say(&format!("Phosphor Link is off: {e}"));
            }
        }
        w
    }

    fn wire(self: &Rc<Self>) {
        let act = |name: &str, keys: &[&str], f: fn(&Rc<Window>)| {
            let a = gio::SimpleAction::new(name, None);
            let w = Rc::downgrade(self);
            a.connect_activate(move |_, _| {
                if let Some(w) = w.upgrade() {
                    f(&w);
                }
            });
            self.win.add_action(&a);
            self.app.set_accels_for_action(&format!("win.{name}"), keys);
        };
        act("save", &["<Ctrl>s"], dialogs::save);
        act("reload", &["<Ctrl>r", "F5"], |w| w.reload(None));
        act("backup", &["<Ctrl>b"], files::start);
        act("system", &["<Alt>1"], |w| w.views.set_visible_child_name("system"));
        act("files", &["<Alt>2"], |w| w.views.set_visible_child_name("files"));
        act("history", &["<Ctrl>h"], dialogs::history);
        act("settings", &["<Ctrl>comma"], dialogs::settings);
        act("keys", &["<Ctrl>question"], dialogs::keys);
        act("about", &["F1"], dialogs::about);
        act("close", &["<Ctrl>w", "<Ctrl>q"], |w| w.win.close());

        let w = Rc::downgrade(self);
        self.list.connect_row_selected(move |_, r| {
            if let (Some(w), Some(r)) = (w.upgrade(), r) {
                w.show_row(r);
            }
        });
        let w = Rc::downgrade(self);
        self.list.connect_row_activated(move |_, _| {
            if let Some(w) = w.upgrade() {
                w.split.set_show_content(true);
            }
        });
        let w = Rc::downgrade(self);
        self.win.connect_close_request(move |_| {
            let Some(w) = w.upgrade() else { return glib::Propagation::Proceed };
            if w.busy.get() {
                w.say("A change is still being made. Close Rewind when it's done.");
                return glib::Propagation::Stop;
            }
            // A stopped backup keeps what it has; the timer takes it up again.
            if let Some(r) = w.running.borrow().as_ref() {
                r.stop.stop();
            }
            glib::Propagation::Proceed
        });
        // The timer may have made a backup meanwhile.
        let w = Rc::downgrade(self);
        self.win.connect_is_active_notify(move |x| {
            if let Some(w) = w.upgrade().filter(|w| x.is_active() && w.running.borrow().is_none()) {
                files::fill(&w);
            }
        });
    }

    pub fn say(&self, t: &str) {
        self.toasts.add_toast(adw::Toast::builder().title(glib::markup_escape_text(t)).timeout(6).build());
    }

    /// Read everything again; `choose` is a row's name.
    pub fn reload(self: &Rc<Self>, choose: Option<String>) {
        let w = self.clone();
        let old = self.list.selected_row().map(|r| r.widget_name().split('|').next().unwrap_or("").to_string());
        let read = || if demo::on() { Ok(demo::timeline()) } else { Timeline::read(&Store::default()) };
        work(read, move |r| match r {
            Ok(t) => {
                *w.time.borrow_mut() = Rc::new(t);
                w.fill(choose.or(old));
                w.empty.set_visible_child_name("time");
            }
            Err(e) => {
                let p =
                    adw::StatusPage::builder().icon_name(APP_ID).title("There's no timeline here").description(glib::markup_escape_text(&e)).build();
                if let Some(old) = w.empty.child_by_name("none") {
                    w.empty.remove(&old);
                }
                w.empty.add_named(&p, Some("none"));
                w.empty.set_visible_child_name("none");
            }
        });
    }

    fn fill(self: &Rc<Self>, choose: Option<String>) {
        self.list.remove_all();
        let t = self.time.borrow().clone();
        for m in t.moments().iter().take(400) {
            let (id, class, title, sub) = system::moment(m);
            let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            b.append(&dot(class));
            let x = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).build();
            x.append(&text(&title, "row-title"));
            x.append(&text(&sub, "caption dim-label"));
            b.append(&x);
            let r = gtk::ListBoxRow::builder().child(&b).name(format!("{id}|{}", day(m.time()))).build();
            r.update_property(&[gtk::accessible::Property::Label(&format!("{title}. {sub}"))]);
            self.list.append(&r);
        }
        let mut i = 0;
        let mut at = 0;
        while let Some(r) = self.list.row_at_index(i) {
            if choose.as_deref() == r.widget_name().split('|').next() {
                at = i;
            }
            i += 1;
        }
        if let Some(r) = self.list.row_at_index(at) {
            self.list.select_row(Some(&r));
        } else {
            self.detail.set_child(Some(&adw::StatusPage::builder().title("Nothing yet").description("The first update will show up here.").build()));
        }
        self.split.set_show_content(false);
    }

    fn show_row(self: &Rc<Self>, r: &gtk::ListBoxRow) {
        let name = r.widget_name();
        let id = name.split('|').next().unwrap_or("");
        let t = self.time.borrow().clone();
        let m = t.moments().into_iter().find(|m| system::moment(m).0 == id);
        match m {
            Some(Moment::Update(u)) => {
                self.detail_page.set_title(&u.title());
                system::update(self, &u);
            }
            Some(Moment::Point(p)) => {
                self.detail_page.set_title("Saved settings");
                system::point(self, &p);
            }
            None => {}
        }
        self.detail.vadjustment().set_value(0.0);
    }

    pub fn copy(&self, t: &str) {
        self.win.clipboard().set_text(t);
        self.say("Copied");
    }

    // ---- Phosphor Link ---------------------------------------------------------------

    pub fn link(&self, on: bool) -> Result<(), String> {
        *self.bus.borrow_mut() = None;
        if on {
            *self.bus.borrow_mut() = Some(Bus::start(|r| with_window(move |w| w.answer(r)))?);
        }
        Ok(())
    }

    fn answer(self: &Rc<Self>, r: Request) {
        let t = self.time.borrow().clone();
        let id = r.args["update"].as_i64().unwrap_or(-1);
        let a = match r.tool.as_str() {
            "timeline" => {
                let n = r.args["limit"].as_u64().unwrap_or(20).clamp(1, 100) as usize;
                bus::ok(json!({
                    "updates": t.updates.iter().take(n).map(|u| json!({ "update": u.id, "time": u.begin, "what": u.title(), "notable": u.notable(), "by": u.by(), "worked": u.worked })).collect::<Vec<_>>(),
                    "saved_settings": t.points.iter().rev().take(n).collect::<Vec<_>>(),
                }))
            }
            "update_details" => match t.update(id).cloned() {
                None => bus::err("No update has that number. Use timeline first"),
                Some(u) => {
                    let t = Timeline::clone(&t);
                    work(
                        move || {
                            let plan = undo::installed().and_then(|i| undo::plan(&t.updates, u.id, &i, &undo::running_kernel()));
                            json!({ "update": u, "settings_changed": t.settings_of(&u, &Store::default()).map(|x| x.2), "undo": plan.ok() })
                        },
                        move |v| {
                            let _ = r.reply.send(bus::ok(v));
                        },
                    );
                    return;
                }
            },
            "propose_undo" if t.update(id).is_none() => bus::err("No update has that number. Use timeline first"),
            "propose_undo" => {
                self.views.set_visible_child_name("system");
                self.reload(Some(format!("u{id}")));
                self.split.set_show_content(true);
                self.win.present();
                self.say(&format!("Phosphor suggests undoing update #{id}. Look at it, then decide."));
                bus::ok(json!({ "shown": true, "undone": false }))
            }
            "backup_status" => bus::ok(json!(backup::status(&self.settings.borrow(), &log::read(), now()))),
            t => bus::err(format!("no such tool: {t}")),
        };
        let _ = r.reply.send(a);
    }
}
