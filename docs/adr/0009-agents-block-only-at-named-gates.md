# 9. Agents block only at named gates, never over process

- Status: accepted, amended by [ADR 15](0015-spec-approval-covers-the-run-to-a-merge-ready-pr.md) (the publish approval) and [ADR 22](0022-github-merges-once-the-user-approves.md) (merging)
- Date: 2026-12-22
- Context: #975; governs the unattended setup (#956) and the Restate workflows (#977). Builds on the eval gate in [ADR 4](0004-skill-evals-gate-locally-against-tracked-baselines.md) and the guard in [ADR 5](0005-agent-rules-enforced-by-a-pretooluse-guard.md).

## Context

Agent Smith (#801), the previous delivery controller, was retired partly because working with it felt like fighting it: it refused requests outright, with a different reason each time. The user's diagnosis is that the model was asked to judge compliance, and a model given many must-rules applies them far beyond their intent. The history does not record that cause, but it does hold the kind of rule that produces it: malformed workflow requests had to stop and never fall through to ad hoc work.

An audit found milder forms of the same thing in the current skills: stopping because a branch exists, because a commit id changed in a rebase, or because no tracker is configured. Some skill evals expected those refusals.

## Decision

1. **A request is never refused for process or bookkeeping reasons.** Agents block only at a gate: before an action that leaves the machine or can't be undone. Separately, code may deny a specific local *command* that destroys work, touches state other sessions share, exposes protected data or breaks a tooling convention, provided the denial names an allowed way to do the same job. Two checks on agents rather than on requests also stay: the role limits of read-only agents (ADR 5), and the done-gate that sends a developer agent back once when its work is unchecked ([ADR 6](0006-verify-contract-bin-check-and-check-fast.md)). Every refusal names its gate or rule and how to get past it.
2. **Drift is repaired, not rejected.** A stale spec, a moved branch or a missing label is mentioned, repaired and passed. Two cases still stop: work that is really gone or uncommitted, and a change to what the user approved. A spec edited after approval asks again only when its scope, requirements or acceptance criteria moved.
3. **A workflow is a fast lane, not the only lane.** A request that fits no workflow is done as ad hoc work.
4. **The user can skip, force or resume any step.** The agent does it and records the reason: in the run's handoff if there is one, then in the PR body. A command the user runs in their own terminal needs no record. Asking one question whose answer only the user has is not a refusal.
5. **Hard limits live in code or GitHub rulesets.** Prompts guide. A prompt may ask for a stop at an outward action, but it is not counted as protection.
6. **Over-refusal is tested.** Skills carry eval cases whose right outcome is that the work got done, and guard rules carry fixtures that must pass.

**Where an override does not reach the agent.** The guard gives agents no way past a denial, because an override an agent can trigger is one it can trigger unasked. The user overrides by running the command in their own terminal, and the denial says so where that makes sense: not for mail, held-out cases, a commit with a secret in it, or a read-only agent, whose caller can do the work instead. Approving a PR stays with the user; GitHub merges it after that (ADR 22). Where a repo doesn't have those rules the user merges too, and the agent hands over the exact command.

## Considered options

- **"Local work is never refused", literally.** It would have removed most of ADR 5's local rules, which stop real damage and never judge a request.
- **A one-time guard pass the user grants.** Smoother, but a new feature that itself needs guarding. Worth revisiting if running commands by hand becomes frequent.
- **Letting pushes through when a plan has no `branch`.** Kept failing closed as ADR 5 decided: it protects an outward action, and the agent can clear it by recording the branch.

## Consequences

- An agent now judges whether a spec edit changed scope, and can judge wrongly. The publish gate is the backstop.
- Principle 5 holds for `main` since 2026-12-23: the ruleset requires `ci`, blocks deletion and force pushes, and has no bypass. An agent using the user's admin login can still edit the ruleset (#1070).
- The eval gate, spec approval and publish approval are asked for by prompts, so they are guidance by this ADR's own terms, except where the guard holds a push.
- The skills and the global `AGENTS.md` adopted this in a second change, after #957, since both change the same text.
- Requests that match no skill can't be covered by evals yet: the runner always tells the agent that a skill applies.
