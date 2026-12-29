//! A subagent has nobody to answer a question, so what the main session is asked about, a
//! subagent is refused (ADR 5).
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
use common::{unique, Guard, Output};
use serde_json::{json, Value};
use std::path::PathBuf;

/// A temporary directory, removed when the test ends, passed or failed.
struct TempDir(PathBuf);

impl TempDir {
    /// Holds `.claude/agent-guard.toml`, and `.git` so that it counts as a repo.
    fn repo(rules: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("agent-guard-asks-{}", unique()));
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        std::fs::write(dir.join(".claude/agent-guard.toml"), rules).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Who makes the call.
#[derive(Clone, Copy, Debug)]
enum Caller {
    Main,
    /// A session started with `--agent`: it has the type and no id.
    AgentSession,
    Subagent,
}

fn call(guard: &Guard, caller: Caller, tool: &str, input: &Value, cwd: &str) -> Output {
    let mut event = json!({
        "tool_name": tool,
        "tool_input": input,
        "cwd": cwd,
        "session_id": "s",
    });
    if !matches!(caller, Caller::Main) {
        event["agent_type"] = "developer".into();
    }
    if matches!(caller, Caller::Subagent) {
        event["agent_id"] = "a1".into();
    }
    guard.run(&["pre-tool-use"], &event.to_string())
}

/// The main session is asked, with `question` in the reason if the rule words one; a subagent is
/// denied under the same rule, without it.
fn asked_in_person_only(
    guard: &Guard,
    rule: &str,
    question: Option<&str>,
    (tool, input, cwd): (&str, Value, &str),
) {
    for caller in [Caller::Main, Caller::AgentSession] {
        let out = call(guard, caller, tool, &input, cwd);
        assert_eq!(out.decision().as_deref(), Some("ask"), "{rule} {caller:?}");
        let reason = out.reason();
        assert!(
            question.is_none_or(|q| reason.contains(q)),
            "{rule} {caller:?}: {reason}"
        );
        assert!(!reason.contains("Nobody can approve"), "{reason}");
    }
    let out = call(guard, Caller::Subagent, tool, &input, cwd);
    assert_eq!(out.decision().as_deref(), Some("deny"), "{rule}");
    let reason = out.reason();
    assert!(
        reason.contains(&format!("[agent-guard {rule}: ")),
        "{reason}"
    );
    assert!(
        reason.contains(
            "not another form of the same call, or report the exact command to your caller"
        ),
        "{reason}"
    );
    for unwanted in
        question
            .into_iter()
            .chain(["approve this call", "ask the user", "If the user wants it"])
    {
        assert!(!reason.contains(unwanted), "{rule}: {unwanted}: {reason}");
    }
    let log = guard.log();
    let entry = log.last().unwrap();
    assert_eq!(entry["rule"], rule);
    assert_eq!(entry["decision"], "deny");
    assert_eq!(entry["agent_id"], "a1");
}

fn bash(command: &str) -> Value {
    json!({ "command": command })
}

#[test]
fn an_ephemeral_install() {
    let guard = Guard::new();
    let npx = ("Bash", bash("npx create-foo"), "/tmp");
    asked_in_person_only(
        &guard,
        "install-ephemeral",
        Some("Allow it only for scaffolding that `npm create` can't do"),
        npx.clone(),
    );
    let out = call(&guard, Caller::Subagent, npx.0, &npx.1, npx.2);
    assert!(out.reason().contains("`npm create`"), "{}", out.reason());
}

#[test]
fn going_around_the_merge_rules() {
    asked_in_person_only(
        &Guard::new(),
        "merge-gate",
        Some("Allow it?"),
        ("Bash", bash("gh pr merge 5"), "/tmp"),
    );
}

#[test]
fn a_repo_ask_rule() {
    let repo = TempDir::repo(
        "[[rule]]\npattern = '^make deploy'\ndecision = \"ask\"\nreason = \"This deploys.\"\n",
    );
    asked_in_person_only(
        &Guard::new(),
        "repo:1",
        None,
        ("Bash", bash("make deploy"), repo.0.to_str().unwrap()),
    );
}

#[test]
fn a_malformed_repo_rules_file() {
    let repo = TempDir::repo("[[rule]]\nnope = 1\n");
    let cwd = repo.0.to_str().unwrap();
    let guard = Guard::new();
    asked_in_person_only(
        &guard,
        "repo:config",
        Some("approve this call"),
        ("Bash", bash("ls"), cwd),
    );
    let reason = call(&guard, Caller::Subagent, "Bash", &bash("ls"), cwd).reason();
    for part in ["agent-guard.toml is malformed: ", "nope", "fix that file"] {
        assert!(reason.contains(part), "{part}: {reason}");
    }
}

#[test]
fn a_search_too_broad_to_check() {
    // Two nested repos and a `git` slower than the walk's time budget.
    let root = TempDir(std::env::temp_dir().join(format!("agent-guard-broad-{}", unique())));
    for name in ["a", "b"] {
        std::fs::create_dir_all(root.0.join(name).join(".git")).unwrap();
    }
    let path = format!(
        "{}/tests/common/slow-git:{}",
        env!("CARGO_MANIFEST_DIR"),
        std::env::var("PATH").unwrap()
    );
    let guard = Guard::new().with_env("PATH", &path);
    let search = ("Grep", json!({ "pattern": "x", "path": root.0 }), "/tmp");
    asked_in_person_only(&guard, "held-out-read", None, search);
    let log = guard.log();
    assert!(
        log.iter()
            .filter(|e| e["kind"] == "warn")
            .all(|e| !e["message"].as_str().unwrap().contains("asked")),
        "{log:?}"
    );
}

#[test]
fn a_real_denial_wins_over_a_question() {
    let guard = Guard::new();
    // The ask is the earlier rule, so only picking the strictest first gets this right.
    let repo = TempDir::repo(
        "[[rule]]\npattern = '^make ship'\ndecision = \"deny\"\nreason = \"Never ship.\"\n",
    );
    let out = call(
        &guard,
        Caller::Subagent,
        "Bash",
        &bash("npx create-foo && make ship"),
        repo.0.to_str().unwrap(),
    );
    assert_eq!(out.decision().as_deref(), Some("deny"));
    let reason = out.reason();
    assert!(reason.contains("Never ship."), "{reason}");
    assert!(!reason.contains("Nobody can approve"), "{reason}");
}
