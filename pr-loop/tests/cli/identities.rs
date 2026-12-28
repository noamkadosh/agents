//! Which GitHub identity each write uses, and which comments are the loop's own.

use crate::fixture::{error, finding, said, states, Fixture, AUTHOR, REVIEWER};
use serde_json::{json, Value};

fn by(id: u64, login: &str, body: &str) -> Value {
    let kind = if login.ends_with("[bot]") {
        "Bot"
    } else {
        "User"
    };
    said(
        id,
        json!({"body": body, "user": {"login": login, "type": kind}}),
    )
}

fn open_pr_of(f: &Fixture, login: &str) {
    f.pr(json!({"user": {"login": login}}));
}

fn review_of_f1() -> Value {
    json!({"body": "Round 1 <!-- pr-loop:review -->",
        "comments": [{"path": "a.ts", "line": 1, "body": "x <!-- pr-loop:f1 -->"}]})
}

fn roles(written: &[(&str, &str)]) -> Vec<(String, String)> {
    written
        .iter()
        .map(|(role, what)| ((*role).to_owned(), (*what).to_owned()))
        .collect()
}

/// A round with one blocking finding: posted, replied to and fixed by a push.
fn whole_round(f: &Fixture, pr_by: &str) -> (std::process::Output, String) {
    let remote = f.origin();
    f.commit("one\n");
    open_pr_of(f, pr_by);
    f.review(&[finding(json!({}))], &[]);
    assert!(f.post(&review_of_f1()).status.success());
    let out = f.reply("f1", &[]);
    assert!(out.status.success(), "{}", error(&out));
    let head = f.commit("fix\n");
    assert!(f.push().status.success());
    assert_eq!(remote(), head);
    (out, head)
}

const THE_WRITES: [(&str, &str); 3] = [
    ("reviewer", "repos/o/r/pulls/7/reviews"),
    ("author", "repos/o/r/issues/7/comments"),
    ("author", "push"),
];

#[test]
fn the_reviewer_app_reviews_and_the_author_app_replies_and_pushes() {
    let f = Fixture::new();
    f.apps(true, true);
    whole_round(&f, AUTHOR);
    let check = [("reviewer", "repos/o/r/check-runs")];
    assert_eq!(f.written_as(), roles(&[&check[..], &THE_WRITES].concat()));
    assert_eq!(f.sent()[1].1["event"], "COMMENT");
}

#[test]
fn without_the_apps_the_fallback_note_is_passed_on_and_nothing_else_changes() {
    let f = Fixture::new();
    f.apps(false, false);
    let (reply, _) = whole_round(&f, "me");
    assert_eq!(f.written_as(), roles(&THE_WRITES));
    let notes = String::from_utf8_lossy(&reply.stderr).into_owned();
    assert_eq!(notes.matches("the author App").count(), 1, "{notes}");
}

#[test]
fn without_as_agent_gh_and_git_run_alone() {
    let f = Fixture::new();
    whole_round(&f, "me");
    assert!(f.written_as().is_empty());
    assert_eq!(f.sent().len(), 2);
}

#[test]
fn a_failing_app_sends_nothing() {
    let f = Fixture::new();
    let remote = f.origin();
    f.commit("one\n");
    f.apps(true, true);
    open_pr_of(&f, AUTHOR);
    f.review(&[finding(json!({}))], &[]);
    let checked = f.sent().len();
    f.break_app("reviewer");
    assert!(error(&f.post(&review_of_f1())).contains("the reviewer App's key is unreadable"));
    for broken in ["author", "whoami"] {
        f.break_app(broken);
        for out in [f.post(&review_of_f1()), f.reply("f1", &[])] {
            assert!(error(&out).contains("key is unreadable"), "{broken}");
        }
    }
    f.break_app("author");
    assert!(error(&f.push()).contains("the author App's key is unreadable"));
    assert_eq!(f.sent().len(), checked);
    assert!(remote().is_empty());
}

#[test]
fn a_loop_started_before_the_apps_finishes_after_them() {
    let f = Fixture::new();
    f.commit("one\n");
    open_pr_of(&f, "me");
    f.review(&[finding(json!({}))], &[]);
    assert!(f.post(&review_of_f1()).status.success());
    let sent = f.sent();
    let mut review = by(90, "me", sent[0].1["body"].as_str().unwrap());
    review["state"] = json!("COMMENTED");
    f.pages("pulls/7/reviews", &[&[review]]);
    let mut line = by(91, "me", "x <!-- pr-loop:f1 -->");
    line["pull_request_review_id"] = json!(90);
    f.pages("pulls/7/comments", &[&[line]]);

    f.apps(true, true);
    assert_eq!(f.ok(&["comments"]), "[]");
    assert!(f.post(&review_of_f1()).status.success());
    // What was added since is the check the Apps make possible.
    assert_eq!(f.sent().len(), 2, "the earlier review was sent again");
    assert_eq!(f.sent()[1].0, "repos/o/r/check-runs");
    assert!(f.reply("f1", &[]).status.success());
    assert_eq!(f.sent()[2].0, "repos/o/r/pulls/7/comments/91/replies");
    assert_eq!(states(&f.saved()).len(), 1);
}

#[test]
fn on_an_app_pr_only_the_apps_are_the_loop_and_the_user_is_a_person() {
    let f = Fixture::new();
    f.apps(true, true);
    f.commit("one\n");
    open_pr_of(&f, AUTHOR);
    f.pages(
        "issues/7/comments",
        &[&[
            by(1, "me", "why this way?"),
            by(2, "me", "not like this <!-- pr-loop:f1 -->"),
            by(3, AUTHOR, "replied <!-- pr-loop:f1 -->"),
            by(4, AUTHOR, "an unmarked note"),
            by(5, REVIEWER, "a review <!-- pr-loop:review -->"),
            by(6, "ci[bot]", "build failed"),
            by(7, REVIEWER, "a separate review found a bug"),
            by(8, REVIEWER, "nit: naming"),
        ]],
    );
    f.review(&[], &[]);
    let status = f.status();
    // An unmarked post by the reviewer App is a separate review's finding.
    assert_eq!(status["blocking"], json!(["c1", "c2", "c7"]));
    assert_eq!(status["bots"][0]["id"], "c6");
    assert_eq!(status["bots"].as_array().unwrap().len(), 1);
    assert_eq!(states(&f.saved()).len(), 5);
}

#[test]
fn the_users_marked_comment_stays_the_loops_where_the_loop_posts_as_the_user() {
    // The user's own PR, and an App PR where one role falls back to the user.
    for (author, reviewer, pr_by) in [(true, true, "me"), (true, false, AUTHOR)] {
        let f = Fixture::new();
        f.apps(author, reviewer);
        f.commit("one\n");
        open_pr_of(&f, pr_by);
        f.pages(
            "issues/7/comments",
            &[&[
                by(1, "me", "why this way?"),
                by(2, "me", "ours <!-- pr-loop:f1 -->"),
                by(3, REVIEWER, "ours too <!-- pr-loop:review -->"),
            ]],
        );
        f.review(&[], &[]);
        assert_eq!(f.status()["blocking"], json!(["c1"]), "{pr_by}");
        assert_eq!(states(&f.saved()).len(), 1);
    }
}

#[test]
fn a_role_whoami_reports_an_error_on_sends_nothing() {
    for role in ["author", "reviewer"] {
        let f = Fixture::new();
        f.apps(true, true);
        f.commit("one\n");
        open_pr_of(&f, AUTHOR);
        f.review(&[finding(json!({}))], &[]);
        let checked = f.sent().len();
        f.app_error(role, "GitHub answered 401 to /app");
        for out in [f.post(&review_of_f1()), f.reply("f1", &[])] {
            assert!(error(&out).contains("401"), "{role}: {}", error(&out));
        }
        assert_eq!(f.sent().len(), checked);
    }
}
