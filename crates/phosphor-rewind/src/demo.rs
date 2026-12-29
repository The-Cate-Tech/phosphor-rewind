// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! `PHOSPHOR_REWIND_DEMO=1`: a made-up PC, for pictures and for trying the window
//! without touching anything. Nothing is run and nothing is saved.

use crate::log::Event;
use crate::restic::{Node, Snapshot};
use crate::settings::{Settings, Target};
use crate::timeline::Timeline;
use rewind_core::diff::Mark;
use rewind_core::etc::{Diff, Point, Reason, What};
use rewind_core::history::{Change, Kind, Update};
use rewind_core::text::now;

pub fn on() -> bool {
    std::env::var_os("PHOSPHOR_REWIND_DEMO").is_some()
}

fn c(kind: Kind, name: &str, old: &str, new: &str) -> Change {
    let v = |s: &str| (!s.is_empty()).then(|| format!("0:{s}"));
    Change { kind, name: name.into(), arch: "x86_64".into(), old: v(old), new: v(new), reason: "user".into() }
}

pub fn timeline() -> Timeline {
    let (h, d) = (3600, 86_400);
    let t = now();
    let up = Kind::Updated;
    let u = |id, ago: u64, command: &str, changes| Update { id, begin: t - ago, end: t - ago + 60, command: command.into(), worked: true, changes };
    let updates = vec![
        u(
            148,
            2 * h,
            "",
            vec![
                c(Kind::Installed, "kernel-core", "", "6.12.0-211.16.1.el10_3"),
                c(Kind::Installed, "kernel-modules", "", "6.12.0-211.16.1.el10_3"),
                c(up, "firefox", "140.6.0-1.el10_3", "140.7.0-1.el10_3"),
                c(up, "mesa-dri-drivers", "26.1.0-2.el10_3", "26.1.1-1.el10_3"),
                c(up, "mesa-libGL", "26.1.0-2.el10_3", "26.1.1-1.el10_3"),
                c(up, "openssh", "9.9p1-14.el10_3", "9.9p1-16.el10_3"),
                c(up, "openssh-server", "9.9p1-14.el10_3", "9.9p1-16.el10_3"),
                c(up, "pipewire", "1.4.9-1.el10", "1.4.10-1.el10_3"),
                c(up, "pipewire-pulseaudio", "1.4.9-1.el10", "1.4.10-1.el10_3"),
                c(up, "tzdata", "2026e-1.el10", "2026f-1.el10_2"),
            ],
        ),
        u(
            147,
            26 * h,
            "install gimp",
            vec![
                c(Kind::Installed, "gimp", "", "3.0.6-2.el10"),
                c(Kind::Installed, "gimp-libs", "", "3.0.6-2.el10"),
                c(Kind::Installed, "babl", "", "0.1.116-1.el10"),
            ],
        ),
        u(
            145,
            3 * d,
            "",
            vec![
                c(up, "gnome-shell", "47.8-2.el10", "47.9-1.el10_3"),
                c(up, "mutter", "47.8-1.el10", "47.9-1.el10_3"),
                c(up, "nautilus", "47.4-1.el10", "47.5-1.el10_3"),
            ],
        ),
        u(144, 5 * d, "remove cheese", vec![c(Kind::Removed, "cheese", "44.1-7.el10", "")]),
        u(
            143,
            9 * d,
            "",
            vec![
                c(up, "sudo", "1.9.17-4.el10", "1.9.17-5.el10_3"),
                c(up, "glib2", "2.80.4-10.el10", "2.80.4-12.el10_3"),
                c(up, "curl", "8.12.1-4.el10", "8.12.1-6.el10_3"),
                c(up, "python3", "3.12.12-3.el10", "3.12.12-4.el10_3"),
            ],
        ),
    ];
    let p = |id, time, reason, note: &str| Point { id, time, reason, note: note.into(), state: format!("{id:064}"), files: 1874 };
    let points = vec![
        p(31, t - 4 * d, Reason::ByHand, "Before trying the new firewall rules"),
        p(34, t - 2 * h + 1, Reason::BeforeUpdate, ""),
        p(35, t - 2 * h + 59, Reason::AfterUpdate, ""),
    ];
    Timeline { updates, points }
}

pub fn settings_of(id: i64) -> Option<(Point, Point, Vec<Diff>)> {
    let t = timeline();
    let f = |path: &str, what, hidden| Diff { path: path.into(), what, hidden, old: None, new: None };
    let d = if id == 148 {
        vec![f("ssh/sshd_config", What::Changed, false), f("pipewire/pipewire.conf.rpmnew", What::Added, false), f("gshadow", What::Changed, true)]
    } else {
        vec![]
    };
    Some((t.points[1].clone(), t.points[2].clone(), d))
}

pub fn diff() -> Vec<(Mark, String)> {
    [
        (Mark::Gap, ""),
        (Mark::Same, "# Authentication:"),
        (Mark::Same, ""),
        (Mark::Old, "PermitRootLogin no"),
        (Mark::New, "PermitRootLogin prohibit-password"),
        (Mark::Same, "MaxAuthTries 4"),
        (Mark::Same, "PubkeyAuthentication yes"),
        (Mark::New, "PubkeyAcceptedAlgorithms +ssh-ed25519"),
        (Mark::Same, ""),
        (Mark::Gap, ""),
    ]
    .map(|(m, t)| (m, t.to_string()))
    .to_vec()
}

pub fn settings() -> Settings {
    Settings {
        target: Some(Target::Nas { user: "sam".into(), host: "vault".into(), port: 22, folder: "/srv/backup/sam".into() }),
        folders: vec!["/home/sam".into()],
        ..Settings::default()
    }
}

pub fn events() -> Vec<Event> {
    let t = now();
    let e = |kind: &str, ago, text: &str| Event {
        time: t - ago,
        kind: kind.into(),
        worked: true,
        text: text.into(),
        files: 48_211,
        added: 212_000_000,
        bytes: 183_000_000_000,
        ..Event::default()
    };
    vec![
        e("backup", 3 * 86_400, "48,006 files looked at, 1.4 GB added"),
        e("proof", 2 * 86_400, "30 files brought back, 29 identical to the ones on this PC, 1 changed or gone here since the backup"),
        e("backup", 2 * 86_400, "48,120 files looked at, 96.0 MB added"),
        e("backup", 86_400, "48,195 files looked at, 340 MB added"),
        e("backup", 4000, "48,211 files looked at, 212 MB added"),
    ]
}

pub fn snapshots() -> Vec<Snapshot> {
    ["2026-12-28T21:04", "2026-12-27T21:02", "2026-12-26T21:06", "2026-12-20T21:01"]
        .iter()
        .enumerate()
        .map(|(i, t)| Snapshot { id: format!("{i}a4f9c21"), time: format!("{t}:00-05:00"), host: "bluebird".into(), paths: vec!["/home/sam".into()] })
        .collect()
}

pub fn nodes() -> Vec<Node> {
    let n = |name: &str, dir, size| Node {
        path: format!("/home/sam/{name}"),
        name: name.into(),
        dir,
        file: !dir,
        size,
        mtime: "2026-12-21T10:00:00-05:00".into(),
    };
    vec![
        n("Documents", true, 0),
        n("Music", true, 0),
        n("Pictures", true, 0),
        n("Projects", true, 0),
        n("Budget 2026.ods", false, 48_300),
        n("Lease signed.pdf", false, 1_240_000),
    ]
}
