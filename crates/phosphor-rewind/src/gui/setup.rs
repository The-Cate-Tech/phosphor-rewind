// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Setting backups up: where, the recovery code, done.

use crate::dialogs::{foot, row, rows, sheet, tell};
use crate::window::{button, text, Window};
use crate::{files, work};
use adw::prelude::*;
use gtk::{gio, glib};
use phosphor_rewind::settings::{write, Settings, Target};
use phosphor_rewind::{backup, demo, secret};
use rewind_core::text::size;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

type Choice = Rc<RefCell<Option<PathBuf>>>;

pub fn open(w: &Rc<Window>, have: bool) {
    let (d, b) = sheet(if have { "Where is your backup?" } else { "Where should the backup go?" }, 560);
    let l = rows();
    let choice: Choice = Rc::default();
    let first = gtk::CheckButton::new();
    let s = w.settings.borrow().clone();
    let drives = if demo::on() { vec![] } else { backup::drives(&s.folders) };
    for x in &drives {
        let r = row(&x.name, &format!("Drive at {}, {} free", x.mount.display(), size(x.free)));
        let c = gtk::CheckButton::builder().group(&first).valign(gtk::Align::Center).build();
        let (ch, m) = (choice.clone(), x.mount.join("Phosphor Rewind"));
        c.connect_toggled(move |c| {
            if c.is_active() {
                *ch.borrow_mut() = Some(m.clone());
            }
        });
        r.add_prefix(&c);
        r.set_activatable_widget(Some(&c));
        l.append(&r);
    }
    let other = row("Another folder", "On a drive that's connected now");
    let oc = gtk::CheckButton::builder().group(&first).valign(gtk::Align::Center).sensitive(false).build();
    other.add_prefix(&oc);
    let (w1, ch, oc1, o1) = (w.clone(), choice.clone(), oc.clone(), other.clone());
    other.add_suffix(&button("Choose\u{2026}", "flat", move |_| {
        let (ch, oc, o) = (ch.clone(), oc1.clone(), o1.clone());
        gtk::FileDialog::builder().title("Folder for the backup").build().select_folder(Some(&w1.win), gio::Cancellable::NONE, move |r| {
            if let Some(p) = r.ok().and_then(|f| f.path()) {
                // An existing backup is chosen itself; a new one gets a folder of its own.
                let p = if p.join("config").is_file() { p } else { p.join("Phosphor Rewind") };
                o.set_subtitle(&glib::markup_escape_text(&p.display().to_string()));
                oc.set_sensitive(true);
                oc.set_active(true);
                *ch.borrow_mut() = Some(p);
            }
        });
    }));
    let ch = choice.clone();
    let o1 = other.clone();
    oc.connect_toggled(move |c| {
        if c.is_active() {
            *ch.borrow_mut() = o1.subtitle().map(|s| PathBuf::from(s.as_str())).filter(|p| p.is_absolute());
        }
    });
    l.append(&other);
    let nas = adw::ExpanderRow::builder().title("A NAS, or another PC").subtitle("Over SSH, on your network or Tailscale").build();
    let nc = gtk::CheckButton::builder().group(&first).valign(gtk::Align::Center).build();
    nas.add_prefix(&nc);
    let n1 = nc.clone();
    nas.connect_expanded_notify(move |n| {
        if n.is_expanded() {
            n1.set_active(true);
        }
    });
    let n1 = nas.clone();
    nc.connect_toggled(move |c| n1.set_expanded(c.is_active()));
    let entry = |t: &str, v: &str| {
        let e = adw::EntryRow::builder().title(t).text(v).build();
        nas.add_row(&e);
        e
    };
    let (host, user, port, folder) = (
        entry("Name or address", ""),
        entry("User name there", &std::env::var("USER").unwrap_or_default()),
        entry("Port", "22"),
        entry("Folder there", "phosphor-rewind"),
    );
    l.append(&nas);
    b.append(&l);
    b.append(&text("The NAS has to let this PC in with an SSH key. Rewind tells you how if it doesn't yet.", "caption dim-label"));
    let code = adw::PasswordEntryRow::builder().title("Recovery code").build();
    if have {
        let l = rows();
        l.append(&code);
        b.append(&l);
    }
    let note = text("", "warn");
    note.set_visible(false);
    b.append(&note);
    let (w1, d1) = (w.clone(), d.clone());
    let next = button(if have { "Connect" } else { "Next" }, "suggested-action", move |go| {
        let say = |t: &str| {
            note.set_label(t);
            note.set_visible(true);
        };
        let t = if nc.is_active() {
            let g = |e: &adw::EntryRow| e.text().trim().to_string();
            Target::Nas { user: g(&user), host: g(&host), port: g(&port).parse().unwrap_or(0), folder: g(&folder) }
        } else {
            match choice.borrow().clone() {
                Some(folder) => Target::Drive { folder },
                None => return say("Choose a place first."),
            }
        };
        if let Err(e) = t.check() {
            return say(&e);
        }
        if demo::on() {
            d1.close();
            return if have { w1.say("This is the demo.") } else { recovery(&w1, t) };
        }
        if have {
            go.set_sensitive(false);
            say("Opening the backup\u{2026}");
            let (mut s, c): (Settings, String) = (w1.settings.borrow().clone(), code.text().to_string());
            let (w2, d2, note, go) = (w1.clone(), d1.clone(), note.clone(), go.clone());
            work(
                move || backup::connect(&mut s, &t, &c).map(|_| s),
                move |r| {
                    go.set_sensitive(true);
                    match r {
                        Err(e) => note.set_label(&e),
                        Ok(s) => {
                            *w2.settings.borrow_mut() = s;
                            d2.close();
                            files::fill(&w2);
                            w2.say("Connected. \"Bring files back\" shows what's in it.");
                        }
                    }
                },
            );
            return;
        }
        go.set_sensitive(false);
        say("Looking at the place\u{2026}");
        let (s, t1) = (w1.settings.borrow().clone(), t.clone());
        let (w2, d2, note, go) = (w1.clone(), d1.clone(), note.clone(), go.clone());
        work(
            move || backup::probe(&s, &t1),
            move |r| {
                go.set_sensitive(true);
                match r {
                    Err(e) => note.set_label(&e),
                    Ok(()) => {
                        d2.close();
                        warned(&w2, t);
                    }
                }
            },
        );
    });
    let bar = gtk::Box::builder().halign(gtk::Align::End).build();
    bar.append(&next);
    foot(&d, &bar);
    d.set_content_height(620);
    d.present(Some(&w.win));
}

/// A copy on the same drive is better than none, but only just. Say so first.
fn warned(w: &Rc<Window>, t: Target) {
    if !matches!(&t, Target::Drive { folder } if backup::same_drive(folder, &w.settings.borrow().folders)) {
        return recovery(w, t);
    }
    let a = adw::AlertDialog::new(Some("That's on the same drive as your files"), Some("It protects against deleting something by accident, but if the drive breaks, your files and the backup are both gone. Another drive or a NAS is much safer."));
    a.add_responses(&[("back", "Choose another place"), ("go", "Use it anyway")]);
    a.set_default_response(Some("back"));
    a.set_close_response("back");
    let w1 = w.clone();
    a.connect_response(None, move |_, r| if r == "go" { recovery(&w1, t.clone()) } else { open(&w1, false) });
    a.present(Some(&w.win));
}

/// The step nobody may skip: a copy of the code outside this PC.
fn recovery(w: &Rc<Window>, t: Target) {
    let code = match secret::new_code() {
        Ok(c) => c,
        Err(e) => return tell(w, "That didn't work", &e),
    };
    let (d, b) = sheet("Your recovery code", 560);
    b.append(&text("Your backup is encrypted with this code. Rewind keeps it in this PC's keyring, so you're never asked for it. But if this PC breaks or is stolen, your copy is the only way to your files.", ""));
    let c = text(&code, "recovery code block");
    c.set_selectable(true);
    b.append(&c);
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let (w1, c1) = (w.clone(), code.clone());
    bar.append(&button("Copy", "", move |_| w1.copy(&c1)));
    let (w1, body) = (w.clone(), secret::sheet(&code, &t.words(), &t.repo()));
    bar.append(&button("Save a recovery sheet\u{2026}", "", move |_| save_sheet(&w1, body.clone())));
    b.append(&bar);
    b.append(&text("Put it in your password manager, or print the sheet. A copy only on this PC, or in the backup itself, doesn't help. Nobody else has it, so nobody can send it to you again.", "warn"));
    let end = code.rsplit('-').next().unwrap_or("").to_string();
    let l = rows();
    let typed = adw::EntryRow::builder().title("Type its last five letters, from your copy").build();
    l.append(&typed);
    b.append(&l);
    let note = text("", "warn");
    note.set_visible(false);
    b.append(&note);
    let (w1, d1, t1) = (w.clone(), d.clone(), typed.clone());
    let go = button("Set up and back up now", "suggested-action", move |go| {
        if demo::on() {
            d1.close();
            return w1.say("This is the demo.");
        }
        go.set_sensitive(false);
        t1.set_sensitive(false);
        note.set_visible(true);
        note.set_label("Getting the place ready\u{2026}");
        let mut s = w1.settings.borrow().clone();
        let (t, code) = (t.clone(), code.clone());
        let (w2, d2, note, go, t2) = (w1.clone(), d1.clone(), note.clone(), go.clone(), t1.clone());
        work(
            move || {
                let r = backup::begin(&mut s, &t, &code);
                (s, r)
            },
            move |(s, r)| {
                // The backup can be ready while only the timer failed: keep it then.
                let ready = s.target.is_some();
                if ready {
                    *w2.settings.borrow_mut() = s;
                    d2.close();
                    files::fill(&w2);
                    files::start(&w2);
                }
                if let Err(e) = r {
                    if ready {
                        return tell(&w2, "One thing didn't work", &e);
                    }
                    note.set_label(&e);
                    go.set_sensitive(true);
                    t2.set_sensitive(true);
                }
            },
        );
    });
    go.set_sensitive(false);
    let g = go.clone();
    typed.connect_changed(move |e| g.set_sensitive(e.text().trim().to_ascii_uppercase() == end));
    let bar = gtk::Box::builder().halign(gtk::Align::End).build();
    bar.append(&go);
    foot(&d, &bar);
    d.set_content_height(620);
    d.present(Some(&w.win));
}

fn save_sheet(w: &Rc<Window>, body: String) {
    let w1 = w.clone();
    gtk::FileDialog::builder().title("Save the recovery sheet").initial_name("Phosphor Rewind recovery sheet.txt").build().save(
        Some(&w.win),
        gio::Cancellable::NONE,
        move |r| {
            let Some(p) = r.ok().and_then(|f| f.path()) else { return };
            match write(&p, &body) {
                Ok(()) => w1.say("Saved. Print it or move it off this PC, then delete it here."),
                Err(e) => w1.say(&format!("It couldn't be saved: {e}")),
            }
        },
    );
}

pub fn show_code(w: &Rc<Window>) {
    let Some(t) = w.settings.borrow().target.clone() else { return };
    let (t1, w1) = (t.clone(), w.clone());
    work(
        move || if demo::on() { Ok("K7QMP-3XWRA-9TBFE-H4NDC-V8SGY-2JZU6".into()) } else { secret::lookup(&t1.repo()) },
        move |r| match r {
            Err(e) => tell(&w1, "The code can't be read", &e),
            Ok(code) => {
                let (d, b) = sheet("Your recovery code", 520);
                let c = text(&code, "recovery code block");
                c.set_selectable(true);
                b.append(&c);
                b.append(&text("Whoever has this code and the backup can read your files.", "dim-label"));
                let bar = gtk::Box::builder().spacing(8).halign(gtk::Align::End).build();
                let (w2, body) = (w1.clone(), secret::sheet(&code, &t.words(), &t.repo()));
                bar.append(&button("Save a recovery sheet\u{2026}", "", move |_| save_sheet(&w2, body.clone())));
                let w2 = w1.clone();
                bar.append(&button("Copy", "suggested-action", move |_| w2.copy(&code)));
                b.append(&bar);
                d.present(Some(&w1.win));
            }
        },
    );
}

pub fn leave(w: &Rc<Window>) {
    let d = adw::AlertDialog::new(
        Some("Stop using this backup?"),
        Some("Nothing is backed up any more after this. The backup itself stays where it is, and still needs its recovery code: this PC forgets the code, so be sure you have your copy."),
    );
    d.add_responses(&[("cancel", "Cancel"), ("go", "Stop backing up")]);
    d.set_response_appearance("go", adw::ResponseAppearance::Destructive);
    d.set_close_response("cancel");
    let w1 = w.clone();
    d.connect_response(Some("go"), move |_, _| {
        if demo::on() {
            return w1.say("This is the demo.");
        }
        if w1.running.borrow().is_some() {
            return w1.say("Rewind is working on the backup now. Stop that first.");
        }
        let r = backup::leave(&mut w1.settings.borrow_mut());
        if let Err(e) = r {
            tell(&w1, "That didn't work", &e);
        }
        files::fill(&w1);
    });
    d.present(Some(&w.win));
}
