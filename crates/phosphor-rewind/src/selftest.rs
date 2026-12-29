// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! `--selftest`: does this copy work here? Changes nothing on the PC, needs no network.

use crate::restic::{Fail, Restic};
use crate::settings::Target;
use crate::{bus, secret};
use rewind_core::etc::{compare, Reason, Store};
use rewind_core::{history, undo};
use std::path::Path;

pub fn run() -> i32 {
    let mut bad = 0;
    let mut say = |name: &str, r: Result<(), String>| {
        println!("{} {name}{}", if r.is_ok() { "ok  " } else { "FAIL" }, r.as_ref().err().map(|e| format!(": {e}")).unwrap_or_default());
        bad += i32::from(r.is_err());
    };
    let yes = |b: bool, e: &str| if b { Ok(()) } else { Err(e.to_string()) };
    let d = std::env::temp_dir().join(format!("phosphor-rewind-selftest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let r = std::fs::create_dir_all(d.join("etc")).and_then(|_| std::fs::write(d.join("etc/a"), "one\n")).map_err(|e| e.to_string());
    say("a place to try things", r);

    if Path::new(history::DATABASE).exists() {
        let h = history::read(Path::new(history::DATABASE));
        say("this PC's update history can be read", h.as_ref().map(|_| ()).map_err(Clone::clone));
        if let (Ok(h), Ok(i)) = (h, undo::installed()) {
            let all = h.iter().all(|u| undo::plan(&h, u.id, &i, "").is_ok());
            say(&format!("an undo plan for each of {} updates", h.len()), yes(all, "one of them has none"));
        }
    }
    let s = Store::new(d.join("state"), d.join("etc"));
    let r = (|| {
        let a = s.save(Reason::ByHand, "")?;
        std::fs::write(d.join("etc/a"), "two\n").map_err(|e| e.to_string())?;
        let n = compare(&s.read(&a, false)?, &s.live()?).len();
        s.restore(a.id, "a")?;
        yes(n == 1 && std::fs::read_to_string(d.join("etc/a")).is_ok_and(|t| t == "one\n"), "it came back wrong")
    })();
    say("settings are saved, compared and put back", r);

    let r = (|| {
        let from = d.join("my files");
        std::fs::create_dir_all(&from).map_err(|e| e.to_string())?;
        std::fs::write(from.join("[x] * $a.txt"), "keep me").map_err(|e| e.to_string())?;
        let t = Target::Drive { folder: d.join("backup") };
        let code = secret::new_code()?;
        let e = |f: Fail| f.to_string();
        let mut r = Restic::new(&t, &code).map_err(e)?;
        r.cache = false; // leaves nothing behind
        yes(
            r.open() == Err(Fail::Away(format!("The backup drive isn't connected ({}).", d.join("backup").display()))),
            "a missing drive wasn't noticed",
        )?;
        r.init().map_err(e)?;
        yes(r.open().map_err(e)?.len() == 64, "the backup has no identity")?;
        let c = r.backup(std::slice::from_ref(&from), &[], |_, _, _| {}).map_err(e)?;
        yes(c.files == 1, "the backup is missing the file")?;
        r.check(0).map_err(e)?;
        let to = d.join("back");
        std::fs::create_dir(&to).map_err(|e| e.to_string())?;
        let p = from.join("[x] * $a.txt").to_string_lossy().into_owned();
        r.restore(&c.snapshot, &p, &to, |_| {}).map_err(e)?;
        yes(std::fs::read_to_string(to.join("[x] * $a.txt")).is_ok_and(|t| t == "keep me"), "the file came back wrong")?;
        let mut w = Restic::new(&t, "wrong").map_err(e)?;
        w.cache = false;
        let w = w.open();
        yes(w == Err(Fail::WrongCode), "a wrong code wasn't refused")
    })();
    say("files are encrypted, checked and brought back", r);
    say("no Phosphor Link tool can change anything", yes(bus::tool_schema().as_array().is_some_and(|a| a.len() == 4), "unexpected tools"));
    let _ = std::fs::remove_dir_all(&d);
    println!("{}", if bad == 0 { "Everything works." } else { "Something doesn't work here." });
    i32::from(bad > 0)
}
