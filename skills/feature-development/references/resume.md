# The handoff, and resuming from it

## The handoff file

`$RUN_DIR/handoff.md`, never in the worktree, where one careless `git add -A` would ship it. A
part of a split item has its own under `<ITEM>/parts/<id>/` (`part-run.md`).

It holds only what can't be re-derived. What git, the tracker, the spec or the plan already say
is a pointer, not a copy. **Write each entry the moment it happens**: a slice lands, a fork is
settled, a deviation is taken, a phase starts.

````markdown
```yaml handoff
item: ABC-123
next_leg: build                # the phase to run next: plan | build | review | publish | pr-review |
                               # ready | check | parts (Main) | complete | check-failed | closed |
                               # abandoned
completed_slices:              # the sha is what makes this checkable
  - { id: 1, sha: 4a91c02 }
next_slice: 2                  # null once every slice has landed
fix_rounds: 0                  # used so far in the local review

repo_root: /home/user/Developer/shop
worktree: /home/user/Developer/shop/.claude/worktrees/ABC-123-search-page
branch: feat/ABC-123-search-page
base_branch: main
stacked_on: null               # or the parent branch
stacked_at: null               # its head this branch sits on (`update.md`)
redo_of: null                  # a closed PR the user asked to redo (`part-run.md`)
parent: null                   # a part: { plan: <Main's plan id>, part: <id> }
adr_commit: null               # Main: the ADR commit its first part cherry-picks

tracker:
  kind: github-issues
  merge_link: "Closes #123"    # a part: "Part of #123"
  states: { in_progress: "in-progress", in_review: null }   # null: the tracker has none

verify: "pnpm quality && pnpm typecheck && pnpm test"   # or: none (skipped)
approval: planner              # or the user's words in chat, with the time; null until then
planner_wakes: true            # once any `Planner:` message has reached the run; false until then
pr: null                       # the URL, once open

artifacts:
  plan_id: add-search-page     # null without a planner; then targets and checks go here
  spec: .scratch/add-search-page
  adrs: [docs/adr/0007-search-ranking.md]
  research: $RUN_DIR/research.md
  findings: $RUN_DIR/findings.json
  pr_result: $RUN_DIR/pr-result.json
  deferred: $RUN_DIR/deferred-comments.md
  candidates: $RUN_DIR/candidates.md
```

## Decisions
<Each decision taken after the approval, and why. Earlier ones are in the spec, the ADRs and
`plan.history`.>

## Deviations
<Where the build departed from the spec, and why. Write "none" when there are none: "none" and
"nobody wrote it down" are different facts.>

## Overrides
<Each step the user skipped or forced, and their reason. "none" when there were none.>

## Open
<Anything unresolved.>
````

`next_leg: complete` means the production checks passed or weren't needed, and nothing else.
`quick-change` reads that key and value too: keep both.

## Resuming

**The file is the hint, git is the truth.** The last session may have stopped before it recorded
its last step.

```bash
git -C <repo_root> rev-parse --abbrev-ref HEAD               # mention it if not the base
git -C <worktree> fetch origin
git -C <worktree> log --oneline origin/<base_branch>..HEAD   # what landed (stacked: the parent's remote ref)
git -C <worktree> status --short
gh pr list --head <branch> --state all --json number,state,url
planner state <plan-id>; planner signal <plan-id>; planner followups <plan-id>
planner show <plan-id> | jq '{stage, round, blocked}'
```

A failed `planner` command never means nothing is waiting: see `planner.md`, "When a command fails".

Add the item's live status, read with the tracker's own view command.

Compare the commits with `completed_slices`:

| What you find | Do |
|---|---|
| `next_leg: parts` | you are Main: `parts.md`, "Resume". Nothing is built here to compare |
| `next_leg: plan`, a part | finish its start (`part-run.md`) |
| `next_leg: plan` | nothing is built, and uncommitted ADRs and glossary terms are expected. Continue step 4 from the plan's `stage` and `round` (without a planner, from the handoff); already `building`: finish its "On Approve" list. First fetch and bring the worktree up to date as in step 3, and read comments added to the item since |
| The recorded shas, no extras | continue at `next_leg` |
| Commits beyond the record | say so, map them to slices, continue after them |
| A sha is missing, its content is there | the branch was rebased: say so, update the shas, continue |
| A sha and its content are missing | **stop.** Don't rebuild or restore it; bring the user the divergence |
| Uncommitted changes | **stop and report.** Work cut off mid-slice can't be reconstructed |
| The worktree is gone, and the PR is merged | nothing is lost: continue at the production checks |
| The worktree is gone, and the PR is open or was never opened | `git -C <repo_root> worktree prune`, then `worktree add <worktree> <branch>`. Copy the approved `$RUN_DIR/review-v<n>` back to `.scratch/<name>` (a part: `part-run.md`'s copy); without one the spec is the item's body. Then compare the commits as above |

**Match a missing sha by content before calling it missing**, since a rebase changes every id:

```bash
git -C <worktree> show <recorded-sha> | git patch-id --stable
git -C <worktree> log -p origin/<base_branch>..HEAD | git patch-id --stable   # patch id, then commit
```

A rebase that resolved a conflict changes the patch id too. Then find the commit whose diff
delivers the slice's ticket. Only a slice with no such match is missing.

**Then act on a click nobody answered.** This session isn't woken for one made before it took the
plan over. When `planner signal` prints `acted_on: false`, or
`planner state` says `merged` or `deployed` while the plan says `ready`, handle it now as if it had
just arrived: an Approve starts the build, `deployed` starts the production checks. Do it before
any other plan write, which would mark the click as answered. Act on the `followups` choices too.

**Then continue:** enter the worktree, write the plan's `session_link` for this session and set
the title, read `spec.md`, the tickets, the Decisions and the Deviations, report in two or three
lines where things stand and anything that moved, and go on. A plan that is `blocked` still waits
for its answer: ask its question again.

- **`next_leg: check-failed`**: the fix is a new run. Give the failed check's evidence to the research.
- **`closed` or `abandoned`**: say so, and ask whether to start fresh.
- **A new run on the same item** starts clean: first move everything in `$RUN_DIR` into
  `$RUN_DIR/run-<n>/`, because `pr-loop` refuses another PR's result file and old follow-ups would be
  offered again. It takes a new plan id, and a new branch from `origin/<base_branch>`. `parts/` moves
  too, so not while `planner parts <old main>` shows a part still running: its session writes there.
- **A plan with no `item`**, its `title` a whole session title: at your next write add `item` and
  cut `title` down to the description.
- **`parent` holding an item number**: split off an item before parts existed. It is an ordinary
  run, and its PR closes its own item.
- **`next_leg: ship`, or `leg_completed`**: written by an earlier version of this flow. Take the
  phase from the commits, the PR and the plan's stage. A plan that has a `gate` keeps its own
  path: `publishing` only after the user's **Approve and publish** click, then `published`.
