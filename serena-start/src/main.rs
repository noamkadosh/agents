//! `serena-start <serena> <args>...`: the command Claude registers for Serena.
//!
//! The desktop app starts it in the main checkout even when the session works in a linked
//! worktree, and Serena takes its project from the working directory. So this moves to Claude's
//! own directory when that is another checkout of the same repository, gives a worktree without
//! Serena settings the main checkout's, and then replaces itself with Serena.
//!
//! stdin and stdout are the MCP stream, so nothing here may read or write them.

use std::ffi::{OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::os::unix::process::{parent_id, CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

/// Set by package.nix. Only a plain `cargo` build falls back to PATH.
const GIT: &str = match option_env!("SERENA_START_GIT") {
    Some(path) => path,
    None => "git",
};

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let Some(serena) = args.next() else {
        report("usage: serena-start <serena> <args>...");
        return ExitCode::from(2);
    };
    prepare();
    let mut command = Command::new(&serena);
    command.args(args);
    // PWD still names the directory Claude had when it started this.
    if let Ok(dir) = std::env::current_dir() {
        command.env("PWD", dir);
    }
    let error = command.exec();
    report(&format!("serena-start: {}: {error}", serena.display()));
    ExitCode::from(127)
}

/// Not `eprintln!`, which panics when stderr can't be written.
fn report(message: &str) {
    let _ = writeln!(io::stderr(), "{message}");
}

/// Nothing in here stops Serena from starting.
fn prepare() {
    let git = Git::new();
    let Some(mut here) = git.checkout(Path::new(".")) else {
        return;
    };
    if let Some((dir, there)) = claude_checkout(&git) {
        if same_file(&there.common_dir, &here.common_dir)
            && !same_file(&there.top, &here.top)
            && std::env::set_current_dir(dir).is_ok()
        {
            here = there;
        }
    }
    if !same_file(&here.git_dir, &here.common_dir) {
        copy_settings(&git, &here.top);
    }
}

/// Claude's working directory and its checkout, where the system has `/proc`.
fn claude_checkout(git: &Git) -> Option<(PathBuf, Checkout)> {
    let dir = fs::read_link(format!("/proc/{}/cwd", parent_id())).ok()?;
    let checkout = git.checkout(&dir)?;
    Some((dir, checkout))
}

fn copy_settings(git: &Git, worktree: &Path) {
    let to = worktree.join(".serena");
    if to.join("project.yml").exists() {
        return;
    }
    let Some(main) = git.main_checkout(worktree) else {
        return;
    };
    let from = main.join(".serena");
    // Serena replaces a local file that has no project.yml beside it.
    if !from.join("project.yml").is_file() {
        return;
    }
    // project.yml last: once it is there, nothing is copied again.
    for name in ["project.local.yml", "project.yml"] {
        if let Err(error) = copy_new(&from.join(name), &to.join(name)) {
            report(&format!(
                "serena-start: {}: {error}",
                to.join(name).display()
            ));
        }
    }
}

/// Copies `from` when it is a file and `to` does not exist.
fn copy_new(from: &Path, to: &Path) -> io::Result<()> {
    // Reading a pipe would wait for its writer.
    if !from.is_file() {
        return Ok(());
    }
    let content = fs::read(from)?;
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir)?;
    }
    // Linked into place, so a failed copy leaves no truncated file for Serena to read and a file
    // that appeared meanwhile is kept.
    let part = to.with_extension(format!("yml.{}", std::process::id()));
    let linked = write_private(&part, &content).and_then(|()| fs::hard_link(&part, to));
    let removed = fs::remove_file(&part);
    match linked {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => removed,
        Err(error) => Err(error),
        Ok(()) => removed,
    }
}

fn write_private(path: &Path, content: &[u8]) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?
        .write_all(content)
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::metadata(a), fs::metadata(b)) {
        (Ok(a), Ok(b)) => (a.dev(), a.ino()) == (b.dev(), b.ino()),
        _ => false,
    }
}

struct Checkout {
    top: PathBuf,
    git_dir: PathBuf,
    common_dir: PathBuf,
}

struct Git {
    /// `GIT_DIR` and the like, which a git hook or alias exports and which would answer for every
    /// directory.
    local_env: Vec<OsString>,
}

impl Git {
    fn new() -> Self {
        let mut git = Self {
            local_env: Vec::new(),
        };
        git.local_env = git
            .lines(Path::new("."), &["rev-parse", "--local-env-vars"])
            .unwrap_or_default();
        git
    }

    fn lines(&self, dir: &Path, args: &[&str]) -> Option<Vec<OsString>> {
        let mut command = Command::new(GIT);
        for name in &self.local_env {
            command.env_remove(name);
        }
        // git says itself why it failed, for Serena's log.
        command
            .arg("-C")
            .arg(dir)
            .args(args)
            .stderr(Stdio::inherit());
        let output = command
            .output()
            .inspect_err(|error| report(&format!("serena-start: {GIT}: {error}")))
            .ok()?;
        output.status.success().then(|| {
            let lines = output.stdout.split(|byte| *byte == b'\n');
            lines
                .filter(|line| !line.is_empty())
                .map(|line| OsStr::from_bytes(line).to_owned())
                .collect()
        })
    }

    fn checkout(&self, dir: &Path) -> Option<Checkout> {
        let found = self.lines(
            dir,
            &[
                "rev-parse",
                "--path-format=absolute",
                "--show-toplevel",
                "--git-dir",
                "--git-common-dir",
            ],
        )?;
        let [top, git_dir, common_dir] = <[OsString; 3]>::try_from(found).ok()?;
        Some(Checkout {
            top: top.into(),
            git_dir: git_dir.into(),
            common_dir: common_dir.into(),
        })
    }

    fn main_checkout(&self, worktree: &Path) -> Option<PathBuf> {
        let listed = self.lines(worktree, &["worktree", "list", "--porcelain"])?;
        let path = listed.first()?.as_bytes().strip_prefix(b"worktree ")?;
        Some(PathBuf::from(OsStr::from_bytes(path)))
    }
}
