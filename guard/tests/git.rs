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
use std::path::{Path, PathBuf};
use std::process::Command;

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

/// A clone of a throwaway origin (so `origin/HEAD` is `main`) plus a linked worktree.
struct Fixture {
    base: PathBuf,
    root: PathBuf,
    worktree: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let base = std::env::temp_dir().join(format!("agent-guard-git-{}", unique()));
        let origin = base.join("origin");
        let seed = base.join("seed");
        std::fs::create_dir_all(&seed).unwrap();
        git(&seed, &["init", "-b", "main"]);
        git(&seed, &["commit", "--allow-empty", "-m", "init"]);
        let status = Command::new("git")
            .args(["clone", "--bare"])
            .arg(&seed)
            .arg(&origin)
            .status()
            .unwrap();
        assert!(status.success());
        let root = base.join("root");
        let status = Command::new("git")
            .arg("clone")
            .arg(&origin)
            .arg(&root)
            .status()
            .unwrap();
        assert!(status.success());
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
        Self {
            base,
            root,
            worktree,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn run(guard: &Guard, cwd: &Path, command: &str) -> common::Output {
    let event = json!({
        "tool_name": "Bash",
        "tool_input": {"command": command},
        "cwd": cwd,
        "session_id": "s",
    });
    guard.run(&["pre-tool-use"], &event.to_string())
}

fn blocked(guard: &Guard, cwd: &Path, command: &str, rule: &str) {
    let out = run(guard, cwd, command);
    assert_eq!(out.decision().as_deref(), Some("deny"), "{command}");
    assert!(out.reason().contains(rule), "{command}: {}", out.reason());
}

fn passes(guard: &Guard, cwd: &Path, command: &str) {
    let out = run(guard, cwd, command);
    assert!(out.is_allow(), "{command}: {}", out.stdout);
}

#[test]
fn root_commit_is_refused_in_every_form() {
    let (g, f) = (Guard::new(), Fixture::new());
    for cmd in [
        "git commit -m x",
        "rtk git commit -m x",
        "git add -A && git commit -m x",
        "FOO=1 git commit --amend",
        "bash -c 'git commit -m x'",
    ] {
        blocked(&g, &f.root, cmd, "git-root-commit");
    }
    let to_root = f.root.to_str().unwrap();
    blocked(
        &g,
        &f.worktree,
        &format!("git -C {to_root} commit -m x"),
        "git-root-commit",
    );
    blocked(
        &g,
        &f.worktree,
        &format!("cd {to_root} && git commit -m x"),
        "git-root-commit",
    );
}

#[test]
fn commit_in_a_worktree_or_outside_a_repo_passes() {
    let (g, f) = (Guard::new(), Fixture::new());
    passes(&g, &f.worktree, "git commit -m x");
    passes(&g, &f.worktree, "rtk git commit -m x");
    passes(
        &g,
        &f.root,
        &format!("cd {} && git commit -m x", f.worktree.display()),
    );
    passes(
        &g,
        &f.root,
        &format!("git -C {} commit -m x", f.worktree.display()),
    );
    passes(&g, &f.base, "git commit -m x");
}

#[test]
fn root_switch_off_base_is_refused() {
    let (g, f) = (Guard::new(), Fixture::new());
    for cmd in [
        "git switch feat/x",
        "git switch -c new",
        "git checkout feat/x",
        "git checkout -b new",
        "rtk git switch feat/x",
        "git fetch && git switch feat/x",
    ] {
        blocked(&g, &f.root, cmd, "git-root-switch");
    }
}

#[test]
fn switching_in_a_worktree_or_back_to_base_passes() {
    let (g, f) = (Guard::new(), Fixture::new());
    passes(&g, &f.worktree, "git switch -c other");
    passes(&g, &f.worktree, "git checkout main");
    passes(&g, &f.root, "git switch main");
    passes(&g, &f.root, "git checkout main");
    passes(&g, &f.root, "git checkout -- somefile");
    passes(&g, &f.root, "git checkout somefile");
    passes(&g, &f.root, "git checkout HEAD -- somefile");
    passes(&g, &f.root, "git checkout feat/x -- a.txt b.txt");
}

#[test]
fn pushing_the_base_is_refused_from_anywhere() {
    let (g, f) = (Guard::new(), Fixture::new());
    for cwd in [&f.root, &f.worktree] {
        for cmd in [
            "git push origin main",
            "git push origin HEAD:main",
            "git push origin feat/x:refs/heads/main",
            "git push --all",
            "rtk git push origin main",
            "cd . && git push origin main",
        ] {
            blocked(&g, cwd, cmd, "git-push-base");
        }
    }
    blocked(&g, &f.root, "git push", "git-push-base");
    blocked(&g, &f.root, "git push origin HEAD", "git-push-base");
    blocked(
        &g,
        &f.base,
        &format!("git -C {} push origin main", f.worktree.display()),
        "git-push-base",
    );
}

#[test]
fn feature_pushes_pass() {
    let (g, f) = (Guard::new(), Fixture::new());
    passes(&g, &f.worktree, "git push");
    passes(&g, &f.worktree, "git push -u origin feat/x");
    passes(&g, &f.worktree, "git push origin HEAD");
    passes(&g, &f.worktree, "git push --force-with-lease");
    passes(&g, &f.worktree, "git push --force-with-lease origin feat/x");
    passes(
        &g,
        &f.worktree,
        "rtk git push --force-with-lease=feat/x --force-if-includes",
    );
}

#[test]
fn plain_force_push_is_refused() {
    let (g, f) = (Guard::new(), Fixture::new());
    for cmd in [
        "git push --force",
        "git push -f origin feat/x",
        "git push -uf origin feat/x",
        "git push origin +feat/x",
        "git push origin feat/x --force",
        "rtk git push --force",
        "git add . && git push -f",
    ] {
        blocked(&g, &f.worktree, cmd, "git-force-push");
    }
}

#[test]
fn rtk_wrappers_do_not_hide_a_command() {
    let (g, f) = (Guard::new(), Fixture::new());
    for cmd in [
        "rtk git push --force origin feat/x",
        "rtk err git push --force origin feat/x",
        "rtk test git push --force origin feat/x",
        "rtk summary git push --force origin feat/x",
        "rtk err 'git push --force origin feat/x'",
        "rtk -v test --skip-env 'ls && git push --force origin feat/x'",
        "rtk summary --shell bash 'git push --force origin feat/x'",
        "rtk err -- git push --force origin feat/x",
        "rtk run 'git push --force origin feat/x' 2>&1",
        "rtk err 'git push --force origin feat/x' > /tmp/log",
        "rtk err git -c core.pager=cat push --force origin feat/x",
    ] {
        blocked(&g, &f.worktree, cmd, "git-force-push");
    }
    for cmd in [
        "rtk err cargo build",
        "rtk test cargo test",
        "rtk summary 'cargo build' 2>&1",
        "rtk err grep -c push src/main.rs",
    ] {
        passes(&g, &f.worktree, cmd);
    }
}

#[test]
fn reset_hard_is_refused() {
    let (g, f) = (Guard::new(), Fixture::new());
    for cmd in [
        "git reset --hard",
        "git reset --hard origin/main",
        "rtk git reset --hard HEAD~1",
        "ls && git reset HEAD --hard",
    ] {
        blocked(&g, &f.worktree, cmd, "git-reset-hard");
    }
    passes(&g, &f.worktree, "git reset --soft HEAD~1");
    passes(&g, &f.worktree, "git reset HEAD file");
}

#[test]
fn clean_force_is_refused_but_a_dry_run_passes() {
    let (g, f) = (Guard::new(), Fixture::new());
    for cmd in [
        "git clean -f",
        "git clean -fd",
        "git clean -xdf",
        "git clean --force",
        "rtk git clean -fdx",
    ] {
        blocked(&g, &f.worktree, cmd, "git-clean");
    }
    passes(&g, &f.worktree, "git clean -n");
    passes(&g, &f.worktree, "git clean -nd");
    passes(&g, &f.worktree, "git clean -fn");
    passes(&g, &f.worktree, "git clean --dry-run");
}

#[test]
fn bare_stash_and_pop_are_refused() {
    let (g, f) = (Guard::new(), Fixture::new());
    for cmd in [
        "git stash",
        "git stash -u",
        "git stash pop",
        "git stash pop stash@{1}",
        "git stash push",
        "git stash push -u",
        "git stash save",
        "rtk git stash",
        "git add -A && git stash && git checkout x",
    ] {
        blocked(&g, &f.worktree, cmd, "git-stash");
    }
}

#[test]
fn transparent_wrappers_do_not_hide_the_command() {
    let (g, f) = (Guard::new(), Fixture::new());
    for (cmd, rule) in [
        ("env git push --force origin feat/x", "git-force-push"),
        ("env -i FOO=1 git push origin main", "git-push-base"),
        ("command git push --force origin feat/x", "git-force-push"),
        ("exec git reset --hard", "git-reset-hard"),
        ("nohup git clean -fd", "git-clean"),
        ("nice -n 5 git stash", "git-stash"),
        ("timeout 30 git push origin main", "git-push-base"),
        ("/usr/bin/env git stash pop", "git-stash"),
        ("bash $OPTS -c 'git push --force'", "git-force-push"),
        ("env -S 'X=1 Y=2' git push --force", "git-force-push"),
    ] {
        blocked(&g, &f.worktree, cmd, rule);
    }
    passes(&g, &f.worktree, "env git status");
}

#[test]
fn groups_loops_and_conditionals_do_not_hide_the_command() {
    let (g, f) = (Guard::new(), Fixture::new());
    for (cmd, rule) in [
        ("(git push --force origin feat/x)", "git-force-push"),
        ("{ git push --force origin feat/x; }", "git-force-push"),
        ("for f in a b; do git reset --hard; done", "git-reset-hard"),
        ("if true; then git clean -fd; fi", "git-clean"),
        ("(cd sub && git stash)", "git-stash"),
    ] {
        blocked(&g, &f.worktree, cmd, rule);
    }
    passes(&g, &f.worktree, "(git status)");
}

#[test]
fn a_closed_subshell_does_not_move_later_commands() {
    let (g, f) = (Guard::new(), Fixture::new());
    blocked(
        &g,
        &f.root,
        "(cd /tmp && ls); git commit -m x",
        "git-root-commit",
    );
    blocked(&g, &f.root, "(cd /tmp); git commit -m x", "git-root-commit");
    blocked(
        &g,
        &f.root,
        "(cd /tmp); git checkout -b feat",
        "git-root-switch",
    );
}

#[test]
fn tagged_stash_forms_pass() {
    let (g, f) = (Guard::new(), Fixture::new());
    passes(&g, &f.worktree, "git stash save my-tag");
    passes(&g, &f.worktree, "git stash save -u my-tag");
    passes(&g, &f.worktree, "git stash push -u -m tag");
    passes(&g, &f.worktree, "git stash apply 0123abc");
    passes(&g, &f.worktree, "git stash list --format='%H %gs'");
    passes(&g, &f.worktree, "git stash drop stash@{2}");
    passes(&g, &f.worktree, "git stash -m tag");
    passes(&g, &f.worktree, "git stash --message tag");
    passes(&g, &f.worktree, "git stash push --message=tag");
    passes(&g, &f.worktree, "git stash push -um tag");
}

#[test]
fn non_git_and_other_verbs_pass() {
    let (g, f) = (Guard::new(), Fixture::new());
    for cmd in [
        "ls",
        "git status",
        "git log --oneline",
        "git diff",
        "git fetch origin",
        "gh pr create",
        "echo git commit",
    ] {
        passes(&g, &f.root, cmd);
    }
}

#[test]
fn heredoc_text_is_data_unless_a_shell_reads_it() {
    let (g, f) = (Guard::new(), Fixture::new());
    passes(
        &g,
        &f.root,
        "cat > /tmp/x <<'EOF'\ngit commit -m x\ngit push --force origin main\nEOF",
    );
    for cmd in [
        "bash <<'EOF'\ngit commit -m x\nEOF",
        "git commit -F - <<'EOF'\nfeat: a -> b\nEOF",
        "git commit -m \"$(cat <<'EOF'\nit's a -> b\nEOF\n)\"",
    ] {
        blocked(&g, &f.root, cmd, "git-root-commit");
    }
}

#[test]
fn as_agent_is_judged_by_the_command_it_runs() {
    let (g, f) = (Guard::new(), Fixture::new());
    for (dir, cmd, rule) in [
        (
            &f.root,
            "as-agent author git commit -m x",
            "git-root-commit",
        ),
        (
            &f.root,
            "as-agent author git switch -c y",
            "git-root-switch",
        ),
        (
            &f.worktree,
            "as-agent author git push origin main",
            "git-push-base",
        ),
        (
            &f.worktree,
            "as-agent author git push -f origin feat/x",
            "git-force-push",
        ),
        (
            &f.worktree,
            "rtk as-agent author git push --force",
            "git-force-push",
        ),
        (
            &f.worktree,
            "bash -c 'as-agent author git reset --hard'",
            "git-reset-hard",
        ),
    ] {
        blocked(&g, dir, cmd, rule);
    }
    for (dir, cmd) in [
        (&f.worktree, "as-agent author git commit -m x"),
        (&f.worktree, "as-agent author git push -u origin feat/x"),
        (
            &f.worktree,
            "as-agent author git push --force-with-lease origin feat/x",
        ),
        (&f.root, "as-agent author git fetch"),
        (&f.root, "as-agent whoami"),
    ] {
        passes(&g, dir, cmd);
    }
}

#[test]
fn a_cd_that_runs_in_a_subshell_does_not_move_later_commands() {
    let (g, f) = (Guard::new(), Fixture::new());
    let out = f.base.display();
    for cmd in [
        "cd OUT | git commit -m x",
        "cd OUT | cat; git commit -m x",
        "cd OUT |& cat; git commit -m x",
        "cd OUT |\ncat\ngit commit -m x",
        "cd OUT & git commit -m x",
        "{ cd OUT; } | cat; git commit -m x",
        "{ cd OUT; ls; } |& cat; git commit -m x",
        "(ls) | cd OUT | cat; git commit -m x",
        "if true; then cd OUT; fi | cat; git commit -m x",
        "cd OUT && sleep 1 & git commit -m x",
        "cd OUT || true &\ngit commit -m x",
        "{ cd OUT && ls; } & git commit -m x",
    ] {
        let cmd = cmd.replace("OUT", &out.to_string());
        blocked(&g, &f.root, &cmd, "git-root-commit");
    }
}

#[test]
fn a_cd_that_moves_the_shell_still_does() {
    let (g, f) = (Guard::new(), Fixture::new());
    let out = f.base.display();
    for cmd in [
        "cd OUT && git commit -m x",
        "cd OUT &&\ngit commit -m x",
        "cd OUT; git commit -m x",
        "true | cd OUT; git commit -m x",
        "true |& cd OUT && git commit -m x",
        "sleep 1 & cd OUT && git commit -m x",
        "cd OUT 2>&1; git commit -m x",
        "cd OUT >&2 && git commit -m x",
        "cd OUT &>/dev/null; git commit -m x",
        "{ cd OUT; ls; } && git commit -m x",
        "{ cd OUT; git commit -m x; } | cat",
        "{ cd OUT; true | cat; git commit -m x; }",
        "cd OUT && git commit -m x | cat",
        "cd OUT && git commit -m x &",
    ] {
        let cmd = cmd.replace("OUT", &out.to_string());
        passes(&g, &f.root, &cmd);
    }
}

#[test]
fn a_prefix_assignment_is_not_seen_by_its_own_cd() {
    let (g, f) = (Guard::new(), Fixture::new());
    let out = f.base.display();
    blocked(
        &g,
        &f.root,
        &format!(r#"GUARD_UNSET={out} cd "$GUARD_UNSET"; git commit -m x"#),
        "git-root-commit",
    );
    passes(
        &g,
        &f.root,
        &format!(r#"GUARD_UNSET={out}; cd "$GUARD_UNSET"; git commit -m x"#),
    );
}

#[test]
fn sudo_or_a_redirect_in_front_does_not_hide_a_command() {
    let (g, f) = (Guard::new(), Fixture::new());
    let prefixes = [
        "sudo ",
        "sudo -u me ",
        "sudo -n ",
        "sudo --user=me ",
        "sudo X=1 ",
        "sudo -- ",
        "sudo -u me sudo ",
        "sudo -Hu me ",
        "sudo -nu me X=1 ",
        "2>/dev/null ",
        "> /tmp/log sudo ",
    ];
    let rows = [
        (
            &f.worktree,
            "push --force",
            "push --force-with-lease",
            "git-force-push",
        ),
        (
            &f.worktree,
            "push origin main",
            "push origin feat/x",
            "git-push-base",
        ),
        (
            &f.worktree,
            "reset --hard",
            "reset --soft HEAD~1",
            "git-reset-hard",
        ),
        (&f.worktree, "clean -fd", "clean -n", "git-clean"),
        (&f.worktree, "stash", "stash list", "git-stash"),
        (&f.root, "commit -m x", "status", "git-root-commit"),
        (&f.root, "switch feat/x", "switch main", "git-root-switch"),
    ];
    for (dir, refused, allowed, rule) in rows {
        for prefix in prefixes {
            blocked(&g, dir, &format!("{prefix}git {refused}"), rule);
            passes(&g, dir, &format!("{prefix}git {allowed}"));
        }
        for infix in ["git 2>/dev/null ", "git > /tmp/log ", "git 2>&1 "] {
            blocked(&g, dir, &format!("{infix}{refused}"), rule);
            passes(&g, dir, &format!("{infix}{allowed}"));
        }
    }
    let through_c = format!("sudo git -C {} commit -m x", f.root.display());
    blocked(&g, &f.worktree, &through_c, "git-root-commit");
}

#[test]
fn a_redirect_after_the_verb_is_not_one_of_its_arguments() {
    let (g, f) = (Guard::new(), Fixture::new());
    for command in ["git push > /tmp/log", "git push 2> /tmp/log origin"] {
        blocked(&g, &f.root, command, "git-push-base");
        passes(&g, &f.worktree, command);
    }
    blocked(
        &g,
        &f.root,
        "git switch > /tmp/log feat/x",
        "git-root-switch",
    );
    passes(&g, &f.root, "git switch > /tmp/log main");
    passes(&g, &f.worktree, "git stash 2>/dev/null list");
    blocked(&g, &f.worktree, "git stash 2>/dev/null", "git-stash");
}

#[test]
fn only_a_c_before_the_script_name_takes_a_command() {
    let (g, f) = (Guard::new(), Fixture::new());
    for command in [
        "bash -c 'git push --force'",
        "bash -o pipefail -c 'git push --force'",
        "bash -eo pipefail -c 'git push --force'",
        "bash --norc -lc 'git push --force'",
        "bash 2>&1 -c 'git push --force'",
    ] {
        blocked(&g, &f.worktree, command, "git-force-push");
    }
    passes(&g, &f.worktree, "bash run.sh -c 'git push --force'");
}
