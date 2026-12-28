# 8. Agent tooling is written in Rust

- Status: accepted
- Date: 2026-12-22
- Context: #972

## Context

The tools behind the agent setup had grown in three languages: `agent-guard` in Rust, the session reader, brief writer and skill eval runner in Node, and `session-postmortem`'s scripts in shell. The global rule is "match the surrounding repo first", which for a new tool beside the Node scripts argued for more Node.

## Decision

- **New tooling under `` is Rust**, whatever its neighbours are written in. Apps with a user interface (the planner, the daily brief dashboard) are not agent tooling and stay TypeScript.
- **Existing Node and shell scripts are ported when a change needs their logic**, and the original is deleted in the same PR, so the same logic never exists twice.
- **The skill eval runner is ported on its own.** It is a merge gate, so its port has to show unchanged verdicts, which a feature PR would bury.

## Consequences

- Each tool needs a Nix package and a place in the verify contract, where a Node script needed neither.
- Until the remaining scripts are ported, `` is mixed; the direction is one-way.
