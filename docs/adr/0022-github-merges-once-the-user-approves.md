# 22. GitHub merges a PR once the user approves it

- Status: accepted
- Date: 2026-12-25
- Context: #1070, part of #956. Amends [ADR 9](0009-agents-block-only-at-named-gates.md) and [ADR 15](0015-spec-approval-covers-the-run-to-a-merge-ready-pr.md), which left the merge itself to the user. Builds on the two Apps of [ADR 18](0018-agents-act-on-github-as-two-apps.md).

## Context

Every PR waited for the user twice: to be read, and to be merged. Only `ci` was required, so nothing on GitHub recorded that the user had agreed, and nothing but a written rule kept an agent from merging.

## Decision

- **The user approves, GitHub merges.** The default branch requires `ci`, a passing `agent-review` check for the latest commit, and the code owner's approval. An agent switches on auto-merge when its PR is ready, and GitHub merges when all three hold.
- **The approval is GitHub's own code-owner rule.** `CODEOWNERS` gives every file to the user, and a push drops an earlier approval. GitHub reads `CODEOWNERS` from the base branch, so a PR can't exempt itself.
- **The number of required approvals is 0.** The code-owner rule still blocks a PR by the author App. With 1, a PR the user opens could never merge, since nobody can approve their own.
- **`agent-review` counts only from the reviewer App.** The rule names that App, so a check or status of the same name from anyone else is ignored.
- **Agents switch on auto-merge with one command.** It refuses unless the rules are live on the PR's base, the author App opened the PR, and the latest commit's review is clean and covered that base or the same diff. The guard asks the user before the `gh` commands that would merge, approve or change the rules another way; [ADR 5](0005-agent-rules-enforced-by-a-pretooluse-guard.md) lists what gets through.
- **Low-risk PRs will merge without the approval,** as a second step: paths that `CODEOWNERS` leaves without an owner. Until that ships, every PR by an agent needs the user.

## Considered options

- **A risk check in Actions that runs again on approval.** A PR can edit the workflow that judges it, and an approval doesn't start a workflow from the base branch.
- **The reviewer App approves in the user's place.** Tested: GitHub doesn't count its approval without write access to code.
- **An admin bypass for the user.** Agents on the same machine share that login (removed in #991).

## Consequences

- **A PR under the user's own login merges without an approval** once its checks pass, because its author is the code owner. Auto-merge is never switched on for one, but an agent acting as the user could merge it. The guard asks first; that is a safeguard against mistakes, not protection (ADR 18).
- Every PR needs an agent's review of its latest commit, including one opened by hand.
- The scheduled Claude update holds both App keys on GitHub, in an environment only `main` can use.
- PRs are tested against the `main` they branched from, so two that pass alone can still break it together. Nothing deploys on merge.
- When the laptop is off nobody posts `agent-review`, so new commits wait.
