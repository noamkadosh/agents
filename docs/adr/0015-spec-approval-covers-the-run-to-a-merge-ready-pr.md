# 15. Spec approval covers the run up to a merge-ready PR

- Status: accepted, amended by [ADR 21](0021-one-plan-ships-as-several-prs-one-session-each.md) (an item that ships as several PRs) and [ADR 22](0022-github-merges-once-the-user-approves.md) (merging)
- Date: 2026-12-23
- Context: #1030. Amends [ADR 9](0009-agents-block-only-at-named-gates.md), which counted on a publish approval.

## Context

`feature-development` asked twice: for the spec, and before anything left the machine. With a review loop on the open PR, the PR skills would add up to nine more questions. The user wants to approve once and come back to a PR that is ready to merge.

## Decision

- **Approving a spec authorises everything on that item's own branch and PR:** pushing, opening the PR, posting reviews, replying and pushing fixes. The publish page becomes information.
- **It does not cover** approving the PR, deploying, or anything posted on other issues. Those wait for the user.
- **Four things still stop a run:** work outside the approved spec, checks that still fail after two fixes and a diagnosis, blocking findings left after the rounds before the PR, and a skill eval gate that reports a regression or can't finish without the user's choice.
- **The approval is recorded by the planner when the click arrives,** and the push guard relies on that record. An agent can't move a plan forward on its own word.
- **The user's deployment is a click.** When it has succeeded on every target the change needs, it wakes the session for the read-only production check, as an approval wakes it for the build. The planner's timer only reads GitHub to keep the page right and to catch a deployment that wasn't reported.

## Considered options

- **Keep the publish gate.** It catches a spec that drifted during the build, at the cost of a stop in every run.
- **Ask before each push on the PR.** Up to three more stops, for changes the user sees on the PR anyway.

## Consequences

- The user's merge (since ADR 22, their approval) replaces the publish gate as the safety net for a wrong judgement about scope.
- Unmerged work becomes visible on GitHub before the user has read it. For a public repo that is publication.
- `quick-change` keeps its gate, since it has no spec to approve.
- #956 can add a risk tier to the same approval.
