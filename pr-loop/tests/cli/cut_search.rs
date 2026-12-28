//! `cut`'s search by commit, and what stderr says about the parents it may not have found.

use crate::cut_stack::{
    assert_cut, assert_no_parent, assert_refused, based, closed_pr, grown_under_a_stacked_pr,
    guess, merged, merged_parent, merged_pr, open_pr, stderr, three, with_a_merged_sub_pr, Stack,
};
use serde_json::json;

/// A release from main, then a child opened straight on main over the merged PR 6, which only the
/// commits' own PRs name.
fn child_on_a_released_base() -> (Stack, String, String) {
    let s = Stack::new();
    let released = s.squash_as("released");
    let shared = s.stacked();
    let merge = s.squash();
    s.child_pr("main");
    s.fetch();
    s.belongs(
        &shared,
        &[merged_pr(6, "feat/parent", "main", &shared, &merge)],
    );
    (s, shared, released)
}

#[test]
fn an_open_pr_from_the_new_base_does_not_hide_the_commits_own_prs() {
    let (s, shared, released) = child_on_a_released_base();
    s.headed("main", &[based(open_pr(4, "main", &released), "prod")]);

    assert_cut(&s.cut(), &shared, &["c1"]);
}

#[test]
fn what_is_under_a_pr_from_the_new_base_does_not_hide_them_either() {
    let (s, shared, released) = child_on_a_released_base();
    s.headed("main", &[based(open_pr(4, "main", &released), "prod")]);
    s.headed(
        "prod",
        &[merged_pr(5, "prod", "main", &released, &released)],
    );

    assert_cut(&s.cut(), &shared, &["c1"]);
}

/// A release from main whose merge commit came back to main.
#[test]
fn a_merged_pr_from_the_new_base_does_not_hide_the_commits_own_prs() {
    let s = Stack::new();
    let released = s.git(&["rev-parse", "main"]);
    s.branch("prod", "main");
    s.commit("hotfix");
    s.git(&["merge", "-q", "--no-ff", "-m", "release", &released]);
    let release = s.git(&["rev-parse", "HEAD"]);
    s.branch("main", "main");
    s.git(&["merge", "-q", "--no-ff", "-m", "back-merge", "prod"]);
    s.push("main");
    let shared = s.stacked();
    let merge = s.squash();
    s.child_pr("main");
    s.fetch();
    s.headed("main", &[merged_pr(3, "main", "prod", &released, &release)]);
    s.belongs(
        &shared,
        &[merged_pr(6, "feat/parent", "main", &shared, &merge)],
    );

    assert_cut(&s.cut(), &shared, &["c1"]);
}

#[test]
fn with_no_parent_from_the_bases_the_commits_own_prs_are_tried() {
    let s = Stack::new();
    let shared = s.stacked();
    let merge = s.squash();
    s.delete("feat/parent");
    s.child_pr("main");
    s.fetch();
    let parent = merged_pr(6, "feat/parent", "main", &shared, &merge);
    s.belongs(&shared, &[parent, json!({"number": 7})]);

    assert_cut(&s.cut(), &shared, &["c1"]);
}

#[test]
fn parents_found_only_by_commit_say_that_a_rewritten_one_may_be_missing() {
    let s = Stack::new();
    let shared = s.stacked();
    let merge = s.squash();
    s.child_pr("main");
    s.fetch();
    let parent = merged_pr(6, "feat/parent", "main", &shared, &merge);
    s.belongs(&shared, std::slice::from_ref(&parent));
    s.f.serve("repos_o_r_pulls_6", &parent);
    let said = "--parent <that PR> settles it";

    let out = s.cut();
    assert_cut(&out, &shared, &["c1"]);
    assert!(stderr(&out).contains(said), "{out:?}");

    let out = s.run(&["--pr", "7", "--parent", "6"]);
    assert_cut(&out, &shared, &["c1"]);
    assert!(!stderr(&out).contains(said), "{out:?}");

    s.child_pr("feat/parent");
    s.parents(&[parent]);
    let out = s.cut();
    assert_cut(&out, &shared, &["c1"]);
    assert!(!stderr(&out).contains(said), "{out:?}");
}

#[test]
fn a_parent_found_by_commit_has_its_own_parent_found_by_base() {
    let (s, first, mid) = three();
    s.branch("feat/parent", &first);
    s.git(&["merge", "-q", "--squash", &mid]);
    s.git(&["commit", "-qm", "mid-squashed"]);
    let into = s.git(&["rev-parse", "HEAD"]);
    s.push("feat/parent");
    let merge = s.squash();
    s.child_pr("main");
    s.belongs(
        &mid,
        &[merged_pr(8, "feat/mid", "feat/parent", &mid, &into)],
    );
    s.parents(&[merged_pr(6, "feat/parent", "main", &into, &merge)]);
    s.fetch();

    assert_cut(&s.cut(), &mid, &["c1"]);
}

/// A commit the clone has and GitHub doesn't, on top of the child.
fn unpushed(s: &Stack) {
    s.f.git(&["commit", "-q", "--allow-empty", "-m", "local"]);
}

#[test]
fn an_unpushed_commit_has_no_prs_and_the_others_are_still_asked_about() {
    let (s, shared, _) = child_on_a_released_base();
    unpushed(&s);

    assert_cut(&s.cut(), &shared, &["c1", "local"]);
}

#[test]
fn any_other_failure_of_the_search_by_commit_exits_1() {
    let (s, shared, _) = child_on_a_released_base();
    let path = format!("repos_o_r_commits_{shared}_pulls?per_page=100.fail");
    std::fs::write(s.f.path(&path), "gh: Validation Failed (HTTP 422)").unwrap();

    assert_refused(&s.cut(), 1, "Validation Failed");
}

/// GitHub links the parent's old commits to no PR, and the release PR counts.
#[test]
fn a_release_pr_does_not_silence_that_a_rewritten_parent_may_be_missing() {
    let s = Stack::new();
    let shared = s.stacked();
    s.squash_as("moved");
    s.branch("feat/parent", &shared);
    s.git(&["rebase", "-q", "main"]);
    let after = s.git(&["rev-parse", "HEAD"]);
    s.push("feat/parent");
    let merge = s.squash();
    s.child_pr("main");
    s.fetch();
    s.headed("main", &[based(open_pr(4, "main", &merge), "prod")]);
    s.f.serve(
        "repos_o_r_pulls_6",
        &merged_pr(6, "feat/parent", "main", &after, &merge),
    );
    s.force_pushed(6, &[&shared]);
    let said = "--parent <that PR> settles it";

    let out = s.cut();
    let base = s.git(&["rev-parse", &format!("{shared}~2")]);
    assert_cut(&out, &base, &["p1", "p2", "c1"]);
    assert!(stderr(&out).contains(said), "{out:?}");

    let out = s.run(&["--pr", "7", "--parent", "6"]);
    assert_cut(&out, &shared, &["c1"]);
    assert!(!stderr(&out).contains(said), "{out:?}");
}

#[test]
fn a_pr_merged_into_the_branch_is_neither_listed_nor_guessed_as_a_parent() {
    let (s, _, _) = with_a_merged_sub_pr();
    s.squash();
    s.fetch();

    assert_no_parent(&s.cut());
}

#[test]
fn an_open_pr_on_an_older_head_of_this_branch_is_not_guessed_as_a_parent() {
    let (s, shared, own, top) = grown_under_a_stacked_pr();
    // As after a rewrite of the parent, GitHub links its old commits to no PR.
    s.belongs(&shared, &[]);
    s.belongs(&own, &[based(open_pr(9, "top", &top), "child")]);

    assert_no_parent(&s.cut());
}

#[test]
fn the_parents_listed_and_guessed_leave_out_the_branchs_own_prs() {
    let (s, shared, _) = with_a_merged_sub_pr();
    s.fetch();
    let mut closed = closed_pr(6, "feat/parent", &shared);
    closed["base"]["ref"] = json!("main");
    s.belongs(&shared, &[closed]);

    let out = s.cut();
    assert_refused(&out, 3, "none of the parents (#6)");
    assert!(stderr(&out).contains(&guess(&shared)), "{out:?}");
}

#[test]
fn a_lost_head_is_guessed_without_the_branchs_own_prs() {
    let (s, shared, _) = with_a_merged_sub_pr();
    let merge = s.squash();
    s.fetch();
    s.belongs(
        &shared,
        &[merged_pr(6, "feat/parent", "main", &shared, &merge)],
    );
    s.force_pushed(6, &[&"1".repeat(40)]);

    let out = s.cut();
    assert_refused(&out, 3, "GitHub no longer has");
    assert!(stderr(&out).contains(&guess(&shared)), "{out:?}");
}

const HINT: &str = "if this branch was built on another PR, --parent <that PR> settles it; \
                    if it was never stacked, an ordinary rebase does";

#[test]
fn no_parent_pr_says_that_naming_one_or_an_ordinary_rebase_settles_it() {
    let s = Stack::new();
    s.branch("child", "main");
    s.commit("c1");
    s.push("child");
    s.squash();
    s.child_pr("main");
    s.fetch();

    let out = s.cut();
    assert_refused(&out, 3, "no parent PR");
    assert!(stderr(&out).contains(HINT), "{out:?}");
    assert!(
        stderr(&out).contains("or holds one of its commits"),
        "{out:?}"
    );
}

#[test]
fn uncounted_parents_found_by_commit_say_that_one_may_be_missing() {
    let (s, shared, _) = with_a_merged_sub_pr();
    s.fetch();
    let closed = closed_pr(6, "feat/parent", &shared);
    s.belongs(&shared, std::slice::from_ref(&closed));
    s.f.serve("repos_o_r_pulls_6", &closed);

    let out = s.cut();
    assert_refused(&out, 3, "none of the parents");
    assert!(stderr(&out).contains(HINT), "{out:?}");

    let out = s.run(&["--pr", "7", "--parent", "6"]);
    assert_refused(&out, 3, "none of the parents");
    assert!(!stderr(&out).contains("--parent <that PR>"), "{out:?}");
}

/// PR 7 was once based on `sub`, whose PR 9 was merged into PR 7's branch: the bases give only that,
/// so the commits' PRs are never asked for.
#[test]
fn no_parent_pr_does_not_claim_a_search_by_commit_that_did_not_run() {
    let (s, shared, _) = with_a_merged_sub_pr();
    s.child_on("main");
    s.timeline("BaseChanges", 7, &[&[json!({"oldBase": "sub"})]]);
    let sub = s.git(&["rev-parse", "sub"]);
    let into = s.git(&["rev-parse", "child"]);
    s.headed("sub", &[merged_pr(9, "sub", "child", &sub, &into)]);
    s.squash();
    s.fetch();
    let parent = merged_pr(6, "feat/parent", "main", &shared, &into);
    s.belongs(&shared, &[parent]);

    let out = s.cut();
    assert_no_parent(&out);
    let said = stderr(&out);
    assert!(said.contains("are this branch's own work"), "{said}");
    assert!(!said.contains("holds one of its commits"), "{said}");
    assert!(said.contains(HINT), "{said}");
}

#[test]
fn a_named_parent_merged_into_the_branch_is_still_listed() {
    let (s, _, into) = with_a_merged_sub_pr();
    s.child_on("main");
    s.fetch();
    let sub = s.git(&["rev-parse", "sub"]);
    s.f.serve(
        "repos_o_r_pulls_9",
        &merged_pr(9, "sub", "child", &sub, &into),
    );

    let out = s.run(&["--pr", "7", "--parent", "9"]);
    assert_refused(&out, 3, "none of the parents (#9)");
}

const MISSING: &str = "a parent rewritten since may be missing";

/// PR 7 was on PR 5, which landed and left it on main; it was then rebuilt on PR 6 with no base
/// change, and PR 6 landed.
#[test]
fn a_landed_earlier_base_does_not_hide_the_real_parent() {
    let s = Stack::new();
    s.branch("feat/old", "main");
    let old = s.commit("a1");
    s.push("feat/old");
    let old_merge = s.squash_as("old-squashed");
    let shared = s.stacked();
    let merge = s.squash();
    s.child_pr("main");
    s.timeline("BaseChanges", 7, &[&[json!({"oldBase": "feat/old"})]]);
    s.headed(
        "feat/old",
        &[merged_pr(5, "feat/old", "main", &old, &old_merge)],
    );
    s.fetch();
    s.belongs(
        &shared,
        &[merged_pr(6, "feat/parent", "main", &shared, &merge)],
    );

    let out = s.cut();
    assert_cut(&out, &shared, &["c1"]);
    assert!(stderr(&out).contains(MISSING), "{out:?}");
}

#[test]
fn a_cut_in_no_parents_head_says_one_may_be_missing_when_the_commits_give_none() {
    let s = Stack::new();
    let shared = s.stacked();
    let merge = s.squash();
    s.branch("child", "child");
    s.git(&["rebase", "-q", "--onto", "main", &shared]);
    s.push("child");
    s.child_pr("main");
    s.timeline("BaseChanges", 7, &[&[json!({"oldBase": "feat/parent"})]]);
    s.parents(&[merged(6, &shared, &merge)]);
    s.fetch();

    let out = s.cut();
    assert_cut(&out, &merge, &["c1"]);
    assert!(stderr(&out).contains(MISSING), "{out:?}");
}

#[test]
fn a_cut_in_a_counted_parents_head_asks_only_the_lowest_commit_above_for_its_prs() {
    let (s, shared, _) = merged_parent();
    s.branch("child", "child");
    let top = s.commit("c2");
    s.push("child");
    s.f.git(&["fetch", "-q", "origin", "child"]);
    s.f.git(&["merge", "-q", "--ff-only", "FETCH_HEAD"]);
    let path = format!("repos_o_r_commits_{top}_pulls?per_page=100.fail");
    std::fs::write(s.f.path(&path), "gh: HTTP 502").unwrap();

    let out = s.cut();
    assert_cut(&out, &shared, &["c1", "c2"]);
    assert!(!stderr(&out).contains(MISSING), "{out:?}");
}

/// An unstacked branch on main that merged `prod` in, where a release PR from main had landed.
#[test]
fn a_release_pr_from_the_new_base_is_not_listed_as_a_parent() {
    let s = Stack::new();
    let released = s.git(&["rev-parse", "main"]);
    s.branch("prod", "main");
    s.commit("hotfix");
    s.git(&["merge", "-q", "--no-ff", "-m", "release", &released]);
    let release = s.git(&["rev-parse", "HEAD"]);
    s.push("prod");
    s.branch("child", "main");
    s.commit("c1");
    s.git(&["merge", "-q", "--no-ff", "-m", "update", "prod"]);
    s.push("child");
    s.child_pr("main");
    s.fetch();
    let pr = merged_pr(3, "main", "prod", &released, &release);
    s.headed("main", std::slice::from_ref(&pr));
    s.belongs(&release, &[pr]);

    let out = s.cut();
    assert_refused(&out, 3, "no parent PR");
    assert!(!stderr(&out).contains("#3"), "{out:?}");
}

#[test]
fn no_parent_pr_after_a_sync_from_the_new_base_does_not_deny_its_branch() {
    let s = Stack::new();
    let main = s.git(&["rev-parse", "main"]);
    s.branch("child", "main");
    s.commit("c1");
    s.push("child");
    s.squash();
    s.branch("child", "child");
    s.git(&["merge", "-q", "--no-ff", "-m", "sync", "main"]);
    let into = s.git(&["rev-parse", "HEAD"]);
    s.push("child");
    s.child_on("main");
    s.fetch();
    s.headed("main", &[merged_pr(11, "main", "child", &main, &into)]);

    let out = s.cut();
    assert_refused(&out, 3, "no parent PR");
    let said =
        "no PR this branch could be built on has the branch of this PR's base, or of one it \
                had before, or holds one of its commits";
    assert!(stderr(&out).contains(said), "{out:?}");
}
