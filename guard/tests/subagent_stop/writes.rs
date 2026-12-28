//! Which shell words and directories the done-gate takes as written.
use super::*;

struct Trees {
    session: Repo,
    green: Worktree,
    red: Worktree,
}

/// A dirty session tree, a stamped worktree and an unchecked one.
fn trees() -> Trees {
    let session = Repo::new(true);
    session.dirty();
    let green = session.worktree();
    green.0.commit_change();
    green.0.stamp();
    let red = session.worktree();
    red.0.dirty();
    Trees {
        session,
        green,
        red,
    }
}

#[test]
fn a_redirect_beside_dash_c_opens_in_the_shells_directory() {
    let t = trees();
    let (green, red) = (t.green.0.path(), t.red.0.path());
    for command in [
        format!("cd {green} && git -C {red} diff > d.patch"),
        format!("cd {green} && env -C {red} git diff > d.patch"),
        format!("cd {green} && git -C {red} diff > $PWD/d.patch"),
    ] {
        let out = stop_after(&t.session.root, &[&command]);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
    for command in [
        format!("cd {red} && git -C {green} diff > d.patch"),
        format!("cd {red} && env -C {green} git diff > d.patch"),
        format!("cd {red} && env -C {green} git -C . diff > d.patch"),
    ] {
        assert_blocks_on(&stop_after(&t.session.root, &[&command]), &t.red.0);
    }
}

#[test]
fn each_for_loop_applies_its_words_to_its_own_body() {
    let t = trees();
    let (green, red) = (t.green.0.path(), t.red.0.path());
    let run = |words: &str, verb: &str| format!("for w in {words}; do git -C $w {verb}; done");
    for command in [
        format!("{}; {}", run(red, "add -A"), run(green, "add -A")),
        format!("{}; {}", run(green, "add -A"), run(red, "add -A")),
        format!("w=; {}", run(red, "add -A")),
        format!("w={green}; {}", run(red, "add -A")),
    ] {
        assert_blocks_on(&stop_after(&t.session.root, &[&command]), &t.red.0);
    }
    let command = format!("{}; {}", run(green, "add -A"), run(red, "log"));
    let out = stop_after(&t.session.root, &[&command]);
    assert!(out.is_allow(), "{command}: {}", out.stdout);
}

#[test]
fn loop_words_past_the_cap_are_logged() {
    let session = Repo::new(true);
    let words: Vec<String> = (0..65).map(|i| format!("w{i}")).collect();
    let command = format!("for w in {}; do echo $w; done", words.join(" "));
    let input = json!({ "command": command });
    let tr = recorded(&[("Bash", input, Some(&session.root), None)]);
    let event = json!({
        "hook_event_name": "SubagentStop",
        "stop_hook_active": false,
        "cwd": session.root,
        "agent_transcript_path": tr,
    });
    let guard = Guard::new();
    assert!(guard.run(&["subagent-stop"], &event.to_string()).is_allow());
    let log = guard.log();
    assert_eq!(log[0]["code"], "subagent-stop-long-loop", "{log:?}");
    let _ = std::fs::remove_file(tr);
}

#[test]
fn quoted_words_that_look_like_redirects_are_operands() {
    let t = trees();
    let red = t.red.0.path();
    for command in [
        format!("cd {red} && sd '<b>' '<i>' a.txt"),
        format!("cd {red} && sd '>' x a.txt"),
        format!("cd {red} && perl -pi -e '>x' a.txt"),
    ] {
        assert_blocks_on(&stop_after(&t.session.root, &[&command]), &t.red.0);
    }
}

#[test]
fn a_shell_write_to_an_ignored_path_is_no_evidence() {
    let session = Repo::new(true);
    let Worktree(red) = session.worktree();
    red.dirty();
    let w = red.path();
    for command in [
        format!("echo x > {w}/k.secret"),
        format!("touch {w}/new/k.secret"),
        format!("cd {w} && rm k.secret"),
    ] {
        let out = stop_after(&session.root, &[&command]);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
    // So it does not hide a dirty cwd either.
    session.dirty();
    let ignored = format!("echo x > {w}/k.secret");
    assert_blocks_on(&stop_after(&session.root, &[&ignored]), &session);
}

#[test]
fn a_shell_write_to_a_tracked_file_matching_an_ignore_rule_counts() {
    let session = Repo::with_files(true, &["k.secret"]);
    let Worktree(wt) = session.worktree();
    wt.dirty();
    let command = format!("echo x > {}/k.secret", wt.path());
    assert_blocks_on(&stop_after(&session.root, &[&command]), &wt);
}
