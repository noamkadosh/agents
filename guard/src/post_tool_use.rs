//! The PostToolUse hook: after an Edit, Write or MultiEdit it runs the repo's `bin/check-fast`
//! on the edited file and hands findings back to the agent as a block decision (the edit stands).
//!
//! It runs a repo script, so it only does so for a repo whose `origin` is a GitHub remote owned
//! by someone in `$XDG_CONFIG_HOME/agent-guard/trusted-owners` (one owner per line, `#`
//! comments). That file is written by home-manager; nothing inside a repo can grant trust.
//! Anything that goes wrong, a stalled script included, allows and logs.
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::call::Call;
use crate::cap;
use crate::log;
use crate::util::git;

const MAX_REASON_BYTES: usize = 4000;

pub fn run(input: &str) {
    let call = match Call::parse(input) {
        Ok(call) => call,
        Err(e) => {
            log::error_coded(
                "malformed-hook-input",
                &format!("malformed hook input: {e}"),
            );
            return;
        }
    };
    if !matches!(call.tool_name.as_str(), "Edit" | "Write" | "MultiEdit") {
        return;
    }
    let Some(file) = call.input_str("file_path").map(PathBuf::from) else {
        return;
    };
    let file = if file.is_absolute() {
        file
    } else {
        call.cwd.join(file)
    };
    let Some(root) = repo_root(&file) else { return };
    let script = root.join("bin/check-fast");
    if !is_executable(&script) || !trusted(&root) {
        return;
    }
    let timeout = Duration::from_millis(
        std::env::var("AGENT_GUARD_CHECK_TIMEOUT_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(20_000),
    );
    match check(&script, &root, &file, timeout) {
        Ok((0, _)) => {}
        Ok((_, output)) => {
            let reason = format!(
                "bin/check-fast reported problems in {}:\n{}",
                file.display(),
                clip(output.trim())
            );
            cap::answer(json!({ "decision": "block", "reason": reason }));
        }
        Err((code, cause)) => {
            log::warn_coded(code, &format!("post-tool-use: bin/check-fast {cause}"))
        }
    }
}

pub(crate) fn repo_root(file: &Path) -> Option<PathBuf> {
    let mut dir = file.parent()?;
    while !dir.is_dir() {
        dir = dir.parent()?;
    }
    let out = git(dir, &["rev-parse", "--show-toplevel"])?;
    Some(PathBuf::from(out.trim()))
}

pub(crate) fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn trusted(root: &Path) -> bool {
    let Some(url) = git(root, &["remote", "get-url", "origin"]) else {
        return false;
    };
    let Some(owner) = github_owner(url.trim()) else {
        return false;
    };
    let Some(config) = config_dir() else {
        return false;
    };
    std::fs::read_to_string(config.join("agent-guard/trusted-owners"))
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .any(|l| l.eq_ignore_ascii_case(&owner))
}

fn config_dir() -> Option<PathBuf> {
    match std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        Some(dir) => Some(PathBuf::from(dir)),
        None => Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")),
    }
}

/// The owner of a `github.com` remote in scp, `ssh://` or `https://` form; none for any other host.
fn github_owner(url: &str) -> Option<String> {
    let rest = if let Some(r) = url.strip_prefix("git@github.com:") {
        r
    } else {
        let r = url.split_once("://")?.1;
        let (host, path) = r.split_once('/')?;
        if host.rsplit('@').next()? != "github.com" {
            return None;
        }
        path
    };
    let (owner, repo) = rest.split_once('/')?;
    (!owner.is_empty() && !repo.is_empty()).then(|| owner.to_string())
}

/// Runs the script until `timeout`; returns its exit code and stdout, or stderr when stdout is empty.
fn check(
    script: &Path,
    root: &Path,
    file: &Path,
    timeout: Duration,
) -> Result<(i32, String), (&'static str, String)> {
    use std::os::unix::process::CommandExt;
    let failed = |cause: &str| ("check-fast-failed", cause.to_string());
    // Its own process group, so a timeout reaches everything the script started (a nix build).
    let mut child = Command::new(script)
        .arg(file)
        .process_group(0)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| ("check-fast-not-started", format!("did not start: {e}")))?;
    let drain = |mut pipe: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut buf = String::new();
            let _ = pipe.read_to_string(&mut buf);
            buf
        })
    };
    let out = drain(Box::new(
        child.stdout.take().ok_or_else(|| failed("no stdout"))?,
    ));
    let err = drain(Box::new(
        child.stderr.take().ok_or_else(|| failed("no stderr"))?,
    ));
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = Command::new("kill")
                    .args(["-KILL", "--", &format!("-{}", child.id())])
                    .stderr(Stdio::null())
                    .status();
                let _ = child.kill();
                let _ = child.wait();
                let cause = format!("timed out after {}ms", timeout.as_millis());
                return Err(("check-fast-timed-out", cause));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(failed(&e.to_string())),
        }
    };
    let (out, err) = (
        out.join().unwrap_or_default(),
        err.join().unwrap_or_default(),
    );
    // A signal-killed script has no code; that is an error, not a finding.
    let Some(code) = status.code() else {
        return Err(("check-fast-killed", "was killed by a signal".to_string()));
    };
    Ok((code, if out.trim().is_empty() { err } else { out }))
}

fn clip(text: &str) -> String {
    if text.len() <= MAX_REASON_BYTES {
        return text.to_string();
    }
    let mut end = MAX_REASON_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n…", &text[..end])
}

#[cfg(test)]
mod tests {
    use super::github_owner;

    #[test]
    fn owner_from_each_github_remote_form() {
        for url in [
            "git@github.com:me/r.git",
            "https://github.com/me/r",
            "https://tok@github.com/me/r.git",
            "ssh://git@github.com/me/r.git",
        ] {
            assert_eq!(github_owner(url).as_deref(), Some("me"), "{url}");
        }
        for url in [
            "git@gitlab.com:me/r",
            "https://github.com.evil.io/me/r",
            "/srv/repo",
            "",
        ] {
            assert_eq!(github_owner(url), None, "{url}");
        }
    }
}
