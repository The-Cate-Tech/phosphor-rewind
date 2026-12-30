// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! One moment of the timeline: what an update changed, and taking it back.

use crate::dialogs::{foot, row, rows, sheet, tell};
use crate::window::{button, page, text, Window};
use crate::{with_window, work};
use adw::prelude::*;
use phosphor_rewind::timeline::{point_title, Moment, Timeline};
use phosphor_rewind::{demo, runner};
use rewind_core::diff::{lines, Mark};
use rewind_core::etc::{careful, refuse, Diff, Point, Store, What};
use rewind_core::history::{Kind, Update};
use rewind_core::keep::{Found, Place, Shelf};
use rewind_core::text::{count, tame, when};
use rewind_core::undo::{self, Plan};
use std::path::Path;
use std::rc::Rc;

/// Name, dot, title, second line.
pub fn row_of_update(u: &Update) -> (String, &'static str, String, String) {
    let time = when(u.begin);
    let clock = time.rsplit(", ").next().unwrap_or("").to_string();
    let n = u.notable();
    let sub = if n.is_empty() { format!("{clock}, {}", u.by()) } else { format!("{clock}, {}", n.join(", ")) };
    (format!("u{}", u.id), if u.worked { "update" } else { "waiting" }, u.title(), sub)
}

pub fn moment(m: &Moment) -> (String, &'static str, String, String) {
    match m {
        Moment::Update(u) => row_of_update(u),
        Moment::Point(p) => {
            (format!("p{}", p.id), "point", tame(&point_title(p)), format!("{}, settings saved", when(p.time).rsplit(", ").next().unwrap_or("")))
        }
    }
}

fn wait(b: &gtk::Box, t: &str) -> gtk::Box {
    let r = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let s = gtk::Spinner::builder().spinning(true).build();
    r.append(&s);
    r.append(&text(t, "dim-label"));
    b.append(&r);
    r
}

/// Is this page still the one on screen? Work that comes back late must not draw on another.
fn still(w: &Window, p: &adw::Clamp) -> bool {
    p.is_ancestor(&w.detail)
}

pub fn update(w: &Rc<Window>, u: &Update) {
    let (c, b) = page();
    b.append(&text(&u.title(), "title-2"));
    b.append(&text(&format!("Update #{}, {}, by {}", u.id, when(u.begin), u.by()), "dim-label"));
    if !u.worked {
        b.append(&text("This update reported an error. Some of it may not have been done.", "warn"));
    }
    if !u.notable().is_empty() {
        b.append(&text(&u.notable().join("\n"), "word"));
    }
    let undo_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    b.append(&undo_box);
    b.append(&text("SETTINGS IT CHANGED", "section"));
    let set_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    b.append(&set_box);
    b.append(&text("PACKAGES", "section"));
    b.append(&packages(u));
    w.detail.set_child(Some(&c));

    let spin = wait(&undo_box, "Looking whether this can be undone");
    let (t, id) = (w.time.borrow().clone(), u.id);
    let all = Timeline { updates: t.updates.clone(), points: t.points.clone() };
    let (w1, u1, c1) = (w.clone(), u.clone(), c.clone());
    let look = move || {
        let u = all.update(id)?.clone();
        if demo::on() {
            let have = all
                .updates
                .iter()
                .flat_map(|u| &u.changes)
                .filter_map(|c| Some(((c.name.clone(), c.arch.clone()), [c.new.clone()?].into())))
                .collect();
            return Some((undo::plan(&all.updates, id, &have, ""), demo::settings_of(id)));
        }
        let plan = undo::installed().and_then(|i| undo::plan(&all.updates, id, &i, &undo::running_kernel()));
        Some((plan, all.settings_of(&u, &Store::default())))
    };
    work(look, move |r| {
        let Some((plan, set)) = r.filter(|_| still(&w1, &c1)) else { return };
        undo_box.remove(&spin);
        match plan {
            Err(e) => undo_box.append(&text(&e, "warn")),
            Ok(p) if !p.blocked.is_empty() => p.blocked.iter().for_each(|x| undo_box.append(&text(x, "warn"))),
            Ok(p) => {
                let w2 = w1.clone();
                let go = button("Undo this update\u{2026}", "suggested-action pill", move |_| propose(&w2, &u1, &p));
                go.set_halign(gtk::Align::Start);
                undo_box.append(&go);
            }
        }
        match set {
            None => set_box.append(&text("Rewind wasn't there yet, so the settings from before this update weren't saved.", "dim-label")),
            Some((_, _, d)) if d.is_empty() => set_box.append(&text("None.", "dim-label")),
            Some((before, _, d)) => {
                set_box.append(&text("Undoing the update leaves these as they are. Open one to see the difference or put it back.", "dim-label"));
                set_box.append(&changed(&w1, &before, &d));
            }
        }
    });
}

fn packages(u: &Update) -> gtk::Widget {
    let l = rows();
    const FIRST: usize = 40;
    let one = |c: &rewind_core::history::Change| {
        let k = match c.kind {
            Kind::Updated => "updated",
            Kind::Installed => "installed",
            Kind::Removed => "removed",
            Kind::Downgraded => "went back",
            Kind::Reinstalled => "reinstalled",
        };
        let r = row(&tame(&c.name), &c.versions());
        let k = text(k, "dim-label caption");
        k.set_wrap(false);
        r.add_suffix(&k);
        r
    };
    u.changes.iter().take(FIRST).for_each(|c| l.append(&one(c)));
    if u.changes.len() <= FIRST {
        return l.upcast();
    }
    let b = gtk::Box::new(gtk::Orientation::Vertical, 8);
    b.append(&l);
    let rest: Vec<_> = u.changes[FIRST..].to_vec();
    let more = button(&format!("Show {} more", rest.len()), "flat", |_| {});
    more.connect_clicked(move |m| {
        rest.iter().for_each(|c| l.append(&one(c)));
        m.set_visible(false);
    });
    b.append(&more);
    b.upcast()
}

fn changed(w: &Rc<Window>, before: &Point, d: &[Diff]) -> gtk::ListBox {
    let l = rows();
    for f in d.iter().take(200) {
        let what = match f.what {
            What::Added => "New file",
            What::Removed => "Gone",
            What::Changed => "Changed",
            What::Rights => "Owner or permissions changed",
        };
        let r = row(
            &format!("/etc/{}", tame(&f.path)),
            &if f.hidden { format!("{what}. Private, so its contents aren't shown") } else { what.to_string() },
        );
        r.set_activatable(true);
        r.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        let (w1, p, f1) = (w.clone(), before.clone(), f.clone());
        r.connect_activated(move |_| file(&w1, &p, &f1));
        l.append(&r);
    }
    if d.len() > 200 {
        l.append(&row(&format!("And {} more", d.len() - 200), "All of them, in a terminal: phosphor-rewind changes"));
    }
    l
}

pub fn point(w: &Rc<Window>, p: &Point) {
    let (c, b) = page();
    b.append(&text(&tame(&point_title(p)), "title-2"));
    b.append(&text(&format!("{}, {} in /etc", when(p.time), count(p.files, "settings file")), "dim-label"));
    b.append(&text("CHANGED SINCE THEN", "section"));
    let spin = wait(&b, "Comparing with now");
    w.detail.set_child(Some(&c));
    let (p1, w1) = (p.clone(), w.clone());
    let look = {
        let p = p.clone();
        move || if demo::on() { Ok(demo::settings_of(148).map(|x| x.2).unwrap_or_default()) } else { Timeline::since(&p, &Store::default()) }
    };
    work(look, move |r| {
        if !still(&w1, &c) {
            return;
        }
        b.remove(&spin);
        match r {
            Err(e) => b.append(&text(&e, "warn")),
            Ok(d) if d.is_empty() => b.append(&text("Nothing you may see.", "dim-label")),
            Ok(d) => b.append(&changed(&w1, &p1, &d)),
        }
        b.append(&text("Private files are left out here: only an administrator may compare them.", "caption dim-label"));
    });
}

/// One settings file: then, now, and the way back.
fn file(w: &Rc<Window>, p: &Point, f: &Diff) {
    let (d, b) = sheet("Settings file", 720);
    b.append(&text(&format!("/etc/{}", tame(&f.path)), "title-4 code"));
    let place = gtk::Box::new(gtk::Orientation::Vertical, 8);
    b.append(&place);
    let (p1, f1) = (p.clone(), f.clone());
    let read = move || -> Result<Option<Vec<(Mark, String)>>, String> {
        if demo::on() {
            return Ok(Some(demo::diff()));
        }
        if f1.hidden {
            return Err("This file is private: only its name and that it changed are shown. It can still be put back.".into());
        }
        let s = Store::default();
        let old = match s.read(&p1, false)?.get(&f1.path) {
            Some(i) if i.t == "l" => format!("link to {}\n", i.to).into_bytes(),
            Some(i) => s.contents(&i.sum)?,
            None => vec![],
        };
        let path = Path::new("/etc").join(&f1.path);
        let new = match std::fs::read_link(&path) {
            Ok(t) => format!("link to {}\n", t.display()).into_bytes(),
            Err(_) => match std::fs::read(&path) {
                Ok(b) => b,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
                Err(e) => return Err(format!("It can't be read now: {e}")),
            },
        };
        Ok(lines(&old, &new))
    };
    let then = when(p.time);
    work(read, move |r| match r {
        Err(e) => place.append(&text(&e, "warn")),
        Ok(None) => place.append(&text("It changed, but it isn't text.", "dim-label")),
        Ok(Some(l)) if l.is_empty() => place.append(&text(&format!("Now it's the same as on {then}."), "dim-label")),
        Ok(Some(l)) => {
            let key = gtk::Box::new(gtk::Orientation::Horizontal, 18);
            key.append(&text(&format!("\u{2212} on {then}"), "line-old caption"));
            key.append(&text("+ now", "line-new caption"));
            place.append(&key);
            let x = gtk::Box::new(gtk::Orientation::Vertical, 0);
            x.add_css_class("block");
            for (m, t) in l.iter().take(600) {
                let (c, s) = match m {
                    Mark::Same => ("", " "),
                    Mark::Old => ("line-old", "\u{2212}"),
                    Mark::New => ("line-new", "+"),
                    Mark::Gap => ("line-gap", "\u{2026}"),
                };
                let t = text(&format!("{s} {t}"), &format!("code {c}"));
                t.set_selectable(*m != Mark::Gap);
                t.set_focusable(false);
                x.append(&t);
            }
            place.append(&x);
        }
    });
    if let Some(no) = refuse(&f.path) {
        b.append(&text(no, "dim-label"));
    } else {
        let (w1, p1, f1, d1) = (w.clone(), p.clone(), f.clone(), d.clone());
        let label = if f.what == What::Added { "Remove it\u{2026}" } else { "Put it back as it was\u{2026}" };
        let go = button(label, "suggested-action", move |_| {
            d1.close();
            put_back(&w1, &p1, &f1);
        });
        let bar = gtk::Box::builder().halign(gtk::Align::End).build();
        bar.append(&go);
        foot(&d, &bar);
    }
    d.set_content_height(560);
    d.present(Some(&w.win));
}

fn put_back(w: &Rc<Window>, p: &Point, f: &Diff) {
    let new = f.what == What::Added;
    let mut t = if new {
        format!("/etc/{} didn't exist on {}, so it will be removed.", tame(&f.path), when(p.time))
    } else {
        format!("/etc/{} goes back to how it was on {}.", tame(&f.path), when(p.time))
    };
    if let Some(c) = careful(&f.path) {
        t.push_str(&format!("\n\n{c}"));
    }
    t.push_str("\n\nThe way it is now is saved first, so this can be taken back too.");
    let d = adw::AlertDialog::new(Some(if new { "Remove this file?" } else { "Put this file back?" }), Some(&t));
    d.add_responses(&[("cancel", "Cancel"), ("go", if new { "Remove it" } else { "Put it back" })]);
    d.set_response_appearance("go", adw::ResponseAppearance::Suggested);
    d.set_close_response("cancel");
    let (w1, id, path) = (w.clone(), p.id, f.path.clone());
    d.connect_response(Some("go"), move |_, _| {
        if demo::on() {
            return w1.say("This is the demo, so nothing was changed.");
        }
        if w1.busy.replace(true) {
            return;
        }
        let (w2, path) = (w1.clone(), path.clone());
        work(
            move || runner::restore_file(id, &path, false),
            move |r| {
                w2.busy.set(false);
                match r {
                    Ok(d) => w2.say(&d.output),
                    Err(e) => tell(&w2, "It wasn't put back", &e),
                }
                w2.reload(None);
            },
        );
    });
    d.present(Some(&w.win));
}

fn propose(w: &Rc<Window>, u: &Update, p: &Plan) {
    let (d, b) = sheet("Undo this update?", 640);
    b.append(&text(&format!("Update #{}, {}: {}", u.id, when(u.begin), u.title()), ""));
    p.warnings.iter().for_each(|x| b.append(&text(x, "warn")));
    b.append(&text(
        "Exactly these packages change. If undoing it would touch anything else, dnf stops and nothing is changed. Your own files aren't touched.",
        "dim-label",
    ));
    let state = gtk::Box::new(gtk::Orientation::Vertical, 8);
    b.append(&state);
    let l = rows();
    for s in p.steps.iter().take(60) {
        l.append(&row(&tame(&s.name), &s.words()));
    }
    if p.steps.len() > 60 {
        l.append(&row(&format!("And {} more", p.steps.len() - 60), &format!("All of them, in a terminal: phosphor-rewind undo {}", u.id)));
    }
    b.append(&l);
    let bar = gtk::Box::builder().spacing(8).halign(gtk::Align::End).build();
    let d1 = d.clone();
    let no = button("Cancel", "", move |_| {
        d1.force_close();
    });
    let go = button("Undo it", "suggested-action", |_| {});
    go.set_sensitive(false);
    bar.append(&no);
    bar.append(&go);
    foot(&d, &bar);
    d.set_content_height(640);
    let spin = wait(&state, "Looking whether the older versions can still be had");
    let place = Rc::new(std::cell::Cell::new(Place::Sources));
    let (p1, go1, state1, place1) = (p.clone(), go.clone(), state.clone(), place.clone());
    work(
        move || if demo::on() { Ok(Found { place: Place::Kept, gone: vec![] }) } else { Shelf::default().find(&p1) },
        move |r| {
            state1.remove(&spin);
            match r {
                Ok(f) if f.gone.is_empty() => {
                    state1.append(&text(f.words(), "word"));
                    place1.set(f.place);
                    go1.set_sensitive(true);
                }
                Ok(f) => state1.append(&text(
                    &format!(
                        "This can't be undone: these aren't kept here, and no source or archive has them.\n{}",
                        f.gone.iter().take(12).map(|x| tame(x)).collect::<Vec<_>>().join("\n")
                    ),
                    "warn",
                )),
                Err(e) => state1.append(&text(&e, "warn")),
            }
        },
    );
    let (w1, p1, d1, kernel) = (w.clone(), p.clone(), d.clone(), u.has_kernel());
    go.connect_clicked(move |go| {
        if demo::on() {
            d1.close();
            return w1.say("This is the demo, so nothing was changed.");
        }
        if w1.busy.replace(true) {
            return;
        }
        go.set_sensitive(false);
        no.set_sensitive(false);
        d1.set_can_close(false);
        let bar = gtk::ProgressBar::builder().pulse_step(0.06).build();
        bar.set_widget_name("undo-bar");
        let line = text("Waiting for permission", "dim-label code");
        line.set_ellipsize(gtk::pango::EllipsizeMode::End);
        line.set_wrap(false);
        state.append(&bar);
        state.append(&line);
        *PROGRESS.lock().unwrap() = String::new();
        let (bar1, line1, w2) = (bar.clone(), line.clone(), w1.clone());
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(150), move || {
            bar1.pulse();
            let t = PROGRESS.lock().unwrap().clone();
            if !t.is_empty() {
                line1.set_label(&t);
            }
            if w2.busy.get() {
                gtk::glib::ControlFlow::Continue
            } else {
                gtk::glib::ControlFlow::Break
            }
        });
        let (p2, w2, d2, at) = (p1.clone(), w1.clone(), d1.clone(), place.get());
        work(
            move || {
                runner::undo_update(&p2, at, false, &|l| {
                    if !l.trim().is_empty() {
                        *PROGRESS.lock().unwrap() = l.trim().to_string();
                    }
                })
            },
            move |r| {
                w2.busy.set(false);
                d2.force_close();
                match r {
                    Ok(d) if d.worked => tell(
                        &w2,
                        "Undone",
                        if kernel {
                            "Restart the PC to use the older kernel."
                        } else {
                            "Restart the programs it was about, or the PC, to use the older versions."
                        },
                    ),
                    Ok(d) => tell(&w2, "It wasn't undone", &d.output),
                    Err(e) => tell(&w2, "It wasn't undone", &e),
                }
                with_window(|w| w.reload(None));
            },
        );
    });
    d.present(Some(&w.win));
}

/// The last line dnf said.
static PROGRESS: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
