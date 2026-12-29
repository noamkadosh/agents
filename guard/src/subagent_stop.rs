//! The SubagentStop hook, wired as a `Stop` hook in the developer and debugger definitions: a
//! subagent may finish only on a tree `bin/check` has stamped green, one it recorded as failing
//! only on a stale eval baseline (the main session's to refresh), or one with nothing to check.
//!
//! The tree hash is the recipe of `tree_hash()` in `tree-hash.sh` next to this crate, which
//! `bin/check` sources (a throwaway index seeded from HEAD, `git add -A`, `write-tree`); keep the
//! two the same. The gate only reads git and never runs `bin/check`, so it needs no trust list.
//! Anything that goes wrong allows and logs.
mod collect;
mod resolve;
mod transcript;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Deserialize;
use serde_json::json;

use crate::cap;
use crate::log;
use crate::normalise::toplevel;
use crate::post_tool_use::is_executable;
use crate::util::git;

use resolve::Written;

#[derive(Deserialize)]
struct Event {
    #[serde(default)]
    stop_hook_active: bool,
    #[serde(default)]
    cwd: Option<PathBuf>,
    #[serde(default)]
    agent_transcript_path: Option<PathBuf>,
}

pub fn run(input: &str) {
    let event: Event = match serde_json::from_str(input) {
        Ok(event) => event,
        Err(e) => {
            log::error_coded(
                "malformed-hook-input",
                &format!("malformed hook input: {e}"),
            );
            return;
        }
    };
    if event.stop_hook_active {
        return;
    }
    let Some(cwd) = event.cwd.or_else(|| std::env::current_dir().ok()) else {
        return;
    };
    let written = event
        .agent_transcript_path
        .as_deref()
        .map(|t| written_repos(t, &cwd))
        .unwrap_or_default();
    // Repos the agent wrote to that have a `bin/check` are gated. The cwd repo is gated only when
    // there is no such evidence, so an agent is not blocked on someone else's changes there.
    let mut roots = written.roots;
    if roots.is_empty() {
        if written.gone {
            log::warn_coded(
                "subagent-stop-worktree-gone",
                "subagent-stop: the worktree the agent wrote to is gone",
            );
            return;
        }
        roots.extend(toplevel(&cwd));
    }
    // All in one block: the retry always passes, so a repo left out would never be named.
    roots.retain(|root| is_ungreen(root));
    if !roots.is_empty() {
        let reason = block_reason(&roots);
        cap::answer(json!({ "decision": "block", "reason": reason }));
    }
}

/// Whether `root` has a `bin/check` and its tree is neither recorded by it nor the merge base's.
fn is_ungreen(root: &Path) -> bool {
    if !is_executable(&root.join("bin/check")) {
        return false;
    }
    let Some(tree) = tree_hash(root) else {
        log::warn_coded(
            "subagent-stop-no-tree",
            "subagent-stop: cannot compute the tree hash",
        );
        return false;
    };
    !is_recorded(root, &tree) && merge_base_tree(root).as_deref() != Some(tree.as_str())
}

fn block_reason(roots: &[PathBuf]) -> String {
    let names: Vec<String> = roots.iter().map(|r| r.display().to_string()).collect();
    let (each, there, all) = match names.len() {
        1 => ("", "there", "it has"),
        _ => ("each of these: ", "in each", "all have"),
    };
    format!(
        "bin/check has not passed on the current tree of {each}{}. Run `bin/check` {there} and \
        fix what fails. A run records the tree when it is green, or when a stale eval baseline, not \
        yours to edit, is all that fails; you may finish once {all} such a record. If your brief \
        leaves `bin/check` to the main session, you may finish by saying so.",
        names.join(", ")
    )
}

/// What the subagent wrote, by edit tools or the shell, from its transcript. An unreadable
/// transcript yields nothing, which the caller treats as "use the cwd".
fn written_repos(transcript: &Path, cwd: &Path) -> Written {
    let Ok(text) = std::fs::read_to_string(transcript) else {
        log::warn_coded(
            "subagent-stop-no-transcript",
            "subagent-stop: cannot read the agent transcript",
        );
        return Written::default();
    };
    let writes = collect::collect(&transcript::tool_uses(&text, cwd));
    resolve::written(&writes, cwd)
}

fn nearest_dir(path: &Path) -> Option<&Path> {
    path.ancestors().find(|p| p.is_dir())
}

/// A missing directory under the temp directory is a discarded throwaway repo, not lost work.
fn in_temp(dir: &Path) -> bool {
    let temp = std::env::temp_dir();
    dir.starts_with(&temp) || temp.canonicalize().is_ok_and(|real| dir.starts_with(real))
}

/// Whether `bin/check` recorded `tree`: stamped green, or eval-due.
fn is_recorded(root: &Path, tree: &str) -> bool {
    let Some(dir) = git(root, &["rev-parse", "--absolute-git-dir"]) else {
        return false;
    };
    ["check-green", "check-eval-due"].iter().any(|name| {
        std::fs::read_to_string(Path::new(dir.trim()).join(name))
            .is_ok_and(|record| record.trim() == tree)
    })
}

fn merge_base_tree(root: &Path) -> Option<String> {
    let base = git(root, &["merge-base", "origin/main", "HEAD"])?;
    let tree = git(root, &["rev-parse", &format!("{}^{{tree}}", base.trim())])?;
    Some(tree.trim().to_string())
}

fn tree_hash(root: &Path) -> Option<String> {
    let dir = std::env::temp_dir().join(format!(
        "agent-guard-index-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).ok()?;
    let index = dir.join("index");
    let run = |args: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .env("GIT_INDEX_FILE", &index)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
    };
    // Seeded from HEAD so tracked files that match an ignore rule stay in the tree.
    let seeded = if git(root, &["rev-parse", "-q", "--verify", "HEAD"]).is_some() {
        run(&["read-tree", "HEAD"]).map(|_| ())
    } else {
        Some(())
    };
    let hash = seeded
        .and_then(|_| run(&["add", "-A"]))
        .and_then(|_| run(&["write-tree"]))
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let _ = std::fs::remove_dir_all(&dir);
    hash
}
