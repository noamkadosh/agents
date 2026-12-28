//! `cut`'s narrower rules on which parents count, and what one that doesn't still holds.

use crate::cut_stack::{
    assert_cut, assert_held, assert_refused, based, bottom_merged, closed_pr, guess, merged,
    merged_parent, merged_pr, open_pr, stderr, three, Stack,
};
use serde_json::json;

#[test]
fn an_open_middle_pr_that_holds_commits_above_the_cut_is_cant_tell() {
    let (s, _, mid) = bottom_merged();
    let mut open = open_pr(8, "feat/mid", &mid);
    open["base"]["ref"] = json!("feat/parent");
    s.headed("feat/mid", &[open.clone()]);
    s.fetch();
    assert_held(&s, &["--pr", "7"], "also #8's", &mid);

    s.headed("feat/mid", &[]);
    s.f.serve("repos_o_r_pulls_8", &open);
    assert_held(&s, &["--pr", "7", "--parent", "8"], "also #8's", &mid);
}

#[test]
fn a_middle_pr_merged_after_its_parent_was_is_cant_tell() {
    let (s, first, mid) = bottom_merged();
    s.branch("feat/parent", &first);
    s.git(&["merge", "-q", "--squash", &mid]);
    s.git(&["commit", "-qm", "mid-late"]);
    let late = s.git(&["rev-parse", "HEAD"]);
    s.push("feat/parent");
    s.headed(
        "feat/mid",
        &[merged_pr(8, "feat/mid", "feat/parent", &mid, &late)],
    );
    s.fetch();

    assert_held(&s, &["--pr", "7"], "also #8's", &mid);
}

#[test]
fn a_parent_whose_merge_commit_is_not_here_asks_for_a_fetch() {
    let (s, _, mid) = bottom_merged();
    s.fetch();
    let second = s.squash_as("second");
    s.headed(
        "feat/mid",
        &[merged_pr(8, "feat/mid", "main", &mid, &second)],
    );
    s.timeline("BaseChanges", 8, &[&[json!({"oldBase": "feat/parent"})]]);

    assert_held(&s, &["--pr", "7"], "is not in this clone: fetch", &mid);
    assert!(!stderr(&s.cut()).contains("is built on this branch"));
}

#[test]
fn a_parent_rewritten_before_it_closed_is_judged_by_all_its_heads() {
    let (s, first, mid) = bottom_merged();
    s.branch("feat/mid", &mid);
    s.git(&["rebase", "-q", "--onto", "main", &first]);
    let rebased = s.git(&["rev-parse", "HEAD"]);
    s.push("feat/mid");
    let mut closed = closed_pr(8, "feat/mid", &rebased);
    closed["base"]["ref"] = json!("feat/parent");
    s.headed("feat/mid", &[closed]);
    s.force_pushed(8, &[&mid]);
    s.fetch();

    assert_held(&s, &["--pr", "7"], "also #8's", &mid);
}

/// A merged parent, and an earlier base whose closed PR 9 the child has nothing of.
fn unrelated_old_base() -> (Stack, String) {
    let (s, shared, merge) = merged_parent();
    s.branch("other", "main");
    let other = s.commit("o1");
    s.push("other");
    s.child_pr("main");
    s.timeline(
        "BaseChanges",
        7,
        &[&[
            json!({"oldBase": "feat/parent"}),
            json!({"oldBase": "other"}),
        ]],
    );
    s.parents(&[merged(6, &shared, &merge)]);
    s.headed("other", &[closed_pr(9, "other", &other)]);
    (s, shared)
}

#[test]
fn an_earlier_bases_pr_the_branch_has_nothing_of_does_not_refuse() {
    let (s, shared) = unrelated_old_base();
    s.timeline(
        "ForcePushes",
        9,
        &[&[
            json!({"beforeCommit": null}),
            json!({"beforeCommit": {"oid": "1".repeat(40)}}),
        ]],
    );

    assert_cut(&s.cut(), &shared, &["c1"]);
}

#[test]
fn a_failed_fetch_of_an_uncounted_parents_head_exits_1() {
    let (s, _) = unrelated_old_base();
    s.force_pushed(9, &[&"1".repeat(40)]);
    s.f.git(&["remote", "set-url", "origin", &s.f.path("nowhere")]);

    assert_refused(&s.cut(), 1, "fetch");
}

/// PR 8 merged into the bottom PR's branch by `how`, which is then rewritten without it.
fn taken_off(how: &str) -> Stack {
    let (s, first, mid) = three();
    s.branch("feat/parent", &first);
    if how == "squash" {
        s.git(&["merge", "-q", "--squash", &mid]);
        s.git(&["commit", "-qm", "mid-squashed"]);
    } else {
        s.git(&["merge", "-q", "--no-ff", "-m", "merge-mid", &mid]);
    }
    let with_mid = s.git(&["rev-parse", "HEAD"]);
    s.push("feat/parent");
    s.branch("feat/parent", &first);
    s.push("feat/parent");
    let merge = s.squash();
    s.headed(
        "feat/mid",
        &[merged_pr(8, "feat/mid", "feat/parent", &mid, &with_mid)],
    );
    s.parents(&[merged_pr(6, "feat/parent", "main", &first, &merge)]);
    s.force_pushed(6, &[&with_mid]);
    s.fetch();
    s
}

#[test]
fn a_middle_pr_taken_off_its_parent_again_has_not_landed() {
    assert_refused(&taken_off("squash").cut(), 3, "#8");
    assert_refused(&taken_off("merge").cut(), 3, "may be the branch's own");
}

#[test]
fn a_merge_only_in_an_old_head_counts_while_the_final_head_holds_the_work() {
    let (s, first, mid) = three();
    s.branch("feat/parent", &first);
    s.git(&["merge", "-q", "--squash", &mid]);
    s.git(&["commit", "-qm", "mid-squashed"]);
    let with_mid = s.git(&["rev-parse", "HEAD"]);
    s.push("feat/parent");
    s.squash_as("moved");
    s.branch("feat/parent", &with_mid);
    s.git(&["rebase", "-q", "main"]);
    let rebased = s.git(&["rev-parse", "HEAD"]);
    s.push("feat/parent");
    let merge = s.squash();
    s.headed(
        "feat/mid",
        &[merged_pr(8, "feat/mid", "feat/parent", &mid, &with_mid)],
    );
    s.parents(&[merged_pr(6, "feat/parent", "main", &rebased, &merge)]);
    s.force_pushed(6, &[&with_mid]);
    s.fetch();

    assert_cut(&s.cut(), &mid, &["c1"]);
}

/// PR 8 open on the merged PR 6, with the child's commit once on its branch and then taken off.
#[test]
fn a_parent_whose_old_head_held_the_branch_is_still_one() {
    let (s, _, mid) = bottom_merged();
    let own = s.git(&["rev-parse", "child"]);
    s.headed(
        "feat/mid",
        &[based(open_pr(8, "feat/mid", &mid), "feat/parent")],
    );
    s.force_pushed(8, &[&own]);
    s.fetch();

    assert_refused(&s.cut(), 3, "also #8's");
    assert_refused(&s.run(&["--pr", "7", "--head", &mid]), 3, "also #8's");
}

/// PR 8 squash-merged into the open PR 6, which was then rebased: with PR 8's work, or without it.
fn merged_into_a_rewritten_open_parent(kept: bool) -> (Stack, String) {
    let (s, first, mid) = three();
    s.branch("feat/parent", &first);
    s.git(&["merge", "-q", "--squash", &mid]);
    s.git(&["commit", "-qm", "mid-squashed"]);
    let with_mid = s.git(&["rev-parse", "HEAD"]);
    s.push("feat/parent");
    s.squash_as("moved");
    s.branch("feat/parent", if kept { &with_mid } else { &first });
    s.git(&["rebase", "-q", "main"]);
    let after = s.git(&["rev-parse", "HEAD"]);
    s.push("feat/parent");
    s.child_pr("feat/parent");
    s.timeline("BaseChanges", 7, &[&[json!({"oldBase": "feat/mid"})]]);
    s.headed(
        "feat/mid",
        &[merged_pr(8, "feat/mid", "feat/parent", &mid, &with_mid)],
    );
    s.parents(&[open_pr(6, "feat/parent", &after)]);
    s.force_pushed(6, &[&with_mid]);
    s.fetch();
    s.f.git(&[
        "fetch",
        "-q",
        "origin",
        "+refs/heads/feat/parent:refs/remotes/origin/feat/parent",
    ]);
    (s, mid)
}

#[test]
fn an_open_parent_that_kept_the_merged_work_through_its_rewrite_counts_it() {
    let (s, mid) = merged_into_a_rewritten_open_parent(true);

    let out = s.run_onto("origin/feat/parent", &["--pr", "7"]);
    assert_cut(&out, &mid, &["c1"]);
}

#[test]
fn an_open_parent_that_dropped_the_merged_work_is_cant_tell() {
    let (s, _) = merged_into_a_rewritten_open_parent(false);

    let out = s.run_onto("origin/feat/parent", &["--pr", "7"]);
    assert_refused(&out, 3, "also #8's");
}

#[test]
fn a_parent_landed_by_a_merge_commit_holds_what_its_old_head_had() {
    let (s, first, mid) = three();
    s.branch("feat/parent", &first);
    s.git(&["merge", "-q", "--squash", &mid]);
    s.git(&["commit", "-qm", "mid-squashed"]);
    let with_mid = s.git(&["rev-parse", "HEAD"]);
    s.push("feat/parent");
    s.squash_as("moved");
    s.branch("feat/parent", &with_mid);
    s.git(&["rebase", "-q", "main"]);
    let rebased = s.git(&["rev-parse", "HEAD"]);
    s.push("feat/parent");
    s.branch("main", "main");
    s.git(&["merge", "-q", "--no-ff", "-m", "landed", &rebased]);
    let merge = s.git(&["rev-parse", "HEAD"]);
    s.push("main");
    s.headed(
        "feat/mid",
        &[merged_pr(8, "feat/mid", "feat/parent", &mid, &with_mid)],
    );
    s.parents(&[merged_pr(6, "feat/parent", "main", &rebased, &merge)]);
    s.force_pushed(6, &[&with_mid]);
    s.fetch();

    assert_cut(&s.cut(), &mid, &["c1"]);
}

/// The guess reads the counted parents' heads too: here they leave two places, so there is none.
#[test]
fn a_guess_beside_an_uncounted_parent_keeps_the_counted_ones_in_view() {
    let (s, shared, merge) = merged_parent();
    s.branch("side", "main~1");
    let side = s.commit("x1");
    s.push("side");
    s.branch("child", "child");
    s.git(&["merge", "-q", "--no-ff", "-m", "merge-side", "side"]);
    s.push("child");
    s.timeline("BaseChanges", 7, &[&[json!({"oldBase": "side"})]]);
    s.parents(&[merged(6, &shared, &merge)]);
    s.headed("side", &[open_pr(9, "side", &side)]);
    s.f.git(&["checkout", "-q", "--detach"]);
    s.fetch_forced();

    let out = s.cut();
    assert_refused(&out, 3, "also #9's");
    assert!(!stderr(&out).contains("best guess"), "{out:?}");
}

/// The merge commit of PR 8 went into a branch that is gone, so no fetch brings it to the new base.
#[test]
fn a_merge_into_a_deleted_branch_does_not_ask_for_a_fetch() {
    let (s, first, mid) = bottom_merged();
    s.fetch();
    s.branch("gone", &first);
    s.git(&["merge", "-q", "--squash", &mid]);
    s.git(&["commit", "-qm", "into-gone"]);
    let merge = s.git(&["rev-parse", "HEAD"]);
    s.push("gone");
    s.delete("gone");
    s.headed(
        "feat/mid",
        &[merged_pr(8, "feat/mid", "gone", &mid, &merge)],
    );
    s.timeline("BaseChanges", 8, &[&[json!({"oldBase": "feat/parent"})]]);

    for missing in [merge, "1".repeat(40)] {
        s.headed(
            "feat/mid",
            &[merged_pr(8, "feat/mid", "gone", &mid, &missing)],
        );
        let out = s.cut();
        assert_held(&s, &["--pr", "7"], "also #8's", &mid);
        assert!(!stderr(&out).contains("fetch"), "{out:?}");
    }
}

#[test]
fn an_uncounted_parents_lost_head_is_said() {
    let (s, shared, merge) = merged_parent();
    s.branch("other", "main");
    let other = s.commit("o1");
    s.push("other");
    s.timeline("BaseChanges", 7, &[&[json!({"oldBase": "other"})]]);
    s.parents(&[merged(6, &shared, &merge)]);
    s.headed("other", &[closed_pr(9, "other", &other)]);
    s.force_pushed(9, &[&"1".repeat(40)]);
    s.f.git(&["checkout", "-q", "--detach"]);
    s.fetch();

    let out = s.cut();
    assert_cut(&out, &shared, &["c1"]);
    let said = "an earlier head of #9 could not be checked";
    assert!(stderr(&out).contains(said), "{out:?}");
}

/// The parent landed on `develop`, which the child then merged in: its merge commit is in `head`.
#[test]
fn a_parent_is_still_one_after_the_branch_it_landed_on_is_merged_in() {
    let s = Stack::new();
    let shared = s.stacked();
    s.branch("develop", "main");
    let merge = s.commit("squashed");
    s.push("develop");
    s.branch("child", "child");
    s.git(&["merge", "-q", "--no-ff", "-m", "update", "develop"]);
    s.push("child");
    s.child_on("develop");
    s.timeline("BaseChanges", 7, &[&[json!({"oldBase": "feat/parent"})]]);
    s.parents(&[merged_pr(6, "feat/parent", "develop", &shared, &merge)]);
    s.fetch();

    let out = s.cut();
    assert_refused(&out, 3, "none of the parents (#6)");
    assert!(stderr(&out).contains(&guess(&shared)), "{out:?}");
}

/// The clone's origin/main has the bottom of the chain and not the middle, which the child got by
/// being updated from the newest main.
#[test]
fn a_chain_merged_past_an_unfetched_new_base_asks_for_a_fetch() {
    let s = Stack::new();
    let first = s.stacked();
    s.branch("feat/mid", &first);
    let mid = s.commit("m1");
    s.push("feat/mid");
    s.branch("child", &mid);
    s.commit("c1");
    s.branch("main", "main");
    s.git(&["merge", "-q", "--no-ff", "-m", "merge-bottom", &first]);
    let bottom = s.git(&["rev-parse", "HEAD"]);
    s.push("main");
    s.push("child");
    s.fetch();
    let second = s.squash_as("second");
    s.branch("child", "child");
    s.git(&["merge", "-q", "--no-ff", "-m", "update", "main"]);
    s.push("child");
    s.child_on("main");
    s.timeline("BaseChanges", 7, &[&[json!({"oldBase": "feat/mid"})]]);
    s.timeline("BaseChanges", 8, &[&[json!({"oldBase": "feat/parent"})]]);
    s.headed(
        "feat/mid",
        &[merged_pr(8, "feat/mid", "main", &mid, &second)],
    );
    s.parents(&[merged_pr(6, "feat/parent", "main", &first, &bottom)]);
    s.f.git(&["checkout", "-q", "--detach"]);
    s.fetch_forced();

    assert_refused(&s.cut(), 3, "is not in this clone: fetch");
}

/// Found by the commits, so no base says it is underneath: that it counts is what keeps it among
/// the parents guessed from, though the branch has merged in its merge commit.
#[test]
fn a_counted_parent_stays_in_the_guess_after_the_new_base_is_merged_in() {
    let s = Stack::new();
    let shared = s.stacked();
    let merge = s.squash();
    s.branch("child", "child");
    s.git(&["merge", "-q", "--no-ff", "-m", "update", "main"]);
    s.push("child");
    s.child_on("main");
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

/// A fork's branch name is no branch under this one, so only `--parent` says PR 9 is a parent.
#[test]
fn a_named_parent_from_a_fork_holds_its_commits_above_the_cut() {
    let (s, shared, _) = merged_parent();
    s.branch("forked", &shared);
    let forked = s.commit("f1");
    s.push("forked");
    s.branch("develop", &shared);
    s.git(&["merge", "-q", "--no-ff", "-m", "merge-fork", "forked"]);
    let merge = s.git(&["rev-parse", "HEAD"]);
    s.push("develop");
    s.branch("child", "child");
    s.git(&["merge", "-q", "--no-ff", "-m", "update", "develop"]);
    s.push("child");
    s.child_on("feat/parent");
    s.parents(&[merged(6, &shared, &s.git(&["rev-parse", "main"]))]);
    let mut fork = merged_pr(9, "forked", "develop", &forked, &merge);
    fork["head"]["repo"] = json!({"full_name": "other/r"});
    s.f.serve("repos_o_r_pulls_9", &fork);
    s.f.git(&["checkout", "-q", "--detach"]);
    s.fetch_forced();

    assert_refused(&s.run(&["--pr", "7", "--parent", "9"]), 3, "also #9's");
}
