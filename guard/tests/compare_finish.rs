//! `agent-guard compare --finish`: past developer and debugger runs through the done-gate of two
//! builds, over made-up transcripts and throwaway repos. Linux only, as `compare` is.
#![cfg(target_os = "linux")]
#![expect(
    clippy::unwrap_used,
    reason = "integration-test helpers sit outside #[test] fns, so clippy treats them as production; a failed setup should fail the test"
)]
#[path = "common/unique.rs"]
mod unique;

use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, PoisonError};
use unique::unique;

/// A script written while another test forks can fail to exec (`ETXTBSY`), so one at a time.
static SPAWNS: Mutex<()> = Mutex::new(());

const GUARD: &str = env!("CARGO_BIN_EXE_agent-guard");

/// A scratch folder holding transcripts, stub builds, repos and the replay's `HOME`.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("agent-guard-finish-test-{}", unique()));
        std::fs::create_dir_all(dir.join("projects/p/s/subagents")).unwrap();
        Self(dir)
    }

    /// A finished `agent` run that last worked in `cwd` and ran `command` there.
    fn run_of(&self, name: &str, agent: &str, cwd: &Path, command: &str) {
        let stem = self.0.join("projects/p/s/subagents").join(name);
        let line = json!({"type": "assistant", "cwd": cwd, "message": {"content": [
            {"type": "tool_use", "id": "1", "name": "Bash", "input": {"command": command}},
        ]}});
        std::fs::write(stem.with_extension("jsonl"), format!("not json\n{line}\n")).unwrap();
        let meta = json!({"agentType": agent}).to_string();
        std::fs::write(stem.with_extension("meta.json"), meta).unwrap();
    }

    fn build(&self, name: &str, body: &str) -> String {
        let path = self.0.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path.display().to_string()
    }

    fn repo(&self, name: &str) -> PathBuf {
        let repo = self.0.join(name);
        std::fs::create_dir_all(repo.join("bin")).unwrap();
        git(&repo, &["init", "-q"]);
        let check = repo.join("bin/check");
        std::fs::write(&check, "#!/bin/sh\ntouch \"$(dirname \"$0\")/../ran\"\n").unwrap();
        std::fs::set_permissions(&check, std::fs::Permissions::from_mode(0o755)).unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "base"]);
        repo
    }

    fn compare(&self, old: &str, new: &str, flags: &[&str]) -> (i32, String, String) {
        let _one = SPAWNS.lock().unwrap_or_else(PoisonError::into_inner);
        let out = Command::new(GUARD)
            .args(["compare", old, new, "--finish"])
            .args(flags)
            .arg("projects")
            .current_dir(&self.0)
            .env("HOME", &self.0)
            .env("XDG_STATE_HOME", self.0.join("state"))
            .output()
            .unwrap();
        assert!(
            !self.0.join("state/agent-guard").exists(),
            "a replay was logged"
        );
        (
            out.status.code().unwrap(),
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        )
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .env_remove("GIT_DIR")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8(out.stdout).unwrap()
}

/// The done-gate's refusal, in its own wording.
fn block(repos: &str) -> String {
    let reason = format!(
        "bin/check has not passed on the current tree of {repos}. Run `bin/check` there and fix."
    );
    format!("echo '{}'", json!({"decision": "block", "reason": reason}))
}

#[test]
fn a_run_whose_builds_name_different_repos_is_listed_with_both_answers() {
    let scratch = Scratch::new();
    scratch.run_of("agent-moved", "developer", &scratch.0, "ls");
    scratch.run_of("agent-kept", "debugger", &scratch.0, "ls");
    scratch.run_of("agent-freed", "developer", &scratch.0, "ls");
    let build = |name: &str, moved: &str, freed: &str| {
        let body = format!(
            "event=$(cat)\ncase $event in\n*agent-moved*) {} ;;\n*agent-kept*) {} ;;\n\
             *) {freed} ;;\nesac",
            block(moved),
            block("each of these: /r/a, /r/b"),
        );
        scratch.build(name, &body)
    };
    let old = build("old", "/r/a", &block("/r/c"));
    let new = build("new", "/r/b", "true");
    let (code, out, err) = scratch.compare(&old, &new, &[]);
    assert_eq!(code, 1, "{out}{err}");
    let runs = scratch.0.join("projects/p/s/subagents");
    let runs = runs.display();
    assert_eq!(
        out,
        format!(
            "block /r/a → block /r/b  {runs}/agent-moved.jsonl\n\
             block /r/c → allow  {runs}/agent-freed.jsonl\n\
             3 runs compared, 2 changed, 0 skipped (folder gone); failures: old 0, new 0\n"
        )
    );
}

#[test]
fn only_developer_and_debugger_runs_are_replayed_and_agent_narrows_them() {
    let scratch = Scratch::new();
    for (name, agent) in [
        ("agent-dev", "developer"),
        ("agent-bug", "debugger"),
        ("agent-read", "reviewer"),
    ] {
        scratch.run_of(name, agent, &scratch.0, "ls");
    }
    let old = scratch.build("old", "true");
    let new = scratch.build("new", &block("/r/a"));
    let (_, out, err) = scratch.compare(&old, &new, &[]);
    assert!(out.contains("2 runs compared, 2 changed"), "{out}{err}");
    assert!(!out.contains("agent-read"), "{out}");
    let (_, out, err) = scratch.compare(&old, &new, &["--agent", "debugger"]);
    assert!(out.contains("1 runs compared, 1 changed"), "{out}{err}");
    assert!(out.contains("agent-bug"), "{out}");
}

#[test]
fn a_run_whose_folder_is_gone_is_skipped_and_counted() {
    let scratch = Scratch::new();
    let gone = scratch.0.join("gone");
    scratch.run_of("agent-gone", "developer", &gone, "ls");
    let old = scratch.build("old", "true");
    let new = scratch.build("new", &block("/r/a"));
    let (code, out, err) = scratch.compare(&old, &new, &[]);
    assert_eq!(code, 2, "{out}{err}");
    assert!(err.contains("1 runs skipped"), "{err}");
    scratch.run_of("agent-here", "developer", &scratch.0, "ls");
    let (code, out, err) = scratch.compare(&old, &new, &[]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(
        out.contains("1 runs compared, 1 changed, 1 skipped (folder gone)"),
        "{out}"
    );
    assert!(!out.contains("agent-gone"), "{out}");
}

#[test]
fn a_replayed_finish_check_gets_the_first_stop_under_the_memory_cap() {
    let scratch = Scratch::new();
    scratch.run_of("agent-a", "developer", &scratch.0, "ls");
    let old = scratch.build("old", "true");
    let checks = format!(
        "[ \"$1\" = subagent-stop ] && [ \"$(ulimit -v)\" = 524288 ] &&\n\
         grep -q '\"stop_hook_active\":false' && {}",
        block("/r/capped")
    );
    let new = scratch.build("new", &checks);
    let (_, out, err) = scratch.compare(&old, &new, &[]);
    assert!(out.contains("allow → block /r/capped"), "{out}{err}");
}

#[test]
fn the_real_check_names_the_repo_and_leaves_its_work_tree_alone() {
    let scratch = Scratch::new();
    let repo = scratch.repo("repo");
    std::fs::write(repo.join("new.txt"), "uncommitted\n").unwrap();
    scratch.run_of("agent-a", "developer", &repo, "echo x > new.txt");
    let before = git(&repo, &["status", "--porcelain", "--ignored"]);
    let index = std::fs::read(repo.join(".git/index")).unwrap();
    let old = scratch.build("old", "true");
    let (code, out, err) = scratch.compare(&old, GUARD, &[]);
    assert_eq!(code, 1, "{out}{err}");
    let named = format!("allow → block {}  ", repo.canonicalize().unwrap().display());
    assert!(out.starts_with(&named), "{out}");
    assert_eq!(git(&repo, &["status", "--porcelain", "--ignored"]), before);
    assert_eq!(std::fs::read(repo.join(".git/index")).unwrap(), index);
    assert!(!repo.join("ran").exists(), "bin/check was run");
}

#[test]
fn a_flag_with_no_meaning_for_finish_checks_is_refused() {
    let scratch = Scratch::new();
    scratch.run_of("agent-a", "developer", &scratch.0, "ls");
    let old = scratch.build("old", "true");
    for (flags, says) in [
        (vec!["--plan", "none"], "--plan"),
        (vec!["--cwd", "."], "--cwd"),
        (vec!["--same", "x"], "--same"),
        (vec!["--full"], "--full"),
        (vec!["--agent", "reviewer"], "developer or debugger"),
    ] {
        let (code, out, err) = scratch.compare(&old, &old, &flags);
        assert_eq!((code, out.as_str()), (2, ""), "{flags:?}: {err}");
        let error = err.lines().next().unwrap_or_default();
        assert!(error.contains(says), "{flags:?}: {err}");
    }
}
