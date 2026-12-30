# 4. Skill evals gate the PR locally, against tracked baselines

- Status: accepted
- Date: 2026-12-18
- Context: #954.
- Amended: 2026-12-22, [ADR 12](0012-project-skills-use-the-same-eval-gate.md) widens the gate to project skills in any repo.
- Amended: 2026-12-22 (#1021), see [Amendment](#amendment-2026-12-22-agent-definitions-have-their-own-cases).
- Amended: 2026-12-23 (#1030): the gate also runs once more after the last fix on an open PR, if a fix touched what it covers, and not after each fix.
- Amended: 2026-12-29 (#28): [ADR 23](0023-skill-evals-run-daily-on-main.md) replaces the gate before each PR in this repo with a daily run on `main`, and changes the number of runs, what counts as a regression and when a baseline moves.

## Context

The skill evals from #950 run only when someone remembers to, once per case, graded by the model under test, with nothing kept to compare against. Every assertion passes today, so pass rate alone cannot show that an edit helped. CI holds no credentials (ADR 0002), and eval sessions load the installed agent setup rather than the branch's, so an `AGENTS.md` edit was not measured until after a rebuild.

## Decision

- **A tracked baseline per skill**: a small summary (runs, run and grader models, commit, pass rate per case and per skill with min and max, median cost and turns) under the eval runner's folder. Raw outputs stay untracked.
- **Repeated runs**: 3 per case, in the gate and for a baseline, so a skill's first gate can become its baseline with no extra runs.
- **A local gate before the PR, on the subscription, not CI.** It runs the skills whose folder changed since the base; `global/AGENTS.md` or an agent definition change runs every skill, after the user says yes to the stated cost (agent definitions: replaced by the [amendment](#amendment-2026-12-22-agent-definitions-have-their-own-cases)). It covers the global setup in this repo only.
- **What counts**: a skill below its baseline's minimum pass rate is a regression and **blocks** the PR, unless overridden with a reason that goes in the PR body. While a skill is at 100% its pass rate only guards, and lower median cost or turns beyond the baseline's spread is the improvement; below 100%, a higher pass rate is one too. Worse cost or turns is reported, never blocking.
- **The baseline moves in the same PR** as an improvement, a change to the skill's cases, or an override.
- **The grader is pinned apart** from the model under test (opus grading, sonnet running, by default).
- **The runner loads the branch's `global/AGENTS.md`**, not the installed one, for every run, so baselines and gates measure the same thing.
- **Held-out cases** live in their own file per skill, run by the gate and baselines, skipped in normal iteration.

## Consequences

- An `AGENTS.md` change costs a full suite three times over, which is why it asks first. An agent-definition change did too, until the [amendment](#amendment-2026-12-22-agent-definitions-have-their-own-cases).
- Nothing enforces the gate except the skills that call it; a PR opened by hand skips it.
- Held-out cases are readable by any session until #951's guards cover them.
- Run-to-run and grader noise is unmeasured; the block line (below the baseline minimum) is deliberately wide until baselines show the real spread.
- Changing a skill's cases makes its old baseline incomparable, so the gate refreshes rather than compares; a reviewer sees both in the diff.

## Amendment 2026-12-22: agent definitions have their own cases

Context: #1021. A skill eval session cannot start subagents and never loads the agent definitions, so running every skill after an agent-definition edit spent a full suite on runs that could not see the edit.

- **An agent definition is a unit of its own**, with cases and a tracked baseline like a skill. Its case runs that one agent directly, from the branch's definition, with the model and effort the definition pins.
- **An agent-definition edit runs that agent's cases**, not every skill, and needs no confirmation. This replaces the agent-definition half of "what runs" above. An edited agent with no cases is named in the gate's section as not measured; it does not block.
- **`AGENTS.md` still reaches everything**, agents with cases included, and still asks first.
- **The grader stays Opus for agents too**, even one pinned to Opus such as `reviewer`. This is an exception to "the grader is pinned apart": running `reviewer` on another model would not test what is used, and a weaker grader was judged the worse trade. Read a pass rate for an Opus agent knowing the grader may share its blind spots; agent cases use assertions that match a planted fact, which leaves little to judge.
