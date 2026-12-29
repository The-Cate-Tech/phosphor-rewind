// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Words on a line: dates, wrapping, and a safe way to show what a log said.

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// `Dec 28, 5:12 PM`; the year only when it's another one.
pub fn when(t: u64) -> String {
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let local = |t: u64| unsafe {
        let (mut tm, t) = (std::mem::zeroed::<libc::tm>(), t as libc::time_t);
        libc::localtime_r(&t, &mut tm);
        tm
    };
    let d = local(t);
    let year = if d.tm_year == local(now()).tm_year { String::new() } else { format!(", {}", d.tm_year + 1900) };
    let h = d.tm_hour % 12;
    format!(
        "{} {}{year}, {}:{:02} {}",
        M[d.tm_mon.clamp(0, 11) as usize],
        d.tm_mday,
        if h == 0 { 12 } else { h },
        d.tm_min,
        if d.tm_hour < 12 { "AM" } else { "PM" }
    )
}

/// `Mon, Dec 28`, for headings in the timeline.
pub fn day(t: u64) -> String {
    const D: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let tm = unsafe {
        let (mut tm, t) = (std::mem::zeroed::<libc::tm>(), t as libc::time_t);
        libc::localtime_r(&t, &mut tm);
        tm
    };
    let w = when(t);
    format!("{}, {}", D[tm.tm_wday.clamp(0, 6) as usize], w.rsplit_once(", ").map_or(w.as_str(), |x| x.0))
}

/// `2026-12-28 17.12`: sorts well and is allowed in a file name everywhere.
pub fn stamp(t: u64) -> String {
    let tm = unsafe {
        let (mut tm, t) = (std::mem::zeroed::<libc::tm>(), t as libc::time_t);
        libc::localtime_r(&t, &mut tm);
        tm
    };
    format!("{:04}-{:02}-{:02} {:02}.{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min)
}

pub fn size(b: u64) -> String {
    let mut v = b as f64;
    for u in ["bytes", "KB", "MB", "GB"] {
        if v < 1000.0 {
            return if u == "bytes" || v >= 100.0 { format!("{v:.0} {u}") } else { format!("{v:.1} {u}") };
        }
        v /= 1000.0;
    }
    format!("{v:.1} TB")
}

/// `1 file`, `3 files`.
pub fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// A command as you would type it.
pub fn quoted(words: &[String]) -> String {
    let safe = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || "@%+=:,./_-~".contains(c));
    let q = |w: &String| if safe(w) { w.clone() } else { format!("'{}'", w.replace('\'', "'\\''")) };
    words.iter().map(q).collect::<Vec<_>>().join(" ")
}

pub fn wrap(text: &str, width: usize, indent: &str) -> String {
    let mut out = String::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for w in para.split_whitespace() {
            if !line.is_empty() && line.chars().count() + 1 + w.chars().count() > width.saturating_sub(indent.len()) {
                out.push_str(&format!("{indent}{line}\n"));
                line.clear();
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(w);
        }
        out.push_str(&format!("{indent}{line}\n"));
    }
    out
}

/// A log can hold codes that move the cursor or retitle the terminal. Show them, don't obey them.
pub fn tame(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c == '\t' {
                ' '
            } else if c.is_control() || ('\u{202a}'..='\u{202e}').contains(&c) || ('\u{2066}'..='\u{2069}').contains(&c) {
                '\u{fffd}'
            } else {
                c
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        assert_eq!(wrap("one two three", 9, "  "), "  one two\n  three\n");
        assert_eq!((size(999), size(1500), size(250_000_000)), ("999 bytes".into(), "1.5 KB".into(), "250 MB".into()));
        assert_eq!(quoted(&["a".into(), "it's".into()]), "a 'it'\\''s'");
        assert_eq!(tame("a\x1b[2Jb\u{202e}"), "a\u{fffd}[2Jb\u{fffd}");
    }
}
