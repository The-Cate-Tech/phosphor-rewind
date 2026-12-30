// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! The terminal program. Links no GTK, so it still works when an update broke the desktop.

use phosphor_rewind::backup::{self, Mood};
use phosphor_rewind::restic::Stop;
use phosphor_rewind::settings::{Every, Settings, Target};
use phosphor_rewind::timeline::{point_title, Moment, Timeline};
use phosphor_rewind::{bus, connector, log, runner, schedule, secret, selftest, BYLINE, VERSION};
use rewind_core::diff::{lines, Mark};
use rewind_core::etc::{careful, refuse, Diff, Store, What};
use rewind_core::history::Update;
use rewind_core::keep::Shelf;
use rewind_core::text::{count, now, size, tame, when, wrap};
use rewind_core::{journal, undo};
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const HELP: &str = "\
Undo updates, bring back settings, and back up your files, encrypted.

  phosphor-rewind                       open the window
  phosphor-rewind timeline [NUMBER]     what changed on this PC, newest first
  phosphor-rewind show UPDATE           one update: packages, and settings it changed
  phosphor-rewind undo UPDATE           undo an update (shows the plan, then asks)
  phosphor-rewind keep [on|off|GB]      older packages kept on this PC for undoing

  phosphor-rewind points                the moments whose settings were saved
  phosphor-rewind save [NOTE]           save the settings in /etc now
  phosphor-rewind changes POINT [POINT] what's different since then, or between two
  phosphor-rewind diff POINT FILE       the lines that changed in one file since then
  phosphor-rewind put-back POINT FILE   put one file back as it was

  phosphor-rewind backup                back up your files now
  phosphor-rewind backup setup          choose where, and get a recovery code
  phosphor-rewind backup connect        use a backup you already have
  phosphor-rewind backup status         how things stand
  phosphor-rewind backup list           all backups
  phosphor-rewind backup files BACKUP [FOLDER]     what's in one
  phosphor-rewind backup restore BACKUP PATH [INTO] bring a file or folder back
  phosphor-rewind backup prove          bring some files back as a test
  phosphor-rewind backup every hour|day|week|off   how often
  phosphor-rewind backup leave          stop; the backup itself stays

  phosphor-rewind link on|off           let Phosphor Local AI read and suggest

  UPDATE is a number from the timeline, or last.
  timeline, show and backup status take --json. FILE is a path in /etc.
  --selftest  --tool-schema  --version  --help";

fn main() -> ExitCode {
    // `phosphor-rewind timeline | head` should just end.
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
    let mut args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let json = args.iter().position(|a| a == "--json").map(|i| args.remove(i)).is_some();
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let r = match a[..] {
        [] => return window(),
        ["--help" | "-h" | "help"] => {
            println!("{HELP}\n\nPhosphor Rewind {VERSION}. {BYLINE}");
            Ok(0)
        }
        ["--version" | "-V"] => {
            println!("phosphor-rewind {VERSION}");
            Ok(0)
        }
        ["--selftest"] => Ok(selftest::run()),
        ["--tool-schema"] => {
            println!("{:#}", bus::tool_schema());
            Ok(0)
        }
        ["timeline"] => timeline(20, json),
        ["timeline", n] => n.parse().map_err(|_| format!("{n} isn't a number")).and_then(|n| timeline(n, json)),
        ["show", id] => update(id).and_then(|i| show(i, json)),
        ["undo", id] => update(id).and_then(undo_it),
        ["points"] => points(),
        ["keep"] => kept(),
        ["keep", "off"] => done(runner::keep_rules(false, Shelf::default().rules().limit_gb, tty())),
        ["keep", "on"] => done(runner::keep_rules(true, Shelf::default().rules().limit_gb, tty())),
        ["keep", gb] => gb.parse().map_err(|_| "How many GB? Or on, or off".to_string()).and_then(|n| done(runner::keep_rules(true, n, tty()))),
        ["save"] => done(runner::snapshot("", tty())),
        ["save", ref note @ ..] => done(runner::snapshot(&note.join(" "), tty())),
        ["changes", p] => number(p).and_then(|p| changes(p, None)),
        ["changes", p, q] => number(p).and_then(|p| changes(p, Some(number(q)?))),
        ["diff", p, f] => number(p).and_then(|p| diff(p, f)),
        ["put-back", p, f] => number(p).and_then(|p| put_back(p, f)),
        ["link", w] => link(w),
        ["link"] => {
            println!("Phosphor Link is {}.", if Settings::read().is_ok_and(|s| s.bus) { "on" } else { "off" });
            Ok(0)
        }
        ["call", tool] | ["call", tool, _] => {
            let v = connector::call(tool, a.get(2).copied().unwrap_or(""));
            println!("{v}");
            Ok(i32::from(v["ok"] != true))
        }
        ["backup", ref rest @ ..] => backups(rest, json),
        _ => Err("I don't know that. Try: phosphor-rewind --help".into()),
    };
    match r {
        Ok(n) => ExitCode::from(n as u8),
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

type Done = Result<i32, String>;

fn window() -> ExitCode {
    use std::os::unix::process::CommandExt;
    if !["/usr/lib64", "/usr/lib"].iter().any(|d| Path::new(d).join("libadwaita-1.so.0").exists()) {
        eprintln!("The window needs GTK, which isn't installed here: sudo dnf install gtk4 libadwaita\nThe terminal has everything too: phosphor-rewind --help");
        return ExitCode::FAILURE;
    }
    let near = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("phosphor-rewind-window"))).filter(|p| p.exists());
    let e = std::process::Command::new(near.unwrap_or_else(|| "/usr/libexec/phosphor-rewind-window".into())).exec();
    eprintln!("The window can't open here ({e}). The terminal has everything too: phosphor-rewind --help");
    ExitCode::FAILURE
}

fn number(s: &str) -> Result<i64, String> {
    s.trim_start_matches('#').parse().map_err(|_| format!("{} isn't a number from the list", tame(s)))
}
/// An update's number, or `last`.
fn update(s: &str) -> Result<i64, String> {
    if s != "last" {
        return number(s);
    }
    Timeline::read(&Store::default())?.updates.first().map(|u| u.id).ok_or("There's no update in the history.".into())
}
fn tty() -> bool {
    std::io::stdin().is_terminal()
}
fn columns() -> usize {
    std::env::var("COLUMNS").ok().and_then(|c| c.parse().ok()).unwrap_or(80).clamp(40, 100)
}
fn line(q: &str) -> Result<String, String> {
    print!("{q}");
    let _ = std::io::stdout().flush();
    let mut s = String::new();
    if std::io::stdin().lock().read_line(&mut s).map_err(|e| e.to_string())? == 0 {
        println!();
        return Err("Stopped.".into());
    }
    Ok(s.trim().to_string())
}
/// There is no switch that answers this for you.
fn ask(q: &str) -> Result<bool, String> {
    if !tty() {
        return Err("This needs a person at the keyboard to say yes.".into());
    }
    Ok(matches!(line(&format!("{q} [y/N] "))?.to_ascii_lowercase().as_str(), "y" | "yes"))
}
fn done(r: Result<runner::Done, String>) -> Done {
    let d = r?;
    println!("{}", d.output);
    Ok(i32::from(!d.worked))
}
fn etc_path(f: &str) -> String {
    f.strip_prefix("/etc/").unwrap_or(f).to_string()
}

fn timeline(n: usize, json: bool) -> Done {
    let t = Timeline::read(&Store::default())?;
    if json {
        let l: Vec<_> = t.updates.iter().take(n).collect();
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({ "updates": l, "points": t.points })).unwrap());
        return Ok(0);
    }
    let all = t.moments();
    for m in all.iter().take(n) {
        match m {
            Moment::Update(u) => {
                println!("{:>6}  {}  {}{}", format!("#{}", u.id), when(u.begin), u.title(), if u.worked { "" } else { "  (it reported an error)" });
                let x = u.notable();
                if !x.is_empty() {
                    println!("        {}", x.join(", "));
                }
            }
            Moment::Point(p) => println!("{:>6}  {}  {} (settings only)", format!("P{}", p.id), when(p.time), tame(&point_title(p))),
        }
    }
    if all.len() > n {
        println!("\n{} older. To see more: phosphor-rewind timeline {}", all.len() - n, n * 3);
    }
    println!("\nOne in full: phosphor-rewind show {}", t.updates.first().map_or(1, |u| u.id));
    Ok(0)
}

fn packages(u: &Update) {
    for c in &u.changes {
        let k = format!("{:?}", c.kind).to_lowercase();
        println!("  {k:<11} {}  {}", tame(&c.name), c.versions());
    }
}

fn files(d: &[Diff]) {
    for f in d {
        let w = match f.what {
            What::Added => "new",
            What::Removed => "gone",
            What::Changed => "changed",
            What::Rights => "permissions",
        };
        println!("  {w:<11} /etc/{}{}", tame(&f.path), if f.hidden { "  (private)" } else { "" });
    }
}

fn show(id: i64, json: bool) -> Done {
    let s = Store::default();
    let t = Timeline::read(&s)?;
    let u = t.update(id).ok_or(format!("There's no update #{id}."))?;
    let set = t.settings_of(u, &s);
    let plan = undo::plan(&t.updates, id, &undo::installed()?, &undo::running_kernel())?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({ "update": u, "settings_changed": set.as_ref().map(|x| &x.2), "undo": plan })).unwrap()
        );
        return Ok(0);
    }
    println!("Update #{id}, {}\n{}, by {}\n", when(u.begin), u.title(), u.by());
    packages(u);
    match &set {
        None => println!("\nThe settings weren't saved around this update."),
        Some((_, _, d)) if d.is_empty() => println!("\nIt changed no settings."),
        Some((b, _, d)) => {
            println!("\nSettings that changed during it:");
            files(d);
            println!("\nTo see one: phosphor-rewind diff {} FILE", b.id);
        }
    }
    println!();
    match plan.blocked.first() {
        Some(b) => print!("{}", wrap(&format!("It can't be undone now. {b}"), columns(), "")),
        None => println!("To undo it: phosphor-rewind undo {id}"),
    }
    Ok(0)
}

fn undo_it(id: i64) -> Done {
    let t = Timeline::read(&Store::default())?;
    let u = t.update(id).ok_or(format!("There's no update #{id}."))?;
    let p = undo::plan(&t.updates, id, &undo::installed()?, &undo::running_kernel())?;
    if !p.blocked.is_empty() {
        p.blocked.iter().for_each(|b| eprint!("{}", wrap(b, columns(), "")));
        return Ok(1);
    }
    println!("Update #{id}, {}: {}\n\nUndoing it would:", when(u.begin), u.title());
    for s in &p.steps {
        println!("  {}  {}", tame(&s.name), s.words());
    }
    println!("\nLooking whether the older versions can still be had\u{2026}");
    let found = Shelf::default().find(&p)?;
    if !found.gone.is_empty() {
        println!("\nThis can't be undone: these aren't kept here, and no source or archive has them:");
        found.gone.iter().for_each(|g| println!("  {}", tame(g)));
        return Ok(1);
    }
    print!("\n{}", wrap(found.words(), columns(), ""));
    p.warnings.iter().for_each(|w| print!("\n{}", wrap(w, columns(), "")));
    println!();
    if !ask("Undo this update?")? {
        println!("Nothing was changed.");
        return Ok(1);
    }
    let d = runner::undo_update(&p, found.place, true, &|l| eprintln!("  {l}"))?;
    if !d.worked {
        eprintln!("\n{}", d.output);
        return Ok(1);
    }
    println!(
        "\nUndone. {}",
        if u.has_kernel() {
            "Restart the PC to use the older kernel."
        } else {
            "Restart the programs it was about, or the PC, to use the older versions."
        }
    );
    // A package's own settings file usually went back with it. What's left is worth a look.
    let store = Store::default();
    if let Some((b, _, d)) = t.settings_of(u, &store) {
        let now = Timeline::since(&b, &store).unwrap_or_default();
        let left = d.iter().filter(|x| !x.hidden && now.iter().any(|n| n.path == x.path)).count();
        if left > 0 {
            println!(
                "{} from that update {} still changed. To look: phosphor-rewind changes {}",
                count(left, "settings file"),
                if left == 1 { "is" } else { "are" },
                b.id
            );
        }
    }
    Ok(0)
}

fn kept() -> Done {
    let (r, s) = (Shelf::default().rules(), Shelf::default().status());
    if !r.on {
        println!("Older packages aren't kept. Undo then depends on the internet. To keep them: phosphor-rewind keep on");
        return Ok(0);
    }
    println!("{} kept, {} of at most {} GB", count(s.packages, "older package"), size(s.bytes), r.limit_gb);
    println!(
        "Last looked after: {}",
        if s.time == 0 { "not yet. It happens a few minutes after an update, and once a day".into() } else { when(s.time) }
    );
    if !s.note.is_empty() {
        println!("{}", s.note);
    }
    if !s.missing.is_empty() {
        println!("Couldn't be had: {}", tame(&s.missing.keys().take(8).cloned().collect::<Vec<_>>().join(", ")));
    }
    Ok(0)
}

fn points() -> Done {
    let s = Store::default();
    let all = s.points();
    if all.is_empty() {
        println!("No settings were saved yet. It happens before and after every update, or now: phosphor-rewind save");
    }
    let mut last = "";
    for p in &all {
        println!("{:>6}  {}  {}{}", p.id, when(p.time), tame(&point_title(p)), if p.state == last { ", nothing changed" } else { "" });
        last = &p.state;
    }
    Ok(0)
}

fn changes(a: i64, b: Option<i64>) -> Done {
    let s = Store::default();
    let p = s.point(a as u64)?;
    let d = match b {
        None => Timeline::since(&p, &s)?,
        Some(b) => rewind_core::etc::compare(&s.read(&p, false)?, &s.read(&s.point(b as u64)?, false)?),
    };
    println!("{} since {}:", if d.is_empty() { "No settings changed" } else { "Settings that changed" }, when(p.time));
    files(&d);
    if b.is_none() {
        println!("\nPrivate files are left out: only an administrator may compare them with now.");
    }
    Ok(0)
}

fn diff(id: i64, f: &str) -> Done {
    let (s, f) = (Store::default(), etc_path(f));
    let p = s.point(id as u64)?;
    let then = s.read(&p, false)?;
    let old = match then.get(&f) {
        Some(i) if i.t == "l" => format!("link to {}\n", i.to).into_bytes(),
        Some(i) if i.hidden => return Err("That file is private, so only its name is shown. It can still be put back.".into()),
        Some(i) => s.contents(&i.sum)?,
        None => vec![],
    };
    let path = Path::new("/etc").join(&f);
    let new = if path.symlink_metadata().is_ok_and(|m| m.is_symlink()) {
        format!("link to {}\n", std::fs::read_link(&path).map_err(|e| e.to_string())?.display()).into_bytes()
    } else {
        match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && then.contains_key(&f) => vec![],
            Err(e) => return Err(format!("{}: {e}", path.display())),
        }
    };
    let Some(l) = lines(&old, &new) else {
        println!("It changed, but it isn't text.");
        return Ok(0);
    };
    if l.is_empty() {
        println!("/etc/{} is the same as on {}.", tame(&f), when(p.time));
        return Ok(0);
    }
    println!("- on {}\n+ now\n", when(p.time));
    let color = std::io::stdout().is_terminal();
    for (m, t) in l {
        let (c, s) = match m {
            Mark::Same => ("", " "),
            Mark::Old => ("\x1b[33m", "-"),
            Mark::New => ("\x1b[32m", "+"),
            Mark::Gap => ("", "\u{2026}"),
        };
        println!("{}{s} {t}{}", if color { c } else { "" }, if color && !c.is_empty() { "\x1b[0m" } else { "" });
    }
    Ok(0)
}

fn put_back(id: i64, f: &str) -> Done {
    let (s, f) = (Store::default(), etc_path(f));
    let p = s.point(id as u64)?;
    if let Some(w) = refuse(&f) {
        return Err(w.into());
    }
    let there = s.read(&p, false)?.contains_key(&f);
    if there {
        println!("/etc/{} goes back to how it was on {}.", tame(&f), when(p.time));
    } else {
        println!(
            "/etc/{} didn't exist on {}, so putting it back means removing it. If it's in a private folder, it goes back to how it was.",
            tame(&f),
            when(p.time)
        );
    }
    if let Some(w) = careful(&f) {
        print!("{}", wrap(w, columns(), ""));
    }
    println!("The way it is now is saved first, so this can be taken back too.");
    if !ask("Do it?")? {
        println!("Nothing was changed.");
        return Ok(1);
    }
    let r = done(runner::restore_file(id as u64, &f, true));
    if let Some(e) = r.is_ok().then(|| journal::read(&s.state)).and_then(|j| j.into_iter().rev().find_map(|e| e.before)) {
        println!("To take that back: phosphor-rewind put-back {e} {}", rewind_core::text::quoted(std::slice::from_ref(&f)));
    }
    r
}

/// A program must not be able to switch this on by itself.
fn link(w: &str) -> Done {
    let mut s = Settings::read()?;
    match w {
        "off" => s.bus = false,
        "on" => {
            println!("Phosphor Local AI, and other programs you run, may then read which packages were updated,\nwhich settings files changed and how your backup stands, and put an update on your screen\nwith the suggestion to undo it. They can't change anything.");
            if !ask("Allow it?")? {
                return Ok(1);
            }
            s.bus = true;
        }
        _ => return Err("link on or link off".into()),
    }
    s.save()?;
    println!("Phosphor Link is {w}.");
    Ok(0)
}

// ---- your files ------------------------------------------------------------------

fn backups(a: &[&str], json: bool) -> Done {
    let mut s = Settings::read()?;
    match a {
        ["--scheduled"] => Ok(backup::scheduled(&s)),
        [] => run(&s),
        ["setup"] => setup(&mut s),
        ["connect"] => {
            let t = place(&s)?;
            let c = hidden("Recovery code: ")?;
            backup::connect(&mut s, &t, &c)?;
            println!("Connected. To see what's in it: phosphor-rewind backup list");
            Ok(0)
        }
        ["status"] => {
            let st = backup::status(&s, &log::read(), now());
            if json {
                println!("{}", serde_json::to_string_pretty(&st).unwrap());
            } else {
                println!("{}\n{}", st.title, st.detail);
                if let Some(p) = &st.place {
                    println!("Where: {p}");
                    println!(
                        "How often: {}{}",
                        Every::ALL.iter().find(|e| e.0 == s.every).map_or("", |e| e.1),
                        if s.every != Every::Off && !schedule::on() { " (but the timer isn't running!)" } else { "" }
                    );
                    println!("Last restore test that worked: {}", st.last_proof.map_or("none yet".into(), when));
                } else {
                    println!("To set it up: phosphor-rewind backup setup");
                }
            }
            Ok(i32::from(st.mood == Mood::Poor))
        }
        ["list"] => {
            for x in backup::reader(&s).and_then(|r| r.snapshots()).map_err(|e| e.to_string())? {
                println!(
                    "{}  {}  {}  {}",
                    &x.id[..8.min(x.id.len())],
                    x.time.get(..16).unwrap_or("").replace('T', " "),
                    tame(&x.host),
                    tame(&x.paths.join(", "))
                );
            }
            Ok(0)
        }
        ["files", id] | ["files", id, _] => {
            let dir = a.get(2).copied().unwrap_or("/");
            for n in backup::reader(&s).and_then(|r| r.list(id, dir, false)).map_err(|e| e.to_string())? {
                println!("{:>10}  {}{}", if n.dir { String::new() } else { size(n.size) }, tame(&n.name), if n.dir { "/" } else { "" });
            }
            Ok(0)
        }
        ["restore", id, path] | ["restore", id, path, _] => {
            let to = backup::restore(&s, id, path, a.get(3).map(Path::new), |_| {}).map_err(|e| e.to_string())?;
            println!("It's in {}", to.display());
            Ok(0)
        }
        ["prove"] => {
            let p = backup::prove(&s, &Stop::default(), |t| eprintln!("{t}\u{2026}")).map_err(|e| e.to_string())?;
            println!("The backup works: {}.", backup::words(&p));
            Ok(0)
        }
        ["every", w] => {
            s.every = match *w {
                "hour" => Every::Hour,
                "day" => Every::Day,
                "week" => Every::Week,
                "off" => Every::Off,
                _ => return Err("How often? hour, day, week or off".into()),
            };
            s.save()?;
            if s.target.is_some() {
                schedule::set(s.every != Every::Off)?;
            }
            Ok(0)
        }
        ["leave"] => {
            if ask("Stop backing up? The backup that's there stays, and still needs its recovery code.")? {
                backup::leave(&mut s)?;
                println!("Stopped.");
            }
            Ok(0)
        }
        _ => Err("I don't know that. Try: phosphor-rewind --help".into()),
    }
}

fn run(s: &Settings) -> Done {
    let live = std::io::stderr().is_terminal();
    let c = backup::run(s, &Stop::default(), |f, done, all| {
        if live {
            eprint!("\r{:>3.0} %  {} of {}   ", f * 100.0, size(done), size(all));
        }
    });
    if live {
        eprint!("\r\x1b[K");
    }
    let c = c.map_err(|e| e.to_string())?;
    println!("Backed up. {} looked at, {} new, {} changed. The backup grew by {}.", count(c.files as usize, "file"), c.new, c.changed, size(c.added));
    if !c.skipped.is_empty() {
        println!("Not in it, because reading failed: {}", count(c.skipped.len(), "file"));
        c.skipped.iter().take(15).for_each(|f| println!("  {}", tame(f)));
        return Ok(3);
    }
    Ok(0)
}

fn place(s: &Settings) -> Result<Target, String> {
    if !tty() {
        return Err("This asks questions, so it needs a person at the keyboard.".into());
    }
    let d = backup::drives(&s.folders);
    println!("Where is the backup?\n  n  a NAS, or another PC with SSH");
    d.iter().enumerate().for_each(|(i, x)| println!("  {}  {} at {}, {} free", i + 1, tame(&x.name), x.mount.display(), size(x.free)));
    println!("  or type the full path of a folder");
    let a = line("> ")?;
    if a == "n" {
        let host = line("Name or address of the NAS (add :port if it isn't 22): ")?;
        let (host, port) = match host.rsplit_once(':') {
            Some((h, p)) if !h.contains(':') => (h.to_string(), p.parse().unwrap_or(0)),
            _ => (host, 22),
        };
        let user = line("User name there: ")?;
        let folder = line("Folder there [phosphor-rewind]: ")?;
        let t = Target::Nas { user, host, port, folder: if folder.is_empty() { "phosphor-rewind".into() } else { folder } };
        t.check()?;
        return Ok(t);
    }
    let folder = match a.parse::<usize>().ok().and_then(|n| d.get(n.wrapping_sub(1))) {
        Some(x) => x.mount.join("Phosphor Rewind"),
        None => PathBuf::from(&a),
    };
    let t = Target::Drive { folder };
    t.check()?;
    Ok(t)
}

fn setup(s: &mut Settings) -> Done {
    if let Some(t) = &s.target {
        return Err(format!("Backups already go to {}. To stop that first: phosphor-rewind backup leave", t.words()));
    }
    let t = place(s)?;
    if let Target::Drive { folder } = &t {
        if backup::same_drive(folder, &s.folders)
            && !ask("That's on the same drive as your files. If the drive breaks, both are gone. Use it anyway?")?
        {
            return Ok(1);
        }
    }
    println!("Looking at the place\u{2026}");
    backup::probe(s, &t)?;
    println!("\nThis goes into the backup:");
    s.folders.iter().for_each(|f| println!("  {}", f.display()));
    println!("To change that, use the window or ~/.config/phosphor-rewind/settings.json.\n");
    let code = secret::new_code()?;
    println!("{}", secret::sheet(&code, &t.words(), &t.repo()));
    println!("Write the recovery code down now, somewhere that isn't this PC.");
    let end = code.rsplit('-').next().unwrap_or("");
    while secret::tidy(&line("When you have, type its last five letters from your copy: ")?).to_ascii_uppercase() != end {
        println!("That's not it. Look at your copy again.");
    }
    backup::begin(s, &t, &code)?;
    println!("\nSet up. Make the first backup now: phosphor-rewind backup");
    Ok(0)
}

/// Ask for something without showing it.
fn hidden(q: &str) -> Result<String, String> {
    unsafe {
        let mut old: libc::termios = std::mem::zeroed();
        let have = libc::tcgetattr(0, &mut old) == 0;
        if have {
            let mut t = old;
            t.c_lflag &= !libc::ECHO;
            libc::tcsetattr(0, libc::TCSANOW, &t);
        }
        let r = line(q);
        if have {
            libc::tcsetattr(0, libc::TCSANOW, &old);
            println!();
        }
        r
    }
}
