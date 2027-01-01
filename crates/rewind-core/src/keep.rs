// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Where the older versions come from. Three places, in this order: packages kept on this
//! PC, the software sources, and Rocky's archive of finished point releases.
//!
//! Kept are the packages that the last updates replaced, and a copy of what's installed
//! from sources that only offer the newest version (EPEL, RPM Fusion, Phosphor). Signatures
//! are checked by dnf when a package is used, exactly as if it came from its source.

use crate::history::{Kind, Update};
use crate::run::run;
use crate::text::now;
use crate::undo::{Plan, Step};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

const REPO: &str = "phosphor-rewind-kept";
/// How many updates back whole packages are kept.
const UPDATES: usize = 6;
/// A package that no source has is looked for this many times, on different days.
const TRIES: u32 = 6;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub on: bool,
    pub limit_gb: u32,
}
impl Default for Rules {
    fn default() -> Rules {
        Rules { on: true, limit_gb: 6 }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub time: u64,
    pub packages: usize,
    pub bytes: u64,
    /// What couldn't be had, and how often it was tried.
    pub missing: BTreeMap<String, u32>,
    pub note: String,
}

pub struct Shelf {
    pub state: PathBuf,
}
impl Default for Shelf {
    fn default() -> Shelf {
        Shelf { state: crate::STATE.into() }
    }
}

/// Which places dnf has to look in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    /// Everything is on this PC. No network is used.
    Kept,
    Sources,
    Archive,
}

impl Place {
    pub fn word(self) -> &'static str {
        match self {
            Place::Kept => "kept",
            Place::Sources => "sources",
            Place::Archive => "archive",
        }
    }
    pub fn from(s: &str) -> Option<Place> {
        [Place::Kept, Place::Sources, Place::Archive].into_iter().find(|p| p.word() == s)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Found {
    pub place: Place,
    /// In none of the three.
    pub gone: Vec<String>,
}

impl Found {
    pub fn words(&self) -> &'static str {
        match self.place {
            Place::Kept => "Everything that's needed is kept on this PC, so this works without the internet.",
            Place::Sources => "The older versions come from this PC and your software sources.",
            Place::Archive => "Some of the older versions come from Rocky's archive of finished point releases (dl.rockylinux.org).",
        }
    }
}

/// `10.3` on Rocky, and on a system that says it's built from Rocky's packages, such as Phosphor OS.
/// Others have no archive that Rewind knows.
pub fn rocky(os_release: &str) -> Option<(u32, u32)> {
    let get = |k: &str| os_release.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim_matches('"').to_string());
    if get("ID=")? != "rocky" && !get("ID_LIKE=").is_some_and(|l| l.split_whitespace().any(|w| w == "rocky")) {
        return None;
    }
    let v = get("VERSION_ID=")?;
    let (a, b) = v.split_once('.')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

fn archive() -> Vec<String> {
    let Some((major, minor)) = rocky(&std::fs::read_to_string("/etc/os-release").unwrap_or_default()) else { return vec![] };
    let arch = std::env::consts::ARCH;
    let mut out = vec![];
    // This one too: the sources move on to the next point release before this PC does. And two
    // back, because right after one some packages may still be older than the last.
    for m in (minor.saturating_sub(2)..=minor).rev() {
        for r in ["BaseOS", "AppStream", "extras", "CRB"] {
            // A finished release is moved to the vault; for a while it can still be in its old place.
            for (n, base) in [("vault", "vault"), ("old", "pub")] {
                let id = format!("rocky-{major}.{m}-{}-{n}", r.to_lowercase());
                out.push(format!("--repofrompath={id},https://dl.rockylinux.org/{base}/rocky/{major}.{m}/{r}/{arch}/os/"));
                for s in ["skip_if_unavailable=1", "gpgcheck=1", "cost=2000"] {
                    out.push(format!("--setopt={id}.{s}"));
                }
            }
        }
    }
    out
}

impl Shelf {
    pub fn dir(&self) -> PathBuf {
        self.state.join("packages")
    }
    fn ready(&self) -> bool {
        self.dir().join("repodata/repomd.xml").is_file()
    }
    pub fn rules(&self) -> Rules {
        std::fs::read_to_string(self.state.join("keep.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }
    pub fn status(&self) -> State {
        std::fs::read_to_string(self.state.join("kept.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }
    pub fn set_rules(&self, r: &Rules) -> Result<(), String> {
        write(&self.state.join("keep.json"), r)?;
        if !r.on {
            let _ = std::fs::remove_dir_all(self.dir());
            write(&self.state.join("kept.json"), &State::default())?;
        }
        Ok(())
    }

    /// What dnf is told, so that it looks in a place.
    pub fn options(&self, p: Place) -> Vec<String> {
        let mut out = vec![];
        if self.ready() {
            out.push(format!("--repofrompath={REPO},file://{}", self.dir().display()));
            for s in ["gpgcheck=1", "cost=1", "metadata_expire=1", "skip_if_unavailable=1"] {
                out.push(format!("--setopt={REPO}.{s}"));
            }
        }
        match p {
            Place::Kept => out.push(format!("--repo={REPO}")),
            Place::Sources => {}
            Place::Archive => out.extend(archive()),
        }
        out
    }

    fn missing(&self, want: &[String], p: Place) -> Result<Vec<String>, String> {
        let opts = self.options(p);
        let mut argv = vec!["dnf", "-q"];
        argv.extend(opts.iter().map(String::as_str));
        argv.extend(["repoquery", "--available", "--showduplicates", "--qf", "%{name}-%{epoch}:%{version}-%{release}.%{arch}\n"]);
        argv.extend(want.iter().map(String::as_str));
        let o = run(&argv, Duration::from_secs(400))?;
        if !o.ok() {
            return Err(format!("dnf couldn't look for the older versions: {}", o.reason()));
        }
        let have: HashSet<&str> = o.out.lines().map(str::trim).collect();
        Ok(want.iter().filter(|w| !have.contains(w.as_str())).cloned().collect())
    }

    /// Can everything this plan needs still be had, and where? Asks as an ordinary account.
    pub fn find(&self, plan: &Plan) -> Result<Found, String> {
        let want: Vec<String> = plan.steps.iter().filter_map(Step::wants).collect();
        if want.is_empty() || (self.ready() && self.missing(&want, Place::Kept).is_ok_and(|m| m.is_empty())) {
            return Ok(Found { place: if want.is_empty() && !self.ready() { Place::Sources } else { Place::Kept }, gone: vec![] });
        }
        let gone = self.missing(&want, Place::Sources)?;
        if gone.is_empty() || archive().is_empty() {
            return Ok(Found { place: Place::Sources, gone });
        }
        Ok(Found { place: Place::Archive, gone: self.missing(&want, Place::Archive)? })
    }

    /// Fetch what's missing, throw out what no longer counts. Root, from systemd.
    pub fn tend(&self, all: &[Update], say: &dyn Fn(&str)) -> Result<State, String> {
        let rules = self.rules();
        let mut st = self.status();
        if !rules.on {
            return Ok(st);
        }
        let dir = self.dir();
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let have = files(&dir);
        let first = only_newest()?;
        let second = replaced(all);
        let wanted = wanted(first, second);
        st.missing.retain(|k, _| wanted.iter().any(|w| &w.nevra == k));

        // Room: never more than the limit, and never the last 5 GB of the drive.
        let limit = (rules.limit_gb as u64) << 30;
        let free = room(&dir);
        let mut left = limit.saturating_sub(have.values().sum()).min(free.saturating_sub(5 << 30));
        let mut fetch = vec![];
        for w in &wanted {
            if have.contains_key(&w.file) || st.missing.get(&w.nevra).is_some_and(|n| *n >= TRIES) {
                continue;
            }
            if w.size > left {
                continue;
            }
            left -= w.size;
            fetch.push(w.clone());
        }
        st.note.clear();
        if free < 6 << 30 {
            st.note = "The drive is nearly full, so nothing more is kept.".into();
            fetch.clear();
        }
        let new = dir.join(".new");
        for place in [Place::Sources, Place::Archive] {
            if fetch.is_empty() || (place == Place::Archive && archive().is_empty()) {
                break;
            }
            say(&format!("Fetching {} packages", fetch.len()));
            let _ = std::fs::remove_dir_all(&new);
            std::fs::create_dir(&new).map_err(|e| e.to_string())?;
            for part in fetch.chunks(60) {
                let opts = if place == Place::Archive { archive() } else { vec![] };
                let to = new.to_string_lossy().into_owned();
                let mut argv = vec!["dnf", "-q", "--setopt=strict=0", "--setopt=keepcache=0"];
                argv.extend(opts.iter().map(String::as_str));
                argv.extend(["download", "--destdir", &to]);
                argv.extend(part.iter().map(|w| w.nevra.as_str()));
                match run(&argv, Duration::from_secs(3600)) {
                    Ok(o) if !o.ok() => say(&format!("dnf: {}", o.reason())),
                    Err(e) => say(&e),
                    _ => {}
                }
            }
            for name in files(&new).into_keys() {
                let _ = std::fs::rename(new.join(&name), dir.join(&name));
            }
            let _ = std::fs::remove_dir_all(&new);
            let have = files(&dir);
            fetch.retain(|w| !have.contains_key(&w.file));
        }
        for w in &wanted {
            if fetch.iter().any(|f| f.nevra == w.nevra) {
                *st.missing.entry(w.nevra.clone()).or_default() += 1;
            } else if dir.join(&w.file).exists() {
                st.missing.remove(&w.nevra);
            }
        }

        // The first in the list matter most, so the last ones go when it's too much.
        let have = files(&dir);
        let mut total = 0;
        let mut keep = HashSet::new();
        for w in &wanted {
            if let Some(s) = have.get(&w.file) {
                if total + s <= limit && keep.insert(w.file.clone()) {
                    total += s;
                }
            }
        }
        for f in have.keys().filter(|f| !keep.contains(*f)) {
            let _ = std::fs::remove_file(dir.join(f));
        }
        if have.is_empty() {
            let _ = std::fs::remove_dir_all(dir.join("repodata"));
        } else {
            let d = dir.to_string_lossy().into_owned();
            let o = run(&["createrepo_c", "-q", "--update", "--workers", "2", &d], Duration::from_secs(900))?;
            if !o.ok() {
                return Err(format!("the list of kept packages can't be made: {}", o.reason()));
            }
        }
        (st.time, st.packages, st.bytes) = (now(), keep.len(), total);
        write(&self.state.join("kept.json"), &st)?;
        Ok(st)
    }
}

fn write<T: Serialize>(p: &Path, v: &T) -> Result<(), String> {
    let t = p.with_extension("new");
    let s = serde_json::to_string(v).map_err(|e| e.to_string())?;
    std::fs::write(&t, s).and_then(|_| std::fs::rename(&t, p)).map_err(|e| format!("{}: {e}", p.display()))
}

fn files(d: &Path) -> BTreeMap<String, u64> {
    let list = std::fs::read_dir(d).into_iter().flatten().flatten();
    list.filter_map(|e| {
        let n = e.file_name().to_string_lossy().into_owned();
        let m = e.metadata().ok()?;
        (n.ends_with(".rpm") && m.is_file()).then_some((n, m.len()))
    })
    .collect()
}

fn room(p: &Path) -> u64 {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(p.as_os_str().as_bytes()) else { return 0 };
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut s) != 0 {
            return 0;
        }
        s.f_bavail * s.f_frsize
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Want {
    /// `name-epoch:version-release.arch`
    nevra: String,
    /// As dnf names the file: no epoch.
    file: String,
    size: u64,
}

fn want(name: &str, evr: &str, arch: &str, size: u64) -> Want {
    let v = evr.split_once(':').map_or(evr, |x| x.1);
    Want { nevra: format!("{name}-{evr}.{arch}"), file: format!("{name}-{v}.{arch}.rpm"), size }
}

/// Rocky keeps every version of a point release, and then moves it to the archive.
fn keeps_all(repo: &str) -> bool {
    let r = repo.to_ascii_lowercase();
    ["baseos", "appstream", "extras", "crb", "highavailability", "nfv", "rt", "sap", "saphana", "devel", "plus", "security", "anaconda"]
        .contains(&r.as_str())
        || r.starts_with("rocky-")
        || r.starts_with("rhel-")
}

/// What's installed from sources that will have dropped it by the time it's missed.
fn only_newest() -> Result<Vec<Want>, String> {
    let q = |a: &[&str]| run(a, Duration::from_secs(120));
    let on = q(&["dnf", "-q", "-C", "repolist", "--enabled"])?;
    let on: HashSet<&str> = on.out.lines().skip(1).filter_map(|l| l.split_whitespace().next()).collect();
    let o = q(&["dnf", "-q", "-C", "repoquery", "--installed", "--qf", "%{name}\t%{epoch}:%{version}-%{release}\t%{arch}\t%{from_repo}\t%{size}\n"])?;
    if !o.ok() {
        return Err(format!("the installed packages can't be listed: {}", o.reason()));
    }
    Ok(newest(&o.out, &on))
}

fn newest(list: &str, on: &HashSet<&str>) -> Vec<Want> {
    let mut out: Vec<Want> = list
        .lines()
        .filter_map(|l| match l.split('\t').collect::<Vec<_>>()[..] {
            // Packed it's about a third; that's only for planning ahead.
            [n, v, a, repo, size] if on.contains(repo) && !keeps_all(repo) => Some(want(n, v, a, size.trim().parse::<u64>().unwrap_or(0) / 3)),
            _ => None,
        })
        .collect();
    // Many small ones before one giant.
    out.sort_by_key(|w| w.size);
    out
}

fn replaced(all: &[Update]) -> Vec<Want> {
    let mut out: Vec<Want> = vec![];
    for u in all.iter().take(UPDATES) {
        for c in u.changes.iter().filter(|c| matches!(c.kind, Kind::Updated | Kind::Downgraded | Kind::Removed)) {
            if let Some(o) = &c.old {
                out.push(want(&c.name, o, &c.arch, 0));
            }
        }
    }
    out
}

fn wanted(first: Vec<Want>, second: Vec<Want>) -> Vec<Want> {
    let mut seen = HashSet::new();
    first.into_iter().chain(second).filter(|w| seen.insert(w.nevra.clone())).collect()
}

/// Is rpm in the middle of something? Then its history isn't written yet.
pub fn rpm_busy() -> bool {
    use std::os::fd::AsRawFd;
    let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).open("/usr/lib/sysimage/rpm/.rpm.lock") else { return false };
    unsafe {
        let mut l: libc::flock = std::mem::zeroed();
        l.l_type = libc::F_WRLCK as i16;
        libc::fcntl(f.as_raw_fd(), libc::F_GETLK, &mut l) == 0 && l.l_type != libc::F_UNLCK as i16
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::tests::{change, update};

    #[test]
    fn knows_rocky() {
        assert_eq!(rocky("NAME=\"Rocky Linux\"\nID=\"rocky\"\nVERSION_ID=\"10.3\"\n"), Some((10, 3)));
        assert_eq!(rocky("ID=\"almalinux\"\nVERSION_ID=\"10.3\"\n"), None);
        assert_eq!(rocky("ID=\"almalinux\"\nID_LIKE=\"rhel centos fedora\"\nVERSION_ID=\"10.3\"\n"), None);
        assert_eq!(rocky("ID=\"phosphor-os\"\nID_LIKE=\"rocky rhel centos fedora\"\nVERSION_ID=\"10.3\"\n"), Some((10, 3)));
        assert_eq!(rocky("ID=rocky\nVERSION_ID=10\n"), None);
    }

    #[test]
    fn what_to_keep_and_in_which_order() {
        let on: HashSet<&str> = ["baseos", "epel", "phosphor"].into();
        let list = "big\t0:1-1\tx86_64\tepel\t900000000\nbash\t0:5-1\tx86_64\tbaseos\t9\napp\t1:2-1\tnoarch\tphosphor\t30\nold\t0:1-1\tnoarch\tgone-repo\t3\nmine\t0:1-1\tnoarch\t@commandline\t3\n";
        let n = newest(list, &on);
        assert_eq!(n.iter().map(|w| w.nevra.as_str()).collect::<Vec<_>>(), ["app-1:2-1.noarch", "big-0:1-1.x86_64"]);
        assert_eq!(n[0].file, "app-2-1.noarch.rpm");
        let all: Vec<_> = (0..9)
            .rev()
            .map(|i| update(i, vec![change(Kind::Updated, &format!("p{i}"), "0:1-1", "0:2-1"), change(Kind::Installed, "n", "", "0:1-1")]))
            .collect();
        let r = replaced(&all);
        assert_eq!((r.len(), r[0].nevra.as_str()), (UPDATES, "p8-0:1-1.x86_64"));
        assert_eq!(wanted(n.clone(), [r, n].concat()).len(), UPDATES + 2);
    }

    #[test]
    fn places() {
        for p in [Place::Kept, Place::Sources, Place::Archive] {
            assert_eq!(Place::from(p.word()), Some(p));
        }
        assert_eq!(Place::from("--setopt=x"), None);
        let s = Shelf { state: std::env::temp_dir().join("rw-none") };
        assert!(s.options(Place::Sources).is_empty());
        assert_eq!(s.rules(), Rules::default());
    }
}
