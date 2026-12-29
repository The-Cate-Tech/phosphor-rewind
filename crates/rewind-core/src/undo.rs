// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! What undoing an update would do, worked out before anything is asked or changed.
//! The plan is written in the form `dnf history replay` reads. dnf then refuses by
//! itself if the real change would be larger than the plan (D17).

use crate::history::{Change, Kind, Update};
use crate::run::run;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// Taking one of these away would leave a PC that can't repair itself.
const KEEP: [&str; 14] = [
    "dnf",
    "rpm",
    "systemd",
    "glibc",
    "sudo",
    "polkit",
    "bash",
    "coreutils",
    "rocky-release",
    "redhat-release",
    "selinux-policy-targeted",
    "NetworkManager",
    "python3",
    "phosphor-rewind",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Do {
    /// Put the version from before back.
    Back,
    /// Take away what the update brought.
    Remove,
    /// Install what the update took away.
    Install,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Step {
    pub act: Do,
    pub name: String,
    pub arch: String,
    pub now: Option<String>,
    pub then: Option<String>,
    pub reason: String,
}

impl Step {
    /// As dnf writes it: an epoch of 0 is left out, and `replay` compares letter by letter.
    fn nevra(&self, evr: &str) -> String {
        format!("{}-{}.{}", self.name, crate::history::plain(evr), self.arch)
    }
    /// The package this step needs from a software source.
    pub fn wants(&self) -> Option<String> {
        self.then.as_ref().map(|v| format!("{}-{v}.{}", self.name, self.arch))
    }
    pub fn words(&self) -> String {
        use crate::history::{plain, short};
        match (&self.now, &self.then) {
            (Some(a), Some(b)) if short(a) != short(b) => format!("{} back to {}", short(a), short(b)),
            (Some(a), Some(b)) => format!("{} back to {}", plain(a), plain(b)),
            (Some(a), None) if self.name.starts_with("kernel") => format!("remove {}", plain(a)),
            (Some(a), None) => format!("remove {}", short(a)),
            (None, Some(b)) if self.name.starts_with("kernel") => format!("install {} again", plain(b)),
            (None, Some(b)) => format!("install {} again", short(b)),
            _ => String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Plan {
    pub update: i64,
    pub steps: Vec<Step>,
    /// Why it can't be done. Empty: it can.
    pub blocked: Vec<String>,
    /// What to know before saying yes.
    pub warnings: Vec<String>,
}

/// What's installed now: `(name, arch)` and its versions.
pub type Installed = HashMap<(String, String), HashSet<String>>;

pub fn installed() -> Result<Installed, String> {
    let o = run(&["rpm", "-qa", "--qf", "%{NAME}\\t%{ARCH}\\t%{EPOCHNUM}:%{VERSION}-%{RELEASE}\\n"], Duration::from_secs(60))?;
    if !o.ok() || o.out.is_empty() {
        return Err(format!("the list of installed packages can't be read: {}", o.reason()));
    }
    let mut m = Installed::new();
    for l in o.out.lines() {
        if let [n, a, v] = l.split('\t').collect::<Vec<_>>()[..] {
            m.entry((n.into(), a.into())).or_default().insert(v.into());
        }
    }
    Ok(m)
}

pub fn running_kernel() -> String {
    std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default().trim().to_string()
}

pub fn plan(all: &[Update], id: i64, have: &Installed, kernel: &str) -> Result<Plan, String> {
    let u = all.iter().find(|u| u.id == id).ok_or(format!("there is no update {id} in the history"))?;
    let mut p = Plan { update: id, ..Plan::default() };
    let mut later: Vec<i64> = vec![];
    let mut lost = vec![];
    for c in &u.changes {
        let now = have.get(&(c.name.clone(), c.arch.clone()));
        let has = |v: &Option<String>| v.as_ref().is_some_and(|v| now.is_some_and(|n| n.contains(v)));
        let step = |act, now: &Option<String>, then: &Option<String>| Step {
            act,
            name: c.name.clone(),
            arch: c.arch.clone(),
            now: now.clone(),
            then: then.clone(),
            reason: c.reason.clone(),
        };
        let mut moved = |c: &Change| {
            let by = all
                .iter()
                .filter(|x| x.id > id)
                .find(|x| x.changes.iter().any(|y| y.name == c.name && y.arch == c.arch && y.kind != Kind::Reinstalled));
            match by {
                Some(x) if !later.contains(&x.id) => later.push(x.id),
                Some(_) => {}
                None => lost.push(c.name.clone()),
            }
        };
        // Several versions of these live side by side, so another one says nothing about this one.
        let many = c.name.starts_with("kernel");
        match c.kind {
            Kind::Reinstalled => {}
            Kind::Updated | Kind::Downgraded if has(&c.new) => p.steps.push(step(Do::Back, &c.new, &c.old)),
            Kind::Updated | Kind::Downgraded if has(&c.old) => {} // already back
            Kind::Updated | Kind::Downgraded => moved(c),
            Kind::Installed if has(&c.new) => {
                let v = c.new.as_deref().map_or("", |v| v.split_once(':').map_or(v, |x| x.1));
                if c.name.starts_with("kernel") && !kernel.is_empty() && kernel == format!("{v}.{}", c.arch) {
                    let t = "This PC is running the kernel that this update brought. Restart, choose the older kernel in the start menu, and undo it then.";
                    if !p.blocked.iter().any(|b| b == t) {
                        p.blocked.push(t.into());
                    }
                }
                if KEEP.contains(&c.name.as_str()) {
                    p.blocked.push(format!("This would remove {}, which Rewind or the system itself needs.", c.name));
                }
                p.steps.push(step(Do::Remove, &c.new, &None));
            }
            Kind::Installed if now.is_none() || many => {} // already gone
            Kind::Installed => moved(c),
            Kind::Removed if if many { has(&c.old) } else { now.is_some_and(|n| !n.is_empty()) } => {} // already there again
            Kind::Removed => p.steps.push(step(Do::Install, &None, &c.old)),
        }
    }
    if !later.is_empty() {
        later.sort_by(|a, b| b.cmp(a));
        let l: Vec<String> = later.iter().map(|i| format!("#{i}")).collect();
        p.blocked.push(format!("Some of these packages were changed again later, by {}. Undo from the newest to the oldest.", l.join(", ")));
    }
    if !lost.is_empty() {
        lost.truncate(6);
        p.blocked.push(format!("Some packages were changed since then in a way the history doesn't show: {}.", lost.join(", ")));
    }
    if p.steps.is_empty() && p.blocked.is_empty() {
        p.blocked.push("There's nothing left to undo: the PC is already as it was before this update.".into());
    }
    if u.changes.iter().any(|c| c.name == "glibc" && c.kind == Kind::Updated)
        || u.changes.iter().any(|c| c.name.ends_with("-release") && c.kind == Kind::Updated)
    {
        p.warnings.push("This update changed the core of the system. Undoing it is a big step: have a backup of your files first.".into());
    }
    if p.steps.iter().any(|s| s.act == Do::Back) {
        p.warnings.push("The older versions may have security holes that the update closed. Update again once the problem is solved.".into());
    }
    if p.steps.iter().any(|s| s.act == Do::Back && ["mariadb-server", "postgresql-server", "mysql-server"].contains(&s.name.as_str())) {
        p.warnings.push("A database may not read files that its newer version has already converted.".into());
    }
    p.steps.sort_by(|a, b| (a.act as u8, &a.name).cmp(&(b.act as u8, &b.name)));
    Ok(p)
}

impl Plan {
    /// The file for `dnf history replay`.
    pub fn replay(&self) -> String {
        let mut rpms = vec![];
        let mut add = |action: &str, s: &Step, evr: &str, repo: &str| {
            rpms.push(serde_json::json!({ "action": action, "nevra": s.nevra(evr), "reason": s.reason, "repo_id": repo }))
        };
        for s in &self.steps {
            match (s.act, &s.now, &s.then) {
                (Do::Back, Some(now), Some(then)) => {
                    // An update that was itself a step back is undone with a step forward.
                    let (to, from) = if newer(then, now) { ("Upgrade", "Upgraded") } else { ("Downgrade", "Downgraded") };
                    add(to, s, then, "");
                    add(from, s, now, "@System");
                }
                (Do::Remove, Some(now), _) => add("Removed", s, now, "@System"),
                (Do::Install, _, Some(then)) => add("Install", s, then, ""),
                _ => {}
            }
        }
        serde_json::json!({ "rpms": rpms, "version": "0.0" }).to_string()
    }
    /// The helper only goes on if it works out the very same plan.
    pub fn digest(&self) -> String {
        crate::sha(self.replay().as_bytes())
    }
}

/// Which wanted packages no software source offers any more. Asks as an ordinary account.
pub fn unavailable(p: &Plan) -> Result<Vec<String>, String> {
    let want: Vec<String> = p.steps.iter().filter_map(Step::wants).collect();
    if want.is_empty() {
        return Ok(vec![]);
    }
    let mut argv = vec!["dnf", "-q", "repoquery", "--available", "--showduplicates", "--qf", "%{name}-%{epoch}:%{version}-%{release}.%{arch}\n"];
    argv.extend(want.iter().map(String::as_str));
    let o = run(&argv, Duration::from_secs(240))?;
    if !o.ok() {
        return Err(format!("dnf couldn't look in the software sources: {}", o.reason()));
    }
    let have: HashSet<&str> = o.out.lines().map(str::trim).collect();
    Ok(want.into_iter().filter(|w| !have.contains(w.as_str())).collect())
}

/// rpm's own way of comparing versions.
pub fn newer(a: &str, b: &str) -> bool {
    fn split(v: &str) -> (u64, &str, &str) {
        let (e, r) = v.split_once(':').unwrap_or(("0", v));
        let (ver, rel) = r.split_once('-').unwrap_or((r, ""));
        (e.parse().unwrap_or(0), ver, rel)
    }
    fn part(mut a: &str, mut b: &str) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        loop {
            let skip = |s: &str| s.trim_start_matches(|c: char| !c.is_ascii_alphanumeric() && c != '~' && c != '^').len();
            a = &a[a.len() - skip(a)..];
            b = &b[b.len() - skip(b)..];
            match (a.starts_with('~'), b.starts_with('~')) {
                (true, true) => {
                    (a, b) = (&a[1..], &b[1..]);
                    continue;
                }
                (true, _) => return Less,
                (_, true) => return Greater,
                _ => {}
            }
            match (a.starts_with('^'), b.starts_with('^')) {
                (true, true) => {
                    (a, b) = (&a[1..], &b[1..]);
                    continue;
                }
                (true, _) => return if b.is_empty() { Greater } else { Less },
                (_, true) => return if a.is_empty() { Less } else { Greater },
                _ => {}
            }
            if a.is_empty() || b.is_empty() {
                return a.len().cmp(&b.len());
            }
            let num = a.as_bytes()[0].is_ascii_digit();
            let cut = |s: &str| s.find(|c: char| if num { !c.is_ascii_digit() } else { !c.is_ascii_alphabetic() }).unwrap_or(s.len());
            let (x, y) = (&a[..cut(a)], &b[..cut(b)]);
            if y.is_empty() {
                return if num { Greater } else { Less };
            }
            let o = if num {
                let (x, y) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
                x.len().cmp(&y.len()).then(x.cmp(y))
            } else {
                x.cmp(y)
            };
            if o != Equal {
                return o;
            }
            (a, b) = (&a[x.len()..], &b[y.len()..]);
        }
    }
    let (a, b) = (split(a), split(b));
    a.0.cmp(&b.0).then_with(|| part(a.1, b.1)).then_with(|| part(a.2, b.2)).is_gt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::tests::{change, update};

    fn have(l: &[(&str, &str)]) -> Installed {
        let mut m = Installed::new();
        l.iter().for_each(|(n, v)| {
            m.entry((n.to_string(), "x86_64".into())).or_default().insert(v.to_string());
        });
        m
    }

    #[test]
    fn versions() {
        for (a, b) in [
            ("0:1.10-1", "0:1.9-1"),
            ("1:1-1", "0:9-9"),
            ("0:1-10.el10", "0:1-9.el10"),
            ("0:1-1", "0:1~rc1-1"),
            ("0:1^git1-1", "0:1-1"),
            ("0:1.0a-1", "0:1.0-1"),
            ("0:1.0.1-1", "0:1.0a-1"),
        ] {
            assert!(newer(a, b), "{a} {b}");
            assert!(!newer(b, a), "{b} {a}");
        }
        assert!(!newer("0:1-1", "0:1-1"));
        assert!(!newer("0:1.01-1", "0:1.1-1"));
    }

    #[test]
    fn undoes_all_three_kinds() {
        let u = update(
            5,
            vec![change(Kind::Updated, "a", "0:1-1", "0:2-1"), change(Kind::Installed, "b", "", "0:1-1"), change(Kind::Removed, "c", "1:3-1", "")],
        );
        let p = plan(&[u], 5, &have(&[("a", "0:2-1"), ("b", "0:1-1")]), "").unwrap();
        assert!(p.blocked.is_empty(), "{:?}", p.blocked);
        assert_eq!(p.steps.iter().map(|s| (s.act, s.name.as_str())).collect::<Vec<_>>(), [(Do::Back, "a"), (Do::Remove, "b"), (Do::Install, "c")]);
        let r = p.replay();
        for x in [
            r#""action":"Downgrade","nevra":"a-1-1.x86_64""#,
            r#""action":"Downgraded","nevra":"a-2-1.x86_64""#,
            r#""action":"Removed","nevra":"b-1-1.x86_64""#,
            r#""action":"Install","nevra":"c-1:3-1.x86_64""#,
        ] {
            assert!(r.contains(x), "{x} in {r}");
        }
        assert_eq!(p.steps.iter().filter_map(Step::wants).count(), 2);
    }

    #[test]
    fn a_step_back_is_undone_with_a_step_forward() {
        let u = update(5, vec![change(Kind::Downgraded, "a", "0:2-1", "0:1-1")]);
        let p = plan(&[u], 5, &have(&[("a", "0:1-1")]), "").unwrap();
        assert!(p.replay().contains(r#""action":"Upgrade","nevra":"a-2-1.x86_64""#));
    }

    #[test]
    fn newest_first() {
        let all = [update(6, vec![change(Kind::Updated, "a", "0:2-1", "0:3-1")]), update(5, vec![change(Kind::Updated, "a", "0:1-1", "0:2-1")])];
        let p = plan(&all, 5, &have(&[("a", "0:3-1")]), "").unwrap();
        assert!(p.blocked[0].contains("#6"), "{:?}", p.blocked);
        assert!(plan(&all, 6, &have(&[("a", "0:3-1")]), "").unwrap().blocked.is_empty());
        // Already back by hand: nothing to do, and it says so.
        assert!(plan(&all, 6, &have(&[("a", "0:2-1")]), "").unwrap().blocked[0].contains("nothing left"));
    }

    #[test]
    fn kernels_side_by_side() {
        let u = update(5, vec![change(Kind::Installed, "kernel-core", "", "0:6-4"), change(Kind::Removed, "kernel-core", "0:6-1", "")]);
        let p = plan(std::slice::from_ref(&u), 5, &have(&[("kernel-core", "0:6-3"), ("kernel-core", "0:6-4")]), "").unwrap();
        assert_eq!(
            p.steps.iter().map(|s| (s.act, s.words())).collect::<Vec<_>>(),
            [(Do::Remove, "remove 6-4".into()), (Do::Install, "install 6-1 again".into())]
        );
        assert!(plan(&[u], 5, &have(&[("kernel-core", "0:6-3"), ("kernel-core", "0:6-1")]), "").unwrap().blocked[0].contains("nothing left"));
    }

    #[test]
    fn never_the_running_kernel_or_the_way_back() {
        let u = update(5, vec![change(Kind::Installed, "kernel-core", "", "0:6.12.0-9.el10")]);
        let h = have(&[("kernel-core", "0:6.12.0-9.el10")]);
        assert!(plan(std::slice::from_ref(&u), 5, &h, "6.12.0-9.el10.x86_64").unwrap().blocked[0].contains("older kernel"));
        assert!(plan(&[u], 5, &h, "6.12.0-8.el10.x86_64").unwrap().blocked.is_empty());
        let u = update(5, vec![change(Kind::Installed, "phosphor-rewind", "", "0:1-1")]);
        assert!(!plan(&[u], 5, &have(&[("phosphor-rewind", "0:1-1")]), "").unwrap().blocked.is_empty());
    }
}
