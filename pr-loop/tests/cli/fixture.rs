//! A throwaway repo and result file, with `tests/stand-in/gh` for GitHub and, once a test sets up
//! the Apps, `tests/stand-in/app/as-agent`.

use serde_json::{json, Value};
use std::cell::Cell;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

pub struct Fixture {
    dir: PathBuf,
    as_agent: Cell<bool>,
}

pub const AUTHOR: &str = "agent-author[bot]";
pub const REVIEWER: &str = "agent-reviewer[bot]";

pub fn run(command: &mut Command) -> String {
    let out = command.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

pub fn finding(over: Value) -> Value {
    let mut base = json!({"id": null, "severity": "high", "confidence": "confirmed",
        "file": "a.ts", "line": 1, "title": "broken", "detail": "it breaks",
        "scenario": "a user clicks"});
    for (key, value) in over.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

/// `record_as` puts the recorded head here.
const THE_HEAD: &str = "@HEAD@";

pub fn report(findings: &[Value]) -> String {
    format!(
        "Notes.\n\n```json\n{}\n```\n",
        json!({"head": THE_HEAD, "complete": true, "findings": findings})
    )
}

pub fn said(id: u64, over: Value) -> Value {
    let mut base = json!({"id": id, "body": "why this way?", "author_association": "OWNER",
        "user": {"login": "me", "type": "User"}});
    for (key, value) in over.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

/// A diff of one added line in `a.ts`, with the blob and the line it sits at.
pub fn diff(blob: &str, at: u32, added: &str) -> String {
    format!(
        "diff --git a/a.ts b/a.ts\nindex {blob}..{blob} 100644\n--- a/a.ts\n+++ b/a.ts\n@@ -{at},2 +{at},3 @@\n keep\n+{added}\n keep\n"
    )
}

pub fn base(branch: &str) -> Value {
    json!({"ref": branch, "repo": {"default_branch": "main"}})
}

pub fn error(out: &Output) -> String {
    assert!(!out.status.success(), "expected a refusal");
    String::from_utf8_lossy(&out.stderr).into_owned()
}

pub fn states(out: &Value) -> Vec<(String, String, bool)> {
    out["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["id"].as_str().unwrap().to_owned(),
                f["state"].as_str().unwrap().to_owned(),
                f["blocks"].as_bool().unwrap(),
            )
        })
        .collect()
}

impl Fixture {
    pub fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "pr-loop-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        let fixture = Self {
            dir,
            as_agent: Cell::new(false),
        };
        fixture.git(&["init", "-q", "-b", "feat/x"]);
        fixture.serve("user", &json!({"login": "me"}));
        fixture.pr(json!({}));
        fixture
    }

    pub fn path(&self, name: &str) -> String {
        self.dir.join(name).to_str().unwrap().to_owned()
    }

    /// Puts `as-agent` on `PATH`, set up as said for the author and the reviewer App.
    pub fn apps(&self, author: bool, reviewer: bool) {
        self.as_agent.set(true);
        self.serve(
            "whoami",
            &json!({"repo": "o/r", "user": "me",
                "author": {"login": AUTHOR, "installed": author},
                "reviewer": {"login": REVIEWER, "installed": reviewer}}),
        );
        let missing: String = [("author", author), ("reviewer", reviewer)]
            .iter()
            .filter(|(_, installed)| !installed)
            .map(|(role, _)| format!("{role}\n"))
            .collect();
        std::fs::write(self.path("falls-back"), missing).unwrap();
    }

    /// Makes `whoami` report `why` on `role`, as it does for an App that fails.
    pub fn app_error(&self, role: &str, why: &str) {
        let path = self.path("whoami.json");
        let mut who: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        who[role] = json!({"login": null, "installed": null, "error": why});
        std::fs::write(path, who.to_string()).unwrap();
    }

    /// Makes every `as-agent` call for `role` (or `whoami`) fail.
    pub fn break_app(&self, role: &str) {
        std::fs::write(self.path("broken"), format!("{role}\n")).unwrap();
    }

    /// The role of each write, in order: a GitHub write by its URL, a push as `push`.
    pub fn written_as(&self) -> Vec<(String, String)> {
        std::fs::read_to_string(self.path("roles.log"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let (role, call) = line.split_once(' ').unwrap();
                let what = if call.contains(" --input ") {
                    call.split(' ').find(|a| a.starts_with("repos/")).unwrap()
                } else if call.starts_with("gh pr merge ") {
                    "pr merge"
                } else if call.starts_with("git ") && call.contains(" push ") {
                    "push"
                } else {
                    return None;
                };
                Some((role.to_owned(), what.to_owned()))
            })
            .collect()
    }

    pub fn git(&self, args: &[&str]) -> String {
        run(Command::new("git")
            .arg("-C")
            .arg(self.dir.join("repo"))
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args))
    }

    pub fn commit(&self, content: &str) -> String {
        std::fs::write(self.dir.join("repo/a.ts"), content).unwrap();
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "c", "--allow-empty"]);
        self.git(&["rev-parse", "HEAD"])
    }

    pub fn serve(&self, name: &str, value: &Value) {
        std::fs::write(self.dir.join(format!("{name}.json")), value.to_string()).unwrap();
    }

    /// One page per slice, as `--paginate --slurp` returns them.
    pub fn pages(&self, path: &str, pages: &[&[Value]]) {
        self.serve(
            &format!("repos_o_r_{}", path.replace('/', "_")),
            &json!(pages),
        );
    }

    pub fn pr(&self, over: Value) {
        let head = self.head_or_empty();
        let mut pr = json!({"state": "open", "merged": false,
            "head": {"ref": "feat/x", "sha": head, "repo": {"full_name": "o/r"}},
            "base": {"ref": "main", "repo": {"default_branch": "main"}}});
        for (key, value) in over.as_object().unwrap() {
            pr[key] = value.clone();
        }
        self.serve("repos_o_r_pulls_7", &pr);
    }

    /// GitHub's diff of what `sha` adds to `base`.
    pub fn serves_diff(&self, base: &str, sha: &str, text: &str) {
        let name = format!("repos_o_r_compare_{base}...{sha}").replace('/', "_");
        std::fs::write(self.path(&format!("{name}.json")), text).unwrap();
    }

    pub fn head_or_empty(&self) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(self.dir.join("repo"))
            .args(["rev-parse", "-q", "--verify", "HEAD"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    pub fn cli(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    /// An installed as-agent must not stand between the tests and the stand-in gh. It shares its
    /// directory with git and the like, so the rest of that directory stays.
    fn without_as_agent(&self, dir: PathBuf) -> PathBuf {
        if !dir.join("as-agent").exists() {
            return dir;
        }
        let copy = format!("path{}", dir.display()).replace('/', "-");
        let copy = self.dir.join(copy);
        if std::fs::create_dir(&copy).is_ok() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let name = entry.unwrap().file_name();
                if name != "as-agent" {
                    std::os::unix::fs::symlink(dir.join(&name), copy.join(&name)).unwrap();
                }
            }
        }
        copy
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let stand_in = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stand-in");
        let inherited = std::env::var_os("PATH").unwrap();
        let mut dirs: Vec<PathBuf> = std::env::split_paths(&inherited)
            .map(|dir| self.without_as_agent(dir))
            .collect();
        dirs.insert(0, stand_in.into());
        if self.as_agent.get() {
            dirs.insert(0, PathBuf::from(stand_in).join("app"));
        }
        let path = std::env::join_paths(dirs).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_pr-loop"));
        command
            .args(args)
            .args(["--result", &self.path("result.json")])
            .env("PATH", path)
            .env("FAKE_GH", &self.dir)
            // A test whose origin is a GitHub address must not reach it.
            .env("GIT_ALLOW_PROTOCOL", "file");
        command
    }

    pub fn ok(&self, args: &[&str]) -> String {
        let out = self.cli(args);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    pub fn record_as(&self, head: &str, pr: &str, reports: [Option<&str>; 2]) -> Output {
        let files: Vec<String> = ["standards", "spec"]
            .iter()
            .zip(reports)
            .map(|(name, text)| {
                let file = self.path(&format!("{name}.md"));
                let _ = std::fs::remove_file(&file);
                if let Some(text) = text {
                    std::fs::write(&file, text.replace(THE_HEAD, head)).unwrap();
                }
                file
            })
            .collect();
        self.cli(&[
            "record",
            "--repo",
            "o/r",
            "--pr",
            pr,
            "--head",
            head,
            "--checkout",
            &self.path("repo"),
            "--standards",
            &files[0],
            "--spec",
            &files[1],
        ])
    }

    pub fn saved(&self) -> Value {
        serde_json::from_str(&std::fs::read_to_string(self.path("result.json")).unwrap()).unwrap()
    }

    /// Records the checkout's HEAD with one finding list per reviewer.
    pub fn review(&self, standards: &[Value], spec: &[Value]) -> Value {
        let head = self.head_or_empty();
        let out = self.record_as(&head, "7", [Some(&report(standards)), Some(&report(spec))]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        self.saved()
    }

    pub fn status(&self) -> Value {
        serde_json::from_str(&self.ok(&["status", "--head", &self.head_or_empty()])).unwrap()
    }

    pub fn fixed(&self, id: &str) -> Output {
        self.pr(json!({}));
        self.cli(&[
            "mark",
            "--id",
            id,
            "--state",
            "fixed",
            "--checkout",
            &self.path("repo"),
        ])
    }

    pub fn reply(&self, id: &str, more: &[&str]) -> Output {
        std::fs::write(self.path("reply.md"), "Because X.").unwrap();
        let file = self.path("reply.md");
        let mut args = vec!["reply", "--id", id, "--body-file", &file];
        args.extend(more);
        self.cli(&args)
    }

    pub fn post(&self, review: &Value) -> Output {
        std::fs::write(self.path("review.json"), review.to_string()).unwrap();
        self.cli(&["post", "--review", &self.path("review.json")])
    }

    pub fn sent(&self) -> Vec<(String, Value)> {
        std::fs::read_to_string(self.path("sent.log"))
            .unwrap_or_default()
            .lines()
            .map(|line| {
                let (url, body) = line.split_once(' ').unwrap();
                (url.to_owned(), serde_json::from_str(body).unwrap())
            })
            .collect()
    }

    pub fn origin(&self) -> impl Fn() -> String {
        let origin = self.path("origin.git");
        run(Command::new("git").args(["init", "-q", "--bare", &origin]));
        self.git(&["remote", "add", "origin", &origin]);
        move || {
            let out = Command::new("git")
                .args([
                    "--git-dir",
                    &origin,
                    "for-each-ref",
                    "--format=%(objectname)",
                ])
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        }
    }

    pub fn push(&self) -> Output {
        self.cli(&["push", "--checkout", &self.path("repo")])
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
