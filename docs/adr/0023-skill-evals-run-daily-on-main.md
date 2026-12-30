# 23. Skill evals run daily on main, not before every PR

- Status: accepted
- Date: 2026-12-29
- Context: #28. Amends [ADR 4](0004-skill-evals-gate-locally-against-tracked-baselines.md): when evals run, how many runs, what counts as a regression, and when a baseline moves. [ADR 12](0012-project-skills-use-the-same-eval-gate.md) still holds for project skills.

## Context

The eval gate ran 3 times per affected skill before every PR, and again after its last fix. From run records on disk, that cost about $180 a day at API prices over the six days to 2026-12-28, which is usage that development needs. The verdicts were mostly noise: 19% of comparisons said "regression", about what the rule gives for a skill that did not change. Improvements, often just a slightly cheaper run, each asked for 3 more runs.

## Decision

- **No paid evals before a PR in this repo.** A PR runs the free `validate`. Its author runs new or edited cases once, for information.
- **One run a day on `main`, for what changed.** A skill or agent is measured when the content it is tested with differs from its last measurement. With no change, nothing is spent.
- **One run first, then two more only if the score is low.** All three together decide.
- **Low means below the baseline by more than normal variation:** two standard deviations of a pass rate with that many assertions, `2 × sqrt(p(1−p)/n)`, and never less than two assertions. `p` is the baseline's mean and `n` the assertions compared.
- **Only unchanged cases are compared**, each recognised by its own hash, so editing one case no longer hides a drop in the others.
- **The baseline is a fixed bar.** It moves for a new or edited case, a new skill, or a drop the user accepts. A better score is reported and does not raise it. Daily scores go to a local history, not the repo.
- **`global/AGENTS.md` is measured on its own schedule,** by a full pass at most once a week, because an edit to it reaches every skill.
- **Machines install only what passed.** The run moves the branch `evals-passed` forward when no skill is below its bar or unmeasured, and a machine's configuration follows that branch. A commit whose `global/AGENTS.md` still waits for the weekly pass counts as passed, and is reported as not yet measured.
- **Project skills keep their gate** and get the same command to run on demand. It is not scheduled for them.

## Considered options

- **A coordinator that merges runs across open branches.** It would test a combination that changes with every push, and a failure would not say which branch caused it. `main` already does the merging.
- **The daily run with 3 runs each.** Running each skill at most once a day would have saved only about a third.
- **A baseline PR after every run.** Every PR needs a review and the user's approval, and a bar that follows yesterday's score lets quality slip without ever being flagged.
- **Finding changes by commit.** Squash merges leave a branch's commit out of `main`, and content that was reverted would be paid for again.

## Consequences

- A regression can reach `main`. It stays off machines that follow `evals-passed`.
- One skill below its bar holds back every update until it is fixed or the drop is accepted.
- By simulation, an unchanged skill gets the two extra runs about 4% of the time and a false alarm about 0.5%. A drop of three times the normal variation is caught about 77% of the time. A smaller one can be missed until the skill is next measured.
- Several merges in one day can blur which one caused a drop. The report lists them.
- Nothing goes red when the daily run stops happening, so an overdue run has to be reported.
- Not detected: a change to another skill that a run loads, and a new version behind the model names or the `claude` CLI.
