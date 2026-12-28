//! A boolean option takes no value, so the word after it is the verb.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration-test helpers sit outside #[test] fns, so clippy treats them as production; a failed setup should fail the test"
)]
#[expect(
    dead_code,
    reason = "helpers shared across test crates; not every crate uses all"
)]
mod common;
use common::Guard;

fn bash(guard: &Guard, command: &str) -> common::Output {
    guard.hook("Bash", serde_json::json!({ "command": command }), None)
}

#[test]
fn a_word_after_a_boolean_option_is_the_verb() {
    let guard = Guard::new();
    for command in [
        "npm --json view x",
        "pnpm -s why dlx",
        "npm --help exec",
        "bun --watch server.ts x",
        "bun --hot server.ts x",
        "npm --silent view x version",
        "npm --no-audit view x",
    ] {
        let out = bash(&guard, command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
}

#[test]
fn a_boolean_option_does_not_hide_a_runner() {
    let guard = Guard::new();
    for command in [
        "npm --package foo exec foo",
        "pnpm --registry x dlx foo",
        "bun --preload a x foo",
        "npm --silent exec foo",
        "npm --json false exec foo",
        "pnpm -s dlx foo",
        "bun --bun x foo",
        "bun -d A=1 x foo",
    ] {
        let out = bash(&guard, command);
        assert_eq!(out.decision().as_deref(), Some("ask"), "{command}");
    }
}
