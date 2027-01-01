// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! The update history, read from the database that dnf and GNOME Software both write.

use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const DATABASE: &str = "/var/lib/dnf/history.sqlite";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Updated,
    Installed,
    Removed,
    Downgraded,
    Reinstalled,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub kind: Kind,
    pub name: String,
    pub arch: String,
    /// `epoch:version-release`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new: Option<String>,
    /// Why it was on the PC: chosen by someone, or needed by something else.
    #[serde(default)]
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Update {
    pub id: i64,
    pub begin: u64,
    pub end: u64,
    /// What was typed. Empty for GNOME Software.
    pub command: String,
    pub worked: bool,
    pub changes: Vec<Change>,
}

/// `2:1.4-3.el10` reads as `1.4`; the whole thing when two of them look the same.
pub fn short(evr: &str) -> &str {
    let v = evr.split_once(':').map_or(evr, |x| x.1);
    v.split_once('-').map_or(v, |x| x.0)
}
pub fn plain(evr: &str) -> &str {
    evr.strip_prefix("0:").unwrap_or(evr)
}

impl Change {
    /// What a person sees: `6.12.0 to 6.12.1`.
    pub fn versions(&self) -> String {
        match (&self.old, &self.new) {
            (Some(o), Some(n)) if short(o) != short(n) => format!("{} to {}", short(o), short(n)),
            (Some(o), Some(n)) => format!("{} to {}", plain(o), plain(n)),
            // Every kernel here is "6.12.0"; the rest of the name tells them apart.
            (Some(v), None) | (None, Some(v)) if self.name.starts_with("kernel") => plain(v).to_string(),
            (Some(v), None) | (None, Some(v)) => short(v).to_string(),
            _ => String::new(),
        }
    }
}

const KERNELS: [&str; 4] = ["kernel-core", "kernel", "kernel-rt-core", "kernel-64k-core"];

impl Update {
    pub fn of(&self, k: Kind) -> usize {
        self.changes.iter().filter(|c| c.kind == k).count()
    }
    /// `14 packages updated, 1 installed`
    pub fn title(&self) -> String {
        let mut parts = vec![];
        for (k, w) in [
            (Kind::Updated, "updated"),
            (Kind::Installed, "installed"),
            (Kind::Removed, "removed"),
            (Kind::Downgraded, "went back a version"),
            (Kind::Reinstalled, "reinstalled"),
        ] {
            let n = self.of(k);
            if n == 0 {
                continue;
            }
            // One package is better named than counted.
            if self.changes.len() == 1 {
                return format!("{} {w}", self.changes[0].name);
            }
            parts.push(if parts.is_empty() { format!("{} {w}", crate::text::count(n, "package")) } else { format!("{n} {w}") });
        }
        if parts.is_empty() {
            "Nothing changed".into()
        } else {
            parts.join(", ")
        }
    }
    /// The parts of it people notice: the kernel, the graphics driver, the desktop.
    pub fn notable(&self) -> Vec<String> {
        let find = |names: &[&str]| names.iter().find_map(|n| self.changes.iter().find(|c| c.name == *n && c.kind != Kind::Removed));
        let mut out = vec![];
        for (word, names) in [
            ("Linux kernel", &KERNELS[..]),
            (
                "NVIDIA driver",
                &["nvidia-driver", "akmod-nvidia", "xorg-x11-drv-nvidia", "nvidia-open", "kmod-nvidia-open-dkms", "nvidia-driver-libs"][..],
            ),
            ("graphics (Mesa)", &["mesa-dri-drivers"][..]),
            ("GNOME", &["gnome-shell"][..]),
            ("KDE Plasma", &["plasma-workspace"][..]),
            ("sound (PipeWire)", &["pipewire"][..]),
            ("systemd", &["systemd"][..]),
            ("firmware", &["linux-firmware"][..]),
            ("Rocky Linux", &["rocky-release"][..]),
            ("Phosphor OS", &["phosphor-os-release"][..]),
        ] {
            if let Some(c) = find(names) {
                let v = c.new.as_deref().or(c.old.as_deref()).map(short).unwrap_or("");
                // A kernel's version alone hardly ever changes on Rocky; the release does.
                let v = if word == "Linux kernel" { c.new.as_deref().or(c.old.as_deref()).map_or(v, plain) } else { v };
                out.push(format!("{word} {v}"));
            }
        }
        out
    }
    pub fn has_kernel(&self) -> bool {
        self.changes.iter().any(|c| KERNELS.contains(&c.name.as_str()))
    }
    pub fn by(&self) -> String {
        let c = self.command.trim();
        if c.is_empty() || c.to_ascii_lowercase().contains("packagekit") {
            "GNOME Software".into()
        } else if let Some(n) = c.split("Phosphor Rewind: undo #").nth(1) {
            format!("Rewind, undoing #{}", n.split(' ').next().unwrap_or(""))
        } else {
            let mut s = format!("dnf {c}");
            if s.chars().count() > 90 {
                s = s.chars().take(88).collect::<String>() + "\u{2026}";
            }
            crate::text::tame(&s)
        }
    }
}

/// The database is in use, and an ordinary account may only read it. Its write-ahead log
/// needs a writable neighbour, so a private copy is read instead.
fn copy(db: &Path) -> Result<PathBuf, String> {
    use std::os::unix::fs::DirBuilderExt;
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(std::env::temp_dir);
    let d = base.join(format!("phosphor-rewind-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::DirBuilder::new().mode(0o700).create(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    for end in ["", "-wal"] {
        let mut from = db.as_os_str().to_owned();
        from.push(end);
        let r = std::fs::copy(&from, d.join(format!("h{end}")));
        if let (Err(e), "") = (r, end) {
            let _ = std::fs::remove_dir_all(&d);
            return Err(format!("the update history can't be read: {e}"));
        }
    }
    Ok(d)
}

pub fn read(db: &Path) -> Result<Vec<Update>, String> {
    let d = copy(db)?;
    let r = read_copy(&d.join("h")).map_err(|e| format!("the update history can't be read: {e}"));
    let _ = std::fs::remove_dir_all(&d);
    r
}

fn read_copy(db: &Path) -> rusqlite::Result<Vec<Update>> {
    let c = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    let mut all: Vec<Update> = vec![];
    let mut at: HashMap<i64, usize> = HashMap::new();
    let mut q = c.prepare("SELECT id, dt_begin, coalesce(dt_end, dt_begin), coalesce(cmdline, ''), state FROM trans ORDER BY id DESC")?;
    let rows = q.query_map([], |r| {
        Ok(Update {
            id: r.get(0)?,
            begin: r.get::<_, i64>(1)? as u64,
            end: r.get::<_, i64>(2)? as u64,
            command: r.get(3)?,
            worked: r.get::<_, i64>(4)? == 1,
            changes: vec![],
        })
    })?;
    for u in rows {
        let u = u?;
        at.insert(u.id, all.len());
        all.push(u);
    }
    // One package can have several rows: the new version, and the old one it replaced.
    #[derive(Default)]
    struct Seen {
        new: Vec<(i64, String, i64)>,
        old: Vec<(i64, String, i64)>,
    }
    let mut items: HashMap<(i64, String, String), Seen> = HashMap::new();
    let mut order = vec![];
    let mut q = c.prepare(
        "SELECT i.trans_id, r.name, r.arch, r.epoch || ':' || r.version || '-' || r.release, i.action, i.reason
         FROM trans_item i JOIN rpm r ON r.item_id = i.item_id WHERE i.state != 2 ORDER BY i.id",
    )?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let key: (i64, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
        let (evr, action, reason): (String, i64, i64) = (r.get(3)?, r.get(4)?, r.get(5)?);
        if !items.contains_key(&key) {
            order.push(key.clone());
        }
        let s = items.entry(key).or_default();
        match action {
            // install, downgrade, obsolete, upgrade, reinstall
            1 | 2 | 4 | 6 | 9 => s.new.push((action, evr, reason)),
            // downgraded, obsoleted, upgraded, remove, reinstalled
            3 | 5 | 7 | 8 | 10 => s.old.push((action, evr, reason)),
            _ => {} // only the reason was changed
        }
    }
    for key in order {
        let (Some(s), Some(&i)) = (items.remove(&key), at.get(&key.0)) else { continue };
        let (name, arch) = (key.1, key.2);
        let why = |r: i64| match r {
            1 => "dependency",
            2 => "user",
            4 => "weak-dependency",
            5 => "group",
            _ => "unknown",
        };
        let mut push = |kind, old: Option<String>, new: Option<String>, reason: i64| {
            all[i].changes.push(Change { kind, name: name.clone(), arch: arch.clone(), old, new, reason: why(reason).into() })
        };
        let mut old = s.old;
        for (a, new, r) in s.new {
            // Only an old version that this one took the place of belongs with it. Several
            // kernels live side by side: a new one comes and the oldest goes in one update.
            let partner = |x: i64| matches!((a, x), (6, 7) | (2, 3) | (9, 10)) || (matches!(a, 2 | 6) && x == 5);
            let was = old.iter().position(|o| partner(o.0)).map(|i| old.remove(i).1);
            let kind = match (a, &was) {
                (9, _) => Kind::Reinstalled,
                (_, Some(o)) if *o == new => Kind::Reinstalled,
                (2, _) => Kind::Downgraded,
                (_, None) => Kind::Installed,
                _ => Kind::Updated,
            };
            push(kind, was, Some(new), r);
        }
        old.into_iter().for_each(|(_, v, r)| push(Kind::Removed, Some(v), None, r));
    }
    for u in &mut all {
        u.changes.sort_by(|a, b| (a.kind as u8, &a.name).cmp(&(b.kind as u8, &b.name)));
    }
    // Marks and groups only: nothing on the disk changed.
    all.retain(|u| !u.changes.is_empty());
    Ok(all)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn change(kind: Kind, name: &str, old: &str, new: &str) -> Change {
        let v = |s: &str| (!s.is_empty()).then(|| s.to_string());
        Change { kind, name: name.into(), arch: "x86_64".into(), old: v(old), new: v(new), reason: "user".into() }
    }
    pub fn update(id: i64, changes: Vec<Change>) -> Update {
        Update { id, begin: 1000 * id as u64, end: 1000 * id as u64 + 9, command: "upgrade".into(), worked: true, changes }
    }

    #[test]
    fn reads_dnfs_database() {
        let d = std::env::temp_dir().join(format!("rw-hist-{}", std::process::id()));
        let _ = std::fs::remove_file(&d);
        let c = Connection::open(&d).unwrap();
        c.execute_batch(
            "CREATE TABLE trans(id INTEGER PRIMARY KEY, dt_begin INTEGER, dt_end INTEGER, cmdline TEXT, state INTEGER);
             CREATE TABLE rpm(item_id INTEGER, name TEXT, epoch INTEGER, version TEXT, release TEXT, arch TEXT);
             CREATE TABLE trans_item(id INTEGER PRIMARY KEY, trans_id INTEGER, item_id INTEGER, repo_id INTEGER, action INTEGER, reason INTEGER, state INTEGER);
             INSERT INTO trans VALUES (1, 100, 110, 'upgrade', 1), (2, 200, NULL, NULL, 2), (3, 300, 301, 'mark install a', 1);
             INSERT INTO rpm VALUES (1,'a',0,'1','1','x86_64'),(2,'a',0,'2','1','x86_64'),(3,'b',1,'5','1','noarch'),(4,'c',0,'7','1','noarch'),
                (5,'kernel-core',0,'6','1','x86_64'),(6,'kernel-core',0,'6','4','x86_64');
             INSERT INTO trans_item VALUES (1,1,2,1,6,2,1),(2,1,1,1,7,2,1),(3,1,3,1,1,1,1),(4,2,4,1,8,2,1),(5,3,2,1,11,2,1),(6,2,5,1,8,2,1),(7,2,6,1,1,2,1);",
        )
        .unwrap();
        drop(c);
        let h = read(&d).unwrap();
        let _ = std::fs::remove_file(&d);
        assert_eq!(h.len(), 2, "the one that changed only a reason is left out");
        assert_eq!((h[0].id, h[0].worked, h[0].end, h[0].by().as_str()), (2, false, 200, "GNOME Software"));
        assert_eq!(h[0].title(), "1 package installed, 2 removed");
        let k: Vec<_> = h[0].changes.iter().filter(|c| c.name == "kernel-core").map(|c| (c.kind, c.versions())).collect();
        assert_eq!(k, [(Kind::Installed, "6-4".into()), (Kind::Removed, "6-1".into())], "side by side, not one updated to the other");
        assert_eq!(h[1].title(), "1 package updated, 1 installed");
        assert_eq!(h[1].changes[0].versions(), "1 to 2");
        assert_eq!((h[1].changes[1].new.as_deref(), h[1].changes[1].reason.as_str()), (Some("1:5-1"), "dependency"));
    }

    #[test]
    fn words() {
        let u = update(1, vec![change(Kind::Installed, "kernel-core", "", "0:6.12.0-211.el10"), change(Kind::Updated, "x", "0:1-1", "0:1-2")]);
        assert_eq!(u.notable(), ["Linux kernel 6.12.0-211.el10"]);
        assert_eq!(u.changes[1].versions(), "1-1 to 1-2");
    }
}
