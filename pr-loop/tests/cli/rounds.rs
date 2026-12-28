//! What `record` makes of the reports, round by round.

use crate::fixture::{error, finding, report, said, states, Fixture};
use serde_json::json;

#[test]
fn a_first_round_writes_each_finding_and_whether_it_blocks() {
    let f = Fixture::new();
    let head = f.commit("one\ntwo\n");
    let out = f.review(
        &[
            finding(json!({"severity": "critical", "title": "a", "scenario": null})),
            finding(json!({"severity": "medium", "title": "b"})),
            finding(json!({"severity": "medium", "title": "c", "scenario": null})),
            finding(json!({"severity": "low", "title": "d"})),
        ],
        &[],
    );
    assert_eq!(
        json!([
            out["version"],
            out["repo"],
            out["pr"],
            out["head"],
            out["round"],
            out["limitReached"],
            out["verdict"]
        ]),
        json!([1, "o/r", 7, head, 1, false, "blocking"])
    );
    assert_eq!(
        states(&out).iter().map(|s| s.2).collect::<Vec<_>>(),
        [true, true, false, false]
    );
}

#[test]
fn only_non_blocking_findings_read_as_clean() {
    let f = Fixture::new();
    f.commit("one\n");
    let out = f.review(&[], &[finding(json!({"severity": "low"}))]);
    assert_eq!(out["verdict"], "clean");
}

#[test]
fn a_late_medium_in_unchanged_code_does_not_block() {
    let f = Fixture::new();
    f.commit("one\ntwo\nthree\n");
    f.review(&[], &[]);
    f.commit("one\ntwo\nchanged\n");
    f.git(&["config", "color.ui", "always"]);
    let out = f.review(
        &[
            finding(json!({"severity": "medium", "line": 1, "title": "late"})),
            finding(json!({"severity": "medium", "line": 3, "title": "in the fix"})),
        ],
        &[finding(json!({"line": 2, "title": "late high"}))],
    );
    assert_eq!(out["round"], 2);
    assert_eq!(
        states(&out).iter().map(|s| s.2).collect::<Vec<_>>(),
        [false, true, true]
    );
}

#[test]
fn a_medium_beside_a_deleted_line_blocks() {
    let f = Fixture::new();
    f.commit("one\nguard\nthree\nfour\n");
    f.review(&[], &[]);
    f.commit("one\nthree\nfour\n");
    let out = f.review(
        &[
            finding(json!({"severity": "medium", "line": 2, "title": "unguarded"})),
            finding(json!({"severity": "medium", "line": 3, "title": "elsewhere"})),
        ],
        &[],
    );
    assert_eq!(
        states(&out).iter().map(|s| s.2).collect::<Vec<_>>(),
        [true, false]
    );
}

#[test]
fn a_medium_in_a_file_missing_at_the_head_blocks() {
    let f = Fixture::new();
    f.commit("one\n");
    f.review(&[], &[]);
    f.commit("two\n");
    let out = f.review(
        &[finding(json!({"severity": "medium", "file": "gone.ts"}))],
        &[],
    );
    assert_eq!(out["verdict"], "blocking");
}

#[test]
fn an_absolute_path_is_read_as_the_repo_path() {
    let f = Fixture::new();
    f.commit("one\n");
    f.review(&[], &[]);
    f.commit("one\ntwo\n");
    let out = f.review(
        &[finding(
            json!({"severity": "medium", "file": f.path("repo/a.ts")}),
        )],
        &[],
    );
    assert_eq!(out["findings"][0]["file"], "a.ts");
    assert_eq!(out["verdict"], "clean");
}

#[test]
fn severity_and_blocking_never_drop_and_a_later_scenario_is_kept() {
    let f = Fixture::new();
    f.commit("one\n");
    f.review(
        &[finding(
            json!({"severity": "medium", "confidence": "plausible", "scenario": null}),
        )],
        &[finding(json!({"severity": "medium"}))],
    );
    let first = f.saved();
    assert_eq!(states(&first).len(), 1);
    assert_eq!(first["findings"][0]["scenario"], "a user clicks");
    assert_eq!(first["findings"][0]["confidence"], "confirmed");
    assert_eq!(first["findings"][0]["blocks"], true);
    f.commit("one\ntwo\n");
    let out = f.review(
        &[finding(
            json!({"id": "f1", "severity": "low", "title": "reworded"}),
        )],
        &[],
    );
    assert_eq!(out["findings"][0]["severity"], "medium");
    assert_eq!(out["verdict"], "blocking");
}

#[test]
fn two_findings_of_one_report_never_merge() {
    let f = Fixture::new();
    f.commit("one\ntwo\n");
    let out = f.review(
        &[
            finding(json!({"id": "f1", "line": 1})),
            finding(json!({"id": "f1", "line": 2})),
            finding(json!({"line": 2})),
        ],
        &[finding(
            json!({"id": "f1", "file": "b.ts", "title": "other"}),
        )],
    );
    assert_eq!(states(&out).len(), 4);
}

#[test]
fn an_open_blocking_finding_still_counts_when_a_later_review_misses_it() {
    let f = Fixture::new();
    f.commit("one\n");
    f.review(&[finding(json!({}))], &[]);
    f.commit("two\n");
    assert_eq!(f.review(&[], &[])["verdict"], "blocking");
}

#[test]
fn a_partial_report_keeps_its_valid_findings_and_names_the_bad_field() {
    let cut = report(&[finding(json!({}))]);
    let cut = &cut[..cut.len() - 20];
    let drafted = format!("{}{cut}", report(&[]));
    let cases: [(Option<&str>, &str, usize); 6] = [
        (None, "no readable file", 1),
        (Some(""), "no complete json block", 1),
        (Some(cut), "no complete json block", 1),
        (Some(&drafted), "no complete json block", 1),
        (
            Some("```json\n{\"complete\": false, \"findings\": []}\n```\n"),
            "`complete`",
            1,
        ),
        (
            Some(&report(&[
                finding(json!({"title": "kept", "file": null, "line": null})),
                finding(json!({"severity": "urgent"})),
            ])),
            "finding 2: bad `severity`",
            2,
        ),
    ];
    for (spec, problem, findings) in cases {
        let f = Fixture::new();
        let head = f.commit("one\n");
        let out = f.record_as(&head, "7", [Some(&report(&[finding(json!({}))])), spec]);
        assert!(out.status.success());
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(problem), "{stderr}");
        assert_eq!(f.saved()["verdict"], "incomplete");
        assert_eq!(states(&f.saved()).len(), findings, "{problem}");
    }
}

#[test]
fn a_head_other_than_the_checkouts_full_sha_is_refused() {
    let f = Fixture::new();
    let old = f.commit("one\n");
    let new = f.commit("two\n");
    for head in [old.as_str(), &new[..8], "HEAD"] {
        let out = f.record_as(head, "7", [None, None]);
        assert!(error(&out).contains("full HEAD sha"));
    }
    assert!(error(&f.cli(&["status", "--head", &new[..8]])).contains("full commit sha"));
}

#[test]
fn a_verdict_reads_as_out_of_date_at_a_newer_head_and_another_pr_is_refused() {
    let f = Fixture::new();
    let head = f.commit("one\n");
    f.review(&[], &[]);
    assert_eq!(f.status()["verdict"], "clean");
    let out = f.record_as(&head, "8", [None, None]);
    assert!(error(&out).contains("belongs to o/r#7"));
    f.commit("two\n");
    assert_eq!(f.status()["verdict"], "out-of-date");
}

#[test]
fn a_report_under_a_persons_comment_id_is_a_finding_of_its_own() {
    let f = Fixture::new();
    f.pages(
        "issues/7/comments",
        &[&[said(5, json!({})), said(6, json!({"body": "nit: naming"}))]],
    );
    f.commit("one\n");
    f.review(&[], &[]);
    assert!(f.reply("c5", &["--answer"]).status.success());
    f.commit("two\n");
    let out = f.review(
        &[finding(json!({"id": "c5", "severity": "critical"}))],
        &[finding(json!({"id": "c6", "title": "worse than a nit"}))],
    );
    assert_eq!(f.status()["blocking"], json!(["f1", "f2"]));
    assert_eq!(out["findings"][0]["state"], "answered");
}

#[test]
fn a_finding_reported_again_takes_the_latest_text_and_keeps_what_it_replaced() {
    let f = Fixture::new();
    f.commit("one\n");
    f.review(
        &[finding(
            json!({"title": "no null check", "detail": "user may be null"}),
        )],
        &[],
    );
    let full = json!({"body": "b <!-- pr-loop:f1 -->"});
    assert!(f.post(&full).status.success());
    f.commit("fix\n");
    let out = f.review(
        &[finding(
            json!({"id": "f1", "severity": "low", "file": "b.ts", "line": 9,
            "title": "the admin path still skips it", "detail": "admin", "scenario": null}),
        )],
        &[],
    );
    let found = &out["findings"][0];
    assert_eq!(
        json!([
            found["title"],
            found["detail"],
            found["scenario"],
            found["file"],
            found["line"],
            found["severity"],
            found["blocks"]
        ]),
        json!([
            "the admin path still skips it",
            "admin",
            null,
            "b.ts",
            9,
            "high",
            true
        ])
    );
    let brief = f.ok(&["brief"]);
    assert!(brief.contains("user may be null"), "{brief}");
    assert!(brief.contains("a.ts:1"), "{brief}");
    // Another title in another file may be another problem, so the PR is told again.
    let without = json!({"body": "b <!-- pr-loop:review -->"});
    assert!(error(&f.post(&without)).contains("f1"));
}

#[test]
fn a_decided_findings_id_or_title_cannot_swallow_another_problem() {
    let f = Fixture::new();
    f.commit("one\n");
    f.review(&[finding(json!({}))], &[]);
    f.ok(&[
        "decide", "--id", "f1", "--reason", "ok", "--quote", "keep it", "--from", "session",
    ]);
    f.commit("two\n");
    let out = f.review(
        &[finding(
            json!({"id": "f1", "file": "b.ts", "title": "leaks a token"}),
        )],
        &[finding(json!({"line": 9}))],
    );
    assert_eq!(f.status()["blocking"], json!(["f2", "f3"]));
    assert_eq!(out["findings"][0]["state"], "decided");
    let out = f.review(
        &[finding(json!({"id": "f1", "title": "still broken"}))],
        &[],
    );
    assert_eq!(out["findings"][0]["state"], "decided");
    assert_eq!(f.status()["decided"][0]["title"], "still broken");
}

#[test]
fn a_report_that_names_another_head_or_none_makes_the_round_incomplete() {
    let f = Fixture::new();
    let old = f.commit("one\n");
    let head = f.commit("two\n");
    let stale = report(&[finding(json!({}))]).replace("@HEAD@", &old);
    let fresh = report(&[]);
    let out = f.record_as(&head, "7", [Some(&stale), Some(&fresh)]);
    assert!(out.status.success());
    assert_eq!(f.saved()["verdict"], "incomplete");
    assert!(states(&f.saved()).is_empty(), "a stale finding was counted");

    let unnamed = format!(
        "```json\n{}\n```\n",
        json!({"complete": true, "findings": [finding(json!({}))]})
    );
    assert!(f
        .record_as(&head, "7", [Some(&unnamed), Some(&fresh)])
        .status
        .success());
    assert_eq!(f.saved()["verdict"], "incomplete");
    assert_eq!(states(&f.saved()).len(), 1);
}
