//! `agent-guard report` over a fixture log.
#![expect(
    clippy::unwrap_used,
    reason = "integration-test helpers sit outside #[test] fns, so clippy treats them as production; a failed setup should fail the test"
)]
#[path = "common/unique.rs"]
mod unique;

use std::io::Write;
use std::process::Command;
use unique::unique;

const LOG: &str = r#"{"ts":"2026-01-01T00:00:00Z","id":"aaaaaaaa","rule":"mail-read","decision":"deny","tool":"Bash","subject":"first"}
{"ts":"2026-01-01T00:01:00Z","id":"bbbbbbbb","rule":"mail-read","decision":"deny","tool":"Bash","subject":"second"}
{"ts":"2026-01-01T00:02:00Z","id":"cccccccc","rule":"mail-read","decision":"deny","tool":"Bash","subject":"third"}
{"ts":"2026-01-01T00:03:00Z","id":"dddddddd","rule":"git-push","decision":"deny","tool":"Bash","subject":"git push"}
{"ts":"2026-01-01T00:04:00Z","kind":"fp","ref":"bbbbbbbb","note":"wrong"}
{"ts":"2026-01-01T00:04:30Z","kind":"fp","ref":"bbbbbbbb","note":"again"}
{"ts":"2026-01-01T00:05:00Z","kind":"fp","ref":"zzzzzzzz","note":"unknown id"}
{"ts":"2026-01-01T00:06:00Z","kind":"error","message":"boom"}
not json
"#;

fn report(log: Option<&str>) -> String {
    let state = std::env::temp_dir().join(format!("agent-guard-report-{}", unique()));
    let _ = std::fs::remove_dir_all(&state);
    if let Some(log) = log {
        std::fs::create_dir_all(state.join("agent-guard")).unwrap();
        std::fs::File::create(state.join("agent-guard/blocks.jsonl"))
            .unwrap()
            .write_all(log.as_bytes())
            .unwrap();
    }
    let out = Command::new(env!("CARGO_BIN_EXE_agent-guard"))
        .arg("report")
        .env("XDG_STATE_HOME", &state)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&state);
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn counts_blocks_and_false_positive_rate_per_rule() {
    let out = report(Some(LOG));
    let row = |rule: &str| {
        out.lines()
            .find(|l| l.starts_with(rule))
            .unwrap_or_else(|| panic!("no row for {rule}:\n{out}"))
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(row("mail-read"), "mail-read 3 1 0 33%");
    assert_eq!(row("git-push"), "git-push 1 0 0 0%");
}

#[test]
fn a_fix_closes_only_its_own_rules_marks_made_before_it() {
    let log = format!(
        "{LOG}{}\n{}\n{}\n",
        r#"{"ts":"2026-01-01T00:07:00Z","kind":"fp","ref":"dddddddd","note":""}"#,
        r#"{"ts":"2026-01-01T00:08:00Z","kind":"fixed","rule":"mail-read"}"#,
        r#"{"ts":"2026-01-01T00:09:00Z","kind":"fp","ref":"bbbbbbbb","note":"marked twice"}"#,
    );
    // Logged before the fix and marked after it, then logged after the fix and marked.
    let log = format!(
        "{log}{}\n{}\n{}\n",
        r#"{"ts":"2026-01-01T00:10:00Z","kind":"fp","ref":"cccccccc","note":""}"#,
        r#"{"ts":"2026-01-01T00:11:00Z","id":"eeeeeeee","rule":"mail-read","decision":"deny"}"#,
        r#"{"ts":"2026-01-01T00:12:00Z","kind":"fp","ref":"eeeeeeee","note":""}"#,
    );
    let out = report(Some(&log));
    let row = |rule: &str| {
        out.lines()
            .find(|l| l.starts_with(rule))
            .unwrap_or_else(|| panic!("no row for {rule}:\n{out}"))
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(row("mail-read"), "mail-read 4 1 2 75%");
    assert_eq!(row("git-push"), "git-push 1 1 0 100%");
}

#[test]
fn lists_unmarked_blocks_newest_first_with_ids() {
    let out = report(Some(LOG));
    let unmarked = out.split("Unmarked").nth(1).expect("unmarked section");
    let ids: Vec<_> = ["dddddddd", "cccccccc", "aaaaaaaa"]
        .iter()
        .map(|id| unmarked.find(id).unwrap_or_else(|| panic!("{id} missing")))
        .collect();
    assert!(ids.windows(2).all(|w| w[0] < w[1]), "order: {unmarked}");
    assert!(!unmarked.contains("bbbbbbbb"));
}

#[test]
fn an_empty_log_says_so() {
    assert!(report(None).contains("no blocks"));
}

#[test]
fn a_relative_state_home_is_ignored_for_the_one_under_home() {
    let home = std::env::temp_dir().join(format!("agent-guard-home-{}", unique()));
    let _ = std::fs::remove_dir_all(&home);
    let dir = home.join(".local/state/agent-guard");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("blocks.jsonl"), LOG).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_agent-guard"))
        .arg("report")
        .current_dir(&home)
        .env("HOME", &home)
        .env("XDG_STATE_HOME", "relative")
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&home);
    let out = String::from_utf8(out.stdout).unwrap();
    assert!(out.contains("mail-read"), "{out}");
}
