//! Which of the PRs `cut` finds are the branch's own work, and no parent of it.

use crate::cut_stack::{
    assert_cut, assert_held, assert_refused, based, closed_pr, grown_under_a_stacked_pr, guess,
    merged_pr, open_pr, rewritten_open_parent, stderr, Stack,
};
use serde_json::{json, Value};

#[test]
fn a_pr_built_on_this_branch_is_not_a_parent() {
    let s = Stack::new();
    let shared = s.stacked();
    let own = s.git(&["rev-parse", "child"]);
    s.branch("top", "child");
    let top = s.commit("t1");
    s.push("top");
    let merge = s.squash();
    s.child_on("main");
    s.fetch();
    s.belongs(
        &shared,
        &[merged_pr(6, "feat/parent", "main", &shared, &merge)],
    );
    let mut above = open_pr(9, "top", &top);
    above["base"]["ref"] = json!("child");
    s.belongs(&own, &[above]);
    s.f.git(&["fetch", "-q", "origin", "top"]);

    assert_cut(&s.cut(), &shared, &["c1"]);
}

#[test]
fn an_earlier_closed_pr_of_this_branch_is_not_a_parent() {
    let s = Stack::new();
    let shared = s.stacked();
    let own = s.git(&["rev-parse", "child"]);
    s.commit("c2");
    s.push("child");
    let merge = s.squash();
    s.child_on("main");
    s.fetch();
    s.belongs(
        &shared,
        &[merged_pr(6, "feat/parent", "main", &shared, &merge)],
    );
    s.belongs(&own, &[closed_pr(5, "child", &own)]);

    assert_cut(&s.cut(), &shared, &["c1", "c2"]);
}

/// `child` was the branch of the merged PR 6 and is used again, from its head.
fn reused_branch() -> (Stack, String, Value) {
    let s = Stack::new();
    s.branch("child", "main");
    s.commit("p1");
    let first = s.commit("p2");
    let merge = s.squash();
    s.branch("child", &first);
    s.commit("c1");
    s.push("child");
    s.fetch();
    let parent = merged_pr(6, "child", "main", &first, &merge);
    s.f.serve("repos_o_r_pulls_6", &parent);
    (s, first, parent)
}

#[test]
fn a_parents_branch_used_again_for_this_pr_is_not_looked_up() {
    let (s, first, parent) = reused_branch();
    s.child_on("main");
    s.belongs(&first, &[parent]);

    assert_cut(&s.cut(), &first, &["c1"]);
}

#[test]
fn without_a_pr_the_branch_is_the_local_one_head_names() {
    let (s, first, _) = reused_branch();

    for head in [&["--head", "child"][..], &[]] {
        let mut args = vec!["--parent", "6"];
        args.extend(head);
        assert_cut(&s.run(&args), &first, &["c1"]);
    }
    s.f.git(&["checkout", "-q", "--detach"]);
    assert_held(&s, &["--parent", "6"], "are also on child", &first);
}

/// Rewrites origin's `child` on the parent's head, leaving the clone's own as it was: only then does
/// a PR based on `child` list the old `c1` among its commits.
fn child_rewritten_on_origin(s: &Stack, parent: &str) {
    s.branch("child", parent);
    s.commit("c1-again");
    s.push("child");
}

#[test]
fn a_pr_on_an_older_head_of_this_branch_is_not_a_parent() {
    let (s, shared, own, top) = grown_under_a_stacked_pr();
    child_rewritten_on_origin(&s, &shared);
    s.belongs(&own, &[based(open_pr(9, "top", &top), "child")]);

    assert_cut(&s.cut(), &shared, &["c1", "c2"]);
}

#[test]
fn a_pr_two_levels_above_this_branch_is_not_a_parent() {
    let (s, shared, own, top) = grown_under_a_stacked_pr();
    child_rewritten_on_origin(&s, &shared);
    s.branch("top", "child");
    let rebased = s.commit("t1-again");
    s.push("top");
    // PR 10's base has since been rewritten too, so it still lists `c1`.
    s.belongs(&own, &[based(open_pr(10, "higher", &top), "top")]);
    s.headed("top", &[based(open_pr(9, "top", &rebased), "child")]);

    assert_cut(&s.cut(), &shared, &["c1", "c2"]);
}

#[test]
fn a_pr_that_was_on_this_branch_and_moved_off_is_not_a_parent() {
    let (s, shared, own, top) = grown_under_a_stacked_pr();
    s.belongs(&own, &[open_pr(9, "top", &top)]);
    s.timeline("BaseChanges", 9, &[&[json!({"previousRefName": "child"})]]);

    assert_cut(&s.cut(), &shared, &["c1", "c2"]);
}

#[test]
fn a_pr_that_swapped_places_with_this_one_and_is_now_on_it_is_not_a_parent() {
    let (s, shared, _, top) = grown_under_a_stacked_pr();
    s.child_on("feat/parent");
    s.timeline("BaseChanges", 7, &[&[json!({"previousRefName": "top"})]]);
    s.parents(&[merged_pr(
        6,
        "feat/parent",
        "main",
        &shared,
        &s.git(&["rev-parse", "main"]),
    )]);
    s.headed("top", &[based(open_pr(9, "top", &top), "child")]);

    assert_cut(&s.cut(), &shared, &["c1", "c2"]);
}

/// PR 9 is built on the open, rewritten parent's child but opened on main: as a parent it would put
/// the cut at c1, as a PR above it leaves it at the parent's old head.
#[test]
fn a_pr_that_may_be_built_on_this_branch_has_both_cuts_offered() {
    let (s, shared) = rewritten_open_parent();
    let own = s.git(&["rev-parse", "child"]);
    s.branch("top", "child");
    let top = s.commit("t1");
    s.push("top");
    s.branch("child", &own);
    s.commit("c2");
    s.push("child");
    s.belongs(&own, &[open_pr(9, "top", &top)]);
    s.f.git(&["checkout", "-q", "--detach"]);
    s.fetch_forced();

    let out = s.run_onto("origin/feat/parent", &["--pr", "7"]);
    assert_refused(&out, 3, "also #9's");
    assert!(stderr(&out).contains(&guess(&own)), "{out:?}");
    let other = format!("if #9 is built on this branch, the cut is, not verified: {shared}");
    assert!(stderr(&out).contains(&other), "{out:?}");
}

/// The PR above holds all of the branch, so there is no best guess to show beside the cut.
#[test]
fn a_pr_that_holds_all_of_this_branch_still_has_the_cut_offered() {
    let (s, shared) = rewritten_open_parent();
    let own = s.git(&["rev-parse", "child"]);
    s.branch("top", "child");
    let top = s.commit("t1");
    s.push("top");
    s.belongs(&own, &[open_pr(9, "top", &top)]);

    let out = s.run_onto("origin/feat/parent", &["--pr", "7"]);
    assert_refused(&out, 3, "also #9's");
    let other = format!("if #9 is built on this branch, the cut is, not verified: {shared}");
    assert!(stderr(&out).contains(&other), "{out:?}");
}

/// `child` sits on `other`, on the merged PR 6: the child's own commit is c2.
fn on_another_branch() -> (Stack, String, String) {
    let s = Stack::new();
    let shared = s.stacked();
    s.branch("other", "child");
    let other = s.commit("o1");
    s.push("other");
    s.branch("child", &other);
    s.commit("c2");
    s.push("child");
    let merge = s.squash();
    s.child_on("other");
    s.fetch();
    s.parents(&[merged_pr(6, "feat/parent", "main", &shared, &merge)]);
    (s, shared, other)
}

/// `other` with a commit the child lacks, so that its head is not behind the child.
fn grown(s: &Stack, other: &str) -> String {
    s.branch("other", other);
    let head = s.commit("o2");
    s.push("other");
    head
}

#[test]
fn a_pr_now_under_this_one_is_a_parent_though_it_was_once_on_it() {
    let (s, _, other) = on_another_branch();
    let other = grown(&s, &other);
    s.headed("other", &[open_pr(9, "other", &other)]);
    s.timeline(
        "BaseChanges",
        9,
        &[&[
            json!({"previousRefName": "child"}),
            json!({"previousRefName": "feat/parent"}),
        ]],
    );

    assert_refused(&s.cut(), 3, "also #9's");
}

#[test]
fn a_pr_two_levels_under_this_one_is_a_parent_though_it_was_once_on_it() {
    let (s, _, other) = on_another_branch();
    let other = grown(&s, &other);
    let main = s.git(&["rev-parse", "main"]);
    s.headed("other", &[based(open_pr(9, "other", &main), "lowest")]);
    s.headed("lowest", &[open_pr(10, "lowest", &other)]);
    s.timeline("BaseChanges", 10, &[&[json!({"previousRefName": "child"})]]);
    s.timeline("BaseChanges", 9, &[&[json!({"oldBase": "feat/parent"})]]);

    assert_refused(&s.cut(), 3, "also #10's");
}

#[test]
fn a_named_parent_is_one_though_it_was_once_on_this_branch() {
    let (s, _, other) = on_another_branch();
    let other = grown(&s, &other);
    s.f.serve(
        "repos_o_r_pulls_9",
        &based(open_pr(9, "other", &other), "feat/parent"),
    );
    s.timeline("BaseChanges", 9, &[&[json!({"previousRefName": "child"})]]);

    assert_refused(&s.run(&["--parent", "9"]), 3, "also #9's");
}

/// A PR that brought main into the branch puts nothing that is based on main on top of it.
#[test]
fn a_chain_of_bases_does_not_run_through_the_new_base() {
    let (s, _, other) = on_another_branch();
    let other = grown(&s, &other);
    let main = s.git(&["rev-parse", "main"]);
    s.timeline("BaseChanges", 7, &[&[json!({"oldBase": "feat/parent"})]]);
    s.headed("other", &[open_pr(9, "other", &other)]);
    s.headed("main", &[merged_pr(11, "main", "child", &main, &main)]);

    assert_refused(&s.cut(), 3, "also #9's");
}

/// Reordered under this one while its PR stayed on main, so no base of the child's names it.
#[test]
fn a_pr_whose_head_is_behind_the_branch_is_a_parent_though_it_was_once_on_it() {
    let (s, shared, other) = on_another_branch();
    s.child_on("main");
    s.belongs(
        &shared,
        &[merged_pr(
            6,
            "feat/parent",
            "main",
            &shared,
            &s.git(&["rev-parse", "main"]),
        )],
    );
    s.belongs(&other, &[open_pr(9, "other", &other)]);
    s.timeline("BaseChanges", 9, &[&[json!({"previousRefName": "child"})]]);

    assert_refused(&s.cut(), 3, "also #9's");
}

/// As an open sync PR from another branch would make it: a chain of present bases reaches the branch.
#[test]
fn a_pr_whose_head_is_behind_the_branch_is_not_stacked_on_it() {
    let (s, _, other) = on_another_branch();
    let main = s.git(&["rev-parse", "main"]);
    s.timeline("BaseChanges", 7, &[&[json!({"oldBase": "feat/parent"})]]);
    s.headed("other", &[based(open_pr(9, "other", &other), "develop")]);
    s.headed("develop", &[based(open_pr(11, "develop", &main), "child")]);

    assert_refused(&s.cut(), 3, "also #9's");
}
