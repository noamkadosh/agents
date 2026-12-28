//! A script fed to an interpreter on its input is weak evidence of a write.
use super::*;

const SCRIPT: &str = "python3 - <<'EOF'\nprint(1)\nEOF";

#[test]
fn a_script_on_stdin_alone_still_counts() {
    let session = Repo::new(true);
    session.dirty();
    let bare = Repo::new(false);
    let elsewhere = format!("echo x > {}/a.txt", bare.root.display());
    assert_blocks_on(&stop_after(&session.root, &[SCRIPT]), &session);
    // A write in a repo without a `bin/check` is no gated write.
    assert_blocks_on(&stop_after(&session.root, &[SCRIPT, &elsewhere]), &session);
}

#[test]
fn a_script_on_stdin_is_ignored_next_to_another_gated_write() {
    let session = Repo::new(true);
    session.dirty();
    let Worktree(green) = session.worktree();
    green.commit_change();
    green.stamp();
    let commit = format!("git -C {} commit -q -m x", green.path());
    for commands in [[SCRIPT, &commit], [&commit, SCRIPT]] {
        let out = stop_after(&session.root, &commands);
        assert!(out.is_allow(), "{commands:?}: {}", out.stdout);
    }
    // The cost: what the script itself changed there goes unchecked.
    let Worktree(dirty) = session.worktree();
    dirty.dirty();
    let script = format!("cd {} && {SCRIPT}", dirty.path());
    assert!(stop_after(&session.root, &[&script, &commit]).is_allow());
}

#[test]
fn a_script_on_stdin_next_to_a_removed_worktree_does_not_block() {
    let session = Repo::new(true);
    session.dirty();
    let gone = "/agent-guard-ss-gone-3";
    let calls = [
        SCRIPT.to_string(),
        format!("echo x > {gone}/a.txt && git worktree remove {gone}"),
    ]
    .map(|command| ("Bash", json!({ "command": command })));
    stop_after_removal(&session, &calls);
}
