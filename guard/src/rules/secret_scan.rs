//! Secret scan: a `git commit` segment is scanned with ggshield over what it commits. The
//! staged content is scanned from the index (`ggshield secret scan pre-commit`), so a key
//! edited out of the working tree after `git add` is still caught; what is not staged yet
//! (files an earlier `git add` segment stages, `commit -a`, and the pathspecs of
//! `git commit [-o|-i] <paths>`) is scanned from disk with `ggshield secret scan path`. Only a
//! reported secret denies; a missing binary, key, timeout or any scanner error allows and
//! logs a warning, so a network blip never stalls an unattended run.
//!
//! The key is `GITGUARDIAN_API_KEY`, else the content of the file `AGENT_GUARD_KEY_FILE` names,
//! else `op read $AGENT_GUARD_OP_REF` (the module puts the path and the reference in Claude's
//! settings `env`). A bad key file is logged and the reference is still tried. The binaries are overridable
//! (`AGENT_GUARD_GGSHIELD`, `AGENT_GUARD_OP`) and the timeouts too
//! (`AGENT_GUARD_SCAN_TIMEOUT_MS`, `AGENT_GUARD_OP_TIMEOUT_MS`), so tests need no network.
//! `AGENT_GUARD_SCAN_TIMEOUT_MS` is one budget shared by `op read` and every scan, so the hook
//! finishes inside its own timeout however the time is spent.
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::call::Call;
use crate::log;
use crate::normalise::{join_dir, short_flag, Segment};
use crate::verdict::Verdict;

use super::git::{git, verb_and_args};

const OUTPUT_LIMIT: usize = 1500;

/// `git commit` flags whose value is the next word.
const COMMIT_VALUE_FLAGS: &[&str] = &[
    "--message",
    "--file",
    "--reuse-message",
    "--reedit-message",
    "--author",
    "--date",
    "--template",
    "--cleanup",
    "--fixup",
    "--squash",
    "--trailer",
];

pub fn check(call: &Call) -> Option<Verdict> {
    let segments = call.segments();
    let (idx, commit) = segments.iter().enumerate().find(|(_, s)| is_commit(s))?;
    let top = commit.repo_root()?;

    let staged = git(
        &top,
        &["diff", "--cached", "--name-only", "--diff-filter=d"],
    )
    .is_some_and(|out| !out.is_empty());
    let mut files: Vec<String> = Vec::new();
    if commits_all(commit) {
        files.extend(listing(&top, &["-m"], None));
    }
    for seg in &segments[..idx] {
        files.extend(staged_by(&top, seg));
    }
    for path in commit_pathspecs(commit) {
        let abs = join_dir(&commit.dir, &path);
        files.extend(listing(
            &top,
            &["-m", "-o", "--exclude-standard"],
            abs.to_str(),
        ));
    }
    files.sort();
    files.dedup();
    files.retain(|f| top.join(f).is_file());
    if !staged && files.is_empty() {
        return None;
    }

    let deadline = Instant::now() + millis("AGENT_GUARD_SCAN_TIMEOUT_MS", 40_000);
    let key = api_key(deadline)?;
    if staged {
        if let Some(verdict) = scan(&top, &key, &["pre-commit"], deadline) {
            return Some(verdict);
        }
    }
    if files.is_empty() {
        return None;
    }
    let mut args = vec!["path", "--recursive", "--yes"];
    args.extend(files.iter().map(String::as_str));
    scan(&top, &key, &args, deadline)
}

fn is_commit(seg: &Segment) -> bool {
    seg.argv.first().map(String::as_str) == Some("git")
        && verb_and_args(&seg.argv[1..]).is_some_and(|(verb, _)| verb == "commit")
}

fn commits_all(seg: &Segment) -> bool {
    let Some((_, args)) = verb_and_args(&seg.argv[1..]) else {
        return false;
    };
    args.iter().any(|a| *a == "--all" || short_flag(a, 'a'))
}

/// The positional pathspecs of `git commit`: what is left once flags and their values go.
fn commit_pathspecs(seg: &Segment) -> Vec<String> {
    let Some((_, args)) = verb_and_args(&seg.argv[1..]) else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--" {
            paths.extend(args.by_ref().map(String::from));
        } else if COMMIT_VALUE_FLAGS.contains(&arg) || cluster_wants_value(arg) {
            args.next();
        } else if !arg.starts_with('-') {
            paths.push(arg.to_string());
        }
    }
    paths
}

/// A short-flag cluster whose value is the next word: the first value-taking letter ends the
/// cluster, and it only reaches for the next word when nothing is attached after it
/// (`-am msg` does; `-mfirst` does not).
fn cluster_wants_value(arg: &str) -> bool {
    let Some(cluster) = arg.strip_prefix('-').filter(|c| !c.starts_with('-')) else {
        return false;
    };
    cluster
        .char_indices()
        .find(|(_, c)| matches!(c, 'm' | 'F' | 'C' | 'c' | 't'))
        .is_some_and(|(i, _)| i == cluster.len() - 1)
}

/// Files, relative to the toplevel, that a `git add` segment is about to stage.
fn staged_by(top: &Path, seg: &Segment) -> Vec<String> {
    if seg.argv.first().map(String::as_str) != Some("git") {
        return Vec::new();
    }
    let Some(("add", args)) = verb_and_args(&seg.argv[1..]) else {
        return Vec::new();
    };
    let (flags, paths): (Vec<&str>, Vec<&str>) = args.iter().partition(|a| a.starts_with('-'));
    let everything = flags
        .iter()
        .any(|f| matches!(*f, "-A" | "--all" | "-u" | "--update"));
    if paths.is_empty() {
        return if everything {
            listing(top, &["-m", "-o", "--exclude-standard"], None)
        } else {
            Vec::new()
        };
    }
    paths
        .iter()
        .flat_map(|p| {
            let abs = join_dir(&seg.dir, p);
            listing(top, &["-m", "-o", "--exclude-standard"], abs.to_str())
        })
        .collect()
}

fn listing(top: &Path, flags: &[&str], pathspec: Option<&str>) -> Vec<String> {
    let mut args = vec!["ls-files"];
    args.extend(flags);
    if let Some(p) = pathspec {
        args.extend(["--", p]);
    }
    git(top, &args)
        .map(|out| out.lines().map(String::from).collect())
        .unwrap_or_default()
}

fn scan(top: &Path, key: &str, args: &[&str], deadline: Instant) -> Option<Verdict> {
    let bin = env_or("AGENT_GUARD_GGSHIELD", "ggshield");
    let mut cmd = Command::new(&bin);
    cmd.args(["secret", "scan"])
        .args(args)
        .current_dir(top)
        .env("GITGUARDIAN_API_KEY", key);
    match run(&mut cmd, deadline) {
        Ok((1, output)) => Some(
            Verdict::deny(
                "secret-scan",
                format!(
                    "ggshield found a secret in what this commit contains. Remove it (use an env \
                     var or a 1Password reference), unstage the file, and commit again.\n{}",
                    truncate(&output)
                ),
            )
            .without_user_override(),
        ),
        Ok((0, _)) => None,
        Ok((code, _)) => {
            log::warn_coded(
                "secret-scan-failed",
                &format!("secret-scan: ggshield exited {code}; commit allowed"),
            );
            None
        }
        Err(e) => {
            log::warn_coded(
                "secret-scan-failed",
                &format!("secret-scan: {bin}: {e}; commit allowed"),
            );
            None
        }
    }
}

fn api_key(deadline: Instant) -> Option<String> {
    if let Some(key) = non_empty_env("GITGUARDIAN_API_KEY") {
        return Some(key);
    }
    let reference = non_empty_env("AGENT_GUARD_OP_REF");
    if let Some(path) = non_empty_env("AGENT_GUARD_KEY_FILE") {
        match read_key_file(&path) {
            Ok(key) => return Some(key),
            Err(cause) => {
                let next = match reference {
                    Some(_) => "trying the op reference",
                    None => "commit not scanned",
                };
                log::warn_coded(
                    "secret-scan-key-file",
                    &format!("secret-scan: key file {path}: {cause}; {next}"),
                );
                // The line above already says the commit goes unscanned.
                reference.as_ref()?;
            }
        }
    }
    let Some(reference) = reference else {
        log::warn_coded("secret-scan-no-key", "secret-scan: no GITGUARDIAN_API_KEY, key file or op reference configured; commit not scanned");
        return None;
    };
    let mut cmd = Command::new(env_or("AGENT_GUARD_OP", "op"));
    cmd.args(["read", &reference]);
    let op_deadline = deadline.min(Instant::now() + millis("AGENT_GUARD_OP_TIMEOUT_MS", 5_000));
    match run(&mut cmd, op_deadline) {
        Ok((0, out)) if !out.trim().is_empty() => Some(out.trim().to_string()),
        Ok((code, _)) => {
            log::warn_coded(
                "secret-scan-failed",
                &format!("secret-scan: `op read` exited {code}; commit not scanned"),
            );
            None
        }
        Err(e) => {
            log::warn_coded(
                "secret-scan-failed",
                &format!("secret-scan: `op read`: {e}; commit not scanned"),
            );
            None
        }
    }
}

fn read_key_file(path: &str) -> Result<String, String> {
    let content = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    match content.trim() {
        "" => Err("is empty".to_string()),
        key => Ok(key.to_string()),
    }
}

fn non_empty_env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn env_or(name: &str, default: &str) -> String {
    non_empty_env(name).unwrap_or_else(|| default.to_string())
}

fn millis(name: &str, default: u64) -> Duration {
    Duration::from_millis(
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default),
    )
}

fn truncate(output: &str) -> String {
    let text = output.trim();
    match text.char_indices().nth(OUTPUT_LIMIT) {
        Some((i, _)) => format!("{}…", &text[..i]),
        None => text.to_string(),
    }
}

/// Runs `cmd` to completion or kills it at `deadline`; returns the exit code and stdout.
fn run(cmd: &mut Command, deadline: Instant) -> Result<(i32, String), String> {
    if Instant::now() >= deadline {
        return Err("no time left in the scan budget".to_string());
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut stdout = child.stdout.take().ok_or("no stdout")?;
    let reader = std::thread::spawn(move || {
        let mut buf = String::new();
        let _ = stdout.read_to_string(&mut buf);
        buf
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                // No measured time: `agent-log` counts identical messages as one row.
                return Err("timed out".to_string());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let output = reader.join().unwrap_or_default();
    // A signal-killed process has no code; treat it as an error, not a finding.
    Ok((status.code().unwrap_or(-1), output))
}
