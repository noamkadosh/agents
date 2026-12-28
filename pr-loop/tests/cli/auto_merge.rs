//! `auto-merge`: GitHub is told to merge the PR once its rules are met, or nothing is sent.

use crate::fixture::{base, diff, error, Fixture, AUTHOR};
use serde_json::{json, Value};
use std::process::Output;

const REVIEWER_APP: u64 = 6_382_191;
const AUTHOR_APP: u64 = 6_382_161;

fn auto_merge(f: &Fixture) -> Output {
    f.cli(&["auto-merge", "--repo", "o/r", "--pr", "7"])
}

fn open_pr(f: &Fixture, over: Value) {
    let mut pr = json!({"user": {"login": AUTHOR, "type": "Bot"}, "auto_merge": null});
    for (key, value) in over.as_object().unwrap() {
        pr[key] = value.clone();
    }
    f.pr(pr);
}

fn on(method: &str) -> Value {
    json!({"merge_method": method, "enabled_by": {"login": AUTHOR}})
}

fn status_checks(checks: Value) -> Value {
    json!({"type": "required_status_checks", "ruleset_id": 1,
        "parameters": {"required_status_checks": checks}})
}

fn review_rule(code_owner: bool, dismiss: bool) -> Value {
    json!({"type": "pull_request", "ruleset_id": 1, "parameters": {
        "required_approving_review_count": 0,
        "require_code_owner_review": code_owner,
        "dismiss_stale_reviews_on_push": dismiss}})
}

fn ci() -> Value {
    json!({"context": "ci"})
}

fn review_check(app: u64) -> Value {
    json!({"context": "agent-review", "integration_id": app})
}

fn rules(f: &Fixture, rules: &[Value]) {
    f.pages("rules/branches/main", &[rules]);
}

fn codeowners(f: &Fixture, text: Option<&str>) {
    f.serve(
        "graphql",
        &json!({"data": {"repository": {
            "dotGithub": text.map(|text| json!({"text": text})), "root": null, "docs": null}}}),
    );
}

fn check_on(f: &Fixture, sha: &str, app: u64, conclusion: &str) {
    checked(f, sha, app, conclusion, Some(json!({"base": "main"})));
}

/// A check on `sha` that says its review covered `covered`.
fn checked(f: &Fixture, sha: &str, app: u64, conclusion: &str, covered: Option<Value>) {
    f.serve(
        &format!("repos_o_r_commits_{sha}_check-runs?check_name=agent-review&app_id={REVIEWER_APP}&per_page=100"),
        &json!({"check_runs": [{"id": 1, "name": "agent-review", "app": {"id": app},
            "conclusion": conclusion,
            "external_id": covered.map(|covered| covered.to_string())}]}),
    );
}

/// A repo with every rule, and an author App PR whose head passed.
fn ready() -> (Fixture, String) {
    let f = Fixture::new();
    f.apps(true, true);
    let head = f.commit("one\n");
    open_pr(&f, json!({}));
    f.serve("apps_agent-author", &json!({"id": AUTHOR_APP}));
    f.serve("repos_o_r", &json!({"allow_auto_merge": true}));
    rules(
        &f,
        &[
            status_checks(json!([ci(), review_check(REVIEWER_APP)])),
            review_rule(true, true),
        ],
    );
    f.serve("repos_o_r_rulesets_1", &json!({"bypass_actors": []}));
    codeowners(&f, Some("# all of it\n* @me\n"));
    f.serve("repos_o_r_codeowners_errors", &json!({"errors": []}));
    check_on(&f, &head, REVIEWER_APP, "success");
    let after = json!({"state": "open", "merged": false, "auto_merge": on("squash")});
    f.serve("after-merge", &after);
    (f, head)
}

fn said(out: &Output) -> String {
    assert!(out.status.success(), "{}", error(out));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The refusal's reason, once it is known that nothing was sent.
fn refused(f: &Fixture, code: i32) -> String {
    let out = auto_merge(f);
    let why = error(&out);
    assert_eq!(out.status.code(), Some(code), "{why}");
    assert!(f.sent().is_empty(), "{why}");
    why
}

#[test]
fn squash_auto_merge_goes_on_as_the_author_app_pinned_to_the_reviewed_head() {
    let (f, head) = ready();
    let out = said(&auto_merge(&f));
    assert!(
        out.contains("auto-merge is on") && out.contains(&head),
        "{out}"
    );
    let sent = f.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].1["args"],
        format!("pr merge 7 --repo o/r --auto --squash --match-head-commit {head}")
    );
    assert_eq!(
        f.written_as(),
        vec![("author".to_owned(), "pr merge".to_owned())]
    );
}

#[test]
fn a_repo_without_every_rule_is_told_apart() {
    let checks = |list: Value| vec![status_checks(list), review_rule(true, true)];
    let both = || status_checks(json!([ci(), review_check(REVIEWER_APP)]));
    let cases = [
        (vec![], "`ci`"),
        (checks(json!([review_check(REVIEWER_APP)])), "`ci`"),
        (checks(json!([ci()])), "`agent-review`"),
        (
            checks(json!([ci(), {"context": "agent-review"}])),
            "`agent-review`",
        ),
        (
            checks(json!([ci(), review_check(AUTHOR_APP)])),
            "`agent-review`",
        ),
        (vec![both()], "code owner approval"),
        (
            vec![both(), review_rule(false, true)],
            "code owner approval",
        ),
        (vec![both(), review_rule(true, false)], "stale approvals"),
    ];
    let (f, _) = ready();
    for (live, named) in cases {
        rules(&f, &live);
        let why = refused(&f, 3);
        assert!(why.contains(named), "{named}: {why}");
    }
}

#[test]
fn rules_count_across_rulesets_and_stricter_ones_pass() {
    let (f, _) = ready();
    let mut owner = review_rule(true, false);
    owner["parameters"]["required_approving_review_count"] = 2.into();
    rules(
        &f,
        &[
            status_checks(json!([ci(), {"context": "lint"}])),
            status_checks(json!([review_check(REVIEWER_APP)])),
            owner,
            review_rule(false, true),
        ],
    );
    said(&auto_merge(&f));
}

#[test]
fn auto_merge_not_allowed_a_bypass_or_a_missing_app_is_a_repo_without_the_rules() {
    let (f, _) = ready();
    f.serve("repos_o_r", &json!({"allow_auto_merge": false}));
    assert!(refused(&f, 3).contains("auto-merge is not allowed"));

    let (f, _) = ready();
    f.serve(
        "repos_o_r_rulesets_1",
        &json!({"bypass_actors": [{"actor_type": "RepositoryRole"}]}),
    );
    assert!(refused(&f, 3).contains("bypass"));

    for (author, reviewer, named) in [(false, true, "author"), (true, false, "reviewer")] {
        let (f, _) = ready();
        f.apps(author, reviewer);
        assert!(refused(&f, 3).contains(named));
    }
}

#[test]
fn without_as_agent_nothing_is_merged_as_the_user() {
    let f = Fixture::new();
    f.commit("one\n");
    open_pr(&f, json!({}));
    assert!(refused(&f, 3).contains("as-agent"));
}

#[test]
fn a_file_without_a_code_owner_is_a_repo_without_the_rules() {
    let (f, _) = ready();
    for text in [
        None,
        Some(""),
        Some("/docs/ @me\n"),
        Some("*\n"),
        Some("* # @me\n"),
        Some("* @me\n/free/\n"),
        Some("* @me\n/docs/ @other\n"),
        Some("* @other\n"),
        Some("* @me @other\n"),
        Some("* @me\n/docs/ @other @me\n"),
        Some("* @me\n/docs/ me@example.com\n"),
        Some("* @meg\n"),
    ] {
        codeowners(&f, text);
        assert!(refused(&f, 3).contains("CODEOWNERS"), "{text:?}");
    }
    codeowners(&f, Some("/free/\n* @other\n* @Me\n/docs/ @ME # mine\n"));
    f.serve(
        "repos_o_r_codeowners_errors",
        &json!({"errors": [{"kind": "Unknown owner"}]}),
    );
    assert!(refused(&f, 3).contains("errors"));
    f.serve("repos_o_r_codeowners_errors", &json!({"errors": []}));
    said(&auto_merge(&f));
}

#[test]
fn a_review_of_another_diff_does_not_count() {
    let (f, head) = ready();
    open_pr(&f, json!({"changed_files": 1}));
    let own = diff("abc1234", 1, "new line");
    f.serves_diff("main", &head, &own);
    // Reviewed while stacked, then retargeted with the parent still unmerged.
    for covered in [
        None,
        Some(json!({"base": "feat/a"})),
        Some(json!({"base": "feat/a", "patch": "0".repeat(40)})),
    ] {
        checked(&f, &head, REVIEWER_APP, "success", covered.clone());
        let why = refused(&f, 1);
        assert!(why.contains("covered another diff"), "{covered:?}: {why}");
    }
}

#[test]
fn a_review_made_while_stacked_counts_when_the_diff_is_the_same() {
    let (f, head) = ready();
    let own = diff("abc1234", 1, "new line");
    // The patch-id comes from a real record against the parent.
    f.pr(json!({"user": {"login": AUTHOR}, "changed_files": 1, "base": base("feat/a")}));
    f.serves_diff("feat/a", &head, &own);
    f.review(&[], &[]);
    let body = f.sent().pop().unwrap().1;
    let covered = serde_json::from_str(body["external_id"].as_str().unwrap()).unwrap();
    std::fs::remove_file(f.path("sent.log")).unwrap();

    checked(&f, &head, REVIEWER_APP, "success", Some(covered));
    open_pr(&f, json!({"changed_files": 1}));
    f.serves_diff("main", &head, &own);
    said(&auto_merge(&f));
}

#[test]
fn a_pr_that_is_closed_stacked_or_not_the_author_apps_is_refused() {
    let base = json!({"ref": "feat/below", "repo": {"default_branch": "main"}});
    for (over, named) in [
        (json!({"state": "closed"}), "closed"),
        (json!({"base": base}), "feat/below"),
        (
            json!({"user": {"login": "me", "type": "User"}}),
            "author App",
        ),
        (
            json!({"user": {"login": "other[bot]", "type": "Bot"}}),
            "author App",
        ),
    ] {
        let (f, _) = ready();
        f.serve("apps_other", &json!({"id": 1}));
        open_pr(&f, over);
        let why = refused(&f, 1);
        assert!(why.contains(named), "{named}: {why}");
    }
}

#[test]
fn a_head_without_a_passed_check_by_the_reviewer_app_is_refused() {
    for (app, conclusion) in [(REVIEWER_APP, "failure"), (AUTHOR_APP, "success")] {
        let (f, head) = ready();
        check_on(&f, &head, app, conclusion);
        assert!(refused(&f, 1).contains("no passed agent-review"));
    }
}

#[test]
fn auto_merge_that_is_already_on_is_left_alone() {
    let (f, head) = ready();
    open_pr(&f, json!({"auto_merge": on("squash")}));
    assert!(said(&auto_merge(&f)).contains("already on"));
    assert!(f.sent().is_empty());

    // A push since it was switched on: it stays on, and the refusal says so.
    check_on(&f, &head, REVIEWER_APP, "failure");
    let why = refused(&f, 1);
    assert!(why.contains("--disable-auto"), "{why}");

    check_on(&f, &head, REVIEWER_APP, "success");
    open_pr(&f, json!({"auto_merge": on("merge")}));
    assert!(refused(&f, 1).contains("not squash"));
}

#[test]
fn a_merged_pr_needs_nothing() {
    let (f, _) = ready();
    open_pr(&f, json!({"state": "closed", "merged": true}));
    assert!(said(&auto_merge(&f)).contains("already merged"));
    assert!(f.sent().is_empty());
}

#[test]
fn a_pr_that_met_every_rule_is_reported_as_merged() {
    let (f, _) = ready();
    f.serve("after-merge", &json!({"state": "closed", "merged": true}));
    assert!(said(&auto_merge(&f)).contains("merged it"));
}

#[test]
fn a_failed_request_is_reported_and_can_be_run_again() {
    let (f, _) = ready();
    std::fs::write(f.path("refuses"), "pr merge").unwrap();
    assert!(refused(&f, 1).contains("502"));
    std::fs::remove_file(f.path("refuses")).unwrap();

    // GitHub took the request and shows nothing for it.
    std::fs::remove_file(f.path("after-merge.json")).unwrap();
    let why = error(&auto_merge(&f));
    assert!(why.contains("run this again"), "{why}");
}

#[test]
fn a_rule_that_cannot_be_read_is_a_refusal() {
    for file in ["repos_o_r_rules_branches_main", "graphql", "repos_o_r"] {
        let (f, _) = ready();
        std::fs::write(f.path(&format!("{file}.json")), "oops").unwrap();
        refused(&f, 1);
    }
}

#[test]
fn a_bypass_list_github_does_not_show_is_named_as_unchecked() {
    let (f, _) = ready();
    f.serve("repos_o_r_rulesets_1", &json!({"id": 1}));
    let out = auto_merge(&f);
    said(&out);
    let note = String::from_utf8_lossy(&out.stderr);
    assert!(note.contains("not checked"), "{note}");
}
