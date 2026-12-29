// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! restic does the encrypting, the storing and the reading back. It's a separate program,
//! called with a list of words and read through its JSON. Phosphor Vault will share this.

use crate::settings::{cache_dir, Target};
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

pub const OWN: &str = "/usr/libexec/phosphor-rewind/restic";
const TAG: &str = "phosphor-rewind";

/// The system's restic if there is a recent one, otherwise the copy that comes with Rewind.
pub fn program() -> Result<PathBuf, String> {
    if let Some(p) = std::env::var_os("PHOSPHOR_REWIND_RESTIC") {
        return Ok(p.into());
    }
    for d in ["/usr/bin", "/usr/local/bin"] {
        let p = Path::new(d).join("restic");
        if version(&p).is_some_and(|v| v >= (0, 17)) {
            return Ok(p);
        }
    }
    if Path::new(OWN).exists() {
        return Ok(OWN.into());
    }
    Err("restic isn't installed. Reinstall Rewind: sudo dnf reinstall phosphor-rewind".into())
}

/// `restic 0.19.1 compiled with ...`
fn version(p: &Path) -> Option<(u32, u32)> {
    let o = Command::new(p).arg("version").stdin(Stdio::null()).output().ok()?;
    let t = String::from_utf8_lossy(&o.stdout).into_owned();
    let mut n = t.strip_prefix("restic ")?.split(['.', ' ', '-']);
    Some((n.next()?.parse().ok()?, n.next()?.parse().ok()?))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fail {
    /// Nothing there yet.
    NoBackup,
    WrongCode,
    Busy,
    /// The drive isn't connected, the NAS doesn't answer.
    Away(String),
    Stopped,
    Other(String),
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Fail::NoBackup => f.write_str("There's no backup in that place."),
            Fail::WrongCode => f.write_str("That recovery code doesn't open this backup."),
            Fail::Busy => f.write_str("Another program is using this backup right now. Try again in a while."),
            Fail::Away(w) => f.write_str(w),
            Fail::Stopped => f.write_str("Stopped. What was already copied is kept, so the next backup is quicker."),
            Fail::Other(e) => f.write_str(e),
        }
    }
}

/// Lets another thread stop what's running.
#[derive(Clone, Default)]
pub struct Stop(Arc<Mutex<(bool, Option<i32>)>>);

impl Stop {
    pub fn stop(&self) {
        let mut s = self.0.lock().unwrap();
        s.0 = true;
        if let Some(p) = s.1 {
            unsafe { libc::kill(p, libc::SIGINT) };
        }
    }
    fn asked(&self) -> bool {
        self.0.lock().unwrap().0
    }
}

#[derive(Clone)]
pub struct Restic {
    program: PathBuf,
    target: Target,
    code: String,
    /// Keep copies of the backup's lists on this PC, which makes a NAS a lot faster.
    pub cache: bool,
    pub stop: Stop,
}

#[derive(Clone, Debug, Default)]
pub struct Copied {
    pub snapshot: String,
    pub files: u64,
    pub new: u64,
    pub changed: u64,
    /// Bytes the backup grew by.
    pub added: u64,
    pub bytes: u64,
    /// Files that couldn't be read.
    pub skipped: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub id: String,
    pub time: String,
    pub host: String,
    pub paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub path: String,
    pub name: String,
    pub dir: bool,
    pub size: u64,
    pub mtime: String,
    pub file: bool,
}

impl Restic {
    pub fn new(target: &Target, code: &str) -> Result<Restic, Fail> {
        target.check().map_err(Fail::Other)?;
        Ok(Restic { program: program().map_err(Fail::Other)?, target: target.clone(), code: code.into(), cache: true, stop: Stop::default() })
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(&self.program);
        c.arg("--json");
        // restic gives up if it can't make this folder. It's only there for speed.
        let dir = cache_dir().join("restic");
        if self.cache && std::fs::create_dir_all(&dir).is_ok() && writable(&dir) {
            c.arg("--cache-dir").arg(dir);
        } else {
            c.arg("--no-cache");
        }
        if let Target::Nas { .. } = self.target {
            // Never stop at a question nobody sees; a new NAS is remembered, a changed one refused.
            c.args([
                "-o",
                "sftp.args=-oBatchMode=yes -oStrictHostKeyChecking=accept-new -oConnectTimeout=20 -oServerAliveInterval=30 -oServerAliveCountMax=4",
            ]);
        }
        c.args(args);
        // Settings meant for someone's own use of restic must not redirect this backup.
        for (k, _) in std::env::vars_os() {
            if k.to_string_lossy().starts_with("RESTIC_") {
                c.env_remove(k);
            }
        }
        c.env("RESTIC_REPOSITORY", self.target.repo()).env("RESTIC_PASSWORD", &self.code).env("LC_ALL", "C.UTF-8");
        c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        c
    }

    /// Is the place there at all? restic would happily make a folder on the wrong drive.
    pub fn reachable(&self) -> Result<(), Fail> {
        match &self.target {
            Target::Drive { folder } if folder.join("config").is_file() => Ok(()),
            Target::Drive { folder } => {
                Err(if folder.is_dir() { Fail::NoBackup } else { Fail::Away(format!("The backup drive isn't connected ({}).", folder.display())) })
            }
            Target::Nas { .. } => Ok(()),
        }
    }

    /// Run it and hand on each line of JSON.
    fn run(&self, args: &[&str], mut each: impl FnMut(&Value)) -> Result<i32, (Option<i32>, String)> {
        let mut c = self.command(args);
        let mut p: Child = c.spawn().map_err(|e| (None, format!("restic didn't start: {e}")))?;
        {
            let mut s = self.stop.0.lock().unwrap();
            s.1 = Some(p.id() as i32);
            if s.0 {
                unsafe { libc::kill(p.id() as i32, libc::SIGINT) };
            }
        }
        let e = p.stderr.take().unwrap();
        let errs = std::thread::spawn(move || {
            let mut keep: Vec<String> = vec![];
            for l in BufReader::new(e).lines().map_while(Result::ok).filter(|l| !l.trim().is_empty()) {
                if keep.len() < 500 {
                    keep.push(l);
                }
            }
            keep
        });
        // Mostly one JSON value a line; `cat config` spreads one over several.
        let mut rest = String::new();
        for l in BufReader::new(p.stdout.take().unwrap()).lines().map_while(Result::ok) {
            match serde_json::from_str::<Value>(&l) {
                Ok(v) if rest.is_empty() => each(&v),
                _ if rest.len() < 1 << 20 => rest.push_str(&l),
                _ => {}
            }
        }
        if let Ok(v) = serde_json::from_str::<Value>(&rest) {
            each(&v);
        }
        let st = p.wait();
        self.stop.0.lock().unwrap().1 = None;
        let errs = errs.join().unwrap_or_default();
        for l in &errs {
            if let Ok(v) = serde_json::from_str::<Value>(l) {
                each(&v);
            }
        }
        match st.map_err(|e| (None, e.to_string()))?.code() {
            Some(n @ (0 | 3)) => Ok(n),
            n => Err((n, errs.join("\n"))),
        }
    }

    fn fail(&self, (code, err): (Option<i32>, String)) -> Fail {
        if self.stop.asked() {
            return Fail::Stopped;
        }
        // Both plain lines and {"message_type":"exit_error","message":...}
        let said: Vec<String> = err
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).ok().and_then(|v| v["message"].as_str().map(str::to_string)).unwrap_or_else(|| l.to_string()))
            // An unexpected error comes with the names of restic's own functions under it.
            .flat_map(|m| m.lines().filter(|l| !internal(l)).map(str::to_string).collect::<Vec<_>>())
            .map(|l| l.trim_start_matches("Fatal: ").trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        let all = said.join("\n");
        let has = |w: &str| all.to_ascii_lowercase().contains(w);
        if let Target::Nas { user, host, port, .. } = &self.target {
            let p = if *port == 22 { String::new() } else { format!("-p {port} ") };
            if has("permission denied (") || has("too many authentication failures") {
                return Fail::Away(format!("The NAS doesn't let this PC in without a password yet. In a terminal: ssh-copy-id {p}{user}@{host}"));
            }
            if has("host key verification failed") || has("remote host identification has changed") {
                return Fail::Away(format!(
                    "{host} isn't the machine it was before: its identity changed. If you know why (it was reinstalled), run: ssh-keygen -R {host}"
                ));
            }
            for w in [
                "could not resolve",
                "connection timed out",
                "connection refused",
                "no route to host",
                "network is unreachable",
                "connection closed",
                "broken pipe",
                "connection reset",
            ] {
                if has(w) {
                    return Fail::Away(format!("The NAS ({host}) doesn't answer."));
                }
            }
            if has("unable to start the sftp session") {
                return Fail::Away(format!(
                    "{host} answers, but doesn't offer file transfer (SFTP). Switch that on in the NAS, or try again if it was just restarting."
                ));
            }
        }
        match code {
            Some(10) => Fail::NoBackup,
            Some(11) => Fail::Busy,
            Some(12) => Fail::WrongCode,
            _ if has("no space left") || has("disk quota exceeded") => Fail::Other("The place for the backup is full.".into()),
            _ if has("read-only file system") => Fail::Other("The backup drive can only be read. It may be damaged, or locked.".into()),
            _ => Fail::Other(said.last().cloned().unwrap_or_else(|| "restic stopped without saying why".into())),
        }
    }

    fn simple(&self, args: &[&str]) -> Result<Vec<Value>, Fail> {
        let mut out = vec![];
        self.run(args, |v| out.push(v.clone())).map_err(|e| self.fail(e))?;
        Ok(out)
    }

    /// Does the code open it? The backup's own identity comes back.
    pub fn open(&self) -> Result<String, Fail> {
        self.reachable()?;
        let v = self.simple(&["cat", "config"])?;
        v.iter().find_map(|v| v["id"].as_str().map(str::to_string)).ok_or(Fail::NoBackup)
    }

    pub fn init(&self) -> Result<(), Fail> {
        self.simple(&["init"]).map(|_| ())
    }

    pub fn backup(&self, folders: &[PathBuf], leave_out: &[String], mut progress: impl FnMut(f64, u64, u64)) -> Result<Copied, Fail> {
        self.reachable()?;
        // What a crashed run left behind; a lock that's in use stays.
        let _ = self.simple(&["unlock"]);
        let mut args: Vec<String> = ["backup", "--tag", TAG, "--exclude-caches"].map(String::from).to_vec();
        leave_out.iter().filter(|x| !x.trim().is_empty()).for_each(|x| args.extend(["--exclude".into(), x.trim().into()]));
        if let Target::Drive { folder } = &self.target {
            args.extend(["--exclude".into(), literal(&folder.to_string_lossy())]);
        }
        args.push("--".into());
        args.extend(folders.iter().map(|f| f.to_string_lossy().into_owned()));
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        let mut done = Copied::default();
        self.run(&a, |v| {
            let n = |k: &str| v[k].as_u64().unwrap_or(0);
            match v["message_type"].as_str() {
                Some("status") => progress(v["percent_done"].as_f64().unwrap_or(0.0), n("bytes_done"), n("total_bytes")),
                Some("error") if done.skipped.len() < 200 => {
                    let what = v["item"].as_str().filter(|s| !s.is_empty()).or(v["error"]["message"].as_str()).unwrap_or("something");
                    // One file can fail twice: when it's looked at and when it's read.
                    if !done.skipped.iter().any(|s| s == what) {
                        done.skipped.push(what.to_string());
                    }
                }
                Some("summary") => {
                    done.snapshot = v["snapshot_id"].as_str().unwrap_or("").into();
                    (done.files, done.new, done.changed) = (n("total_files_processed"), n("files_new"), n("files_changed"));
                    (done.added, done.bytes) = (v["data_added_packed"].as_u64().unwrap_or(n("data_added")), n("total_bytes_processed"));
                }
                _ => {}
            }
        })
        .map_err(|e| self.fail(e))?;
        if done.snapshot.is_empty() {
            return Err(Fail::Other("restic finished, but no backup came out of it.".into()));
        }
        Ok(done)
    }

    /// Thin out old backups. Only ones that Rewind made on this PC.
    pub fn tidy(&self, host: &str, prune: bool) -> Result<(), Fail> {
        let mut a = vec!["forget", "--tag", TAG, "--host", host, "--group-by", "host,tags"];
        a.extend([
            "--keep-last",
            "3",
            "--keep-within-hourly",
            "2d",
            "--keep-within-daily",
            "14d",
            "--keep-weekly",
            "8",
            "--keep-monthly",
            "12",
            "--keep-yearly",
            "3",
        ]);
        if prune {
            a.push("--prune");
        }
        self.simple(&a).map(|_| ())
    }

    pub fn snapshots(&self) -> Result<Vec<Snapshot>, Fail> {
        self.reachable()?;
        let v = self.simple(&["snapshots"])?;
        let mut out: Vec<Snapshot> = v
            .iter()
            .filter_map(Value::as_array)
            .flatten()
            .map(|s| Snapshot {
                id: s["id"].as_str().unwrap_or("").into(),
                time: s["time"].as_str().unwrap_or("").into(),
                host: s["hostname"].as_str().unwrap_or("").into(),
                paths: s["paths"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(str::to_string)).collect(),
            })
            .collect();
        out.sort_by(|a, b| b.time.cmp(&a.time));
        Ok(out)
    }

    /// What's directly in a folder of a backup; everything with `deep`.
    pub fn list(&self, snapshot: &str, folder: &str, deep: bool) -> Result<Vec<Node>, Fail> {
        id(snapshot)?;
        let mut a = vec!["ls"];
        if deep {
            a.push("--recursive");
        }
        a.extend(["--", snapshot]);
        if !deep || folder != "/" {
            a.push(folder);
        }
        let mut out = vec![];
        self.run(&a, |v| {
            let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
            if v["struct_type"] != "node" && v["message_type"] != "node" {
                return;
            }
            let path = s("path");
            let inside = path.rsplit_once('/').map_or("", |x| x.0) == folder.trim_end_matches('/');
            if path != folder && (deep || inside) {
                out.push(Node {
                    name: s("name"),
                    dir: v["type"] == "dir",
                    file: v["type"] == "file",
                    size: v["size"].as_u64().unwrap_or(0),
                    mtime: s("mtime"),
                    path,
                });
            }
        })
        .map_err(|e| self.fail(e))?;
        if !deep {
            out.sort_by_key(|n| (!n.dir, n.name.to_lowercase()));
        }
        Ok(out)
    }

    /// Copy one file or folder out of a backup into a folder that's empty or new.
    pub fn restore(&self, snapshot: &str, path: &str, into: &Path, mut progress: impl FnMut(f64)) -> Result<u64, Fail> {
        id(snapshot)?;
        let (parent, name) = path.rsplit_once('/').ok_or(Fail::Other("Which file?".into()))?;
        let parent = if parent.is_empty() { "/" } else { parent };
        let (from, only, to) = (format!("{snapshot}:{parent}"), format!("/{}", literal(name)), into.to_string_lossy().into_owned());
        let mut files = 0;
        let mut bad = None;
        let n = self
            .run(&["restore", &from, "--target", &to, "--include", &only, "--overwrite", "never"], |v| match v["message_type"].as_str() {
                Some("status") => progress(v["percent_done"].as_f64().unwrap_or(0.0)),
                Some("summary") => files = v["files_restored"].as_u64().unwrap_or(0),
                Some("error") => bad = Some(v["error"]["message"].as_str().unwrap_or("a file couldn't be written").to_string()),
                _ => {}
            })
            .map_err(|e| self.fail(e))?;
        if into.join(name).symlink_metadata().is_err() {
            return Err(Fail::Other("That isn't in this backup.".into()));
        }
        match bad {
            Some(b) if n != 0 => Err(Fail::Other(format!("Not everything came back: {b}"))),
            _ => Ok(files),
        }
    }

    pub fn restore_some(&self, snapshot: &str, paths: &[&Node], into: &Path) -> Result<(), Fail> {
        id(snapshot)?;
        let mut a: Vec<String> = vec!["restore".into(), snapshot.into(), "--target".into(), into.to_string_lossy().into_owned()];
        paths.iter().for_each(|p| a.extend(["--include".into(), literal(&p.path)]));
        self.simple(&a.iter().map(String::as_str).collect::<Vec<_>>()).map(|_| ())
    }

    /// Check the structure, and read a twelfth of the data. After twelve months all of it was read.
    pub fn check(&self, part: u64) -> Result<(), Fail> {
        let s = format!("--read-data-subset={}/12", part % 12 + 1);
        self.run(&["check", &s], |_| {}).map_err(|e| match self.fail(e) {
            Fail::Other(m) => Fail::Other(format!("The backup is damaged: {m}")),
            f => f,
        })?;
        Ok(())
    }
}

fn writable(p: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(p.as_os_str().as_bytes()).is_ok_and(|c| unsafe { libc::access(c.as_ptr(), libc::W_OK | libc::X_OK) } == 0)
}

fn internal(l: &str) -> bool {
    l.starts_with('\t') || (!l.contains(' ') && ["github.com/", "main.", "runtime.", "os.", "syscall."].iter().any(|p| l.starts_with(p)))
}

/// Only what restic itself hands out as a name.
fn id(s: &str) -> Result<(), Fail> {
    let ok = s.len() >= 8 && s.bytes().all(|b| b.is_ascii_hexdigit());
    ok.then_some(()).ok_or(Fail::Other("That isn't a backup.".into()))
}

/// restic reads these as patterns; a file really can be called `[draft]*.txt`.
fn literal(p: &str) -> String {
    p.chars().flat_map(|c| ["\\*?[]".contains(c).then_some('\\'), Some(c)]).flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_not_patterns() {
        assert_eq!(literal("/a/[b]* $x.txt"), "/a/\\[b\\]\\* $x.txt");
        assert!(id("latest").is_err());
        assert!(id("--help--").is_err());
        assert!(id("0123abcd").is_ok());
    }

    #[test]
    fn plain_reasons() {
        let nas = Target::Nas { user: "dan".into(), host: "vault".into(), port: 2222, folder: "b".into() };
        let r = Restic { program: "x".into(), target: nas, code: String::new(), cache: false, stop: Stop::default() };
        let f = |c, t: &str| r.fail((Some(c), t.into())).to_string();
        assert!(f(1, "subprocess ssh: dan@vault: Permission denied (publickey,password).\nFatal: unable to open")
            .contains("ssh-copy-id -p 2222 dan@vault"));
        assert!(f(1, "ssh: connect to host vault port 22: No route to host").contains("doesn't answer"));
        assert_eq!(r.fail((Some(12), "x".into())), Fail::WrongCode);
        assert_eq!(f(1, r#"{"message_type":"exit_error","code":1,"message":"Fatal: odd"}"#), "odd");
        let deep = "mkdir /x: permission denied\ngithub.com/restic/restic/internal/backend/cache.New\n\t/builddir/cache.go:89\nmain.main\n\t/builddir/main.go:1\nruntime.goexit\n\t/usr/lib/asm.s:1771";
        assert_eq!(f(1, deep), "mkdir /x: permission denied");
    }
}
