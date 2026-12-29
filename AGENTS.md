# Agents repo rules

The source of one person's agent setup: global instructions, skills, subagents, plugins, lint rules
and the Rust tools behind them, installed by the home-manager module in `module.nix`. Machines
consume this flake from their own configuration repo and pin it there.

- **This repo is public.** No personal details, client data, private host names or secrets, in files,
  commits, issues or PRs. Eval fixtures are invented.
- `global/AGENTS.md` is the text installed for every repo on a machine. This file is only this repo's.
- `~/.agents/` is read-only: edit the source here, merge, then update the `agents` input of the
  consuming repo and rebuild.
- Verify with `bin/check` (merge gate; `bin/check <job>` runs one CI job) and `bin/check-fast`
  (changed files only, after each edit). See ADR 6. CI runs every job on every PR.
- A new check goes in as a `job_<name>` in `bin/check` and in the matrix of
  `.github/workflows/pr-ci.yml`.
- Run Nix one build at a time with `--max-jobs 2 --cores 6`.
- ADRs keep the numbers they had in the private repo this one came from, so there are gaps.

## Git workflow

GitHub Flow: short-lived branches off `main`, updated by rebase, landed by squash merge with a
conventional-commit PR title. See `docs/agents/git-workflow.md`.

## Agent skills

### Issue tracker

Issues live in this repo's GitHub Issues, worked with the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

The five canonical triage roles use their default label names. See `docs/agents/triage-labels.md`.

### No eval gate

This repo has no eval gate before a PR or after its fixes, and agents must not run one, whatever
files the branch touches. Read `docs/agents/eval-gate.md` before you add or edit eval cases, on an
outdated baseline warning, to measure `main`, on a regression, or to read eval output.

### Domain docs

Single-context: one `GLOSSARY.md` and `docs/adr/` at the repo root. See `docs/agents/domain.md`.
