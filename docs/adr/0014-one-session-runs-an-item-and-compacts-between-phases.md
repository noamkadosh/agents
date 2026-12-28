# 14. One session runs an item and compacts between phases

- Status: accepted, amended by [ADR 21](0021-one-plan-ships-as-several-prs-one-session-each.md) (an item that ships as several PRs)
- Date: 2026-12-23
- Context: #1030

## Context

`feature-development` split a big item over several sessions to keep each history short. Every split needed the user: approve the clear, switch the model, type a resume line. #1030 first proposed a child session per phase, started by a main session, which also lets the user open a phase and talk to it.

## Decision

- **One session owns an item from planning to the production check, and uses subagents for the work.** Subagents already start with an empty history, get the same rules and guards, and return a short report.
- **The session compacts itself twice, through the planner's wake plugin:** after the user approves the spec, and between the build and the review. Planning is most of the history, so these two points remove most of it.
- **The first compact comes after the approval, not before.** Until then the user may request changes, and those need the full conversation. The price is reading the history once more, often after the prompt cache has expired.
- **State lives in files, not in the summary.** Every phase can start from the spec, the handoff, the commits and the review results alone.

## Considered options

- **A child session per phase.** The user could step into any phase, and one crash would not affect the others. But it works only in the desktop app, needs a second flow for the terminal, needs rules for which session owns a click, and can't be covered by evals.
- **Clearing instead of compacting.** Cheaper, but in the terminal only the user can do it.
- **Leaving it to auto-compact.** It works everywhere, but happens at an arbitrary moment, after the long history has already been paid for many times.

## Consequences

- The user can talk to the main session but not to the subagent doing the work.
- The compact call is in Claude Code's shipped types but not in its public docs. If it breaks, the run continues with a longer history. Desktop app sessions refuse it, so the plugin runs `/compact` there.
- The whole session runs on the model used for planning. Subagents keep their own.
