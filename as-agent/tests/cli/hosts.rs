//! Hosts: when a command runs as the user, and when the checkout does not say enough.

use crate::fixture::{Fixture, TOKEN};
use crate::run::fails_without_running;

#[test]
fn without_a_repo_nothing_runs() {
    for origin in [None, Some("/srv/widgets"), Some("file:///srv/widgets")] {
        let f = Fixture::new();
        match origin {
            Some(url) => f.write("origin", url),
            None => std::fs::remove_file(f.dir.join("origin")).unwrap(),
        }
        let ran = f.run(&["author", "gh", "pr", "list"]);
        assert_eq!(ran.code, 1);
        assert!(ran.err.contains("no github.com repo"), "{}", ran.err);
        assert!(ran.err.contains("GH_REPO=owner/name for gh api"));
        let git = f.run(&["author", "git", "fetch"]);
        assert_eq!(git.code, 1);
        assert!(git.err.contains("git -C <checkout>"), "{}", git.err);
        assert!(!git.err.contains("-R"), "{}", git.err);
        assert_eq!(f.child(), "");
    }
}

#[test]
fn a_host_that_is_not_github_com_runs_as_the_user() {
    for (origin, args) in [
        ("git@gitlab.com:acme/widgets.git", &["pr", "list"][..]),
        ("https://example.com/acme/widgets", &["pr", "list"]),
        ("ssh://git@personal/acme/widgets", &["pr", "list"]),
        ("", &["pr", "list", "-R", "example.com/acme/widgets"]),
        ("", &["api", "--hostname", "example.com", "user"]),
    ] {
        let f = Fixture::new();
        f.write("origin", origin);
        let mut full = vec!["author", "gh"];
        full.extend(args);
        let ran = f.run(&full);
        assert_eq!(ran.code, 0, "{origin}: {}", ran.err);
        assert!(ran.err.contains("only for github.com"), "{}", ran.err);
        assert!(f.child().contains("GH_TOKEN=unset"), "{args:?}");
        assert!(f.requests().is_empty(), "{args:?}");
    }
}

#[test]
fn an_ssh_host_alias_for_github_com_is_resolved() {
    for origin in ["git@work:acme/widgets.git", "ssh://git@work/acme/widgets"] {
        let f = Fixture::new();
        f.write("origin", origin);
        assert_eq!(f.run(&["author", "gh", "pr", "list"]).code, 0, "{origin}");
        assert!(f.child().contains(TOKEN), "{origin}");
        assert_eq!(
            f.lines()[0],
            "GET /repos/acme/widgets/installation",
            "{origin}"
        );
    }
}

#[test]
fn a_git_failure_is_not_read_as_no_repo() {
    let f = Fixture::new();
    f.write("origin-fails", "fatal: detected dubious ownership\n");
    fails_without_running(&f, "dubious ownership");
}

/// Origin on another host, and a second remote on github.com.
fn mixed() -> Fixture {
    let f = Fixture::new();
    f.write("origin", "git@gitlab.com:acme/widgets.git\n");
    f.write(
        "remotes",
        "github\tgit@github.com:acme/widgets.git (fetch)\n",
    );
    f
}

#[test]
fn another_host_origin_beside_a_github_remote_asks_for_the_repo() {
    for args in [
        &["pr", "list"][..],
        &["pr", "create", "--fill"],
        &["api", "graphql"],
    ] {
        let f = mixed();
        let mut full = vec!["author", "gh"];
        full.extend(args);
        let ran = f.run(&full);
        assert_eq!(ran.code, 1, "{args:?}");
        assert!(ran.err.contains("-R owner/name"), "{}", ran.err);
        assert_eq!(f.child(), "", "{args:?}");
    }
    let f = mixed();
    assert_eq!(
        f.run(&["author", "gh", "pr", "list", "-R", "acme/widgets"])
            .code,
        0
    );
    assert!(f.child().contains(TOKEN));
    let f = mixed();
    fails_without_running(&f, "gitlab.com");
    let f = mixed();
    assert_eq!(f.run(&["whoami"]).code, 1);
}

#[test]
fn gh_api_reaches_github_whatever_the_checkout_is_on() {
    for (env, args) in [
        (None, &["api", "user"][..]),
        (None, &["api", "--hostname", "github.com", "user"]),
        (
            Some(("GH_REPO", "gitlab.com/acme/widgets")),
            &["api", "user"],
        ),
    ] {
        let f = Fixture::new();
        f.write("origin", "git@gitlab.com:acme/widgets.git\n");
        let mut full = vec!["author", "gh"];
        full.extend(args);
        let mut command = f.command(&full);
        command.envs(env);
        assert_eq!(command.output().unwrap().status.code(), Some(1), "{args:?}");
        assert_eq!(f.child(), "", "{args:?}");
    }
}

#[test]
fn an_explicit_host_outranks_gh_host() {
    let url = "https://github.com/other/repo/pull/3";
    for (args, repo) in [
        (
            &["pr", "list", "-R", "github.com/other/repo"][..],
            "other/repo",
        ),
        (
            &["pr", "list", "-R", "www.github.com/other/repo"],
            "other/repo",
        ),
        (
            &["pr", "list", "-R", "github.com:443/other/repo"],
            "other/repo",
        ),
        (
            &["pr", "list", "-R", "https://www.github.com/other/repo"],
            "other/repo",
        ),
        (&["pr", "view", url], "other/repo"),
        (
            &["api", "https://api.github.com/repos/other/repo"],
            "other/repo",
        ),
        (
            &["api", "--hostname", "github.com:443", "repos/other/repo"],
            "other/repo",
        ),
    ] {
        let f = Fixture::new();
        f.installed("other/repo");
        let mut full = vec!["author", "gh"];
        full.extend(args);
        let out = f
            .command(&full)
            .env("GH_HOST", "example.com")
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}");
        assert_eq!(
            f.lines()[0],
            format!("GET /repos/{repo}/installation"),
            "{args:?}"
        );
        let child = std::fs::read_to_string(f.path("child.log")).unwrap();
        assert!(!child.contains("GH_HOST="), "{child}");
    }
    for args in [
        &["pr", "list"][..],
        &["pr", "list", "-R", "other/repo"],
        &["api", "repos/other/repo"],
    ] {
        let f = Fixture::new();
        let mut full = vec!["author", "gh"];
        full.extend(args);
        let out = f
            .command(&full)
            .env("GH_HOST", "example.com")
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("on example.com"),
            "{args:?}"
        );
        assert!(f.requests().is_empty(), "{args:?}");
    }
}
