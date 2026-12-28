# 11. Always-loaded agent context has a budget

- Status: accepted
- Date: 2026-12-22
- Context: #957; builds on the guard in [ADR 5](0005-agent-rules-enforced-by-a-pretooluse-guard.md), the lint rules in [ADR 7](0007-code-visible-corrections-become-lint-rules.md) and the eval gate in [ADR 4](0004-skill-evals-gate-locally-against-tracked-baselines.md).

## Context

The global `AGENTS.md` had grown to 32 KB. Every session and most subagents re-read it on every turn, so rules for one kind of task competed for attention with the rules every task needs. Each addition was reasonable alone, and nothing pushed back.

Moving rules into skills has a catch: a skill that is not loaded is a rule nobody sees. Over 30 days of transcripts, `developer` subagents loaded `coding-discipline` in 0 of 167 runs, although their definition told them to work under it.

## Decision

- **The global `AGENTS.md` holds only what every task needs.** A rule for one kind of task lives in that task's skill. A rule that something enforces everywhere is deleted; one enforced only in homelab stays, because other repos have no other gate.
- **A rule that leaves for a skill must have a way to be loaded.** Agents that change code (`developer`, `debugger`) preload `coding-discipline` through the `skills:` field of their definition. Main sessions keep a line or two that says when to load it.
- **Routing knowledge is its own skill, `knowledge-routing`.** `AGENTS.md` keeps how to spot a candidate, when to implement it unasked, and the pointer.
- **A CI check enforces the budget**: a byte limit on the global `AGENTS.md` and a character limit on each hand-authored skill description. Going over means shortening something else or raising the limit in the same PR, on purpose.
- **A description says when to use a skill, not how it works.**

## Consequences

- Each `developer` and `debugger` run starts with the full `coding-discipline` text, about 11 KB.
- `researcher`, `scout` and `inbox-reader` cannot load skills and lose the coding rules. None of them writes code.
- Main sessions that edit code without loading the skill see only the short lines.
- No eval tests whether a skill is still picked after its description changes. Descriptions are checked by hand until one does.
