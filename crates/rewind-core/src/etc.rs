// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Saved copies of the system's settings, `/etc`. Each file's contents are kept once,
//! named after their checksum, so a copy before and after every update costs next to
//! nothing. What any account may read in /etc may be read here too, so looking needs no
//! password. Everything else is only for root, and only its name and "it changed" show.

use crate::sha;
use crate::text::now;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::ffi::{CString, OsStr};
use std::fs::{DirBuilder, File, OpenOptions, Permissions};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Rewritten all the time by the system itself, or useless in another moment.
const SKIP: [&str; 11] = [
    "ld.so.cache",
    ".updated",
    "mtab",
    "adjtime",
    ".pwd.lock",
    "resolv.conf",
    "udev/hwdb.bin",
    "lvm/cache",
    "cups/subscriptions.conf",
    "cups/subscriptions.conf.O",
    "phosphor-rewind.tmp",
];
/// Accounts and passwords belong together, and an old mix of them can lock everyone out.
const REFUSE: [&str; 14] = [
    "passwd",
    "shadow",
    "group",
    "gshadow",
    "passwd-",
    "shadow-",
    "group-",
    "gshadow-",
    "subuid",
    "subgid",
    "machine-id",
    "selinux/targeted",
    "pki/ca-trust/extracted",
    "ld.so.cache",
];
const BIGGEST: u64 = 64 << 20;
const KEEP_AUTO: usize = 80;
const KEEP_HAND: usize = 40;
const XATTRS: [&str; 3] = ["security.selinux", "system.posix_acl_access", "system.posix_acl_default"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    BeforeUpdate,
    AfterUpdate,
    ByHand,
    BeforeRestore,
}

/// One moment that was saved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub id: u64,
    pub time: u64,
    pub reason: Reason,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Two points with the same state are the same settings.
    pub state: String,
    pub files: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// `f`ile, `d`irectory or `l`ink
    pub t: String,
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    /// Checksum of the contents, or for a hidden one a mark that only tells "changed".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sum: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub to: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub x: BTreeMap<String, String>,
    /// Only root may read it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

pub type State = BTreeMap<String, Item>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum What {
    Added,
    Removed,
    Changed,
    /// Same contents, other owner or permissions.
    Rights,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Diff {
    pub path: String,
    pub what: What,
    pub hidden: bool,
    #[serde(skip)]
    pub old: Option<Item>,
    #[serde(skip)]
    pub new: Option<Item>,
}

pub struct Store {
    pub state: PathBuf,
    pub etc: PathBuf,
}

impl Default for Store {
    fn default() -> Store {
        Store { state: crate::STATE.into(), etc: "/etc".into() }
    }
}

fn skip(p: &str) -> bool {
    SKIP.iter().any(|s| p == *s || p.strip_prefix(s).is_some_and(|r| r.starts_with('/')))
        || p.rsplit('/').next().is_some_and(|n| n.starts_with(".phosphor-rewind."))
}

/// Why this file can't be put back by Rewind. `None`: it can.
pub fn refuse(p: &str) -> Option<&'static str> {
    let hit = REFUSE.iter().any(|s| p == *s || p.strip_prefix(s).is_some_and(|r| r.starts_with('/')));
    hit.then_some("This file belongs to a set that has to fit together (accounts, passwords, the PC's identity or the security policy). Putting back one old piece could lock you out, so Rewind doesn't.")
}

/// Worth an extra warning before it's put back.
pub fn careful(p: &str) -> Option<&'static str> {
    match p {
        "fstab" | "crypttab" => {
            Some("This file decides which drives are used when the PC starts. If a drive in it no longer exists, the PC may stop while starting.")
        }
        "default/grub" => Some("This file is only used when the start menu is written again, so putting it back changes nothing by itself."),
        _ if p == "sudoers" || p.starts_with("sudoers.d/") || p.starts_with("pam.d/") || p.starts_with("authselect/") => {
            Some("This file decides who may sign in or become an administrator. Keep another administrator session open while you try it.")
        }
        _ if p.starts_with("ssh/") => {
            Some("This file belongs to remote sign-in. If you're connected over SSH, keep this session open while you try it.")
        }
        _ => None,
    }
}

fn xattr(p: &Path, name: &str) -> Option<Vec<u8>> {
    let (p, n) = (CString::new(p.as_os_str().as_bytes()).ok()?, CString::new(name).ok()?);
    let mut b = vec![0u8; 4096];
    let r = unsafe { libc::lgetxattr(p.as_ptr(), n.as_ptr(), b.as_mut_ptr().cast(), b.len()) };
    (r > 0).then(|| {
        b.truncate(r as usize);
        b
    })
}
fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).filter_map(|i| u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()).collect()
}

fn slurp(p: &Path) -> std::io::Result<Vec<u8>> {
    // A name can turn into a pipe between looking and opening; never wait on one.
    let f = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(p)?;
    if !f.metadata()?.is_file() {
        return Err(std::io::Error::other("not a file"));
    }
    let mut b = vec![];
    f.take(BIGGEST).read_to_end(&mut b)?;
    Ok(b)
}

type Keep<'a> = &'a mut dyn FnMut(&[u8], bool) -> Result<(), String>;

/// Walk /etc. `keep` gets the contents of every file that could be read.
fn walk(root: &Path, keep: Keep) -> Result<State, String> {
    let mut out = State::new();
    let mut todo = vec![(String::new(), true)];
    while let Some((dir, open)) = todo.pop() {
        let Ok(list) = std::fs::read_dir(root.join(&dir)) else {
            if dir.is_empty() {
                return Err(format!("{} can't be read", root.display()));
            }
            continue; // an ordinary account can't look in there
        };
        for e in list.flatten() {
            let name = e.file_name();
            // A name that isn't UTF-8 can't be written down in the list; none belong in /etc.
            let Some(name) = name.to_str() else { continue };
            let p = if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") };
            let full = e.path();
            let Ok(m) = full.symlink_metadata() else { continue };
            if skip(&p) {
                continue;
            }
            let k = m.file_type();
            let everyone = m.mode() & 0o004 != 0;
            let mut it = Item { mode: m.mode() & 0o7777, uid: m.uid(), gid: m.gid(), ..Item::default() };
            for x in XATTRS {
                if let Some(v) = xattr(&full, x) {
                    it.x.insert(x.into(), crate::hex(&v));
                }
            }
            if k.is_dir() {
                it.t = "d".into();
                let o = open && m.mode() & 0o005 == 0o005;
                it.hidden = !o;
                todo.push((p.clone(), o));
            } else if k.is_symlink() {
                it.t = "l".into();
                it.to = std::fs::read_link(&full).map(|t| t.to_string_lossy().into_owned()).unwrap_or_default();
                it.hidden = !open;
            } else if k.is_file() && m.len() < BIGGEST {
                it.t = "f".into();
                it.hidden = !open || !everyone;
                it.size = m.len();
                match slurp(&full) {
                    Ok(b) => {
                        it.sum = sha(&b);
                        keep(&b, it.hidden)?;
                    }
                    Err(_) if it.hidden => {}
                    Err(_) => continue, // deleted meanwhile
                }
            } else {
                continue;
            }
            out.insert(p, it);
        }
    }
    Ok(out)
}

/// What everyone may know: hidden files lose their size and checksum and keep a mark
/// that can't be guessed from the contents, hidden folders lose what's inside.
fn public(full: &State, salt: &[u8]) -> State {
    let mark = |s: &str| sha(&[salt, s.as_bytes()].concat())[..24].to_string();
    let mut out = State::new();
    for (p, it) in full {
        let inside = p.match_indices('/').any(|(i, _)| full.get(&p[..i]).is_some_and(|d| d.t == "d" && d.hidden));
        if inside {
            continue;
        }
        let mut it = it.clone();
        if it.hidden {
            let seen = if it.t == "d" {
                let pre = format!("{p}/");
                full.range(pre.clone()..)
                    .take_while(|x| x.0.starts_with(&pre))
                    .map(|(k, v)| format!("{k}\t{}\t{}\t{:o}\n", v.sum, v.to, v.mode))
                    .collect()
            } else {
                format!("{p}\t{}", it.sum)
            };
            it.sum = mark(&seen);
            it.size = 0;
        }
        out.insert(p.clone(), it);
    }
    out
}

pub fn compare(old: &State, new: &State) -> Vec<Diff> {
    let mut out = vec![];
    let names: std::collections::BTreeSet<&String> = old.keys().chain(new.keys()).collect();
    for p in names {
        let (o, n) = (old.get(p), new.get(p));
        let what = match (o, n) {
            (None, Some(_)) => What::Added,
            (Some(_), None) => What::Removed,
            (Some(a), Some(b)) => {
                // Without both marks there's nothing to go by; the caller says so.
                let known = !(a.hidden || b.hidden) || (!a.sum.is_empty() && !b.sum.is_empty() && a.hidden == b.hidden);
                if a.t != b.t || a.to != b.to || (known && a.sum != b.sum) {
                    What::Changed
                } else if (a.mode, a.uid, a.gid) != (b.mode, b.uid, b.gid) {
                    What::Rights
                } else {
                    continue;
                }
            }
            _ => continue,
        };
        // A new folder shows through the files in it.
        let dir = |i: Option<&Item>| i.is_none_or(|i| i.t == "d" && !i.hidden);
        if dir(o) && dir(n) && what != What::Rights {
            continue;
        }
        out.push(Diff {
            path: p.clone(),
            what,
            hidden: o.is_some_and(|i| i.hidden) || n.is_some_and(|i| i.hidden),
            old: o.cloned(),
            new: n.cloned(),
        });
    }
    out
}

struct Lock(#[allow(dead_code)] File);

impl Store {
    pub fn new(state: impl Into<PathBuf>, etc: impl Into<PathBuf>) -> Store {
        Store { state: state.into(), etc: etc.into() }
    }

    fn lock(&self) -> Result<Lock, String> {
        let f = OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(self.state.join("lock"));
        let f = f.map_err(|e| format!("{} can't be written to: {e}", self.state.display()))?;
        for _ in 0..200 {
            if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
                return Ok(Lock(f));
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        Err("another saved point is still being made".into())
    }

    fn dir(&self, name: &str, mode: u32) -> Result<PathBuf, String> {
        let d = if name.is_empty() { self.state.clone() } else { self.state.join(name) };
        match DirBuilder::new().mode(mode).create(&d) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && d.symlink_metadata().is_ok_and(|m| m.is_dir()) => {}
            Err(e) => return Err(format!("{}: {e}", d.display())),
        }
        Ok(d)
    }

    fn room(&self) -> u64 {
        let Ok(p) = CString::new(self.state.as_os_str().as_bytes()) else { return 0 };
        unsafe {
            let mut s: libc::statvfs = std::mem::zeroed();
            if libc::statvfs(p.as_ptr(), &mut s) != 0 {
                return u64::MAX;
            }
            s.f_bavail * s.f_frsize
        }
    }

    pub fn points(&self) -> Vec<Point> {
        let t = std::fs::read_to_string(self.state.join("index.jsonl")).unwrap_or_default();
        t.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }

    pub fn point(&self, id: u64) -> Result<Point, String> {
        self.points().into_iter().find(|p| p.id == id).ok_or(format!("there is no saved point {id}"))
    }

    /// `full` needs root.
    pub fn read(&self, p: &Point, full: bool) -> Result<State, String> {
        if p.state.len() != 64 || !p.state.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("the list of saved points is damaged".into());
        }
        let f = self.state.join(if full { "private" } else { "public" }).join(format!("{}.json", p.state));
        let t = std::fs::read(&f).map_err(|e| format!("saved point {} can't be read: {e}", p.id))?;
        serde_json::from_slice(&t).map_err(|e| format!("saved point {} is damaged: {e}", p.id))
    }

    /// The settings as they are now, as far as whoever asks may see them.
    pub fn live(&self) -> Result<State, String> {
        let mut s = walk(&self.etc, &mut |_, _| Ok(()))?;
        // Marks are made with root's secret; without it hidden files can't be compared.
        s.values_mut().filter(|i| i.hidden).for_each(|i| i.sum.clear());
        let inside: Vec<String> = s.keys().filter(|p| p.match_indices('/').any(|(i, _)| s.get(&p[..i]).is_some_and(|d| d.hidden))).cloned().collect();
        inside.iter().for_each(|p| {
            s.remove(p);
        });
        Ok(s)
    }

    pub fn contents(&self, sum: &str) -> Result<Vec<u8>, String> {
        if sum.len() != 64 || !sum.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("only an administrator can read this file".into());
        }
        let b = std::fs::read(self.state.join("objects").join(&sum[..2]).join(&sum[2..])).map_err(|e| {
            if e.kind() == std::io::ErrorKind::PermissionDenied {
                "only an administrator can read this file".to_string()
            } else {
                format!("the saved contents can't be read: {e}")
            }
        })?;
        if sha(&b) != sum {
            return Err("the saved contents are damaged, so they won't be used".into());
        }
        Ok(b)
    }

    fn put(&self, b: &[u8], hidden: bool, made: &mut HashSet<String>) -> Result<(), String> {
        let s = sha(b);
        let d = self.dir(&format!("objects/{}", &s[..2]), 0o755)?;
        let f = d.join(&s[2..]);
        if hidden || !made.contains(&s) {
            let there = f.symlink_metadata().ok().filter(|m| m.is_file() && m.len() == b.len() as u64);
            match there {
                // Readable once, private now: then it's private here too.
                Some(m) if hidden && m.mode() & 0o077 != 0 => {
                    std::fs::set_permissions(&f, Permissions::from_mode(0o600)).map_err(|e| e.to_string())?
                }
                Some(_) => {}
                None => whole(&f, b, if hidden { 0o600 } else { 0o644 }).map_err(|e| format!("{}: {e}", f.display()))?,
            }
            made.insert(s);
        }
        Ok(())
    }

    fn salt(&self) -> Result<Vec<u8>, String> {
        let f = self.state.join("salt");
        if let Ok(b) = std::fs::read(&f) {
            if b.len() == 32 {
                return Ok(b);
            }
        }
        let mut b = vec![0u8; 32];
        File::open("/dev/urandom").and_then(|mut r| r.read_exact(&mut b)).map_err(|e| e.to_string())?;
        whole(&f, &b, 0o600).map_err(|e| e.to_string())?;
        Ok(b)
    }

    pub fn save(&self, reason: Reason, note: &str) -> Result<Point, String> {
        self.dir("", 0o755)?;
        let _l = self.lock()?;
        self.save_locked(reason, note)
    }

    fn save_locked(&self, reason: Reason, note: &str) -> Result<Point, String> {
        if self.room() < 200 << 20 {
            return Err("the drive is nearly full, so no point was saved".into());
        }
        for (d, m) in [("objects", 0o755), ("public", 0o755), ("private", 0o700)] {
            self.dir(d, m)?;
        }
        let salt = self.salt()?;
        let mut made = HashSet::new();
        let full = walk(&self.etc, &mut |b, hidden| self.put(b, hidden, &mut made))?;
        let text = serde_json::to_vec(&full).map_err(|e| e.to_string())?;
        let state = sha(&text);
        let there = |d: &str| self.state.join(d).join(format!("{state}.json"));
        if !there("private").exists() || !there("public").exists() {
            whole(&there("private"), &text, 0o600).map_err(|e| e.to_string())?;
            let open = serde_json::to_vec(&public(&full, &salt)).map_err(|e| e.to_string())?;
            whole(&there("public"), &open, 0o644).map_err(|e| e.to_string())?;
        }
        let mut all = self.points();
        let note: String = crate::text::tame(note).chars().take(120).collect();
        let p = Point {
            id: all.iter().map(|p| p.id).max().unwrap_or(0) + 1,
            time: now(),
            reason,
            note,
            state,
            files: full.values().filter(|i| i.t == "f").count(),
        };
        all.push(p.clone());
        // Everything has to be on the drive before the list says it is.
        if let Ok(d) = File::open(&self.state) {
            unsafe { libc::syncfs(d.as_raw_fd()) };
        }
        self.prune(&mut all)?;
        Ok(p)
    }

    /// Write the list, then clear away what no point needs any more.
    fn prune(&self, all: &mut Vec<Point>) -> Result<(), String> {
        let hand = |p: &Point| p.reason == Reason::ByHand;
        let (mut a, mut h) = (0, 0);
        let mut keep: Vec<Point> = all
            .iter()
            .rev()
            .filter(|p| {
                let n = if hand(p) { &mut h } else { &mut a };
                *n += 1;
                *n <= if hand(p) { KEEP_HAND } else { KEEP_AUTO }
            })
            .cloned()
            .collect();
        keep.reverse();
        let dropped = keep.len() < all.len();
        *all = keep;
        let t: String = all.iter().filter_map(|p| serde_json::to_string(p).ok()).map(|l| l + "\n").collect();
        whole(&self.state.join("index.jsonl"), t.as_bytes(), 0o644).map_err(|e| format!("the list of saved points can't be written: {e}"))?;
        if !dropped {
            return Ok(());
        }
        let states: HashSet<&str> = all.iter().map(|p| p.state.as_str()).collect();
        for d in ["private", "public"] {
            for e in std::fs::read_dir(self.state.join(d)).into_iter().flatten().flatten() {
                if e.path().file_stem().and_then(OsStr::to_str).is_some_and(|s| !states.contains(s)) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        let mut used = HashSet::new();
        for p in all.iter() {
            // If one list can't be read, nothing is thrown away.
            let Ok(s) = self.read(p, true) else { return Ok(()) };
            used.extend(s.into_values().map(|i| i.sum));
        }
        for d in std::fs::read_dir(self.state.join("objects")).into_iter().flatten().flatten() {
            for e in std::fs::read_dir(d.path()).into_iter().flatten().flatten() {
                let s = format!("{}{}", d.file_name().to_string_lossy(), e.file_name().to_string_lossy());
                if !used.contains(&s) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        Ok(())
    }

    /// Put one file back as it was, or take away one that wasn't there. The way it is
    /// now is saved first, so this can be taken back as well. Root only.
    pub fn restore(&self, id: u64, path: &str) -> Result<(Point, String), String> {
        if path.is_empty() || path.starts_with('/') || path.split('/').any(|c| c.is_empty() || c == "." || c == "..") {
            return Err("that isn't a file in /etc".into());
        }
        if let Some(why) = refuse(path) {
            return Err(why.into());
        }
        let _l = self.lock()?;
        let p = self.point(id)?;
        let then = self.read(&p, true)?;
        // Every folder on the way must be a real one, not a link to somewhere else.
        let mut at = self.etc.clone();
        let parts: Vec<&str> = path.split('/').collect();
        for (i, c) in parts[..parts.len() - 1].iter().enumerate() {
            at.push(c);
            match at.symlink_metadata() {
                Ok(m) if m.is_dir() => {}
                Ok(_) => return Err(format!("{} isn't a folder now", at.display())),
                Err(_) if then.contains_key(path) => {
                    let d = then.get(&parts[..=i].join("/")).filter(|d| d.t == "d").ok_or("its folder isn't in the saved point")?;
                    DirBuilder::new().mode(0o700).create(&at).map_err(|e| format!("{}: {e}", at.display()))?;
                    dress(&at, d)?;
                }
                Err(_) => return Err("it's already gone".into()),
            }
        }
        let to = at.join(parts[parts.len() - 1]);
        let now = to.symlink_metadata().ok();
        if now.as_ref().is_some_and(|m| m.is_dir()) {
            return Err("that's a folder now. Rewind puts back single files".into());
        }
        let Some(it) = then.get(path) else {
            if now.is_none() {
                return Err("it wasn't there then, and isn't now".into());
            }
            let before = self.save_locked(Reason::BeforeRestore, &format!("before removing {path}"))?;
            std::fs::remove_file(&to).map_err(|e| format!("{}: {e}", to.display()))?;
            return Ok((before, format!("/etc/{path} was removed: it didn't exist then")));
        };
        if it.t == "d" {
            return Err("that's a folder. Rewind puts back single files".into());
        }
        let tmp = at.join(format!(".phosphor-rewind.{}", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let made = (|| {
            if it.t == "l" {
                std::os::unix::fs::symlink(&it.to, &tmp).map_err(|e| e.to_string())?;
            } else {
                let b = self.contents(&it.sum)?;
                let mut f = OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .mode(0o600)
                    .custom_flags(libc::O_NOFOLLOW)
                    .open(&tmp)
                    .map_err(|e| e.to_string())?;
                f.write_all(&b).and_then(|_| f.sync_all()).map_err(|e| e.to_string())?;
                if path == "sudoers" || path.starts_with("sudoers.d/") {
                    let t = tmp.to_string_lossy();
                    let o = crate::run::run(&["visudo", "-cf", &t], std::time::Duration::from_secs(20))?;
                    if !o.ok() {
                        return Err("sudo itself calls that old version wrong, so it wasn't put back".into());
                    }
                }
            }
            dress(&tmp, it)?;
            let before = self.save_locked(Reason::BeforeRestore, &format!("before putting back {path}"))?;
            std::fs::rename(&tmp, &to).map_err(|e| format!("{}: {e}", to.display()))?;
            if let Ok(d) = File::open(&at) {
                let _ = d.sync_all();
            }
            Ok(before)
        })();
        if made.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        made.map(|b| (b, format!("/etc/{path} is back as it was on {}", crate::text::when(p.time))))
    }
}

/// Owner, permissions and labels.
fn dress(p: &Path, it: &Item) -> Result<(), String> {
    let c = CString::new(p.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
    let bad = |w: &str| format!("{w} of {} can't be set: {}", p.display(), std::io::Error::last_os_error());
    unsafe {
        if libc::lchown(c.as_ptr(), it.uid, it.gid) != 0 {
            return Err(bad("the owner"));
        }
        if it.t != "l" && libc::chmod(c.as_ptr(), it.mode) != 0 {
            return Err(bad("the permissions"));
        }
        for (k, v) in &it.x {
            let (n, v) = (CString::new(k.as_str()).map_err(|e| e.to_string())?, unhex(v));
            // Without SELinux there's no label to set, and that's fine.
            if libc::lsetxattr(c.as_ptr(), n.as_ptr(), v.as_ptr().cast(), v.len(), 0) != 0
                && std::io::Error::last_os_error().raw_os_error() != Some(libc::EOPNOTSUPP)
            {
                return Err(bad("the security label"));
            }
        }
    }
    Ok(())
}

/// Whole or not at all.
fn whole(p: &Path, b: &[u8], mode: u32) -> std::io::Result<()> {
    let mut t = p.as_os_str().to_owned();
    t.push(".new");
    let _ = std::fs::remove_file(&t);
    let mut f = OpenOptions::new().create_new(true).write(true).mode(mode).custom_flags(libc::O_NOFOLLOW).open(&t)?;
    f.set_permissions(Permissions::from_mode(mode))?;
    f.write_all(b)?;
    std::fs::rename(&t, p)
}

/// The points around an update: just before it, and just after. Both are made while the
/// update runs, so they lie between its begin and its end; updates can follow each other
/// within seconds.
pub fn around(points: &[Point], begin: u64, end: u64) -> (Option<&Point>, Option<&Point>) {
    let Some(after) = points.iter().rev().find(|p| p.reason == Reason::AfterUpdate && p.time >= begin && p.time <= end) else { return (None, None) };
    let earlier = || points.iter().rev().filter(|p| p.id < after.id);
    // Something that only adds packages has no "before" of its own.
    let before = earlier().find(|p| p.reason == Reason::BeforeUpdate && p.time >= begin).or_else(|| earlier().next());
    (before, Some(after))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc(name: &str) -> (PathBuf, Store) {
        let d = std::env::temp_dir().join(format!("rw-etc-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("etc/app")).unwrap();
        for d in ["etc", "etc/app"].map(|x| d.join(x)) {
            std::fs::set_permissions(d, Permissions::from_mode(0o755)).unwrap();
        }
        let s = Store::new(d.join("state"), d.join("etc"));
        put(&s, "app/a.conf", "one\n", 0o644);
        put(&s, "secret", "hush\n", 0o600);
        (d, s)
    }
    fn put(s: &Store, p: &str, t: &str, mode: u32) {
        std::fs::write(s.etc.join(p), t).unwrap();
        std::fs::set_permissions(s.etc.join(p), Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn save_compare_restore_and_take_that_back() {
        let (d, s) = pc("round");
        let a = s.save(Reason::BeforeUpdate, "").unwrap();
        put(&s, "app/a.conf", "two\n", 0o600);
        put(&s, "app/new", "x", 0o644);
        put(&s, "secret", "other\n", 0o600);
        let b = s.save(Reason::AfterUpdate, "").unwrap();
        let c = compare(&s.read(&a, false).unwrap(), &s.read(&b, false).unwrap());
        assert_eq!(
            c.iter().map(|x| (x.path.as_str(), x.what, x.hidden)).collect::<Vec<_>>(),
            [("app/a.conf", What::Rights, true), ("app/new", What::Added, false), ("secret", What::Changed, true)]
        );

        let (before, _) = s.restore(a.id, "app/a.conf").unwrap();
        assert_eq!(std::fs::read_to_string(s.etc.join("app/a.conf")).unwrap(), "one\n");
        assert_eq!(std::fs::metadata(s.etc.join("app/a.conf")).unwrap().mode() & 0o7777, 0o644);
        s.restore(before.id, "app/a.conf").unwrap();
        assert_eq!(std::fs::read_to_string(s.etc.join("app/a.conf")).unwrap(), "two\n");
        s.restore(a.id, "app/new").unwrap();
        assert!(!s.etc.join("app/new").exists());
        std::fs::remove_dir_all(s.etc.join("app")).unwrap();
        s.restore(a.id, "app/a.conf").unwrap();
        assert_eq!(std::fs::read_to_string(s.etc.join("app/a.conf")).unwrap(), "one\n");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn secrets_stay_secret() {
        let (d, s) = pc("secret");
        put(&s, "key", "public once\n", 0o644);
        let a = s.save(Reason::ByHand, "").unwrap();
        let of = |t: &str| {
            let h = sha(t.as_bytes());
            s.state.join("objects").join(&h[..2]).join(&h[2..])
        };
        assert_eq!(std::fs::metadata(of("hush\n")).unwrap().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(of("public once\n")).unwrap().mode() & 0o777, 0o644);
        assert_eq!(std::fs::metadata(s.state.join("private")).unwrap().mode() & 0o777, 0o700);
        let open = std::fs::read_to_string(s.state.join("public").join(format!("{}.json", a.state))).unwrap();
        assert!(!open.contains(&sha(b"hush\n")), "a checksum can be guessed back into a short secret");
        put(&s, "key", "public once\n", 0o600);
        s.save(Reason::ByHand, "").unwrap();
        assert_eq!(std::fs::metadata(of("public once\n")).unwrap().mode() & 0o777, 0o600);
        // Files in a closed folder aren't even named.
        std::fs::create_dir(s.etc.join("closed")).unwrap();
        std::fs::set_permissions(s.etc.join("closed"), Permissions::from_mode(0o700)).unwrap();
        put(&s, "closed/client-x", "y", 0o644);
        let b = s.save(Reason::ByHand, "").unwrap();
        assert!(!s.read(&b, false).unwrap().contains_key("closed/client-x"));
        assert!(s.read(&b, true).unwrap().contains_key("closed/client-x"));
        assert!(!s.live().unwrap().contains_key("closed/client-x"));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn refuses_what_it_should() {
        let (d, s) = pc("refuse");
        put(&s, "shadow", "root:x", 0o600);
        let a = s.save(Reason::ByHand, "").unwrap();
        for p in ["shadow", "../x", "/etc/fstab", "app", "", "app//a.conf", "./secret", "nothing"] {
            assert!(s.restore(a.id, p).is_err(), "{p}");
        }
        // A folder that became a link somewhere else isn't followed.
        std::fs::rename(s.etc.join("app"), d.join("elsewhere")).unwrap();
        std::os::unix::fs::symlink(d.join("elsewhere"), s.etc.join("app")).unwrap();
        std::fs::write(d.join("elsewhere/a.conf"), "mine").unwrap();
        assert!(s.restore(a.id, "app/a.conf").is_err());
        assert_eq!(std::fs::read_to_string(d.join("elsewhere/a.conf")).unwrap(), "mine");
        // Damaged contents are never used.
        let h = sha(b"hush\n");
        std::fs::write(s.state.join("objects").join(&h[..2]).join(&h[2..]), "evil\n").unwrap();
        put(&s, "secret", "new", 0o600);
        assert!(s.restore(a.id, "secret").unwrap_err().contains("damaged"));
        assert_eq!(std::fs::read_to_string(s.etc.join("secret")).unwrap(), "new");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn old_points_go_and_shared_contents_stay() {
        let (d, s) = pc("prune");
        for i in 0..KEEP_AUTO + 5 {
            put(&s, "app/a.conf", &format!("{i}\n"), 0o644);
            s.save(Reason::BeforeUpdate, "").unwrap();
        }
        let all = s.points();
        assert_eq!(all.len(), KEEP_AUTO);
        assert_eq!(all[0].id, 6);
        assert!(s.contents(&sha(b"0\n")).is_err());
        assert!(s.contents(&sha(b"5\n")).is_ok());
        assert!(s.contents(&sha(b"hush\n")).is_ok());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn finds_the_points_of_an_update() {
        let p = |id, time, reason| Point { id, time, reason, note: String::new(), state: String::new(), files: 0 };
        let all = [p(1, 50, Reason::ByHand), p(2, 101, Reason::BeforeUpdate), p(3, 120, Reason::AfterUpdate), p(4, 205, Reason::AfterUpdate)];
        let ids = |x: (Option<&Point>, Option<&Point>)| (x.0.map(|p| p.id), x.1.map(|p| p.id));
        assert_eq!(ids(around(&all, 100, 121)), (Some(2), Some(3)));
        assert_eq!(ids(around(&all, 200, 206)), (Some(3), Some(4)));
        assert_eq!(ids(around(&all, 900, 901)), (None, None));
        // Two updates right after each other keep their own points.
        let close =
            [p(1, 100, Reason::BeforeUpdate), p(2, 101, Reason::AfterUpdate), p(3, 102, Reason::BeforeUpdate), p(4, 103, Reason::AfterUpdate)];
        assert_eq!(ids(around(&close, 99, 101)), (Some(1), Some(2)));
        assert_eq!(ids(around(&close, 102, 104)), (Some(3), Some(4)));
    }
}
