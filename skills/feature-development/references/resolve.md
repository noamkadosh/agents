# Resolve: deriving the project context

Read this at step 1. Every fact below is derivable from the git remote, the item, or the
repo's own files. The ladders exist so that a new project works on first run with no
setup, and so the one case that genuinely cannot be derived produces a question rather
than a guess.

**The rule that governs all of it:** derive silently, report what you derived, and stop to
ask only where a wrong answer is expensive and unrecoverable. A wrong verify command
wastes a minute. A wrong repo gets a PR opened against the wrong project.

## The repo

1. **cwd is a git repo** → that's the repo. Done.
2. **cwd is a workspace of repos** (e.g. `~/Developer`) → narrow by evidence, in this
   order, and stop at the first that yields exactly one candidate:
   - a repo whose `AGENTS.md` or `CLAUDE.md` names the item's key prefix or project name
     (`grep -rl` across candidate repos is cheap)
   - a repo whose directory or remote name shares a token with the tracker project's name
   - the item's own text naming a repo or a path
3. **Still more than one, or zero** → ask, listing what you found. Do not open a PR
   against a repo inferred from a single weak signal.

Capture the remote once (`git remote get-url origin`); the tracker and GitHub steps key off
it.

The root checkout is usually on the base branch. If it isn't, say which branch it is on,
leave it there and carry on: the user is mid-something. Its working tree being *dirty* needs
no comment. You branch from `origin/<base>`, so neither can reach your worktree.

## The tracker

Read the project's `AGENTS.md` "Agent skills" section, written once per repo by
`/setup-matt-pocock-skills`. It names the tracker (GitHub Issues, Linear, local files, or
another) and the label vocabulary, and may point at a `docs/agents/` file saying how to
read, comment on and move an item. Follow it.

- **The item reference** (`#42`, `ABC-123`, a path, or plain language) resolves to one item
  through the tracker's own operations. Plain language that matches several → ask,
  listing them.
  Plain language that matches none, describing new work → it is a fresh idea; SKILL.md
  step 2 files it.
- **The status vocabulary** comes from that doc: which label or state means *in progress*
  and which means *in review*, if the tracker has them. Never hardcode a name; use what
  the doc says, and if it names none, skip the status change and say so.
- **The merge link** that closes the item from the PR is the tracker's own: `Closes #42`
  for GitHub Issues, the key in the branch or PR title for trackers that link on it. If
  the doc says nothing, ask once how this tracker closes an item.
- **No "Agent skills" section** → say the repo has no tracker configured, suggest
  `/init-github-project` (`/setup-matt-pocock-skills` for a tracker other than GitHub), and
  ask whether to continue without an item: the run then
  has no `<ITEM>`, so branch `<type>/<slug>` and skip every tracker step.

Do not write a config file for any of this.

## The base branch

```bash
git -C <root> symbolic-ref --short refs/remotes/origin/HEAD | sed 's|^origin/||'
```

That is the remote's default branch. Fall back to the root checkout's current branch only
if the symbolic ref is missing (`git remote set-head origin -a` repairs it). If
`AGENTS.md` names a different integration branch, that wins.

### When the default branch is the wrong base

Items that depend on each other often build on an earlier item still sitting in an
unmerged PR. Branch from `origin/main` then and you get a base missing the thing the
item builds on. So before creating the branch, check whether this item's dependencies
landed: the parent, the `blocks`/`blocked by` links, and earlier siblings.

```bash
gh pr list --state open --json number,headRefName,title --search "<KEY> OR <dependency-key>"
```

If a dependency is in an open PR, **say so and let the user pick**:

- **Stack on it.** Branch from that PR's head and open this PR with that branch as its
  base. The reviewer sees only this item's diff. The cost is that the PR is blocked until
  the parent merges and needs a rebase if the parent changes.
- **Wait.** Right when the dependency is close to merging, and simpler.

Either way the choice goes in the PR body: a reviewer on a stacked PR with no explanation
cannot tell an intentional stack from a botched branch.

## The verify commands

Detect, in this order, and stop at the first that yields commands:

0. **`bin/check` present** → verify is `bin/check`, fast is `bin/check-fast` (changed
   files only, for the after-edit loop). Stop here; the rest is the fallback for a repo
   without it.
1. `AGENTS.md` / `CLAUDE.md` stating how to check the project
2. `package.json` scripts. **Prefer a script that already combines the checks**
   (`verify`, `check`, `ci`, `validate`, `quality`), but read what it runs before trusting
   the name: some cover only lint and format. Otherwise take `lint`, `format`, `typecheck`,
   `test` if present, in that order (cheapest signal first). Skip the `:fix` variants:
   `format:fix` rewrites files and would fold unrelated reformatting into the diff. The
   lockfile picks the runner: `pnpm-lock.yaml` → `pnpm`, `yarn.lock` → `yarn`, else
   `npm run`.
3. `Makefile` targets `lint` / `test` / `check`
4. `Cargo.toml` → `cargo clippy` + `cargo test`; `pyproject.toml` → the configured linter
   + `pytest`; `flake.nix` → `nix flake check`
5. Nothing found → **verify is skipped, and skipped is not passed.** Say so in the report
   and the PR body.

Run the repo's git hooks first regardless.

**Resolve this to one chained command string, not a list**: `pnpm quality && pnpm
typecheck && pnpm test` is one round trip, where three calls each re-send the whole
conversation to collect one exit code.

## The deploy targets

A target is only a name: a system the change has to reach. The names, what each covers, and
`target_environment` (the pattern of GitHub's deployment environments) are in the repo's own agent
docs: its `AGENTS.md`, or the file that points at, such as `docs/agents/deployment.md`. Read them
there; never invent a name from a folder or a host.

- **No documented deployment** → no targets (`targets: []`), and no `target_environment`. Say so
  in the spec's Production verification. Don't ask and don't write such a doc unasked.
- A change that reaches none of the documented systems (docs or CI only) has none either.

## What to do with what you learned

Don't write a config file or propose committing one. It all re-derives in a few cheap calls next
run. The handoff (`references/resume.md`) is no exception: it belongs to one item, is never
committed, and gets a liveness check on resume.
