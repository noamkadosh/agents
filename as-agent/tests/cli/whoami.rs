use crate::fixture::{Fixture, TOKEN};
use serde_json::{json, Value};

fn whoami(f: &Fixture) -> Value {
    let ran = f.run(&["whoami"]);
    assert_eq!(ran.code, 0, "{}", ran.err);
    assert!(!ran.out.contains(TOKEN) && !ran.out.contains("eyJ"));
    serde_json::from_str(&ran.out).unwrap()
}

#[test]
fn names_the_user_and_both_apps_and_where_they_are_installed() {
    let f = Fixture::new();
    let app = json!({"login": "acme-agent[bot]", "installed": true});
    assert_eq!(
        whoami(&f),
        json!({"repo": "acme/widgets", "user": "octocat", "author": app, "reviewer": app})
    );
    // Nothing needs a token to answer.
    assert!(f.lines().iter().all(|line| line.starts_with("GET ")));
}

#[test]
fn says_when_the_apps_are_not_installed_or_not_configured() {
    let f = Fixture::new();
    f.configure(json!({"author": {"app_id": "1", "key_file": f.path("key.pem")}}));
    f.route("GET /repos/acme/widgets/installation", 404, json!({}));
    assert_eq!(
        whoami(&f),
        json!({
            "repo": "acme/widgets", "user": "octocat",
            "author": {"login": "acme-agent[bot]", "installed": false},
            "reviewer": {"login": null, "installed": false}
        })
    );
}

#[test]
fn works_with_no_apps_and_no_repo() {
    let f = Fixture::new();
    f.configure(json!({}));
    std::fs::remove_file(f.dir.join("origin")).unwrap();
    let none = json!({"login": null, "installed": false});
    assert_eq!(
        whoami(&f),
        json!({"repo": null, "user": "octocat", "author": none, "reviewer": none})
    );
}

#[test]
fn without_a_repo_it_still_reports_the_logins() {
    let f = Fixture::new();
    std::fs::remove_file(f.dir.join("origin")).unwrap();
    let app = json!({"login": "acme-agent[bot]", "installed": null});
    assert_eq!(
        whoami(&f),
        json!({"repo": null, "user": "octocat", "author": app, "reviewer": app})
    );
}

#[test]
fn one_broken_app_does_not_hide_the_other() {
    let f = Fixture::new();
    f.configure(json!({
        "author": {"app_id": "1", "key_file": f.path("key.pem")},
        "reviewer": {"app_id": "2", "key_file": f.path("missing.pem")},
    }));
    let answer = whoami(&f);
    assert_eq!(
        answer["author"],
        json!({"login": "acme-agent[bot]", "installed": true})
    );
    assert_eq!(answer["reviewer"]["login"], Value::Null);
    let error = answer["reviewer"]["error"].as_str().unwrap();
    assert!(error.contains("private key"), "{error}");
}

#[test]
fn an_app_github_refuses_is_reported_on_its_role() {
    let f = Fixture::new();
    f.route("GET /app", 401, json!({}));
    let answer = whoami(&f);
    assert_eq!(answer["user"], "octocat");
    for role in ["author", "reviewer"] {
        assert_eq!(answer[role]["login"], Value::Null);
        assert!(answer[role]["error"].as_str().unwrap().contains("401"));
    }
}

#[test]
fn an_unreadable_config_is_reported_on_both_roles() {
    let f = Fixture::new();
    f.write("config.json", "{");
    let answer = whoami(&f);
    for role in ["author", "reviewer"] {
        assert!(answer[role]["error"]
            .as_str()
            .unwrap()
            .contains("config.json"));
    }
}

#[test]
fn with_no_app_configured_a_bad_gh_repo_does_not_stop_it() {
    let f = Fixture::new();
    f.configure(json!({}));
    let ran = f
        .command(&["whoami"])
        .env("GH_REPO", "nonsense")
        .output()
        .unwrap();
    assert!(ran.status.success());
}
