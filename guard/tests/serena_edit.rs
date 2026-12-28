//! Serena calls against a fake server process. Needs `/proc`, so Linux only.
#![cfg(target_os = "linux")]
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
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// The tools that change files, plus one Serena does not have yet.
const EDIT_TOOLS: [&str; 12] = [
    "replace_symbol_body",
    "insert_after_symbol",
    "insert_before_symbol",
    "rename_symbol",
    "safe_delete_symbol",
    "replace_content",
    "replace_in_files",
    "create_text_file",
    "delete_lines",
    "replace_lines",
    "insert_at_line",
    "a_new_tool",
];

/// The tools that return code or file contents.
const LOOKUP_TOOLS: [&str; 12] = [
    "get_symbols_overview",
    "find_symbol",
    "find_referencing_symbols",
    "find_implementations",
    "find_declaration",
    "get_diagnostics_for_file",
    "get_diagnostics_for_symbol",
    "read_file",
    "list_dir",
    "find_file",
    "search_for_pattern",
    "query_project",
];

/// Notes, instructions and configuration.
const NOTES_TOOLS: [&str; 15] = [
    "write_memory",
    "read_memory",
    "list_memories",
    "delete_memory",
    "rename_memory",
    "edit_memory",
    "onboarding",
    "initial_instructions",
    "serena_info",
    "activate_project",
    "remove_project",
    "get_current_config",
    "open_dashboard",
    "list_queryable_projects",
    "restart_language_server",
];

const READ_ONLY_AGENTS: [&str; 7] = [
    "reviewer",
    "scout",
    "researcher",
    "secretary",
    "verifier",
    "Explore",
    "Plan",
];

const EDITING_AGENTS: [&str; 2] = ["developer", "debugger"];

/// A process whose command line reads as Serena's MCP server, a child of this test like the
/// guard is. Its project is its cwd; closing stdin ends it.
struct Server(Child);

impl Server {
    fn start(cwd: &Path) -> Self {
        Self(
            Command::new("sh")
                .args([
                    "-c",
                    "read _",
                    "serena",
                    "start-mcp-server",
                    "--project-from-cwd",
                ])
                .current_dir(cwd)
                .stdin(Stdio::piped())
                .spawn()
                .unwrap(),
        )
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        let _ = self.0.wait();
    }
}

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

fn event(cwd: &Path, tool: &str, input: Value) -> Value {
    json!({
        "tool_name": format!("mcp__serena__{tool}"),
        "tool_input": input,
        "cwd": cwd,
    })
}

/// The decision for a Serena tool call made from `cwd`.
fn decide(guard: &Guard, cwd: &Path, tool: &str, input: Value) -> Option<String> {
    let event = event(cwd, tool, input).to_string();
    guard.run(&["pre-tool-use"], &event).decision()
}

fn edit() -> Value {
    json!({"relative_path": "src/lib.rs"})
}

/// A repo with a worktree nested inside it, where Claude Code puts them.
struct Checkouts {
    base: PathBuf,
    root: PathBuf,
    worktree: PathBuf,
    guard: Guard,
}

impl Checkouts {
    fn new() -> Self {
        let base = std::env::temp_dir().join(format!("agent-guard-serena-{}", unique()));
        let root = base.join("root");
        let worktree = root.join(".claude/worktrees/wt");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        git(&root, &["init", "-b", "main"]);
        git(&root, &["commit", "--allow-empty", "-m", "init"]);
        git(
            &root,
            &["worktree", "add", "-b", "x", worktree.to_str().unwrap()],
        );
        // Without this the walk would reach a real Serena above the test run.
        let guard = Guard::new().with_env("AGENT_GUARD_PROC_TOP", &std::process::id().to_string());
        Self {
            base,
            root,
            worktree,
            guard,
        }
    }

    fn agent_call(&self, agent: &str, tool: &str, input: Value) -> common::Output {
        let mut event = event(&self.root, tool, input);
        event["agent_type"] = json!(agent);
        self.guard.run(&["pre-tool-use"], &event.to_string())
    }

    /// The reason given for a Serena call that is refused.
    fn reason(&self, cwd: &Path, tool: &str, input: Value) -> String {
        let out = self
            .guard
            .run(&["pre-tool-use"], &event(cwd, tool, input).to_string());
        out.reason()
    }
}

// One test, in order: every scenario's fake server is a child of this one process.
#[test]
fn serena_stays_in_the_sessions_checkout() {
    let checkouts = Checkouts::new();
    without_a_server_nothing_is_held(&checkouts);
    read_only_agents_cannot_edit(&checkouts);

    let server = Server::start(&checkouts.root);
    read_only_agents_cannot_edit(&checkouts);
    each_tool_is_held_from_the_worktree_only(&checkouts);
    a_nested_worktree_is_another_checkout(&checkouts);
    a_refusal_says_what_to_do_instead(&checkouts);
    another_server_decides_for_its_own_project(&checkouts, server);
    std::fs::remove_dir_all(&checkouts.base).unwrap();
}

/// No server, so nothing to hold a call to.
fn without_a_server_nothing_is_held(checkouts: &Checkouts) {
    let guard = &checkouts.guard;
    let worktree = &checkouts.worktree;
    assert_eq!(
        decide(guard, worktree, "replace_content", edit()),
        None,
        "no server"
    );
    assert_eq!(
        decide(guard, worktree, "find_symbol", edit()),
        None,
        "no server"
    );
}

/// Calls from the root, the agent's own checkout, so only the agent decides.
fn read_only_agents_cannot_edit(checkouts: &Checkouts) {
    for agent in READ_ONLY_AGENTS {
        for tool in EDIT_TOOLS {
            let out = checkouts.agent_call(agent, tool, edit());
            assert_eq!(out.decision().as_deref(), Some("deny"), "{agent} {tool}");
            let reason = out.reason();
            for part in ["read-only", "report", "[agent-guard serena-read-only:"] {
                assert!(reason.contains(part), "{agent} {tool}: {reason}");
            }
            assert!(!reason.contains("in their own terminal"), "{reason}");
        }
        for tool in LOOKUP_TOOLS.iter().chain(&NOTES_TOOLS) {
            let got = checkouts.agent_call(agent, tool, edit()).decision();
            assert_eq!(got, None, "{agent} {tool}");
        }
        let dry = json!({"needle": "a", "repl": "b", "dry_run": true});
        let got = checkouts.agent_call(agent, "replace_in_files", dry);
        assert_eq!(got.decision(), None, "{agent} dry run");
    }
    for agent in EDITING_AGENTS {
        for tool in EDIT_TOOLS {
            let got = checkouts.agent_call(agent, tool, edit()).decision();
            assert_eq!(got, None, "{agent} {tool}");
        }
    }
}

/// Edits and lookups are refused from the worktree and pass in the root; notes pass.
fn each_tool_is_held_from_the_worktree_only(checkouts: &Checkouts) {
    let guard = &checkouts.guard;
    let root = &checkouts.root;
    let worktree = &checkouts.worktree;
    for tool in EDIT_TOOLS {
        let got = decide(guard, worktree, tool, edit());
        assert_eq!(got.as_deref(), Some("deny"), "{tool}");
        assert_eq!(decide(guard, root, tool, edit()), None, "{tool} in root");
    }
    assert_eq!(
        decide(guard, &root.join("sub"), "rename_symbol", edit()),
        None
    );
    for tool in LOOKUP_TOOLS {
        let got = decide(guard, worktree, tool, edit());
        assert_eq!(got.as_deref(), Some("deny"), "{tool}");
        assert_eq!(decide(guard, root, tool, edit()), None, "{tool} in root");
    }
    for tool in NOTES_TOOLS {
        assert_eq!(decide(guard, worktree, tool, edit()), None, "{tool}");
    }
}

/// From the root, only what reaches into the worktree nested under it is held.
fn a_nested_worktree_is_another_checkout(checkouts: &Checkouts) {
    let guard = &checkouts.guard;
    let root = &checkouts.root;
    let worktree = &checkouts.worktree;
    // Serena walks into a worktree nested under its project.
    std::fs::create_dir_all(root.join("sub/.serena")).unwrap();
    std::fs::write(root.join("sub/.serena/project.yml"), "").unwrap();
    std::fs::create_dir_all(worktree.join("src")).unwrap();
    std::fs::write(worktree.join("src/lib.rs"), "").unwrap();
    for path in [
        ".claude/worktrees/wt/src/lib.rs",
        ".claude/worktrees/wt/new/file.rs",
        ".claude/worktrees",
    ] {
        let input = json!({"relative_path": path});
        for tool in ["create_text_file", "a_new_tool"] {
            let got = decide(guard, root, tool, input.clone());
            assert_eq!(got.as_deref(), Some("deny"), "{tool} {path}");
        }
    }
    // A subfolder with a Serena project of its own is still the same checkout.
    for tool in ["find_symbol", "replace_content"] {
        let got = decide(guard, &root.join("sub"), tool, edit());
        assert_eq!(got, None, "{tool} from sub");
    }
    let nested = json!({"relative_path": ".claude/worktrees/wt/src/lib.rs"});
    for tool in LOOKUP_TOOLS {
        let got = decide(guard, root, tool, nested.clone());
        assert_eq!(got, None, "{tool} into a nested checkout");
    }
    let mut dry_nested = nested.clone();
    dry_nested["dry_run"] = json!(true);
    assert_eq!(decide(guard, root, "replace_in_files", dry_nested), None);
    for input in [
        edit(),
        json!({"relative_path": "sub/lib.rs"}),
        json!({"needle": "a", "repl": "b"}),
    ] {
        let got = decide(guard, root, "replace_in_files", input.clone());
        assert_eq!(got, None, "{input}");
    }
}

/// A refusal names both checkouts and the tools to use, a dry run included.
fn a_refusal_says_what_to_do_instead(checkouts: &Checkouts) {
    let guard = &checkouts.guard;
    let root = &checkouts.root;
    let worktree = &checkouts.worktree;
    let base = &checkouts.base;
    let nested = json!({"relative_path": ".claude/worktrees/wt/src/lib.rs"});
    let reason = checkouts.reason(root, "replace_content", nested);
    assert!(reason.contains(worktree.to_str().unwrap()), "{reason}");
    assert!(reason.contains("Edit/Write"), "{reason}");
    assert!(!reason.contains("Serena's project"), "{reason}");
    assert!(!reason.contains("in their own terminal"), "{reason}");

    let dry = json!({"needle": "a", "repl": "b", "dry_run": true});
    assert_eq!(decide(guard, root, "replace_in_files", dry.clone()), None);
    let got = decide(guard, worktree, "replace_in_files", dry);
    assert_eq!(got.as_deref(), Some("deny"), "dry run");
    assert_eq!(decide(guard, base, "replace_content", edit()), None);

    let reason = checkouts.reason(worktree, "replace_content", edit());
    for part in [root.to_str(), worktree.to_str()] {
        assert!(reason.contains(part.unwrap()), "{reason}");
    }
    for part in ["Edit/Write", "`rg`", "`ast-grep`", "Read"] {
        assert!(reason.contains(part), "{reason}");
    }
    assert!(!reason.contains("in their own terminal"), "{reason}");
    assert_eq!(guard.log().last().unwrap()["subject"], "src/lib.rs");

    let reason = checkouts.reason(worktree, "find_symbol", edit());
    for part in [root.to_str(), worktree.to_str()] {
        assert!(reason.contains(part.unwrap()), "{reason}");
    }
    for part in ["`rg`", "`ast-grep`", "Read"] {
        assert!(reason.contains(part), "{reason}");
    }
    assert!(!reason.contains("Edit/Write"), "{reason}");
}

/// With `server` in the root, then others beside it or in its place.
fn another_server_decides_for_its_own_project(checkouts: &Checkouts, server: Server) {
    let guard = &checkouts.guard;
    let root = &checkouts.root;
    let worktree = &checkouts.worktree;
    let second = Server::start(worktree);
    assert_eq!(
        decide(guard, worktree, "replace_content", edit()),
        None,
        "one of two servers matches"
    );
    drop(server);
    let got = decide(guard, root, "replace_content", edit());
    assert_eq!(got.as_deref(), Some("deny"), "server in the worktree");
    drop(second);

    // Serena resolves paths against its own project, here a subfolder.
    let third = Server::start(&root.join("sub"));
    assert_eq!(decide(guard, root, "replace_content", edit()), None);
    let up = json!({"relative_path": "../.claude/worktrees/wt/src/lib.rs"});
    let got = decide(guard, root, "replace_content", up);
    assert_eq!(got.as_deref(), Some("deny"), "out of the subfolder");
    drop(third);
}
