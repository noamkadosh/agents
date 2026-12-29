//! Done gate for developer and debugger: a subagent may stop only on a tree `bin/check` recorded as
//! green or eval-due.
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
#[path = "subagent_stop/review.rs"]
mod review;
#[path = "subagent_stop/scripts.rs"]
mod scripts;
#[path = "subagent_stop/writes.rs"]
mod writes;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

struct Repo {
    root: PathBuf,
}

fn git(root: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(root)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

impl Repo {
    /// A repo with one commit, `origin/main` at it, and (optionally) an executable `bin/check`.
    fn new(contract: bool) -> Self {
        Self::with_files(contract, &[])
    }

    /// As `new`, plus `ignored` files committed with `add -f` under a `.gitignore` that matches them.
    fn with_files(contract: bool, ignored: &[&str]) -> Self {
        let root = std::env::temp_dir().join(format!("agent-guard-ss-{}", unique()));
        std::fs::create_dir_all(root.join("bin")).unwrap();
        git(&root, &["init", "-q"]);
        std::fs::write(root.join("a.txt"), "one\n").unwrap();
        if contract {
            use std::os::unix::fs::PermissionsExt;
            let path = root.join("bin/check");
            std::fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::fs::write(root.join(".gitignore"), "*.secret\n").unwrap();
        git(&root, &["add", "-A"]);
        for f in ignored {
            std::fs::write(root.join(f), "s1\n").unwrap();
            git(&root, &["add", "-f", f]);
        }
        git(&root, &["commit", "-q", "-m", "base"]);
        git(&root, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        Self { root }
    }

    /// The stamp bin/check would write: the shared `tree-hash.sh` recipe, run in this repo.
    fn bin_check_hash(&self) -> String {
        let func = include_str!("../tree-hash.sh");
        let out = Command::new("bash")
            .arg("-c")
            .arg(format!("{func}\ntree_hash"))
            .current_dir(&self.root)
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    }

    fn stamp(&self) {
        self.record("check-green");
    }

    /// What `bin/check` writes when a stale eval baseline is all that fails.
    fn eval_due(&self) {
        self.record("check-eval-due");
    }

    fn record(&self, name: &str) {
        let dir = git(&self.root, &["rev-parse", "--absolute-git-dir"]);
        std::fs::write(Path::new(&dir).join(name), self.bin_check_hash() + "\n").unwrap();
    }

    /// Commit the working tree on a branch ahead of origin/main.
    fn commit_change(&self) {
        std::fs::write(self.root.join("a.txt"), "two\n").unwrap();
        git(&self.root, &["add", "-A"]);
        git(&self.root, &["commit", "-q", "-m", "change"]);
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn stop(repo: &Repo, active: bool) -> common::Output {
    let event = json!({
        "hook_event_name": "SubagentStop",
        "agent_type": "developer",
        "stop_hook_active": active,
        "cwd": repo.root,
    });
    Guard::new().run(&["subagent-stop"], &event.to_string())
}

const BRIEF: &str = "If your brief leaves `bin/check` to the main session, you may finish by \
                     saying so.";

fn assert_blocks(out: &common::Output) {
    let v: Value = serde_json::from_str(&out.stdout).expect("block JSON");
    assert_eq!(v["decision"], "block");
    assert!(v["reason"].as_str().unwrap().contains("bin/check"));
}

#[test]
fn stamp_matching_the_tree_allows() {
    let repo = Repo::new(true);
    repo.commit_change();
    repo.stamp();
    assert!(stop(&repo, false).is_allow());
}

#[test]
fn eval_due_record_matching_the_tree_allows() {
    let repo = Repo::new(true);
    repo.commit_change();
    repo.eval_due();
    assert!(stop(&repo, false).is_allow());
}

#[test]
fn eval_due_record_for_another_tree_blocks() {
    let repo = Repo::new(true);
    repo.commit_change();
    repo.eval_due();
    std::fs::write(repo.root.join("a.txt"), "three\n").unwrap();
    assert_blocks(&stop(&repo, false));
}

#[test]
fn guard_hash_equals_the_one_bin_check_writes() {
    let repo = Repo::new(true);
    repo.commit_change();
    repo.stamp();
    std::fs::write(repo.root.join("a.txt"), "edited\n").unwrap();
    assert_blocks(&stop(&repo, false));
    std::fs::write(repo.root.join("a.txt"), "two\n").unwrap();
    assert!(stop(&repo, false).is_allow());
}

#[test]
fn no_stamp_with_changes_blocks() {
    let repo = Repo::new(true);
    repo.commit_change();
    assert_blocks(&stop(&repo, false));
}

#[test]
fn tracked_change_after_the_stamp_blocks() {
    let repo = Repo::new(true);
    repo.commit_change();
    repo.stamp();
    std::fs::write(repo.root.join("a.txt"), "three\n").unwrap();
    assert_blocks(&stop(&repo, false));
}

#[test]
fn new_untracked_file_after_the_stamp_blocks() {
    let repo = Repo::new(true);
    repo.commit_change();
    repo.stamp();
    std::fs::write(repo.root.join("new.txt"), "x\n").unwrap();
    assert_blocks(&stop(&repo, false));
}

#[test]
fn tree_equal_to_the_merge_base_allows() {
    let repo = Repo::new(true);
    assert!(stop(&repo, false).is_allow());
}

#[test]
fn stop_hook_active_allows() {
    let repo = Repo::new(true);
    repo.commit_change();
    assert!(stop(&repo, true).is_allow());
}

#[test]
fn no_contract_allows() {
    let repo = Repo::new(false);
    repo.commit_change();
    assert!(stop(&repo, false).is_allow());
}

#[test]
fn outside_a_repo_allows() {
    let event = json!({ "hook_event_name": "SubagentStop", "cwd": "/" });
    assert!(Guard::new()
        .run(&["subagent-stop"], &event.to_string())
        .is_allow());
}

#[test]
fn malformed_input_allows_and_logs() {
    let guard = Guard::new();
    assert!(guard.run(&["subagent-stop"], "nope").is_allow());
    assert_eq!(guard.log()[0]["kind"], "error");
    assert_eq!(guard.log()[0]["code"], "malformed-hook-input");
}

#[test]
fn hash_of_a_clean_tree_is_head_tree_even_with_a_tracked_ignored_file() {
    let repo = Repo::with_files(true, &["k.secret"]);
    assert_eq!(
        repo.bin_check_hash(),
        git(&repo.root, &["rev-parse", "HEAD^{tree}"])
    );
}

#[test]
fn tree_hash_fails_when_git_cannot_read_a_file() {
    use std::os::unix::fs::PermissionsExt;
    let repo = Repo::new(true);
    let file = repo.root.join("locked.txt");
    std::fs::write(&file, "x\n").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&file).is_ok() {
        return; // root reads through chmod 000
    }
    let out = Command::new("bash")
        .arg("-c")
        .arg(format!(
            "source {}/tree-hash.sh; tree_hash",
            env!("CARGO_MANIFEST_DIR")
        ))
        .current_dir(&repo.root)
        .output()
        .unwrap();
    assert!(!out.status.success());
}

#[test]
fn edit_to_a_tracked_ignored_file_after_the_stamp_blocks() {
    let repo = Repo::with_files(true, &["k.secret"]);
    repo.commit_change();
    repo.stamp();
    assert!(stop(&repo, false).is_allow());
    std::fs::write(repo.root.join("k.secret"), "s2\n").unwrap();
    assert_blocks(&stop(&repo, false));
}

fn stop_with_transcript(cwd: &Path, transcript: &Path) -> common::Output {
    let event = json!({
        "hook_event_name": "SubagentStop",
        "stop_hook_active": false,
        "cwd": cwd,
        "agent_transcript_path": transcript,
    });
    Guard::new().run(&["subagent-stop"], &event.to_string())
}

fn transcript(tool: &str, key: &str, file: &Path) -> PathBuf {
    transcript_of(&[(tool, key, file)])
}

fn transcript_of(uses: &[(&str, &str, &Path)]) -> PathBuf {
    let path = std::env::temp_dir().join(format!("agent-guard-tr-{}.jsonl", unique()));
    let mut lines = String::from("not json\n");
    for (tool, key, file) in uses {
        let line = json!({"type": "assistant", "message": {"content": [
            {"type": "text", "text": "hi"},
            {"type": "tool_use", "name": tool, "input": {*key: file}},
        ]}});
        lines += &format!("{line}\n");
    }
    std::fs::write(&path, lines).unwrap();
    path
}

#[test]
fn gates_the_repo_the_transcript_edited_not_the_cwd() {
    let clean = Repo::new(true);
    let dirty = Repo::new(true);
    dirty.commit_change();
    for (tool, key) in [("Edit", "file_path"), ("NotebookEdit", "notebook_path")] {
        let tr = transcript(tool, key, &dirty.root.join("a.txt"));
        assert_blocks(&stop_with_transcript(&clean.root, &tr));
        let _ = std::fs::remove_file(tr);
    }
}

#[test]
fn dirty_cwd_is_not_gated_when_the_transcript_edited_another_green_repo() {
    let clean = Repo::new(true);
    let dirty = Repo::new(true);
    dirty.commit_change();
    let tr = transcript("Edit", "file_path", &clean.root.join("a.txt"));
    assert!(stop_with_transcript(&dirty.root, &tr).is_allow());
    let _ = std::fs::remove_file(tr);
}

#[test]
fn transcript_without_edits_or_unreadable_falls_back_to_cwd() {
    let clean = Repo::new(true);
    let dirty = Repo::new(true);
    dirty.commit_change();
    let tr = transcript("Read", "file_path", &dirty.root.join("a.txt"));
    assert!(stop_with_transcript(&clean.root, &tr).is_allow());
    assert_blocks(&stop_with_transcript(&dirty.root, &tr));
    let _ = std::fs::remove_file(tr);
    let missing = Path::new("/nonexistent/transcript.jsonl");
    assert_blocks(&stop_with_transcript(&dirty.root, missing));
}

#[test]
fn serena_edits_gate_the_cwd_repo_next_to_an_edit_elsewhere() {
    let green = Repo::new(true);
    let dirty = Repo::new(true);
    dirty.commit_change();
    let tr = transcript_of(&[
        (
            "mcp__serena__replace_symbol_body",
            "relative_path",
            Path::new("a.txt"),
        ),
        ("Write", "file_path", &green.root.join("a.txt")),
    ]);
    assert_blocks(&stop_with_transcript(&dirty.root, &tr));
    let _ = std::fs::remove_file(tr);
}

#[test]
fn edited_repo_without_a_contract_does_not_hide_a_dirty_cwd() {
    let bare = Repo::new(false);
    let dirty = Repo::new(true);
    dirty.commit_change();
    let tr = transcript("Edit", "file_path", &bare.root.join("a.txt"));
    assert_blocks(&stop_with_transcript(&dirty.root, &tr));
    let _ = std::fs::remove_file(tr);
}

fn warn_codes(cwd: &Path, transcript: &Path) -> Vec<String> {
    let guard = Guard::new();
    let event = json!({
        "hook_event_name": "SubagentStop",
        "cwd": cwd,
        "agent_transcript_path": transcript,
    });
    guard.run(&["subagent-stop"], &event.to_string());
    guard
        .log()
        .iter()
        .filter(|e| e["kind"] == "warn")
        .map(|e| e["code"].as_str().unwrap_or("none").to_string())
        .collect()
}

#[test]
fn an_unreadable_transcript_is_logged_with_its_code() {
    let repo = Repo::new(true);
    let missing = Path::new("/nonexistent/transcript.jsonl");
    assert_eq!(
        warn_codes(&repo.root, missing),
        ["subagent-stop-no-transcript"]
    );
}

#[test]
fn a_tree_that_cannot_be_hashed_is_logged_with_its_code() {
    use std::os::unix::fs::PermissionsExt;
    let repo = Repo::new(true);
    // `git add -A` cannot read this file, so there is no tree to compare with the stamp.
    let locked = repo.root.join("locked.txt");
    std::fs::write(&locked, "x\n").unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let tr = transcript("Read", "file_path", &locked);
    assert_eq!(warn_codes(&repo.root, &tr), ["subagent-stop-no-tree"]);
    let _ = std::fs::remove_file(tr);
}

/// A linked worktree of a `Repo`, on a branch of its own, outside that repo's tree.
struct Worktree(Repo);

impl Repo {
    fn worktree(&self) -> Worktree {
        let root = self.root.with_extension(format!("wt{}", unique()));
        let branch = root.extension().unwrap().to_str().unwrap();
        git(
            &self.root,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                branch,
                root.to_str().unwrap(),
            ],
        );
        Worktree(Self { root })
    }

    /// Uncommitted work, so the tree matches neither a stamp nor the merge base.
    fn dirty(&self) {
        std::fs::write(self.root.join("a.txt"), "dirty\n").unwrap();
    }

    fn path(&self) -> &str {
        self.root.to_str().unwrap()
    }
}

/// A transcript of `calls` as Claude Code records them: the tool use on an assistant record that
/// carries the working directory, then its result, with `toolDenialKind` on a refused one.
fn recorded(calls: &[(&str, Value, Option<&Path>, Option<&str>)]) -> PathBuf {
    let path = transcript_of(&[]);
    let mut lines = String::new();
    for (i, (tool, input, cwd, denial)) in calls.iter().enumerate() {
        let id = format!("toolu_{i}");
        let mut call = json!({"type": "assistant", "message": {"content": [
            {"type": "tool_use", "id": id, "name": tool, "input": input},
        ]}});
        if let Some(cwd) = cwd {
            call["cwd"] = json!(cwd);
        }
        let mut result = json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": id, "is_error": denial.is_some(), "content": "x"},
        ]}});
        if let Some(kind) = denial {
            result["toolDenialKind"] = json!(kind);
        }
        lines += &format!("{call}\n{result}\n");
    }
    std::fs::write(&path, lines).unwrap();
    path
}

fn stop_after(cwd: &Path, commands: &[&str]) -> common::Output {
    let calls: Vec<_> = commands
        .iter()
        .map(|c| ("Bash", json!({ "command": c }), Some(cwd), None))
        .collect();
    let tr = recorded(&calls);
    let out = stop_with_transcript(cwd, &tr);
    let _ = std::fs::remove_file(tr);
    out
}

fn assert_blocks_on(out: &common::Output, repo: &Repo) {
    assert_blocks(out);
    let v: Value = serde_json::from_str(&out.stdout).unwrap();
    let real = repo.root.canonicalize().unwrap();
    let named = format!("tree of {}. Run", real.display());
    assert!(v["reason"].as_str().unwrap().contains(&named), "{v}");
    assert!(v["reason"].as_str().unwrap().contains(BRIEF), "{v}");
}

#[test]
fn shell_work_in_another_green_worktree_passes_with_a_dirty_cwd() {
    let session = Repo::new(true);
    session.dirty();
    let Worktree(wt) = session.worktree();
    wt.commit_change();
    wt.stamp();
    let w = wt.path();
    for command in [
        format!("cd {w} && git add -A && git commit -q -m x"),
        format!("git -C {w} commit -q -m x"),
        format!("echo x > {w}/a.txt"),
        format!("cd {w} && sed -i s/a/b/ a.txt 2>/dev/null"),
        format!("cd {w} && python3 - <<'EOF'\nprint(1)\nEOF"),
    ] {
        assert!(
            stop_after(&session.root, &[&command]).is_allow(),
            "{command}"
        );
    }
}

#[test]
fn unchecked_shell_work_in_another_worktree_blocks_and_names_it() {
    let session = Repo::new(true);
    let Worktree(wt) = session.worktree();
    wt.dirty();
    let w = wt.path();
    for command in [
        format!("echo x > {w}/a.txt"),
        format!("cd {w} && printf x | tee a.txt"),
        format!("sed -i s/a/b/ {w}/a.txt"),
        format!("sed s/a/b/ /dev/null > {w}/a.txt"),
        format!("cp /dev/null {w}/a.txt"),
        format!("cd {w} && mv a.txt b.txt"),
        format!("cd {w} && rm a.txt"),
        format!("cd {w} && echo \"$(git stash)\""),
        format!("cd {w} && python3 - <<'EOF'\nopen('a.txt','w')\nEOF"),
        format!("cd {w} && node < /tmp/edit.js"),
        format!("cd {w} && ruby -I lib <<'EOF'\nputs 1\nEOF"),
    ] {
        assert_blocks_on(&stop_after(&session.root, &[&command]), &wt);
    }
    wt.commit_change();
    let commit = format!("git -C {w} commit -q -m x");
    assert_blocks_on(&stop_after(&session.root, &[&commit]), &wt);
}

#[test]
fn a_call_runs_in_the_directory_recorded_for_it() {
    let session = Repo::new(true);
    let Worktree(wt) = session.worktree();
    wt.dirty();
    let input = json!({ "command": "git add -A" });
    let tr = recorded(&[("Bash", input, Some(&wt.root), None)]);
    assert_blocks_on(&stop_with_transcript(&session.root, &tr), &wt);
    let _ = std::fs::remove_file(tr);
}

#[test]
fn one_unchecked_worktree_of_two_blocks() {
    let session = Repo::new(true);
    let Worktree(green) = session.worktree();
    green.commit_change();
    green.stamp();
    let Worktree(red) = session.worktree();
    red.dirty();
    let out = stop_after(
        &session.root,
        &[
            &format!("git -C {} add -A", green.path()),
            &format!("git -C {} add -A", red.path()),
        ],
    );
    assert_blocks_on(&out, &red);
}

#[test]
fn a_worktree_only_read_does_not_count() {
    let session = Repo::new(true);
    let Worktree(read) = session.worktree();
    read.dirty();
    let r = read.path();
    let out = stop_after(
        &session.root,
        &[
            &format!("cd {r} && git status && cat a.txt > /dev/null && sed -n 1p a.txt"),
            &format!("git -C {r} log --oneline | python3 -c 'print(1)'"),
            &format!("cd {r} && python3 --version && node -e 1 && git stash list"),
        ],
    );
    assert!(out.is_allow(), "{}", out.stdout);
}

#[test]
fn git_commands_that_leave_the_tree_alone_do_not_count() {
    let session = Repo::new(true);
    session.dirty();
    let Worktree(wt) = session.worktree();
    wt.dirty();
    let w = wt.path();
    let out = stop_after(
        &session.root,
        &[
            &format!("git worktree add {w}-2 -b two && git branch three && git tag v1"),
            &format!("echo x > {w}/new.txt && git -C {w} add -A"),
        ],
    );
    assert_blocks_on(&out, &wt);
}

#[test]
fn a_refused_call_is_not_a_write() {
    let session = Repo::new(true);
    let Worktree(wt) = session.worktree();
    wt.dirty();
    let command = json!({ "command": format!("git -C {} add -A", wt.path()) });
    let edit = json!({ "file_path": wt.root.join("a.txt") });
    for denial in ["permission-rule", "user-rejected", "automode-blocked"] {
        let tr = recorded(&[
            ("Bash", command.clone(), Some(&session.root), Some(denial)),
            ("Edit", edit.clone(), Some(&session.root), Some(denial)),
        ]);
        assert!(
            stop_with_transcript(&session.root, &tr).is_allow(),
            "{denial}"
        );
        let _ = std::fs::remove_file(tr);
    }
    // A shutdown cut the call while it ran, so it may have written.
    let tr = recorded(&[("Bash", command, Some(&session.root), Some("interrupted"))]);
    assert_blocks_on(&stop_with_transcript(&session.root, &tr), &wt);
    let _ = std::fs::remove_file(tr);
}

#[test]
fn a_failed_call_still_counts() {
    let session = Repo::new(true);
    let Worktree(wt) = session.worktree();
    wt.dirty();
    let input = json!({ "command": format!("git -C {} add -A && false", wt.path()) });
    let tr = recorded(&[("Bash", input, Some(&session.root), None)]);
    let text = std::fs::read_to_string(&tr)
        .unwrap()
        .replace("\"is_error\":false", "\"is_error\":true");
    std::fs::write(&tr, text).unwrap();
    assert_blocks_on(&stop_with_transcript(&session.root, &tr), &wt);
    let _ = std::fs::remove_file(tr);
}

#[test]
fn writes_that_are_no_evidence_leave_the_cwd_gated() {
    let session = Repo::new(true);
    session.dirty();
    let bare = Repo::new(false);
    for command in [
        "echo x > /dev/null".to_string(),
        format!(
            "echo x > {}/agent-guard-ss-out",
            std::env::temp_dir().display()
        ),
        format!("git -C {} add -A", bare.path()),
        format!(
            "git -C {}/gone-scratch commit -m x",
            std::env::temp_dir().display()
        ),
        "git -C \"$WT_UNSET\" commit -m x".to_string(),
        "cargo test".to_string(),
    ] {
        assert_blocks_on(&stop_after(&session.root, &[&command]), &session);
    }
}

#[test]
fn a_removed_worktree_allows_and_logs_a_warning() {
    let session = Repo::new(true);
    session.dirty();
    // Outside the temp directory, where a missing directory is only a discarded throwaway repo.
    let gone = Path::new("/agent-guard-ss-gone");
    let g = gone.display();
    let input = json!({ "command": format!(
        "cd {g} && git commit -qam x && echo x > a.txt && git worktree remove {g}"
    ) });
    let tr = recorded(&[("Bash", input, Some(&session.root), None)]);
    let event = json!({
        "hook_event_name": "SubagentStop",
        "cwd": session.root,
        "agent_transcript_path": tr,
    });
    let guard = Guard::new();
    assert!(guard.run(&["subagent-stop"], &event.to_string()).is_allow());
    assert_eq!(guard.log()[0]["code"], "subagent-stop-worktree-gone");
    let _ = std::fs::remove_file(tr);
}

#[test]
fn a_failed_write_in_a_missing_directory_leaves_the_cwd_gated() {
    let session = Repo::new(true);
    session.dirty();
    let typo = Path::new("/agent-guard-ss-typo");
    let input = json!({ "command": format!("cd {} && git commit -qam x", typo.display()) });
    let tr = recorded(&[("Bash", input, Some(&session.root), None)]);
    let text = std::fs::read_to_string(&tr)
        .unwrap()
        .replace("\"is_error\":false", "\"is_error\":true");
    std::fs::write(&tr, text).unwrap();
    assert_blocks_on(&stop_with_transcript(&session.root, &tr), &session);
    let _ = std::fs::remove_file(tr);
}

#[test]
fn a_removed_worktree_does_not_excuse_another_one() {
    let session = Repo::new(true);
    let Worktree(wt) = session.worktree();
    wt.dirty();
    let gone = Path::new("/agent-guard-ss-gone-2");
    let out = stop_after(
        &session.root,
        &[
            &format!("git -C {} commit -qam x", gone.display()),
            &format!("git -C {} add -A", wt.path()),
        ],
    );
    assert_blocks_on(&out, &wt);
}

/// A dirty linked worktree beside a clean session: a block means the command counted as work there.
fn counted_in_dirty_worktree(command: &str) -> bool {
    let session = Repo::new(true);
    let Worktree(wt) = session.worktree();
    wt.dirty();
    let command = command.replace("WT", wt.path());
    let out = stop_after(&session.root, &[&command]);
    if out.is_allow() {
        return false;
    }
    assert_blocks_on(&out, &wt);
    true
}

#[test]
fn a_git_write_is_followed_through_the_way_its_directory_was_named() {
    for command in [
        "export W=WT; cd $W && git commit -qm x",
        "declare W=WT; git -C $W commit -qm x",
        "for w in /nonexistent WT; do git -C $w commit -qm x; done",
        "pushd WT && git commit -qm x",
        "env -C WT git commit -qm x",
    ] {
        assert!(counted_in_dirty_worktree(command), "{command}");
    }
}

#[test]
fn a_followed_directory_that_was_left_again_is_not_counted() {
    for command in [
        "pushd WT && git status && popd && git add -A",
        "env -C WT git status && git add -A",
        "export D=$(mktemp -d); cd $D && git init -q && git add -A",
    ] {
        assert!(!counted_in_dirty_worktree(command), "{command}");
    }
}

#[test]
fn work_in_a_mktemp_directory_does_not_gate_the_session() {
    let session = Repo::new(true);
    session.dirty();
    let Worktree(green) = session.worktree();
    green.commit_change();
    green.stamp();
    let g = green.path();
    for command in [
        r#"D=$(mktemp -d); cd "$D" && git init -q && git commit -qm x"#,
        "T=$(mktemp -d); echo x > $T/f",
    ] {
        let out = stop_after(&session.root, &[&format!("git -C {g} add -A"), command]);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
}

#[test]
fn a_git_write_in_an_unknown_directory_also_gates_the_calls_own() {
    let session = Repo::new(true);
    session.dirty();
    let Worktree(green) = session.worktree();
    green.commit_change();
    green.stamp();
    let tr = recorded(&[(
        "Bash",
        json!({ "command": format!("git -C {} add -A; W=$(cat f); cd \"$W\" && git commit -qm x", green.path()) }),
        Some(&session.root),
        None,
    )]);
    let event = json!({ "cwd": session.root, "agent_transcript_path": tr });
    let guard = Guard::new();
    assert_blocks_on(&guard.run(&["subagent-stop"], &event.to_string()), &session);
    assert_eq!(guard.log()[0]["code"], "subagent-stop-unknown-directory");
    let _ = std::fs::remove_file(tr);
}

#[test]
fn a_mistyped_cd_that_hides_its_failure_leaves_the_cwd_gated() {
    let session = Repo::new(true);
    session.dirty();
    let Worktree(green) = session.worktree();
    green.commit_change();
    green.stamp();
    let g = green.path();
    for command in [
        "cd /agent-guard-ss-typo; git add -A && git commit -qm x",
        "cd /agent-guard-ss-typo && git commit -qm x | tail",
        "cd /agent-guard-ss-typo && git commit -qm x || true",
        "cd /agent-guard-ss-typo; echo x > new.txt",
    ] {
        let out = stop_after(&session.root, &[&format!("git -C {g} add -A"), command]);
        assert_blocks_on(&out, &session);
    }
}

#[test]
fn a_directory_deleted_inside_a_live_tree_still_gates_that_tree() {
    let session = Repo::new(true);
    let Worktree(wt) = session.worktree();
    wt.dirty();
    session.dirty();
    let gone = wt.root.join("src/foo/x.rs");
    let edit = json!({ "file_path": gone });
    let rm = json!({ "command": format!("cd {}/src/foo && git add -A; rm -r .", wt.path()) });
    let tr = recorded(&[
        ("Edit", edit, Some(&session.root), None),
        ("Bash", rm, Some(&session.root), None),
    ]);
    assert_blocks_on(&stop_with_transcript(&session.root, &tr), &wt);
    let _ = std::fs::remove_file(tr);
}

/// The stop of an agent whose only writes were `calls`, made under `.claude/worktrees/gone` of a
/// dirty session, which does not exist any more.
fn stop_after_removal(session: &Repo, calls: &[(&str, Value)]) {
    let calls: Vec<_> = calls
        .iter()
        .map(|(tool, input)| (*tool, input.clone(), Some(session.root.as_path()), None))
        .collect();
    let tr = recorded(&calls);
    let event = json!({ "cwd": session.root, "agent_transcript_path": tr });
    let guard = Guard::new();
    let out = guard.run(&["subagent-stop"], &event.to_string());
    assert!(out.is_allow(), "{calls:?}: {}", out.stdout);
    assert_eq!(guard.log()[0]["code"], "subagent-stop-worktree-gone");
    let _ = std::fs::remove_file(tr);
}

fn writes_under(gone: &str) -> Vec<(&'static str, Value)> {
    let bash = |command: String| ("Bash", json!({ "command": command }));
    vec![
        ("Edit", json!({ "file_path": format!("{gone}/a.txt") })),
        bash(format!("echo x > {gone}/a.txt")),
        bash(format!("sed -i s/a/b/ {gone}/src/a.txt")),
        bash(format!("cd {gone} && python3 - <<'EOF'\nprint(1)\nEOF")),
        bash(format!("cd {gone}/src && git commit -qm x")),
    ]
}

#[test]
fn a_removed_worktree_is_known_from_the_transcript() {
    let session = Repo::new(true);
    session.dirty();
    let gone = format!("{}/.claude/worktrees/gone", session.root.display());
    for write in writes_under(&gone) {
        let add = (
            "Bash",
            json!({ "command": "git worktree add .claude/worktrees/gone -b x" }),
        );
        stop_after_removal(&session, &[add, write]);
    }
}

#[test]
fn a_removed_worktree_is_known_from_its_neighbours() {
    let session = Repo::new(true);
    let keep = session.root.join(".claude/worktrees/keep");
    git(
        &session.root,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "keep",
            keep.to_str().unwrap(),
        ],
    );
    session.dirty();
    let gone = format!("{}/.claude/worktrees/gone", session.root.display());
    for write in writes_under(&gone) {
        stop_after_removal(&session, &[write]);
    }
}

#[test]
fn a_substituted_name_is_judged_by_the_directory_before_it() {
    let session = Repo::new(true);
    session.dirty();
    let Worktree(green) = session.worktree();
    green.commit_change();
    green.stamp();
    let temp = std::env::temp_dir();
    let out = stop_after(
        &session.root,
        &[
            &format!("git -C {} add -A", green.path()),
            &format!(
                "echo x > {}/agent-guard-log-$(date +%s).txt",
                temp.display()
            ),
        ],
    );
    assert!(out.is_allow(), "{}", out.stdout);
    assert!(counted_in_dirty_worktree("echo x > WT/log-$(date +%s).txt"));
}

#[test]
fn more_shell_writes_count() {
    for command in [
        "sd one two WT/a.txt",
        "cd WT && sd -F one two a.txt",
        "sd -F one '=>' WT/a.txt",
        "perl -pi -e s/a/b/ WT/a.txt",
        "cd WT && perl -i.bak -pe s/a/b/ a.txt",
        "cd WT && perl -0pi -e s/a/b/ a.txt",
        "cd WT && patch -p1 < /tmp/x.diff",
        "patch -d WT -p1 -i /tmp/x.diff",
        "touch WT/new.txt",
        "cp --target-directory=WT /dev/null",
    ] {
        assert!(counted_in_dirty_worktree(command), "{command}");
    }
}

#[test]
fn their_reading_forms_do_not_count() {
    for command in [
        "cd WT && cat a.txt | sd one two",
        "cd WT && sd --preview one two a.txt",
        "cd WT && perl -ne print a.txt",
        "cd WT && perl -MList::Util -Ilib -e 1 a.txt",
        "cd WT && patch --dry-run -p1 < /tmp/x.diff",
        "cp --target-directory=/tmp WT/a.txt",
        "touch -r WT/a.txt /tmp/agent-guard-ss-stamp",
        "cd WT && node --test",
    ] {
        assert!(!counted_in_dirty_worktree(command), "{command}");
    }
}

#[test]
fn dry_runs_and_comparisons_do_not_count() {
    for command in [
        "cd WT && git apply --check /tmp/x.diff",
        "cd WT && git apply --stat /tmp/x.diff",
        "cd WT && git clean -nfd",
        "cd WT && git add -n .",
        "cd WT && git rm --dry-run a.txt",
        "cd WT && git commit --dry-run",
        "cd WT && git commit --help",
        "cd WT && [[ 3 > 2 ]] && echo y",
        "cd WT && echo $((3 > 2)) && (( 3 > 2 ))",
    ] {
        assert!(!counted_in_dirty_worktree(command), "{command}");
    }
    for command in [
        "cd WT && git commit -n -m x",
        "cd WT && git apply --stat --apply /tmp/x.diff",
        "cd WT && [[ 3 > 2 ]] && echo y > a.txt",
    ] {
        assert!(counted_in_dirty_worktree(command), "{command}");
    }
}

#[test]
fn a_cd_on_its_own_prefix_assignment_stays_in_the_sessions_repo() {
    let session = Repo::new(true);
    session.dirty();
    let Worktree(green) = session.worktree();
    green.commit_change();
    green.stamp();
    let add = format!("git -C {} add -A", green.path());
    for command in [
        r#"D=$(mktemp -d) cd "$D"; echo x > a"#,
        r#"D=/tmp cd "$D"; echo x > a"#,
    ] {
        assert_blocks_on(&stop_after(&session.root, &[&add, command]), &session);
    }
    for command in [
        r#"D=$(mktemp -d); cd "$D"; echo x > a"#,
        r#"D=/tmp; cd "$D"; echo x > a"#,
    ] {
        let out = stop_after(&session.root, &[&add, command]);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
}
