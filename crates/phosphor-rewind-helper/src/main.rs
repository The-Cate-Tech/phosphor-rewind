// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! The part of Phosphor Rewind that runs as root. It takes the name of one job and what
//! to do it to, works out the rest itself, does that one thing and writes it down. It
//! never takes a command.
//!
//! `trigger before` and `trigger after` are called by rpm around every update.

use rewind_core::etc::{Reason, Store};
use rewind_core::journal::{self, Entry};
use rewind_core::keep::{self, Place, Rules, Shelf};
use rewind_core::{history, run, text, undo, STATE};
use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    if args.first().map(String::as_str) == Some("version") {
        println!("{}", rewind_core::VERSION);
        return ExitCode::SUCCESS;
    }
    let by_rpm = args.first().map(String::as_str) == Some("trigger");
    match go(&args) {
        Ok(v) => {
            if !by_rpm {
                println!("{v}");
            }
            ExitCode::SUCCESS
        }
        // An update must never fail because Rewind couldn't save a copy.
        Err(e) if by_rpm => {
            say(&format!("Phosphor Rewind: no settings were saved for this update: {e}"));
            ExitCode::SUCCESS
        }
        Err(e) => {
            say(&format!("phosphor-rewind-helper: {e}"));
            ExitCode::FAILURE
        }
    }
}

/// Rocky's archive isn't complete at every address, and dnf mentions each gap in four lines.
fn gap(l: &str) -> bool {
    let l = l.trim();
    (l.contains("downloading metadata for repository 'rocky-")
        || l.contains("download metadata for repo 'rocky-")
        || (l.starts_with("- ") && l.contains("https://dl.rockylinux.org/")))
        && !l.contains(".rpm")
}

/// The window may be gone; that must not stop a job halfway.
fn say(t: &str) {
    let _ = writeln!(std::io::stderr(), "{t}");
}

fn go(args: &[String]) -> Result<serde_json::Value, String> {
    if unsafe { libc::geteuid() } != 0 {
        return Err("this part needs administrator rights. Phosphor Rewind starts it when you agree to a change".into());
    }
    let uid = ["PKEXEC_UID", "SUDO_UID"].iter().find_map(|v| std::env::var(v).ok()?.parse().ok()).unwrap_or(0);
    let names: Vec<_> = std::env::vars_os().map(|v| v.0).collect();
    names.into_iter().for_each(|n| std::env::remove_var(n));
    std::env::set_var("PATH", run::PATH);
    std::env::set_var("LC_ALL", "C.UTF-8");
    std::env::set_var("HOME", "/root");
    std::env::set_current_dir("/").map_err(|e| e.to_string())?;
    unsafe {
        libc::umask(0o022);
        // Closing the window or pressing Ctrl+C must not cut a package change in half.
        libc::signal(libc::SIGINT, libc::SIG_IGN);
        libc::signal(libc::SIGHUP, libc::SIG_IGN);
    }
    let store = Store::default();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words[..] {
        ["trigger", "before"] => store.save(Reason::BeforeUpdate, "").map(|_| serde_json::Value::Null),
        ["trigger", "after"] => store.save(Reason::AfterUpdate, "").map(|_| serde_json::Value::Null),
        ["snapshot"] | ["snapshot", _] => {
            let p = store.save(Reason::ByHand, words.get(1).copied().unwrap_or(""))?;
            Ok(serde_json::json!({ "worked": true, "point": p.id, "output": format!("Saved as point {}", p.id) }))
        }
        ["restore-file", id, path] => {
            let _one = one_at_a_time()?;
            let id: u64 = id.parse().map_err(|_| "which saved point?")?;
            let r = store.restore(id, path);
            let e = Entry {
                time: text::now(),
                uid,
                job: "restore-file".into(),
                what: format!("/etc/{} from point {id}", text::tame(path)),
                worked: r.is_ok(),
                before: r.as_ref().ok().map(|r| r.0.id),
            };
            note(&e);
            let (before, said) = r?;
            Ok(serde_json::json!({ "worked": true, "before": before.id, "output": said }))
        }
        ["undo-update", id, digest, place] => {
            let _one = one_at_a_time()?;
            undo_update(id.parse().map_err(|_| "which update?")?, digest, Place::from(place).ok_or("which place?")?, uid)
        }
        // From systemd, after every update and once a day.
        ["keep"] => tend(),
        ["keep-rules", on, gb] => {
            let on = match on {
                "on" => true,
                "off" => false,
                _ => return Err("on or off".into()),
            };
            let limit_gb: u32 = gb.parse().ok().filter(|n| (1..=200).contains(n)).ok_or("the limit has to be between 1 and 200 GB")?;
            let _one = one_at_a_time()?;
            Shelf::default().set_rules(&Rules { on, limit_gb })?;
            if on {
                let _ = Command::new("systemctl").args(["start", "--no-block", "phosphor-rewind-keep.service"]).stdin(Stdio::null()).output();
            }
            Ok(
                serde_json::json!({ "worked": true, "output": if on { format!("Up to {limit_gb} GB of older packages are kept") } else { "Nothing is kept any more, and what was kept is deleted".into() } }),
            )
        }
        _ => Err("that isn't a job this helper knows".into()),
    }
}

fn note(e: &Entry) {
    if let Err(x) = journal::add(Path::new(STATE), e) {
        say(&format!("phosphor-rewind-helper: it was done, but couldn't be written down: {x}"));
    }
}

fn one_at_a_time() -> Result<File, String> {
    let _ = DirBuilder::new().mode(0o755).create(STATE);
    let f = OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(format!("{STATE}/job.lock"));
    let f = f.map_err(|e| format!("{STATE} can't be written to: {e}"))?;
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err("Rewind is still busy with another change. Wait for it to finish".into());
    }
    Ok(f)
}

fn tend() -> Result<serde_json::Value, String> {
    // The trigger that woke this up runs inside the update. Wait until it's over.
    for _ in 0..720 {
        if !keep::rpm_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(5));
    }
    std::thread::sleep(std::time::Duration::from_secs(8));
    if metered() {
        say("This is a metered connection, so nothing is fetched now");
        return Ok(serde_json::json!({ "worked": true }));
    }
    let _one = one_at_a_time()?;
    let s = Shelf::default().tend(&history::read(Path::new(history::DATABASE))?, &say)?;
    Ok(serde_json::json!({ "worked": true, "output": format!("{} kept, {}", text::count(s.packages, "package"), text::size(s.bytes)) }))
}

/// NetworkManager's answer: 1 is yes, 3 is probably.
fn metered() -> bool {
    let o = run::run(
        &["busctl", "get-property", "org.freedesktop.NetworkManager", "/org/freedesktop/NetworkManager", "org.freedesktop.NetworkManager", "Metered"],
        std::time::Duration::from_secs(10),
    );
    o.is_ok_and(|o| matches!(o.out.trim(), "u 1" | "u 3"))
}

fn undo_update(id: i64, digest: &str, place: Place, uid: u32) -> Result<serde_json::Value, String> {
    let all = history::read(Path::new(history::DATABASE))?;
    let plan = undo::plan(&all, id, &undo::installed()?, &undo::running_kernel())?;
    if let Some(b) = plan.blocked.first() {
        return Err(b.clone());
    }
    if plan.digest() != digest {
        return Err("something on this PC changed since the plan was shown. Look at it again".into());
    }
    let file = format!("{STATE}/undo.json");
    let _ = std::fs::remove_file(&file);
    let mut f = OpenOptions::new().create_new(true).write(true).mode(0o600).open(&file).map_err(|e| e.to_string())?;
    f.write_all(plan.replay().as_bytes()).and_then(|_| f.sync_all()).map_err(|e| e.to_string())?;
    // `replay` stops by itself when anything beyond the file would change. One "y" answers
    // its one question; a question about a new signing key gets no answer, which means no.
    let mut c = Command::new("dnf");
    c.args(Shelf::default().options(place));
    c.args(["--setopt=install_weak_deps=False", "--comment", &format!("Phosphor Rewind: undo #{id}"), "history", "replay", &file]);
    let r = follow(c, b"y\n");
    let _ = std::fs::remove_file(&file);
    let (worked, output) = r?;
    let after = undo::installed()?;
    let left = undo::plan(&all, id, &after, "").map(|p| p.steps.len()).unwrap_or(0);
    note(&Entry { time: text::now(), uid, job: "undo-update".into(), what: format!("update #{id}"), worked: worked && left == 0, before: None });
    Ok(serde_json::json!({ "worked": worked && left == 0, "output": output, "left": left }))
}

/// Run dnf, pass its lines on as they come, and keep the last of them.
fn follow(mut c: Command, answer: &[u8]) -> Result<(bool, String), String> {
    let mut p = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("dnf didn't start: {e}"))?;
    if let Some(mut i) = p.stdin.take() {
        let _ = i.write_all(answer);
    }
    let err = p.stderr.take().unwrap();
    let e = std::thread::spawn(move || {
        let mut all = vec![];
        for l in BufReader::new(err).split(b'\n').map_while(Result::ok) {
            let l = text::tame(String::from_utf8_lossy(&l).trim_end());
            if !gap(&l) {
                say(&l);
                all.push(l);
            }
        }
        all
    });
    let mut all = vec![];
    for l in BufReader::new(p.stdout.take().unwrap()).split(b'\n').map_while(Result::ok) {
        let l = text::tame(String::from_utf8_lossy(&l).trim_end());
        if !gap(&l) {
            say(&l);
            all.push(l);
        }
    }
    let ok = p.wait().map_err(|e| e.to_string())?.success();
    all.extend(e.join().unwrap_or_default());
    let from = all.len().saturating_sub(400);
    Ok((ok, all[from..].join("\n")))
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_job_has_its_own_permission() {
        let p = include_str!("../../../data/io.github.the_cate_tech.PhosphorRewind.policy");
        for j in ["snapshot", "restore-file", "undo-update", "keep-rules"] {
            assert!(p.contains(&format!("<action id=\"io.github.the_cate_tech.PhosphorRewind.{j}\">")), "{j}");
            assert!(p.contains(&format!("exec.argv1\">{j}<")), "{j}");
        }
        assert_eq!(p.matches("<action id=").count(), 4);
        assert!(!p.contains(">yes<"), "nothing runs as root without a password");
    }
}
