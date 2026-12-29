// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Target {
    /// A folder on another drive.
    Drive { folder: PathBuf },
    /// A folder on a NAS or any PC that allows SSH.
    Nas { user: String, host: String, port: u16, folder: String },
}

impl Target {
    pub fn repo(&self) -> String {
        match self {
            Target::Drive { folder } => folder.to_string_lossy().into_owned(),
            Target::Nas { user, host, port, folder } => {
                let host = if host.contains(':') { format!("[{host}]") } else { host.clone() };
                // restic's own form: one slash more for a path from the top.
                // The usual port is left out, so a name from ~/.ssh/config brings its own.
                let port = if *port == 22 { String::new() } else { format!(":{port}") };
                format!("sftp://{user}@{host}{port}/{folder}")
            }
        }
    }
    pub fn words(&self) -> String {
        match self {
            Target::Drive { folder } => folder.display().to_string(),
            Target::Nas { user, host, folder, .. } => format!("{folder} on {host} (as {user})"),
        }
    }
    /// Names from a person end up on ssh's command line: nothing that ssh could take for a switch.
    pub fn check(&self) -> Result<(), String> {
        match self {
            Target::Drive { folder } if !folder.is_absolute() => Err("The folder needs its full path.".into()),
            Target::Drive { .. } => Ok(()),
            Target::Nas { user, host, port, folder } => {
                let fine =
                    |s: &str, more: &str| !s.is_empty() && !s.starts_with('-') && s.chars().all(|c| c.is_ascii_alphanumeric() || more.contains(c));
                if !fine(user, "._-") {
                    Err("That user name can't be right.".into())
                } else if !fine(host, ".-:_") {
                    Err("That NAS name or address can't be right.".into())
                } else if *port == 0 {
                    Err("The port can't be 0. It's usually 22.".into())
                } else if folder.trim().is_empty() || folder.contains(['\n', '?', '#', '%']) {
                    Err("The NAS needs a folder name without ?, # or %.".into())
                } else {
                    Ok(())
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Every {
    Off,
    Hour,
    Day,
    Week,
}

impl Every {
    pub const ALL: [(Every, &str); 4] =
        [(Every::Day, "Every day"), (Every::Hour, "Every hour"), (Every::Week, "Every week"), (Every::Off, "Only when I ask")];
    pub fn seconds(self) -> Option<u64> {
        match self {
            Every::Off => None,
            Every::Hour => Some(3600),
            Every::Day => Some(86_400),
            Every::Week => Some(7 * 86_400),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub look: String,
    /// Phosphor Link: let Phosphor and local AI models read the timeline.
    pub bus: bool,
    pub target: Option<Target>,
    pub folders: Vec<PathBuf>,
    pub leave_out: Vec<String>,
    pub every: Every,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { look: "modern".into(), bus: false, target: None, folders: vec![home()], leave_out: default_leave_out(), every: Every::Day }
    }
}

/// Things a program makes again by itself, or that are downloaded again.
pub fn default_leave_out() -> Vec<String> {
    let h = home();
    [
        ".cache",
        ".local/share/Trash",
        ".local/share/containers",
        ".local/share/Steam/steamapps",
        ".local/share/gnome-boxes/images",
        ".var/app/*/cache",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps",
    ]
    .iter()
    .map(|p| h.join(p).to_string_lossy().into_owned())
    .chain(["node_modules".into(), "__pycache__".into()])
    .collect()
}

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/root".into()))
}
fn base(var: &str, home_: &str) -> PathBuf {
    let set = std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute());
    set.unwrap_or_else(|| home().join(home_)).join("phosphor-rewind")
}
pub fn data_dir() -> PathBuf {
    base("XDG_DATA_HOME", ".local/share")
}
pub fn cache_dir() -> PathBuf {
    base("XDG_CACHE_HOME", ".cache")
}
fn file() -> PathBuf {
    base("XDG_CONFIG_HOME", ".config").join("settings.json")
}

impl Settings {
    /// A file that can't be understood is an error to show, never a reason to start afresh:
    /// that would quietly stop the backups.
    pub fn read() -> Result<Settings, String> {
        match std::fs::read_to_string(file()) {
            Ok(t) => serde_json::from_str(&t).map_err(|e| format!("Rewind's settings can't be read ({}): {e}", file().display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
            Err(e) => Err(format!("Rewind's settings can't be read ({}): {e}", file().display())),
        }
    }
    pub fn save(&self) -> Result<(), String> {
        let f = file();
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        write(&f, &serde_json::to_string_pretty(self).unwrap_or_default()).map_err(|e| format!("{}: {e}", f.display()))
    }
}

/// Whole or not at all, and only for you.
pub fn write(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut t = path.as_os_str().to_owned();
    t.push(format!(".{}.new", std::process::id()));
    let mut f = std::fs::OpenOptions::new().create(true).truncate(true).write(true).mode(0o600).open(&t)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    std::fs::rename(&t, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets() {
        let n = |user: &str, host: &str, folder: &str| Target::Nas { user: user.into(), host: host.into(), port: 22, folder: folder.into() };
        assert_eq!(n("dan", "vault", "/srv/backup").repo(), "sftp://dan@vault//srv/backup");
        assert_eq!(n("dan", "vault", "backup").repo(), "sftp://dan@vault/backup");
        assert_eq!(n("dan", "fd7a::1", "b").repo(), "sftp://dan@[fd7a::1]/b");
        assert!(n("dan", "vault", "b").check().is_ok());
        for (u, h, f) in
            [("-oProxyCommand=x", "vault", "b"), ("dan", "-oProxyCommand=x", "b"), ("dan", "a b", "b"), ("dan", "vault", ""), ("dan", "v;x", "b")]
        {
            assert!(n(u, h, f).check().is_err(), "{u} {h} {f}");
        }
        let s = Settings { target: Some(n("a", "b", "c")), ..Settings::default() };
        assert_eq!(serde_json::from_str::<Settings>(&serde_json::to_string(&s).unwrap()).unwrap().target, s.target);
    }
}
