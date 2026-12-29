// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Your files: how the backup stands, running it, and looking inside.

use crate::dialogs::{row, rows, sheet, tell};
use crate::window::{button, dot, page, text, Window};
use crate::{setup, with_window, work};
use adw::prelude::*;
use gtk::gio;
use phosphor_rewind::backup::{self, Mood};
use phosphor_rewind::restic::{Fail, Node, Snapshot, Stop};
use phosphor_rewind::settings::{Every, Settings};
use phosphor_rewind::{demo, log, schedule, APP_ID};
use rewind_core::text::{count, now, size, tame, when};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

pub struct Running {
    pub stop: Stop,
    pub bar: gtk::ProgressBar,
    pub line: gtk::Label,
}

pub fn fill(w: &Rc<Window>) {
    let s = w.settings.borrow().clone();
    if s.target.is_none() {
        let b = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).halign(gtk::Align::Center).build();
        let (w1, w2) = (w.clone(), w.clone());
        b.append(&button("Set up backups", "pill suggested-action", move |_| setup::open(&w1, false)));
        b.append(&button("I already have a backup", "pill flat", move |_| setup::open(&w2, true)));
        let p = adw::StatusPage::builder()
            .icon_name(APP_ID)
            .title("Your files aren't backed up")
            .description("Rewind copies them, encrypted, to another drive or your NAS, and proves once a month that they come back.")
            .child(&b)
            .build();
        w.files.set_child(Some(&p));
        return;
    }
    let events = if demo::on() { demo::events() } else { log::read() };
    let st = backup::status(&s, &events, now());
    let (c, b) = page();
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    head.append(&dot(match st.mood {
        Mood::Good => "good",
        Mood::Waiting => "waiting",
        Mood::Poor => "poor",
        Mood::NotSetUp => "none",
    }));
    head.append(&text(&st.title, "title-2"));
    let card = gtk::Box::new(gtk::Orientation::Vertical, 10);
    card.add_css_class("sheet");
    card.append(&head);
    card.append(&text(&st.detail, ""));
    if !demo::on() && s.every != Every::Off && !schedule::on() {
        card.append(&text("The timer isn't running, so nothing happens by itself.", "warn"));
        let w1 = w.clone();
        let go = button("Start the timer", "", move |_| match schedule::set(true) {
            Ok(()) => fill(&w1),
            Err(e) => tell(&w1, "That didn't work", &e),
        });
        go.set_halign(gtk::Align::Start);
        card.append(&go);
    }
    b.append(&card);

    let run = w.running.borrow();
    if let Some(r) = run.as_ref() {
        r.bar.unparent();
        r.line.unparent();
        let x = gtk::Box::new(gtk::Orientation::Vertical, 8);
        x.append(&r.bar);
        x.append(&r.line);
        let stop = r.stop.clone();
        let q = button("Stop", "", move |q| {
            stop.stop();
            q.set_sensitive(false);
        });
        q.set_halign(gtk::Align::Start);
        x.append(&q);
        b.append(&x);
    } else {
        let acts = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .column_spacing(8)
            .row_spacing(8)
            .min_children_per_line(1)
            .max_children_per_line(3)
            .build();
        let (w1, w2, w3) = (w.clone(), w.clone(), w.clone());
        acts.insert(&button("Back up now", "suggested-action", move |_| start(&w1)), -1);
        acts.insert(&button("Bring files back\u{2026}", "", move |_| browse(&w2)), -1);
        acts.insert(&button("Test a restore", "", move |_| prove(&w3)), -1);
        b.append(&acts);
    }

    b.append(&text("HOW IT'S SET UP", "section"));
    let l = rows();
    l.append(&row("Where", &st.place.clone().unwrap_or_default()));
    let every = adw::ComboRow::builder().title("How often").model(&gtk::StringList::new(&Every::ALL.map(|e| e.1))).build();
    every.set_selected(Every::ALL.iter().position(|e| e.0 == s.every).unwrap_or(0) as u32);
    let w1 = w.clone();
    every.connect_selected_notify(move |r| {
        let e = Every::ALL[(r.selected() as usize).min(3)].0;
        w1.settings.borrow_mut().every = e;
        if demo::on() {
            return;
        }
        let x = w1.settings.borrow().save().and_then(|_| schedule::set(e != Every::Off));
        if let Err(e) = x {
            tell(&w1, "That didn't work", &e);
        }
    });
    l.append(&every);
    let f = row("Folders", &s.folders.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join(", "));
    f.set_activatable(true);
    f.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    let w1 = w.clone();
    f.connect_activated(move |_| folders(&w1));
    l.append(&f);
    let k = row("Recovery code", "The only key to the backup. Keep a copy away from this PC");
    let w1 = w.clone();
    k.add_suffix(&button("Show\u{2026}", "flat", move |_| setup::show_code(&w1)));
    l.append(&k);
    l.append(&row(
        "Last restore test that worked",
        &st.last_proof.map_or("None yet. The first one runs by itself after the first backup".into(), when),
    ));
    b.append(&l);

    let recent: Vec<_> = events.iter().rev().take(12).collect();
    if !recent.is_empty() {
        b.append(&text("LATELY", "section"));
        let l = rows();
        for e in recent {
            let k = match (e.kind.as_str(), e.worked) {
                ("backup", true) => "Backed up",
                ("backup", _) => "No backup",
                ("proof", true) => "Restore test passed",
                ("proof", _) => "Restore test failed",
                (_, true) => "Brought back",
                _ => "Not brought back",
            };
            let r = row(&format!("{k}, {}", when(e.time)), &tame(&e.text));
            r.add_prefix(&dot(if e.worked && e.skipped.is_empty() { "good" } else { "waiting" }));
            if !e.skipped.is_empty() {
                let (w1, s) = (w.clone(), e.skipped.clone());
                r.add_suffix(&button("What's missing", "flat", move |_| {
                    tell(
                        &w1,
                        "These couldn't be read",
                        &format!(
                            "{}\n\nUsually they belong to another account, or were being written.",
                            s.iter().take(25).map(|x| tame(x)).collect::<Vec<_>>().join("\n")
                        ),
                    )
                }));
            }
            l.append(&r);
        }
        b.append(&l);
    }
    let w1 = w.clone();
    let leave = button("Stop using this backup\u{2026}", "flat", move |_| setup::leave(&w1));
    leave.set_halign(gtk::Align::Start);
    b.append(&leave);
    let at = w.files.vadjustment().value();
    w.files.set_child(Some(&c));
    w.files.vadjustment().set_value(at);
}

fn begin(w: &Rc<Window>, first: &str) -> Option<Stop> {
    if w.running.borrow().is_some() {
        w.say("Rewind is already working on the backup.");
        return None;
    }
    if w.settings.borrow().target.is_none() {
        setup::open(w, false);
        return None;
    }
    if demo::on() {
        w.say("This is the demo, so nothing is copied.");
        return None;
    }
    let stop = Stop::default();
    let r = Running { stop: stop.clone(), bar: gtk::ProgressBar::new(), line: text(first, "dim-label") };
    *w.running.borrow_mut() = Some(r);
    w.views.set_visible_child_name("files");
    fill(w);
    Some(stop)
}

fn end(w: &Rc<Window>) {
    *w.running.borrow_mut() = None;
    fill(w);
}

pub fn start(w: &Rc<Window>) {
    let Some(stop) = begin(w, "Looking at your files") else { return };
    let (s, w1): (Settings, _) = (w.settings.borrow().clone(), w.clone());
    let mut last = std::time::Instant::now();
    work(
        move || {
            backup::run(&s, &stop, |f, done, all| {
                if last.elapsed().as_millis() > 150 {
                    last = std::time::Instant::now();
                    with_window(move |w| {
                        if let Some(r) = w.running.borrow().as_ref() {
                            r.bar.set_fraction(f.clamp(0.0, 1.0));
                            r.line.set_label(&format!("{} of {}", size(done), size(all)));
                        }
                    });
                }
            })
        },
        move |r| {
            end(&w1);
            match r {
                Ok(c) => w1.say(&format!("Backed up. {} new or changed.", count((c.new + c.changed) as usize, "file"))),
                Err(Fail::Stopped) => w1.say(&Fail::Stopped.to_string()),
                Err(e) => tell(&w1, "No backup was made", &e.to_string()),
            }
        },
    );
}

fn prove(w: &Rc<Window>) {
    let Some(stop) = begin(w, "Getting ready") else { return };
    if let Some(r) = w.running.borrow().as_ref() {
        let b = r.bar.clone();
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(150), move || {
            b.pulse();
            if b.root().is_some() {
                gtk::glib::ControlFlow::Continue
            } else {
                gtk::glib::ControlFlow::Break
            }
        });
    }
    let (s, w1) = (w.settings.borrow().clone(), w.clone());
    work(
        move || {
            backup::prove(&s, &stop, |t| {
                let t = t.to_string();
                with_window(move |w| {
                    if let Some(r) = w.running.borrow().as_ref() {
                        r.line.set_label(&t);
                    }
                })
            })
        },
        move |r| {
            end(&w1);
            match r {
                Ok(p) => tell(&w1, "The backup works", &format!("{}.", backup::words(&p))),
                Err(Fail::Stopped) => {}
                Err(e) => tell(&w1, "The restore test failed", &e.to_string()),
            }
        },
    );
}

fn folders(w: &Rc<Window>) {
    let (d, b) = sheet("What's in the backup", 560);
    b.append(&text("FOLDERS", "section"));
    let l = rows();
    let s = w.settings.borrow().clone();
    let keep = {
        let (w, d) = (w.clone(), d.clone());
        move |f: &dyn Fn(&mut Settings)| {
            f(&mut w.settings.borrow_mut());
            if !demo::on() {
                if let Err(e) = w.settings.borrow().save() {
                    tell(&w, "That couldn't be saved", &e);
                }
            }
            d.close();
            fill(&w);
            folders(&w);
        }
    };
    for f in &s.folders {
        let r = row(&f.display().to_string(), if f.is_dir() || demo::on() { "" } else { "This folder doesn't exist now" });
        if s.folders.len() > 1 {
            let (k, f) = (keep.clone(), f.clone());
            r.add_suffix(&button("Leave out", "flat", move |_| k(&|s| s.folders.retain(|x| *x != f))));
        }
        l.append(&r);
    }
    b.append(&l);
    let (w1, k) = (w.clone(), keep.clone());
    let add = button("Add a folder\u{2026}", "", move |_| {
        let k = k.clone();
        gtk::FileDialog::builder().title("Add a folder to the backup").build().select_folder(Some(&w1.win), gio::Cancellable::NONE, move |r| {
            if let Some(p) = r.ok().and_then(|f| f.path()) {
                k(&|s| {
                    if !s.folders.contains(&p) {
                        s.folders.push(p.clone());
                    }
                });
            }
        });
    });
    add.set_halign(gtk::Align::Start);
    b.append(&add);
    b.append(&text("LEFT OUT", "section"));
    b.append(&text(
        "One per line: a full path, or a name that's left out everywhere. Caches, the trash and downloaded games are already in the list.",
        "dim-label",
    ));
    let t = gtk::TextView::builder().top_margin(8).bottom_margin(8).left_margin(10).right_margin(10).build();
    t.add_css_class("code");
    t.buffer().set_text(&s.leave_out.join("\n"));
    let sc = gtk::ScrolledWindow::builder().child(&t).height_request(170).build();
    sc.add_css_class("block");
    b.append(&sc);
    let save = button("Save the list", "suggested-action", move |_| {
        let x = t.buffer();
        let v: Vec<String> = x.text(&x.start_iter(), &x.end_iter(), false).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
        keep(&|s| s.leave_out = v.clone());
    });
    save.set_halign(gtk::Align::End);
    b.append(&save);
    d.set_content_height(640);
    d.present(Some(&w.win));
}

fn time(t: &str) -> String {
    t.get(..16).unwrap_or(t).replace('T', " at ")
}

/// Look inside a backup, and bring something back.
pub fn browse(w: &Rc<Window>) {
    let (d, b) = sheet("Bring files back", 640);
    let wait = text("Opening the backup\u{2026}", "dim-label");
    b.append(&wait);
    d.set_content_height(660);
    let (s, w1, d1) = (w.settings.borrow().clone(), w.clone(), d.clone());
    work(
        move || if demo::on() { Ok(demo::snapshots()) } else { backup::reader(&s).and_then(|r| r.snapshots()) },
        move |r| match r {
            Err(e) => wait.set_label(&e.to_string()),
            Ok(l) if l.is_empty() => wait.set_label("There's no backup in it yet."),
            Ok(l) => {
                b.remove(&wait);
                Browser::show(&w1, &d1, &b, l);
            }
        },
    );
    d.present(Some(&w.win));
}

struct Browser {
    w: Rc<Window>,
    dialog: adw::Dialog,
    all: Vec<Snapshot>,
    at: RefCell<(usize, String)>,
    path: gtk::Label,
    up: gtk::Button,
    list: gtk::ListBox,
    note: gtk::Label,
}

impl Browser {
    fn show(w: &Rc<Window>, d: &adw::Dialog, b: &gtk::Box, all: Vec<Snapshot>) {
        let names: Vec<String> = all.iter().map(|s| format!("{}, {}", time(&s.time), s.host)).collect();
        let pick = gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let from = text("Backup from", "dim-label");
        from.set_wrap(false);
        top.append(&from);
        pick.set_hexpand(true);
        top.append(&pick);
        b.append(&top);
        let up = gtk::Button::from_icon_name("go-up-symbolic");
        up.set_tooltip_text(Some("One folder up"));
        let path = text("", "code");
        path.set_hexpand(true);
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        bar.append(&up);
        bar.append(&path);
        b.append(&bar);
        let note = text("", "dim-label");
        b.append(&note);
        let list = rows();
        b.append(&list);
        let start = all[0].paths.first().cloned().unwrap_or("/".into());
        let x = Rc::new(Browser { w: w.clone(), dialog: d.clone(), all, at: RefCell::new((0, start)), path, up, list, note });
        let x1 = x.clone();
        x.up.connect_clicked(move |_| {
            let p = x1.at.borrow().1.clone();
            let p = p.rsplit_once('/').map_or("/", |a| if a.0.is_empty() { "/" } else { a.0 }).to_string();
            x1.go(p);
        });
        let x1 = x.clone();
        pick.connect_selected_notify(move |d| {
            x1.at.borrow_mut().0 = d.selected() as usize;
            let p = x1.at.borrow().1.clone();
            x1.go(p);
        });
        let p = x.at.borrow().1.clone();
        x.go(p);
    }

    fn go(self: &Rc<Self>, p: String) {
        self.at.borrow_mut().1 = p.clone();
        self.path.set_label(&tame(&p));
        self.up.set_sensitive(p != "/");
        self.list.remove_all();
        self.list.set_visible(false);
        self.note.set_label("Looking\u{2026}");
        self.note.set_visible(true);
        let (s, id, here) = (self.w.settings.borrow().clone(), self.all[self.at.borrow().0].id.clone(), self.at.borrow().clone());
        let me = self.clone();
        work(
            move || if demo::on() { Ok(demo::nodes()) } else { backup::reader(&s).and_then(|r| r.list(&id, &p, false)) },
            move |r| {
                if *me.at.borrow() != here {
                    return; // someone clicked on already
                }
                match r {
                    Err(e) => me.note.set_label(&e.to_string()),
                    Ok(l) if l.is_empty() => me.note.set_label("Nothing here in this backup."),
                    Ok(l) => {
                        me.note.set_visible(l.len() > 500);
                        me.note.set_label("Only the first 500 are shown.");
                        l.into_iter().take(500).for_each(|n| me.add(n));
                        me.list.set_visible(true);
                    }
                }
            },
        );
    }

    fn add(self: &Rc<Self>, n: Node) {
        let r = row(&tame(&n.name), &if n.dir { "Folder".into() } else { format!("{}, {}", size(n.size), time(&n.mtime)) });
        r.add_prefix(&gtk::Image::from_icon_name(if n.dir { "folder-symbolic" } else { "text-x-generic-symbolic" }));
        let (me, p) = (self.clone(), n.path.clone());
        r.add_suffix(&button("Bring back", "flat", move |b| {
            b.set_sensitive(false);
            me.restore(p.clone());
        }));
        if n.dir {
            r.set_activatable(true);
            let me = self.clone();
            r.connect_activated(move |_| me.go(n.path.clone()));
        }
        self.list.append(&r);
    }

    fn restore(self: &Rc<Self>, path: String) {
        if demo::on() {
            self.dialog.close();
            return self.w.say("This is the demo, so nothing was brought back.");
        }
        self.dialog.close();
        self.w.say("Bringing it back\u{2026}");
        let (s, id, w) = (self.w.settings.borrow().clone(), self.all[self.at.borrow().0].id.clone(), self.w.clone());
        work(
            move || backup::restore(&s, &id, &path, None, |_| {}),
            move |r| {
                fill(&w);
                match r {
                    Err(e) => tell(&w, "It didn't come back", &e.to_string()),
                    Ok(to) => restored(&w, to),
                }
            },
        );
    }
}

fn restored(w: &Rc<Window>, to: PathBuf) {
    let d = adw::AlertDialog::new(Some("It's back"), Some(&format!("In a new folder, so nothing you have was replaced:\n{}", to.display())));
    d.add_responses(&[("ok", "Close"), ("open", "Open the folder")]);
    d.set_response_appearance("open", adw::ResponseAppearance::Suggested);
    d.set_close_response("ok");
    let w1 = w.clone();
    d.connect_response(Some("open"), move |_, _| {
        gtk::FileLauncher::new(Some(&gio::File::for_path(&to))).launch(Some(&w1.win), gio::Cancellable::NONE, |_| {});
    });
    d.present(Some(&w.win));
}
