// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Your files: setting a backup up, running it, proving that it comes back.

use crate::log::{self, Event};
use crate::restic::{Copied, Fail, Node, Restic, Stop};
use crate::settings::{cache_dir, data_dir, home, Every, Settings, Target};
use crate::{schedule, secret};
use rewind_core::text::{count, now, size, stamp, when};
use serde::Serialize;
use std::fs::File;
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};

pub fn hostname() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default().trim().to_string()
}

/// The window and the timer must not work on the backup at the same time.
pub struct Turn(#[allow(dead_code)] File);

pub fn turn() -> Result<Turn, Fail> {
    let _ = std::fs::create_dir_all(data_dir());
    let f = File::options().create(true).truncate(false).write(true).open(data_dir().join("lock")).map_err(|e| Fail::Other(e.to_string()))?;
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(Fail::Busy);
    }
    Ok(Turn(f))
}

fn engine(s: &Settings, stop: Option<&Stop>) -> Result<Restic, Fail> {
    let t = s.target.as_ref().ok_or(Fail::Other("Backups aren't set up yet.".into()))?;
    let mut r = Restic::new(t, "")?;
    r.reachable()?;
    r = Restic::new(t, &secret::lookup(&t.repo()).map_err(Fail::Other)?)?;
    if let Some(x) = stop {
        r.stop = x.clone();
    }
    Ok(r)
}

/// For reading: the list of backups, and what's in them.
pub fn reader(s: &Settings) -> Result<Restic, Fail> {
    engine(s, None)
}

/// Is this folder on the same drive as what's being backed up? Then it dies with it.
pub fn same_drive(folder: &Path, folders: &[PathBuf]) -> bool {
    let dev = |p: &Path| p.ancestors().find_map(|a| a.metadata().ok()).map(|m| m.dev());
    let d = dev(folder);
    d.is_some() && folders.iter().any(|f| dev(f) == d)
}

pub fn check_folders(folders: &[PathBuf]) -> Result<(), String> {
    if folders.is_empty() {
        return Err("Choose at least one folder.".into());
    }
    match folders.iter().find(|f| !f.is_dir()) {
        Some(f) => Err(format!("{} doesn't exist.", f.display())),
        None => Ok(()),
    }
}

const THERE: &str = "There's already a backup in that folder. Choose \"I already have a backup\", or another folder.";

/// Can a new backup go here? Asked before anyone has to copy a recovery code.
pub fn probe(s: &Settings, target: &Target) -> Result<(), String> {
    target.check()?;
    check_folders(&s.folders)?;
    if let Target::Drive { folder } = target {
        let up = folder.parent().ok_or("That isn't a folder.")?;
        if !up.is_dir() {
            return Err(format!("{} doesn't exist. Is the drive connected?", up.display()));
        }
        if folder.is_dir() && std::fs::read_dir(folder).is_ok_and(|mut d| d.next().is_some()) {
            return Err(if folder.join("config").is_file() {
                THERE.into()
            } else {
                format!("{} isn't empty. Choose another folder.", folder.display())
            });
        }
        return Ok(());
    }
    // Any code will do to see what's there.
    let look = Restic::new(target, "x").and_then(|mut r| {
        r.cache = false;
        r.open()
    });
    match look {
        Err(Fail::NoBackup) => Ok(()),
        Err(Fail::WrongCode) | Ok(_) => Err(THERE.into()),
        Err(e) => Err(e.to_string()),
    }
}

/// Start a new backup in this place. The code must already be saved by a person.
pub fn begin(s: &mut Settings, target: &Target, code: &str) -> Result<(), String> {
    probe(s, target)?;
    let r = Restic::new(target, code).map_err(|e| e.to_string())?;
    r.init().map_err(|e| match e {
        Fail::Other(m) if m.contains("already") => {
            "There's already a backup in that folder. Choose \"I already have a backup\", or another folder.".into()
        }
        e => e.to_string(),
    })?;
    finish(s, target, code, &r)
}

/// Use a backup that already exists: after a new PC, or a new installation.
pub fn connect(s: &mut Settings, target: &Target, typed: &str) -> Result<(), String> {
    target.check()?;
    let code = secret::tidy(typed);
    let r = Restic::new(target, &code).map_err(|e| e.to_string())?;
    finish(s, target, &code, &r)
}

fn finish(s: &mut Settings, target: &Target, code: &str, r: &Restic) -> Result<(), String> {
    r.open().map_err(|e| e.to_string())?;
    if std::env::var_os(secret::FILE_VAR).is_none() {
        secret::store(&target.repo(), code)?;
    }
    s.target = Some(target.clone());
    s.save()?;
    schedule::set(s.every != Every::Off)
}

/// Forget the place. The backup itself stays where it is.
pub fn leave(s: &mut Settings) -> Result<(), String> {
    if let Some(t) = s.target.take() {
        s.save()?;
        schedule::set(false)?;
        secret::forget(&t.repo());
    }
    Ok(())
}

pub fn run(s: &Settings, stop: &Stop, progress: impl FnMut(f64, u64, u64)) -> Result<Copied, Fail> {
    let _t = turn()?;
    check_folders(&s.folders).map_err(Fail::Other)?;
    let r = engine(s, Some(stop)).and_then(|r| {
        let c = r.backup(&s.folders, &s.leave_out, progress)?;
        // The backup is safe by now. Not being able to thin out old ones is no reason to call it failed.
        let prune = last(&log::read(), "backup").is_none_or(|e| e.time / (7 * 86_400) != now() / (7 * 86_400));
        if let Err(e) = r.tidy(&hostname(), prune) {
            eprintln!("Old backups weren't thinned out: {e}");
        }
        Ok(c)
    });
    let mut e = Event { time: now(), kind: "backup".into(), worked: r.is_ok(), ..Event::default() };
    match &r {
        Ok(c) => {
            e.text = format!("{} looked at, {} added", count(c.files as usize, "file"), size(c.added));
            (e.files, e.added, e.bytes, e.skipped) = (c.files, c.added, c.bytes, c.skipped.iter().take(50).cloned().collect());
        }
        Err(x) => e.text = x.to_string(),
    }
    log::add(&e);
    r
}

/// The newest one of a kind that worked.
pub fn last<'a>(all: &'a [Event], kind: &str) -> Option<&'a Event> {
    all.iter().rev().find(|e| e.kind == kind && e.worked)
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Proof {
    pub files: usize,
    pub same: usize,
    /// Changed on the PC since the backup, so there's nothing to compare with.
    pub moved_on: usize,
}

fn sum(p: &Path) -> std::io::Result<String> {
    use sha2::Digest;
    let mut f = File::open(p)?;
    let (mut h, mut b) = (sha2::Sha256::new(), vec![0u8; 1 << 20]);
    loop {
        match f.read(&mut b)? {
            0 => return Ok(rewind_core::hex(&h.finalize())),
            n => h.update(&b[..n]),
        }
    }
}

/// Really bring some files back, and hold them next to the ones on the PC.
pub fn prove(s: &Settings, stop: &Stop, say: impl Fn(&str)) -> Result<Proof, Fail> {
    let _t = turn()?;
    let r = engine(s, Some(stop)).and_then(|r| prove_with(&r, &say));
    let (worked, text) = match &r {
        Ok(p) => (true, words(p)),
        Err(e) => (false, e.to_string()),
    };
    log::add(&Event { time: now(), kind: "proof".into(), worked, text, ..Event::default() });
    r
}

pub fn words(p: &Proof) -> String {
    let mut t = format!("{} brought back, {} identical to the ones on this PC", count(p.files, "file"), p.same);
    if p.moved_on > 0 {
        t.push_str(&format!(", {} changed or gone here since the backup", p.moved_on));
    }
    t
}

fn prove_with(r: &Restic, say: &dyn Fn(&str)) -> Result<Proof, Fail> {
    let newest =
        r.snapshots()?.into_iter().find(|s| s.host == hostname()).ok_or(Fail::Other("There's no backup of this PC yet. Make one first.".into()))?;
    say("Reading part of the backup to look for damage");
    r.check(now() / (30 * 86_400))?;
    say("Choosing files to bring back");
    let mut files: Vec<Node> = r.list(&newest.id, "/", true)?.into_iter().filter(|n| n.file && n.size > 0 && n.size < 50 << 20).collect();
    if files.is_empty() {
        return Err(Fail::Other("The backup holds no files to try.".into()));
    }
    // A different handful every time.
    let mut seed = [0u8; 8];
    File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut seed)).map_err(|e| Fail::Other(e.to_string()))?;
    let mut x = u64::from_le_bytes(seed) | 1;
    let mut picked: Vec<Node> = vec![];
    let mut bytes = 0;
    while picked.len() < 30 && !files.is_empty() && bytes < 200 << 20 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let n = files.swap_remove((x % files.len() as u64) as usize);
        bytes += n.size;
        picked.push(n);
    }
    say(&format!("Bringing back {}", count(picked.len(), "file")));
    let dir = cache_dir().join(format!("proof-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).map_err(|e| Fail::Other(format!("{}: {e}", dir.display())))?;
    let out = r.restore_some(&newest.id, &picked.iter().collect::<Vec<_>>(), &dir).and_then(|_| {
        let mut p = Proof { files: 0, same: 0, moved_on: 0 };
        for n in &picked {
            let back = dir.join(n.path.trim_start_matches('/'));
            let m = back.metadata().map_err(|_| Fail::Other(format!("{} is in the list, but didn't come back.", n.path)))?;
            if m.len() != n.size {
                return Err(Fail::Other(format!("{} came back with the wrong size.", n.path)));
            }
            p.files += 1;
            // restic sets the old time on what it restores, so an untouched original has the same.
            match Path::new(&n.path).metadata() {
                Ok(o) if o.len() == m.len() && (o.mtime(), o.mtime_nsec()) == (m.mtime(), m.mtime_nsec()) => {
                    let e = |e: std::io::Error| Fail::Other(format!("{}: {e}", n.path));
                    if sum(&back).map_err(e)? != sum(Path::new(&n.path)).map_err(e)? {
                        return Err(Fail::Other(format!(
                            "{} came back different from the one on this PC. One of the two is damaged: compare them before the next backup.",
                            n.path
                        )));
                    }
                    p.same += 1;
                }
                _ => p.moved_on += 1,
            }
        }
        Ok(p)
    });
    let _ = std::fs::remove_dir_all(&dir);
    out
}

/// Into a new folder, never over something that's there.
pub fn restore(s: &Settings, snapshot: &str, path: &str, into: Option<&Path>, progress: impl FnMut(f64)) -> Result<PathBuf, Fail> {
    let r = engine(s, None)?;
    let base = into.map_or_else(home, Path::to_path_buf);
    let mut to = base.join(format!("Restored {}", stamp(now())));
    let mut n = 2;
    while to.exists() {
        to = base.join(format!("Restored {} ({n})", stamp(now())));
        n += 1;
    }
    std::fs::DirBuilder::new().mode(0o700).create(&to).map_err(|e| Fail::Other(format!("{}: {e}", to.display())))?;
    let done = r.restore(snapshot, path, &to, progress);
    log::add(&Event { time: now(), kind: "restore".into(), worked: done.is_ok(), text: format!("{path} to {}", to.display()), ..Event::default() });
    if done.is_err() {
        // Leave nothing behind that looks like a restore. Only an empty folder goes.
        let _ = std::fs::remove_dir(&to);
    }
    done.map(|_| to)
}

// ---- how things stand ------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mood {
    NotSetUp,
    Good,
    Waiting,
    Poor,
}

#[derive(Clone, Debug, Serialize)]
pub struct Status {
    pub mood: Mood,
    pub title: String,
    pub detail: String,
    pub place: Option<String>,
    pub last_backup: Option<u64>,
    pub last_proof: Option<u64>,
}

pub fn status(s: &Settings, all: &[Event], t: u64) -> Status {
    let mut x = Status {
        mood: Mood::NotSetUp,
        title: "Your files aren't backed up".into(),
        detail: String::new(),
        place: s.target.as_ref().map(Target::words),
        last_backup: None,
        last_proof: None,
    };
    if s.target.is_none() {
        return x;
    }
    x.last_backup = last(all, "backup").map(|e| e.time);
    x.last_proof = last(all, "proof").map(|e| e.time);
    let failed = all.iter().rev().find(|e| e.kind != "restore").filter(|e| !e.worked);
    let bad_proof = all.iter().rev().find(|e| e.kind == "proof").filter(|e| !e.worked);
    let Some(b) = last(all, "backup") else {
        x.mood = if failed.is_some() { Mood::Poor } else { Mood::Waiting };
        x.title = "No backup yet".into();
        x.detail = failed.map_or("Make the first one now. It takes the longest; after that only changes are copied.".into(), |e| e.text.clone());
        return x;
    };
    let late = s.every.seconds().is_some_and(|e| t.saturating_sub(b.time) > (3 * e).max(3 * 86_400));
    x.detail = format!("{}: {}.", when(b.time), b.text);
    (x.mood, x.title) = if bad_proof.is_some_and(|p| x.last_proof.is_none_or(|l| l < p.time)) {
        x.detail = bad_proof.map(|p| p.text.clone()).unwrap_or_default();
        (Mood::Poor, "The last restore test failed".into())
    } else if late {
        x.detail = format!("{} {}", x.detail, failed.map_or("", |e| &e.text));
        (Mood::Poor, format!("The last backup is {} old", count((t.saturating_sub(b.time) / 86_400) as usize, "day")))
    } else if let Some(f) = failed.filter(|f| f.time > b.time) {
        x.detail = format!("{} The last backup that worked: {}.", f.text, when(b.time));
        (Mood::Waiting, "The next backup is waiting".into())
    } else if !b.skipped.is_empty() {
        x.detail = format!(
            "{} {} couldn't be read and {} missing from it.",
            x.detail,
            count(b.skipped.len(), "file"),
            if b.skipped.len() == 1 { "is" } else { "are" }
        );
        (Mood::Waiting, "Backed up, with gaps".into())
    } else {
        (Mood::Good, "Your files are backed up".into())
    };
    x
}

/// Called every hour by the timer. Does what's due, and says nothing when nothing is.
pub fn scheduled(s: &Settings) -> i32 {
    let Some(e) = s.every.seconds().filter(|_| s.target.is_some()) else { return 0 };
    let t = now();
    let log1 = log::read();
    let stop = Stop::default();
    // A little early is fine: a daily backup shouldn't creep later every day.
    if last(&log1, "backup").is_none_or(|b| t.saturating_sub(b.time) + 1200 >= e) {
        match run(s, &stop, |_, _, _| {}) {
            Ok(c) => println!("Backed up: {} looked at, {} added", count(c.files as usize, "file"), size(c.added)),
            Err(Fail::Busy) => return 0,
            Err(x) => {
                println!("{x}");
                let st = status(s, &log::read(), t);
                if st.mood == Mood::Poor {
                    remind(&st);
                }
                return i32::from(!matches!(x, Fail::Away(_)));
            }
        }
    }
    let tried = log1.iter().rev().find(|e| e.kind == "proof").map_or(0, |e| e.time);
    let proven = last(&log1, "proof").map_or(0, |e| e.time);
    if t.saturating_sub(proven) > 30 * 86_400 && t.saturating_sub(tried) > 86_400 && last(&log::read(), "backup").is_some() {
        match prove(s, &stop, |_| {}) {
            Ok(p) => println!("Restore test: {}", words(&p)),
            Err(Fail::Busy | Fail::Away(_)) => {}
            Err(x) => {
                println!("The restore test failed: {x}");
                remind(&status(s, &log::read(), t));
                return 1;
            }
        }
    }
    0
}

/// Once a day at most.
fn remind(st: &Status) {
    let f = data_dir().join("reminded");
    let today = (now() / 86_400).to_string();
    if std::fs::read_to_string(&f).is_ok_and(|t| t == today) {
        return;
    }
    let _ = crate::settings::write(&f, &today);
    let q = |s: &str| serde_json::to_string(s).unwrap_or_default();
    let _ = std::process::Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest=org.freedesktop.Notifications",
            "--object-path=/org/freedesktop/Notifications",
            "--method=org.freedesktop.Notifications.Notify",
        ])
        .args([
            "Phosphor Rewind",
            "0",
            crate::APP_ID,
            &q(&st.title),
            &q(&st.detail),
            "[]",
            &format!("{{'desktop-entry': <'{}'>}}", crate::APP_ID),
            "--",
            "-1",
        ])
        .output();
}

#[derive(Clone, Debug, PartialEq)]
pub struct Drive {
    pub mount: PathBuf,
    pub name: String,
    pub free: u64,
}

/// Mounted drives a backup could go to: not the system's own, not the one your files are on.
pub fn drives(folders: &[PathBuf]) -> Vec<Drive> {
    let o = rewind_core::run::run(
        &["lsblk", "-J", "-b", "-o", "NAME,LABEL,MOUNTPOINTS,FSTYPE,FSAVAIL,SIZE,MODEL,RO"],
        std::time::Duration::from_secs(10),
    );
    let v: serde_json::Value = o.ok().and_then(|o| serde_json::from_str(&o.out).ok()).unwrap_or_default();
    let mut out = vec![];
    fn walk(v: &serde_json::Value, model: &str, out: &mut Vec<Drive>) {
        for d in v.as_array().into_iter().flatten() {
            let s = |k: &str| d[k].as_str().unwrap_or("").trim().to_string();
            let model = if s("model").is_empty() { model.to_string() } else { s("model") };
            for m in d["mountpoints"].as_array().into_iter().flatten().filter_map(|m| m.as_str()) {
                let system = ["/", "/home", "/var", "/usr", "/tmp", "/opt", "/srv", "/root"].contains(&m)
                    || ["/boot", "/tmp/", "/var/", "/snap", "/sys", "/etc", "[SWAP]"].iter().any(|x| m.starts_with(x));
                if system || d["ro"] == true || s("fstype") == "iso9660" {
                    continue;
                }
                let name = if s("label").is_empty() {
                    if model.is_empty() {
                        m.rsplit('/').next().unwrap_or(m).to_string()
                    } else {
                        model.clone()
                    }
                } else {
                    s("label")
                };
                out.push(Drive {
                    mount: m.into(),
                    name,
                    free: d["fsavail"].as_u64().or(d["fsavail"].as_str().and_then(|x| x.parse().ok())).unwrap_or(0),
                });
            }
            walk(&d["children"], &model, out);
        }
    }
    walk(&v["blockdevices"], "", &mut out);
    out.retain(|d| !same_drive(&d.mount, folders));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moods() {
        let day = 86_400;
        let t = 100 * day;
        let ev = |kind: &str, time, worked| Event { time, kind: kind.into(), worked, text: "x".into(), ..Event::default() };
        let mut s = Settings::default();
        assert_eq!(status(&s, &[], t).mood, Mood::NotSetUp);
        s.target = Some(Target::Drive { folder: "/mnt/x/b".into() });
        let m = |l: &[Event]| status(&s, l, t).mood;
        assert_eq!(m(&[]), Mood::Waiting);
        assert_eq!(m(&[ev("backup", t - 9, true)]), Mood::Good);
        assert_eq!(m(&[ev("backup", t - day, true), ev("backup", t - 9, false)]), Mood::Waiting);
        assert_eq!(m(&[ev("backup", t - 9 * day, true), ev("backup", t - 9, false)]), Mood::Poor);
        // A failed restore test isn't covered up by the next backup, only by a good test.
        assert_eq!(m(&[ev("proof", t - 99, false), ev("backup", t - 9, true)]), Mood::Poor);
        assert_eq!(m(&[ev("proof", t - 99, false), ev("proof", t - 50, true), ev("backup", t - 9, true)]), Mood::Good);
        let gaps = Event { skipped: vec!["/a".into()], ..ev("backup", t - 9, true) };
        assert_eq!(status(&s, &[gaps], t).title, "Backed up, with gaps");
    }
}
