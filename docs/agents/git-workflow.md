# Git workflow: GitHub Flow

`main` is the only long-lived branch and is always deployable. All work lands
through a pull request; the user approves it and GitHub merges it
([ADR 22](../adr/0022-github-merges-once-the-user-approves.md)).

## Branches

- Branch from an up-to-date `origin/main`. One branch per change, one PR per branch.
- Name: `<type>/<slug>`, or `<type>/<issue-number>-<slug>` when a GitHub issue
  exists — `fix/headscale-proxy-timeouts`, `feat/412-daily-brief-dashboard`.
- Types match the commit types below.
- The root checkout stays on `main`; feature work happens in a worktree.

## Keeping a branch current

- Update by rebase, never by merging `main` in:
  `git pull --rebase origin main`, then `git push --force-with-lease`.
- An agent pushes and opens its PRs through `as-agent author`, where that is installed
  (`skills/feature-development/references/app-identity.md`).
- Never force-push `main` or a branch someone else is pushing to.
- A stacked PR whose base branch squash-merged must be rebased onto `main` and
  retargeted, or its commits strand. After `git fetch origin`, on the PR's branch,
  `pr-loop cut --repo <owner/repo> --pr <n> --onto origin/main` prints the
  `<cut>` for `git rebase --onto origin/main <cut>`. On exit 3 stdout is empty:
  the commits stderr names are unverified, and the user decides.

## Merging

- `main` requires `ci`, a passed `agent-review` check from the reviewer App and the user's
  approval. An agent switches on auto-merge with `pr-loop auto-merge`, and a push drops an
  earlier approval. A repo without these rules has the user merge instead.
- **Squash merge only** — the repository allows no other merge method. The PR
  title becomes the commit subject on `main` and the PR body becomes its
  message, so write both as the permanent record.
- PR title is a conventional commit: `<type>(<scope>): <summary>`, scope being
  the system, service, or app touched — `fix(headscale): …`,
  `feat(planner): …`. Types: `feat` `fix` `chore` `refactor` `docs`
  `test` `ci` `perf`; append `!` for breaking.
- PR CI checks the title and requires the scope. Correcting it reruns CI, with no new commit.
- Commits inside the branch can be as granular as useful; they do not survive
  the squash.
- GitHub deletes the branch after merge.
