//! As an App, git pushes only to GitHub, while a hook keeps its local remotes.

use crate::fixture::Ran;
use crate::git::{pushed, refused};
use crate::github_git::GitHub;

#[test]
fn a_local_push_is_refused_however_it_is_reached() {
    for (config, args) in [
        (vec!["remote.up.url"], &["push", "up", "main"][..]),
        (vec!["remote.origin.pushurl"], &["push"]),
        (vec!["remote.up.url"], &["push", "--repo=up"]),
        (vec![], &["push", "-o", "x", "file:///nowhere", "main"]),
        (vec![], &["-C", ".", "push", "./side.git", "main"]),
    ] {
        let g = GitHub::new();
        let local = g.f.path("served/other/repo.git");
        for key in config {
            g.setup(&["config", key, &local]);
        }
        refused(&g, &g.run(args), "a local push");
    }
}

fn hook(g: &GitHub, script: &str) {
    let path = g.checkout.join(".git/hooks/pre-push");
    std::fs::write(&path, format!("#!/bin/sh\nset -e\n{script}\n")).unwrap();
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(&path, mode).unwrap();
}

#[test]
fn a_pre_push_hook_can_clone_and_push_locally() {
    let g = GitHub::new();
    let side = g.f.path("side.git");
    g.setup(&["init", "-q", "--bare", "-b", "main", &side]);
    let clone = g.f.path("clone");
    hook(
        &g,
        &format!(
            "git push -q --no-verify '{side}' HEAD:main\nunset GIT_DIR\ngit clone -q '{side}' '{clone}'"
        ),
    );
    pushed(&g, &g.run(&["push", "-q", "origin", "main"]));
    let head = g.setup(&["rev-parse", "HEAD"]);
    assert_eq!(g.setup(&["--git-dir", &side, "rev-parse", "main"]), head);
    assert_eq!(g.setup(&["-C", &clone, "rev-parse", "HEAD"]), head);
}

#[test]
fn push_options_that_take_a_value_do_not_hide_the_target() {
    for option in [
        &["--recurse-submodules", "no"][..],
        &["-fo", "ci.skip"],
        &["-ofoo"],
    ] {
        let g = GitHub::new();
        let local = g.f.path("served/other/repo.git");
        g.setup(&["config", "remote.up.url", &local]);
        let mut args = vec!["push"];
        args.extend(option);
        args.extend(["up", "main"]);
        refused(&g, &g.run(&args), "a local push");
    }
}

#[test]
fn a_local_path_submodule_is_refused() {
    let g = GitHub::new();
    let source = g.f.path("source");
    g.setup(&["init", "-q", "-b", "main", &source]);
    g.setup(&[
        "-C",
        &source,
        "-c",
        "user.name=a",
        "-c",
        "user.email=a@b.c",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "s",
    ]);
    g.setup(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        &source,
        "sub",
    ]);
    std::fs::remove_dir_all(g.checkout.join("sub")).unwrap();
    std::fs::remove_dir_all(g.checkout.join(".git/modules")).unwrap();
    // A caller's own allow list would outrank the settings.
    let ran = Ran::from(
        g.command(&["submodule", "update", "--init"])
            .env("GIT_ALLOW_PROTOCOL", "file")
            .output()
            .unwrap(),
    );
    assert_ne!(ran.code, 0, "{}", ran.err);
    assert!(
        ran.err.contains("transport 'file' not allowed"),
        "{}",
        ran.err
    );
}
