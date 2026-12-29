// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Running other programs: English output, a fixed search path, a time limit.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const PATH: &str = "/usr/bin:/usr/sbin:/bin:/sbin";

#[derive(Clone, Debug, Default)]
pub struct Out {
    /// `None`: ended by a signal, or stopped for taking too long.
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

impl Out {
    pub fn ok(&self) -> bool {
        self.code == Some(0)
    }
    /// The last thing it said, which is usually the reason.
    pub fn reason(&self) -> String {
        let t = if self.err.trim().is_empty() { &self.out } else { &self.err };
        t.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("it stopped without saying why").to_string()
    }
}

pub fn run(argv: &[&str], limit: Duration) -> Result<Out, String> {
    let mut c = Command::new(argv[0]);
    c.args(&argv[1..]).env("LC_ALL", "C.UTF-8").env("LANGUAGE", "C").env("PATH", PATH);
    go(c, limit)
}

pub fn go(mut c: Command, limit: Duration) -> Result<Out, String> {
    let name = c.get_program().to_string_lossy().into_owned();
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child =
        c.spawn().map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { format!("{name} isn't installed") } else { format!("{name}: {e}") })?;
    fn soak(mut r: impl Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let mut b = vec![];
            let _ = r.read_to_end(&mut b);
            b
        })
    }
    let (o, e) = (soak(child.stdout.take().unwrap()), soak(child.stderr.take().unwrap()));
    let start = Instant::now();
    let code = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(s) => break s.code(),
            None if start.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{name} didn't answer in time"));
            }
            None => std::thread::sleep(Duration::from_millis(15)),
        }
    };
    let s = |h: std::thread::JoinHandle<Vec<u8>>| String::from_utf8_lossy(&h.join().unwrap_or_default()).into_owned();
    Ok(Out { code, out: s(o), err: s(e) })
}
