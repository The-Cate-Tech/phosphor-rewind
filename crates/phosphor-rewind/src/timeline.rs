// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Updates and saved points, in one line of time.

use rewind_core::etc::{around, compare, Diff, Point, Reason, State, Store};
use rewind_core::history::{self, Update};
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub enum Moment {
    Update(Update),
    Point(Point),
}

impl Moment {
    pub fn time(&self) -> u64 {
        match self {
            Moment::Update(u) => u.begin,
            Moment::Point(p) => p.time,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Timeline {
    pub updates: Vec<Update>,
    pub points: Vec<Point>,
}

impl Timeline {
    pub fn read(store: &Store) -> Result<Timeline, String> {
        Ok(Timeline { updates: history::read(Path::new(history::DATABASE))?, points: store.points() })
    }

    /// Newest first. Points that belong to an update are part of it, not a line of their own.
    pub fn moments(&self) -> Vec<Moment> {
        let mut out: Vec<Moment> = self.updates.iter().cloned().map(Moment::Update).collect();
        out.extend(self.points.iter().filter(|p| matches!(p.reason, Reason::ByHand | Reason::BeforeRestore)).cloned().map(Moment::Point));
        out.sort_by_key(|m| std::cmp::Reverse(m.time()));
        out
    }

    pub fn update(&self, id: i64) -> Option<&Update> {
        self.updates.iter().find(|u| u.id == id)
    }

    /// Which settings files an update changed, and the point from before it.
    pub fn settings_of(&self, u: &Update, store: &Store) -> Option<(Point, Point, Vec<Diff>)> {
        let (Some(b), Some(a)) = around(&self.points, u.begin, u.end) else { return None };
        let d = if a.state == b.state { vec![] } else { compare(&store.read(b, false).ok()?, &store.read(a, false).ok()?) };
        Some((b.clone(), a.clone(), d))
    }

    /// Between a point and now, as far as you may see it.
    pub fn since(p: &Point, store: &Store) -> Result<Vec<Diff>, String> {
        let then: State = store.read(p, false)?;
        Ok(compare(&then, &store.live()?))
    }
}

pub fn point_title(p: &Point) -> String {
    match (p.reason, p.note.is_empty()) {
        (Reason::BeforeUpdate, _) => "Before an update".into(),
        (Reason::AfterUpdate, _) => "After an update".into(),
        (_, false) => p.note.clone(),
        (Reason::ByHand, _) => "Settings saved by hand".into(),
        (Reason::BeforeRestore, _) => "Before a file was put back".into(),
    }
}
