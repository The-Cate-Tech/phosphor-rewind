// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Saving by hand, what Rewind changed, Settings, and the small print.

use crate::theme::LOOKS;
use crate::window::{dot, text, Window};
use crate::work;
use adw::prelude::*;
use gtk::glib;
use phosphor_rewind::{demo, runner, APP_ID, BYLINE, HOME_PAGE, VERSION};
use rewind_core::keep::Shelf;
use rewind_core::text::{count, size, tame, when};
use rewind_core::{journal, STATE};
use std::cell::Cell;
use std::process::Command;
use std::rc::Rc;

/// A dialog with a header bar; returns the box to fill.
pub fn sheet(title: &str, width: i32) -> (adw::Dialog, gtk::Box) {
    let inside = gtk::Box::new(gtk::Orientation::Vertical, 14);
    for f in [gtk::Box::set_margin_start, gtk::Box::set_margin_end, gtk::Box::set_margin_bottom] {
        f(&inside, 20);
    }
    inside.set_margin_top(6);
    let v = adw::ToolbarView::new();
    v.add_top_bar(&adw::HeaderBar::new());
    v.set_content(Some(
        &gtk::ScrolledWindow::builder().child(&inside).hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).build(),
    ));
    (adw::Dialog::builder().title(title).child(&v).content_width(width).build(), inside)
}

/// Buttons that stay in sight while the rest scrolls.
pub fn foot(d: &adw::Dialog, bar: &gtk::Box) {
    if let Some(v) = d.child().and_downcast::<adw::ToolbarView>() {
        for f in [gtk::Box::set_margin_start, gtk::Box::set_margin_end, gtk::Box::set_margin_bottom, gtk::Box::set_margin_top] {
            f(bar, 14);
        }
        v.add_bottom_bar(bar);
        v.set_bottom_bar_style(adw::ToolbarStyle::RaisedBorder);
    }
}

pub fn rows() -> gtk::ListBox {
    let l = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    l.add_css_class("boxed-list");
    l
}

pub fn row(title: &str, sub: &str) -> adw::ActionRow {
    adw::ActionRow::builder().title(glib::markup_escape_text(title)).subtitle(glib::markup_escape_text(sub)).build()
}

pub fn tell(w: &Rc<Window>, title: &str, t: &str) {
    let d = adw::AlertDialog::new(Some(title), Some(t));
    d.add_response("ok", "Close");
    d.present(Some(&w.win));
}

pub fn save(w: &Rc<Window>) {
    let d = adw::AlertDialog::new(Some("Save the settings now"), Some("Copies everything in /etc, the system's settings, so you can see later what changed and put single files back. Good before you change something yourself."));
    let e = adw::EntryRow::builder().title("What are you about to do? (optional)").activates_default(true).build();
    let l = rows();
    l.append(&e);
    d.set_extra_child(Some(&l));
    d.add_responses(&[("cancel", "Cancel"), ("go", "Save")]);
    d.set_response_appearance("go", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("go"));
    d.set_close_response("cancel");
    let w1 = w.clone();
    d.connect_response(Some("go"), move |_, _| {
        if demo::on() {
            return w1.say("This is the demo, so nothing was saved.");
        }
        if w1.busy.replace(true) {
            return;
        }
        let (w2, note) = (w1.clone(), e.text().to_string());
        work(
            move || runner::snapshot(&note, false),
            move |r| {
                w2.busy.set(false);
                match r {
                    Ok(_) => w2.say("Saved"),
                    Err(e) => tell(&w2, "Nothing was saved", &e),
                }
                w2.reload(None);
            },
        );
    });
    d.present(Some(&w.win));
}

pub fn history(w: &Rc<Window>) {
    let (d, b) = sheet("What Rewind changed", 580);
    let all = if demo::on() { vec![] } else { journal::read(std::path::Path::new(STATE)) };
    if all.is_empty() {
        b.append(&text("Nothing yet. Every update you undo and every file you put back is written down here.", "dim-label"));
    } else {
        let l = rows();
        for e in all.iter().rev().take(100) {
            let t = if e.job == "undo-update" { format!("Undid {}", e.what) } else { format!("Put back {}", e.what) };
            let r = row(&tame(&t), &format!("{}{}", when(e.time), if e.worked { "" } else { ", didn't work" }));
            r.add_prefix(&dot(if e.worked { "good" } else { "waiting" }));
            l.append(&r);
        }
        b.append(&l);
    }
    d.present(Some(&w.win));
}

pub fn settings(w: &Rc<Window>) {
    let (d, b) = sheet("Settings", 540);
    let l = rows();
    let names: Vec<&str> = LOOKS.iter().map(|l| l.1).collect();
    let look = adw::ComboRow::builder().title("Look").model(&gtk::StringList::new(&names)).build();
    look.set_selected(LOOKS.iter().position(|l| l.0 == w.settings.borrow().look).unwrap_or(0) as u32);
    let keep = |w: &Rc<Window>| {
        if demo::on() {
            return;
        }
        if let Err(e) = w.settings.borrow().save() {
            w.say(&e);
        }
    };
    let w1 = w.clone();
    look.connect_selected_notify(move |r| {
        let id = LOOKS[(r.selected() as usize).min(3)].0;
        w1.settings.borrow_mut().look = id.into();
        w1.themer.apply(id);
        keep(&w1);
    });
    l.append(&look);
    let link = adw::SwitchRow::builder()
        .title("Phosphor Link")
        .subtitle("Lets Phosphor and AI models running on this PC read the timeline and how the backup stands, and suggest undoing an update. They can't change anything, and never see your files or the recovery code.")
        .active(w.settings.borrow().bus)
        .build();
    let w1 = w.clone();
    link.connect_active_notify(move |r| {
        if r.is_active() == w1.settings.borrow().bus {
            return;
        }
        let on = r.is_active();
        match w1.link(on) {
            Ok(()) => {
                w1.settings.borrow_mut().bus = on;
                keep(&w1);
            }
            Err(e) => {
                w1.say(&e);
                r.set_active(false);
            }
        }
    });
    l.append(&link);
    b.append(&l);

    b.append(&text("OLDER PACKAGES", "section"));
    let (rules, st) = (Shelf::default().rules(), Shelf::default().status());
    let l = rows();
    let on = adw::SwitchRow::builder()
        .title("Keep what updates replace")
        .subtitle("So an update can still be undone after a new point release, and without the internet.")
        .active(rules.on)
        .build();
    let gb = adw::SpinRow::with_range(1.0, 200.0, 1.0);
    gb.set_title("At most, in GB");
    gb.set_value(rules.limit_gb as f64);
    gb.set_subtitle(&glib::markup_escape_text(&if demo::on() {
        "214 older packages kept, 1.9 GB".into()
    } else {
        format!("{} kept, {}", count(st.packages, "older package"), size(st.bytes))
    }));
    on.bind_property("active", &gb, "sensitive").sync_create().build();
    l.append(&on);
    l.append(&gb);
    b.append(&l);
    if !st.note.is_empty() {
        b.append(&text(&st.note, "warn"));
    }
    let go = crate::window::button("Save", "", |_| {});
    go.set_halign(gtk::Align::End);
    go.set_sensitive(false);
    let changed = {
        let (on, gb, go) = (on.clone(), gb.clone(), go.clone());
        move || go.set_sensitive(on.is_active() != rules.on || gb.value() as u32 != rules.limit_gb)
    };
    let c = changed.clone();
    on.connect_active_notify(move |_| c());
    gb.connect_value_notify(move |_| changed());
    let (w1, d1) = (w.clone(), d.clone());
    go.connect_clicked(move |_| {
        d1.close();
        if demo::on() {
            return w1.say("This is the demo, so nothing was changed.");
        }
        let (w2, on, n) = (w1.clone(), on.is_active(), gb.value() as u32);
        work(
            move || runner::keep_rules(on, n, false),
            move |r| match r {
                Ok(d) => w2.say(&d.output),
                Err(e) => tell(&w2, "Nothing was changed", &e),
            },
        );
    });
    b.append(&go);
    b.append(&text("No telemetry, no account, no crash reports. Backup settings are under \"Your files\".", "caption dim-label"));
    d.present(Some(&w.win));
}

pub fn keys(w: &Rc<Window>) {
    let (d, b) = sheet("Keyboard shortcuts", 420);
    let l = rows();
    for (k, t) in [
        ("Alt+1", "Your system"),
        ("Alt+2", "Your files"),
        ("Ctrl+S", "Save the settings now"),
        ("Ctrl+B", "Back up your files now"),
        ("Ctrl+R", "Look again"),
        ("Ctrl+H", "What Rewind changed"),
        ("Ctrl+,", "Settings"),
        ("Ctrl+Q", "Close"),
    ] {
        let r = row(t, "");
        let k = text(k, "dim-label code");
        k.set_wrap(false);
        r.add_suffix(&k);
        l.append(&r);
    }
    b.append(&l);
    d.present(Some(&w.win));
}

pub fn about(w: &Rc<Window>) {
    adw::AboutDialog::builder()
        .application_name("Phosphor Rewind")
        .application_icon(APP_ID)
        .developer_name(BYLINE)
        .version(VERSION)
        .comments("Undo updates, bring back settings, and back up your files, encrypted. No telemetry, no account. File backups are made with restic (BSD-2-Clause).")
        .website(HOME_PAGE)
        .issue_url(format!("{HOME_PAGE}/issues"))
        .copyright("\u{a9} 2026 Dennis Walter Godowsky")
        .license_type(gtk::License::Gpl30)
        .build()
        .present(Some(&w.win));
}

/// The suite's rule: the button agrees with GNOME Software, because both ask the Phosphor
/// repository. It installs nothing and needs no password.
pub fn update_button(b: &gtk::Button) {
    let ready = Rc::new(Cell::new(false));
    b.connect_clicked(move |b| {
        if ready.get() {
            if !open_software() {
                b.set_label("In a terminal: sudo dnf upgrade phosphor-rewind");
            }
            return;
        }
        b.set_sensitive(false);
        b.set_label("Asking the Phosphor repository\u{2026}");
        let (b, ready) = (b.clone(), ready.clone());
        work(check_updates, move |r| {
            b.set_sensitive(true);
            match r {
                Ok(None) => b.set_label(&format!("Phosphor Rewind {VERSION}: the newest")),
                Ok(Some(v)) => {
                    b.set_label(&format!("{v} is ready. Open Software"));
                    ready.set(true);
                }
                Err(e) => b.set_label(&format!("Phosphor Rewind {VERSION}: {e}")),
            }
        });
    });
}

/// The suite's rule for update checks (SOFTWARE-MANAGERS.md in The-Cate-Tech/phosphor-packages).
/// PackageKit is the service behind GNOME Software and KDE Discover: it holds the repository's
/// key, so an ordinary account gets a real answer from it. `pkcon -p get-updates` exits with 5
/// when nothing is waiting and lists "Kind  name-version-release.arch (repository)" otherwise.
/// `None`: it couldn't be asked, so dnf gets the question.
fn read_packagekit(pkg: &str, code: Option<i32>, out: &str) -> Option<Option<String>> {
    match code {
        Some(5) => Some(None),
        Some(0) => Some(out.split_whitespace().find_map(|t| {
            let v = t.strip_prefix(pkg)?.strip_prefix('-')?;
            if !v.starts_with(|c: char| c.is_ascii_digit()) {
                return None;
            }
            let v = v.rsplit(':').next().unwrap_or(v);
            Some(v.split('-').next().unwrap_or(v).to_string())
        })),
        _ => None,
    }
}

fn packagekit_update(pkg: &str) -> Option<Option<String>> {
    let o = std::process::Command::new("pkcon").args(["-p", "get-updates"]).env("LC_ALL", "C").stdin(std::process::Stdio::null()).output().ok()?;
    read_packagekit(pkg, o.status.code(), &String::from_utf8_lossy(&o.stdout))
}

/// dnf run by an ordinary account skips a signed repository whose key isn't in that account's
/// cache, and still exits with 0. That must never read as "the newest".
fn dnf_skipped(err: &str) -> bool {
    err.contains("GPG") || err.contains("Ignoring repositories")
}

/// The software manager's updates page: Discover on KDE, GNOME Software elsewhere, whichever
/// of the two is installed.
fn open_software() -> bool {
    let gnome: (&str, &[&str]) = ("gnome-software", &["--mode=updates"]);
    let kde: (&str, &[&str]) = ("plasma-discover", &["--mode", "update"]);
    let on_kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_uppercase().contains("KDE"));
    let order = if on_kde { [kde, gnome] } else { [gnome, kde] };
    order.iter().any(|(app, args)| std::process::Command::new(app).args(*args).spawn().is_ok())
}

fn check_updates() -> Result<Option<String>, String> {
    if !Command::new("rpm").args(["-q", "phosphor-rewind"]).output().is_ok_and(|o| o.status.success()) {
        return Err("not installed from the Phosphor repository".into());
    }
    if let Some(answer) = packagekit_update("phosphor-rewind") {
        return Ok(answer);
    }
    let run = |more: &[&str]| {
        Command::new("dnf").args(["-q", "--assumeno", "check-update", "--refresh"]).env("LC_ALL", "C").args(more).arg("phosphor-rewind").output()
    };
    let mut o = run(&["--disablerepo=*", "--enablerepo=phosphor"]).map_err(|e| format!("dnf didn't start: {e}"))?;
    if !matches!(o.status.code(), Some(0 | 100)) {
        o = run(&[]).map_err(|e| format!("dnf didn't start: {e}"))?;
    }
    if dnf_skipped(&String::from_utf8_lossy(&o.stderr)) {
        return Err("couldn\u{2019}t check from this account. Your software app shows any update".into());
    }
    match o.status.code() {
        Some(0) => Ok(None),
        Some(100) => {
            let t = String::from_utf8_lossy(&o.stdout);
            let v = t.lines().find(|l| l.starts_with("phosphor-rewind")).and_then(|l| l.split_whitespace().nth(1)).unwrap_or("A newer version");
            Ok(Some(v.split('-').next().unwrap_or(v).into()))
        }
        _ => Err("dnf couldn't look".into()),
    }
}

#[cfg(test)]
mod update_check_tests {
    use super::{dnf_skipped, read_packagekit};

    #[test]
    fn packagekits_answers_are_understood() {
        let pk = |code, out| read_packagekit("phosphor-rewind", code, out);
        assert_eq!(pk(Some(5), "There are no updates available at this time.\n"), Some(None));
        assert_eq!(pk(Some(0), "Results:\nAvailable    phosphor-rewind-0.9.1-1.el10.x86_64 (phosphor)\n"), Some(Some("0.9.1".into())));
        assert_eq!(pk(Some(0), "Available phosphor-rewind-1:0.9.2-3.el10.x86_64 (phosphor)"), Some(Some("0.9.2".into())));
        // Other packages' updates, and one that only starts with our name, aren't ours.
        assert_eq!(pk(Some(0), "Security bash-5.2-1.el10.x86_64 (baseos)\nAvailable phosphor-rewind-extras-1.0-1.noarch (x)\n"), Some(None));
        // PackageKit not running: dnf gets the question.
        assert_eq!(pk(Some(7), ""), None);
        assert_eq!(pk(None, ""), None);
    }

    #[test]
    fn a_repository_dnf_skipped_is_never_the_newest() {
        assert!(dnf_skipped("Importing GPG key 0xA53D7305:\n From : /etc/pki/rpm-gpg/RPM-GPG-KEY-phosphor\n"));
        assert!(dnf_skipped("Ignoring repositories: phosphor"));
        assert!(!dnf_skipped(""));
    }
}
