//! `cut` with PRs that were merged into the branch, or into one that was.

use crate::cut_stack::{
    assert_cut, assert_no_parent, assert_refused, based, closed_pr, merged_parent, merged_pr, Stack,
};
use serde_json::json;

/// The child on a merged parent, plus a PR 9 merged into the child's branch, found by its commits.
fn sub_pr(how: &str) -> (Stack, String, Vec<&'static str>) {
    let s = Stack::new();
    let shared = s.stacked();
    s.branch("sub", "child");
    let sub = s.commit("sub1");
    s.branch("child", "child");
    let above = match how {
        "merge" => {
            s.git(&["merge", "-q", "--no-ff", "-m", "merge-sub", "sub"]);
            vec!["c1", "sub1", "merge-sub"]
        }
        "squash" => {
            s.git(&["merge", "-q", "--squash", "sub"]);
            s.git(&["commit", "-qm", "sub-squashed"]);
            vec!["c1", "sub-squashed"]
        }
        _ => {
            s.commit("c2");
            s.git(&["cherry-pick", &sub]);
            vec!["c1", "c2", "sub1"]
        }
    };
    let into = s.git(&["rev-parse", "HEAD"]);
    s.push("child");
    let merge = s.squash();
    s.child_pr("main");
    s.fetch();
    s.belongs(
        &shared,
        &[merged_pr(6, "feat/parent", "main", &shared, &merge)],
    );
    let sub_pr = merged_pr(9, "sub", "child", &sub, &into);
    s.belongs(&sub, std::slice::from_ref(&sub_pr));
    s.belongs(&into, &[sub_pr]);
    (s, shared, above)
}

#[test]
fn a_pr_merged_into_the_branch_and_found_by_its_commits_is_the_branchs_work() {
    for how in ["merge", "squash", "rebase"] {
        let (s, shared, above) = sub_pr(how);
        assert_cut(&s.cut(), &shared, &above);
    }
}

/// PR 9 was merged into `child` by a merge commit, which a rebase then flattened away: only its
/// base says it is the branch's work. With `linked`, the child also has the merged parent PR 6.
fn linearised_sub_pr(linked: bool) -> (Stack, String) {
    let s = Stack::new();
    let shared = s.stacked();
    let own = s.git(&["rev-parse", "child"]);
    s.branch("sub", "child");
    let sub = s.commit("sub1");
    s.branch("child", "child");
    s.git(&["merge", "-q", "--no-ff", "-m", "merge-sub", "sub"]);
    let into = s.git(&["rev-parse", "HEAD"]);
    s.commit("c2");
    s.git(&["rebase", "-q", &own]);
    s.push("child");
    let merge = s.squash();
    if linked {
        s.child_on("feat/parent");
        s.parents(&[merged_pr(6, "feat/parent", "main", &shared, &merge)]);
    } else {
        s.child_on("main");
    }
    s.fetch();
    s.belongs(&sub, &[merged_pr(9, "sub", "child", &sub, &into)]);
    (s, shared)
}

#[test]
fn a_pr_based_on_this_branch_is_its_work_though_its_merge_commit_is_gone() {
    let (s, _) = linearised_sub_pr(false);
    assert_no_parent(&s.cut());

    let (s, shared) = linearised_sub_pr(true);
    assert_cut(&s.cut(), &shared, &["c1", "sub1", "c2"]);
}

/// PR 10 was merged into `sub`, `sub` by PR 9 into the branch, and a rebase then flattened both
/// merges. With `second` not merged, `sub` reached the branch by hand. Returns the parent's head.
fn linearised_sub_sub_pr(second: bool) -> (Stack, String) {
    let s = Stack::new();
    let shared = s.stacked();
    let own = s.git(&["rev-parse", "child"]);
    s.branch("sub", "child");
    let sub = s.commit("sub1");
    s.branch("subsub", "sub");
    let subsub = s.commit("ss1");
    s.branch("sub", "sub");
    s.git(&["merge", "-q", "--no-ff", "-m", "merge-subsub", "subsub"]);
    let into_sub = s.git(&["rev-parse", "HEAD"]);
    s.branch("child", "child");
    s.git(&["merge", "-q", "--no-ff", "-m", "merge-sub", "sub"]);
    let into = s.git(&["rev-parse", "HEAD"]);
    s.commit("c2");
    s.git(&["rebase", "-q", &own]);
    s.push("child");
    let merge = s.squash();
    s.child_on("main");
    s.fetch();
    let upper = if second {
        merged_pr(9, "sub", "child", &into_sub, &into)
    } else {
        based(closed_pr(9, "sub", &into_sub), "child")
    };
    let lower = merged_pr(10, "subsub", "sub", &subsub, &into_sub);
    s.belongs(&sub, std::slice::from_ref(&upper));
    s.belongs(&subsub, &[lower, upper]);
    s.belongs(
        &shared,
        &[merged_pr(6, "feat/parent", "main", &shared, &merge)],
    );
    (s, shared)
}

#[test]
fn a_sub_pr_of_a_sub_pr_is_the_branchs_work_though_both_merge_commits_are_gone() {
    let (s, shared) = linearised_sub_sub_pr(true);

    assert_cut(&s.cut(), &shared, &["c1", "sub1", "ss1", "c2"]);
}

#[test]
fn a_merge_into_a_branch_whose_pr_was_not_merged_is_not_the_branchs_work() {
    let (s, _) = linearised_sub_sub_pr(false);

    assert_refused(&s.cut(), 3, "also #10's");
}

/// PR 10, named as the parent, was merged into `develop`, whose PR 11 was merged into the branch: a
/// sync, which puts none of what was merged into `develop` on this branch.
#[test]
fn a_chain_of_merges_does_not_run_through_a_branch_under_this_one() {
    let (s, _, _) = merged_parent();
    let own = s.git(&["rev-parse", "child"]);
    let main = s.git(&["rev-parse", "main"]);
    let gone = "1".repeat(40);
    s.child_on("feat/parent");
    s.timeline("BaseChanges", 7, &[&[json!({"oldBase": "develop"})]]);
    s.f.serve(
        "repos_o_r_pulls_10",
        &merged_pr(10, "feat/other", "develop", &own, &gone),
    );
    s.headed(
        "develop",
        &[merged_pr(11, "develop", "child", &main, &gone)],
    );

    assert_refused(&s.run(&["--pr", "7", "--parent", "10"]), 3, "also #10's");
}

/// The same through a sync from the new base, which is under no base of a child on `develop`.
#[test]
fn a_chain_of_merges_does_not_run_through_the_new_base() {
    let s = Stack::new();
    let shared = s.stacked();
    let own = s.git(&["rev-parse", "child"]);
    let merge = s.squash();
    s.child_on("develop");
    s.fetch();
    let gone = "1".repeat(40);
    s.belongs(
        &shared,
        &[merged_pr(6, "feat/parent", "main", &shared, &merge)],
    );
    s.belongs(
        &own,
        &[
            merged_pr(10, "feat/other", "main", &own, &gone),
            merged_pr(11, "main", "child", &merge, &gone),
        ],
    );

    assert_refused(&s.cut(), 3, "also #10's");
}

#[test]
fn merged_prs_that_were_merged_into_each_other_are_followed_once() {
    let s = Stack::new();
    let shared = s.stacked();
    let own = s.git(&["rev-parse", "child"]);
    let merge = s.squash();
    s.child_pr("main");
    s.fetch();
    let gone = "1".repeat(40);
    s.belongs(
        &shared,
        &[merged_pr(6, "feat/parent", "main", &shared, &merge)],
    );
    s.belongs(
        &own,
        &[
            merged_pr(10, "b", "a", &own, &gone),
            merged_pr(11, "a", "b", &own, &gone),
        ],
    );

    assert_refused(&s.cut(), 3, "also #10's");
}
