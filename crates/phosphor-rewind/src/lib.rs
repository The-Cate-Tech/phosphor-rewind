// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! What the window and the terminal share.

pub mod backup;
pub mod bus;
pub mod connector;
pub mod demo;
pub mod log;
pub mod restic;
pub mod runner;
pub mod schedule;
pub mod secret;
pub mod selftest;
pub mod settings;
pub mod timeline;

pub const APP_ID: &str = "io.github.the_cate_tech.PhosphorRewind";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BYLINE: &str = "By Dennis Godowsky, a.k.a. Cate-Tech";
pub const HOME_PAGE: &str = "https://github.com/The-Cate-Tech/phosphor-rewind";
