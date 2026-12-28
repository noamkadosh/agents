//! `scorecard update --notify`, with a stand-in notifier.
use crate::program::{pr, record, text, Github};
use jiff::{civil::Date, Span, Timestamp};
use serde_json::json;
use std::process::Output;

const NOTIFIER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stand-in/notify-send");

/// The Los Angeles date `days` ago.
fn days_ago(days: i64) -> Date {
    let today = Timestamp::now()
        .in_tz("America/Los_Angeles")
        .unwrap()
        .date();
    today.checked_sub(Span::new().days(days)).unwrap()
}

fn noon(days: i64) -> String {
    format!("{}T20:00:00Z", days_ago(days))
}

fn last_monday() -> Date {
    let day = days_ago(7);
    let back = i64::from(day.weekday().to_monday_zero_offset());
    days_ago(7 + back)
}

fn notify(github: &Github) -> Output {
    github.run(&["update", "--notify", NOTIFIER])
}

/// The notifier's arguments, over every call.
fn notified(github: &Github) -> Vec<String> {
    std::fs::read_to_string(github.0.join("gh/notified"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_run_shows_last_weeks_numbers_in_one_line() {
    let github = Github::new();
    // Last week's PR, between one from this week and one from the week before last.
    github.prs(&[pr(1, &noon(0)), pr(2, &noon(7)), pr(3, &noon(14))]);

    let out = notify(&github);

    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        notified(&github),
        [
            "--app-name=agent-log".to_owned(),
            "--".to_owned(),
            "PR scorecard".to_owned(),
            format!(
                "Week of {}: 1 PR, first push 0/0, 0 review comments, 0 reverted, \
                 cost unknown, 0 typed messages",
                last_monday()
            ),
        ]
    );
    // The log has the line too.
    let line = notified(&github).pop().unwrap();
    assert!(text(&out.stderr).contains(&format!("notification: PR scorecard: {line}")));
}

#[test]
fn a_week_with_nothing_says_so() {
    let github = Github::new();
    github.prs(&[pr(1, &noon(14))]);

    assert!(notify(&github).status.success());

    assert_eq!(
        notified(&github).last().unwrap(),
        &format!("Week of {}: no PRs or typed messages", last_monday())
    );
}

#[test]
fn a_partial_failure_shows_the_reason_and_still_saves() {
    let github = Github::new();
    github.prs(&[pr(1, &noon(7))]);
    std::fs::remove_dir(github.0.join(".claude/projects")).unwrap();

    let out = notify(&github);

    assert_eq!(out.status.code(), Some(1));
    let shown = notified(&github);
    assert_eq!(
        shown[..4],
        [
            "--app-name=agent-log",
            "--urgency=critical",
            "--",
            "PR scorecard failed"
        ]
    );
    assert!(
        shown[4].starts_with("not collected: transcripts ("),
        "{}",
        shown[4]
    );
    assert_eq!(shown.len(), 5);
    assert_eq!(record(&github.saved(), 1)["title"], "change 1");
}

#[test]
fn a_total_failure_is_one_bounded_line_without_markup_or_tokens() {
    let github = Github::new();
    std::fs::create_dir_all(github.file().parent().unwrap()).unwrap();
    // The refusal quotes the unknown field, so this text reaches the reason.
    let field = format!("a\nb <i>&amp;\\074 ghp_Abc123 {}", "long ".repeat(100));
    let mut saved = json!({"version": 1, "prs": {}, "sessions": {}, "messages": {}});
    saved[field] = json!(1);
    std::fs::write(github.file(), saved.to_string()).unwrap();

    let out = notify(&github);

    assert_eq!(out.status.code(), Some(1));
    // The journal gets all of it, the reason as printed included.
    let error = text(&out.stderr);
    assert!(error.contains("Error: "), "{error}");
    assert!(error.contains("[token]"), "{error}");
    assert!(!error.contains("ghp_"), "{error}");

    let shown = notified(&github);
    assert_eq!(shown.len(), 5, "{shown:?}");
    let body = &shown[4];
    assert!(body.contains("a b (i)+amp;/074 [token] long"), "{body}");
    assert!(body.chars().count() <= 200, "{}", body.chars().count());
    assert!(body.ends_with('…'), "{body}");
    assert!(!body.contains("ghp_"), "{body}");
}

#[test]
fn a_notifier_that_fails_or_is_missing_keeps_the_runs_result() {
    let github = Github::new();
    github.prs(&[pr(1, &noon(7))]);
    std::fs::write(github.0.join("gh/notify-fails"), "").unwrap();

    let failing = notify(&github);
    let missing = github.run(&["update", "--notify", "/nonexistent/notify-send"]);

    for out in [failing, missing] {
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert!(text(&out.stdout).starts_with("1 PRs saved"));
        assert!(
            text(&out.stderr).contains("notification not shown"),
            "{}",
            text(&out.stderr)
        );
    }
    assert_eq!(record(&github.saved(), 1)["title"], "change 1");

    github.forget("pulls.1");
    let out = notify(&github);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("Error: not collected: GitHub"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn a_plain_update_does_not_notify() {
    let github = Github::new();
    github.prs(&[pr(1, &noon(7))]);

    github.update();

    assert_eq!(notified(&github), Vec::<String>::new());
}
