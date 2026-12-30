# Skill evals in this repo

**This repo has no eval gate: run none before a PR or after its fixes**, whatever the branch
touches and whatever a workflow says about gates. Other repos keep their gate ("Another repo",
below). The runner and its commands are in `README.md` ("Skill evals").

A daily run on `main` is decided ([ADR 23](../adr/0023-skill-evals-run-daily-on-main.md)) but not
built yet: it comes with later parts of #28. Until then `main` is measured only by hand, when the
user asks, so never tell the user that a daily run will catch something.

## On a PR

`node evals/run.mjs validate` is free and offline, and PR CI runs it through `bin/check`.

- **Outdated baseline** (exit 20): expected after editing cases. `bin/check` passes and CI warns.
  Nothing is due: leave the baseline as it is in a skill PR.
- **Broken eval data** (exit 4): fails CI. Fix it.
- Never edit a baseline by hand. When you delete a skill, an agent or its evals, delete its baseline too.

## New or edited cases

Run just those, once, to see whether they work. The result is information and blocks nothing.
An agent's name works wherever a skill's does.

```sh
OUT="$(mktemp -d)/cases"
node evals/run.mjs run "$OUT" <name>:<id> [<name>:<id> ...]
node evals/run.mjs grade "$OUT"
node evals/run.mjs report "$OUT"
```

- Name every case: with no selector, `run` runs every skill.
- Give `grade` no selector. It grades what is in `$OUT` and does not take `<name>:<id>`.
- Held-out cases stay out: pass no `--held-out`. Without it a held-out id selects nothing,
  with no message.

## Measuring `main` by hand

Only when the user asks. This stands in until the daily run is built: it runs each skill 3 times
(roughly $5-30 notional each) and calls a mean below the baseline's minimum a regression.

In a checkout with nothing uncommitted or untracked, at `origin/main` after a fetch:

```sh
OUT="$(mktemp -d)/gate"
node evals/run.mjs gate "$OUT" --base <last-measured-commit> --auto-targeted
```

Nothing records the last measured commit: ask the user for it, and tell them which commit you
measured. Don't work one out from the baselines: edits merged before a baseline moved may never have
been measured, and the gate would skip them without a word.

`--auto-targeted` runs only the skills and agents edited since then; `gate.md` lists the affected
ones it did not run. An edit to `global/AGENTS.md` reaches every skill and agent, and this command
does not measure that reach. Doing so takes `--confirm-full` in place of `--auto-targeted` (a little
over $200): ask first.

| Exit | Meaning | Do |
| --- | --- | --- |
| 0 | Passed, nothing was edited so nothing ran, or a regression was overridden | Move baselines, below |
| 1 | Regression, or a skill or agent missing graded runs (`incomplete`) | Stop. Regression: below. Incomplete: offer a rerun; an override does not cover it |
| 2 | Usage error (bad `--base`, bad arguments) | Fix the command |
| 3 | Only `global/AGENTS.md` calls for a run; nothing ran | Ask the user |
| 4 | Invalid eval data, a setup error or an internal error | Fix the cause; do not proceed |

### Move baselines

A baseline moves only for new or edited cases, a new skill or agent, or a drop the user accepts.
The `refresh` list in `gate.md` also names improvements: leave those. A `cases changed` verdict
compares no scores, so before moving that baseline, show the user its old pass rate (in the baseline
file) and the new one.

```sh
node evals/run.mjs baseline "$OUT" <name> [<name> ...]
```

For new or edited cases and new skills this keeps the gate's 3 runs, if run from the same
unchanged checkout; an accepted drop runs 3 fresh. It refuses a name without 3 clean graded runs
of every case (exit 1): rerun it. Commit `evals/baselines/` in a PR of its own, with `gate.md` in
the body.

## A regression on `main`

Stop and ask the user. Never rerun, override or fix it unasked, and never spawn a debugger on it.
The choices:

- **Fix it** in a new PR.
- **Accept the drop**, with the user's reason: move that baseline (above) and put the reason in
  its PR body. `--override "<reason>"` records it in `gate.md`, but only by running the gate
  again.

## Held-out cases

Runner output (the console, `report`, `gate.md`, `gate.json`, baselines) shows a held-out case by
id only. The files the grader works from in the out dir still hold its text, under
`<skill>/run-N/`:

- `<id>/output.md` and `<id>/transcript-*.jsonl`
- `<id>/grade.json`, and `grade-raw.txt` when a grade did not parse
- `<id>/cwd/`, `<id>/fx/` and `<id>/scratch/`, where the case's run had them

The sessions' own transcripts under `~/.claude/projects/` hold it too, the grader's in full.
Never open or search any of these; read the out dir through `report`, `gate.md` and `gate.json`.

## Another repo

The gate covers a repo's own skills once the repo has:

1. `.agents/skills/<name>/evals/evals.json`, the cases for a skill (rules in
   `README.md`, "Skill evals").
2. An `AGENTS.md` that names the eval gate. The workflow skills run a gate only when the repo
   documents one.
3. `.agents/evals/baselines/`, committed. `skill-evals baseline` writes it.

In `AGENTS.md`:

```md
### Eval gate

A branch that touches `.agents/skills/` or `AGENTS.md` runs the skill eval gate once before its
PR, and once after the last fix on the open PR if a fix touched them. See
`docs/agents/eval-gate.md`.
```

In `docs/agents/eval-gate.md`:

````md
# Skill eval gate

Once before a PR, when the branch touches `.agents/skills/` or `AGENTS.md`. On an open PR, once
more after the last fix if a fix touched either; a plain rebase does not count.

```sh
OUT="$(mktemp -d)/gate"
skill-evals gate "$OUT" --base origin/main
```

- Exit 0: go on below.
- Exit 1: a regression, or missing graded runs (`incomplete`). Stop and ask, and spawn no
  debugger on it. Never rerun or pass `--override "<reason>"` unasked; an override does not cover
  `incomplete`.
- Exit 3: nothing ran. Ask before `--confirm-full`, `--auto-targeted` or naming skills.
- Exit 2 or 4: fix the command, setup or eval data.

Never pick a targeted run (`--auto-targeted` or named skills) unasked. Its `gate.md` lists what
did not run; keep that list in the PR body.

After exit 0:

1. If `gate.md` lists baselines to refresh, run `skill-evals baseline "$OUT" <skill> ...`,
   rerun it if it exits 1, and commit `.agents/evals/baselines/`.
2. Run `skill-evals validate`. Run it last: a baseline made stale by edited cases fails it
   until step 1.
3. Paste `$OUT/gate.md` into the PR body as its own section. A later run replaces that section.

Never open or search an `evals/held-out.json`, the case folders under `$OUT` or the runner
sessions' transcripts; read results through `skill-evals report`, `gate.md` and `gate.json`.
````

## DRY_RUN

Under `DRY_RUN=1`, run no paid eval command; report `[DRY_RUN] would: <command>`.
