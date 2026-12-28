//! `as-agent <role> git` never hands on the token or another login.

use crate::fixture::{Ran, TOKEN};
use crate::git::{pushed, refused};
use crate::github_git::GitHub;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;

#[test]
fn a_url_with_a_login_written_into_it_is_refused() {
    let url = "https://me:users-password@github.com/acme/widgets.git";
    for (key, value) in [
        ("remote.origin.url", url),
        (
            "url.https://ghp_abc@github.com/.insteadOf",
            "https://github.com/",
        ),
    ] {
        let g = GitHub::new();
        g.setup(&["config", key, value]);
        refused(
            &g,
            &g.run(&["push", "origin", "main"]),
            "login written into it",
        );
    }
    for login in [
        "x-access-token@",
        "gho_abc@",
        "github_pat_abc@",
        "someone:pw@",
        "someone:pw@www.",
    ] {
        let g = GitHub::new();
        let url = format!("https://{login}github.com/acme/widgets.git");
        g.setup(&["config", "remote.origin.url", &url]);
        refused(
            &g,
            &g.run(&["push", "origin", "main"]),
            "login written into it",
        );
    }
    let g = GitHub::new();
    let ran = g.run(&["push", url, "main"]);
    assert!(!ran.err.contains("users-password"), "{}", ran.err);
    refused(&g, &ran, "login written into it");
}

#[test]
fn settings_that_would_hand_the_token_on_are_refused() {
    for args in [
        &["-c", "credential.helper=store", "push", "origin", "main"][..],
        &[
            "-c",
            "http.extraHeader=Authorization: x",
            "push",
            "origin",
            "main",
        ],
        &[
            "--config-env=credential.helper=HOME",
            "push",
            "origin",
            "main",
        ],
        &["credential", "fill"],
        &["-C", ".", "credential-store", "get"],
    ] {
        let g = GitHub::new();
        let ran = g.run(args);
        assert!(!ran.out.contains(TOKEN));
        refused(&g, &ran, "refused");
    }
    let g = GitHub::new();
    let ran = Ran::from(
        g.command(&["push", "origin", "main"])
            .env("GIT_CONFIG_PARAMETERS", "'credential.helper'='store'")
            .output()
            .unwrap(),
    );
    refused(&g, &ran, "refused");
}

#[test]
fn tracing_does_not_print_the_token() {
    let g = GitHub::new();
    let ran = Ran::from(
        g.command(&["push", "origin", "main"])
            .env("GIT_TRACE", "1")
            .env("GIT_TRACE_CURL", "1")
            .env("GIT_CURL_VERBOSE", "1")
            .env("GIT_TRACE_REDACT", "0")
            .output()
            .unwrap(),
    );
    assert!(
        ran.err.to_ascii_lowercase().contains("authorization:"),
        "traced: {}",
        ran.err
    );
    let basic = STANDARD.encode(format!("x-access-token:{TOKEN}"));
    for secret in [TOKEN, basic.as_str()] {
        assert!(
            !ran.err.contains(secret) && !ran.out.contains(secret),
            "{}",
            ran.err
        );
    }
    pushed(&g, &ran);
}
