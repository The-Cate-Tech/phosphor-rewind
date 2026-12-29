// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! What changed inside a settings file, in lines.

use similar::{ChangeTag, TextDiff};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Same,
    Old,
    New,
    /// Lines left out here.
    Gap,
}

/// `None`: not text, or too big to be worth reading.
pub fn lines(old: &[u8], new: &[u8]) -> Option<Vec<(Mark, String)>> {
    const MOST: usize = 2 << 20;
    if old.len() > MOST || new.len() > MOST || old.contains(&0) || new.contains(&0) {
        return None;
    }
    let (o, n) = (String::from_utf8_lossy(old), String::from_utf8_lossy(new));
    let d = TextDiff::configure().timeout(std::time::Duration::from_secs(2)).diff_lines(o.as_ref(), n.as_ref());
    let mut out = vec![];
    for (i, g) in d.grouped_ops(3).iter().enumerate() {
        if i > 0 || g.first().is_some_and(|x| x.old_range().start > 0) {
            out.push((Mark::Gap, String::new()));
        }
        for op in g {
            for c in d.iter_changes(op) {
                let m = match c.tag() {
                    ChangeTag::Equal => Mark::Same,
                    ChangeTag::Delete => Mark::Old,
                    ChangeTag::Insert => Mark::New,
                };
                out.push((m, crate::text::tame(c.value().trim_end_matches(['\n', '\r']))));
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_what_changed() {
        let d = lines(b"a\nb\nc\n", b"a\nB\nc\n").unwrap();
        assert_eq!(d.iter().map(|x| x.0).collect::<Vec<_>>(), [Mark::Same, Mark::Old, Mark::New, Mark::Same]);
        assert!(lines(b"\0", b"a").is_none());
        assert!(lines(b"a", b"a").unwrap().is_empty());
    }
}
