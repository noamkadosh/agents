//! The read-only rule takes a redirect word for a redirect, not for a file the command changes.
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
use std::path::{Path, PathBuf};
use std::process::Command;

/// `repo`, a linked worktree as agents use, beside its main checkout.
struct Repo(PathBuf);

impl Repo {
    fn new() -> Self {
        let base = std::env::temp_dir().join(format!("agent-guard-rw-{}", unique()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let git = |args: &[&str]| {
            let status = Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(args)
                .current_dir(&base)
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?}");
        };
        git(&["init", "-q", "root"]);
        git(&["-C", "root", "commit", "-q", "--allow-empty", "-m", "i"]);
        git(&["-C", "root", "worktree", "add", "-q", "-b", "wt", "../repo"]);
        Self(base)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(cwd: &Path, command: &str) -> common::Output {
    let event = serde_json::json!({
        "tool_name": "Bash",
        "tool_input": { "command": command },
        "cwd": cwd,
        "agent_type": "reviewer",
        "session_id": "s",
    });
    Guard::new().run(&["pre-tool-use"], &event.to_string())
}

#[test]
fn a_redirect_word_is_not_a_file_the_command_changes() {
    let base = Repo::new();
    let repo = base.0.join("repo");
    for command in [
        "cp README.md /tmp/x 2>/dev/null",
        "cp README.md /tmp/x > /dev/null",
        "rm -f /tmp/x 2>/dev/null",
        "mv /tmp/x /tmp/y 2>/dev/null",
        "echo y | tee /tmp/x 2>/dev/null",
        "sed -i s/a/b/ /tmp/x 2>/dev/null",
    ] {
        let out = run(&repo, command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
    for command in [
        "cp /tmp/x README.md 2>/dev/null",
        "cp /tmp/x README.md > /tmp/log",
        "rm README.md 2>/dev/null",
        "sed -i s/a/b/ README.md 2>/dev/null",
        "rm -f /tmp/x > README.md",
        "echo x > README.md",
    ] {
        let out = run(&repo, command);
        assert_eq!(
            out.decision().as_deref(),
            Some("deny"),
            "{command}: {}",
            out.stdout
        );
    }
}

#[test]
fn a_process_substitution_and_a_closing_parenthesis_name_no_file() {
    let base = Repo::new();
    let repo = base.0.join("repo");
    for command in [
        "ls | tee >(wc -l)",
        "ls > >(cat)",
        "diff <(ls) <(ls -a)",
        "echo $(ls 2>&1)",
        r#"echo "$(ls 2>&1)""#,
        "x=$(ls 2>/dev/null)",
    ] {
        let out = run(&repo, command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
    for command in [
        "ls | tee out.log",
        "ls | tee out.log >(wc -l)",
        "ls | tee >(rm README.md)",
        "ls | tee >(cat > README.md)",
        "cat <(rm README.md)",
        "echo $(ls > README.md)",
        "echo $(ls 2>README.md)",
    ] {
        let out = run(&repo, command);
        assert_eq!(
            out.decision().as_deref(),
            Some("deny"),
            "{command}: {}",
            out.stdout
        );
    }
}

#[test]
fn every_word_of_a_process_substitution_stays_out_of_the_files() {
    let base = Repo::new();
    let repo = base.0.join("repo");
    for command in [
        "ls | tee >(grep x)",
        "ls > >(grep -c x)",
        "x=`ls 2>&1`",
        "echo $(ls >& 2)",
    ] {
        let out = run(&repo, command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
    for command in [
        "ls | tee >(grep x) out.log",
        "ls | tee >(grep '(') out.log",
        "echo $(ls 2>&1) > out.log",
        "echo $(ls 2>&out.log)",
    ] {
        let out = run(&repo, command);
        assert_eq!(
            out.decision().as_deref(),
            Some("deny"),
            "{command}: {}",
            out.stdout
        );
    }
}

#[test]
fn a_scratch_file_named_through_a_substitution_is_still_scratch() {
    let base = Repo::new();
    let repo = base.0.join("repo");
    for command in [
        r#"d=$(mktemp -d); cp README.md "$d/copy""#,
        "echo '>(rm README.md)'",
    ] {
        let out = run(&repo, command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
}

#[test]
fn a_printing_sed_writes_where_its_redirect_goes() {
    let base = Repo::new();
    let repo = base.0.join("repo");
    let out_of_repo = base.0.join("scratch.txt");
    for command in [
        format!("sed s/a/b/ x > {}", out_of_repo.display()),
        "sed s/a/b/ x 2>/dev/null".to_string(),
        "sed -n '1,5p' README.md | head".to_string(),
        "sed 's/a/>/' README.md 2>&1".to_string(),
    ] {
        let out = run(&repo, &command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
    for command in [
        "sed s/a/b/ x > file",
        "sed s/a/b/ x >> file",
        "sed -n 1p x 2> err.log",
        "bash -c 'sed s/a/b/ x' > file",
        "sed s/a/b/ x > $(date).log",
    ] {
        let out = run(&repo, command);
        assert_eq!(
            out.decision().as_deref(),
            Some("deny"),
            "{command}: {}",
            out.stdout
        );
    }
}

#[test]
fn a_reading_git_config_passes() {
    let base = Repo::new();
    let repo = base.0.join("repo");
    for command in [
        "git config user.name",
        "git config get user.name",
        "git config get --all --show-names --regexp user",
        "git config list",
        "git config list --show-origin --show-scope",
        "git config -l",
        "git config --list --name-only",
        "git config -lz",
        "git config --global --list",
        "git config --global user.name",
        "git config --file x.ini user.name",
        "git config -f x.ini --get a.b",
        "git config --file=x.ini get a.b",
        "git config --blob HEAD:.gitmodules --list",
        "git config -z --get-all a.b",
        "git config --get a.b '^x'",
        "git config --get-regexp '^alias\\.'",
        "git config --get-urlmatch http https://example.com",
        "git config --get-color color.x red",
        "git config --get-colorbool color.ui true",
        "git config --type=bool core.bare",
        "git config --type bool --get core.bare",
        "git config --bool core.bare",
        "git config --default main init.defaultBranch",
        "git config --default=main --get init.defaultBranch",
        "git config --includes --worktree a.b",
        "git config user.name 2>/dev/null",
        "git config user.name > /dev/null 2>&1",
        "git -c x=y log",
        "git -c core.pager=cat config --list",
    ] {
        let out = run(&repo, command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
}

#[test]
fn a_changing_git_config_is_refused_everywhere() {
    let base = Repo::new();
    let repo = base.0.join("repo");
    for command in [
        "git config user.name x",
        "git config user.name x '^y'",
        "git config core.editor --list",
        "git config --global user.name x",
        "git config --file /tmp/x.ini a.b c",
        "git config --type bool core.bare true",
        "git config set user.name x",
        "git config set --append a.b c",
        "git config unset user.name",
        "git config edit",
        "git config --global edit",
        "git config rename-section a b",
        "git config remove-section a",
        "git config -e",
        "git config --global --edit",
        "git config --add a.b c",
        "git config --unset a.b",
        "git config --unset-all a.b",
        "git config --replace-all a.b c",
        "git config --rename-section a b",
        "git config --remove-section a",
        "git config --unse a.b",
        "git -C /tmp config user.name x",
        "sudo git config --system a.b c",
        "bash -c 'git config a.b c'",
    ] {
        for cwd in [&repo, &base.0] {
            let out = run(cwd, command);
            assert_eq!(
                out.decision().as_deref(),
                Some("deny"),
                "{command}: {}",
                out.stdout
            );
            assert!(out.stdout.contains("git config get"), "{}", out.stdout);
        }
    }
}

fn expect(passing: &[&str], refused: &[&str]) {
    let base = Repo::new();
    let repo = base.0.join("repo");
    for command in passing {
        let out = run(&repo, command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
    for command in refused {
        let out = run(&repo, command);
        assert_eq!(
            out.decision().as_deref(),
            Some("deny"),
            "{command}: {}",
            out.stdout
        );
    }
}

#[test]
fn a_process_substitution_split_by_its_own_words_hides_no_operand() {
    expect(
        &[
            "ls | tee >(wc -l)",
            "ls | tee >(grep x >&2)",
            "ls | tee >(grep x | wc -l) /tmp/x",
            "cp <(sort a | uniq) /tmp/x",
            "rm <(ls 2>/dev/null) /tmp/x",
        ],
        &[
            "ls | tee >(grep x >&2) build.log",
            "tee >(grep x 2>/dev/null) README.md",
            "ls | tee >(grep x | wc -l) out.log",
            "ls | tee >(cat; wc) out.log",
            "cp <(sort a | uniq) out",
            "rm <(ls 2>/dev/null) README.md",
            "echo $(ls | tee >(cat; wc) out.log)",
        ],
    );
}

#[test]
fn a_double_quoted_process_substitution_is_text() {
    expect(
        &[r#"rg ">(git push)" src"#, r#"rg "<(rm README.md)" ."#],
        &["cat <(git push)", "ls > >(git push)"],
    );
}

#[test]
fn the_backtick_that_closes_a_substitution_is_not_part_of_a_target() {
    expect(
        &[
            "x=`git log 2>/dev/null`",
            "x=`git log > /dev/null`",
            "x=`ls > /tmp/x`",
        ],
        &["x=`git log 2>err.log`", "x=`ls > README.md`"],
    );
}

#[test]
fn a_git_config_name_built_by_a_substitution_is_still_read() {
    expect(
        &[
            "git config branch.$(git branch --show-current).remote",
            "git config branch.`git branch --show-current`.remote",
            r#"git config "branch.$(git branch --show-current).remote""#,
        ],
        &[
            "git config branch.$(git branch --show-current).remote origin",
            "git config branch.`git branch --show-current`.remote origin",
            "echo $(git config user.name x)",
        ],
    );
}

#[test]
fn clustered_sudo_flags_hide_no_write() {
    expect(
        &["sudo -Hu me cat README.md", "sudo -Hu me rm /tmp/x"],
        &["sudo -Hu me rm README.md", "sudo -nu me rm README.md"],
    );
}

#[test]
fn a_mktemp_directory_stays_scratch_beside_a_process_substitution() {
    let base = Repo::new();
    let repo = base.0.join("repo");
    let harmless = [
        r#"cat README.md > "$d/a""#,
        r#"git show HEAD:a > "$d/a""#,
        r#"cp README.md "$d/a""#,
        r#"cp <(git show HEAD:a) "$d/a""#,
        r#"ls | tee "$d/log""#,
        r#"ls | tee >(wc -l) "$d/log""#,
        r#"diff <(jq . a 2>"$d/err") <(jq . b)"#,
        r#"rm -f "$d/a""#,
        r#"sed -i s/a/b/ "$d/a""#,
    ];
    for target in ["d=$(mktemp -d)", r#"d="$(mktemp -d)""#, "d=/tmp/x"] {
        for command in harmless {
            let command = format!("{target}; {command}");
            let out = run(&repo, &command);
            assert!(out.is_allow(), "{command}: {}", out.stdout);
        }
    }
    let inside = repo.display();
    for command in [
        r#"d=$(mktemp -d); cp <(ls) "$d/../a""#.to_string(),
        r#"d="$(mktemp -d)"; ls > "$d/$(cat t)""#.to_string(),
        r#"d="$(mktemp -d)"; ls > "$d$(cat t)""#.to_string(),
        format!(r#"d=$(mktemp -d -p {inside}); cp <(ls) "$d/a""#),
        format!(r#"d="$(mktemp -d --tmpdir={inside})"; ls > "$d/a""#),
        format!(r#"d="$(mktemp -d {inside}/XXXX)"; ls > "$d/a""#),
        r#"d="$(mktemp -d XXXX)"; ls > "$d/a""#.to_string(),
    ] {
        let out = run(&repo, &command);
        assert_eq!(
            out.decision().as_deref(),
            Some("deny"),
            "{command}: {}",
            out.stdout
        );
    }
}

#[test]
fn a_backtick_is_cut_from_a_target_only_where_it_closes() {
    expect(
        &[
            "cat `git rev-parse --show-toplevel 2>/dev/null`/README.md",
            "cp `cat /tmp/t` /tmp/y",
            "cp `ls /tmp/a` /tmp/b/c 2>/dev/null",
            "echo `ls; cp README.md /tmp/y`",
        ],
        &[
            "cp /tmp/x `cat /tmp/t`",
            "mv /tmp/x `cat /tmp/t`",
            "echo x > `cat /tmp/t`",
            "echo x > /tmp/`cat t`/../f",
            "cat `git rev-parse HEAD`>README.md",
        ],
    );
}

#[test]
fn a_quoted_value_that_looks_like_a_redirect_is_still_a_value() {
    expect(
        &[
            "git config user.email 2>/dev/null",
            "git config user.email > /tmp/x",
            "git config user.email 2>&1 | cat",
            "rtk git config user.email 2>/dev/null",
            "git -C . config user.email >/dev/null",
        ],
        &[
            r#"git config user.email "<me@x>""#,
            r#"git -C . config user.email "<me@x>" 2>/dev/null"#,
            r#"rtk git config user.email "<me@x>""#,
            r#"sudo git config user.email "<me@x>""#,
            "git config user.name '>x'",
        ],
    );
}
