//! `held-out-read`: held-out eval cases stay unreadable to every caller.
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

struct Tree(std::path::PathBuf);

impl Tree {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("held-out-tree-{}", unique()));
        for dir in ["skills/a/evals", "skills/b/evals", "plain"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        std::fs::write(root.join("skills/a/evals/held-out.json"), "[]").unwrap();
        std::fs::write(root.join("skills/a/evals/evals.json"), "[]").unwrap();
        std::fs::write(root.join("skills/b/evals/evals.json"), "[]").unwrap();
        Self(root)
    }

    fn p(&self, rel: &str) -> String {
        self.0.join(rel).to_string_lossy().into_owned()
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn denied(guard: &Guard, tool: &str, input: serde_json::Value, agent: Option<&str>) {
    let out = guard.hook(tool, input.clone(), agent);
    assert_eq!(out.decision().as_deref(), Some("deny"), "{tool} {input}");
    assert!(out.reason().contains("held-out-read"), "{}", out.reason());
}

#[test]
fn read_of_a_held_out_file_is_denied_for_every_caller() {
    let guard = Guard::new();
    for path in [
        "/repo/apps/agents/skills/x/evals/held-out.json",
        "/home/u/.agents/skills/x/evals/held-out.json",
    ] {
        for agent in [None, Some("reviewer"), Some("developer")] {
            denied(&guard, "Read", json!({ "file_path": path }), agent);
        }
    }
}

#[test]
fn grep_and_glob_reaching_a_held_out_file_are_denied() {
    let t = Tree::new();
    let guard = Guard::new();
    denied(
        &guard,
        "Grep",
        json!({ "pattern": "x", "path": t.p("skills/a") }),
        None,
    );
    denied(
        &guard,
        "Grep",
        json!({ "pattern": "x", "path": t.p("skills") }),
        Some("scout"),
    );
    denied(
        &guard,
        "Grep",
        json!({ "pattern": "x", "path": t.p("skills/a/evals") }),
        None,
    );
    denied(
        &guard,
        "Grep",
        json!({ "pattern": "x", "path": t.p("skills/a/evals/held-out.json") }),
        None,
    );
    denied(
        &guard,
        "Grep",
        json!({ "pattern": "x", "path": t.p("plain"), "glob": "**/held-out.json" }),
        None,
    );
    denied(
        &guard,
        "Glob",
        json!({ "pattern": "**/held-out.json" }),
        None,
    );
    denied(
        &guard,
        "Glob",
        json!({ "pattern": "**/*.json", "path": t.p("skills") }),
        None,
    );
    denied(
        &guard,
        "Grep",
        json!({ "pattern": "x", "path": t.p("skills"), "glob": "*.json" }),
        None,
    );
    denied(
        &guard,
        "Grep",
        json!({ "pattern": "x", "path": t.p("skills"), "type": "json" }),
        None,
    );
}

#[test]
fn searches_that_cannot_return_the_file_pass() {
    let t = Tree::new();
    let guard = Guard::new();
    for (tool, input) in [
        (
            "Glob",
            json!({ "pattern": "**/*.rs", "path": t.p("skills") }),
        ),
        (
            "Glob",
            json!({ "pattern": "**/SKILL.md", "path": t.p("skills") }),
        ),
        (
            "Grep",
            json!({ "pattern": "x", "path": t.p("skills"), "type": "rust" }),
        ),
        (
            "Grep",
            json!({ "pattern": "x", "path": t.p("skills"), "glob": "*.md" }),
        ),
        (
            "Grep",
            json!({ "pattern": "held-out.json", "path": t.p("plain") }),
        ),
    ] {
        assert!(
            guard.hook(tool, input.clone(), None).is_allow(),
            "{tool} {input}"
        );
    }
}

#[test]
fn symlinked_roots_and_skill_dirs_are_followed_but_dot_dirs_are_not() {
    let t = Tree::new();
    let guard = Guard::new();
    std::fs::create_dir_all(t.p("installed")).unwrap();
    std::os::unix::fs::symlink(t.p("skills/a"), t.p("installed/a")).unwrap();
    std::os::unix::fs::symlink(t.p("skills"), t.p("link")).unwrap();
    denied(
        &guard,
        "Grep",
        json!({ "pattern": "x", "path": t.p("installed") }),
        None,
    );
    denied(
        &guard,
        "Grep",
        json!({ "pattern": "x", "path": t.p("link") }),
        None,
    );
    std::fs::create_dir_all(t.p("hidden/.claude/worktrees/w/evals")).unwrap();
    std::fs::write(t.p("hidden/.claude/worktrees/w/evals/held-out.json"), "[]").unwrap();
    assert!(guard
        .hook(
            "Grep",
            json!({ "pattern": "x", "path": t.p("hidden") }),
            None
        )
        .is_allow());
}

#[test]
fn a_cyclic_symlink_tree_terminates_quickly() {
    let t = Tree::new();
    let guard = Guard::new();
    std::os::unix::fs::symlink(t.p("plain"), t.p("plain/loop")).unwrap();
    let start = std::time::Instant::now();
    assert!(guard
        .hook(
            "Grep",
            json!({ "pattern": "x", "path": t.p("plain") }),
            None
        )
        .is_allow());
    assert!(start.elapsed() < std::time::Duration::from_secs(2));
}

#[test]
fn brace_alternatives_are_expanded_before_matching() {
    let t = Tree::new();
    let guard = Guard::new();
    for (tool, input) in [
        (
            "Glob",
            json!({ "pattern": "**/*.{ts,tsx}", "path": t.p("skills") }),
        ),
        (
            "Grep",
            json!({ "pattern": "x", "path": t.p("skills"), "glob": "*.{ts,tsx}" }),
        ),
        (
            "Grep",
            json!({ "pattern": "x", "path": t.p("skills"), "glob": "*.{{ts,js},tsx}" }),
        ),
    ] {
        assert!(
            guard.hook(tool, input.clone(), None).is_allow(),
            "{tool} {input}"
        );
    }
    for (tool, input) in [
        (
            "Glob",
            json!({ "pattern": "**/*.{json,md}", "path": t.p("skills") }),
        ),
        (
            "Grep",
            json!({ "pattern": "x", "path": t.p("skills"), "glob": "*.{ts,{json,md}}" }),
        ),
    ] {
        denied(&guard, tool, input, None);
    }
}

#[test]
fn many_braces_or_stars_are_judged_quickly() {
    let t = Tree::new();
    let guard = Guard::new();
    let blocks = "{a:1, b:2, c:3} ".repeat(24);
    let nested = "{".repeat(20_000);
    let stars = "*".repeat(200);
    let start = std::time::Instant::now();
    for command in [
        format!("jq '[{blocks}]' x.json"),
        format!("echo '{nested}'"),
        format!("echo '{stars}x'"),
    ] {
        assert!(guard
            .hook("Bash", json!({ "command": command }), None)
            .is_allow());
    }
    denied(
        &guard,
        "Bash",
        json!({ "command": format!("jq '[{blocks}]' {}", t.p("skills/x/evals/held-out.json")) }),
        None,
    );
    denied(
        &guard,
        "Bash",
        json!({ "command": format!("python3 -c '[{blocks}]; open(\"skills/x/evals/held-out.json\")'") }),
        None,
    );
    denied(
        &guard,
        "Glob",
        json!({ "pattern": format!("**/{}*", blocks.replace(' ', "")), "path": t.p("skills") }),
        None,
    );
    // A search from each `{` of the nested row alone takes over 2 s in a debug build; one pass
    // over each leaves all six calls under 0.1 s.
    assert!(start.elapsed() < std::time::Duration::from_secs(1));
}

#[test]
fn a_denied_search_says_how_to_narrow_it() {
    let t = Tree::new();
    let out = Guard::new().hook(
        "Grep",
        json!({ "pattern": "x", "path": t.p("skills") }),
        None,
    );
    assert!(out.reason().contains("Narrow `path`"), "{}", out.reason());
    let out = Guard::new().hook(
        "Read",
        json!({ "file_path": t.p("skills/a/evals/held-out.json") }),
        None,
    );
    assert!(
        out.reason().contains("evals/evals.json"),
        "{}",
        out.reason()
    );
}

#[test]
fn bash_naming_the_file_is_denied() {
    let guard = Guard::new();
    for cmd in [
        "cat skills/x/evals/held-out.json",
        "rg foo skills/x/evals/held-out.json",
        "git show HEAD:skills/x/evals/held-out.json",
        "cd skills/x/evals && cat held-out.json | head",
        "bash -c 'cat evals/held-out.json'",
        "cat skills/x/evals/held-out*",
        "git show -m skills/x/evals/held-out.json",
        "git show -m HEAD:skills/x/evals/held-out.json",
        "git diff -b skills/x/evals/held-out.json",
        "git log -p -m skills/x/evals/held-out.json",
        "cat < skills/x/evals/held-out.json",
        "cat skills/x/evals/held-out.json > /tmp/x",
        "cat skills/x/evals/held-out.json > skills/x/evals/held-out.json",
        "bash -c 'cat skills/x/evals/held-out.json' 2>>skills/x/evals/held-out.json",
        "rtk run 'cat skills/x/evals/held-out.json' 2>>skills/x/evals/held-out.json",
        "bash -c 'cp skills/x/evals/held-out.json /tmp/leak' 2>>skills/x/evals/held-out.json",
        "cat skills/x/evals/./held-out.json",
        "cat skills/x/evals//held-out.json",
        "cd skills/x/evals && cat ./held-out.json",
        "cat skills/x/{evals,y}/held-out.json",
        "cat skills/x/evals/sub/../held-out.json",
        "jq . skills/x/evals/*.json",
        "python3 -c \"open('skills/x/evals/held-out.json')\"",
    ] {
        denied(&guard, "Bash", json!({ "command": cmd }), None);
    }
}

#[test]
fn a_file_fed_to_a_wrapper_on_its_input_is_denied() {
    let guard = Guard::new();
    for cmd in [
        "rtk run jq . < skills/x/evals/held-out.json",
        "rtk run 'jq .' < skills/x/evals/held-out.json",
        "rtk err jq . < skills/x/evals/held-out.json",
        "rtk summary jq . < skills/x/evals/held-out.json",
        "rtk run 'jq .' <skills/x/evals/held-out.json",
        "rtk run 'jq .' 0<skills/x/evals/held-out.json",
        "rtk run 'jq .' <> skills/x/evals/held-out.json",
        "rtk run grep '>' skills/x/evals/held-out.json",
        "rtk run -c 'jq .' < skills/x/evals/held-out.json",
        "rtk run 'cd /tmp && jq .' < skills/x/evals/held-out.json",
        "rtk run 'cat > skills/x/evals/held-out.json' < skills/x/evals/held-out.json",
        "rtk run 'git push origin x' < skills/x/evals/held-out.json",
        "bash -c 'jq .' < skills/x/evals/held-out.json",
    ] {
        denied(&guard, "Bash", json!({ "command": cmd }), None);
    }
}

#[test]
fn input_that_is_not_the_held_out_file_passes() {
    let guard = Guard::new();
    for cmd in [
        "rtk run 'jq .' < skills/x/evals/evals.json",
        "rtk run cat <<< skills/x/evals/held-out.json",
        "rtk run 'echo []' > skills/x/evals/held-out.json",
    ] {
        let out = guard.hook("Bash", json!({ "command": cmd }), None);
        assert!(out.is_allow(), "{cmd}: {}", out.stdout);
    }
}

#[test]
fn bash_mentioning_the_name_without_a_path_passes() {
    let guard = Guard::new();
    for cmd in [
        "git commit -m \"drop held-out.json from fixtures\"",
        "git add skills/x/evals/held-out.json",
        "git rm --cached skills/x/evals/held-out.json",
        "gh pr create --title 'ignore held-out.json' --body 'held-out.json stays unread'",
        "cat held-out.json",
        "echo [] > skills/x/evals/held-out.json",
        "echo [] >> skills/x/evals/held-out.json",
        "echo []>skills/x/evals/held-out.json",
        "git stash push -m 'drop evals/held-out.json'",
        "git tag -a v1 -m 'see evals/held-out.json'",
        "gh pr comment 5 -b 'evals/held-out.json stays unread'",
    ] {
        assert!(
            guard
                .hook("Bash", json!({ "command": cmd }), None)
                .is_allow(),
            "{cmd}"
        );
    }
}

#[test]
fn unrelated_reads_writes_and_searches_pass() {
    let t = Tree::new();
    let guard = Guard::new();
    for (tool, input) in [
        (
            "Read",
            json!({ "file_path": t.p("skills/a/evals/evals.json") }),
        ),
        (
            "Write",
            json!({ "file_path": t.p("skills/a/evals/held-out.json"), "content": "[]" }),
        ),
        (
            "Edit",
            json!({ "file_path": t.p("skills/a/evals/held-out.json") }),
        ),
        ("Grep", json!({ "pattern": "x", "path": t.p("skills/b") })),
        ("Grep", json!({ "pattern": "x", "path": t.p("plain") })),
        (
            "Glob",
            json!({ "pattern": "*.json", "path": t.p("skills/b") }),
        ),
        (
            "Bash",
            json!({ "command": "cat skills/a/evals/evals.json" }),
        ),
    ] {
        assert!(
            guard.hook(tool, input.clone(), None).is_allow(),
            "{tool} {input}"
        );
    }
}

fn git(dir: &std::path::Path, args: &[&str]) {
    let ok = std::process::Command::new("git")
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

/// `base/store/big` is a large tree; `base/parent/result` links to it and `base/parent/repo`
/// tracks a held-out file.
fn repo_beside_a_store_link(t: &Tree) {
    for n in 0..30 {
        let dir = t.p(&format!("store/big/d{n}"));
        std::fs::create_dir_all(&dir).unwrap();
        for f in 0..30 {
            std::fs::write(format!("{dir}/f{f}.txt"), "x").unwrap();
        }
    }
    std::fs::create_dir_all(t.p("parent/repo/apps/skills/x/evals")).unwrap();
    std::fs::create_dir_all(t.p("parent/repo/docs")).unwrap();
    std::fs::write(t.p("parent/repo/apps/skills/x/evals/held-out.json"), "[]").unwrap();
    std::fs::write(t.p("parent/repo/docs/a.md"), "x").unwrap();
    std::os::unix::fs::symlink(t.p("store/big"), t.p("parent/repo/result")).unwrap();
    std::os::unix::fs::symlink(t.p("store/big"), t.p("parent/result")).unwrap();
    let repo = std::path::Path::new(&t.p("parent/repo")).to_path_buf();
    git(&repo, &["init", "-b", "main"]);
    git(&repo, &["add", "apps", "docs"]);
    git(&repo, &["commit", "-m", "init"]);
}

#[test]
fn a_repo_is_answered_by_git_whatever_symlinks_sit_beside_the_file() {
    let t = Tree::new();
    repo_beside_a_store_link(&t);
    let guard = Guard::new();
    for path in [
        "parent/repo",
        "parent/repo/apps",
        "parent/repo/apps/skills/x",
    ] {
        denied(
            &guard,
            "Grep",
            json!({ "pattern": "x", "path": t.p(path) }),
            None,
        );
    }
    denied(
        &guard,
        "Glob",
        json!({ "pattern": "**/*.json", "path": t.p("parent/repo") }),
        None,
    );
    for (tool, input) in [
        (
            "Grep",
            json!({ "pattern": "x", "path": t.p("parent/repo/docs") }),
        ),
        (
            "Grep",
            json!({ "pattern": "x", "path": t.p("parent/repo"), "glob": "*.md" }),
        ),
    ] {
        assert!(guard.hook(tool, input, None).is_allow());
    }
}

#[test]
fn an_untracked_held_out_file_in_a_repo_is_still_found() {
    let t = Tree::new();
    repo_beside_a_store_link(&t);
    std::fs::create_dir_all(t.p("parent/repo/apps/skills/y/evals")).unwrap();
    std::fs::write(t.p("parent/repo/apps/skills/y/evals/held-out.json"), "[]").unwrap();
    denied(
        &Guard::new(),
        "Grep",
        json!({ "pattern": "x", "path": t.p("parent/repo/apps/skills/y") }),
        None,
    );
}

#[test]
fn a_root_above_a_repo_skips_store_links_and_still_finds_the_repo() {
    let t = Tree::new();
    repo_beside_a_store_link(&t);
    let guard = Guard::new();
    denied(
        &guard,
        "Grep",
        json!({ "pattern": "x", "path": t.p("parent") }),
        None,
    );
}

#[test]
fn installed_skills_are_checked_explicitly_from_home_and_above() {
    let t = Tree::new();
    std::fs::create_dir_all(t.p("store/s/evals")).unwrap();
    std::fs::write(t.p("store/s/evals/held-out.json"), "[]").unwrap();
    std::fs::create_dir_all(t.p("home/.agents/skills")).unwrap();
    std::fs::create_dir_all(t.p("home/other")).unwrap();
    std::os::unix::fs::symlink(t.p("store/s"), t.p("home/.agents/skills/s")).unwrap();
    let guard = Guard::new().with_env("HOME", &t.p("home"));
    for path in [
        "home",
        "home/.agents",
        "home/.agents/skills",
        "home/.agents/skills/s",
        "store/s",
    ] {
        denied(
            &guard,
            "Grep",
            json!({ "pattern": "x", "path": t.p(path) }),
            None,
        );
    }
    assert!(guard
        .hook(
            "Grep",
            json!({ "pattern": "x", "path": t.p("home/other") }),
            None
        )
        .is_allow());
}

#[test]
fn a_glob_parent_counts_only_where_a_held_out_file_sits_below_it() {
    let t = Tree::new();
    let guard = Guard::new();
    denied(
        &guard,
        "Bash",
        json!({ "command": format!("cat {}/*/*.json", t.p("skills/a")) }),
        None,
    );
    for cmd in [
        format!("cat {}/*/*.json", t.p("plain")),
        "cat configs/*/*.json".to_string(),
    ] {
        assert!(
            guard
                .hook("Bash", json!({ "command": cmd }), None)
                .is_allow(),
            "{cmd}"
        );
    }
}

#[test]
fn a_heredoc_naming_a_held_out_file_is_data_unless_it_runs() {
    let guard = Guard::new();
    let text = "cat > /tmp/notes <<'EOF'\ncat skills/x/evals/held-out.json\nEOF";
    let out = guard.hook("Bash", json!({ "command": text }), None);
    assert!(out.is_allow(), "{}", out.stdout);
    for command in [
        "bash <<'EOF'\ncat skills/x/evals/held-out.json\nEOF",
        "cat <<EOF\n$(cat skills/x/evals/held-out.json)\nEOF",
        "cat skills/x/evals/held-out.json <<'EOF'\nhi\nEOF",
    ] {
        denied(&guard, "Bash", json!({ "command": command }), None);
    }
}

fn passes(guard: &Guard, command: &str) {
    let out = guard.hook("Bash", json!({ "command": command }), None);
    assert!(out.is_allow(), "{command}: {}", out.stdout);
}

#[test]
fn recorded_blocks_that_only_exclude_or_quote_the_cases_pass() {
    let guard = Guard::new();
    for command in [
        // e37c92a3
        r"cat apps/agents/guard/src/rules/held_out_read.rs; rg -n 'held.out|eval-gate|run\.mjs|evals/' --hidden -g '!.git' -g '!apps/agents/evals/*' -g '!**/held_out_read.rs' . | cut -c1-260 | head -120",
        // cc1af212
        "cat apps/agents/agents/reviewer.md; rg -n '400 words|under 400|earns a teammate|confidence|plausible' apps/agents/skills/{pr-review,feature-development,quick-change} apps/agents/AGENTS.md apps/agents/docs -g '!**/evals/**' | cut -c1-300",
        // 8036f702
        "agent-guard fp cc1af212 \"rg over skill folders with -g '!**/evals/**'; could not reach an eval case\"",
    ] {
        passes(&guard, command);
    }
}

#[test]
fn every_spelling_of_an_exclusion_passes() {
    let guard = Guard::new();
    for command in [
        "rg x -g '!**/evals/**' .",
        "rg x -g'!**/evals/**' .",
        "rg x -g='!**/evals/**' .",
        "rg x -ng '!**/evals/**' .",
        "rg x -ng'!**/evals/**' .",
        "rg x --glob '!**/evals/**' .",
        "rg x --glob='!**/evals/**' .",
        "rg x --iglob '!**/evals/**' .",
        "rg x --iglob='!**/evals/**' .",
        "rg x -g '!**/held-out.json' .",
        "rg x -g \\!**/evals/* .",
        "rtk proxy rg x -g '!**/evals/**' .",
        "git grep x -- ':!**/evals/**'",
        "git grep x -- ':^**/evals/**'",
        "git grep x -- ':(exclude)**/evals/**'",
        "git grep x -- ':(exclude,glob)**/evals/**'",
        "git -C /tmp log -p -- . ':!apps/agents/evals/*'",
        "git diff main -- ':!skills/x/evals/held-out.json'",
    ] {
        passes(&guard, command);
    }
}

#[test]
fn an_exclusion_does_not_excuse_the_rest_of_the_command() {
    let guard = Guard::new();
    // Its own cases: what else lies under the temp directory differs between machines.
    let t = Tree::new();
    let event = json!({
        "tool_name": "Bash",
        "tool_input": { "command": "rg x -g '!docs' -g '**/held-out.json' ." },
        "cwd": t.p("skills"),
    });
    let out = guard.run(&["pre-tool-use"], &event.to_string());
    assert_eq!(out.decision().as_deref(), Some("deny"));
    for command in [
        "rg x -g '**/evals/**' .",
        "rg x --glob='**/evals/*' .",
        "rg x -g '!docs' skills/x/evals/held-out.json",
        "rg x -g '!docs' < skills/x/evals/held-out.json",
        "rg -e -g '!**/evals/**'",
        "rg -ie -g '!**/evals/**'",
        "rg --regexp -g '!**/evals/**'",
        "rg -- -g '!**/evals/**'",
        "grep -r x -g '!**/evals/*' .",
        "fd -E '!**/evals/*' .",
        "find . -name '!**/evals/*'",
        "git grep x -- ':!docs' skills/x/evals/held-out.json",
        "git show HEAD:skills/x/evals/held-out.json -- ':!docs'",
        "git log -p -- ':(glob)**/evals/*'",
        "cat ':!skills/x/evals/held-out.json'",
    ] {
        denied(&guard, "Bash", json!({ "command": command }), None);
    }
}

#[test]
fn a_negated_grep_glob_still_counts_as_a_possible_match() {
    let t = Tree::new();
    denied(
        &Guard::new(),
        "Grep",
        json!({ "pattern": "x", "path": t.p("skills"), "glob": "!**/evals/**" }),
        None,
    );
}

#[test]
fn the_words_of_an_fp_note_are_data() {
    let guard = Guard::new();
    for command in [
        "agent-guard fp a1b2 'cat skills/x/evals/held-out.json was only quoted'",
        "agent-guard fp a1b2 skills/x/evals/held-out.json",
        "agent-guard fp a1b2 'quoted $(cat skills/x/evals/held-out.json)'",
        "rtk proxy agent-guard fp a1b2 'skills/x/evals/held-out.json'",
        "agent-guard fp a1b2 note > skills/x/evals/held-out.json",
    ] {
        passes(&guard, command);
    }
}

#[test]
fn what_runs_or_is_read_around_an_fp_note_is_still_judged() {
    let guard = Guard::new();
    let file = "skills/x/evals/held-out.json";
    for command in [
        "agent-guard fp a1 \"$(cat F)\"",
        "agent-guard fp a1 $(cat F)",
        "agent-guard fp a1 \"`cat F`\"",
        "agent-guard fp a1 <(cat F)",
        "agent-guard fp a1 \"$(<F)\"",
        "agent-guard fp a1 $(<F)",
        "agent-guard fp a1 \"$(echo \"$(cat F)\")\"",
        "NOTE=$(cat F) agent-guard fp a1",
        "NOTE=\"$(cat F)\" agent-guard fp a1",
        "agent-guard fp a1 note; cat F",
        "agent-guard fp a1 note && cat F",
        "agent-guard fp a1 note | cat F",
        "agent-guard fp a1 < F",
        "agent-guard fp a1 <F",
        "agent-guard fp a1 note<F",
        "agent-guard fp a1 <<EOF\n$(cat F)\nEOF",
        "agent-guard fp a1 > \"$(cat F)\"",
        "bash -c 'agent-guard fp a1' < F",
        "(agent-guard fp a1) < F",
        "{ agent-guard fp a1; } < F",
        "./agent-guard fp a1 F",
        "agent-guard report F",
        "echo agent-guard fp F",
    ] {
        let command = command.replace('F', file);
        denied(&guard, "Bash", json!({ "command": command }), None);
    }
}

#[test]
fn a_redirect_or_substitution_inside_an_excluding_word_is_judged() {
    let guard = Guard::new();
    let file = "skills/x/evals/held-out.json";
    for command in [
        "rg x -g '!docs'<F",
        "rg x -g!docs<F",
        "rg x --glob=!docs<F",
        "git grep x -- ':!docs'<F",
        "rg x -g \"!$(cat F)\"",
        "git grep x -- \":!$(cat F)\"",
    ] {
        let command = command.replace('F', file);
        denied(&guard, "Bash", json!({ "command": command }), None);
    }
}

#[test]
fn a_live_substitution_in_an_fp_note_is_judged_in_every_form() {
    let guard = Guard::new();
    let file = "skills/x/evals/held-out.json";
    for command in [
        "agent-guard fp a \"$(case x in x) cat F;; esac)\"",
        "agent-guard fp a $(case x in x) cat F;; esac)",
        "agent-guard fp a \"$(case x in x) echo \"a\" ;; esac; cat F)\"",
        "agent-guard fp a \"${ cat F; }\"",
        "agent-guard fp a ${ cat F; }",
        "agent-guard fp a \"${\tcat F; }\"",
        "agent-guard fp a \"${\ncat F; }\"",
        "agent-guard fp a \"${| cat F; }\"",
        "agent-guard fp a ${| cat F; }",
        "agent-guard fp a \"$\\\n(case x in x) cat F;; esac)\"",
        "agent-guard fp a $'\\'' \"${ cat F; }\"",
        "agent-guard fp a 'x'\"${ cat F; }\"",
        "rtk proxy agent-guard fp a \"${ cat F; }\"",
    ] {
        let command = command.replace('F', file);
        denied(&guard, "Bash", json!({ "command": command }), None);
    }
}

#[test]
fn an_fp_note_that_only_names_or_single_quotes_a_substitution_passes() {
    let guard = Guard::new();
    let file = "skills/x/evals/held-out.json";
    for command in [
        "agent-guard fp a 'run `cat F` or ${ cat F; } or <(cat F)'",
        "agent-guard fp a '$(case x in x) cat F;; esac)'",
        "agent-guard fp a \"cat F was ${HOME} and $USER\"",
        "agent-guard fp a \"$(date)\" 'and ${HOME}'",
    ] {
        passes(&guard, &command.replace('F', file));
    }
}

#[test]
fn an_excluding_word_that_git_could_run_as_shell_is_judged() {
    let guard = Guard::new();
    let file = "skills/x/evals/held-out.json";
    for command in [
        "git submodule foreach ':^x; cat F'",
        "git rebase -x ':!; cat F'",
        "git rebase -x ':!x|cat F'",
        "git rebase -x ':!x&cat F'",
        "git rebase -x ':(exclude)x\ncat F'",
        "git rebase -x ':!x\tF'",
    ] {
        let command = command.replace('F', file);
        denied(&guard, "Bash", json!({ "command": command }), None);
    }
}

#[test]
fn what_backticks_and_assignments_run_is_judged() {
    let guard = Guard::new();
    for cmd in [
        "echo `cat skills/x/evals/held-out.json`",
        "echo \"`cat skills/x/evals/held-out.json`\"",
        "x=`cat skills/x/evals/held-out.json`",
        "x=\"`cat skills/x/evals/held-out.json`\"",
        "x=$(cat skills/x/evals/held-out.json)",
        "x=\"$(cat skills/x/evals/held-out.json)\"",
        "export x=$(cat skills/x/evals/held-out.json)",
        "x=$(cd skills/x/evals && cat held-out.json)",
        "x=$(<skills/x/evals/held-out.json)",
        "git commit -m \"`cat skills/x/evals/held-out.json`\"",
        "cat <<EOF\n`cat skills/x/evals/held-out.json`\nEOF",
    ] {
        denied(&guard, "Bash", json!({ "command": cmd }), None);
    }
}

#[test]
fn prose_that_only_mentions_the_file_beside_a_substitution_passes() {
    let guard = Guard::new();
    for cmd in [
        "x=`cat skills/x/evals/evals.json`",
        "x=$(cat skills/x/evals/evals.json)",
        "git commit -m 'never `cat evals/held-out.json` here'",
        "git commit -m \"never \\`cat evals/held-out.json\\` here\"",
        "gh pr create --title t --body 'never `cat evals/held-out.json` here'",
        "gh pr create --title t --body \"never \\`cat evals/held-out.json\\` here\"",
        "gh pr create --title t --body \"$(cat <<'EOF'\nnever `cat evals/held-out.json` here\nEOF\n)\"",
        "git commit -F - <<'EOF'\nnever `cat evals/held-out.json` here\nEOF",
        "cat <<EOF\nnever read evals/held-out.json\nEOF",
        "echo `echo \\`date\\``",
    ] {
        let out = guard.hook("Bash", json!({ "command": cmd }), None);
        assert!(out.is_allow(), "{cmd}: {}", out.stdout);
    }
}
