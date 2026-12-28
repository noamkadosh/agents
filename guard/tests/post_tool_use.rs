//! After-edit hook: runs `bin/check-fast` in repos owned by a trusted GitHub owner.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration-test helpers sit outside #[test] fns, so clippy treats them as production; a failed setup should fail the test"
)]
#[expect(
    dead_code,
    reason = "helpers shared across test crates; not every crate uses all"
)]
mod common;
use common::{unique, Guard};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;

struct Repo {
    root: PathBuf,
}

impl Repo {
    fn new(origin: &str, script: Option<&str>) -> Self {
        let root = std::env::temp_dir().join(format!("agent-guard-ptu-{}", unique()));
        std::fs::create_dir_all(root.join("bin")).unwrap();
        for args in [vec!["init", "-q"], vec!["remote", "add", "origin", origin]] {
            assert!(Command::new("git")
                .args(&args)
                .current_dir(&root)
                .status()
                .unwrap()
                .success());
        }
        if let Some(body) = script {
            use std::os::unix::fs::PermissionsExt;
            let path = root.join("bin/check-fast");
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::fs::write(root.join("a.nix"), "{ }\n").unwrap();
        Self { root }
    }

    fn file(&self) -> String {
        self.root.join("a.nix").display().to_string()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn guard_trusting(owners: &str) -> (Guard, PathBuf) {
    let dir = std::env::temp_dir().join(format!("agent-guard-cfg-{}", unique()));
    std::fs::create_dir_all(dir.join("agent-guard")).unwrap();
    std::fs::write(dir.join("agent-guard/trusted-owners"), owners).unwrap();
    let guard = Guard::new().with_env("XDG_CONFIG_HOME", dir.to_str().unwrap());
    (guard, dir)
}

fn post(guard: &Guard, tool: &str, repo: &Repo, path: &str) -> common::Output {
    let event = json!({
        "tool_name": tool,
        "tool_input": { "file_path": path },
        "cwd": repo.root,
        "hook_event_name": "PostToolUse",
    });
    guard.run(&["post-tool-use"], &event.to_string())
}

fn body(out: &common::Output) -> Value {
    serde_json::from_str(&out.stdout).expect("block JSON")
}

const BROKEN: &str = "echo \"$1:3: not formatted by nixfmt\"; exit 1";

#[test]
fn trusted_owner_with_a_broken_file_blocks_with_file_and_line() {
    let repo = Repo::new("git@github.com:me/proj.git", Some(BROKEN));
    let (guard, _cfg) = guard_trusting("# owners\nme\n");
    let out = post(&guard, "Edit", &repo, &repo.file());
    let v = body(&out);
    assert_eq!(v["decision"], "block");
    assert!(v["reason"]
        .as_str()
        .unwrap()
        .contains("a.nix:3: not formatted"));
}

#[test]
fn every_edit_tool_and_remote_form_is_covered() {
    let (guard, _cfg) = guard_trusting("Me\n");
    for tool in ["Edit", "Write", "MultiEdit"] {
        for origin in [
            "https://github.com/me/proj",
            "ssh://git@github.com/me/proj.git",
        ] {
            let repo = Repo::new(origin, Some(BROKEN));
            let out = post(&guard, tool, &repo, &repo.file());
            assert_eq!(body(&out)["decision"], "block", "{tool} {origin}");
        }
    }
}

#[test]
fn clean_file_allows() {
    let repo = Repo::new("git@github.com:me/proj.git", Some("exit 0"));
    let (guard, _cfg) = guard_trusting("me\n");
    assert!(post(&guard, "Write", &repo, &repo.file()).is_allow());
}

#[test]
fn untrusted_owner_allows_without_running_the_script() {
    let repo = Repo::new("git@github.com:evil/proj.git", Some("touch ran; exit 1"));
    let (guard, _cfg) = guard_trusting("me\n");
    assert!(post(&guard, "Edit", &repo, &repo.file()).is_allow());
    assert!(!repo.root.join("ran").exists());
}

#[test]
fn missing_config_trusts_nobody() {
    let repo = Repo::new("git@github.com:me/proj.git", Some("touch ran; exit 1"));
    let guard = Guard::new().with_env("XDG_CONFIG_HOME", "/nonexistent");
    assert!(post(&guard, "Edit", &repo, &repo.file()).is_allow());
    assert!(!repo.root.join("ran").exists());
}

#[test]
fn non_github_remote_allows() {
    let repo = Repo::new("git@gitlab.com:me/proj.git", Some("touch ran; exit 1"));
    let (guard, _cfg) = guard_trusting("me\n");
    assert!(post(&guard, "Edit", &repo, &repo.file()).is_allow());
    assert!(!repo.root.join("ran").exists());
}

#[test]
fn no_contract_allows() {
    let repo = Repo::new("git@github.com:me/proj.git", None);
    let (guard, _cfg) = guard_trusting("me\n");
    assert!(post(&guard, "Edit", &repo, &repo.file()).is_allow());
}

#[test]
fn non_executable_contract_allows() {
    let repo = Repo::new("git@github.com:me/proj.git", Some(BROKEN));
    std::fs::set_permissions(
        repo.root.join("bin/check-fast"),
        std::os::unix::fs::PermissionsExt::from_mode(0o644),
    )
    .unwrap();
    let (guard, _cfg) = guard_trusting("me\n");
    assert!(post(&guard, "Edit", &repo, &repo.file()).is_allow());
}

#[test]
fn other_tools_are_ignored() {
    let repo = Repo::new("git@github.com:me/proj.git", Some("touch ran; exit 1"));
    let (guard, _cfg) = guard_trusting("me\n");
    for tool in ["Bash", "Read", "NotebookEdit"] {
        assert!(post(&guard, tool, &repo, &repo.file()).is_allow(), "{tool}");
    }
    assert!(!repo.root.join("ran").exists());
}

#[test]
fn a_hang_times_out_allows_and_logs() {
    let repo = Repo::new("git@github.com:me/proj.git", Some("sleep 30"));
    let (guard, _cfg) = guard_trusting("me\n");
    let guard = guard.with_env("AGENT_GUARD_CHECK_TIMEOUT_MS", "300");
    let started = std::time::Instant::now();
    assert!(post(&guard, "Edit", &repo, &repo.file()).is_allow());
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
    let log = guard.log();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0]["kind"], "warn");
    assert!(log[0]["message"].as_str().unwrap().contains("timed out"));
    assert_eq!(log[0]["code"], "check-fast-timed-out");
}

#[test]
fn a_script_that_does_not_run_to_an_exit_code_is_logged_by_cause() {
    for (script, code) in [
        ("#!/nonexistent/sh\n", "check-fast-not-started"),
        ("#!/bin/sh\nkill -KILL $$\n", "check-fast-killed"),
    ] {
        let repo = Repo::new("git@github.com:me/proj.git", Some("exit 0"));
        std::fs::write(repo.root.join("bin/check-fast"), script).unwrap();
        let (guard, _cfg) = guard_trusting("me\n");
        assert!(post(&guard, "Edit", &repo, &repo.file()).is_allow());
        let log = guard.log();
        assert_eq!(log.len(), 1, "{log:?}");
        assert_eq!(log[0]["code"], code);
    }
}

#[test]
fn malformed_input_allows_and_logs() {
    let guard = Guard::new();
    assert!(guard.run(&["post-tool-use"], "nope").is_allow());
    assert_eq!(guard.log()[0]["kind"], "error");
    assert_eq!(guard.log()[0]["code"], "malformed-hook-input");
}
