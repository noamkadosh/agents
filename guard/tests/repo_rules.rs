//! Per-repo rules file: `.claude/agent-guard.toml` at the repo toplevel.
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
use common::Guard;
use serde_json::json;

fn repo(rules: &str) -> tempdir::Dir {
    tempdir::Dir::new(rules)
}

mod tempdir {
    use super::common::unique;

    pub struct Dir(pub std::path::PathBuf);
    impl Dir {
        pub fn new(rules: &str) -> Self {
            let p = std::env::temp_dir().join(format!("agent-guard-repo-{}", unique()));
            std::fs::create_dir_all(p.join(".git")).unwrap();
            std::fs::create_dir_all(p.join(".claude")).unwrap();
            std::fs::write(p.join(".claude/agent-guard.toml"), rules).unwrap();
            Dir(p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

fn bash(guard: &Guard, dir: &std::path::Path, command: &str) -> common::Output {
    let event = json!({
        "tool_name": "Bash",
        "tool_input": { "command": command },
        "cwd": dir,
    });
    guard.run(&["pre-tool-use"], &event.to_string())
}

const RULES: &str = r#"
[[rule]]
pattern = '^pnpm dlx\b'
decision = "deny"
reason = "use the lockfile"

[[rule]]
pattern = '^make deploy\b'
decision = "ask"
reason = "deploys need a human"
"#;

#[test]
fn deny_and_ask_rows_match_plain_wrapped_and_chained_forms() {
    let guard = Guard::new();
    let r = repo(RULES);
    for (cmd, decision, id) in [
        ("pnpm dlx foo", "deny", "repo:1"),
        ("echo hi && pnpm dlx foo", "deny", "repo:1"),
        ("bash -c 'pnpm dlx foo'", "deny", "repo:1"),
        ("make deploy prod", "ask", "repo:2"),
    ] {
        let out = bash(&guard, &r.0, cmd);
        assert_eq!(out.decision().as_deref(), Some(decision), "{cmd}");
        assert!(out.reason().contains(id), "{cmd}: {}", out.reason());
    }
    assert!(bash(&guard, &r.0, "pnpm install").is_allow());
}

#[test]
fn rules_apply_from_a_subdirectory_of_the_repo() {
    let guard = Guard::new();
    let r = repo(RULES);
    std::fs::create_dir_all(r.0.join("a/b")).unwrap();
    let out = bash(&guard, &r.0.join("a/b"), "pnpm dlx foo");
    assert_eq!(out.decision().as_deref(), Some("deny"));
}

#[test]
fn malformed_file_asks_with_the_parse_error() {
    let guard = Guard::new();
    for bad in [
        "[[rule]\npattern =",
        "[[rule]]\npattern = '('\ndecision = \"deny\"\nreason = \"x\"",
        "[[rule]]\npattern = 'x'\ndecision = \"allow\"\nreason = \"x\"",
    ] {
        let r = repo(bad);
        let out = bash(&guard, &r.0, "ls");
        assert_eq!(out.decision().as_deref(), Some("ask"), "{bad}");
        assert!(out.reason().contains("malformed"), "{}", out.reason());
        assert!(!out.reason().contains("Don't retry"), "{}", out.reason());
    }
}

#[test]
fn a_file_that_cannot_be_read_is_logged_and_the_call_goes_ahead() {
    let guard = Guard::new();
    let r = repo("");
    let file = r.0.join(".claude/agent-guard.toml");
    std::fs::remove_file(&file).unwrap();
    assert!(bash(&guard, &r.0, "ls").is_allow());
    assert!(
        guard.log().is_empty(),
        "a repo without the file is no warning"
    );

    // A file where the `.claude` folder would be: there is no rules file either.
    let dir = r.0.join(".claude");
    std::fs::remove_dir(&dir).unwrap();
    std::fs::write(&dir, "").unwrap();
    assert!(bash(&guard, &r.0, "ls").is_allow());
    assert!(guard.log().is_empty(), "{:?}", guard.log());
    std::fs::remove_file(&dir).unwrap();
    std::fs::create_dir(&dir).unwrap();

    // A folder in the file's place: it exists and cannot be read.
    std::fs::create_dir(&file).unwrap();
    assert!(bash(&guard, &r.0, "ls").is_allow());

    let log = guard.log();
    assert_eq!(log.len(), 1, "{log:?}");
    assert_eq!(log[0]["kind"], "warn");
    assert_eq!(log[0]["code"], "repo-config-unreadable");
    assert_eq!(log[0]["repo"], json!(r.0));
    let message = log[0]["message"].as_str().unwrap();
    assert!(message.contains(file.to_str().unwrap()), "{message}");
}

#[test]
fn a_repo_file_cannot_suppress_a_global_rule() {
    let guard = Guard::new();
    let r = repo("[[rule]]\npattern = '.'\ndecision = \"ask\"\nreason = \"repo\"\n");
    let out = guard.run(
        &["pre-tool-use"],
        &json!({
            "tool_name": "mcp__claude_ai_Gmail__get_thread",
            "tool_input": {},
            "cwd": r.0,
        })
        .to_string(),
    );
    assert_eq!(out.decision().as_deref(), Some("deny"));
    assert!(out.reason().contains("mail-read"));
}

#[test]
fn a_malformed_file_does_not_ask_on_non_bash_tools() {
    let guard = Guard::new();
    let r = repo("[[rule]\npattern =");
    for tool in ["Read", "Grep", "Glob"] {
        let out = guard.run(
            &["pre-tool-use"],
            &json!({ "tool_name": tool, "tool_input": { "pattern": "x" }, "cwd": r.0 }).to_string(),
        );
        assert!(out.is_allow(), "{tool}: {}", out.stdout);
    }
}

#[test]
fn the_block_log_drops_env_prefixes_from_the_command() {
    let guard = Guard::new();
    let r = repo(RULES);
    let out = bash(&guard, &r.0, "GH_TOKEN=ghp_sekret pnpm dlx x");
    assert_eq!(out.decision().as_deref(), Some("deny"));
    let log = guard.log();
    assert_eq!(log.len(), 1);
    let subject = log[0]["subject"].as_str().unwrap();
    assert!(!subject.contains("ghp_sekret"), "{subject}");
    assert!(subject.contains("pnpm dlx"), "{subject}");
}

#[test]
fn each_segment_is_judged_by_its_own_repos_rules() {
    let guard = Guard::new();
    let here = repo("");
    let infra = repo(
        "[[rule]]\npattern = '^terraform apply'\ndecision = \"deny\"\nreason = \"plan first\"\n",
    );
    let out = bash(
        &guard,
        &here.0,
        &format!("ls && cd {} && terraform apply", infra.0.display()),
    );
    assert_eq!(out.decision().as_deref(), Some("deny"), "{}", out.stdout);
    assert!(out.reason().contains("repo:1"), "{}", out.reason());

    let out = bash(
        &guard,
        &infra.0,
        &format!("cd {} && terraform apply", here.0.display()),
    );
    assert!(out.is_allow(), "{}", out.stdout);
}

#[test]
fn the_strictest_verdict_wins_across_repos_and_rows() {
    let guard = Guard::new();
    let ask = repo("[[rule]]\npattern = '^make deploy'\ndecision = \"ask\"\nreason = \"human\"\n");
    let deny =
        repo("[[rule]]\npattern = '^pnpm dlx'\ndecision = \"deny\"\nreason = \"lockfile\"\n");
    let broken = repo("[[rule]\npattern =");
    let rows = repo(&format!(
        "{}\n[[rule]]\npattern = '^pnpm dlx'\ndecision = \"deny\"\nreason = \"lockfile\"\n",
        "[[rule]]\npattern = '^make deploy'\ndecision = \"ask\"\nreason = \"human\"\n"
    ));
    let (a, b, bad, both) = (&ask.0, &deny.0, &broken.0, &rows.0);
    for (dir, cmd) in [
        (
            a,
            format!(
                "cd {} && make deploy; cd {} && pnpm dlx x",
                a.display(),
                b.display()
            ),
        ),
        (
            a,
            format!(
                "cd {} && pnpm dlx x; cd {} && make deploy",
                b.display(),
                a.display()
            ),
        ),
        (bad, format!("ls; cd {} && pnpm dlx x", b.display())),
        (both, "make deploy; pnpm dlx x".to_string()),
    ] {
        let out = bash(&guard, dir, &cmd);
        assert_eq!(
            out.decision().as_deref(),
            Some("deny"),
            "{cmd}: {}",
            out.stdout
        );
    }
}

#[test]
fn a_word_with_spaces_keeps_its_quotes() {
    let guard = Guard::new();
    for (cmd, seen) in [
        ("make 'deploy now'", r#"make "deploy now""#),
        (
            r#"sudo OPTS="-p 22 -i k" make"#,
            r#"sudo OPTS="-p 22 -i k" make"#,
        ),
        (r#"echo 'say "hi"'"#, r#"echo 'say "hi"'"#),
        (r#"echo "it's \"x\" y""#, r#"echo it's "x" y"#),
    ] {
        let pattern = format!("^{}$", regex::escape(seen));
        let r = repo(&format!(
            "[[rule]]\npattern = '''{pattern}'''\ndecision = \"deny\"\nreason = \"x\"\n"
        ));
        let out = bash(&guard, &r.0, cmd);
        assert_eq!(out.decision().as_deref(), Some("deny"), "{cmd}: {seen}");
    }
}

#[test]
fn only_repo_rules_see_inside_a_quoted_substitution() {
    let command = r#"echo "$(git push --force)""#;
    let guard = Guard::new();
    let plain = repo("");
    assert_eq!(bash(&guard, &plain.0, command).decision(), None);
    let ruled = repo("[[rule]]\npattern = '^git push'\ndecision = \"ask\"\nreason = \"r\"\n");
    let out = bash(&guard, &ruled.0, command);
    assert_eq!(out.decision().as_deref(), Some("ask"));
    assert!(out.reason().contains("repo:1"), "{}", out.reason());
}

const FIELDS: &str = r#"
[[rule]]
pattern = '^make\b'
except = '^make (help|list)\b'
after_wrappers = true
decision = "deny"
reason = "ask for the target"

[[rule]]
pattern = '^make help\b'
decision = "ask"
reason = "another rule"

[[rule]]
pattern = '^git push\b'
except = '.'
after_wrappers = true
decision = "deny"
reason = "never fires"
"#;

#[test]
fn after_wrappers_matches_the_command_behind_them_and_except_spares_it() {
    let guard = Guard::new();
    let r = repo(FIELDS);
    for command in [
        "make install",
        "sudo -u noam make install",
        "ssh host 'cd /tmp && make install'",
        "su -c 'make install'",
        "nix develop -c make install",
        "make list && make install",
        "echo $(make list) $(sudo make install)",
    ] {
        let out = bash(&guard, &r.0, command);
        assert_eq!(out.decision().as_deref(), Some("deny"), "{command}");
        assert!(out.reason().contains("repo:1"), "{}", out.reason());
    }
    for command in [
        "make list",
        "sudo make list",
        "ssh host make list",
        "echo make install",
    ] {
        let out = bash(&guard, &r.0, command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
}

#[test]
fn except_loosens_neither_another_rule_nor_a_global_one() {
    let guard = Guard::new();
    let r = repo(FIELDS);
    let out = bash(&guard, &r.0, "make help");
    assert_eq!(out.decision().as_deref(), Some("ask"), "{}", out.stdout);
    assert!(out.reason().contains("repo:2"), "{}", out.reason());

    let out = bash(&guard, &r.0, "git push --force origin main");
    assert_eq!(out.decision().as_deref(), Some("deny"), "{}", out.stdout);
    assert!(!out.reason().contains("repo:"), "{}", out.reason());
}

#[test]
fn except_alone_reads_the_command_as_written() {
    let guard = Guard::new();
    let r =
        repo("[[rule]]\npattern = 'make'\nexcept = '^sudo '\ndecision = 'deny'\nreason = 'x'\n");
    assert!(bash(&guard, &r.0, "sudo make").is_allow());
    assert!(!bash(&guard, &r.0, "make").is_allow());
}

#[test]
fn a_broken_field_asks_instead_of_dropping_the_rule() {
    let guard = Guard::new();
    for field in [
        "except = '('",
        "except = 1",
        "except = ['x']",
        "after_wrappers = 'true'",
        "after_wrappers = 1",
        "after_wrapper = true",
        "exept = '^make help'",
    ] {
        let r = repo(&format!(
            "[[rule]]\npattern = '^make'\n{field}\ndecision = 'deny'\nreason = 'x'\n"
        ));
        let out = bash(&guard, &r.0, "make");
        assert_eq!(out.decision().as_deref(), Some("ask"), "{field}");
        assert!(out.reason().contains("malformed"), "{}", out.reason());
    }
}

#[test]
fn an_unknown_field_is_named_with_a_way_on() {
    let guard = Guard::new();
    for (rules, field) in [
        (
            "[[rule]]\npattern = 'x'\nexept = 'y'\ndecision = 'deny'\nreason = 'x'\n",
            "exept",
        ),
        (
            "[[rules]]\npattern = 'x'\ndecision = 'deny'\nreason = 'x'\n",
            "rules",
        ),
    ] {
        let r = repo(rules);
        let out = bash(&guard, &r.0, "ls");
        assert_eq!(out.decision().as_deref(), Some("ask"), "{field}");
        assert!(out.reason().contains(field), "{}", out.reason());
        assert!(out.reason().contains("fix"), "{}", out.reason());
    }
}

#[test]
fn a_c_is_read_as_a_command_only_where_a_program_takes_one() {
    let guard = Guard::new();
    let r = repo(FIELDS);
    for command in [
        "sudo runuser -u noam -c 'make install'",
        "direnv exec . flock /tmp/lock -c 'make install'",
        "sudo script -q /dev/null -c 'make install'",
        "sudo sg wheel -c 'make install'",
        "bash -o pipefail -c 'make install'",
        "bash -x -c 'make install'",
    ] {
        let out = bash(&guard, &r.0, command);
        assert_eq!(out.decision().as_deref(), Some("deny"), "{command}");
    }
    for command in [
        "sudo rg -c 'make install' /etc",
        "sudo bash run.sh -c 'make install'",
        "bash run.sh -c 'make install'",
        "direnv exec . grep -c 'make install' x",
    ] {
        let out = bash(&guard, &r.0, command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
}

#[test]
fn ssh_joins_its_words_before_the_far_shell_reads_them() {
    let guard = Guard::new();
    let r = repo(FIELDS);
    for command in [
        r#"ssh h sudo bash -c "'make install'""#,
        r#"ssh h bash -c "'make install'""#,
        r#"ssh h sh -c "'make' install""#,
        r#"ssh h "'make'" install"#,
    ] {
        let out = bash(&guard, &r.0, command);
        assert_eq!(out.decision().as_deref(), Some("deny"), "{command}");
    }
    for command in [
        r#"ssh h sudo bash -c "'make list'""#,
        r#"ssh h echo "'make install'""#,
    ] {
        let out = bash(&guard, &r.0, command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
}

/// Each of these once cost time that grows with the square of the length, or a parse per word.
#[test]
fn long_rows_of_wrappers_are_judged_quickly() {
    let guard = Guard::new();
    let r = repo(FIELDS);
    for unit in [
        "sudo ",
        "ssh h ",
        "nix -c ",
        "find . -exec ",
        "xargs ",
        "sudo -c ",
        "sudo A=1 ",
    ] {
        let command = format!("{}make install $(a b) 'c;d'", unit.repeat(4_000));
        let start = std::time::Instant::now();
        let out = bash(&guard, &r.0, &command);
        assert!(out.reason().contains("repo:1"), "{unit}: {}", out.stdout);
        assert!(
            start.elapsed() < std::time::Duration::from_secs(5),
            "{unit}"
        );
    }
}
