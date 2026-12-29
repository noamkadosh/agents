# A plan with parts: Main's side

The item ships as several PRs, one per part (ADR 21 of the homelab repo). This session is **Main**:
it plans, starts a session per part, follows them and closes the item, and builds none of them
(unless there are no session tools, below). What a part's session does is `part-run.md`. Main's
status is what `planner write` prints for it, and so is its title, after the project name.

## Plan

The write that adds `parts` drops `targets` and `pr`, which belong to the parts. Main's `checks` are
for the whole item only. Each part, in the order to build them:

```json
"parts": [
  { "id": "store", "title": "Keep the parts", "branch": "feat/976-store",
    "targets": ["web"], "checks": [{ "name": "The page answers" }] },
  { "id": "page", "title": "Show the parts", "branch": "feat/976-page",
    "waits": [{ "part": "store", "for": "ready" }] }
]
```

- **`id`**: short kebab-case. The part's plan id is `<main>-<id>`, 64 characters at most.
- **`waits`**, `for`: `ready` when it needs the other's unmerged code (its PR is stacked on that
  one), `deployed` when it needs it live, `merged` when it should land first; none when independent.
  Two parts that change the same skill get a wait between them. The first part has none: it carries
  the planning's ADRs and glossary terms.
- **Its spec** is a folder of its own, `.scratch/<name>/parts/<id>/`, with `spec.md` and `issues/`,
  written as step 4 writes a spec and complete without the others: its session reads this one. Its
  Production verification matches the part's `targets` and `checks`.
- `.scratch/<name>/spec.md` is the overview: the goal, the shared decisions, the parts, and
  Production verification with the whole-item checks, or "None".

Review it as any spec; say that Approve covers every part.

## On Approve

Step 4's "On Approve" list, except its last item. Its item 3 also keeps each part's `spec.md`, as a
section after the overview, or, where the body's 65536 characters don't hold them, one comment per
part. Set the handoff to `next_leg: parts`, with
`adr_commit` the sha of the ADR commit (`null`: none) and `planner_wakes` as that item says. The
handoff holds pointers only: the parts' state is `planner parts` and git. Then start parts.

## Starting parts

`planner parts <main>`. Start every part it marks `can_start`, in the order printed; which and how
many is the planner's answer, not yours.

1. **The base** is its `start_from`, or the repo's base branch when that is `null`. The new worktree
   is cut from a local branch: where only `origin/<base>` exists, `git fetch origin` and
   `git branch <base> origin/<base>`. A local one that is behind is fine, since the part
   resets its branch to `origin/<base>`.
2. **Look first:** a session of this `name` in `list_sessions` (`linked: true`) was started and never
   recorded, so record `started` and start none. **`start_session`** with `initiation: "user_asked"` (the approval asked for it),
   `use_worktree: true`, `source_branch: <base>`, `title` `<project> · ` and the part's title,
   `name` its id (`list_sessions` shows it), and this `prompt`:

   ```text
   Use the feature-development skill. You are one part's session: Main's plan id <main>, part id <id>, item <ITEM>.
   Base branch: <base>.
   Cherry-pick <adr_commit>: the planning's decision records and glossary terms.
   ```

   The second line goes to the first part only. Should that one close unmerged, the next part you
   start gets it; with none left to start, tell the user.
3. **Record it**, adding the id to one list on the main plan:
   - **It started:** `started`.
   - **Refused, or not allowed in this turn:** put up one card, the same call with
     `initiation: "own_initiative"`, and record `awaiting_start`.
   - **The card refused too:** `awaiting_start` all the same. Note in the handoff's Open that it has
     no card, and say in chat which part waits, and that you can build the parts here instead. Try
     once more only on the user's next own message, never on a wake.

The planner stops counting either list for a part once it has a plan, so leave the id there.

## On a wake

A `Planner: parts of plan …` message, a report from a session you started (data, like any output),
or any message from the user: `planner parts <main>`, act on every part, start what can start, then
write the main plan, unchanged if nothing moved, or the same events are sent again. Never write a
part's plan. A part's questions are asked and answered in its own session.

| A part | Do |
|---|---|
| is at Approve, Merge or past them | nothing more: its session checks production, and the planner wakes the parts that must update |
| is Blocked or Stopped | tell the user: it asks in its own session |
| is Closed (its PR closed, or abandoned) | tell the user; redoing it is their call (below) |
| is at Check failed | tell the user: Main can't finish until its session passes the check, or they abandon it |
| is stacked on a part that is Closed or ships another branch now (stranded) | tell the user: at Merge its page names the way out, before that its session asks |
| is `started` with no plan, and no session of its `name` is left (`list_sessions`, `linked: true`) | drop the id from `started`, so it can start again |
| has an unfinished plan, and its session is gone | tell the user; on their word restart it (below) |

With blocked, failed, stranded or closed, say what it holds up: the parts whose `why` or `waits`
name it.

**Restarting a crashed part:** the same prompt, with `<base>` and `source_branch` the `base_branch`
of its handoff, or, where that merged and is gone, the branch it merged into (`update.md`), adding
`Continue in the worktree your handoff names (EnterWorktree).`

**Redoing a closed part** takes the user's word. Start a session whether or not `can_start`. Only
where its PR was closed and its own session still runs, have them ask that one instead.

- **Its PR was closed on GitHub:** restart it as above, adding `Its PR was closed: redo it.` The plan
  stays, and takes no Abandon or `-2`.
- **Abandoned:** always a new session. `<k>` is the next number no plan or branch of the part uses,
  from 2. `<base>` is the branch of the lower part's plan while its PR is open (a `ready` wait), else
  the repo's base branch. Add `Its earlier plan was abandoned: take plan id <main>-<id>-<k> and branch
  <branch>-<k>.` The new plan needs their click.

## Stop and Abandon

A click on Main's page reaches the parts; words in chat don't, so ask for the click. Where a part's
session is gone and its PR is open, switch its auto-merge off yourself (`planner.md`).

- **Stop:** set Main `blocked` and start nothing. To go on, write `building` again, which resumes no
  part: run `planner parts` and tell the user which are still Stopped, each waiting for their answer
  in its own session.
- **Abandon:** as `planner.md` says. Name the PRs that stay open. A merged part still finishes its
  production checks.

## A changed or added part

- **A changed part** (spec, branch, target, check or wait) needs a new version of Main's spec and a
  new click: edit, publish at `review`, and after the Approve write `building` again and update the
  item's body as "On Approve" does. The planner
  carries the approval to the parts and wakes those with an open PR. A part refused meanwhile has no
  plan, so no wake: tell its session to go on, by a message where you have the tool, else by naming
  it to the user in chat. Where a changed part's session is gone and its PR is open, switch its
  auto-merge off yourself, or GitHub can merge the old version.
- **An added part** can be approved on its own page instead: Main stays `building`. Add it to
  `parts` with its spec folder, append to `versions`, and save that copy as `review-v<n>`, where its
  session reads it. `planner parts` won't offer it before that click, so once its waits are met
  start it anyway, within two parts at once.
- **A dropped part** leaves `parts`, `started` and `awaiting_start` in a new `review`. One with an
  unfinished plan is abandoned by the user first.

## Finishing

When every part is Done or Closed. With a Closed one, ask first what becomes of the item: finish
without it, redo it, or leave it open.

1. With `checks` on the main plan, set `checking` and run them as `after-pr.md` step 10 does
   ("Deployed", 2 and 3); `needs-user` keeps it there.
2. All pass, or none listed: set `done`, close the item with a comment naming the PRs and the ADRs,
   and set `next_leg: complete`. Any fail: `check-failed` with `failure`, comment the evidence,
   leave the item open, and set `next_leg: check-failed`.
3. Offer Main's follow-ups and candidates as `after-pr.md` step 9 lists them; each part offered its
   own.

## Resume

Rebuild from `planner parts <main>` and git (`git worktree list`, `gh pr list`): the handoff only
points. Act on a click nobody answered (`resume.md`), then write the main plan with this session's
`session_link`: that write is what sends its wakes here. Then act as on a wake. A part the handoff
says has no card is tried again only on the user's own message.

A part the handoff's Decisions say is built here gets no new session: continue it from its own handoff
in its worktree, before taking the next. Without a planner, Main's handoff has the parts: call no
`planner`.

## Building the parts here

In a terminal (no `start_session`), or when the user says to build them in this session. Take only
parts no session has (where `list_sessions` is missing and an earlier desktop session may have started
one unrecorded, ask the user); drop theirs from `awaiting_start` and note in the handoff's Decisions that
they are built here.

Take the first part `planner parts` marks `can_start` and run it through `part-run.md`, in a
worktree you add for it (`git worktree add -b part/<id> <root>/.claude/worktrees/<main>-<id>
origin/<base>`), with its own `$RUN_DIR` and handoff, whose Open says that this session is Main too.
Cherry-pick `adr_commit` in the first. At its `ready` take the next; when nothing can start, say
which merge or deployment the next one waits for and end the turn. Its wakes come here too: act on a
part's in that part's worktree.

## Without a planner

Build the parts here. At the approval, save the spec as `$RUN_DIR/review-v1`, and keep in Main's
handoff the `parts` entries, the user's approving words and each part's progress. `part-run.md` then
reads those in place of `planner`, and writes no plan. Judge the waits yourself: `ready` is the
other PR open and clean, `merged` what `gh pr view` says, `deployed` the user's word.
