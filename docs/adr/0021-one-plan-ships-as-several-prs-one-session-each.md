# 21. One plan ships as several PRs, one session each

- Status: accepted
- Date: 2026-12-24
- Context: #976. Amends [ADR 14](0014-one-session-runs-an-item-and-compacts-between-phases.md) and [ADR 15](0015-spec-approval-covers-the-run-to-a-merge-ready-pr.md).

## Context

An item that needed several PRs was split into an issue per PR, each with its own plan and approval. That filled the tracker and asked the user once per piece.

ADR 14 rejected a session per phase: it works only in the desktop app, leaves unclear which session owns a click, and can't be covered by evals. A session per PR is a different cut. Each one runs a whole build-to-check run, so its history, page and clicks are its own.

## Decision

- **A plan can list parts, one PR each.** A part has its own spec, branch, planner page and session.
- **The planning session becomes Main.** It starts parts, follows them and closes the item, and builds none of them itself while part sessions are available. Within a part, ADR 14 still holds: one session, with subagents for the work.
- **One approval covers every part, recorded per part.** A part whose spec changes needs a new approval; the others keep theirs. The planner derives a part's approval, never the agent.
- **A part states what it waits for:** another part being ready, merged or deployed. Ready means its PR is stacked, used only where it needs the other's code.
- **Each part's session updates its own branch** when the PR below it changes, from the bottom up; Main updates none.
- **Which part can start is decided by the planner's code,** two at a time, not by a session's judgement.
- **Sessions coordinate through the planner,** so a click or a merge reaches the right one and a crashed session can resume.
- **Where the app refuses to start a session, the user gets a card to click.** In a terminal, one session runs the parts in order.

## Considered options

- **One plan holding every PR.** Several sessions would overwrite one file, and nearly every planner part would change.
- **No planner change, files only.** Pushes from the parts' worktrees would go unchecked.
- **Agent teams or background sessions.** The first is experimental and doesn't survive a resume; the second is a preview, and can be added later.

## Consequences

- Evals cover what Main decides from a given state, not real sessions starting each other.
- Parallel parts share the usage limits and the machine.
- A PR no longer closes its item when it is one of several.
