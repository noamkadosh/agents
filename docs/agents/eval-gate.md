# Skill eval gate

A local check that runs the skill and agent evals for what a branch changed and compares them
with tracked baselines, once before the PR and once more after its last fix if a fix touched what it
covers. The runner and its
commands are in `README.md` ("Skill evals"); this page is the procedure to follow
in this repo. Other repos use the installed `skill-evals` command ("Another repo", below).

## When it applies

The branch touches the global agent setup: a skill folder under `skills/`,
`global/AGENTS.md`, an agent definition under `agents/`, or an agent's cases
under `evals/agents/`. Otherwise skip it silently. CI runs no eval session.

| Edited | Runs | Asks first |
| --- | --- | --- |
| A skill folder | That skill | No |
| An agent definition or its cases, for an agent with cases | That agent | No |
| An agent with no cases: its definition edited, or its cases just deleted | Nothing; named as not measured, does not block | No |
| A definition another agent with cases delegates to (`scout`, for `reviewer`) | As above; an agent using it that does not run is named, and is neither selected nor blocking | No |
| `global/AGENTS.md` | Every skill and every agent with cases | Yes |

On an open PR, run it once more after the last fix, if a fix touched any of these, and not
after each fix. A plain rebase does not count.

## Check the data first

```sh
node evals/run.mjs validate
```

Free and offline; run it while writing cases, and PR CI runs it too. It fails on a broken case
or a broken or stale baseline, naming the file, case id and rule (the rules are in
`README.md`, "Skill evals"). `gate` and `baseline` stop on a broken case before any
session, but not on a stale baseline: refreshing it is their job (below). So a branch that
changes a skill's cases fails `validate` until its baseline is refreshed and committed.

## Run it

```sh
OUT="$(mktemp -d)/gate"
node evals/run.mjs gate "$OUT" --base origin/main
```

Keep `$OUT`: the baseline refresh reuses it.

A skill costs roughly $5-30 notional and a change that reaches everything a little over $200;
the gate prints its own estimate before it runs.

It prints the affected skills and agents and a rough cost estimate, runs each 3 times
(held-out cases included), grades, and writes `gate.md` and `gate.json` to the out dir. Skill
and agent results share one table, with a `Kind` column.

| Exit | Meaning | Do |
| --- | --- | --- |
| 0 | Passed, or a regression was overridden | Continue |
| 1 | Regression, or a skill or agent missing graded runs (`incomplete`) | Stop; see below |
| 2 | Usage error (bad `--base`, bad arguments) | Fix the command |
| 3 | The change reaches everything and nothing ran | Ask the user: a full suite, an auto-targeted run, or a hand-picked one (below). Rerun with `--confirm-full`, `--auto-targeted` or the chosen names only after their answer |
| 4 | Invalid eval data (for example a duplicate case id), a setup error (for example a missing instructions file), or an internal error | Fix the cause; do not proceed |

An exit 1 is a block, not a verify failure. Never fix and rerun it, and never spawn a
debugger on it: stop and ask the user.

- **Regression:** stop and offer `--override "<reason>"`. Never override unasked. The reason
  lands in the PR body.
- **Incomplete:** a skill or agent did not produce 3 clean graded runs of every case (an errored or
  peeked run does not count). An override does not cover it; offer a rerun of the gate.

## Targeted run

A change that reaches everything has three ways to run, each 3 times per skill or agent with
held-out cases:

| Run | Command | Runs |
| --- | --- | --- |
| Full | `gate "$OUT" --base origin/main --confirm-full` | Every skill and agent with cases |
| Auto-targeted | `gate "$OUT" --base origin/main --auto-targeted` | Only the skills and agents the diff edits |
| Hand-picked | `gate "$OUT" <name> [<name> ...] --base origin/main` | Only the named skills and agents |

`--auto-targeted` with names runs both; `--confirm-full` with either is a usage error. An
auto-targeted run that finds no edited skill or agent with cases runs nothing. Exit 3 applies only
when `AGENTS.md` changed: without that, such a run exits 0. Name whole skills or agents; a `name:id`
case selector, an unknown name or an agent without cases is a usage error. When something ran, `gate.md` opens
with a "Targeted run" line naming the affected ones that were **not** run, and `gate.json` carries
`targeted: true`, `targetedBy` (`chosen`, `auto` or `both`) and `notRun`.

Use a targeted run after an exit 3 when the user prefers it over a full suite: an `AGENTS.md` edit
whose effect is local to a few of them. Use `--confirm-full` when the change could move any of them,
or the user wants full coverage. Never pick a targeted run unasked; the not-run list goes into the
PR body unedited.

## Baselines

The gate never writes baselines. Its `refresh` list (also in `gate.md`) names skills and agents whose
baseline is missing or stale, or whose regression was overridden. For those, run the
refresh against the gate's out dir and commit `evals/baselines/` with the change:

```sh
node evals/run.mjs baseline "$OUT" <skill> [<skill> ...]
```

An agent's name works wherever `<skill>` does. A skill with no baseline yet, or whose verdict was
`cases changed`, keeps the gate's 3 runs as its baseline, with no new runs, provided they were
complete and the skill (its cases included; for an agent, also its definition and delegates),
`AGENTS.md` and models are unchanged since; otherwise it runs 3 fresh. Every other skill, a
regression or improvement among them, runs 3 fresh. A skill that does not end with 3 clean graded
runs of every case, or a name with no cases, is refused with its reason, no file is written for it,
and the command exits 1: rerun it.

## Held-out cases

Runner output (the console, `report`, `gate.md`, `gate.json`, baselines) shows a held-out case by
id only. The files the grader works from in the out dir still hold its text, under
`<skill>/run-N/`:

- `<id>/output.md` and `<id>/transcript-*.jsonl`
- `<id>/grade.json`, and `grade-raw.txt` when a grade did not parse
- `<id>/cwd/`, `<id>/fx/` and `<id>/scratch/`, where the case's run had them

The sessions' own transcripts under `~/.claude/projects/` hold it too, the grader's in full.
Never open or search any of these; read the out dir through `report`, `gate.md` and `gate.json`.

## PR body

Paste the contents of `gate.md` into the PR body as its own section. A later run replaces
that section.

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
- Exit 1: stop and ask. Never rerun or pass `--override "<reason>"` unasked.
- Exit 3: nothing ran. Ask before `--confirm-full`, `--auto-targeted` or naming skills.
- Exit 2 or 4: fix the command, setup or eval data.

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

Under `DRY_RUN=1`, report `[DRY_RUN] would: run the eval gate` and run nothing.
