//! `post` and `push`.

use crate::fixture::{error, finding, report, said, states, Fixture};
use serde_json::json;

#[test]
fn post_sends_one_comment_review_pinned_to_the_reviewed_head() {
    let f = Fixture::new();
    let head = f.commit("one\n");
    f.review(&[finding(json!({}))], &[]);
    let review = json!({"event": "APPROVE", "body": "Round 1 <!-- pr-loop:review -->",
        "comments": [{"path": "a.ts", "line": 1, "body": "x <!-- pr-loop:f1 -->"}]});
    assert!(f.post(&review).status.success());
    let sent = f.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        (&sent[0].1["event"], &sent[0].1["commit_id"]),
        (&json!("COMMENT"), &json!(head))
    );
    // The interrupted run: GitHub has the review, a retry finds it by its marker.
    let mut posted = said(
        90,
        json!({"body": sent[0].1["body"], "html_url": "https://example.test/earlier"}),
    );
    posted["state"] = json!("COMMENTED");
    f.pages("pulls/7/reviews", &[&[posted]]);
    f.pages(
        "pulls/7/comments",
        &[&[said(
            91,
            json!({"body": "x <!-- pr-loop:f1 -->", "pull_request_review_id": 90}),
        )]],
    );
    f.review(&[finding(json!({"id": "f1"}))], &[]);
    assert_eq!(
        f.ok(&["post", "--review", &f.path("review.json")]),
        "https://example.test/earlier"
    );
    assert_eq!(f.sent().len(), 1);
    assert_eq!(states(&f.saved()).len(), 1);
}

#[test]
fn post_requires_every_new_and_reopened_finding_and_every_marker() {
    let f = Fixture::new();
    f.commit("one\n");
    f.review(&[finding(json!({}))], &[]);
    for review in [
        json!({"body": "b <!-- pr-loop:review -->", "comments": []}),
        json!({"body": "b <!-- pr-loop:f1 -->", "comments": [{"body": "unmarked"}]}),
    ] {
        assert!(!f.post(&review).status.success());
    }
    assert!(f.sent().is_empty());
    let full = json!({"body": "b <!-- pr-loop:f1 -->", "comments": []});
    assert!(f.post(&full).status.success());
    f.commit("fix\n");
    assert!(f.fixed("f1").status.success());
    f.review(&[finding(json!({"id": "f1"}))], &[]);
    let without = json!({"body": "b <!-- pr-loop:review -->", "comments": []});
    assert!(error(&f.post(&without)).contains("f1"));
}

#[test]
fn push_sends_head_to_the_branch_of_an_open_pr() {
    let f = Fixture::new();
    let remote = f.origin();
    f.commit("one\n");
    f.review(&[], &[]);
    let head = f.commit("two\n");
    assert!(f.push().status.success());
    assert_eq!(remote(), head);
}

#[test]
fn push_refuses_an_origin_that_is_another_github_repo() {
    let f = Fixture::new();
    let remote = f.origin();
    f.commit("one\n");
    f.review(&[], &[]);
    f.git(&[
        "remote",
        "set-url",
        "origin",
        "https://github.com/foo/r.git",
    ]);
    f.git(&[
        "remote",
        "set-url",
        "--push",
        "origin",
        &f.path("origin.git"),
    ]);
    assert!(error(&f.push()).contains("not the origin repo"));
    assert_eq!(remote(), "");
}

#[test]
fn push_goes_through_with_a_github_origin_of_the_repo() {
    for url in ["https://github.com/o/r.git", "git@github.com:o/r.git"] {
        let f = Fixture::new();
        let remote = f.origin();
        f.commit("one\n");
        f.review(&[], &[]);
        let head = f.commit("two\n");
        f.git(&["remote", "set-url", "origin", url]);
        f.git(&[
            "remote",
            "set-url",
            "--push",
            "origin",
            &f.path("origin.git"),
        ]);
        assert!(f.push().status.success(), "{url}");
        assert_eq!(remote(), head);
    }
}

#[test]
fn push_refuses_a_fork_and_a_base_branch() {
    for (pr, refusal) in [
        (
            json!({"head": {"ref": "main", "repo": {"full_name": "fork/r"}}}),
            "not the origin repo",
        ),
        (
            json!({"head": {"ref": "main", "repo": {"full_name": "o/r"}}}),
            "base branch",
        ),
    ] {
        let f = Fixture::new();
        let remote = f.origin();
        f.commit("one\n");
        f.review(&[], &[]);
        f.pr(pr);
        assert!(error(&f.push()).contains(refusal));
        assert_eq!(remote(), "");
    }
}

#[test]
fn nothing_is_written_to_a_merged_or_closed_pr() {
    for (pr, how) in [
        (json!({"state": "closed", "merged": true}), "PR is merged"),
        (json!({"state": "closed"}), "PR is closed"),
    ] {
        let f = Fixture::new();
        let remote = f.origin();
        f.pages("issues/7/comments", &[&[said(34, json!({}))]]);
        let head = f.commit("one\n");
        f.review(&[], &[]);
        f.pr(pr);
        let review = json!({"body": "b <!-- pr-loop:review -->"});
        for out in [
            f.push(),
            f.reply("c34", &["--answer"]),
            f.post(&review),
            f.record_as(&head, "7", [None, None]),
        ] {
            assert!(error(&out).contains(how));
        }
        assert!(f.sent().is_empty());
        assert_eq!(remote(), "");
    }
}

#[test]
fn a_verdict_that_changed_after_an_unrecorded_post_repeats_no_finding() {
    let f = Fixture::new();
    let head = f.commit("one\n");
    let one = report(&[finding(json!({}))]);
    assert!(f.record_as(&head, "7", [Some(&one), None]).status.success());
    let review = json!({"body": "b <!-- pr-loop:review -->",
        "comments": [{"path": "a.ts", "line": 1, "body": "x <!-- pr-loop:f1 -->"}]});
    let unsaved = std::fs::read(f.path("result.json")).unwrap();
    assert!(f.post(&review).status.success());
    let posted = f.sent()[0].1["body"].clone();
    std::fs::write(f.path("result.json"), unsaved).unwrap();
    f.pages(
        "pulls/7/reviews",
        &[&[said(90, json!({"body": posted, "state": "COMMENTED"}))]],
    );
    f.pages(
        "pulls/7/comments",
        &[&[said(
            91,
            json!({"body": "x <!-- pr-loop:f1 -->", "pull_request_review_id": 90}),
        )]],
    );
    let out = f.review(&[finding(json!({}))], &[]);
    assert_eq!(out["verdict"], "blocking");
    assert!(f.post(&review).status.success());
    let sent = f.sent();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1].1["comments"], json!([]));
}

#[test]
fn a_finding_reopened_and_left_open_is_replied_to_again_on_its_newest_thread() {
    let f = Fixture::new();
    f.commit("one\n");
    f.review(&[finding(json!({}))], &[]);
    let thread = |id| said(id, json!({"body": "x <!-- pr-loop:f1 -->"}));
    f.pages("pulls/7/comments", &[&[thread(40)]]);
    assert!(f.reply("f1", &[]).status.success());
    assert!(String::from_utf8_lossy(&f.reply("f1", &[]).stdout).contains("nothing sent"));
    f.commit("fix\n");
    assert!(f.fixed("f1").status.success());
    f.review(&[finding(json!({"id": "f1"}))], &[]);
    f.pages("pulls/7/comments", &[&[thread(40), thread(41)]]);
    assert!(f.reply("f1", &[]).status.success());
    let sent = f.sent();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1].0, "repos/o/r/pulls/7/comments/41/replies");
}

#[test]
fn a_line_comment_is_sent_when_only_the_body_had_its_marker() {
    let f = Fixture::new();
    let head = f.commit("one\n");
    let one = report(&[finding(json!({}))]);
    assert!(f.record_as(&head, "7", [Some(&one), None]).status.success());
    let listed = json!({"body": "b <!-- pr-loop:f1 -->", "comments": []});
    assert!(f.post(&listed).status.success());
    f.pages(
        "pulls/7/reviews",
        &[&[said(
            90,
            json!({"body": f.sent()[0].1["body"], "state": "COMMENTED"}),
        )]],
    );
    f.review(&[finding(json!({"id": "f1"}))], &[]);
    let anchored = json!({"body": "b <!-- pr-loop:review -->",
        "comments": [{"path": "a.ts", "line": 1, "body": "x <!-- pr-loop:f1 -->"}]});
    assert!(f.post(&anchored).status.success());
    assert_eq!(f.sent()[1].1["comments"], anchored["comments"]);
}

#[test]
fn push_refuses_the_default_branch_whatever_the_base() {
    let f = Fixture::new();
    let remote = f.origin();
    f.commit("one\n");
    f.review(&[], &[]);
    f.pr(
        json!({"head": {"ref": "main", "repo": {"full_name": "o/r"}},
        "base": {"ref": "release", "repo": {"default_branch": "main"}}}),
    );
    assert!(error(&f.push()).contains("default branch"));
    assert_eq!(remote(), "");
}

#[test]
fn parallel_commands_keep_each_others_changes() {
    let f = Fixture::new();
    f.commit("one\n");
    f.review(
        &[finding(json!({})), finding(json!({"title": "second"}))],
        &[],
    );
    std::fs::write(f.path("slow"), "1").unwrap();
    std::fs::write(f.path("reply.md"), "Because X.").unwrap();
    let file = f.path("reply.md");
    let replies = ["f1", "f2"].map(|id| {
        f.command(&["reply", "--id", id, "--body-file", &file])
            .spawn()
            .unwrap()
    });
    for mut reply in replies {
        assert!(reply.wait().unwrap().success());
    }
    let saved = f.saved();
    for finding in saved["findings"].as_array().unwrap() {
        assert_eq!(finding["reply"], "Because X.", "{finding}");
    }
}

#[test]
fn a_killed_command_leaves_no_lock_behind() {
    let f = Fixture::new();
    f.commit("one\n");
    f.review(&[finding(json!({"severity": "low"}))], &[]);
    std::fs::write(f.path("slow"), "2").unwrap();
    std::fs::write(f.path("reply.md"), "Because X.").unwrap();
    let mut reply = f
        .command(&["reply", "--id", "f1", "--body-file", &f.path("reply.md")])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    reply.kill().unwrap();
    reply.wait().unwrap();
    f.ok(&[
        "mark", "--id", "f1", "--state", "deferred", "--reason", "rare",
    ]);
}
