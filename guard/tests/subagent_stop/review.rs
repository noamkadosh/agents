//! Redirect words, `mktemp` forms, worktrees directly in the temp directory, several red repos.
use super::*;

#[test]
fn a_redirect_word_is_no_write_in_the_shells_directory() {
    let session = Repo::new(true);
    session.dirty();
    let Worktree(green) = session.worktree();
    green.commit_change();
    green.stamp();
    let commit = format!("git -C {} commit -q -m x", green.path());
    for command in [
        "rm -f /tmp/agent-guard-ss-x 2>/dev/null",
        "mv /tmp/agent-guard-ss-x /tmp/agent-guard-ss-y 2>/dev/null",
        "echo y | tee /tmp/agent-guard-ss-x > /dev/null",
    ] {
        let out = stop_after(&session.root, &[&commit, command]);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
    // So the false write does not hide what only a script wrote elsewhere.
    let Worktree(red) = session.worktree();
    red.dirty();
    session.commit_change();
    session.stamp();
    let script = format!("cd {} && python3 - <<'EOF'\nprint(1)\nEOF", red.path());
    let rm = "rm -f /tmp/agent-guard-ss-x 2>/dev/null";
    assert_blocks_on(&stop_after(&session.root, &[&script, rm]), &red);
}

/// A dirty session and a stamped worktree, so a stop blocks only when a command also counts for
/// the session.
fn stop_beside_a_green_commit(command: &str) -> common::Output {
    let session = Repo::new(true);
    session.dirty();
    let Worktree(green) = session.worktree();
    green.commit_change();
    green.stamp();
    let commit = format!("git -C {} commit -q -m x", green.path());
    stop_after(&session.root, &[&commit, command])
}

#[test]
fn a_write_to_a_mktemp_path_under_temp_is_no_evidence() {
    let temp = std::env::temp_dir().display().to_string();
    for made in [
        "mktemp".to_string(),
        "mktemp -q -d".to_string(),
        "mktemp -dq".to_string(),
        "mktemp -t agent-guard.XXXX".to_string(),
        "mktemp -d -t agent-guard.XXXX".to_string(),
        "mktemp -dt \"agent-guard.XXXX\"".to_string(),
        "mktemp --tmpdir".to_string(),
        "mktemp --tmpdir -d agent-guard.XXXX".to_string(),
        format!("mktemp {temp}/agent-guard.XXXX"),
        format!("mktemp -d \"{temp}/agent-guard.XXXX\""),
    ] {
        let command = format!("D=$({made}); echo hi > \"$D/log\"");
        let out = stop_beside_a_green_commit(&command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
}

#[test]
fn a_write_to_a_mktemp_path_that_may_be_elsewhere_still_counts() {
    let temp = std::env::temp_dir().display().to_string();
    for made in [
        "mktemp agent-guard.XXXX".to_string(),
        "mktemp -d /agent-guard-elsewhere.XXXX".to_string(),
        "mktemp -p . agent-guard.XXXX".to_string(),
        format!("mktemp -p {temp}"),
        "mktemp --tmpdir=.".to_string(),
        format!("mktemp {temp}/../agent-guard.XXXX"),
        "mktemp $X/agent-guard.XXXX".to_string(),
        format!("mktemp {temp}/$(date +%s).XXXX"),
    ] {
        let command = format!("D=$({made}); echo hi > \"$D\"");
        assert!(
            !stop_beside_a_green_commit(&command).is_allow(),
            "{command}"
        );
    }
}

#[test]
fn a_mktemp_template_inside_a_repo_under_temp_counts_for_that_repo() {
    let session = Repo::new(true);
    let Worktree(red) = session.worktree();
    red.dirty();
    let command = format!("F=$(mktemp {}/x.XXXX); echo hi > $F", red.path());
    assert_blocks_on(&stop_after(&session.root, &[&command]), &red);
}

/// A dirty session outside the temp directory the guard is given, which is a symlink, with a
/// linked worktree directly in it.
struct InTemp {
    base: PathBuf,
    temp: PathBuf,
    session: Repo,
}

impl InTemp {
    fn new() -> Self {
        let base = std::env::temp_dir().join(format!("agent-guard-ss-base-{}", unique()));
        std::fs::create_dir_all(base.join("real")).unwrap();
        let temp = base.join("link");
        std::os::unix::fs::symlink(base.join("real"), &temp).unwrap();
        let made = Repo::new(true);
        let root = base.join("main");
        std::fs::rename(&made.root, &root).unwrap();
        let session = Repo { root };
        let keep = temp.join("keep");
        let add = ["worktree", "add", "-q", "-b", "keep"];
        git(
            &session.root,
            &[&add[..], &[keep.to_str().unwrap()]].concat(),
        );
        session.dirty();
        Self {
            base,
            temp,
            session,
        }
    }

    fn stop_after(&self, commands: &[String]) -> common::Output {
        let cwd = Some(self.session.root.as_path());
        let calls: Vec<_> = commands
            .iter()
            .map(|c| ("Bash", json!({ "command": c }), cwd, None))
            .collect();
        let tr = recorded(&calls);
        let event = json!({ "cwd": self.session.root, "agent_transcript_path": tr });
        let guard = Guard::new().with_env("TMPDIR", self.temp.to_str().unwrap());
        let out = guard.run(&["subagent-stop"], &event.to_string());
        let _ = std::fs::remove_file(tr);
        out
    }
}

impl Drop for InTemp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

#[test]
fn a_worktree_in_temp_does_not_make_deleted_scratch_files_removed_worktrees() {
    let t = InTemp::new();
    let note = t.temp.join("note").display().to_string();
    let script = "python3 - <<'EOF'\nprint(1)\nEOF".to_string();
    let scratch = format!("echo x > {note}; rm {note}");
    assert_blocks_on(&t.stop_after(&[script, scratch]), &t.session);
}

#[test]
fn a_removed_worktree_in_temp_named_by_the_transcript_still_allows() {
    let t = InTemp::new();
    let gone = t.temp.join("gone").display().to_string();
    for verb in ["add", "remove"] {
        let out = t.stop_after(&[
            format!("git worktree {verb} {gone}"),
            format!("echo x > {gone}/a.txt"),
        ]);
        assert!(out.is_allow(), "{verb}: {}", out.stdout);
    }
}

#[test]
fn every_unchecked_repo_is_named_in_the_one_block() {
    let session = Repo::new(true);
    let Worktree(first) = session.worktree();
    first.dirty();
    let Worktree(second) = session.worktree();
    second.dirty();
    let out = stop_after(
        &session.root,
        &[
            &format!("git -C {} add -A", first.path()),
            &format!("git -C {} add -A", second.path()),
        ],
    );
    assert_blocks(&out);
    let v: Value = serde_json::from_str(&out.stdout).unwrap();
    for repo in [&first, &second] {
        let real = repo.root.canonicalize().unwrap();
        let reason = v["reason"].as_str().unwrap();
        assert!(reason.contains(real.to_str().unwrap()), "{reason}");
    }
    assert!(v["reason"].as_str().unwrap().contains(BRIEF), "{v}");
}

const ADD_IN_D: &str = "git worktree add -q $D/wt && cd $D/wt && sed -i s/a/b/ a.txt && \
                        git commit -qam x";

#[test]
fn a_mktemp_file_beside_a_worktree_is_no_removed_worktree() {
    let session = Repo::new(true);
    let run = std::env::temp_dir().join(format!("agent-guard-ss-run-{}", unique()));
    let keep = run.join("keep").display().to_string();
    git(
        &session.root,
        &["worktree", "add", "-q", "-b", "keep", &keep],
    );
    session.dirty();
    let script = "python3 - <<'EOF'\nprint(1)\nEOF";
    let note = format!("F=$(mktemp {}/note.XXXX); echo x > $F", run.display());
    let out = stop_after(&session.root, &[script, &note]);
    let _ = std::fs::remove_dir_all(run);
    assert_blocks_on(&out, &session);
}

#[test]
fn a_worktree_added_under_a_mktemp_path_is_removed_only_when_the_transcript_removes_it() {
    let session = Repo::new(true);
    session.dirty();
    let temp = std::env::temp_dir().display().to_string();
    for made in [
        "mktemp -d".to_string(),
        "mktemp -d -t agent-guard.XXXX".to_string(),
        format!("mktemp -d {temp}/agent-guard.XXXX"),
    ] {
        let kept = format!("D=$({made}); {ADD_IN_D}");
        assert_blocks_on(&stop_after(&session.root, &[&kept]), &session);
        let removed = format!("{kept}; git worktree remove --force $D/wt");
        let out = stop_after(&session.root, &[&removed]);
        assert!(out.is_allow(), "{removed}: {}", out.stdout);
    }
}
