//! The `agent-review` check the reviewer App posts for a reviewed commit.

use crate::fixture::{base, diff, error, finding, report, said, Fixture, AUTHOR};
use serde_json::{json, Value};
use std::process::Output;

const REVIEWER_APP: u64 = 6_382_191;
const AUTHOR_APP: u64 = 6_382_161;
const RUNS: &str = "repos/o/r/check-runs";

fn with_apps() -> (Fixture, String) {
    let f = Fixture::new();
    f.apps(true, true);
    let head = f.commit("one\n");
    f.pr(json!({"user": {"login": AUTHOR}, "changed_files": 1}));
    (f, head)
}

/// The check writes, in order.
fn checks(f: &Fixture) -> Vec<(String, Value)> {
    f.sent()
        .into_iter()
        .filter(|(url, _)| url.contains("check-runs"))
        .collect()
}

/// Makes GitHub hold `runs` on `sha`.
fn holds(f: &Fixture, sha: &str, runs: &[Value]) {
    f.serve(
        &format!("repos_o_r_commits_{sha}_check-runs?check_name=agent-review&app_id={REVIEWER_APP}&per_page=100"),
        &json!({"total_count": runs.len(), "check_runs": runs}),
    );
}

/// The check run GitHub would hold after `body` was sent.
fn run_of(app: u64, body: &Value) -> Value {
    json!({"id": 55, "name": "agent-review", "app": {"id": app}, "status": "completed",
        "conclusion": body["conclusion"], "output": body["output"],
        "external_id": body["external_id"]})
}

fn run(app: u64, conclusion: &str) -> Value {
    run_of(
        app,
        &json!({"conclusion": conclusion, "output": {"title": "t", "summary": "s"}}),
    )
}

fn ok(out: &Output) -> (String, String) {
    assert!(out.status.success(), "{}", error(out));
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn a_clean_review_passes_the_reviewed_commit() {
    let (f, head) = with_apps();
    f.review(&[], &[]);
    let sent = checks(&f);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, RUNS);
    let body = &sent[0].1;
    assert_eq!(body["name"], "agent-review");
    assert_eq!(body["head_sha"], head.as_str());
    assert_eq!(body["status"], "completed");
    assert_eq!(body["conclusion"], "success");
    assert_eq!(body["output"]["title"], "Clean");
    assert_eq!(
        f.written_as(),
        vec![("reviewer".to_owned(), RUNS.to_owned())]
    );
}

#[test]
fn a_blocking_or_incomplete_review_fails_the_check_and_names_why() {
    let (f, head) = with_apps();
    f.review(&[finding(json!({"title": "drops the lock"}))], &[]);
    let body = &checks(&f)[0].1;
    assert_eq!(body["conclusion"], "failure");
    assert_eq!(body["output"]["title"], "Blocking: f1");
    assert_eq!(
        body["output"]["summary"],
        "- f1 (high) a.ts:1: drops the lock"
    );

    ok(&f.record_as(&head, "7", [None, Some(&report(&[]))]));
    let body = &checks(&f)[1].1;
    assert_eq!(body["conclusion"], "failure");
    assert_eq!(body["output"]["title"], "Incomplete review");
    let summary = body["output"]["summary"].as_str().unwrap();
    assert!(
        summary.contains("standards report: no readable file"),
        "{summary}"
    );
}

#[test]
fn a_changed_verdict_updates_the_check_and_an_unchanged_one_sends_nothing() {
    let (f, head) = with_apps();
    f.pages(
        "issues/7/comments",
        &[&[said(3, json!({"body": "secret words"}))]],
    );
    f.review(&[], &[]);
    let first = checks(&f)[0].1.clone();
    assert_eq!(first["output"]["summary"], "- c3: a comment on the PR");
    holds(&f, &head, &[run_of(REVIEWER_APP, &first)]);

    f.ok(&["comments"]);
    assert_eq!(checks(&f).len(), 1, "nothing changed");

    f.ok(&[
        "decide", "--id", "c3", "--reason", "fine", "--quote", "leave it", "--from", "session",
    ]);
    let sent = checks(&f);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1].0, format!("{RUNS}/55"));
    assert_eq!(sent[1].1["conclusion"], "success");
}

#[test]
fn an_answer_and_a_new_comment_change_the_check() {
    let (f, head) = with_apps();
    f.pages("issues/7/comments", &[&[said(3, json!({}))]]);
    f.review(&[], &[]);
    holds(&f, &head, &[run_of(REVIEWER_APP, &checks(&f)[0].1)]);

    ok(&f.reply("c3", &["--answer"]));
    let answered = checks(&f)[1].1.clone();
    assert_eq!(answered["conclusion"], "success");
    holds(&f, &head, &[run_of(REVIEWER_APP, &answered)]);

    f.pages(
        "issues/7/comments",
        &[&[said(3, json!({})), said(4, json!({"body": "and this?"}))]],
    );
    f.ok(&["comments"]);
    assert_eq!(checks(&f)[2].1["output"]["title"], "Blocking: c4");
}

#[test]
fn a_check_another_app_posted_is_not_updated() {
    let (f, head) = with_apps();
    holds(&f, &head, &[run(AUTHOR_APP, "success")]);
    f.review(&[], &[]);
    assert_eq!(checks(&f)[0].0, RUNS);
}

#[test]
fn a_failed_check_is_reported_and_a_retry_posts_it_once() {
    let (f, head) = with_apps();
    std::fs::write(f.path("refuses"), "check-runs").unwrap();
    let out = f.record_as(&head, "7", [Some(&report(&[])), Some(&report(&[]))]);
    let why = error(&out);
    assert!(
        why.contains("502") && why.contains("pr-loop comments"),
        "{why}"
    );
    let status: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(status["verdict"], "clean");

    std::fs::remove_file(f.path("refuses")).unwrap();
    f.ok(&["comments"]);
    holds(&f, &head, &[run_of(REVIEWER_APP, &checks(&f)[0].1)]);
    f.ok(&["comments"]);
    assert_eq!(checks(&f).len(), 1);
}

#[test]
fn without_the_reviewer_app_no_check_is_posted_and_the_command_says_so() {
    for apps in [Some(false), None] {
        let f = Fixture::new();
        let head = f.commit("one\n");
        if let Some(reviewer) = apps {
            f.apps(true, reviewer);
        }
        let out = f.record_as(&head, "7", [Some(&report(&[])), Some(&report(&[]))]);
        let (_, notes) = ok(&out);
        assert!(notes.contains("no agent-review check"), "{notes}");
        let (said, notes) = ok(&carry(&f, &head));
        assert!(
            format!("{said}{notes}").contains("no agent-review check"),
            "{said}{notes}"
        );
        assert!(f.sent().is_empty());
    }
}

#[test]
fn a_finished_pr_gets_no_check() {
    let (f, _) = with_apps();
    f.review(&[], &[]);
    f.pr(json!({"state": "closed", "merged": true}));
    let (_, notes) = ok(&f.cli(&["comments"]));
    assert!(notes.contains("no agent-review check"), "{notes}");
    assert_eq!(checks(&f).len(), 1);
}

fn record_one(f: &Fixture, head: &str, more: &[&str]) -> Output {
    let file = f.path("review.md");
    let text = report(&[finding(json!({}))]).replace("@HEAD@", head);
    std::fs::write(&file, text).unwrap();
    let repo = f.path("repo");
    let mut args = vec![
        "record",
        "--repo",
        "o/r",
        "--pr",
        "7",
        "--head",
        head,
        "--checkout",
        &repo,
        "--report",
        &file,
    ];
    args.extend(more);
    f.cli(&args)
}

#[test]
fn one_report_gets_a_verdict_and_a_check() {
    let (f, head) = with_apps();
    let (out, _) = ok(&record_one(&f, &head, &[]));
    let status: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(status["verdict"], "blocking");
    assert_eq!(checks(&f)[0].1["output"]["title"], "Blocking: f1");
}

#[test]
fn one_report_and_two_do_not_mix() {
    let (f, head) = with_apps();
    for other in ["--standards", "--spec"] {
        let why = error(&record_one(&f, &head, &[other, "x.md"]));
        assert!(why.contains("--report"), "{why}");
    }
    assert!(f.sent().is_empty());
}

fn carry(f: &Fixture, from: &str) -> Output {
    f.cli(&["carry", "--repo", "o/r", "--pr", "7", "--from", from])
}

const OLD: &str = "1111111111111111111111111111111111111111";

/// What the check says its review covered.
fn covered(body: &Value) -> Value {
    serde_json::from_str(body["external_id"].as_str().unwrap()).unwrap()
}

fn targets(f: &Fixture, branch: &str) {
    f.pr(json!({"user": {"login": AUTHOR}, "changed_files": 1, "base": base(branch)}));
}

/// Records a clean review of the head, on a PR into `branch` whose diff is `text`, and makes
/// GitHub hold the check.
fn passed_on(f: &Fixture, branch: &str, text: &str) -> (String, Value) {
    let head = f.head_or_empty();
    targets(f, branch);
    f.serves_diff(branch, &head, text);
    f.review(&[], &[]);
    let body = checks(f).pop().unwrap().1;
    holds(f, &head, &[run_of(REVIEWER_APP, &body)]);
    (head, body)
}

/// A new head on a PR into `branch`, where its diff is `text`.
fn moved_to(f: &Fixture, branch: &str, text: &str) -> String {
    let head = f.commit("two\n");
    targets(f, branch);
    f.serves_diff(branch, &head, text);
    head
}

/// A commit that passed on `main`, then a rebased head with `new` as the PR's diff.
fn rebased(new: &str) -> (Fixture, String, String) {
    let (f, _) = with_apps();
    let (old, _) = passed_on(&f, "main", &diff("abc1234", 1, "new line"));
    let head = moved_to(&f, "main", new);
    (f, old, head)
}

/// The checks sent after the review's own.
fn carried(f: &Fixture) -> Vec<(String, Value)> {
    checks(f).split_off(1)
}

#[test]
fn a_review_says_which_base_and_diff_it_covered() {
    let (f, _) = with_apps();
    let (_, body) = passed_on(&f, "main", &diff("abc1234", 1, "new line"));
    let said = covered(&body);
    assert_eq!(said["base"], "main");
    assert_eq!(said["patch"].as_str().unwrap().len(), 40, "{said}");
    assert_eq!(f.saved()["reviewed"], said);
}

#[test]
fn without_the_whole_diff_the_review_still_counts_and_keeps_the_base_alone() {
    let (f, head) = with_apps();
    f.pr(json!({"user": {"login": AUTHOR}, "changed_files": 2}));
    f.serves_diff("main", &head, &diff("abc1234", 1, "new line"));
    f.review(&[], &[]);
    assert_eq!(covered(&checks(&f)[0].1), json!({"base": "main"}));
}

#[test]
fn a_later_command_keeps_what_the_review_covered() {
    let (f, _) = with_apps();
    f.pages("issues/7/comments", &[&[said(3, json!({}))]]);
    let (head, first) = passed_on(&f, "feat/a", &diff("abc1234", 1, "new line"));
    targets(&f, "main");
    f.serves_diff("main", &head, &diff("abc1234", 1, "another line"));
    f.ok(&[
        "decide", "--id", "c3", "--reason", "fine", "--quote", "leave it", "--from", "session",
    ]);
    let sent = checks(&f);
    assert_eq!(sent[1].1["conclusion"], "success");
    assert_eq!(sent[1].1["external_id"], first["external_id"]);
}

#[test]
fn a_result_file_from_before_still_loads() {
    let (f, _) = with_apps();
    f.review(&[], &[]);
    let mut old = f.saved();
    old.as_object_mut().unwrap().remove("reviewed");
    std::fs::write(f.path("result.json"), old.to_string()).unwrap();
    f.ok(&["comments"]);
    assert!(checks(&f)[1].1.get("external_id").is_none());
}

#[test]
fn marking_a_finding_and_opening_a_new_series_change_the_check() {
    let mark: &[&str] = &[
        "mark",
        "--id",
        "c3",
        "--state",
        "fixed",
        "--checkout",
        "@repo",
    ];
    let new_series: &[&str] = &["new-series", "--comment", "3"];
    for command in [mark, new_series] {
        let (f, head) = with_apps();
        f.pages("issues/7/comments", &[&[said(3, json!({}))]]);
        f.review(&[], &[]);
        holds(&f, &head, &[run_of(REVIEWER_APP, &checks(&f)[0].1)]);
        let repo = f.path("repo");
        let args: Vec<&str> = command
            .iter()
            .map(|&arg| if arg == "@repo" { &repo } else { arg })
            .collect();
        f.ok(&args);
        let sent = checks(&f);
        assert_eq!(sent.len(), 2, "{command:?}");
        assert_eq!(sent[1].1["conclusion"], "success", "{command:?}");
    }
}

#[test]
fn a_rebase_that_leaves_the_diff_keeps_the_passed_check() {
    // The base moved: other blobs, the same change further down.
    let (f, old, head) = rebased(&diff("def5678", 9, "new line"));
    let (out, _) = ok(&carry(&f, &old));
    assert!(out.contains(&head), "{out}");
    let sent = carried(&f);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1["head_sha"], head.as_str());
    assert_eq!(sent[0].1["conclusion"], "success");
    assert_eq!(covered(&sent[0].1), covered(&checks(&f)[0].1));
    assert_eq!(
        f.written_as().last().unwrap(),
        &("reviewer".to_owned(), RUNS.to_owned())
    );

    holds(&f, &head, &[run_of(REVIEWER_APP, &sent[0].1)]);
    ok(&carry(&f, &old));
    assert_eq!(carried(&f).len(), 1, "a retry posted twice");
}

#[test]
fn a_pr_that_still_shows_the_old_head_is_to_be_run_again() {
    let (f, _) = with_apps();
    let (old, _) = passed_on(&f, "main", &diff("abc1234", 1, "new line"));
    let why = error(&carry(&f, &old));
    assert!(
        why.contains("still shows") && why.contains("again"),
        "{why}"
    );
    assert!(carried(&f).is_empty());
}

#[test]
fn a_stacked_pr_is_carried_once_its_parent_is_in_the_base() {
    let own = diff("abc1234", 1, "new line");
    let (f, _) = with_apps();
    let (old, _) = passed_on(&f, "feat/a", &own);
    moved_to(&f, "main", &diff("def5678", 9, "new line"));
    ok(&carry(&f, &old));
    assert_eq!(covered(&carried(&f)[0].1)["base"], "main");
}

#[test]
fn a_stacked_pr_retargeted_over_an_unmerged_parent_is_not_carried() {
    let own = diff("abc1234", 1, "new line");
    let parents = own.replace("a.ts", "parent.ts");
    let (f, _) = with_apps();
    let (old, _) = passed_on(&f, "feat/a", &own);
    // Rebased, and the parent's commits came with it.
    let head = moved_to(&f, "main", &format!("{own}{parents}"));
    f.pr(json!({"user": {"login": AUTHOR}, "changed_files": 2}));
    f.serves_diff("main", &old, &format!("{own}{parents}"));
    assert!(error(&carry(&f, &old)).contains("review"), "{head}");
    assert!(carried(&f).is_empty());
}

#[test]
fn a_changed_diff_is_not_carried() {
    let one = diff("abc1234", 1, "new line");
    let another_file = format!("{one}{}", one.replace("a.ts", "b.ts"));
    for new in [
        diff("abc1234", 1, "other line"),
        // Indentation counts.
        diff("abc1234", 1, "    new line"),
        another_file,
        String::new(),
    ] {
        let (f, old, _) = rebased(&new);
        let why = error(&carry(&f, &old));
        assert!(why.contains("review"), "{new}: {why}");
        assert!(carried(&f).is_empty(), "{new}");
    }
}

#[test]
fn a_diff_github_gave_only_part_of_is_not_carried() {
    let (f, old, _) = rebased(&diff("abc1234", 1, "new line"));
    f.pr(json!({"changed_files": 2}));
    assert!(error(&carry(&f, &old)).contains("review"));
    assert!(carried(&f).is_empty());
}

#[test]
fn only_a_passed_check_by_the_reviewer_app_is_carried() {
    for runs in [
        vec![],
        vec![run(AUTHOR_APP, "success")],
        vec![run(REVIEWER_APP, "failure")],
    ] {
        let (f, _, _) = rebased(&diff("abc1234", 1, "new line"));
        holds(&f, OLD, &runs);
        let why = error(&carry(&f, OLD));
        assert!(why.contains("no passed agent-review"), "{why}");
        assert!(carried(&f).is_empty());
    }
}

#[test]
fn a_passed_check_that_does_not_say_what_it_covered_is_not_carried() {
    let (f, _, head) = rebased(&diff("abc1234", 1, "new line"));
    holds(&f, OLD, &[run(REVIEWER_APP, "success")]);
    assert!(error(&carry(&f, OLD)).contains("review"));
    holds(&f, &head, &[run(REVIEWER_APP, "success")]);
    assert!(error(&carry(&f, OLD)).contains("covered another diff"));
    assert!(carried(&f).is_empty());
}

#[test]
fn a_failed_check_on_the_new_head_is_not_overwritten() {
    let (f, old, head) = rebased(&diff("abc1234", 1, "new line"));
    holds(&f, &head, &[run(REVIEWER_APP, "failure")]);
    assert!(error(&carry(&f, &old)).contains("did not pass"));
    assert!(carried(&f).is_empty());
}

#[test]
fn carry_refuses_a_finished_pr_and_a_short_sha_and_reports_a_failed_send() {
    let (f, old, _) = rebased(&diff("abc1234", 1, "new line"));
    assert!(error(&carry(&f, "1111111")).contains("40"));
    std::fs::write(f.path("refuses"), "check-runs").unwrap();
    assert!(error(&carry(&f, &old)).contains("502"));
    f.pr(json!({"state": "closed"}));
    assert!(error(&carry(&f, &old)).contains("closed"));
    assert!(carried(&f).is_empty());
}
