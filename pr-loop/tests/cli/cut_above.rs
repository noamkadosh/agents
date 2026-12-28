//! `cut` when the branch sits higher than its bases say, and when a parent had its own branch.

use crate::cut_stack::{
    assert_cut, based, merged, merged_parent, merged_pr, open_pr, stderr, Stack,
};

/// What stderr says of a parent whose commits an exit 0 may drop unasked.
fn left_out(number: u64) -> String {
    format!(
        "commits merged by #{number} are left out: if #{number} was reverted, ask the user first\n"
    )
}

/// The child's PR is on PR 5's branch, but the child was rebuilt on each of `over`, stacked on one
/// another from 5's head, and all of them were squash-merged. Returns each head, 5's first.
fn rebuilt(over: &[(u64, &str, &str)]) -> (Stack, Vec<String>) {
    let s = Stack::new();
    let mut heads = vec![s.stacked()];
    let mut below = "feat/parent";
    for &(_, branch, commit) in over {
        s.branch(branch, &heads[heads.len() - 1]);
        heads.push(s.commit(commit));
        s.push(branch);
    }
    s.branch("child", &heads[heads.len() - 1]);
    s.commit("c1");
    s.push("child");
    s.child_pr("feat/parent");
    let merge = s.squash_as("five");
    s.parents(&[merged_pr(5, "feat/parent", "main", &heads[0], &merge)]);
    for (&(number, branch, _), head) in over.iter().zip(&heads[1..]) {
        let merge = s.squash_as(branch.trim_start_matches("feat/"));
        s.belongs(head, &[merged_pr(number, branch, below, head, &merge)]);
        below = branch;
    }
    s.fetch();
    (s, heads)
}

#[test]
fn a_parent_put_between_with_no_base_change_is_found_by_the_lowest_commit_above() {
    let (s, heads) = rebuilt(&[(6, "feat/mid", "m1")]);

    let out = s.cut();
    assert_cut(&out, &heads[1], &["c1"]);
    assert!(stderr(&out).contains(&left_out(6)), "{out:?}");
    assert!(!stderr(&out).contains(&left_out(5)), "{out:?}");
}

#[test]
fn the_search_above_the_cut_repeats_while_the_cut_moves() {
    let (s, heads) = rebuilt(&[(6, "feat/mid", "m1"), (8, "feat/top", "t1")]);

    assert_cut(&s.cut(), &heads[2], &["c1"]);
}

/// A release, an integration, an abandoned and a stacked PR that all hold the branch's first commit.
#[test]
fn a_pr_above_the_cut_that_did_not_land_is_ignored() {
    let (s, shared, _) = merged_parent();
    let tip = s.git(&["rev-parse", "child"]);
    s.branch("elsewhere", &tip);
    let beyond = s.commit("e1");
    s.push("elsewhere");
    s.belongs(
        &tip,
        &[
            open_pr(4, "main", &tip),
            based(open_pr(8, "integration", &tip), "prod"),
            merged_pr(9, "top", "child", &beyond, &beyond),
        ],
    );

    assert_cut(&s.cut(), &shared, &["c1"]);
}

#[test]
fn a_parent_with_this_branchs_name_says_its_commits_are_left_out() {
    let s = Stack::new();
    s.branch("child", "main");
    let first = s.commit("p1");
    let merge = s.squash();
    s.branch("child", &first);
    s.commit("c1");
    s.push("child");
    s.child_on("main");
    s.fetch();
    s.belongs(&first, &[merged_pr(6, "child", "main", &first, &merge)]);
    let out = s.cut();
    assert_cut(&out, &first, &["c1"]);
    assert!(stderr(&out).contains(&left_out(6)), "{out:?}");

    // GitHub listing a parent the bases gave under the branch's own commit too does not name it.
    let (s, shared, merge) = merged_parent();
    let tip = s.git(&["rev-parse", "child"]);
    s.belongs(&tip, &[merged(6, &shared, &merge)]);
    let out = s.cut();
    assert_cut(&out, &shared, &["c1"]);
    assert!(!stderr(&out).contains("are left out"), "{out:?}");
}

/// The child's first commit also landed through PR 9, from another branch, and was reverted.
#[test]
fn a_reverted_pr_that_took_the_first_commit_is_named_as_left_out() {
    let s = Stack::new();
    let shared = s.stacked();
    let first = s.git(&["rev-parse", "child"]);
    s.branch("child", &first);
    s.commit("c2");
    s.push("child");
    let parent = s.squash();
    let other = s.squash_as("other");
    s.git(&["revert", "--no-edit", &other]);
    s.push("main");
    s.child_pr("feat/parent");
    s.parents(&[merged(6, &shared, &parent)]);
    s.belongs(&first, &[merged_pr(9, "other", "main", &first, &other)]);
    s.fetch();

    let out = s.cut();
    assert_cut(&out, &first, &["c2"]);
    assert!(stderr(&out).contains(&left_out(9)), "{out:?}");
    assert!(!stderr(&out).contains(&left_out(6)), "{out:?}");
}

/// By commit date alone, the commit merged in from the side comes before the one under it.
#[test]
fn the_lowest_commit_above_is_found_by_ancestry_not_by_date() {
    let s = Stack::new();
    let shared = s.stacked();
    let merge = s.squash();
    s.child_pr("feat/parent");
    s.parents(&[merged(6, &shared, &merge)]);
    s.branch("child", &shared);
    s.commit("low");
    s.postdate();
    let lowest = s.git(&["rev-parse", "HEAD"]);
    s.branch("side", &lowest);
    s.commit("s1");
    s.branch("child", &lowest);
    s.commit("c1");
    s.git(&["merge", "-q", "--no-ff", "-m", "merge-side", "side"]);
    s.push("child");
    s.belongs(&lowest, &[merged_pr(9, "other", "main", &lowest, &merge)]);
    s.fetch();

    assert_cut(&s.cut(), &lowest, &["c1", "s1", "merge-side"]);
}
