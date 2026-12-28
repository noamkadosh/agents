//! `merge-gate` (ask), through the built binary.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration-test helpers sit outside #[test] fns, so clippy treats them as production; a failed setup should fail the test"
)]
#[expect(
    dead_code,
    reason = "helpers shared across test crates; not every crate uses all"
)]
mod common;
use common::Guard;

const DIRECT: &str = "merge the PR now";
const ADMIN: &str = "skipping the repo's merge rules";
const AUTO: &str = "switch on auto-merge by hand";
const APPROVE: &str = "approve a PR";
const CHECK: &str = "`agent-review` check by hand";
const RULES: &str = "change the repo's merge rules or settings";

fn bash(guard: &Guard, command: &str) -> common::Output {
    guard.hook("Bash", serde_json::json!({ "command": command }), None)
}

fn asks(question: &str, commands: &[&str]) {
    let guard = Guard::new();
    for command in commands {
        let out = bash(&guard, command);
        assert_eq!(out.decision().as_deref(), Some("ask"), "{command}");
        let reason = out.reason();
        assert!(reason.contains("merge-gate"), "{command}: {reason}");
        assert!(reason.contains(question), "{command}: {reason}");
        assert!(reason.contains("`pr-loop`"), "{command}: {reason}");
        assert!(reason.contains("approves"), "{command}: {reason}");
    }
}

#[test]
fn a_direct_merge_asks() {
    asks(
        DIRECT,
        &[
            "gh pr merge",
            "gh pr merge 5 --squash",
            "gh -R o/r pr merge 5",
            "gh pr -R o/r merge 5",
            "/usr/bin/gh pr merge 5",
            "gh pr merge 5 --disable-auto=false",
            "gh pr merge 5 --body --disable-auto",
            "gh api -X PUT repos/o/r/pulls/5/merge",
            "gh api --method PUT /repos/o/r/pulls/5/merge",
            "gh api --method=put repos/{owner}/{repo}/pulls/5/merge",
            "gh api -XPUT https://api.github.com/repos/o/r/pulls/5/merge",
            "gh api repos/o/r/pulls/5/merge -f merge_method=squash",
            "gh api repos/o/r/pulls/5/merge --input body.json -X PUT",
            "R=o/r; gh api -X PUT repos/$R/pulls/5/merge",
            "gh api -X PUT \"repos/$SLUG/pulls/$PR/merge\"",
            "gh api repos/o/r/merges -f base=main -f head=feature",
            "gh api graphql -f query='mutation { mergePullRequest(input: {pullRequestId: \"x\"}) { clientMutationId } }'",
            "gh api graphql -f query='mutation($id: ID!) { m: mergeBranch (input: {}) { clientMutationId } }'",
        ],
    );
}

#[test]
fn skipping_the_rules_asks() {
    asks(
        ADMIN,
        &[
            "gh pr merge 5 --admin",
            "gh pr merge --squash --admin 5",
            "gh pr merge 5 --auto --admin",
        ],
    );
}

#[test]
fn switching_auto_merge_on_by_hand_asks() {
    asks(
        AUTO,
        &[
            "gh pr merge 5 --auto --squash",
            "gh api graphql -f query='mutation { enablePullRequestAutoMerge(input: {}) { clientMutationId } }'",
        ],
    );
}

#[test]
fn an_approval_asks() {
    asks(
        APPROVE,
        &[
            "gh pr review 5 --approve",
            "gh pr review -a",
            "gh pr review 5 -ab ok",
            "gh pr -R o/r review 5 --approve --body 'looks good'",
            "gh api repos/o/r/pulls/5/reviews -f event=APPROVE",
            "gh api -X POST repos/o/r/pulls/5/reviews -F event=approve -f body=ok",
            "gh api repos/o/r/pulls/5/reviews/9/events -f event=APPROVE",
            "gh api graphql -f query='mutation { addPullRequestReview(input: {event: APPROVE}) { clientMutationId } }'",
            "gh api graphql -f query='mutation($e: PullRequestReviewEvent!) { submitPullRequestReview(input: {event: $e}) { clientMutationId } }' -f e=APPROVE",
        ],
    );
}

#[test]
fn posting_the_review_check_by_hand_asks() {
    asks(
        CHECK,
        &[
            "gh api repos/o/r/check-runs -f name=agent-review -f head_sha=abc",
            "gh api -X PATCH repos/o/r/check-runs/7 -f conclusion=success",
            "gh api repos/o/r/check-runs --input check.json",
            "gh api repos/o/r/check-runs -f name=$NAME -f head_sha=abc",
            "gh api repos/o/r/statuses/abc -f state=success -f context=agent-review",
            "gh api repos/o/r/statuses/abc --input status.json",
            "gh api graphql -f query='mutation { createCheckRun(input: {name: \"agent-review\"}) { clientMutationId } }'",
        ],
    );
}

#[test]
fn writing_merge_rules_or_settings_asks() {
    asks(
        RULES,
        &[
            "gh api --method POST repos/{owner}/{repo}/rulesets --input - <<'EOF'\n{}\nEOF",
            "gh api -X DELETE repos/o/r/rulesets/12",
            "gh api -X PUT orgs/o/rulesets/12 --input rules.json",
            "gh api repos/o/r/rulesets -f name=x",
            "gh api -X DELETE /repos/o/r/rulesets/12",
            "gh api -X DELETE https://api.github.com/repos/o/r/rulesets/12",
            "gh api -X PUT /orgs/o/rulesets/12 -f name=x",
            "gh api -X DELETE https://api.github.com/repos/o/r/branches/main/protection",
            "gh api -X DELETE repos/$SLUG/rulesets/12",
            "gh api -X DELETE \"repos/$SLUG/branches/main/protection\"",
            "gh api -X DELETE \"repos/$OWNER/$REPO/rulesets/12\"",
            "gh api -X DELETE \"$BASE/rulesets/12\"",
            "gh api -X DELETE repos/$(gh repo view --json nameWithOwner -q .nameWithOwner)/rulesets/12",
            "gh api -X DELETE repositories/123/rulesets/12",
            "gh api -X PUT repos/o/r/branches/main/protection --input p.json",
            "gh api -X DELETE repos/o/r/branches/release/1/protection/required_status_checks",
            "gh api --method PATCH repos/{owner}/{repo} -F allow_auto_merge=true",
            "gh api -XPATCH repos/o/r -F delete_branch_on_merge=true -f description=x",
            "gh api -X PATCH repos/$SLUG --input settings.json",
            "gh api -X PATCH repositories/123 -F allow_squash_merge=false",
            "gh repo edit --enable-auto-merge",
            "gh repo edit o/r --enable-merge-commit=false",
            "gh repo edit --enable-squash-merge --delete-branch-on-merge",
            "gh repo edit --allow-update-branch",
            "gh api graphql -f query='mutation { createRepositoryRuleset(input: {}) { clientMutationId } }'",
            "gh api graphql -f query='mutation { deleteBranchProtectionRule(input: {}) { clientMutationId } }'",
        ],
    );
}

#[test]
fn the_apps_and_wrappers_ask_too() {
    asks(
        DIRECT,
        &[
            "as-agent author gh pr merge 5",
            "as-agent reviewer -- gh pr merge 5",
            "bash -c 'gh pr merge 5'",
            "sh -c 'cd /tmp && gh pr merge 5'",
            "env GH_TOKEN=x gh pr merge 5",
            "GH_TOKEN=x timeout 30 gh pr merge 5",
            "rtk gh pr merge 5",
            "rtk proxy gh pr merge 5",
            "rtk run 'as-agent author gh pr merge 5'",
            "sudo -u me gh pr merge 5",
            "nix develop -c gh pr merge 5",
            "git push && gh pr merge 5 | cat",
            "out=$(gh pr merge 5 2>&1)",
            "for p in 1 2; do gh pr merge $p; done",
            "bash <<'EOF'\ngh pr merge 5\nEOF",
        ],
    );
}

#[test]
fn normal_work_and_mentions_pass() {
    let guard = Guard::new();
    for command in [
        "gh pr merge 5 --disable-auto",
        "gh pr merge --help",
        "gh pr view 5 --json reviews,mergeStateStatus",
        "gh pr checks 5 --watch",
        "gh pr create --fill",
        "gh pr review 5 --comment -b 'gh pr merge --admin'",
        "gh pr review 5 --request-changes --body -a",
        "gh pr review 5 -c -b approve",
        "gh pr review 5 -rbaaa",
        "gh ruleset list",
        "gh ruleset view 12",
        "gh ruleset check main",
        "gh repo view --json autoMergeAllowed",
        "gh repo edit --description 'allow merge' --add-topic x",
        "gh api repos/o/r",
        "gh api repos/o/r/rulesets",
        "gh api -X PUT repos/o/r/contents/rulesets/main.json -f message=x",
        "gh api repos/o/rulesets/issues -f title=x",
        "gh api repos/o/r/contents/branches/x/protection -X PUT -f message=x",
        "gh api graphql -f query='mutation($b: String!) { addPullRequestReviewThreadReply(input: {body: $b}) { clientMutationId } }' -f b='calls mergePullRequest(input) here'",
        "gh api graphql -f query='mutation { addComment(input: {}) { clientMutationId } }' -f body='createCheckRun(input) and updateRepositoryRuleset(input)'",
        "gh api repos/o/r/rulesets/12 --jq .rules",
        "gh api repos/o/r/branches/main/protection",
        "gh api repos/o/r/pulls/5/merge",
        "gh api repos/o/r/pulls/5/reviews --paginate",
        "gh api -X GET repos/o/r/commits/abc/check-runs -f check_name=agent-review",
        "gh api repos/o/r/commits/abc/statuses",
        "gh api repos/o/r/pulls/5/reviews -f event=COMMENT -f body=APPROVE",
        "gh api repos/o/r/pulls/5/reviews -f event=REQUEST_CHANGES",
        "gh api \"repos/$SLUG/pulls/$PR/reviews\" --input /tmp/review.json",
        "gh api repos/o/r/pulls/5/comments/9/replies --method POST -f body='gh pr merge'",
        "gh api repos/o/r/check-runs -f name=lint -f head_sha=abc",
        "gh api repos/o/r/statuses/abc -f state=success -f context=ci",
        "gh api -X PATCH repos/o/r -f description=x",
        "gh api -X PATCH repos/o/r/pulls/5 -f title=rulesets",
        "gh api graphql -f query='query { repository(owner: \"o\", name: \"r\") { rulesets(first: 5) { nodes { name } } } }'",
        "gh api graphql -f query='mutation { disablePullRequestAutoMerge(input: {}) { clientMutationId } }'",
        "gh api graphql -f query='mutation { addPullRequestReview(input: {event: COMMENT}) { clientMutationId } }'",
        "gh api graphql -f query='{ __type(name: \"mergePullRequest\") { name } }'",
        "pr-loop post --result /tmp/r --review /tmp/v",
        "pr-loop auto-merge 5",
        "git commit -m 'run gh pr merge 5 --admin later'",
        "rg \"gh pr merge\" docs",
        "echo gh pr merge 5",
        "cat <<'EOF' > notes.md\ngh pr merge 5\ngh pr review --approve\nEOF",
        "git commit -F - <<EOF\ngh pr merge 5\nEOF",
    ] {
        let out = bash(&guard, command);
        assert!(out.is_allow(), "{command}: {}", out.stdout);
    }
}
