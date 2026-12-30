// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! What the window, the terminal and the root helper share: the update history, the
//! plan for undoing an update, and the saved copies of /etc. Nothing here asks for
//! permission or draws anything.

pub mod diff;
pub mod etc;
pub mod history;
pub mod journal;
pub mod keep;
pub mod run;
pub mod text;
pub mod undo;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Root's own folder. The saved copies are in it.
pub const STATE: &str = "/var/lib/phosphor-rewind";

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn sha(b: &[u8]) -> String {
    use sha2::Digest;
    hex(&sha2::Sha256::digest(b))
}
