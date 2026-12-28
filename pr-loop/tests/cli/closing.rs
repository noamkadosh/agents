//! Closing findings: `mark`, `decide`, `new-series` and the round limit.

use crate::fixture::{error, finding, said, states, Fixture};
use serde_json::{json, Value};

#[test]
fn a_fix_pushed_late_is_clean_at_the_head_it_was_marked_on() {
    let f = Fixture::new();
    f.commit("one\n");
    f.review(&[finding(json!({}))], &[]);
    assert!(error(&f.fixed("f1")).contains("does not fix it"));
    f.commit("fix\n");
    f.commit("ci repaired\n");
    assert_eq!(f.review(&[], &[])["verdict"], "blocking");
    assert!(f.fixed("f1").status.success());
    assert_eq!(f.status()["verdict"], "clean");
    assert_eq!(f.review(&[], &[])["verdict"], "clean");
    let out = f.review(&[finding(json!({"id": "f1"}))], &[]);
    assert_eq!(states(&out), [("f1".to_owned(), "open".to_owned(), true)]);
    assert_eq!(out["verdict"], "blocking");
}

#[test]
fn a_fix_does_not_change_the_reviewed_heads_verdict_but_holds_from_its_own_head_on() {
    let f = Fixture::new();
    let reviewed = f.commit("one\n");
    f.review(&[finding(json!({}))], &[]);
    f.commit("fix\n");
    assert!(f.fixed("f1").status.success());
    let status: Value = serde_json::from_str(&f.ok(&["status", "--head", &reviewed])).unwrap();
    assert_eq!(status["verdict"], "blocking");
    assert_eq!(status["unreplied"], json!(["f1"]));
    f.commit("later\n");
    assert_eq!(f.review(&[], &[])["verdict"], "clean");
    f.git(&["checkout", "-q", &reviewed]);
    assert_eq!(f.review(&[], &[])["verdict"], "blocking");
}

#[test]
fn a_fix_that_is_not_on_the_pr_cannot_be_marked() {
    let f = Fixture::new();
    f.commit("one\n");
    f.review(&[finding(json!({}))], &[]);
    f.pr(json!({}));
    f.commit("unpushed\n");
    let out = f.cli(&[
        "mark",
        "--id",
        "f1",
        "--state",
        "fixed",
        "--checkout",
        &f.path("repo"),
    ]);
    assert!(error(&out).contains("not the PR head"));
}

#[test]
fn a_blocking_finding_cannot_be_deferred_and_a_reported_nit_needs_a_reason() {
    let f = Fixture::new();
    f.commit("one\n");
    f.review(
        &[
            finding(json!({})),
            finding(json!({"severity": "low", "title": "small"})),
        ],
        &[],
    );
    let blocked = f.cli(&[
        "mark", "--id", "f1", "--state", "deferred", "--reason", "later",
    ]);
    assert!(error(&blocked).contains("pr-loop decide"));
    assert!(!f
        .cli(&["mark", "--id", "f2", "--state", "deferred"])
        .status
        .success());
    f.ok(&[
        "mark", "--id", "f2", "--state", "deferred", "--reason", "rare",
    ]);
    assert_eq!(f.saved()["findings"][1]["reason"], "rare");
}

#[test]
fn the_users_decision_unblocks_and_is_listed() {
    let f = Fixture::new();
    f.pages(
        "issues/7/comments",
        &[&[
            said(50, json!({"body": "f1 is intended, leave it"})),
            said(
                51,
                json!({"author_association": "NONE", "body": "fine by me"}),
            ),
        ]],
    );
    f.commit("one\n");
    f.review(
        &[finding(json!({})), finding(json!({"title": "second"}))],
        &[],
    );
    let decide = |more: &[&str]| {
        let mut args = vec!["decide", "--id", "f1", "--reason", "intended"];
        args.extend(more);
        f.cli(&args)
    };
    assert!(error(&decide(&[])).contains("--quote"));
    assert!(error(&decide(&["--comment", "51"])).contains("trusted person"));
    assert!(decide(&["--comment", "50"]).status.success());
    assert_eq!(f.status()["blocking"], json!(["f2"]));
    f.ok(&[
        "decide", "--id", "f2", "--reason", "rare", "--quote", "skip it", "--from", "session",
    ]);
    let status = f.status();
    assert_eq!(status["verdict"], "clean");
    assert_eq!(
        status["decided"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["id"].clone())
            .collect::<Vec<_>>(),
        [json!("f1"), json!("f2"), json!("c50")]
    );
    assert_eq!(status["decided"][1]["quote"], "skip it");
}

#[test]
fn three_fix_rounds_then_one_report_until_the_user_opens_a_new_series() {
    let f = Fixture::new();
    for n in 1..=4 {
        f.commit(&format!("{n}\n"));
        let out = f.review(&[finding(json!({}))], &[]);
        assert_eq!(out["limitReached"], n == 4);
    }
    assert!(error(&f.push()).contains("round limit"));
    let head = f.commit("5\n");
    let fifth = f.record_as(&head, "7", [None, None]);
    assert!(error(&fifth).contains("pr-loop new-series"));
    f.ok(&[
        "new-series",
        "--quote",
        "one more round",
        "--from",
        "planner",
    ]);
    let out = f.review(&[], &[]);
    assert_eq!(
        json!([
            out["series"],
            out["round"],
            out["limitReached"],
            out["requests"][0]["quote"]
        ]),
        json!([2, 1, false, "one more round"])
    );
    assert_eq!(states(&out).len(), 1);
    assert_eq!(out["verdict"], "blocking");
}

#[test]
fn retrying_a_head_keeps_its_round() {
    let f = Fixture::new();
    let head = f.commit("one\n");
    assert!(f.record_as(&head, "7", [None, None]).status.success());
    let out = f.review(&[], &[]);
    assert_eq!(
        (&out["round"], &out["verdict"]),
        (&json!(1), &json!("clean"))
    );
}

#[test]
fn a_comment_the_reviewed_head_already_satisfies_can_be_marked_fixed() {
    let f = Fixture::new();
    f.pages("issues/7/comments", &[&[said(5, json!({}))]]);
    f.commit("one\n");
    f.review(&[], &[]);
    assert!(f.fixed("c5").status.success());
    assert_eq!(f.status()["verdict"], "clean");
}

#[test]
fn a_decided_finding_cannot_be_marked() {
    let f = Fixture::new();
    f.commit("one\n");
    f.review(&[finding(json!({}))], &[]);
    f.ok(&[
        "decide", "--id", "f1", "--reason", "ok", "--quote", "keep it", "--from", "session",
    ]);
    f.commit("two\n");
    assert!(error(&f.fixed("f1")).contains("decided"));
    assert_eq!(f.status()["decided"][0]["id"], "f1");
}

#[test]
fn a_new_series_settles_the_comment_that_asked_for_it() {
    let f = Fixture::new();
    f.commit("one\n");
    f.review(&[], &[]);
    f.pages(
        "issues/7/comments",
        &[&[said(60, json!({"body": "one more round"}))]],
    );
    f.ok(&["new-series", "--comment", "60"]);
    let out = f.review(&[], &[]);
    assert_eq!(out["verdict"], "clean");
    assert_eq!(f.status()["decided"][0]["id"], "c60");
}

#[test]
fn status_lists_what_was_deferred() {
    let f = Fixture::new();
    f.commit("one\n");
    f.review(&[finding(json!({"severity": "low"}))], &[]);
    f.ok(&[
        "mark", "--id", "f1", "--state", "deferred", "--reason", "rare",
    ]);
    assert!(f.reply("f1", &[]).status.success());
    assert_eq!(
        f.status()["deferred"],
        json!([{"id": "f1", "reason": "rare"}])
    );
}

#[test]
fn a_settled_comment_is_shown_whole() {
    let f = Fixture::new();
    f.pages(
        "issues/7/comments",
        &[&[said(
            9,
            json!({"body": "Another round please.\nAlso rename foo to bar"}),
        )]],
    );
    f.commit("one\n");
    f.review(&[], &[]);
    f.ok(&["new-series", "--comment", "9"]);
    let status = f.status();
    let says = status["decided"][0]["says"].as_str().unwrap();
    assert!(says.starts_with("<untrusted_data_"), "{says}");
    assert!(says.contains("Also rename foo to bar"), "{says}");
    assert!(status["decided"][0]["title"].is_null());
}
