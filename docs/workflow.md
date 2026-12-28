# Agent workflow design

How work moves from an idea to a merged change with the `homelab.agents` setup, and which
skill owns each step. This is the target design; the delivery plan at the end says what is
built so far.

## Lifecycle

```text
idea, no time ─▶ log-idea ─▶ item (needs-grilling) ─┐
idea, time now ─────────────────────────────────────┼─▶ planning session ─▶ build ─▶ PR ─▶ merge
someone else's bug or request ─▶ /triage ───────────┤
too big or foggy ─▶ /wayfinder ─▶ map cleared ──────┘
```

This is Matt Pocock's flow with one addition. His flow grills an idea before it ever
reaches the tracker, and triage is only for work you did not write. `log-idea` lets an
idea be parked ungrilled, under `needs-grilling`, for when there is no time to grill it
now. Once grilled, an item is built in the same run: nothing waits grilled but unbuilt.

| Layer | Holds | Tool |
| --- | --- | --- |
| Tracker | Ideas, features, bugs: a short description until grilled, then the approved spec; never the tasks | Whatever the project's `AGENTS.md` names |
| Parking | An ungrilled idea, labelled `needs-grilling` | `log-idea` |
| Triage | Category and state for bugs and requests from others; duplicates and rejected ideas caught | Matt Pocock's `/triage` |
| Wayfinder | Decision tickets for an effort too big or unclear to plan in one session | Matt Pocock's `/wayfinder` |
| Spec | The spec, published into the item's body on approval | The tracker item; working copy in `.scratch/<id>/` |
| Tickets | The slices *inside* one tracker item, thrown away after the build | `.scratch/<id>/issues/` in the worktree, outside git |
| ADRs and glossary | The decisions and the vocabulary worth keeping | `docs/adr/`, `GLOSSARY.md`, committed |

The tracker tracks what to work on. The spec splits one item's work into smaller tickets;
those tickets never become tracker items. The tickets are scaffolding: they live in the
run's worktree, are never committed, and go away with the worktree. The spec is written
into the item once approved, so the item records what was agreed. What lasts is the code,
its tests, and the ADRs and glossary terms grilling settled.

Every repo that uses this flow runs `/init-github-project` once. It wraps
`/setup-matt-pocock-skills`, which writes the
"Agent skills" section of the project's `AGENTS.md` (tracker, label vocabulary), and every
skill below reads the tracker from there.

## Planning session

Planning is interactive: the user and the agent plan together, then the agent continues
into implementation on approval.

1. **Explore.** The agent reads the tracker item and the code, filing a fresh idea as an
   item first. Facts are the agent's job,
   never the user's.
2. **Grill in the plan viewer.** Matt Pocock's `grilling` drives the rounds: every question
   whose prerequisites are settled, each with a recommended answer. The agent publishes the
   round to the local plan viewer and opens it in the **built-in browser** (never the
   external Chrome), so it can read the page directly.
3. **Ready.** The user answers in the viewer and clicks **Ready**. A Claude Code mod sees the
   click and submits a message to the session, which wakes the agent. Sending a message by
   hand works too. The agent reads the answers with `planner answers` (no copy and paste) and
   publishes the next round, until no question is left. Every plan read and write goes through
   the `planner` command
   ([ADR 17](adr/0017-planner-state-is-reached-only-through-its-server.md)).
4. **Spec.** During grilling, `domain-modeling` writes an ADR for each decision worth
   keeping and adds new terms to `GLOSSARY.md`. Then the agent writes `.scratch/<id>/spec.md`
   by `to-spec`'s template and rules (confirm the test seams with the user, keep file paths
   and code out) and one ticket per slice under `.scratch/<id>/issues/`, cut by
   `to-tickets`' rules: thin vertical slices, each naming the tickets that block it.
5. **Approve.** The agent publishes the spec to the viewer. The user reviews it there and
   clicks **Approve**; the mod compacts the session, then wakes the agent again. The agent writes the approved spec
   into the item's body and drops `needs-grilling`. Grilling that stops short of a spec
   leaves its decisions as a comment on the item, still `needs-grilling`.
6. **Build and review.** One integration branch in the run's worktree, a fresh `developer`
   subagent per slice using `tdd`, one slice at a time in dependency order so that each can use
   the session's Serena, then `code-review` with at most two fix rounds and a live check by
   `verifier`. The
   approval covers the run up to a merge-ready PR
   ([ADR 15](adr/0015-spec-approval-covers-the-run-to-a-merge-ready-pr.md)); it
   stops only for the four reasons named there.
7. **PR.** The PR carries the code, its tests, and the ADRs and glossary changes; the
   spec is already on the item. The PR closes the tracker item
   through the tracker's own link (`Closes #N` on GitHub Issues). `pr-review` and
   `address-pr-review` run in loop mode, at most three fix rounds, until it is ready.
8. **Approve, deploy, check.** The session switches on auto-merge, the user approves the PR on
   GitHub and GitHub merges it
   ([ADR 22](adr/0022-github-merges-once-the-user-approves.md)); without the rules
   the user merges. The user deploys. Once every deploy target has the change,
   the session runs the spec's read-only production checks, and only then is the plan done.

An item too big for one PR is planned as **parts**, one PR each
([ADR 21](adr/0021-one-plan-ships-as-several-prs-one-session-each.md)). The planning
session becomes **Main**: it starts a session per part, which runs steps 6 to 8 and says
`Part of #N`, then runs the item's own checks and closes it.

`to-spec`, `to-tickets`, `implement-spec`, `triage` and `wayfinder` are slash-command-only
(`disable-model-invocation`). Our skills follow their `SKILL.md` by reading it, and tell the
user when one of them is the next command to run.

### Why no living spec

This follows Matt Pocock's skills: a spec is consumed by the build, not maintained. The
copy on the item is a record of what was approved, never updated after. Specs
kept beside the code drift from it, and keeping them current needs a tool, a strict format
and a merge step on every PR. Behaviour is recorded by the tests the spec's user stories
became; the reasons are recorded in ADRs; the words in `GLOSSARY.md`. All three are
committed with the code that depends on them, so the next session starts from those.

## quick-change: explore, then pick a tier

| Tier | When | Path |
| --- | --- | --- |
| Quick | Nothing to decide | Sketch, worktree, edit, verify, one review, gate, PR |
| A few decisions | One or two choices, no behaviour contract changes | One grilling round in chat, then the quick path |
| Needs a spec | A new capability or a changed requirement a future session must know about | The planning session above, in the same session |

Bug fixes that restore specified behaviour, refactors, copy and config changes never need a
spec.

## Suggesting the next step

At the end of a step, the agent names the next sensible step: one or more real options for
that moment, likeliest first, each with when you would pick it. Nothing generic, nothing
that does not apply yet, and nothing at all when no step naturally follows. The global
`AGENTS.md` holds the rule and names the user-invoked skills; the workflow skills end their runs on
it. This table is the full map.

| What just happened | Suggest |
| --- | --- |
| An idea came up with no time to grill | `log-idea` |
| An idea was logged | `feature-development` now, or leave it parked |
| Someone else filed a bug or request | `/triage`, now or once a few are waiting |
| Triaged ready, clear scope | Plan it (`feature-development`) |
| Triaged ready, big or unclear | `/wayfinder` |
| A wayfinder map reached its destination | `feature-development` on the map |
| A spec was approved | Nothing: the build starts |
| `quick-change` opened a PR | The user's review and approval |
| `feature-development` says its PR is ready (a part's is one of several) | The user's approval (their merge without the rules), then their deployment |
| Review comments came in | `address-pr-review` |
| CI red or a merge conflict | `unblock-pr` |

## Daily pick-up

A scheduled task in the Claude desktop app runs `pick-up` every day at 8:00 AM PT (weekends
included; the app has to be running, otherwise it runs when the app next opens). The brief
covers, since the last run:

- **What we worked on, by topic**, across every session and project, including sessions
  with no repository. Sessions about the same work merge into one topic. Each topic says
  where it stands (done, in progress, waiting on the user and for what) and links its
  sessions.
- Work in flight: open PRs, review comments, red CI, merged work, stale branches.
- What is ready next (`next-available-work`) and the suggested next steps.

Sessions come from the transcripts on disk (`~/.claude/projects/*/*.jsonl`), mapped to app
sessions through the app's session records, so the brief links each one. The schedule lives
in the app, not in Nix.

## Hand-authored skills

`spec-and-subtasks` (replaced by the planning session) and `toggl-timesheet` are deleted. A
per-skill switch turns individual skills off.

| Skill | Change |
| --- | --- |
| `feature-development` | Starts from a tracker item or a fresh idea; one approval, then build, PR loop and production check as above, per part under Main for a split item; no Jira or Slack |
| `log-idea` | New: parks an ungrilled idea as `needs-grilling` |
| `init-github-project` | New: `setup-matt-pocock-skills` plus the `needs-grilling`, `follow-up` and `bug` labels, the issue and PR templates, squash-only merge settings, a default-branch ruleset, the `ci` check required when one exists, and the merge rules of ADR 22 where the repo can have them |
| `quick-change` | Explore first, then pick a tier |
| `next-available-work` | Reads the tracker from the project's `AGENTS.md` instead of a Jira sprint |
| `sync-ticket-status` | Same tracker lookup |
| `standup-update` | Becomes `pick-up`, the daily brief for the user |
| The rest | Made repo-agnostic; workflow unchanged |

## Code navigation

[Serena](https://github.com/oraios/serena) runs as an MCP server so agents read a symbol
instead of a whole file, and `ast-grep` covers structural search where Serena has no
language server. Both are installed by this module.

## Delivery

| PR | Scope |
| --- | --- |
| 1 | Serena and ast-grep in the module; this document |
| 2 | The local planner: grilling rounds, spec review, Ready and Approve signals |
| 3 | The wake-up mod |
| 4 | Skills, next-step suggestions, the daily pick-up task |
