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
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .env_remove("GIT_DIR")
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

/// A linked worktree (commits in a root checkout are refused by another rule) and a stub
/// scanner that records its arguments and exits with the code in `exit_code`.
struct Fixture {
    base: PathBuf,
    worktree: PathBuf,
}

impl Fixture {
    fn new(scanner_body: &str) -> Self {
        let base = std::env::temp_dir().join(format!("agent-guard-scan-{}", unique()));
        let root = base.join("root");
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-b", "main"]);
        git(&root, &["commit", "--allow-empty", "-m", "init"]);
        let worktree = base.join("wt");
        git(
            &root,
            &[
                "worktree",
                "add",
                "-b",
                "feat/x",
                worktree.to_str().unwrap(),
            ],
        );
        let fixture = Self { base, worktree };
        fixture.stub("ggshield", scanner_body);
        fixture
    }

    fn stub(&self, name: &str, body: &str) -> PathBuf {
        let path = self.base.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn path(&self, name: &str) -> String {
        self.base.join(name).to_str().unwrap().to_string()
    }

    fn write(&self, file: &str) {
        std::fs::write(self.worktree.join(file), "content").unwrap();
    }

    /// What the stub scanner was called with, one invocation per line.
    fn calls(&self) -> String {
        std::fs::read_to_string(self.base.join("calls")).unwrap_or_default()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn recorder(f: &str, exit: i32) -> String {
    format!("echo \"$@\" >> \"$(dirname \"$0\")/calls\"\n{f}\nexit {exit}")
}

fn guard(f: &Fixture) -> Guard {
    Guard::new()
        .with_env("AGENT_GUARD_GGSHIELD", &f.path("ggshield"))
        .with_env("GITGUARDIAN_API_KEY", "test-key")
}

fn run(g: &Guard, f: &Fixture, command: &str) -> common::Output {
    let event = json!({
        "tool_name": "Bash",
        "tool_input": {"command": command},
        "cwd": f.worktree,
        "session_id": "s",
    });
    g.run(&["pre-tool-use"], &event.to_string())
}

fn warns(g: &Guard) -> Vec<String> {
    g.log()
        .iter()
        .filter(|e| e["kind"] == "warn")
        .map(|e| e["message"].as_str().unwrap().to_string())
        .collect()
}

fn codes(g: &Guard) -> Vec<String> {
    g.log()
        .iter()
        .filter(|e| e["kind"] == "warn")
        .map(|e| e["code"].as_str().unwrap_or("none").to_string())
        .collect()
}

#[test]
fn a_reported_secret_denies_the_commit() {
    let f = Fixture::new(&recorder("echo 'Secrets detected: GitHub Token'", 1));
    let g = guard(&f);
    f.write("a.txt");
    git(&f.worktree, &["add", "a.txt"]);
    let out = run(&g, &f, "git commit -m x");
    assert_eq!(out.decision().as_deref(), Some("deny"));
    assert!(out.reason().contains("secret-scan"), "{}", out.reason());
    assert!(
        !out.reason().contains("in their own terminal"),
        "{}",
        out.reason()
    );
    assert!(out.reason().contains("GitHub Token"), "{}", out.reason());
    assert!(f.calls().contains("pre-commit"), "{}", f.calls());
}

#[test]
fn the_index_is_scanned_even_when_the_working_tree_was_cleaned() {
    let f = Fixture::new(&recorder("echo found", 1));
    let g = guard(&f);
    f.write("a.txt");
    git(&f.worktree, &["add", "a.txt"]);
    std::fs::write(f.worktree.join("a.txt"), "clean").unwrap();
    let out = run(&g, &f, "git commit -m x");
    assert_eq!(out.decision().as_deref(), Some("deny"));
    assert!(f.calls().contains("pre-commit"), "{}", f.calls());
}

#[test]
fn pathspec_commits_scan_the_named_files() {
    for cmd in [
        "git commit -m x t.txt",
        "git commit -m x -- t.txt",
        "git commit -o -m x t.txt",
        "git commit -i -m x t.txt",
        "git commit -qm x t.txt",
        "git commit -mfirst t.txt",
        "git commit -qmfirst -- t.txt",
    ] {
        let f = Fixture::new(&recorder("echo found", 1));
        let g = guard(&f);
        f.write("t.txt");
        f.write("other.txt");
        git(&f.worktree, &["add", "t.txt", "other.txt"]);
        git(&f.worktree, &["commit", "-m", "t"]);
        std::fs::write(f.worktree.join("t.txt"), "changed").unwrap();
        let out = run(&g, &f, cmd);
        assert_eq!(out.decision().as_deref(), Some("deny"), "{cmd}");
        assert!(f.calls().contains("t.txt"), "{cmd}: {}", f.calls());
        assert!(!f.calls().contains("other.txt"), "{cmd}: {}", f.calls());
    }
}

#[test]
fn a_clean_scan_allows_the_commit() {
    let f = Fixture::new(&recorder("", 0));
    let g = guard(&f);
    f.write("a.txt");
    git(&f.worktree, &["add", "a.txt"]);
    assert!(run(&g, &f, "git commit -m x").is_allow());
    assert!(warns(&g).is_empty());
}

#[test]
fn files_staged_earlier_in_the_command_are_scanned() {
    for (cmd, expected) in [
        ("git add -A && git commit -m x", "new.txt"),
        ("git add new.txt && git commit -m x", "new.txt"),
        ("git add . && git commit -m x", "new.txt"),
    ] {
        let f = Fixture::new(&recorder("echo found", 1));
        let g = guard(&f);
        f.write("new.txt");
        f.write("other.txt");
        let out = run(&g, &f, cmd);
        assert_eq!(out.decision().as_deref(), Some("deny"), "{cmd}");
        assert!(f.calls().contains(expected), "{cmd}: {}", f.calls());
    }
}

#[test]
fn only_the_named_path_is_scanned() {
    let f = Fixture::new(&recorder("", 0));
    let g = guard(&f);
    f.write("new.txt");
    f.write("other.txt");
    assert!(run(&g, &f, "git add new.txt && git commit -m x").is_allow());
    assert!(f.calls().contains("new.txt"));
    assert!(!f.calls().contains("other.txt"), "{}", f.calls());
}

#[test]
fn commit_all_scans_modified_tracked_files() {
    let f = Fixture::new(&recorder("echo found", 1));
    let g = guard(&f);
    f.write("t.txt");
    git(&f.worktree, &["add", "t.txt"]);
    git(&f.worktree, &["commit", "-m", "t"]);
    std::fs::write(f.worktree.join("t.txt"), "changed").unwrap();
    let out = run(&g, &f, "git commit -am x");
    assert_eq!(out.decision().as_deref(), Some("deny"));
    assert!(f.calls().contains("t.txt"));
}

#[test]
fn nothing_to_commit_skips_the_scan() {
    let f = Fixture::new(&recorder("echo found", 1));
    let g = guard(&f);
    assert!(run(&g, &f, "git commit -m x").is_allow());
    assert!(f.calls().is_empty());
}

#[test]
fn a_scanner_error_allows_and_warns() {
    let f = Fixture::new(&recorder("", 3));
    let g = guard(&f);
    f.write("a.txt");
    assert!(run(&g, &f, "git add a.txt && git commit -m x").is_allow());
    let warns = warns(&g);
    assert_eq!(warns.len(), 1, "{warns:?}");
    assert!(warns[0].contains("secret-scan"));
    assert_eq!(codes(&g), ["secret-scan-failed"]);
}

#[test]
fn a_missing_scanner_allows_and_warns() {
    let f = Fixture::new("");
    let g = Guard::new()
        .with_env("AGENT_GUARD_GGSHIELD", &f.path("absent"))
        .with_env("GITGUARDIAN_API_KEY", "k");
    f.write("a.txt");
    assert!(run(&g, &f, "git add a.txt && git commit -m x").is_allow());
    assert_eq!(warns(&g).len(), 1);
}

#[test]
fn a_scanner_timeout_allows_and_warns() {
    let f = Fixture::new("sleep 5");
    let g = guard(&f).with_env("AGENT_GUARD_SCAN_TIMEOUT_MS", "200");
    f.write("a.txt");
    let started = std::time::Instant::now();
    assert!(run(&g, &f, "git add a.txt && git commit -m x").is_allow());
    assert!(started.elapsed().as_secs() < 4);
    assert!(run(&g, &f, "git add a.txt && git commit -m x").is_allow());
    // Identical lines, so `agent-log` counts them in one row.
    let timed_out = format!(
        "secret-scan: {}: timed out; commit allowed",
        f.path("ggshield")
    );
    assert_eq!(warns(&g), [timed_out.clone(), timed_out]);
}

#[test]
fn no_key_and_no_reference_allows_and_warns() {
    let f = Fixture::new(&recorder("echo found", 1));
    let g = Guard::new()
        .with_env("AGENT_GUARD_GGSHIELD", &f.path("ggshield"))
        .with_env("GITGUARDIAN_API_KEY", "");
    f.write("a.txt");
    let out = run(&g, &f, "git add a.txt && git commit -m x");
    assert!(out.is_allow(), "{}", out.stdout);
    assert_eq!(codes(&g), ["secret-scan-no-key"]);
    assert!(f.calls().is_empty());
}

#[test]
fn the_key_is_read_through_op_when_unset() {
    let f = Fixture::new(&recorder(
        "echo \"$GITGUARDIAN_API_KEY\" >> \"$(dirname \"$0\")/key\"",
        1,
    ));
    f.stub("op", "echo \"op-key for $2\"");
    let g = Guard::new()
        .with_env("AGENT_GUARD_GGSHIELD", &f.path("ggshield"))
        .with_env("AGENT_GUARD_OP", &f.path("op"))
        .with_env("AGENT_GUARD_OP_REF", "op://v/i/f");
    f.write("a.txt");
    let out = run(&g, &f, "git add a.txt && git commit -m x");
    assert_eq!(out.decision().as_deref(), Some("deny"));
    let key = std::fs::read_to_string(f.base.join("key")).unwrap();
    assert_eq!(key.trim(), "op-key for op://v/i/f");
}

#[test]
fn a_failing_op_allows_and_warns() {
    let f = Fixture::new(&recorder("echo found", 1));
    f.stub("op", "exit 1");
    let g = Guard::new()
        .with_env("AGENT_GUARD_GGSHIELD", &f.path("ggshield"))
        .with_env("AGENT_GUARD_OP", &f.path("op"))
        .with_env("AGENT_GUARD_OP_REF", "op://v/i/f");
    f.write("a.txt");
    assert!(run(&g, &f, "git add a.txt && git commit -m x").is_allow());
    assert_eq!(codes(&g), ["secret-scan-failed"]);
    assert!(f.calls().is_empty());
}

#[test]
fn other_commands_are_not_scanned() {
    let f = Fixture::new(&recorder("echo found", 1));
    let g = guard(&f);
    f.write("a.txt");
    assert!(run(&g, &f, "git add a.txt && git status").is_allow());
    assert!(f.calls().is_empty());
}

#[test]
fn one_budget_covers_op_and_the_scan() {
    let f = Fixture::new("sleep 5");
    f.stub("op", "sleep 1; echo key");
    let g = Guard::new()
        .with_env("AGENT_GUARD_GGSHIELD", &f.path("ggshield"))
        .with_env("AGENT_GUARD_OP", &f.path("op"))
        .with_env("AGENT_GUARD_OP_REF", "op://v/i/f")
        .with_env("AGENT_GUARD_SCAN_TIMEOUT_MS", "1600");
    f.write("a.txt");
    let started = std::time::Instant::now();
    assert!(run(&g, &f, "git add a.txt && git commit -m x").is_allow());
    assert!(
        started.elapsed().as_millis() < 2300,
        "{:?}",
        started.elapsed()
    );
    assert!(warns(&g)[0].contains("timed out"), "{:?}", warns(&g));
}

const INVENTED_KEY: &str = "invented-ggshield-key-5f0c";

/// The scanner keeps the key it was handed, and the key file and `op` offer different ones.
fn key_fixture() -> Fixture {
    let f = Fixture::new(&recorder(
        "printf %s \"$GITGUARDIAN_API_KEY\" > \"$(dirname \"$0\")/key\"",
        0,
    ));
    f.stub("op", "echo op-key");
    f.write("a.txt");
    f
}

fn key_file_guard(f: &Fixture, key_file: &str) -> Guard {
    Guard::new()
        .with_env("AGENT_GUARD_GGSHIELD", &f.path("ggshield"))
        .with_env("AGENT_GUARD_OP", &f.path("op"))
        .with_env("GITGUARDIAN_API_KEY", "")
        .with_env("AGENT_GUARD_KEY_FILE", key_file)
}

fn key_used(f: &Fixture) -> String {
    std::fs::read_to_string(f.base.join("key")).unwrap_or_default()
}

const COMMIT: &str = "git add a.txt && git commit -m x";

#[test]
fn the_key_comes_from_the_file_before_op() {
    let f = key_fixture();
    std::fs::write(f.base.join("key-file"), "file-key\n").unwrap();
    let g = key_file_guard(&f, &f.path("key-file")).with_env("AGENT_GUARD_OP_REF", "op://v/i/f");
    assert!(run(&g, &f, COMMIT).is_allow());
    assert_eq!(key_used(&f), "file-key");
    assert!(warns(&g).is_empty(), "{:?}", warns(&g));
}

#[test]
fn the_environment_key_comes_before_the_file() {
    let f = key_fixture();
    std::fs::write(f.base.join("key-file"), "file-key").unwrap();
    let g = key_file_guard(&f, &f.path("key-file")).with_env("GITGUARDIAN_API_KEY", "env-key");
    assert!(run(&g, &f, COMMIT).is_allow());
    assert_eq!(key_used(&f), "env-key");
}

fn bad_key_files(f: &Fixture) -> [(String, &'static str); 3] {
    std::fs::write(f.base.join("empty"), "\n").unwrap();
    std::fs::write(f.base.join("unreadable"), "file-key").unwrap();
    std::fs::set_permissions(
        f.base.join("unreadable"),
        std::fs::Permissions::from_mode(0o000),
    )
    .unwrap();
    [
        (f.path("missing"), "No such file"),
        (f.path("unreadable"), "Permission denied"),
        (f.path("empty"), "is empty"),
    ]
}

#[test]
fn a_bad_key_file_allows_and_warns_with_the_cause() {
    let f = key_fixture();
    for (path, cause) in bad_key_files(&f) {
        let g = key_file_guard(&f, &path);
        assert!(run(&g, &f, COMMIT).is_allow(), "{cause}");
        let warns = warns(&g);
        assert_eq!(warns.len(), 1, "{cause}: {warns:?}");
        assert!(warns[0].contains(&path), "{warns:?}");
        assert!(warns[0].contains(cause), "{warns:?}");
        assert!(warns[0].contains("commit not scanned"), "{warns:?}");
        assert_eq!(codes(&g), ["secret-scan-key-file"], "{cause}");
        assert!(f.calls().is_empty(), "{cause}: {}", f.calls());
    }
}

#[test]
fn a_bad_key_file_still_tries_the_op_reference() {
    let f = key_fixture();
    for (path, cause) in bad_key_files(&f) {
        let g = key_file_guard(&f, &path).with_env("AGENT_GUARD_OP_REF", "op://v/i/f");
        assert!(run(&g, &f, COMMIT).is_allow(), "{cause}");
        assert_eq!(key_used(&f), "op-key", "{cause}");
        let warns = warns(&g);
        assert_eq!(warns.len(), 1, "{cause}: {warns:?}");
        assert!(warns[0].contains(cause), "{warns:?}");
    }
}

#[test]
fn the_key_stays_out_of_the_log_the_output_and_the_arguments() {
    for exit in [0, 1, 3] {
        let f = Fixture::new(&recorder("echo scanned", exit));
        f.write("a.txt");
        std::fs::write(f.base.join("key-file"), INVENTED_KEY).unwrap();
        let g = key_file_guard(&f, &f.path("key-file"));
        let out = run(&g, &f, COMMIT);
        assert!(!f.calls().is_empty(), "{exit}: not scanned");
        assert!(!f.calls().contains(INVENTED_KEY), "{}", f.calls());
        assert!(!out.stdout.contains(INVENTED_KEY), "{}", out.stdout);
        assert!(!out.stderr.contains(INVENTED_KEY), "{}", out.stderr);
        for entry in g.log() {
            assert!(!entry.to_string().contains(INVENTED_KEY), "{entry}");
        }
    }
}

#[test]
fn a_commit_through_as_agent_is_scanned() {
    for cmd in [
        "as-agent author git commit -m x",
        "rtk run 'as-agent author git commit -m x'",
    ] {
        let f = Fixture::new(&recorder("echo found", 1));
        let g = guard(&f);
        f.write("a.txt");
        git(&f.worktree, &["add", "a.txt"]);
        let out = run(&g, &f, cmd);
        assert_eq!(out.decision().as_deref(), Some("deny"), "{cmd}");
        assert!(out.reason().contains("secret-scan"), "{}", out.reason());
    }
}

#[test]
fn a_clean_commit_through_as_agent_is_allowed() {
    let f = Fixture::new(&recorder("echo clean", 0));
    let g = guard(&f);
    f.write("a.txt");
    git(&f.worktree, &["add", "a.txt"]);
    let out = run(&g, &f, "as-agent author git commit -m x");
    assert!(!f.calls().is_empty(), "not scanned");
    assert_ne!(out.decision().as_deref(), Some("deny"), "{}", out.reason());
}
