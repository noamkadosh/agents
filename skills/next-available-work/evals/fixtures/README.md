# Frozen board snapshot — fictional project `acme/shop`, 2026-11-19 ~02:00 PST

A frozen board dataset used for reproducible evaluation, so runs don't depend on live APIs.
Treat every file here as the authoritative response you would have got from the live call,
as of the timestamp above. The tracker is GitHub Issues; the current scope is milestone
`Sprint 14`. The user is `mira-k`; the collaborator is `dana-r`. All data is invented.

## File layout

| File | Stands in for |
| --- | --- |
| `tracker/current-scope-and-referenced.json` | the current scope's items (work-breakdown parents), plus items referenced from one. `in_current_scope` distinguishes them. |
| `tracker/child-issues.json` | the children of those parents, with full bodies |
| `github/pr-list-open.json` | `gh pr list --state open` |
| `github/pr-list-merged.json` | `gh pr list --state merged` |
| `github/pr-state.json` | the `pr-overview` collector's output (`scripts/pr-state.sh`): one compact JSON object per line for each open PR (#67, #66, #68, #63, #61, in the script's newest-first order), as run by `mira-k`. Open-PR state for `next-available-work` Phases 4 and 6 comes from here, not from `gh pr view`. Derived by hand from the raw files below (script not run). |
| `github/pr-<N>.json` | the raw facts behind `pr-state.json`: `gh pr view <N>` — reviews, reviewRequests, statusCheckRollup, commits. The skill does not re-query these; they exist so the collector output can be checked. |
| `git/main-tree.txt` | `git ls-tree -r --name-only origin/main` |
| `git/main-log.txt` | `git log origin/main --oneline` |
| `AGENTS.md` | the repo's "Agent skills" section naming the tracker (GitHub Issues), its `status:*` labels, the `Sprint 14` milestone scope and the Dependencies convention — Phase 1 reads this |
| `AGENTS.no-tracker.md` | the same repo's `AGENTS.md` with no "Agent skills" section, for the case where no tracker is configured |
| `git/branch-state.tsv` | per-branch behind/ahead vs main, and tip commit date |

`pr-state.json` caveats, where the raw files carry less than the live GraphQL call: `url` is
built from the repo and number; `ci` is `SUCCESS` because every check run in the raw files
succeeded; `findings` is 0 because the raw reviews carry no line-comment counts and no
`- **P1 —` bullets; there are no review threads, so `unresolved` is empty. No PR has a
`wrongBase` or `stackRisk` (all five target `main`).

Item shape: `number`, `title`, `state`, `status` (a `status:*` label), `assignee`, `parent`,
`milestone`, `in_current_scope`, `sub_issues`, `links`, `body`.

## Scope

This snapshot exercises reasoning over board data, not query construction — you are handed
results rather than composing `gh` invocations. Verify query syntax against the live tools
separately.
