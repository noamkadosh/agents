//! The read-only rule judges a redirect in the shell's directory, not in the one `-C` names.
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
use common::{unique, Guard};
use std::path::{Path, PathBuf};
use std::process::Command;

struct Dirs(PathBuf);

impl Dirs {
    /// `repo`, a linked worktree as agents use, and `plain`, a directory outside any repo.
    fn new() -> Self {
        let base = std::env::temp_dir().join(format!("agent-guard-redir-{}", unique()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("plain")).unwrap();
        let git = |args: &[&str]| {
            let status = Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(args)
                .current_dir(&base)
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?}");
        };
        git(&["init", "-q", "root"]);
        git(&["-C", "root", "commit", "-q", "--allow-empty", "-m", "i"]);
        git(&["-C", "root", "worktree", "add", "-q", "-b", "wt", "../repo"]);
        Self(base)
    }
}

impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(cwd: &Path, command: &str) -> common::Output {
    let event = serde_json::json!({
        "tool_name": "Bash",
        "tool_input": { "command": command },
        "cwd": cwd,
        "agent_type": "researcher",
        "session_id": "s",
    });
    Guard::new().run(&["pre-tool-use"], &event.to_string())
}

#[test]
fn a_redirect_beside_dash_c_lands_where_the_shell_is() {
    let dirs = Dirs::new();
    let (repo, plain) = (dirs.0.join("repo"), dirs.0.join("plain"));
    let (r, p) = (repo.display(), plain.display());
    for command in [
        format!("git -C {p} log > a.txt"),
        format!("git -C {p} log 2> a.txt"),
        format!("env -C {p} git log > a.txt"),
        format!("git -C {p} log > $(date).log"),
        format!("git -C {p} log 2> \"$(date).log\""),
        format!("bash -c 'git -C {p} log' > $(date).log"),
    ] {
        let out = run(&repo, &command);
        assert_eq!(out.decision().as_deref(), Some("deny"), "{command}");
    }
    for command in [
        format!("git -C {r} log > out.txt"),
        format!("git -C {r} log > $PWD/out.txt"),
        format!("env -C {r} git log > out.txt"),
        format!("git -C {r} log > \"$(mktemp)\""),
        format!("git -C {r} log > $(date).log"),
    ] {
        let out = run(&plain, &command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
}
