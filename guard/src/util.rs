//! Helpers shared by the hook subcommands.
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use crate::log;

/// Hook JSON from stdin; logs and returns none when it cannot be read, so the caller allows.
pub fn read_stdin() -> Option<String> {
    let mut input = String::new();
    match std::io::stdin().read_to_string(&mut input) {
        Ok(_) => Some(input),
        Err(e) => {
            log::error(&format!("cannot read stdin: {e}"));
            None
        }
    }
}

/// Trimmed stdout of `git -C dir args`; none when git fails to run or exits nonzero.
pub fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Kills `child`, which leads its own process group, with all it started, and reaps it.
pub fn kill_group(child: &mut Child) {
    let _ = Command::new("/bin/sh")
        .args(["-c", &format!("kill -s KILL -- -{}", child.id())])
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();
}
