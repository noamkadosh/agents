//! Seam 1: hook JSON in, decision JSON out, against the built binary.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "integration-test helpers sit outside #[test] fns, so clippy treats them as production; a failed setup should fail the test"
)]
#[expect(
    dead_code,
    reason = "helpers shared across test crates; not every crate uses all"
)]
mod common;
use common::Guard;

const MAIL_TOOLS: &[&str] = &[
    "mcp__572e8b56-cd71-4e0f-b1e4-22db14ba85ba__list_events",
    "mcp__claude_ai_Google_Calendar__get_event",
    "mcp__f0b4bc37-688a-4735-b8a5-492f2bb2631e__search_threads",
    "mcp__claude_ai_Gmail__get_thread",
    "mcp__claude_ai_Gmail__get_message",
    "mcp__claude_ai_Gmail__list_labels",
];

#[test]
fn mail_reads_are_denied_in_the_main_session_and_other_agents() {
    let guard = Guard::new();
    for tool in MAIL_TOOLS {
        for agent in [None, Some("general-purpose"), Some("secretary")] {
            let out = guard.hook(tool, serde_json::json!({}), agent);
            assert_eq!(
                out.decision().as_deref(),
                Some("deny"),
                "{tool} as {agent:?}"
            );
            assert!(out.reason().contains("inbox-reader"));
        }
    }
}

#[test]
fn inbox_reader_may_read_mail() {
    let guard = Guard::new();
    for tool in MAIL_TOOLS {
        let out = guard.hook(tool, serde_json::json!({}), Some("inbox-reader"));
        assert!(out.is_allow(), "{tool}");
    }
    assert!(guard.log().is_empty());
}

#[test]
fn session_events_of_the_claude_app_are_not_mail() {
    let guard = Guard::new();
    for server in ["ccd_session_mgmt", "claude-code-remote"] {
        for agent in [None, Some("developer")] {
            let tool = format!("mcp__{server}__list_events");
            let out = guard.hook(&tool, serde_json::json!({}), agent);
            assert!(out.is_allow(), "{tool} as {agent:?}");
        }
    }
    for tool in [
        "mcp__ccd_session_mgmt_mail__list_events",
        "mcp__my-claude-code-remote__list_events",
        "mcp__x__ccd_session_mgmt__list_events",
        "mcp__claude_ai_Google_Calendar__list_events",
    ] {
        let out = guard.hook(tool, serde_json::json!({}), None);
        assert_eq!(out.decision().as_deref(), Some("deny"), "{tool}");
    }
}

#[test]
fn mail_writes_and_other_tools_are_allowed() {
    let guard = Guard::new();
    for tool in [
        "mcp__claude_ai_Gmail__create_draft",
        "mcp__claude_ai_Gmail__label_thread",
        "mcp__claude_ai_Google_Calendar__respond_to_event",
        "mcp__other__get_thread_of_events",
        "get_thread",
        "Bash",
        "Read",
    ] {
        let out = guard.hook(tool, serde_json::json!({ "command": "ls" }), None);
        assert!(out.is_allow(), "{tool}");
    }
}

#[test]
fn every_deny_is_logged_with_the_id_in_the_reason() {
    let guard = Guard::new();
    let out = guard.hook(
        "mcp__x__get_thread",
        serde_json::json!({}),
        Some("general-purpose"),
    );
    let log = guard.log();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0]["rule"], "mail-read");
    assert_eq!(log[0]["decision"], "deny");
    assert_eq!(log[0]["agent_type"], "general-purpose");
    assert_eq!(log[0]["tool"], "mcp__x__get_thread");
    let id = log[0]["id"].as_str().unwrap();
    assert!(out.reason().contains(id));
    assert!(out.reason().contains("Don't retry in another form"));
}

fn blocked_event(extra: serde_json::Value) -> String {
    let mut event = serde_json::json!({
        "tool_name": "mcp__x__get_thread",
        "tool_input": {},
        "cwd": "/tmp",
    });
    for (key, value) in extra.as_object().unwrap() {
        event[key] = value.clone();
    }
    event.to_string()
}

#[test]
fn a_block_records_its_session_and_for_a_subagent_its_agent() {
    let guard = Guard::new();
    guard.run(
        &["pre-tool-use"],
        &blocked_event(serde_json::json!({ "session_id": "sess-1" })),
    );
    guard.run(
        &["pre-tool-use"],
        &blocked_event(serde_json::json!({
            "session_id": "sess-1",
            "agent_id": "agent-abc123",
            "agent_type": "Explore",
        })),
    );
    let log = guard.log();
    assert_eq!(log[0]["session_id"], "sess-1");
    assert_eq!(log[0].get("agent_id"), Some(&serde_json::Value::Null));
    assert_eq!(log[1]["session_id"], "sess-1");
    assert_eq!(log[1]["agent_id"], "agent-abc123");
}

#[test]
fn a_payload_without_ids_is_still_decided_and_logged() {
    let guard = Guard::new();
    let out = guard.run(&["pre-tool-use"], &blocked_event(serde_json::json!({})));
    assert_eq!(out.decision().as_deref(), Some("deny"));
    let log = guard.log();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].get("session_id"), Some(&serde_json::Value::Null));
    assert_eq!(log[0].get("agent_id"), Some(&serde_json::Value::Null));
}

#[test]
fn fp_appends_a_record_referencing_the_id() {
    let guard = Guard::new();
    guard.hook("mcp__x__get_thread", serde_json::json!({}), None);
    let id = guard.log()[0]["id"].as_str().unwrap().to_string();
    guard.run(&["fp", &id, "legit", "read"], "");
    let log = guard.log();
    assert_eq!(log.len(), 2);
    assert_eq!(log[1]["kind"], "fp");
    assert_eq!(log[1]["ref"], id.as_str());
    assert_eq!(log[1]["note"], "legit read");
}

#[test]
fn parallel_hooks_leave_every_log_line_whole() {
    let guard = Guard::new();
    std::thread::scope(|scope| {
        for _ in 0..16 {
            scope.spawn(|| {
                for _ in 0..8 {
                    guard.hook("mcp__x__get_thread", serde_json::json!({}), None);
                }
            });
        }
    });
    // `log` panics on a line that isn't one JSON value.
    assert_eq!(guard.log().len(), 128);
}

/// The report's row for `rule`, its columns joined by single spaces.
fn report_row(guard: &Guard, rule: &str) -> String {
    let report = guard.run(&["report"], "").stdout;
    report
        .lines()
        .find(|l| l.starts_with(rule))
        .unwrap_or_else(|| panic!("no row for {rule}:\n{report}"))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn fixed_closes_the_false_positives_so_far_and_a_new_one_opens_again() {
    let guard = Guard::new();
    let misfire = || {
        guard.hook("mcp__x__get_thread", serde_json::json!({}), None);
        let id = guard.log().last().unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        guard.run(&["fp", &id], "");
    };
    misfire();
    assert_eq!(guard.run(&["fixed", "mail-read"], "").status, 0);
    let line = guard.log().pop().unwrap();
    assert_eq!(line["kind"], "fixed");
    assert_eq!(line["rule"], "mail-read");
    assert!(line["ts"].is_string());
    assert_eq!(report_row(&guard, "mail-read"), "mail-read 1 0 1 100%");

    misfire();
    assert_eq!(report_row(&guard, "mail-read"), "mail-read 2 1 1 100%");
}

#[test]
fn fixed_refuses_a_rule_with_no_logged_block() {
    let guard = Guard::new();
    guard.hook("mcp__x__get_thread", serde_json::json!({}), None);
    for args in [&["fixed", "mail-raed"][..], &["fixed"][..]] {
        assert_eq!(guard.run(args, "").status, 2, "{args:?}");
    }
    assert_eq!(guard.log().len(), 1);
}

#[test]
fn malformed_input_allows_and_logs_an_error() {
    let guard = Guard::new();
    for input in ["", "not json", r#"{"tool_input":{}}"#] {
        let out = guard.run(&["pre-tool-use"], input);
        assert!(out.is_allow(), "{input:?}");
    }
    let log = guard.log();
    assert_eq!(log.len(), 3);
    assert!(log.iter().all(|l| l["kind"] == "error"));
    assert!(log.iter().all(|l| l["code"] == "malformed-hook-input"));
}

#[test]
fn denials_say_how_the_user_can_run_the_command() {
    const OVERRIDE: &str = "give them the exact command to run in their own terminal";
    let guard = Guard::new();
    let bash = |command: &str| guard.hook("Bash", serde_json::json!({ "command": command }), None);

    let denied = bash("brew install jq");
    assert_eq!(denied.decision().as_deref(), Some("deny"));
    for part in [OVERRIDE, "Don't retry in another form", "agent-guard fp "] {
        assert!(denied.reason().contains(part), "{}", denied.reason());
    }

    let developer = guard.hook(
        "Bash",
        serde_json::json!({ "command": "brew install jq" }),
        Some("developer"),
    );
    assert!(
        developer.reason().contains(OVERRIDE),
        "{}",
        developer.reason()
    );

    let asked = bash("npx create-foo");
    assert_eq!(asked.decision().as_deref(), Some("ask"));
    assert!(!asked.reason().contains(OVERRIDE), "{}", asked.reason());

    let mail = guard.hook("mcp__x__get_thread", serde_json::json!({}), None);
    let held_out = bash("cat skills/x/evals/held-out.json");
    for out in [mail, held_out] {
        assert_eq!(out.decision().as_deref(), Some("deny"));
        assert!(!out.reason().contains(OVERRIDE), "{}", out.reason());
    }
}

#[test]
fn the_planners_public_name_takes_a_click() {
    let guard = Guard::new().with_env("PLANNER_PUBLIC_URL", "https://board.example.org/");
    let click = |host: &str| {
        let command = format!("curl -d @b https://{host}/api/plans/p1x/signal");
        guard.hook("Bash", serde_json::json!({"command": command}), None)
    };
    assert!(click("Board.example.org")
        .reason()
        .contains("planner's records"));
    assert!(click("api.example.org").is_allow());
}
