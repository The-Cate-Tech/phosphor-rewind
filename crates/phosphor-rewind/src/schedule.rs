// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! The timer, in your own part of systemd. It wakes up every hour and only works when
//! something is due, so a drive that was away or a PC that slept is caught up soon.

use crate::settings::home;
use std::path::PathBuf;
use std::process::Command;

const NAME: &str = "phosphor-rewind-backup";

fn dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(".config")).join("systemd/user")
}

fn units() -> [(String, String); 2] {
    [
        (
            format!("{NAME}.service"),
            "# Made by Phosphor Rewind. Change it in the app.\n[Unit]\nDescription=Back up your files with Phosphor Rewind\nConditionPathExists=/usr/bin/phosphor-rewind\n\n[Service]\nType=oneshot\nExecStart=/usr/bin/phosphor-rewind backup --scheduled\nNice=15\nIOSchedulingClass=idle\n".into(),
        ),
        (
            format!("{NAME}.timer"),
            "# Made by Phosphor Rewind. Change it in the app.\n[Unit]\nDescription=Look every hour whether a backup is due\n\n[Timer]\nOnStartupSec=10min\nOnCalendar=hourly\nRandomizedDelaySec=10min\nPersistent=true\n\n[Install]\nWantedBy=timers.target\n".into(),
        ),
    ]
}

fn ctl(args: &[&str]) -> Result<(), String> {
    let o = Command::new("systemctl").arg("--user").args(args).output().map_err(|e| format!("systemctl: {e}"))?;
    if o.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
}

pub fn set(on: bool) -> Result<(), String> {
    let d = dir();
    let timer = format!("{NAME}.timer");
    if !on {
        if d.join(&timer).exists() {
            let _ = ctl(&["disable", "--now", &timer]);
            units().iter().for_each(|u| {
                let _ = std::fs::remove_file(d.join(&u.0));
            });
            let _ = ctl(&["daemon-reload"]);
        }
        return Ok(());
    }
    std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    for (n, t) in units() {
        std::fs::write(d.join(&n), t).map_err(|e| format!("{n}: {e}"))?;
    }
    ctl(&["daemon-reload"])
        .and_then(|_| ctl(&["enable", "--now", &timer]))
        .map_err(|e| format!("The backup is set up, but the timer isn't: {e}. Until that's solved, back up by hand."))
}

pub fn on() -> bool {
    ctl(&["is-active", "--quiet", &format!("{NAME}.timer")]).is_ok()
}
