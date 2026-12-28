//! Which repo a command is about, and so who it runs as.

use crate::fixture::{Fixture, TOKEN};
use crate::run::{fails_without_running, runs_as_the_user};
use serde_json::json;

#[test]
fn the_repo_comes_from_the_command_before_the_checkout() {
    for (args, env) in [
        (&["pr", "list", "-R", "other/repo"][..], None),
        (&["pr", "list", "-Rother/repo"], None),
        (&["pr", "list", "-R=other/repo"], None),
        (&["pr", "list", "--repo", "other/repo"], None),
        (&["pr", "list", "--repo=github.com/other/repo"], None),
        (&["pr", "list", "-R", "https://github.com/other/repo"], None),
        (&["pr", "list"], Some("other/repo")),
        (&["api", "repos/other/repo/pulls"], None),
        (
            &["api", "-X", "GET", "/repos/other/repo"],
            Some("acme/widgets"),
        ),
        (
            &["api", "https://api.github.com/repos/other/repo?x=1"],
            None,
        ),
    ] {
        let f = Fixture::new();
        f.installed("other/repo");
        let mut full = vec!["author", "gh"];
        full.extend(args);
        let mut command = f.command(&full);
        if let Some(repo) = env {
            command.env("GH_REPO", repo);
        }
        assert!(command.status().unwrap().success(), "{args:?}");
        assert_eq!(
            f.lines()[0],
            "GET /repos/other/repo/installation",
            "{args:?}"
        );
    }
}

#[test]
fn every_origin_url_form_names_the_repo() {
    for origin in [
        "git@github.com:acme/widgets.git",
        "https://github.com/acme/widgets",
        "https://someone@github.com/acme/widgets.git/",
        "ssh://git@github.com/acme/widgets.git",
        "ssh://git@ssh.github.com:443/acme/widgets",
        "git@github.com:/acme/widgets.git",
    ] {
        let f = Fixture::new();
        f.write("origin", origin);
        assert_eq!(
            f.run(&["author", "gh", "api", "repos/{owner}/{repo}/pulls"])
                .code,
            0,
            "{origin}"
        );
        assert_eq!(
            f.lines()[0],
            "GET /repos/acme/widgets/installation",
            "{origin}"
        );
    }
}

#[test]
fn a_name_that_is_not_owner_name_is_refused() {
    for args in [
        &["pr", "list", "-R", "widgets"][..],
        &["pr", "list", "-R", "acme/.."],
    ] {
        let f = Fixture::new();
        let mut full = vec!["author", "gh"];
        full.extend(args);
        assert_eq!(f.run(&full).code, 1, "{args:?}");
        assert_eq!(f.child(), "", "{args:?}");
        assert!(f.requests().is_empty(), "{args:?}");
    }
}

#[test]
fn a_pr_or_issue_url_argument_names_the_repo() {
    let url = "https://github.com/other/repo/pull/3";
    let issue = "https://github.com/other/repo/issues/3";
    for (args, repo) in [
        (&["pr", "view", url][..], "other/repo"),
        (&["pr", "comment", url, "--body", "x"], "other/repo"),
        (
            &["pr", "view", "HTTPS://GitHub.com/other/repo/pull/3"],
            "other/repo",
        ),
        (&["pr", "comment", "-b", "x", url], "other/repo"),
        (&["pr", "merge", "-d", url], "other/repo"),
        (&["-R", "acme/widgets", "pr", "checks", url], "other/repo"),
        (
            &["issue", "view", "https://github.com/other/repo/issues/3"],
            "other/repo",
        ),
        (&["pr", "comment", "5", "--body", url], "acme/widgets"),
        (&["pr", "comment", "5", "-b", url], "acme/widgets"),
        (&["pr", "edit", "--title", url, "5"], "acme/widgets"),
        (&["issue", "close", "5", "-c", url], "acme/widgets"),
        (&["pr", "create", "--body", url], "acme/widgets"),
        (&["pr", "list", "--search", url], "acme/widgets"),
        (
            &["issue", "edit", "5", "--add-blocked-by", issue],
            "acme/widgets",
        ),
        (
            &["issue", "edit", "5", "--add-blocking", issue],
            "acme/widgets",
        ),
        (&["issue", "edit", "5", "--parent", issue], "acme/widgets"),
        (
            &["issue", "edit", "5", "--add-sub-issue", issue],
            "acme/widgets",
        ),
        (
            &["issue", "edit", "5", "--remove-blocked-by", issue],
            "acme/widgets",
        ),
        (
            &["issue", "edit", "5", "--remove-blocking", issue],
            "acme/widgets",
        ),
        (
            &["issue", "edit", "5", "--remove-sub-issue", issue],
            "acme/widgets",
        ),
    ] {
        let f = Fixture::new();
        f.installed("other/repo");
        let mut full = vec!["author", "gh"];
        full.extend(args);
        assert_eq!(f.run(&full).code, 0, "{args:?}");
        assert_eq!(
            f.lines()[0],
            format!("GET /repos/{repo}/installation"),
            "{args:?}"
        );
    }
}

#[test]
fn a_value_is_not_read_as_the_repo() {
    for (args, repo) in [
        (&["pr", "merge", "5", "-dR", "other/repo"][..], "other/repo"),
        (&["pr", "merge", "5", "-dRother/repo"], "other/repo"),
        (&["pr", "view", "5", "-cR", "other/repo"], "other/repo"),
        (&["issue", "view", "5", "-cRother/repo"], "other/repo"),
        (&["pr", "list", "-dR", "other/repo"], "other/repo"),
        (&["pr", "close", "5", "-dR", "other/repo"], "other/repo"),
        (&["pr", "create", "-eR", "other/repo"], "other/repo"),
        (&["pr", "comment", "5", "-eR", "other/repo"], "other/repo"),
        (&["pr", "status", "-cR", "other/repo"], "other/repo"),
        (&["pr", "checkout", "5", "-fR", "other/repo"], "other/repo"),
        (&["run", "list", "-wRelease.yml"], "acme/widgets"),
        (
            &["release", "create", "v1", "--notes", "-Rother/repo"],
            "acme/widgets",
        ),
        (
            &["release", "create", "v1", "-n", "--repo=x"],
            "acme/widgets",
        ),
        (
            &["release", "create", "v1", "-dpR", "other/repo"],
            "other/repo",
        ),
        (
            &["release", "delete", "v1", "-yR", "other/repo"],
            "other/repo",
        ),
        (
            &["release", "delete-asset", "v1", "x", "-yRother/repo"],
            "other/repo",
        ),
        (
            &["release", "view", "v1", "-wR", "other/repo"],
            "other/repo",
        ),
        (&["release", "download", "-pRelease*"], "acme/widgets"),
        (
            &["release", "download", "-pRelease*", "-R", "other/repo"],
            "other/repo",
        ),
        (&["label", "create", "x", "-d", "-Rfoo bar"], "acme/widgets"),
        (
            &["label", "create", "x", "-fd", "-Rfoo bar"],
            "acme/widgets",
        ),
        (&["browse", "-n", "-R", "other/repo"], "other/repo"),
        (
            &["pr", "comment", "5", "--body", "-Rother/repo"],
            "acme/widgets",
        ),
        (&["pr", "create", "-t", "--repo=other/repo"], "acme/widgets"),
        (
            &["api", "--input", "repos/other/repo", "user"],
            "acme/widgets",
        ),
        (&["api", "user", "-f", "repos/other/repo"], "acme/widgets"),
    ] {
        let f = Fixture::new();
        f.installed("other/repo");
        let mut full = vec!["author", "gh"];
        full.extend(args);
        assert_eq!(f.run(&full).code, 0, "{args:?}");
        assert_eq!(
            f.lines()[0],
            format!("GET /repos/{repo}/installation"),
            "{args:?}"
        );
    }
}

fn renamed(f: &Fixture) {
    let to = format!("{}/repositories/42/installation", f.api).leak();
    f.route(
        "GET /repos/acme/widgets/installation",
        301,
        json!({"location": to}),
    );
}

#[test]
fn a_renamed_repo_with_the_app_installed_says_to_update_origin() {
    let f = Fixture::new();
    renamed(&f);
    f.route("GET /repositories/42/installation", 200, json!({"id": 7}));
    f.route(
        "POST /app/installations/7/access_tokens",
        201,
        json!({"token": TOKEN, "repositories": [{"full_name": "acme/gadgets"}]}),
    );
    fails_without_running(&f, "renamed to acme/gadgets");
    fails_without_running(
        &f,
        "git remote set-url origin git@github.com:acme/gadgets.git",
    );
    let requests = f.requests();
    let followed = &requests[1];
    assert_eq!(followed.line, "GET /repositories/42/installation");
    assert!(followed.header("authorization").is_some());
}

#[test]
fn a_renamed_repo_without_the_app_runs_as_the_user() {
    let f = Fixture::new();
    renamed(&f);
    runs_as_the_user(&f, "not installed");
}

#[test]
fn the_suggested_origin_keeps_its_form_but_no_login() {
    for (origin, suggested) in [
        (
            "ssh://git@github.com/acme/widgets.git",
            "ssh://git@github.com/acme/gadgets.git",
        ),
        (
            "https://ghp_abc@github.com/acme/widgets",
            "https://github.com/acme/gadgets.git",
        ),
    ] {
        let f = Fixture::new();
        f.write("origin", origin);
        renamed(&f);
        f.route("GET /repositories/42/installation", 200, json!({"id": 7}));
        f.route(
            "POST /app/installations/7/access_tokens",
            201,
            json!({"token": TOKEN, "repositories": [{"full_name": "acme/gadgets"}]}),
        );
        fails_without_running(&f, &format!("set-url origin {suggested}`"));
    }
}
