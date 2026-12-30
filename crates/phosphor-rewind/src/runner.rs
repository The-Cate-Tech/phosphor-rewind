// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Asks for permission and starts the root helper.

use crate::VERSION;
use rewind_core::keep::Place;
use rewind_core::undo::Plan;
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};

pub const HELPER: &str = "/usr/libexec/phosphor-rewind-helper";

#[derive(Clone, Debug, Default)]
pub struct Done {
    pub worked: bool,
    pub output: String,
}

fn root() -> bool {
    unsafe { libc::geteuid() == 0 }
}

struct Said {
    code: Option<i32>,
    out: Vec<u8>,
    err: String,
}

fn start(first: &[&str], args: &[String], terminal: bool, line: &dyn Fn(&str)) -> std::io::Result<Said> {
    let mut words: Vec<&str> = first.to_vec();
    words.push(HELPER);
    words.extend(args.iter().map(String::as_str));
    let mut p = Command::new(words[0])
        .args(&words[1..])
        .stdin(if terminal { Stdio::inherit() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut o = p.stdout.take().unwrap();
    let out = std::thread::spawn(move || {
        let mut b = vec![];
        let _ = o.read_to_end(&mut b);
        b
    });
    let mut err = String::new();
    for l in BufReader::new(p.stderr.take().unwrap()).lines().map_while(Result::ok) {
        line(&l);
        err.push_str(&l);
        err.push('\n');
    }
    Ok(Said { code: p.wait()?.code(), out: out.join().unwrap_or_default(), err })
}

/// pkexec says 127 both when permission is refused and when it couldn't ask.
fn refused(err: &str) -> bool {
    err.contains("Not authorized")
}

fn helper(args: &[String], terminal: bool, line: &dyn Fn(&str)) -> Result<Done, String> {
    let again = "Reinstall it: sudo dnf reinstall phosphor-rewind";
    match Command::new(HELPER).arg("version").stdin(Stdio::null()).output() {
        Ok(o) if String::from_utf8_lossy(&o.stdout).trim() == VERSION => {}
        Ok(_) => return Err(format!("The part of Rewind that makes changes is from another version. {again}")),
        Err(_) => return Err(format!("The part of Rewind that makes changes isn't installed ({HELPER}). {again}")),
    }
    let mut r = if root() { start(&[], args, terminal, line) } else { start(&["pkexec"], args, terminal, line) };
    // sudo only steps in when polkit itself is broken. A wrong password is an answer.
    let broken = match &r {
        Err(_) => true,
        Ok(s) => s.code == Some(127) && !refused(&s.err),
    };
    if !root() && terminal && broken {
        eprintln!("The usual way to ask for permission doesn't work here, so sudo asks instead.");
        // sudo writes its question straight to the terminal.
        r = start(&["sudo", "--"], args, terminal, line);
    }
    let s = r.map_err(|e| format!("Asking for permission didn't work: {e}"))?;
    match s.code {
        Some(0) => {
            let v: serde_json::Value = serde_json::from_slice(&s.out).map_err(|_| "Rewind's helper gave an answer that can't be read.")?;
            Ok(Done { worked: v["worked"].as_bool().unwrap_or(false), output: v["output"].as_str().unwrap_or("").into() })
        }
        Some(126) => Err("You didn't give permission, so nothing was changed.".into()),
        Some(127) if refused(&s.err) => Err("The password wasn't accepted, or this account isn't allowed to do that. Nothing was changed.".into()),
        Some(127) => Err("Permission couldn't be asked for, so nothing was changed.".into()),
        _ => {
            let e = s
                .err
                .lines()
                .rfind(|l| l.starts_with("phosphor-rewind-helper: "))
                .or(s.err.lines().last())
                .unwrap_or("It stopped without saying why");
            let e = e.trim_start_matches("phosphor-rewind-helper: ");
            let mut c = e.chars();
            Err(c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str()) + ".")
        }
    }
}

pub fn snapshot(note: &str, terminal: bool) -> Result<Done, String> {
    helper(&["snapshot".into(), note.into()], terminal, &|_| {})
}

pub fn restore_file(point: u64, path: &str, terminal: bool) -> Result<Done, String> {
    helper(&["restore-file".into(), point.to_string(), path.into()], terminal, &|_| {})
}

pub fn keep_rules(on: bool, gb: u32, terminal: bool) -> Result<Done, String> {
    helper(&["keep-rules".into(), if on { "on" } else { "off" }.into(), gb.to_string()], terminal, &|_| {})
}

pub fn undo_update(p: &Plan, place: Place, terminal: bool, line: &dyn Fn(&str)) -> Result<Done, String> {
    let mut d = helper(&["undo-update".into(), p.update.to_string(), p.digest(), place.word().into()], terminal, line)?;
    if !d.worked {
        d.output = why(&d.output, p.update);
    }
    Ok(d)
}

/// dnf's reason, in fewer words.
fn why(out: &str, id: i64) -> String {
    let l: Vec<&str> = out.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let extra: Vec<&str> = l
        .iter()
        .filter_map(|l| l.split("nevra \"").nth(1).filter(|_| l.contains("not present in the transaction file"))?.split('"').next())
        .collect();
    if !extra.is_empty() {
        return format!(
            "Nothing was changed. Undoing this would also change packages that weren't part of it: {}. To see all of it and decide yourself, run in a terminal: sudo dnf history undo {id}",
            extra.join(", ")
        );
    }
    let missing: Vec<&str> = l.iter().filter(|l| l.contains("Cannot find rpm nevra")).filter_map(|l| l.split('"').nth(1)).collect();
    if !missing.is_empty() {
        return format!("Nothing was changed. The older version can't be found any more: {}.", missing.join(", "));
    }
    let begun = l.iter().any(|l| l.starts_with("Running transaction") && !l.contains("check") && !l.contains("test"));
    let mut need: Vec<&str> = l.iter().filter_map(|l| l.split("problem with installed package ").nth(1)).collect();
    need.dedup();
    if !begun && !need.is_empty() {
        return format!(
            "Nothing was changed. Something that's installed now needs what this update brought: {}. Undo or remove that first.",
            need.join(", ")
        );
    }
    let tail = l[l.len().saturating_sub(4)..].join("\n");
    let how = if begun { "dnf stopped partway. Look at the timeline to see what was done" } else { "Nothing was changed. dnf stopped" };
    format!("{how}. What it said last:\n{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dnfs_reasons() {
        let extra = "Error: x\n  Package nevra \"a-1-1.noarch\", which is not present in the transaction file, was pulled into the transaction.";
        assert!(why(extra, 8).contains("weren't part of it: a-1-1.noarch."));
        let need = "Problem: problem with installed package toolc-1-1.noarch\n- package toolc requires toola = 2";
        assert!(why(need, 8).contains("needs what this update brought: toolc-1-1.noarch"));
        assert!(why("Running transaction check\nError: disk", 8).starts_with("Nothing was changed"));
        assert!(why("Running transaction\nError: disk", 8).starts_with("dnf stopped partway"));
    }

    #[test]
    fn a_refusal_is_not_a_breakdown() {
        assert!(refused("Error executing command as another user: Not authorized\n\nThis incident has been reported."));
        assert!(!refused("Error executing command as another user: No authentication agent found."));
    }
}
