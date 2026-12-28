//! `as-agent <role> git` with a real git, against the pretend github.com.

use crate::fixture::{Ran, TOKEN};
use crate::github_git::{app_login, app_name_only, GitHub};

pub fn pushed(g: &GitHub, ran: &Ran) {
    assert_eq!(ran.code, 0, "{}", ran.err);
    let head = g.setup(&["rev-parse", "HEAD"]);
    assert_eq!(
        g.served("acme/widgets", "main").as_deref(),
        Some(head.trim())
    );
    let hits = g.hits();
    assert!(!hits.is_empty());
    for hit in hits {
        assert!(hit.path.starts_with("/acme/widgets"), "{hit:?}");
        let sent = hit.authorization.unwrap_or_else(app_name_only);
        assert!(
            sent == app_login() || sent == app_name_only(),
            "another login reached GitHub: {sent}"
        );
    }
}

/// Nothing was pushed anywhere, and no login but the App's left this machine, nor the App's for
/// another repo.
pub fn refused(g: &GitHub, ran: &Ran, why: &str) {
    assert_ne!(ran.code, 0, "{}", ran.err);
    assert!(ran.err.contains(why), "want {why:?} in {}", ran.err);
    assert_eq!(g.served("acme/widgets", "main"), None);
    assert_eq!(g.served("other/repo", "main"), None);
    for hit in g.hits() {
        assert!(
            hit.authorization.is_none_or(|a| a == app_name_only()),
            "a login reached GitHub for {}",
            hit.path
        );
    }
}

#[test]
fn an_ssh_origin_is_pushed_over_https_as_the_app_and_nothing_is_changed() {
    for origin in [
        "git@github.com:acme/widgets.git",
        "ssh://git@github.com/acme/widgets.git",
        "ssh://git@ssh.github.com:443/acme/widgets",
        "git@github.com:/acme/widgets.git",
        "https://github.com/acme/widgets.git",
        "https://someone@github.com/acme/widgets",
        "github.com:acme/widgets.git",
        "ssh://github.com/acme/widgets.git",
        "ssh://git@github.com:22/acme/widgets.git",
        "git+ssh://git@github.com/acme/widgets.git",
        "https://www.github.com/acme/widgets.git",
    ] {
        let g = GitHub::new();
        g.setup(&["remote", "set-url", "origin", origin]);
        let config = std::fs::read_to_string(g.checkout.join(".git/config")).unwrap();
        pushed(&g, &g.run(&["push", "-q", "origin", "main"]));
        let after = std::fs::read_to_string(g.checkout.join(".git/config")).unwrap();
        assert_eq!(after, config, "{origin}");
        assert!(!g.f.dir.join(".gitconfig").exists());
        assert_eq!(g.run(&["fetch", "-q"]).code, 0, "{origin}");
    }
}

#[test]
fn the_users_logins_and_rewrites_are_neither_used_nor_overwritten() {
    let g = GitHub::new();
    let stored = "https://me:users-password@github.com\n";
    g.f.write(".git-credentials", stored);
    g.f.write(
        ".netrc",
        "machine github.com login me password users-password\n",
    );
    g.setup(&["config", "--global", "credential.helper", "store"]);
    g.setup(&["config", "credential.https://github.com.helper", "store"]);
    g.setup(&[
        "config",
        "http.https://github.com/.extraHeader",
        "Authorization: basic dXNlcg==",
    ]);
    g.setup(&[
        "config",
        "http.https://github.com/acme/widgets.git.extraHeader",
        "Authorization: basic dXNlcg==",
    ]);
    g.setup(&[
        "config",
        "url.https://github.com/.pushInsteadOf",
        "git@github.com:",
    ]);
    g.setup(&[
        "config",
        "url.ssh://git@nowhere.invalid/.insteadOf",
        "https://github.com/",
    ]);
    pushed(&g, &g.run(&["push", "-q", "origin", "main"]));
    assert_eq!(
        std::fs::read_to_string(g.f.dir.join(".git-credentials")).unwrap(),
        stored
    );
}

#[test]
fn a_user_name_in_the_url_does_not_pick_that_users_password_out_of_netrc() {
    let g = GitHub::new();
    g.f.write(
        ".netrc",
        "machine github.com login me password users-password\n",
    );
    g.setup(&[
        "remote",
        "set-url",
        "origin",
        "https://me@github.com/acme/widgets.git",
    ]);
    pushed(&g, &g.run(&["push", "-q", "origin", "main"]));
}

#[test]
fn a_rewrite_of_https_to_ssh_does_not_send_an_https_remote_over_ssh() {
    let g = GitHub::new();
    g.setup(&[
        "remote",
        "set-url",
        "origin",
        "https://github.com/acme/widgets.git",
    ]);
    g.setup(&[
        "config",
        "url.git@github.com:.insteadOf",
        "https://github.com/",
    ]);
    pushed(&g, &g.run(&["push", "-q", "origin", "main"]));
}

#[test]
fn the_callers_git_config_environment_is_kept() {
    let g = GitHub::new();
    let ran = Ran::from(
        g.command(&["config", "--get-regexp", "^(caller|credential)\\."])
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "caller.setting")
            .env("GIT_CONFIG_VALUE_0", "kept")
            .output()
            .unwrap(),
    );
    assert_eq!(ran.code, 0, "{}", ran.err);
    assert!(ran.out.contains("caller.setting kept"), "{}", ran.out);
    assert!(
        ran.out.contains("credential.usehttppath true"),
        "{}",
        ran.out
    );
    assert!(!ran.out.contains(TOKEN));
}

#[test]
fn a_named_remote_or_url_for_the_same_repo_goes_through() {
    for args in [
        &["push", "-q", "mirror", "main"][..],
        &["push", "-q", "git@github.com:acme/widgets.git", "main"],
        &["push", "-q", "https://github.com/acme/widgets", "main"],
    ] {
        let g = GitHub::new();
        g.setup(&[
            "remote",
            "add",
            "mirror",
            "ssh://git@github.com/acme/widgets.git",
        ]);
        pushed(&g, &g.run(args));
    }
}

#[test]
fn another_repo_is_refused_however_it_is_named() {
    let other = "git@github.com:other/repo.git";
    let https = "https://github.com/other/repo.git";
    for (config, args) in [
        (None, vec!["push", other, "main"]),
        (None, vec!["push", https, "main"]),
        (
            None,
            vec!["push", "https://example.invalid/acme/widgets", "main"],
        ),
        (None, vec!["push", "../served/other/repo.git", "main"]),
        (
            None,
            vec!["push", "git@work-alias:acme/widgets.git", "main"],
        ),
        (
            Some(("remote.upstream.url", https)),
            vec!["push", "upstream", "main"],
        ),
        (
            Some(("remote.upstream.url", other)),
            vec!["push", "upstream", "main"],
        ),
        (
            Some(("remote.origin.pushurl", https)),
            vec!["push", "origin", "main"],
        ),
        (
            Some(("remote.origin.pushurl", other)),
            vec!["push", "origin", "main"],
        ),
        (
            Some(("url.https://github.com/other/repo.pushInsteadOf", "gh:")),
            vec!["push", "gh:", "main"],
        ),
    ] {
        let g = GitHub::new();
        if let Some((key, value)) = config {
            g.setup(&["config", key, value]);
        }
        let ran = g.run(&args);
        // git says so itself for a transport it may not use.
        let why = if args[1].starts_with("..") {
            "a local push"
        } else if args[1].starts_with("https://example") {
            "as-agent: refused"
        } else {
            "acme/widgets"
        };
        refused(&g, &ran, why);
    }
}

#[test]
fn the_pre_push_hook_runs_and_commits_stay_the_users() {
    let g = GitHub::new();
    let hook = g.checkout.join(".git/hooks/pre-push");
    std::fs::write(
        &hook,
        "#!/bin/sh\nprintf %s \"$AS_AGENT_TOKEN\" >hook-ran\n",
    )
    .unwrap();
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(&hook, mode).unwrap();
    assert_eq!(
        g.run(&[
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "feat(x): drop https://ghp_abc@github.com/o/r"
        ])
        .code,
        0
    );
    assert_eq!(
        g.setup(&["log", "-1", "--format=%an <%ae> %cn <%ce>"])
            .trim(),
        "Real Person <person@example.com> Real Person <person@example.com>"
    );
    pushed(&g, &g.run(&["push", "-q", "origin", "main"]));
    assert_eq!(
        std::fs::read_to_string(g.checkout.join("hook-ran")).unwrap(),
        TOKEN
    );
}

#[test]
fn a_user_name_with_an_underscore_is_not_a_token() {
    let g = GitHub::new();
    g.setup(&[
        "remote",
        "set-url",
        "origin",
        "https://first_corp@github.com/acme/widgets.git",
    ]);
    pushed(&g, &g.run(&["push", "-q", "origin", "main"]));
}

#[test]
fn an_ssh_alias_origin_is_pushed_over_https_as_the_app() {
    let g = GitHub::new();
    g.setup(&["remote", "set-url", "origin", "git@work:acme/widgets.git"]);
    pushed(&g, &g.run(&["push", "-q", "origin", "main"]));
}

#[test]
fn the_users_own_url_alias_is_pushed_over_https_as_the_app() {
    for (rewrite, base) in [
        ("insteadOf", "git@github.com:"),
        ("insteadOf", "ssh://git@github.com/"),
        ("pushInsteadOf", "git@github.com:"),
    ] {
        let g = GitHub::new();
        g.setup(&["config", &format!("url.{base}.{rewrite}"), "gh:"]);
        g.setup(&["remote", "set-url", "origin", "gh:acme/widgets.git"]);
        pushed(&g, &g.run(&["push", "-q", "origin", "main"]));
    }
}

/// Origin on another host, and `github` beside it.
fn mixed() -> GitHub {
    let g = GitHub::new();
    g.setup(&[
        "remote",
        "set-url",
        "origin",
        "git@gitlab.com:acme/widgets.git",
    ]);
    g.setup(&["remote", "add", "github", "git@github.com:acme/widgets.git"]);
    g
}

#[test]
fn a_push_is_judged_by_where_it_goes_not_by_origin() {
    let g = mixed();
    pushed(&g, &g.run(&["push", "-q", "github", "main"]));
    let g = mixed();
    g.setup(&["config", "branch.main.pushRemote", "github"]);
    pushed(&g, &g.run(&["push", "-q"]));
    let g = mixed();
    g.setup(&["remote", "remove", "origin"]);
    pushed(&g, &g.run(&["push", "-q", "github", "main"]));
}

#[test]
fn a_push_to_an_installed_repo_runs_as_the_app_though_origin_has_none() {
    let g = GitHub::new();
    g.setup(&[
        "remote",
        "set-url",
        "origin",
        "git@github.com:other/repo.git",
    ]);
    g.setup(&["remote", "add", "up", "git@github.com:acme/widgets.git"]);
    pushed(&g, &g.run(&["push", "-q", "up", "main"]));
}

#[test]
fn a_mixed_checkout_does_not_read_github_as_the_user() {
    let g = mixed();
    refused(&g, &g.run(&["fetch", "github"]), "could reach github.com");
}
