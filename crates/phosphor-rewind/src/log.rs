// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! What happened with the backups, one line each.

use crate::settings::data_dir;
use serde::{Deserialize, Serialize};
use std::io::Write;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Event {
    pub time: u64,
    /// `backup`, `proof` or `restore`
    pub kind: String,
    pub worked: bool,
    pub text: String,
    pub files: u64,
    pub added: u64,
    pub bytes: u64,
    /// Files that couldn't be read.
    pub skipped: Vec<String>,
}

fn file() -> std::path::PathBuf {
    data_dir().join("backups.jsonl")
}

pub fn read() -> Vec<Event> {
    let t = std::fs::read_to_string(file()).unwrap_or_default();
    t.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

pub fn add(e: &Event) {
    let _ = std::fs::create_dir_all(data_dir());
    let mut all = read();
    all.push(e.clone());
    if all.len() > 1200 {
        let from = all.len() - 800;
        let t: String = all[from..].iter().filter_map(|e| serde_json::to_string(e).ok()).map(|l| l + "\n").collect();
        let _ = crate::settings::write(&file(), &t);
        return;
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file()) {
        let _ = f.write_all((serde_json::to_string(e).unwrap_or_default() + "\n").as_bytes());
    }
}
