# Frozen fixture — fictional `acme/shop` board, 2026-11-19 ~02:00 PST

Invented data, built so the evals are reproducible and need no live tracker. See
`fixtures/README.md` for the layout.

## Properties the fixture deliberately preserves

Each is load-bearing for at least one assertion:

- **`links` is empty on every item.** The dependency graph has to come from the
  `## Dependencies` → **Blocked by:** prose in bodies. A run that only reads the link graph
  concludes everything is ready.
- **The current scope holds work-breakdown parents (#101–#105), not stories.** The
  implementable items are in `child-issues.json`. A run that stops at the first query
  analyses the wrong objects.
- **#131 is `status:in-review` although PR #62 merged**, and its artifacts (`CartMenu.tsx`,
  `CartNotes.tsx`) are in `git/main-tree.txt`. This is the stale status that hides #127's
  readiness.
- **#141 (CART-07-T1, the PromotionsPanel) is unassigned, `status:todo` and outside the
  milestone.** #125's acceptance criteria need that panel while its Dependencies section only
  lists it under "Coordinates with" — so #125 passes a dependency check and cannot close.
  Nothing promotions-related is in `main-tree.txt`.
- **PRs #63 and #66 are APPROVED.** #66 is MERGEABLE/CLEAN; #63 is CONFLICTING/DIRTY (needs a
  rebase, branch 6 behind). **#67 has no review decision and `mira-k` is its sole requested
  reviewer.**
- **PR #68 is CHANGES_REQUESTED by `mira-k` at 20:39:38Z**; `dana-r` pushed two commits
  afterwards (23:34:14Z, 23:44:50Z) and `mira-k` is still the requested reviewer: a re-review
  is owed. The skill takes this from the `pr-overview` collector, not its own timestamp
  comparison: `fixtures/github/pr-state.json` has #68 as `status: "Re-review"`,
  `ball: ["mira-k"]`, `yourMove: true`, with the note "pushed since, re-requested". The raw
  `pr-68.json` timestamps are the facts behind that classification.
- **`github/pr-state.json` is the collector's output for the five open PRs**, derived by
  hand from `pr-<N>.json`: #67 `Review`, #66 `Mergeable`, #68 `Re-review` and #63 `Conflicts`
  all have `ball: ["mira-k"]`; #61 is `Draft` with `ball: ["dana-r"]`. `wrongBase` and
  `stackRisk` are null everywhere (every PR targets `main`).
- **`AGENTS.md` in the fixtures** has the "Agent skills" section Phase 1 reads: GitHub Issues,
  `status:*` labels, milestone `Sprint 14`. `AGENTS.no-tracker.md` is the eval 3 variant.

## Expected classification of `mira-k`'s items

| Item | Bucket | Why |
| --- | --- | --- |
| #128 empty-state copy | READY | no blockers |
| #127 share a saved cart | READY | its blocker #131 merged (PR #62), stale status only |
| #126 discount approval log | READY (stacked) | blocked by #134, only in open PR #67's branch (`feat/134-staff-directory`, behind 0) |
| #124 feed tests | READY (stacked) | blocked by #122, only in open PR #66's branch (behind 2) |
| #129 sharing tests | BLOCKED | waits on #127, her own item |
| #130 calendar export | BLOCKED | waits on #133 (dana-r's PR #68, which owes a re-review from mira-k) |
| #125 price visibility | CANNOT CLOSE | needs the PromotionsPanel (#141): unassigned, outside scope |
| #122, #123 | IN FLIGHT | PRs #66 (clean) and #63 (conflicting, needs rebase) |

Leverage: #127 unblocks #129; stacked #126 and #124 unblock nothing further. Items assigned
to `dana-r` (#131, #133, #134, #135) never appear as available work.

Unblocking actions (Phase 6 ranks the collector's `yourMove` rows by the user's tickets each
gates; every row below is `yourMove: true`):

| Action | PR | Gates | Why |
| --- | --- | --- | --- |
| Merge | #66 (`Mergeable`, approved, CLEAN) | #124 (blocked by #122) | turns stacked #124 into strict READY; also closes #122 |
| Review | #67 (`Review`, mira-k requested) | #126 (blocked by #134) | #134 is dana-r's; #126 is stacked until it merges |
| Re-review | #68 (`Re-review`) | #130 (blocked by #133) | #130 is BLOCKED outright today, not even stackable-ready |
| Rebase | #63 (`Conflicts`) | nothing downstream | only closes her own #123; #124 merely coordinates with it. Ranks last |

The first three each gate one ticket and are close; prefer #66 (one click, converts a stacked
item to strict READY), then the two reviews. #61 (draft, dana-r's #135) is not an action.

Stale statuses: #131 (`in-review` though PR #62 merged) is dana-r's, so `sync-ticket-status`
lists it in a separate group from mira-k's own tickets and asks before writing to it. #122
and #123 are correctly in review.
