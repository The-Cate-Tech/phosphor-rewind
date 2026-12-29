// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! What Phosphor Local AI, or any program that runs local models, may ask. The contract is
//! docs/CONNECTOR.md in phosphor-doctor: `phosphor-rewind call TOOL JSON`, one line of
//! JSON back. The model may run on another PC, so answers leave out names, addresses,
//! folders, notes and what was typed.

use crate::bus::{err, ok};
use crate::settings::Settings;
use crate::timeline::Timeline;
use crate::{backup, log};
use rewind_core::etc::Store;
use rewind_core::history::Update;
use rewind_core::text::now;
use rewind_core::undo;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};

fn who(u: &Update) -> &'static str {
    match u.by() {
        b if b.starts_with("dnf") => "dnf",
        b if b.starts_with("Rewind") => "Phosphor Rewind",
        _ => "GNOME Software",
    }
}

/// Every tool that only reads. `None`: it's another one.
pub fn read(tool: &str, args: &Value) -> Option<Value> {
    let time = || Timeline::read(&Store::default());
    let no_update = || err("No update has that number. Use timeline first");
    Some(match tool {
        "timeline" => {
            let n = args["limit"].as_u64().unwrap_or(20).clamp(1, 100) as usize;
            match time() {
                Err(e) => err(e),
                Ok(t) => ok(json!({
                    "updates": t.updates.iter().take(n).map(|u| json!({ "update": u.id, "time": u.begin, "what": u.title(), "notable": u.notable(), "by": who(u), "worked": u.worked })).collect::<Vec<_>>(),
                    "settings_saved": t.points.iter().rev().take(n).map(|p| json!({ "point": p.id, "time": p.time, "why": p.reason })).collect::<Vec<_>>(),
                })),
            }
        }
        "update_details" => match time() {
            Err(e) => err(e),
            Ok(t) => match args["update"].as_i64().and_then(|id| t.update(id)) {
                None => no_update(),
                Some(u) => {
                    let plan = undo::installed().and_then(|i| undo::plan(&t.updates, u.id, &i, &undo::running_kernel()));
                    let (can, why) = plan.map_or_else(|e| (false, vec![e]), |p| (p.blocked.is_empty(), p.blocked));
                    ok(json!({
                        "update": u.id, "time": u.begin, "by": who(u), "worked": u.worked, "packages": u.changes,
                        "settings_changed": t.settings_of(u, &Store::default()).map(|x| x.2),
                        "can_be_undone": can, "why_not": why,
                    }))
                }
            },
        },
        "backup_status" => match Settings::read() {
            Err(e) => err(e),
            Ok(s) => {
                let st = backup::status(&s, &log::read(), now());
                ok(
                    json!({ "mood": st.mood, "title": st.title, "how_often": s.every, "last_backup": st.last_backup, "last_restore_test": st.last_proof }),
                )
            }
        },
        _ => return None,
    })
}

/// `phosphor-rewind call`.
pub fn call(tool: &str, args: &str) -> Value {
    match Settings::read() {
        Err(e) => return err(e),
        Ok(s) if !s.bus => return err("Phosphor Link is off. The user can allow it: phosphor-rewind link on"),
        Ok(_) => {}
    }
    let args: Value = match serde_json::from_str(if args.trim().is_empty() { "{}" } else { args }) {
        Ok(v @ Value::Object(_)) => v,
        _ => return err("The arguments have to be one JSON object"),
    };
    match read(tool, &args) {
        Some(v) => v,
        None if tool == "propose_undo" => propose(&args),
        None => err(format!("no such tool: {tool}")),
    }
}

/// Put an update on the user's screen: in the window that's open, or in a new one.
fn propose(args: &Value) -> Value {
    let id = args["update"].as_i64().unwrap_or(-1);
    match Timeline::read(&Store::default()) {
        Err(e) => return err(e),
        Ok(t) if t.update(id).is_none() => return err("No update has that number. Use timeline first"),
        Ok(_) => {}
    }
    if let Some(mut s) = crate::bus::path().and_then(|p| UnixStream::connect(p).ok()) {
        let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(10)));
        let q = json!({ "id": 1, "tool": "propose_undo", "args": { "update": id } });
        let mut l = String::new();
        if s.write_all(format!("{q}\n").as_bytes()).is_ok() && BufReader::new(s).read_line(&mut l).is_ok() {
            if let Ok(mut v) = serde_json::from_str::<Value>(&l) {
                if let Some(o) = v.as_object_mut() {
                    o.remove("id");
                }
                return v;
            }
        }
    }
    let screen = ["WAYLAND_DISPLAY", "DISPLAY"].iter().any(|v| std::env::var_os(v).is_some_and(|v| !v.is_empty()));
    let opened = screen
        && Command::new("/usr/libexec/phosphor-rewind-window")
            .arg(format!("--suggest={id}"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok_and(|mut c| {
                // A window that can't open is gone at once.
                std::thread::sleep(std::time::Duration::from_millis(1200));
                matches!(c.try_wait(), Ok(None)) || matches!(c.try_wait(), Ok(Some(s)) if s.success())
            });
    if opened {
        ok(json!({ "shown": true, "undone": false }))
    } else {
        err(format!("There's no desktop to show it on. The user can type: phosphor-rewind undo {id}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_and_the_tools_agree() {
        let v: Value = serde_json::from_str(include_str!("../../../data/phosphor-rewind.tools.json")).unwrap();
        assert_eq!((v["format"].as_i64(), v["id"].as_str()), (Some(1), Some(crate::APP_ID)));
        assert_eq!(v["asks_user"], json!([]));
        for t in crate::bus::tool_schema().as_array().unwrap() {
            let n = t["function"]["name"].as_str().unwrap();
            assert!(n == "propose_undo" || ["timeline", "update_details", "backup_status"].contains(&n), "{n}");
        }
        assert!(read("undo", &json!({})).is_none());
    }
}
