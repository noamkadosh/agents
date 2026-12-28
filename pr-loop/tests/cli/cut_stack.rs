//! `cut`'s fixture: `author` pushes to `origin`, and the fixture's repo, where the command runs,
//! fetches only what a test says.

use crate::fixture::{run, Fixture};
use serde_json::{json, Value};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) struct Stack {
    pub(crate) f: Fixture,
}

impl Stack {
    pub(crate) fn new() -> Self {
        let f = Fixture::new();
        let _ = f.origin();
        run(Command::new("git").args(["init", "-q", "-b", "main", &f.path("author")]));
        let stack = Self { f };
        stack.commit("base");
        stack.push("main");
        stack
    }

    pub(crate) fn git(&self, args: &[&str]) -> String {
        static SECOND: AtomicU64 = AtomicU64::new(1_700_000_000);
        let date = format!("{} +0000", SECOND.fetch_add(1, Ordering::Relaxed));
        run(Command::new("git")
            .env("GIT_AUTHOR_DATE", date)
            .args([
                "-C",
                &self.f.path("author"),
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
            ])
            .args(args))
    }

    pub(crate) fn commit(&self, name: &str) -> String {
        std::fs::write(self.f.path(&format!("author/{name}")), name).unwrap();
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", name]);
        self.git(&["rev-parse", "HEAD"])
    }

    /// Adds a file to the last commit, which keeps its author date.
    pub(crate) fn amend(&self, name: &str) -> String {
        std::fs::write(self.f.path(&format!("author/{name}")), name).unwrap();
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--amend", "-m", name]);
        self.git(&["rev-parse", "HEAD"])
    }

    /// Re-dates the last commit's committer date to long after every other commit's.
    pub(crate) fn postdate(&self) {
        run(Command::new("git")
            .env("GIT_COMMITTER_DATE", "4000000000 +0000")
            .args(["-C", &self.f.path("author"), "-c", "user.name=t"])
            .args([
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "--amend",
                "--no-edit",
            ]));
    }

    pub(crate) fn branch(&self, name: &str, from: &str) {
        self.git(&["checkout", "-q", "-B", name, from]);
    }

    pub(crate) fn push(&self, branch: &str) {
        self.git(&["push", "-q", "-f", &self.f.path("origin.git"), branch]);
    }

    /// `feat/parent` with two commits and `child` with one on top, both pushed. Returns the parent's
    /// head.
    pub(crate) fn stacked(&self) -> String {
        self.branch("feat/parent", "main");
        self.commit("p1");
        let parent = self.commit("p2");
        self.push("feat/parent");
        self.branch("child", &parent);
        self.commit("c1");
        self.push("child");
        parent
    }

    /// Puts one commit on main, as a squash merge does.
    pub(crate) fn squash(&self) -> String {
        self.squash_as("squashed")
    }

    pub(crate) fn squash_as(&self, name: &str) -> String {
        self.branch("main", "main");
        let merged = self.commit(name);
        self.push("main");
        merged
    }

    /// Takes a branch off origin, as GitHub does after a merge.
    pub(crate) fn delete(&self, branch: &str) {
        self.git(&[
            "push",
            "-q",
            &self.f.path("origin.git"),
            &format!(":{branch}"),
        ]);
    }

    /// The child's PR 7 on `base`.
    pub(crate) fn child_pr(&self, base: &str) {
        self.f.pr(json!({"number": 7, "base": {"ref": base}}));
    }

    /// The child's PR 7 on `base`, its head branch `child`.
    pub(crate) fn child_on(&self, base: &str) {
        self.f
            .pr(json!({"number": 7, "base": {"ref": base}, "head": {"ref": "child"}}));
    }

    /// GitHub's list of the PRs with `feat/parent` as their head.
    pub(crate) fn parents(&self, prs: &[Value]) {
        self.f
            .pages("pulls?state=all&head=o:feat/parent&per_page=100", &[prs]);
    }

    /// GitHub's list of the PRs whose head is `branch`.
    pub(crate) fn headed(&self, branch: &str, prs: &[Value]) {
        let path = format!("pulls?state=all&head=o:{branch}&per_page=100");
        self.f.pages(&path, &[prs]);
    }

    /// GitHub's list of the PRs `sha` belongs to.
    pub(crate) fn belongs(&self, sha: &str, prs: &[Value]) {
        self.f
            .pages(&format!("commits/{sha}/pulls?per_page=100"), &[prs]);
    }

    /// The pages of one of PR `number`'s two timeline queries.
    pub(crate) fn timeline(&self, query: &str, number: u64, pages: &[&[Value]]) {
        let pages: Vec<Value> = pages
            .iter()
            .map(|nodes| json!({"data": {"repository": {"pullRequest": {"timelineItems": {"nodes": nodes}}}}}))
            .collect();
        let name = format!("graphql_{query}_{number}");
        self.f.serve(&name, &json!(pages));
        self.f
            .serve(&format!("{name}.first"), &json!(pages.get(..1)));
    }

    pub(crate) fn force_pushed(&self, number: u64, before: &[&str]) {
        let nodes: Vec<Value> = before
            .iter()
            .map(|oid| json!({"beforeCommit": {"oid": oid}}))
            .collect();
        self.timeline("ForcePushes", number, &[&nodes]);
    }

    pub(crate) fn fetch(&self) {
        self.f.git(&[
            "fetch",
            "-q",
            "origin",
            "+refs/heads/main:refs/remotes/origin/main",
            "+refs/heads/child:refs/heads/child",
        ]);
        self.f.git(&["checkout", "-q", "child"]);
    }

    pub(crate) fn fetch_forced(&self) {
        self.f.git(&[
            "fetch",
            "-q",
            "origin",
            "+refs/heads/child:refs/heads/child",
        ]);
        self.f.git(&["checkout", "-q", "child"]);
    }

    pub(crate) fn has(&self, sha: &str) -> bool {
        Command::new("git")
            .args(["-C", &self.f.path("repo"), "cat-file", "-e", sha])
            .output()
            .unwrap()
            .status
            .success()
    }

    pub(crate) fn run(&self, args: &[&str]) -> Output {
        self.run_onto("origin/main", args)
    }

    pub(crate) fn run_onto(&self, onto: &str, args: &[&str]) -> Output {
        let mut all = vec!["cut", "--repo", "o/r", "--onto", onto];
        all.extend(args);
        self.f
            .command(&all)
            .current_dir(self.f.path("repo"))
            .output()
            .unwrap()
    }

    pub(crate) fn cut(&self) -> Output {
        self.run(&["--pr", "7"])
    }
}

pub(crate) fn merged(number: u64, head: &str, merge: &str) -> Value {
    json!({"number": number, "head": {"sha": head}, "base": {"ref": "main"},
        "merged_at": "2026-01-01T00:00:00Z", "merge_commit_sha": merge})
}

/// A merged PR as GitHub lists it, with its branch names.
pub(crate) fn merged_pr(number: u64, branch: &str, base: &str, head: &str, merge: &str) -> Value {
    let mut pr = merged(number, head, merge);
    pr["head"]["ref"] = json!(branch);
    pr["base"]["ref"] = json!(base);
    pr
}

pub(crate) fn open_pr(number: u64, branch: &str, head: &str) -> Value {
    json!({"number": number, "state": "open", "head": {"ref": branch, "sha": head},
        "base": {"ref": "main"}, "merged_at": null, "merge_commit_sha": null})
}

pub(crate) fn closed_pr(number: u64, branch: &str, head: &str) -> Value {
    let mut pr = open_pr(number, branch, head);
    pr["state"] = json!("closed");
    pr
}

pub(crate) fn based(mut pr: Value, base: &str) -> Value {
    pr["base"]["ref"] = json!(base);
    pr
}

pub(crate) fn guess(sha: &str) -> String {
    format!("best guess, not verified: {sha}")
}

pub(crate) fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// Exit 0 with `sha` as all of stdout, and these commits listed, in any order.
pub(crate) fn assert_cut(out: &Output, sha: &str, above: &[&str]) {
    let said = stderr(out);
    assert_eq!(out.status.code(), Some(0), "{said}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), format!("{sha}\n"));
    let mut listed: Vec<&str> = said
        .lines()
        .filter_map(|line| line.strip_prefix("  "))
        .map(|line| line.split_once(' ').unwrap().1)
        .collect();
    let mut above = above.to_vec();
    listed.sort_unstable();
    above.sort_unstable();
    assert_eq!(listed, above, "{said}");
}

pub(crate) fn assert_refused(out: &Output, code: i32, why: &str) {
    let said = stderr(out);
    assert_eq!(out.status.code(), Some(code), "{said}");
    assert!(out.stdout.is_empty(), "{out:?}");
    assert!(said.contains(why), "{said}");
}

pub(crate) fn assert_held(s: &Stack, args: &[&str], why: &str, best: &str) {
    let out = s.run(args);
    assert_refused(&out, 3, why);
    assert!(stderr(&out).contains(&guess(best)), "{out:?}");
}

pub(crate) fn assert_no_parent(out: &std::process::Output) {
    assert_refused(out, 3, "no parent PR");
    let said = stderr(out);
    assert!(!said.contains("best guess"), "{said}");
    assert!(!said.contains("#9"), "{said}");
}

/// The stack of a merged parent, ready but for what each test breaks.
pub(crate) fn merged_parent() -> (Stack, String, String) {
    let s = Stack::new();
    let shared = s.stacked();
    let merge = s.squash();
    s.child_pr("feat/parent");
    s.parents(&[merged(6, &shared, &merge)]);
    s.fetch();
    (s, shared, merge)
}

/// An open parent rewritten under the child: the child moves from the old head onto the new one.
pub(crate) fn rewritten_open_parent() -> (Stack, String) {
    let s = Stack::new();
    let shared = s.stacked();
    s.branch("feat/parent", &shared);
    let after = s.amend("p2-amended");
    s.push("feat/parent");
    s.child_pr("feat/parent");
    s.parents(&[open_pr(6, "feat/parent", &after)]);
    s.force_pushed(6, &[&shared]);
    s.fetch();
    s.f.git(&[
        "fetch",
        "-q",
        "origin",
        "+refs/heads/feat/parent:refs/remotes/origin/feat/parent",
    ]);
    (s, shared)
}

/// main <- feat/parent(p1 p2) <- feat/mid(m1) <- child(c1), the child's PR on feat/mid.
pub(crate) fn three() -> (Stack, String, String) {
    let s = Stack::new();
    let first = s.stacked();
    s.branch("feat/mid", &first);
    let mid = s.commit("m1");
    s.push("feat/mid");
    s.branch("child", &mid);
    s.commit("c1");
    s.push("child");
    s.child_pr("feat/mid");
    (s, first, mid)
}

/// `three` with the bottom PR 6 squash-merged.
pub(crate) fn bottom_merged() -> (Stack, String, String) {
    let (s, first, mid) = three();
    let merge = s.squash();
    s.parents(&[merged_pr(6, "feat/parent", "main", &first, &merge)]);
    (s, first, mid)
}

/// `child` with PR 9 merged into it, found by its commits, on PR 6 as it was before any rewrite.
/// Returns PR 6's head and the child's tip.
pub(crate) fn with_a_merged_sub_pr() -> (Stack, String, String) {
    let s = Stack::new();
    let shared = s.stacked();
    s.branch("sub", "child");
    let sub = s.commit("sub1");
    s.branch("child", "child");
    s.git(&["merge", "-q", "--no-ff", "-m", "merge-sub", "sub"]);
    s.push("child");
    let into = s.git(&["rev-parse", "HEAD"]);
    s.child_pr("main");
    let sub_pr = merged_pr(9, "sub", "child", &sub, &into);
    s.belongs(&sub, std::slice::from_ref(&sub_pr));
    s.belongs(&into, &[sub_pr]);
    (s, shared, into)
}

/// `child` gained a commit after PR 9's branch `top` left it, and PR 6 under both has merged.
pub(crate) fn grown_under_a_stacked_pr() -> (Stack, String, String, String) {
    let s = Stack::new();
    let shared = s.stacked();
    let own = s.git(&["rev-parse", "child"]);
    s.branch("top", "child");
    let top = s.commit("t1");
    s.push("top");
    s.branch("child", &own);
    s.commit("c2");
    s.push("child");
    let merge = s.squash();
    s.child_on("main");
    s.fetch();
    s.f.git(&["fetch", "-q", "origin", "top"]);
    s.belongs(
        &shared,
        &[merged_pr(6, "feat/parent", "main", &shared, &merge)],
    );
    (s, shared, own, top)
}
