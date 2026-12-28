# 13. The brief's agent rows are computed by `agent-log`, and candidates get a log

- Status: accepted
- Date: 2026-12-23
- Context: #985

## Context

The daily brief gets two sections about the agent setup: Agent runs (what needs a fix) and Candidates (improvements agents suggested that nobody answered). The records were scattered or missing: the guard log named no session, nothing marked a false positive as fixed, and a candidate raised outside a `feature-development` gate was lost when its session ended.

## Decision

- **Code finds and counts, the skill copies.** `agent-log` reads the records, applies the limits and prints finished rows. The limits are testable without a model and sit in one place.
- **A candidate is a line in an append-only log**, `$XDG_STATE_HOME/agent-log/candidates.jsonl`, beside the guard's log in form. Adding and settling both append. It is a record shared by agent tools, not one app's state, so ADR 3 does not apply.
- **A tick on the dashboard stays in the dashboard's database**, which only the dashboard writes. `agent-log` asks for the ticks over HTTP and treats a ticked candidate as settled.
- **An unanswered candidate expires after 14 days.** Expiry is worked out on read; nothing is deleted.
- **A false positive is fixed per rule**, by a line in the guard log that covers the blocks logged before it. A false positive on a later block of that rule shows again.
- **Only `knowledge-routing` tells agents to record a candidate.** Every flow that handles candidates already points to it.

## Considered and left out

- *Finding candidates in transcripts*: a model would have to guess what was a candidate and whether it was answered.
- *File and Implement buttons on the dashboard*: both need an agent to act, so a button could only wait for one.
- *A row for eval regressions*: gate results are not kept yet (#1040).

## Consequences

- An agent that never loads `knowledge-routing` records nothing.
- Blocks logged before the guard recorded sessions can't count as repeated denials.
- The desktop app keeps no result for a scheduled task. A failure shows only as a session that ended in an error, or as a day with no saved brief.
