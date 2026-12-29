//! `agent-guard compare` with shell scripts standing in for the two builds. macOS refuses
//! `ulimit -v`, so Linux only.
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

/// Judges by the event on stdin: `$1` is the verdict for `rm` commands, the rest is allowed.
fn guard(on_rm: &str) -> String {
    format!("if grep -q '\"command\":\"rm '; then {on_rm}; fi")
}

fn verdict(decision: &str, rule: &str, block: &str) -> String {
    let out = json!({"hookSpecificOutput": {
        "permissionDecision": decision,
        "permissionDecisionReason": format!("no [agent-guard {rule}: block {block}; advice]"),
    }});
    format!("echo '{out}'")
}

/// A transcript that ran `commands`, among lines that run nothing.
fn transcript(commands: &[&str]) -> String {
    let mut transcript = String::from("not json\n");
    for command in commands {
        let line = json!({"type": "assistant", "message": {"content": [
            {"type": "text", "text": "Bash"},
            {"type": "tool_use", "name": "Bash", "input": {"command": command}},
        ]}});
        transcript.push_str(&format!("{line}\n"));
    }
    transcript
}

/// Compares two fake builds over a transcript holding `commands`.
fn compare(name: &str, old: &str, new: &str, commands: &[&str]) -> (i32, String) {
    compare_beside(name, old, new, commands, &[], None)
}

/// `compare`, with `live` as the body of the `planner` found on its PATH.
fn compare_beside(
    name: &str,
    old: &str,
    new: &str,
    commands: &[&str],
    flags: &[&str],
    live: Option<&str>,
) -> (i32, String) {
    let _one = SPAWNS.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = std::env::temp_dir().join(format!("agent-guard-compare-test-{name}-{}", unique()));
    let projects = dir.join("projects/p/subagents");
    std::fs::create_dir_all(&projects).unwrap();
    std::fs::write(projects.join("a.jsonl"), transcript(commands)).unwrap();
    let build = |file: &str, body: &str| -> PathBuf {
        let path = dir.join(file);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    };
    let mut replay = Command::new(env!("CARGO_BIN_EXE_agent-guard"));
    if let Some(body) = live {
        let body = body.replace("$DIR", &dir.display().to_string());
        build("planner", &body);
        let host = std::env::var_os("PATH").unwrap_or_default();
        let path = std::iter::once(dir.clone()).chain(std::env::split_paths(&host));
        replay.env("PATH", std::env::join_paths(path).unwrap());
    }
    let out = replay
        .arg("compare")
        .args([build("old", old), build("new", new)])
        .arg("--cwd")
        .arg(&dir)
        .args(flags)
        .arg(dir.join("projects"))
        .output()
        .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8(out.stdout).unwrap(),
    )
}

#[test]
fn the_same_verdict_under_another_block_id_is_no_change() {
    let old = guard(&verdict("deny", "git", "aaa"));
    let new = guard(&verdict("deny", "git", "bbb"));
    let (code, out) = compare("same", &old, &new, &["rm a", "ls"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("2 commands compared, 0 changed"), "{out}");
}

#[test]
fn a_changed_verdict_is_listed_once_however_often_the_command_ran() {
    let old = guard(&verdict("ask", "git", "a"));
    let new = guard(&verdict("deny", "repo:1", "a"));
    let (code, out) = compare("changed", &old, &new, &["rm a\nls", "ls", "rm a\nls"]);
    assert_eq!(code, 1, "{out}");
    // JSON escapes the newline, which the fake guard's match doesn't care about.
    let line = "ask git → deny repo:1  rm a\\nls";
    assert_eq!(out.matches(line).count(), 1, "{out}");
    assert!(out.contains("2 commands compared, 1 changed"), "{out}");
}

#[test]
fn a_hanging_or_dying_build_is_a_failure() {
    let (old, new) = (guard("sleep 60"), guard("exit 3"));
    let (code, out) = compare("hang", &old, &new, &["rm a", "ls"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("timeout → crash  rm a"), "{out}");
    assert!(out.contains("failures: old 1, new 1"), "{out}");
}

#[test]
fn builds_that_both_fail_on_everything_compare_nothing() {
    let (code, out) = compare("dead", "exit 3", "exit 3", &["ls"]);
    assert_eq!(code, 2, "{out}");
    assert!(out.contains("failures: old 1, new 1"), "{out}");
}

#[test]
fn one_build_that_fails_on_everything_compares_nothing() {
    let (code, out) = compare("half", "true", "exit 3", &["rm a", "ls"]);
    assert_eq!(code, 2, "{out}");
    assert!(out.contains("allow → crash  ls"), "{out}");
}

#[test]
fn each_build_runs_under_the_memory_cap() {
    let capped = format!(
        "if [ \"$(ulimit -v)\" = 524288 ]; then {}; fi",
        verdict("ask", "capped", "a")
    );
    let (code, out) = compare("cap", "true", &capped, &["ls"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("allow → ask capped  ls"), "{out}");
}

#[test]
fn a_replayed_build_asks_a_planner_with_no_plans_never_the_live_one() {
    let old = "";
    let empty = r#"{"schema":"local-gate.v1","plans":[]}"#;
    let new = format!(
        "[ \"$(planner gate)\" = '{empty}' ] || {}",
        verdict("deny", "planner-gate", "a")
    );
    let live = "echo live";
    let (code, out) = compare_beside("planner", old, &new, &["rm a"], &[], Some(live));
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("1 commands compared, 0 changed"), "{out}");
}

#[test]
fn a_long_command_is_cut_at_160_characters_unless_full() {
    let long = format!("rm {}end", "x".repeat(200));
    let new = guard(&verdict("ask", "git", "a"));
    let (_, out) = compare("cut", "true", &new, &[&long]);
    let cut = format!("allow → ask git  {}…\n", &long[..160]);
    assert!(out.contains(&cut), "{out}");
    let (_, out) = compare_beside("full", "true", &new, &[&long], &["--full"], None);
    assert!(out.contains(&format!("allow → ask git  {long}\n")), "{out}");
}

#[test]
fn an_agents_replay_is_refused_what_the_main_session_is_asked() {
    let real = format!("exec '{}' \"$@\"", env!("CARGO_BIN_EXE_agent-guard"));
    let command = ["npx create-foo"];
    let (_, out) = compare_beside("asked", "true", &real, &command, &[], None);
    assert!(out.contains("allow → ask install-ephemeral  "), "{out}");
    let flags = ["--agent", "developer"];
    let (_, out) = compare_beside("refused", "true", &real, &command, &flags, None);
    assert!(out.contains("allow → deny install-ephemeral  "), "{out}");
}

/// Two repos on a branch, for replays through the real guard, which is also the scratch `HOME`.
struct Repos(PathBuf);

impl Repos {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("agent-guard-compare-repos-{}", unique()));
        for name in ["a", "b"] {
            let repo = dir.join(name);
            std::fs::create_dir_all(repo.join(".claude")).unwrap();
            git(&repo, &["init", "-b", "feat/x"]);
            git(&repo, &["commit", "--allow-empty", "-m", "init"]);
            let rule = format!(
                "[[rule]]\npattern = \"^make {name}$\"\ndecision = \"deny\"\nreason = \"no\"\n"
            );
            std::fs::write(repo.join(".claude/agent-guard.toml"), rule).unwrap();
        }
        Self(dir)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).display().to_string()
    }

    /// The real guard compared with itself over `commands`.
    fn compare(&self, flags: &[&str], commands: &[&str]) -> (i32, String, String) {
        let _one = SPAWNS.lock().unwrap_or_else(PoisonError::into_inner);
        let transcript_file = self.0.join("a.jsonl");
        std::fs::write(&transcript_file, transcript(commands)).unwrap();
        let guard = env!("CARGO_BIN_EXE_agent-guard");
        let out = Command::new(guard)
            .args(["compare", guard, guard])
            .args(flags)
            .arg(transcript_file)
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

impl Drop for Repos {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .env_remove("GIT_DIR")
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

#[test]
fn only_a_pending_plan_refuses_a_push_of_the_current_branch() {
    let repos = Repos::new();
    let a = repos.path("a");
    let replay = |plans: &[&str]| {
        let mut flags = vec!["--cwd", &a];
        flags.extend(plans.iter().flat_map(|plan| ["--plan", plan]));
        repos.compare(&flags, &["git push"])
    };
    for passes in ["approved", "none"] {
        let (code, out, err) = replay(&[passes, "pending"]);
        assert_eq!(code, 1, "{out}{err}");
        assert!(out.contains("allow → deny planner-gate  git push"), "{out}");
    }
    let (code, out, err) = replay(&["none", "approved"]);
    assert_eq!(code, 0, "{out}{err}");
    let (code, out, err) = replay(&[]);
    assert_eq!(code, 0, "{out}{err}");
}

#[test]
fn same_lists_a_push_that_gets_past_the_approval_and_not_a_refused_one() {
    let repos = Repos::new();
    let flags = [
        "--cwd",
        &repos.path("a"),
        "--plan",
        "approved",
        "--plan",
        "pending",
        "--same",
        "push",
    ];
    let commands = ["git push origin other", "git push origin feat/x", "ls"];
    let (code, out, err) = repos.compare(&flags, &commands);
    assert_eq!(code, 1, "{out}{err}");
    assert_eq!(
        out,
        "same allow  git push origin other\n\
         3 commands compared, 1 changed; failures: old 0, new 0\n"
    );
}

#[test]
fn two_cwds_give_each_side_its_own_repos_rules() {
    let repos = Repos::new();
    let (a, b) = (repos.path("a"), repos.path("b"));
    let (code, out, err) = repos.compare(&["--cwd", &a, "--cwd", &b], &["make a", "make b"]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(out.contains("deny repo:1 → allow  make a"), "{out}");
    assert!(out.contains("allow → deny repo:1  make b"), "{out}");
}

#[test]
fn a_flag_that_cannot_be_honoured_compares_nothing() {
    let repos = Repos::new();
    let (a, outside) = (repos.path("a"), repos.0.display().to_string());
    for (flags, says) in [
        (vec!["--cwd", &a, "--cwd", &a, "--cwd", &a], "--cwd"),
        (
            vec!["--plan", "none", "--plan", "none", "--plan", "none"],
            "--plan",
        ),
        (vec!["--plan", "draft"], "--plan"),
        (vec!["--cwd", &outside, "--plan", "pending"], "branch"),
        (vec!["--same", "("], "--same"),
    ] {
        let (code, out, err) = repos.compare(&flags, &["ls"]);
        assert_eq!((code, out.as_str()), (2, ""), "{flags:?}: {err}");
        let error = err.lines().next().unwrap_or_default();
        assert!(error.contains(says), "{flags:?}: {err}");
    }
}
