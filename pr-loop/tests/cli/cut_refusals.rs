//! `cut`'s reasons to stop: what it can't tell from one place to cut, and what fails.

use crate::cut_stack::{
    assert_cut, assert_held, assert_refused, guess, merged, merged_parent, merged_pr, stderr, Stack,
};
use serde_json::json;

#[test]
fn an_old_head_github_no_longer_has_is_cant_tell() {
    let (s, shared, _) = merged_parent();
    let gone = "1".repeat(40);
    s.force_pushed(6, &[&gone]);

    let out = s.cut();
    assert_refused(&out, 3, "GitHub no longer has");
    assert!(stderr(&out).contains(&guess(&shared)), "{out:?}");
}

#[test]
fn a_force_push_without_its_old_head_is_cant_tell() {
    let (s, shared, _) = merged_parent();
    s.timeline("ForcePushes", 6, &[&[json!({"beforeCommit": null})]]);

    let out = s.cut();
    assert_refused(&out, 3, "does not record");
    assert!(stderr(&out).contains(&guess(&shared)), "{out:?}");
}

#[test]
fn a_failed_fetch_exits_1() {
    let (s, _, _) = merged_parent();
    s.force_pushed(6, &[&"1".repeat(40)]);
    s.f.git(&["remote", "set-url", "origin", &s.f.path("nowhere")]);

    let out = s.cut();
    assert_refused(&out, 1, "fetch");
    assert!(!stderr(&out).contains("best guess"), "{out:?}");
}

#[test]
fn a_failed_request_exits_1() {
    let (s, _, _) = merged_parent();
    std::fs::write(s.f.path("down"), "").unwrap();

    assert_refused(&s.cut(), 1, "HTTP 502");
}

#[test]
fn bad_arguments_exit_1() {
    let (s, _, _) = merged_parent();

    assert_refused(&s.run(&[]), 1, "--pr or --parent is required");
    assert_refused(&s.run(&["--pr", "x"]), 1, "--pr is not a number");
    assert_refused(
        &s.run(&["--pr", "7", "--parent", "7"]),
        1,
        "--parent is the PR itself",
    );
    assert_refused(&s.run(&["--pr", "7", "--head", "no-such"]), 1, "no-such");
}

#[test]
fn a_branch_with_nothing_of_its_own_is_cant_tell() {
    let (s, shared, _) = merged_parent();

    assert_refused(
        &s.run(&["--pr", "7", "--head", &shared]),
        3,
        "no commits of its own",
    );
}

#[test]
fn two_places_to_cut_are_cant_tell() {
    let (s, shared, merge) = merged_parent();
    s.f.git(&["merge", "-q", "--no-ff", "-m", "merge-main", "origin/main"]);

    let out = s.cut();
    assert_refused(&out, 3, &shared);
    assert!(stderr(&out).contains(&merge), "{out:?}");
    assert!(stderr(&out).contains(&guess(&shared)), "{out:?}");
}

/// The second parent commit was amended before its first push, so GitHub never saw the child's copy.
#[test]
fn a_commit_above_the_cut_that_matches_a_parents_is_cant_tell() {
    let s = Stack::new();
    let unpushed = s.stacked();
    s.branch("feat/parent", &unpushed);
    let pushed = s.amend("p2-amended");
    s.push("feat/parent");
    let merge = s.squash();
    s.child_pr("feat/parent");
    s.parents(&[merged_pr(6, "feat/parent", "main", &pushed, &merge)]);
    s.fetch();

    let out = s.cut();
    assert_refused(&out, 3, "matches one of a parent's");
    assert!(stderr(&out).contains(&guess(&unpushed)), "{out:?}");

    // The same change under another date: only the patch gives it away.
    s.branch("child", &format!("{unpushed}~1"));
    let copy = s.commit("p3");
    s.commit("c1");
    s.push("child");
    s.branch("feat/parent", &pushed);
    let later = s.commit("p3");
    s.push("feat/parent");
    s.parents(&[merged_pr(6, "feat/parent", "main", &later, &merge)]);
    s.f.git(&["checkout", "-q", "--detach"]);
    s.fetch_forced();

    let out = s.cut();
    assert_refused(&out, 3, "matches one of a parent's");
    assert!(stderr(&out).contains(&guess(&copy)), "{out:?}");
}

#[test]
fn a_copy_of_what_only_an_older_head_of_the_parent_has_is_cant_tell() {
    let s = Stack::new();
    let shared = s.stacked();
    s.branch("feat/parent", &shared);
    let dropped = s.commit("p3");
    s.push("feat/parent");
    s.branch("child", &shared);
    s.commit("c0");
    s.git(&["cherry-pick", &dropped]);
    s.commit("c1");
    s.push("child");
    s.branch("feat/parent", &shared);
    s.push("feat/parent");
    let merge = s.squash();
    s.child_pr("feat/parent");
    s.parents(&[merged_pr(6, "feat/parent", "main", &shared, &merge)]);
    s.force_pushed(6, &[&dropped]);
    s.fetch();

    assert_refused(&s.cut(), 3, "matches one of a parent's");
}

#[test]
fn commits_above_the_cut_on_the_parents_branch_are_cant_tell() {
    let s = Stack::new();
    let shared = s.stacked();
    let merge = s.squash();
    s.branch("feat/parent", &shared);
    let after_merge = s.commit("p3");
    s.push("feat/parent");
    s.branch("child", &after_merge);
    s.commit("c1");
    s.push("child");
    s.child_pr("feat/parent");
    s.parents(&[merged_pr(6, "feat/parent", "main", &shared, &merge)]);
    s.fetch();

    let out = s.cut();
    assert_refused(&out, 3, "are also on feat/parent");
    assert!(stderr(&out).contains(&guess(&shared)), "{out:?}");
}

/// The parent dropped a commit the child sits on: it may be the child's own, pushed there by mistake.
#[test]
fn a_dropped_commit_below_a_cut_from_an_old_head_is_cant_tell() {
    let s = Stack::new();
    let shared = s.stacked();
    s.branch("feat/parent", &shared);
    let dropped = s.commit("mine");
    s.push("feat/parent");
    s.branch("child", &dropped);
    s.commit("c1");
    s.push("child");
    s.branch("feat/parent", &shared);
    s.push("feat/parent");
    let merge = s.squash();
    s.child_pr("feat/parent");
    s.parents(&[merged_pr(6, "feat/parent", "main", &shared, &merge)]);
    s.force_pushed(6, &[&dropped]);
    s.fetch();

    let out = s.cut();
    assert_refused(&out, 3, "may be the branch's own");
    assert!(stderr(&out).contains(&guess(&dropped)), "{out:?}");
}

#[test]
fn an_origin_that_is_another_repo_exits_1() {
    let (s, _, _) = merged_parent();
    s.f.git(&[
        "remote",
        "set-url",
        "origin",
        "https://github.com/someone/fork.git",
    ]);
    s.force_pushed(6, &[&"1".repeat(40)]);

    assert_refused(&s.cut(), 1, "is not o/r");
}

#[test]
fn an_origin_is_the_repo_by_its_whole_name() {
    let (s, _, _) = merged_parent();
    std::fs::write(s.f.path("down"), "").unwrap();
    let said = |url: &str| {
        s.f.git(&["remote", "set-url", "origin", url]);
        stderr(&s.cut())
    };

    for url in [
        "https://github.com/o/r",
        "https://github.com/o/r.git",
        "https://github.com/O/R/",
        "https://github.com/o/r.git/",
        "git@github.com:o/r",
        "git@github.com:o/r.git",
        "ssh://git@github.com/o/r.git",
    ] {
        assert!(said(url).contains("HTTP 502"), "{url}: {}", said(url));
    }
    for url in [
        "https://github.com/foo/r.git",
        "git@github.com:foo/r",
        "https://github.com/o/rr",
    ] {
        assert!(said(url).contains("is not o/r"), "{url}: {}", said(url));
    }
}

#[test]
fn a_parents_branch_tip_that_cannot_be_fetched_is_cant_tell() {
    let (s, shared, merge) = merged_parent();
    s.parents(&[merged_pr(6, "feat/parent", "main", &shared, &merge)]);
    let origin = s.f.path("origin.git/refs/heads/feat/parent");
    std::fs::write(origin, format!("{}\n", "1".repeat(40))).unwrap();

    assert_refused(&s.cut(), 3, "the tip of a parent's branch");
}

/// A fork's PR whose branch is named like the parent's is not that branch used again.
#[test]
fn a_forks_branch_name_does_not_skip_the_parents_branch_of_that_name() {
    let s = Stack::new();
    let shared = s.stacked();
    let merge = s.squash();
    s.branch("feat/parent", &shared);
    let after_merge = s.commit("p3");
    s.push("feat/parent");
    s.branch("child", &after_merge);
    s.commit("c1");
    s.push("child");
    s.f.pr(json!({"number": 7, "base": {"ref": "feat/parent"},
        "head": {"ref": "feat/parent", "repo": {"full_name": "someone/r"}}}));
    s.parents(&[merged_pr(6, "feat/parent", "main", &shared, &merge)]);
    s.fetch();

    assert_held(&s, &["--pr", "7"], "are also on feat/parent", &shared);
}

/// The child picked up a commit of main that the parent was then rebased onto.
#[test]
fn a_copy_of_what_the_base_already_had_is_not_the_parents() {
    let s = Stack::new();
    let shared = s.stacked();
    let fix = s.squash_as("fix");
    s.branch("child", "child");
    s.git(&["cherry-pick", &fix]);
    s.push("child");
    s.branch("feat/parent", &shared);
    s.git(&["rebase", "-q", "main"]);
    let after = s.git(&["rev-parse", "HEAD"]);
    s.push("feat/parent");
    let merge = s.squash();
    s.child_pr("feat/parent");
    s.parents(&[merged(6, &after, &merge)]);
    s.force_pushed(6, &[&shared]);
    s.fetch();

    assert_cut(&s.cut(), &shared, &["c1", "fix"]);
}

/// Stacks a child on `old`, then has the parent end at `last` and merge.
fn child_on_an_old_head(s: &Stack, old: &str, last: &str) {
    s.branch("child", old);
    s.commit("c1");
    s.push("child");
    s.branch("feat/parent", last);
    s.push("feat/parent");
    let merge = s.squash();
    s.child_pr("feat/parent");
    s.parents(&[merged(6, last, &merge)]);
    s.force_pushed(6, &[old]);
    s.fetch();
}

#[test]
fn what_the_new_base_has_is_not_lost_below_the_cut() {
    let s = Stack::new();
    let last = s.stacked();
    s.squash_as("moved");
    s.branch("feat/parent", &last);
    s.git(&["merge", "-q", "--no-ff", "-m", "merge-main", "main"]);
    let old = s.git(&["rev-parse", "HEAD"]);
    s.push("feat/parent");
    child_on_an_old_head(&s, &old, &last);

    assert_cut(&s.cut(), &old, &["c1"]);
}

#[test]
fn a_merge_below_the_cut_is_not_a_lost_commit() {
    let s = Stack::new();
    let shared = s.stacked();
    s.branch("side", &shared);
    let side = s.commit("s1");
    s.branch("feat/parent", &shared);
    s.git(&["merge", "-q", "--no-ff", "-m", "merge-side", "side"]);
    let old = s.git(&["rev-parse", "HEAD"]);
    s.push("feat/parent");
    s.branch("linear", &shared);
    s.git(&["cherry-pick", &side]);
    let last = s.git(&["rev-parse", "HEAD"]);
    child_on_an_old_head(&s, &old, &last);

    assert_cut(&s.cut(), &old, &["c1"]);
}

#[test]
fn a_commit_below_the_cut_that_kept_only_its_patch_is_not_lost() {
    let s = Stack::new();
    let old = s.stacked();
    s.branch("feat/parent", &old);
    s.git(&["commit", "-q", "--amend", "--no-edit", "--reset-author"]);
    let last = s.git(&["rev-parse", "HEAD"]);
    child_on_an_old_head(&s, &old, &last);

    assert_cut(&s.cut(), &old, &["c1"]);
}

#[test]
fn signatures_shown_by_the_users_config_are_not_read_as_commits() {
    let s = Stack::new();
    let gpg = s.f.path("gpg");
    std::fs::write(
        &gpg,
        "#!/bin/sh\ncat >/dev/null 2>&1\necho '[GNUPG:] SIG_CREATED ' >&2\necho 'gpg: Good signature' >&2\n\
         printf -- '-----BEGIN PGP SIGNATURE-----\\nx\\n-----END PGP SIGNATURE-----\\n'\n",
    )
    .unwrap();
    std::fs::set_permissions(&gpg, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    s.git(&["config", "gpg.program", &gpg]);
    s.git(&["config", "commit.gpgsign", "true"]);
    let shared = s.stacked();
    s.branch("feat/parent", &shared);
    let last = s.commit("p3");
    s.push("feat/parent");
    let merge = s.squash();
    s.child_pr("feat/parent");
    s.parents(&[merged(6, &last, &merge)]);
    s.fetch();
    s.f.git(&["config", "gpg.program", &gpg]);
    s.f.git(&["config", "log.showSignature", "true"]);
    assert!(s.f.git(&["log", "-1", "--format=%H"]).contains("gpg:"));

    let out = s.cut();
    assert_cut(&out, &shared, &["c1"]);
    assert!(!stderr(&out).contains("gpg:"), "{out:?}");
}
