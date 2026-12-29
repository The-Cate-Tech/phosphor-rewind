// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Root's own notes of what was changed. Everyone may read them, only root writes them.

use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub time: u64,
    pub uid: u32,
    /// `undo-update`, `restore-file` or `snapshot`
    pub job: String,
    pub what: String,
    pub worked: bool,
    /// The saved point made just before, so this can be taken back too.
    #[serde(default)]
    pub before: Option<u64>,
}

pub fn read(state: &Path) -> Vec<Entry> {
    let t = std::fs::read_to_string(state.join("journal.jsonl")).unwrap_or_default();
    t.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

pub fn add(state: &Path, e: &Entry) -> std::io::Result<()> {
    let mut f = OpenOptions::new().create(true).append(true).mode(0o644).custom_flags(libc::O_NOFOLLOW).open(state.join("journal.jsonl"))?;
    f.write_all((serde_json::to_string(e)? + "\n").as_bytes())?;
    f.sync_all()
}
