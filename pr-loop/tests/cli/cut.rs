//! `cut` over the ways a parent moves and lands, against a throwaway stack.

use crate::cut_stack::{
    assert_cut, assert_refused, closed_pr, guess, merged, merged_parent, merged_pr, open_pr,
    rewritten_open_parent, stderr, Stack,
};
use serde_json::{json, Value};

#[test]
fn a_parent_that_gained_commits_is_cut_where_the_child_left_it() {
    let s = Stack::new();
    let shared = s.stacked();
    s.branch("feat/parent", &shared);
    let last = s.commit("p3");
    s.push("feat/parent");
    let merge = s.squash();
    s.delete("feat/parent");
    s.child_pr("feat/parent");
    s.parents(&[merged(6, &last, &merge)]);
    s.fetch();
    assert!(!s.has(&last));

    assert_cut(&s.cut(), &shared, &["c1"]);
}

/// The parent is rebuilt on a moved main, so its first head is only in the force-push record.
#[test]
fn a_rebased_parent_is_cut_at_the_head_before_its_force_push() {
    let s = Stack::new();
    let shared = s.stacked();
    s.branch("feat/parent", &shared);
    let before = s.commit("p3");
    s.push("feat/parent");
    s.squash();
    s.branch("feat/parent", &before);
    s.git(&["rebase", "-q", "main"]);
    let after = s.git(&["rev-parse", "HEAD"]);
    s.push("feat/parent");
    let merge = s.squash_as("rebased");
    s.delete("feat/parent");
    s.child_pr("feat/parent");
    s.parents(&[merged(6, &after, &merge)]);
    s.force_pushed(6, &[&before]);
    s.fetch();
    assert!(!s.has(&before));

    assert_cut(&s.cut(), &shared, &["c1"]);
}

#[test]
fn amended_commits_stay_below_the_cut_with_the_branch_kept() {
    let s = Stack::new();
    let shared = s.stacked();
    s.branch("feat/parent", &shared);
    let amended = s.amend("p2-amended");
    s.push("feat/parent");
    let merge = s.squash();
    s.child_pr("main");
    s.timeline("BaseChanges", 7, &[&[json!({"oldBase": "feat/parent"})]]);
    s.parents(&[merged(6, &amended, &merge)]);
    s.force_pushed(6, &[&shared]);
    s.fetch();

    assert_cut(&s.cut(), &shared, &["c1"]);
}

#[test]
fn a_pr_merged_into_the_branch_stays_above_the_cut() {
    let s = Stack::new();
    let shared = s.stacked();
    s.branch("sub", "child");
    s.commit("sub1");
    s.branch("child", "child");
    s.git(&["merge", "-q", "--no-ff", "-m", "merge-sub", "sub"]);
    s.push("child");
    let merge = s.squash();
    s.child_pr("feat/parent");
    s.parents(&[merged(6, &shared, &merge)]);
    s.fetch();

    assert_cut(&s.cut(), &shared, &["c1", "sub1", "merge-sub"]);
}

#[test]
fn a_parent_merged_by_rebase_is_cut_at_its_own_commits() {
    let s = Stack::new();
    let shared = s.stacked();
    s.branch("main", "main");
    s.commit("moved");
    s.git(&["cherry-pick", &format!("{shared}~2..{shared}")]);
    let merge = s.git(&["rev-parse", "HEAD"]);
    s.push("main");
    s.delete("feat/parent");
    s.child_pr("feat/parent");
    s.parents(&[merged(6, &shared, &merge)]);
    s.fetch();

    assert_cut(&s.cut(), &shared, &["c1"]);
}

#[test]
fn a_cut_already_on_the_new_base_says_an_ordinary_rebase_does() {
    let s = Stack::new();
    let shared = s.stacked();
    s.branch("main", "main");
    s.commit("moved");
    s.git(&["merge", "-q", "--no-ff", "-m", "merge-parent", &shared]);
    let merge = s.git(&["rev-parse", "HEAD"]);
    s.push("main");
    s.child_pr("feat/parent");
    s.parents(&[merged(6, &shared, &merge)]);
    s.fetch();

    let out = s.cut();
    assert_cut(&out, &shared, &["c1"]);
    assert!(stderr(&out).contains("an ordinary rebase does"), "{out:?}");
    assert!(!stderr(&out).contains("may be missing"), "{out:?}");
}

#[test]
fn a_named_parent_needs_no_pr() {
    let s = Stack::new();
    let shared = s.stacked();
    let merge = s.squash();
    s.f.serve("repos_o_r_pulls_6", &merged(6, &shared, &merge));
    s.fetch();

    let out = s.run(&["--parent", "6", "--head", "child"]);
    assert_cut(&out, &shared, &["c1"]);
    assert!(!stderr(&out).contains("ordinary rebase"), "{out:?}");
}

#[test]
fn base_changes_and_force_pushes_are_read_past_the_first_page() {
    let s = Stack::new();
    let shared = s.stacked();
    s.squash_as("moved");
    s.branch("feat/parent", &shared);
    s.git(&["rebase", "-q", "main"]);
    let after = s.git(&["rev-parse", "HEAD"]);
    s.push("feat/parent");
    let merge = s.squash();
    s.child_pr("main");
    s.timeline(
        "BaseChanges",
        7,
        &[
            &[json!({"previousRefName": "other"})],
            &[json!({"oldBase": "feat/parent"})],
        ],
    );
    s.parents(&[merged(6, &after, &merge)]);
    s.timeline(
        "ForcePushes",
        6,
        &[&[], &[json!({"beforeCommit": {"oid": shared}})]],
    );
    s.fetch();

    assert_cut(&s.cut(), &shared, &["c1"]);
}

#[test]
fn a_chain_of_merged_parents_is_cut_above_the_last_of_them() {
    let s = Stack::new();
    let first = s.stacked();
    s.branch("feat/top", "child");
    let top = s.git(&["rev-parse", "HEAD"]);
    s.commit("t1");
    s.push("feat/top");
    let first_merge = s.squash_as("first");
    s.branch("child", &top);
    s.git(&["rebase", "-q", "--onto", "main", &first]);
    let rebased = s.git(&["rev-parse", "HEAD"]);
    s.push("child");
    let second_merge = s.squash_as("second");
    s.child_pr("main");
    s.timeline("BaseChanges", 7, &[&[json!({"oldBase": "child"})]]);
    s.headed(
        "child",
        &[merged_pr(8, "child", "main", &rebased, &second_merge)],
    );
    s.timeline("BaseChanges", 8, &[&[json!({"oldBase": "feat/parent"})]]);
    s.parents(&[merged_pr(6, "feat/parent", "main", &first, &first_merge)]);
    s.force_pushed(8, &[&top]);
    s.f.git(&[
        "fetch",
        "-q",
        "origin",
        "+refs/heads/main:refs/remotes/origin/main",
        "+refs/heads/feat/top:refs/heads/child",
    ]);
    s.f.git(&["checkout", "-q", "child"]);

    assert_cut(&s.cut(), &top, &["t1"]);
}

/// The middle PR's merge commit is only on its parent's branch, and each names the other's branch.
#[test]
fn a_middle_pr_merged_into_its_parents_branch_counts() {
    let s = Stack::new();
    let first = s.stacked();
    s.branch("feat/mid", &first);
    let mid = s.commit("m1");
    s.push("feat/mid");
    s.branch("child", &mid);
    s.commit("c1");
    s.push("child");
    s.branch("feat/parent", &first);
    s.git(&["merge", "-q", "--squash", &mid]);
    s.git(&["commit", "-qm", "mid-squashed"]);
    let into_parent = s.git(&["rev-parse", "HEAD"]);
    s.push("feat/parent");
    let merge = s.squash();
    s.delete("feat/mid");
    s.child_pr("main");
    s.timeline("BaseChanges", 7, &[&[json!({"oldBase": "feat/mid"})]]);
    s.headed(
        "feat/mid",
        &[merged_pr(8, "feat/mid", "feat/parent", &mid, &into_parent)],
    );
    s.parents(&[merged_pr(6, "feat/parent", "main", &into_parent, &merge)]);
    s.timeline("BaseChanges", 6, &[&[json!({"oldBase": "feat/mid"})]]);
    s.fetch();

    assert_cut(&s.cut(), &mid, &["c1"]);
}

#[test]
fn a_rewritten_open_parent_is_cut_at_its_old_head_onto_its_branch() {
    let (s, shared) = rewritten_open_parent();

    let out = s.run_onto("origin/feat/parent", &["--pr", "7"]);
    assert_cut(&out, &shared, &["c1"]);
    assert!(!stderr(&out).contains("--parent <that PR>"), "{out:?}");
}

#[test]
fn an_open_parent_does_not_count_onto_another_branch() {
    let (s, shared) = rewritten_open_parent();

    let out = s.cut();
    assert_refused(&out, 3, "#6");
    assert!(stderr(&out).contains(&guess(&shared)), "{out:?}");
}

#[test]
fn a_parent_merged_elsewhere_is_cant_tell() {
    let s = Stack::new();
    let shared = s.stacked();
    s.branch("release", "main");
    s.git(&["merge", "-q", "--squash", &shared]);
    s.git(&["commit", "-qm", "released"]);
    let merge = s.git(&["rev-parse", "HEAD"]);
    s.push("release");
    s.child_pr("feat/parent");
    s.parents(&[merged_pr(6, "feat/parent", "main", &shared, &merge)]);
    s.fetch();

    let out = s.cut();
    assert_refused(&out, 3, "is origin/main fetched?");
    assert!(stderr(&out).contains(&guess(&shared)), "{out:?}");
}

#[test]
fn no_merged_parent_is_cant_tell() {
    let (s, shared, merge) = merged_parent();
    let mut open = merged(6, &shared, &merge);
    open["merged_at"] = Value::Null;
    s.parents(&[open]);

    assert_refused(&s.cut(), 3, "#6");

    s.parents(&[]);
    assert_refused(&s.cut(), 3, "no parent PR");
}

#[test]
fn a_closed_pr_does_not_count_onto_its_branch() {
    let (s, _) = rewritten_open_parent();
    let after = s.git(&["rev-parse", "feat/parent"]);
    s.parents(&[closed_pr(6, "feat/parent", &after)]);

    let out = s.run_onto("origin/feat/parent", &["--pr", "7"]);
    assert_refused(&out, 3, "#6");
}

#[test]
fn onto_may_name_the_branch_by_its_full_ref() {
    let (s, shared) = rewritten_open_parent();
    s.f.git(&["branch", "feat/parent", "origin/feat/parent"]);

    for onto in ["refs/remotes/origin/feat/parent", "refs/heads/feat/parent"] {
        assert_cut(&s.run_onto(onto, &["--pr", "7"]), &shared, &["c1"]);
    }
}

#[test]
fn a_base_branchs_name_is_escaped_in_the_query() {
    let (s, shared, merge) = merged_parent();
    s.child_pr("feat/a&b");
    s.parents(&[]);
    s.headed("feat/a%26b", &[merged(6, &shared, &merge)]);

    assert_cut(&s.cut(), &shared, &["c1"]);
}

#[test]
fn an_open_pr_from_a_forks_branch_of_that_name_is_not_the_new_base() {
    let (s, shared) = rewritten_open_parent();
    let after = s.git(&["rev-parse", "feat/parent"]);
    let mut fork = open_pr(6, "feat/parent", &after);
    fork["head"]["repo"] = json!({"full_name": "someone/r"});
    s.parents(&[fork]);

    let out = s.run_onto("origin/feat/parent", &["--pr", "7"]);
    assert_refused(&out, 3, "#6");
    assert!(stderr(&out).contains(&guess(&shared)), "{out:?}");
}

/// GitHub's `head.repo` is null once a fork is deleted.
#[test]
fn an_open_pr_from_a_deleted_fork_is_not_the_new_base() {
    let (s, shared) = rewritten_open_parent();
    let after = s.git(&["rev-parse", "feat/parent"]);
    let mut fork = open_pr(6, "feat/parent", &after);
    fork["head"]["repo"] = Value::Null;
    s.parents(&[fork]);

    let out = s.run_onto("origin/feat/parent", &["--pr", "7"]);
    assert_refused(&out, 3, "#6");
    assert!(stderr(&out).contains(&guess(&shared)), "{out:?}");
}
