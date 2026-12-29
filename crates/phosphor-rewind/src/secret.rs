// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! The recovery code. It encrypts the backup, is made by Rewind, and lives in the
//! desktop's keyring. It is passed through pipes and the environment of a child, never
//! on a command line, where other accounts could read it.

use std::io::{Read, Write};
use std::process::{Command, Stdio};

/// No 0/O, 1/I/L: these get read from paper.
const LETTERS: &[u8; 32] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ_";

/// Six groups of five: 148 bits, more than anyone can guess.
pub fn new_code() -> Result<String, String> {
    let mut f = std::fs::File::open("/dev/urandom").map_err(|e| e.to_string())?;
    let mut out = String::new();
    let mut n = 0;
    while n < 30 {
        let mut b = [0u8; 1];
        f.read_exact(&mut b).map_err(|e| e.to_string())?;
        let c = LETTERS[(b[0] & 31) as usize];
        if c == b'_' {
            continue; // 31 letters, all equally likely
        }
        if n > 0 && n % 5 == 0 {
            out.push('-');
        }
        out.push(c as char);
        n += 1;
    }
    Ok(out)
}

/// What someone typed from paper: small letters and forgotten dashes are fine. Any other
/// password (a restic backup made by hand) is left exactly as it is.
pub fn tidy(typed: &str) -> String {
    let t = typed.trim();
    let bare: String = t.chars().filter(|c| !c.is_whitespace() && *c != '-').collect::<String>().to_ascii_uppercase();
    if bare.len() == 30 && bare.bytes().all(|c| c != b'_' && LETTERS.contains(&c)) {
        bare.as_bytes().chunks(5).map(|c| std::str::from_utf8(c).unwrap_or("")).collect::<Vec<_>>().join("-")
    } else {
        t.to_string()
    }
}

const WHO: [&str; 2] = ["application", crate::APP_ID];

fn tool(args: &[&str], input: Option<&str>) -> Result<(bool, String, String), String> {
    let mut c = Command::new("secret-tool");
    c.args(args).stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut p = c.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            "the keyring tool isn't installed (libsecret)".to_string()
        } else {
            e.to_string()
        }
    })?;
    if let (Some(t), Some(mut i)) = (input, p.stdin.take()) {
        let _ = i.write_all(t.as_bytes());
    }
    let o = p.wait_with_output().map_err(|e| e.to_string())?;
    Ok((o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).trim().to_string()))
}

pub fn store(repo: &str, code: &str) -> Result<(), String> {
    let (ok, _, e) = tool(&["store", "--label=Phosphor Rewind recovery code", WHO[0], WHO[1], "backup", repo], Some(code))?;
    if !ok {
        return Err(format!("The keyring didn't take the recovery code{}", if e.is_empty() { ".".into() } else { format!(": {e}") }));
    }
    if lookup(repo)? != code {
        return Err("The keyring gave back something else than was stored.".into());
    }
    Ok(())
}

/// For a server without a desktop: a file only you can read, named in the environment.
pub const FILE_VAR: &str = "PHOSPHOR_REWIND_CODE_FILE";

pub fn lookup(repo: &str) -> Result<String, String> {
    if let Some(f) = std::env::var_os(FILE_VAR) {
        use std::os::unix::fs::MetadataExt;
        let m = std::fs::metadata(&f).map_err(|e| format!("{}: {e}", f.to_string_lossy()))?;
        if m.mode() & 0o077 != 0 {
            return Err(format!("{} can be read by others. Fix that first: chmod 600", f.to_string_lossy()));
        }
        return std::fs::read_to_string(&f).map(|t| tidy(&t)).map_err(|e| e.to_string());
    }
    let (ok, out, e) = tool(&["lookup", WHO[0], WHO[1], "backup", repo], None)?;
    match (ok && !out.is_empty(), e.is_empty()) {
        (true, _) => Ok(out),
        (_, true) => Err("The recovery code isn't in the keyring. Connect the backup again and type it in.".into()),
        _ => Err(format!("The keyring can't be opened, so there's no key to the backup: {e}")),
    }
}

pub fn forget(repo: &str) {
    let _ = tool(&["clear", WHO[0], WHO[1], "backup", repo], None);
}

/// The sheet to keep somewhere else. Works without Rewind.
pub fn sheet(code: &str, target: &str, repo: &str) -> String {
    format!(
        "PHOSPHOR REWIND RECOVERY SHEET\n\n\
         Recovery code:  {code}\n\
         Backup is on:   {target}\n\
         Made on:        {}\n\n\
         Keep this away from the PC: on paper, in a password manager, or with someone you\n\
         trust. Whoever has this code and the backup can read your files. Without the code\n\
         nobody can, not even you.\n\n\
         TO GET YOUR FILES BACK ON A NEW PC\n\
         1. Install Phosphor Rewind, open \"Your files\" and choose \"I already have a backup\".\n\
         2. Or without Rewind, with the free program restic (restic.net):\n\
         \x20    restic -r '{repo}' snapshots\n\
         \x20    restic -r '{repo}' restore latest --target ~/Restored\n\
         \x20  It asks for a password: that's the recovery code, with the dashes.\n",
        rewind_core::text::when(rewind_core::text::now())
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        let (a, b) = (new_code().unwrap(), new_code().unwrap());
        assert_ne!(a, b);
        assert_eq!((a.len(), a.matches('-').count()), (35, 5));
        assert!(!a.contains(['0', 'O', '1', 'I', 'L', '_']));
        assert_eq!(tidy(&format!(" {} \n", a.to_lowercase().replace('-', " "))), a);
        assert_eq!(tidy("My own Pass-word\n"), "My own Pass-word");
        assert!(sheet(&a, "x", "y").contains(&a));
    }
}
