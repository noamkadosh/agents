# Bringing a branch up to date

For a branch that no longer matches its base: a part's `update` message, `DIRTY` or `BEHIND` at step 9,
or the stack check. In a stack each session updates its own branch only, from the bottom up. A merged
or closed PR takes no push (`after-pr.md`, step 8). Nor does one whose review loop is at its limit with
a finding under `blocking` in `pr-loop status`: write its plan back and tell the user.

## The stack check

While a part's handoff has `stacked_on`, check before the local review, before
`gh pr create`, before every PR-loop round, before step 9 and on a rejected push. At `ready` the planner sends the message instead.

`git fetch --prune origin`, then
`gh pr list --head <stacked_on> --state all --json number,state,baseRefName`, taking the open one, else
the newest. Run the steps below if any of these holds, else go on:

- that PR merged, or is closed, or `planner parts <main>` shows its part Closed
- its part now ships another branch than `stacked_on`, as a redo does: `planner parts <main>` names
  that part's current plan in `plan`, and `planner show` gives its `branch`
- `git rev-parse origin/<stacked_on>` is not `stacked_at`
- this branch is pushed and `git merge-base --is-ancestor origin/<branch> HEAD` fails

A PR closed or left behind that the handoff's Decisions already settle is no reason by itself.

## The steps

A plan at `ready` goes to `pr-fixing` first. A branch that turns out to need nothing: write the plan
back as it is, so the message isn't sent again. With no PR yet: steps 1 to 3 without `gh pr edit` (a
branch never pushed: step 2 and the verify alone), then go on where you were. Before the local review,
also with a PR open: steps 1 and 2 and the verify, since the planner lets no push out before Publish.

1. **Take what GitHub did.** `git fetch --prune origin`. Where `origin/<branch>` is in `HEAD`, or
   `git reflog show <branch>` lists it (your own rebase was cut off before its push), GitHub did nothing:
   step 2. Else GitHub may have rebased the stack: it does when any PR below merges, at any depth
   (`planner parts <main>` shows it). With no PR below merged, someone else moved the branch: stop
   (reason 1). Else:
   - **The old head**, the one you last pushed, is the newest commit in `git reflog show origin/<branch>`
     that `HEAD` contains (at `ready`, `HEAD` itself). If `HEAD` contains none, it is the newest one marked
     `update by push`.
   - Count N with `git rev-list --count <stacked_at>..<old head>`, and take GitHub's head, replaying
     what you hadn't pushed: `git rebase --onto origin/<branch> <old head>`.
   - `stacked_at` is now `git rev-parse origin/<branch>~N`: write it into the handoff.
     `git log --oneline <stacked_at>..HEAD` lists this PR's commits and no others. One from below means
     GitHub dropped a commit of yours that came out empty: take one less for N. One of yours missing:
     take one more.
2. **Rebase.** Where `HEAD` already contains the new base's head, skip the rebase only, not the
   retarget or the record. Conflicts: `resolving-merge-conflicts`.
   - Not stacked: `git rebase origin/<base>`.
   - On a PR that is still open, its part still on that branch:
     `git rebase --onto origin/<its branch> <stacked_at>`.
   - On a PR that merged: the new base is the branch it merged into. Where this PR still targets the
     old one, `as-agent author gh pr edit <n> --base <new base>`. Then
     `git rebase --onto origin/<new base> <stacked_at>`, which replays only this PR's commits: a
     squash-merge leaves the lower ones looking new.
   - On a PR closed or abandoned, or whose part now ships another branch: rebase nothing, and the
     steps end here. The user decides. A plan that was at `ready` goes back there: tell them that its
     page names the way out. Before `ready` no page does, so set `blocked` with `from` and one
     question: move this part off that branch, reopen that PR, or drop the part. Put their answer
     under the handoff's Decisions. A move they ask for goes by what became of the lower part:
     - not redone: `git rebase origin/<default>`, plain, since `--onto` from `stacked_at` would drop
       code this PR needs
     - a redo or new branch still open: `git rebase --onto origin/<its branch> <stacked_at>`
     - a redo that merged: `git rebase --onto origin/<default> <stacked_at>`, since a plain one would
       replay the abandoned commits

     Then `gh pr edit <n> --base`, record it as below and go on from step 3.

   `stacked_at` is the lower branch's head this one sits on. A handoff without it, or with one that
   isn't in `HEAD`: after the fetch, that commit is what
   `pr-loop cut --repo <owner/repo> --onto origin/<new base> --pr <n>` prints (`--parent <lower PR>`
   in place of `--pr` with no PR yet). Exit 0 saying a parent may be missing, with a listed commit
   that isn't this PR's: run it again adding `--parent <that PR>`. Exit 3: show its reason and every unverified cut it names. Where stderr names `--parent`,
   ask which PR it was built on and run again with it; else ask which commit is this PR's first, and
   take its parent. Exit 1: report the failure.
   Check that `git log --oneline origin/<new base>..HEAD` lists this PR's commits and no others. Then
   record it: on an open PR's branch (also one the lower PR merged into), `stacked_on` is that branch
   and `stacked_at` its `git rev-parse origin/<it>`; on no PR's, both are `null`. `base_branch` is
   the new base, in the plan's `pull_request.base` too.
3. **Verify**, also when nothing was rebased, **then push:**
   `as-agent author git push --force-with-lease origin <branch>` (`app-identity.md`).
4. **CI green** (`publish.md`, section 4). Red: step 8.3. In a PR-loop round, or after a rejected push,
   the steps end here: `mark` and reply for fixes you pushed, then step 8.1. At the loop's limit, or
   before step 9 or from `ready`, go on to step 5, so a clean PR gets `carry` and no new round.
5. **Carry the review over.** The reviewed head is `reviewedHead` in
   `pr-loop status --result <file> --head <HEAD>`: the last head a review read, however often the branch
   moved since. Where it is `HEAD` itself, there is nothing to carry; a check missing there was not
   posted, and `pr-loop comments --result <file>` posts it. Else:

   ```bash
   pr-loop carry --repo <owner/repo> --pr <n> --from <the reviewed head>
   ```

   - **It names your `HEAD` as carried, or as passed already:** go on.
   - **It says GitHub still shows the old head, or names another head than yours:** wait a moment and run
     it once more.
   - **It refuses:** the new head is reviewed (step 8.1).
   - **It says `no agent-review check posted`** (no reviewer App): it compared nothing. Go on only if you
     ran the rebase yourself and it had no conflict. Otherwise the new head is reviewed.

   With `limitReached` the new head can't be reviewed: switch auto-merge off, set `ready` without
   `auto_merge`, and tell the user it isn't merge-ready and that **Request changes** on the page, or
   their words here, starts new rounds (`after-pr.md`, step 9).
6. **Finish as step 9 does:** auto-merge (`publish.md`, section 7), skipped while still stacked on an
   open PR, then `ready`, with `auto_merge: true` only on exit 0 and the field removed otherwise.
   Without it the rebased head merges nothing on the user's approval.

Then handle any other reason the message named.
