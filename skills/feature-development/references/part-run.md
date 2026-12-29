# A part's run

A part is one PR of a plan that ships as several (ADR 21 of the homelab repo). **Main**, the session
that planned the item, starts a session for each part with Main's plan id, the part id and the item.
That session starts here, then runs steps 5 to 10 as any item does.

**The item stays Main's.** A part never edits, comments on or closes it: skip every step that would
(its status, its body, the tracker comment, closing or reopening it). Its PR says `Part of #N`,
never `Closes`. Its questions are asked in its own session, where it also stops and resumes. Its run
ends at its own `done` or `check-failed`, even for the last part.

**Its `$RUN_DIR`** is `~/.local/share/feature-development/<ITEM>/parts/<id>/`, with its own handoff;
one already there means resume (`resume.md`), unless you were told to redo it (below). The folder
above is Main's: read it, write nothing in it, and take nothing from another worktree.

## Start, in place of steps 2 and 4

Do step 1, and step 3 as written here, in the worktree you were started in. Main's and other parts'
branches and worktrees are no collision; this part's approved branch already existing is, except on
a redo.

1. **Read Main's plan.** `planner show <main>`: the part's entry in `parts` (`title`, `branch`,
   `targets`, `checks`), `target_environment`, and `<v>`, the last number in `versions`, the approved
   one. With Main at `review`, `<v>` is a draft unless `planner signal <main>` is an `approve` with
   `acted_on: false` (an earlier version's approve stays, with `true`): say so and end the turn; Main
   says when to go on.
   `planner parts <main>`: its `n`. The base branch is the one your prompt names. Only without one,
   take `start_from` (`null`: the default branch); it is printed only while the part's waits are met.
2. **Name the branch and put it on its base.** `git branch -m <branch>`, `git fetch --prune origin`.
   Check there is nothing to lose: `git status --porcelain` is empty and `git reflog show <branch>`
   shows no commit made on it. Then `git reset --keep origin/<base>`; else ask. A base gone from `origin` merged:
   take the branch it merged into. A base that is another part's branch means stacked: `stacked_on`
   is that branch, `stacked_at` this `HEAD`, and `update.md`'s stack check runs now. Then
   `git cherry-pick` any commit your prompt names.
3. **Copy the part's spec**, with `<name>` = `<main>-<id>`, also the part's plan id:

   ```bash
   mkdir -p .scratch/<name> && cp -r ~/.local/share/feature-development/<ITEM>/review-v<v>/parts/<id>/. .scratch/<name>/
   ```

4. **Write the handoff:** `next_leg: plan`, `parent: { plan: <main>, part: <id> }`, `merge_link`
   `Part of #N`, `approval` "through plan <main>", `planner_wakes` as `<ITEM>/handoff.md` has it.
5. **Write the plan, first at stage `building`:** `item`, `title` (the part's), `summary`, `repo`,
   `branch`, `change: ".scratch/<name>"`, `parent` as above, `targets`, `checks` and
   `target_environment` as Main's plan has them, `round: 1`, `questions: []`, `session_link`. That
   write takes the approval from Main's plan, with no click (`planner.md` has the commands). **A plan
   that was ever in `grilling` or `review` can't**, so never write those first. A refusal names the
   difference and the way out: follow it, taking the spec from step 3's copy, not from Main's worktree.
6. Set the session title (`<project> · `, then what the write printed) and `next_leg: build`, and go
   to step 5.
   Briefs point at `<ITEM>/research.md`; `<ITEM>/review-v<v>/spec.md` is the whole item, for context
   only.

## Redoing a part

The user has decided it, so ask nothing again.

- **Its PR was closed:** the plan stands, with no new click. In the worktree your handoff names, move
  `pr-result.json` into `$RUN_DIR/run-<r>/`, set the handoff's `redo_of: <that PR>`, `pr: null` and
  `next_leg: build`, and write the plan at `building` without `auto_merge`, keeping its `rounds` (the
  round names count on them, so the new PR's first review shows as PR Review 2 or later) and its `pr`
  until the new number replaces it. A `base_branch` that merged and is gone: `update.md`, step 2,
  first. Build what the user asks, and open a new PR from the same branch.
- **Your prompt names a `-<k>` plan id:** the earlier plan was abandoned. Move everything in
  `$RUN_DIR` into `$RUN_DIR/run-<r>/`. Leave the old branch and worktree as they are: your branch is
  `<branch>-<k>`. Start as above; `building` is refused, so publish at `review` for the click.

## Messages for a part

- **Its branch needs bringing up to date:** `update.md`.
- **The user approved a change to the part.** In this order:
  1. With auto-merge on, switch it off (`as-agent author gh pr merge <n> --disable-auto`), or GitHub can
     merge the old version meanwhile. Step 9 switches it on again.
  2. Replace `.scratch/<name>` with the copy from step 3 at Main's new version, match the branch,
     targets, checks and `target_environment`, and write `building` without `auto_merge`. Until
     then the planner takes no other working stage, only `blocked`.
  3. In the handoff: `next_leg: build`, `fix_rounds: 0`, the tickets the change adds or alters taken out
     of `completed_slices`, and the first of them as `next_slice`. Where `pr-result.json` exists, restart
     its rounds: `pr-loop new-series --result <file> --quote "$(cat <quote-file>)" --from planner`,
     the file holding `Approve on <main> v<v>`.
     The plan's `rounds` stay and the round names count on, so the first review can be called a later or
     the Final one.
  4. Go on from step 5 with the open PR. If the change gave the part another branch, a PR can't follow:
     in place of `new-series`, move `pr-result.json` into `$RUN_DIR/run-<r>/`, set the handoff's
     `pr: null` (the plan keeps its `pr` until the new number replaces it), open a new PR from the new
     branch, and tell the user that the old one is theirs to close.
