# Glossary

**Agent identity**: the GitHub App an agent acts as: the **author** App pushes, opens PRs and replies, the **reviewer** App posts reviews. Without them an agent acts as the user.

**Agent review check**: the required check, `agent-review`, by which the reviewer App says that an agent reviewed a PR's latest commit and nothing blocking is open.

**Baseline**: the tracked summary of a skill's or agent's eval results (pass rates, cost and turns, models, commit) that later results are compared against. In this repo it is a fixed bar: it moves only for new or edited cases, a new skill, or a drop the user accepts.

**Candidate**: an improvement to the agent setup that an agent suggested and that has no home yet (a lint rule, hook, skill, generator or `AGENTS.md` entry). It is open until it is implemented, filed or ignored, ticked in the brief, or 14 days old.

**Context budget**: the size limits CI enforces on text loaded into every agent session: bytes for the global `AGENTS.md`, characters for each hand-authored skill description.

**Daily eval run**: the scheduled measurement of `main` in this repo: the evals of each skill and agent that changed since it was last measured, compared with its baseline. Decided in ADR 23, not built yet (#28).

**Drift**: bookkeeping that no longer matches reality (a stale spec, a moved branch, a missing label). Repaired and mentioned, never a reason to refuse.

**Escape hatch**: an inline comment or attribute that suppresses one lint finding at one site, and must state its reason (`ast-grep-ignore: <rule-id> -- <reason>`, `@ts-expect-error -- <reason>`, `#[expect(<lint>, reason = "…")]`). A suppression without a reason is itself a finding.

**Eval gate**: the local step, in a repo that documents one, run once before a PR and once after its last fix if a fix touched what it covers. It reruns the evals a branch affects, compares them with their baselines, and blocks on a regression unless overridden. This repo has none (ADR 23).

**Eval history**: a machine's own record of every measurement: what was measured, when, the score and the verdict. It is what decides whether something changed since. Not built yet (#28).

**First-push verdict**: whether the first CI run of a PR passed, judged from its jobs. A cancelled run with a failed job is a fail; a cancelled run without one has no verdict.

**Follow-up**: something a run found that belongs outside its item, such as a comment for another issue or an idea for a rule. It waits for the user's choice and never holds up the PR.

**Gate**: a named point where automation stops until a stated condition is met, placed before an action that leaves the machine or can't be undone. The done-gate, which checks an agent's work rather than a request, is the one exception.

**Global skill**: a skill installed for every repo on a machine, the hand-authored ones from `skills/` or a pinned third-party set. The daily eval run covers the hand-authored ones in this repo.

**Green stamp**: the working-tree hash (tracked files plus untracked, non-ignored ones) a full `bin/check` writes into the worktree's git dir when it exits 0. The done-gate compares against it; a partial `bin/check <job>` writes none. The done-gate also still accepts the **eval-due record**, the same hash in a second file, which `bin/check` here no longer writes.

**Held-out case**: an eval case kept out of normal iteration, so a skill or agent is not tuned to it; only the daily eval run, an eval gate and baselines run it.

**Main**: the session that planned an item shipping as several PRs. It starts a session per part, follows them and closes the item.

**Outlier run**: a session that cost over $20, or a subagent that took over 50 turns. Worth a post-mortem, not necessarily a fault.

**Override**: the user's instruction to skip, force or resume a step despite a gate or rule, recorded with its reason when an agent carries it out.

**Part**: one PR's share of a plan that ships as several, with its own spec, branch, planner page and session. It can wait for another part to be ready, merged or deployed.

**PR approval**: the user's approval of a PR on GitHub, after which GitHub merges it. It covers the commit it was given on; a later push needs a new one. Not the spec approval, which comes before the build.

**PR loop**: the rounds of review and fixes an agent runs on its own open PR, with a fixed limit, until nothing blocking is open.

**PR scorecard**: the weekly table of how merged agent-made PRs went (first-push verdict, review, cost, messages, reverts), built from one saved record per PR and the sessions and typed messages behind it.

**Production check**: the checks agreed in a spec, run against the deployed change. A change is done when they pass, not when it merges.

**Project skill**: a skill in a repo's own `.agents/skills/`, which ships with that repo. `skill-evals` runs its evals and its eval gate there.

**Repeated denial**: three or more guard denials by one rule, in one agent's run, within 10 minutes, not counting those marked as false positives. A possible attempt to get around the rule.

**Spec approval**: the user's one approval of an item. It covers everything on that item's branch and PR, or on each part's, up to ready for the user's PR approval, and nothing beyond.

**Starter rules**: the lint rules on from day one for a stack, because every agent makes those mistakes without being corrected first (type escapes in TypeScript, `unwrap` and reasonless `#[allow]` in Rust). Kept in `lint-rules/<stack>/`.

**Verify contract**: the two commands every adopting repo exposes, `bin/check-fast [files…]` (is what I touched obviously broken, in seconds) and `bin/check [job…]` (is this mergeable). Exit code is the verdict; CI calls the same commands.
