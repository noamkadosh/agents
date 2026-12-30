# 12. Project skills use the same eval gate

- Status: accepted
- Date: 2026-12-22
- Context: #981.
- Amended: 2026-12-29 (#28): this repo's own gate is gone ([ADR 23](0023-skill-evals-run-daily-on-main.md)). Project skills keep it. The new rule for what counts as a regression reaches them with a later part of #28; until then the old one applies.

## Context

ADR 4 gates the global agent setup in this repo only. Other repos carry their own skills in `.agents/skills/`, and nothing measured an edit to one. The runner found its skills, baselines and instructions beside its own files, so it could not be pointed at another repo.

## Decision

- **The gate of ADR 4 applies to project skills in any repo**, with the same baselines, runs, verdicts and exit codes.
- **One runner, installed as `skill-evals`** by the agents home-manager module, not a copy per repo. It passes `--project`, which takes the repo it is run in: skills in `.agents/skills/`, baselines committed in `.agents/evals/baselines/`. It uses the `claude` the user has installed, so evals test the CLI they work with.
- **Project runs load the installed `~/.agents/AGENTS.md`, then the repo's `AGENTS.md`.** A real session in that repo runs under both, so scores from the repo's file alone would describe a setup nobody uses. The global scope still loads the branch's own `global/AGENTS.md` (ADR 4).
- **A change in the installed global instructions prints a note and does not block.** A project baseline records their hash, but no branch of that repo changes or can revert them, so treating a new hash as a stale baseline would fail every project's `validate` after a rebuild. The pass-rate verdict is unchanged, and the note says a shift may not come from the branch.
- **The repo's `AGENTS.md` reaches every skill**, so it asks before spending, as in ADR 4.

## Consequences

- Scores depend on the machine's global instructions; two people with different ones can get different results from the same baseline.
- `CLAUDE.md`, `@` imports and the repo's agent definitions are not part of a run, so an edit to them is not measured.
- A repo opts in by documenting the gate; the workflow skills skip a repo that does not.
- The command changes only with a home-manager rebuild, so it can lag the runner in this repo.
