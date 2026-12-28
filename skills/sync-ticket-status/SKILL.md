---
name: sync-ticket-status
description: 'Reconcile tracker item statuses with PR and branch reality — merged but still "In Review", open but "Done", or targeting a base that already squash-merged so the work is about to strand. The tracker is whatever the project''s AGENTS.md names. Use whenever the user asks to update their tickets, sync statuses, check what''s stale, or "make sure the board matches reality" — standalone, or when next-available-work hands over candidates to confirm and transition.'
---

# Sync ticket status

The tracker's status field is what someone remembered to update. This skill makes it agree
with the repo, for one ticket set, without silently rewriting anyone's board.

**The tracker is the project's, not an assumption.** Read the "Agent skills" section of the
project's `AGENTS.md` (written once per repo by `/setup-matt-pocock-skills`): it names the
tracker and its status vocabulary, and may point at a `docs/agents/` file saying how to read
and move an item. Follow it. No such section means no tracker is configured: say so, suggest
`/setup-matt-pocock-skills`, and stop. The repo-side steps still work without one, so offer to
report just PR and branch state.

**Never transition anything without asking first.** Some of these will be someone else's
tickets, or judgment calls rather than lag — see Step 4.

## Step 1 — Get the ticket set

Two ways in:

- **Standalone**: the user's own tickets that aren't Done, in the current scope (the open
  sprint, milestone or cycle, or the scope they name — "check my tickets"). Derive the tracker
  and the user the same way `next-available-work` Phase 1 does if this skill wasn't handed the
  setup already.
- **Invoked by another skill**: take the ticket list (and any PR data already gathered) as
  given — don't re-query what the caller already fetched. Only fill in what's missing.

Each ticket needs: key, current status, and its linked PR number(s) if any (from the
tracker's links, a PR description mentioning the key, or a branch-name convention match).
Note which PRs say `Part of #N`, however they were matched.

## Step 2 — Ground truth per ticket

For each ticket with a PR, resolve what's actually true.

**A `Part of #N` PR is one piece of its ticket**: merged, it is progress, and never moves #N. Leave
#N at whatever status it has, To Do and In Review included; the table's rows are for the other PRs.
When every part looks finished, report that and leave #N: the session that planned it closes it,
after its whole-item checks.

| Signal | Means |
| --- | --- |
| PR merged, commits on `origin/main` | Ticket should be **Done** |
| PR open, approved, checks green | Ticket should be **In Review** (or "ready to merge" if the project has that state) |
| PR open, draft | Ticket should be **In Progress** |
| PR open, changes requested | Ticket should stay **In Progress** — not In Review, the ball's with the author |
| No PR yet, status says In Review/Done | Mismatch — flag, don't guess a cause |
| PR's base branch was itself squash-merged (no longer an ancestor of `origin/main`) | **Stale base** — GitHub still shows it mergeable, but merging now strands the commits. This is a repo-state problem, not just a status problem: flag it as urgent regardless of what the ticket status says. |

`references/recipes.md` has the exact `gh` calls, including the stale-base-branch check
(`git merge-base --is-ancestor origin/<base> origin/main`) and the "verify the artifact, not
just the merge" check — confirm a claimed-shipped component is actually on `main`, not just
that its PR closed.

## Step 3 — Diff against current status

For each ticket, compare Step 2's "should be" against the tracker's actual status. Only a
disagreement is worth reporting — a ticket already at the right status is not a finding.

Leave alone:

- A PR still open with status already "In Review" — correct, not stale.
- Any case where the "right" status is a judgment call rather than lag (e.g., a project that
  keeps tickets in "In Review" through a QA step even after merge). State the ambiguity rather
  than guessing.

## Step 3.5 — Roll leaf status up to parents

A parent ticket's status is derived from its children, not its own PR (a parent usually has
none). Check in this order, first match wins:

1. All children **Done** → parent is **Done**.
2. All children at least **In Review** (i.e. In Review or Done, none earlier) → parent is
   **In Review**.
3. At least one child **not To Do** (i.e. some child has moved past To Do) → parent is
   **In Progress**.
4. All children **To Do** → parent is **To Do**.

Apply this after Step 3 has settled each child's own status, not before — a child that's about
to move to Done from this same pass counts at its *new* status when rolling up, so a parent
whose last open child you're transitioning to Done in this run moves to Done too, in the same
batch. Only evaluate parents that have at least one child in the ticket set; don't fetch a
parent's full child list unless the ticket you're looking at actually has a `parent` field.

## Step 4 — Report, ask, then transition

List every mismatch: ticket key, current status, what the repo shows, and the one-line reason
(PR #N merged / PR #N still open / base branch stale / parent rollup from children). Group
other people's tickets separately from the user's own — writing to someone else's ticket needs
explicit confirmation every time, not just once for the batch.

**Ask before changing anything.** Once the user confirms (all, some, or none), transition each
approved ticket and confirm what moved. `references/recipes.md` has how, per tracker; status
names and transition IDs are per-project, so read them from the `docs/agents/` file or the
tracker, never from a default.

## Output

- If invoked standalone: report the mismatch list, then the transitions actually made.
- If invoked by another skill: return the mismatch list and let the caller fold it into its own
  output section — don't duplicate the caller's framing (e.g. `next-available-work`'s own
  "Stale statuses" section is the presentation layer; this skill supplies the data and does the
  write once confirmed). Return one line per mismatch (key, current status, should-be, reason)
  and nothing else: no headings, no section for tickets already at the right status, no
  confirmation question. The caller asks the user.
