use crate::fixture::{private_key, Fixture, TOKEN};
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

#[test]
fn author_runs_gh_with_a_token_for_this_repo_only() {
    let f = Fixture::new();
    let before = now();
    let ran = f
        .command(&["author", "gh", "pr", "list"])
        .env("GITHUB_TOKEN", "the-users")
        .output()
        .unwrap();
    assert_eq!(ran.status.code(), Some(0));
    assert!(ran.stdout.is_empty() && ran.stderr.is_empty());
    assert_eq!(
        f.child(),
        format!("gh pr list\nGH_TOKEN={TOKEN}\nGITHUB_TOKEN=unset\nGH_REPO=acme/widgets\n")
    );
    let requests = f.requests();
    assert_eq!(
        f.lines(),
        [
            "GET /repos/acme/widgets/installation",
            "POST /app/installations/7/access_tokens"
        ]
    );
    for request in &requests {
        assert_eq!(request.header("user-agent"), Some("as-agent"));
        assert_eq!(
            request.header("accept"),
            Some("application/vnd.github+json")
        );
        assert_eq!(request.header("x-github-api-version"), Some("2026-03-10"));
    }
    let body: Value = serde_json::from_str(&requests[1].body).unwrap();
    assert_eq!(
        body,
        json!({
            "repositories": ["widgets"],
            "permissions": {
                "actions": "read", "checks": "read", "contents": "write",
                "issues": "write", "pull_requests": "write", "workflows": "write"
            }
        })
    );
    let (header, claims) = f.claims(requests[0].jwt());
    assert_eq!(header, json!({"alg": "RS256", "typ": "JWT"}));
    assert_eq!(claims["iss"], "Iv1.author");
    let (iat, exp) = (
        claims["iat"].as_u64().unwrap(),
        claims["exp"].as_u64().unwrap(),
    );
    assert!(iat <= before - 55, "iat is backdated: {iat} vs {before}");
    assert!(exp > before && exp - iat <= 600);
}

#[test]
fn reviewer_is_its_own_app_with_its_own_permissions() {
    let f = Fixture::new();
    assert_eq!(f.run(&["reviewer", "gh", "pr", "view"]).code, 0);
    let requests = f.requests();
    assert_eq!(f.claims(requests[0].jwt()).1["iss"], "222");
    let body: Value = serde_json::from_str(&requests[1].body).unwrap();
    assert_eq!(
        body["permissions"],
        json!({"checks": "write", "contents": "read", "pull_requests": "write"})
    );
}

#[test]
fn the_childs_exit_code_is_returned() {
    let f = Fixture::new();
    f.write("exit", "4\n");
    assert_eq!(f.run(&["author", "gh", "pr", "checks"]).code, 4);
}

pub fn runs_as_the_user(f: &Fixture, why: &str) {
    let ran = f.run(&["author", "gh", "pr", "list"]);
    assert_eq!(ran.code, 0, "{}", ran.err);
    assert_eq!(ran.err.lines().count(), 1);
    assert!(ran.err.contains(why), "{}", ran.err);
    assert_eq!(
        f.child(),
        "gh pr list\nGH_TOKEN=unset\nGITHUB_TOKEN=unset\nGH_REPO=unset\n"
    );
}

#[test]
fn an_app_not_installed_runs_as_the_user_and_says_so() {
    let f = Fixture::new();
    f.route("GET /repos/acme/widgets/installation", 404, json!({}));
    runs_as_the_user(&f, "not installed on acme/widgets");
}

#[test]
fn an_app_not_configured_runs_as_the_user_and_says_so() {
    let f = Fixture::new();
    f.configure(json!({"reviewer": {"app_id": "222", "key_file": f.path("key.pem")}}));
    runs_as_the_user(&f, "not configured");
    assert!(f.requests().is_empty());
}

#[test]
fn no_config_file_means_no_app_is_configured() {
    let f = Fixture::new();
    std::fs::remove_file(f.dir.join("config.json")).unwrap();
    let ran = f
        .command(&["author", "gh", "pr", "list"])
        .env_remove("AS_AGENT_CONFIG")
        .env("HOME", &f.dir)
        .output()
        .unwrap();
    assert!(ran.status.success());
    assert!(String::from_utf8_lossy(&ran.stderr).contains("not configured"));
}

#[test]
fn the_default_config_file_is_under_xdg_config_home_or_home() {
    for (var, sub) in [
        ("XDG_CONFIG_HOME", "as-agent"),
        ("HOME", ".config/as-agent"),
    ] {
        let f = Fixture::new();
        std::fs::create_dir_all(f.dir.join(sub)).unwrap();
        std::fs::rename(
            f.dir.join("config.json"),
            f.dir.join(sub).join("config.json"),
        )
        .unwrap();
        let ran = f
            .command(&["author", "gh", "pr", "list"])
            .env_remove("AS_AGENT_CONFIG")
            .env(var, &f.dir)
            .status()
            .unwrap();
        assert!(ran.success(), "{var}");
        assert!(f.child().contains(TOKEN), "{var}");
    }
}

pub fn fails_without_running(f: &Fixture, hint: &str) {
    let ran = f.run(&["author", "gh", "pr", "list"]);
    assert_eq!(ran.code, 1, "{hint}");
    assert!(ran.err.contains(hint), "want {hint:?} in {}", ran.err);
    assert_eq!(f.child(), "", "{hint}");
    assert!(ran.out.is_empty());
    let key_line = private_key().lines().nth(1).unwrap();
    for secret in [TOKEN, key_line, "eyJ"] {
        assert!(!ran.err.contains(secret), "a secret in {}", ran.err);
    }
}

#[test]
fn a_bad_config_or_key_is_an_error() {
    let f = Fixture::new();
    std::fs::remove_file(f.dir.join("key.pem")).unwrap();
    fails_without_running(&f, "private key");

    let f = Fixture::new();
    f.write("key.pem", "not a key");
    fails_without_running(&f, "private key");

    let f = Fixture::new();
    f.write("key.pem", &private_key().replace('A', "B"));
    fails_without_running(&f, "private key");

    let f = Fixture::new();
    f.write("config.json", "{");
    fails_without_running(&f, "config.json");

    let f = Fixture::new();
    f.configure(json!({"autor": {"app_id": "1", "key_file": "k"}}));
    fails_without_running(&f, "autor");

    let f = Fixture::new();
    std::fs::remove_file(f.dir.join("config.json")).unwrap();
    fails_without_running(&f, "config.json");
}

#[test]
fn a_refusal_or_failure_from_github_is_an_error_that_leaks_nothing() {
    const FIND: &str = "GET /repos/acme/widgets/installation";
    const MINT: &str = "POST /app/installations/7/access_tokens";
    for (route, status, hint) in [
        (FIND, 401, "401"),
        (FIND, 403, "403"),
        (FIND, 500, "500"),
        (MINT, 401, "401"),
        (MINT, 404, "404"),
        (MINT, 422, "422"),
        (MINT, 502, "502"),
        // A success with nothing usable in it.
        (MINT, 201, "token"),
    ] {
        let f = Fixture::new();
        f.route(
            route,
            status,
            json!({"message": format!("echo {TOKEN} eyJhbGciOi")}),
        );
        fails_without_running(&f, hint);
    }
}

#[test]
fn github_unreachable_is_an_error() {
    let mut f = Fixture::new();
    // Port 1 on loopback refuses the connection.
    f.api = "http://127.0.0.1:1".to_owned();
    fails_without_running(&f, "could not reach GitHub");
}

#[test]
fn gh_auth_is_refused_wherever_it_is_the_subcommand() {
    for args in [
        &["auth", "token"][..],
        &["-R", "acme/widgets", "auth", "token"],
        &["--repo=acme/widgets", "auth", "status"],
        &["--help", "auth"],
        &["--hostname", "github.com", "auth", "token"],
    ] {
        for role in ["author", "reviewer"] {
            let f = Fixture::new();
            let mut full = vec![role, "gh"];
            full.extend(args);
            let ran = f.run(&full);
            assert_eq!(ran.code, 1, "{args:?}");
            assert!(ran.err.contains("gh auth"), "{}", ran.err);
            assert_eq!(f.child(), "", "{args:?}");
            assert!(f.requests().is_empty(), "{args:?}");
        }
    }
    let f = Fixture::new();
    assert_eq!(
        f.run(&["author", "gh", "pr", "list", "--label", "auth"])
            .code,
        0
    );
}

#[test]
fn only_gh_and_git_run() {
    for args in [
        &["author", "sh", "-c", "echo"][..],
        &["author", "/usr/bin/gh"],
        &["author"],
        &["owner", "gh"],
        &[],
        &["whoami", "extra"],
    ] {
        let f = Fixture::new();
        let ran = f.run(args);
        assert_eq!(ran.code, 1, "{args:?}");
        assert!(ran.err.contains("usage:"), "{}", ran.err);
        assert_eq!(f.child(), "");
    }
}

#[test]
fn git_runs_as_the_user_where_the_app_is_not_installed() {
    let f = Fixture::new();
    f.route("GET /repos/acme/widgets/installation", 404, json!({}));
    // `-R` is git's own flag here, not a repo.
    let ran = f.run(&["author", "git", "-C", ".", "log", "-R"]);
    assert_eq!(ran.code, 0, "{}", ran.err);
    assert!(ran.err.contains("not installed"));
    assert_eq!(f.child(), "git -C . log -R\n");
}

#[test]
fn an_app_github_does_not_know_is_an_error_not_a_fallback() {
    // GitHub answers 404, not only 401, to the sign-in of an app_id it has no App for.
    for status in [404, 401] {
        let f = Fixture::new();
        f.route("GET /repos/acme/widgets/installation", 404, json!({}));
        f.route(
            "GET /app",
            status,
            json!({"message": "Integration not found"}),
        );
        fails_without_running(&f, &status.to_string());
    }
}

#[test]
fn with_no_app_configured_any_repo_or_none_runs_as_the_user() {
    for origin in [
        None,
        Some("git@gitlab.com:acme/widgets.git"),
        Some("git@other:a/b"),
    ] {
        let f = Fixture::new();
        f.configure(json!({}));
        match origin {
            Some(url) => f.write("origin", url),
            None => std::fs::remove_file(f.dir.join("origin")).unwrap(),
        }
        runs_as_the_user(&f, "not configured");
    }
}

#[test]
fn a_redirect_to_another_host_is_not_followed() {
    let f = Fixture::new();
    let other = Fixture::new();
    for to in [format!("{}/x", other.api), format!("{}.evil.test/x", f.api)] {
        f.route(
            "GET /repos/acme/widgets/installation",
            301,
            json!({"location": to}),
        );
        fails_without_running(&f, "redirect");
    }
    assert!(other.requests().is_empty());
}

#[test]
fn the_api_override_takes_github_or_loopback_only() {
    for url in [
        "http://example.com",
        "https://api.github.com.example.com",
        "http://127.0.0.1:1@example.com",
        "http://api.github.com",
    ] {
        let mut f = Fixture::new();
        f.api = url.to_owned();
        fails_without_running(&f, "AS_AGENT_API_URL");
    }
}

#[test]
fn a_dangling_default_config_link_is_an_error() {
    let f = Fixture::new();
    std::fs::create_dir_all(f.dir.join("as-agent")).unwrap();
    std::os::unix::fs::symlink("/nowhere", f.dir.join("as-agent/config.json")).unwrap();
    let ran = f
        .command(&["author", "gh", "pr", "list"])
        .env_remove("AS_AGENT_CONFIG")
        .env("XDG_CONFIG_HOME", &f.dir)
        .output()
        .unwrap();
    assert_eq!(ran.status.code(), Some(1));
    assert_eq!(f.child(), "");
}
