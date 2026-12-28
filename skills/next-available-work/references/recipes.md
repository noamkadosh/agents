# Recipes

Concrete calls for each phase. These are patterns, not incantations — adapt the field names
to whatever tracker and host the repo actually uses.

## Contents

- [Deriving the setup](#deriving-the-setup)
- [GitHub Issues](#github-issues)
- [Other trackers](#other-trackers)
- [Handling oversized tracker responses](#handling-oversized-tracker-responses)
- [Parsing prose dependencies](#parsing-prose-dependencies)
- [GitHub PR state](#github-pr-state)
- [Items shipping in parts](#items-shipping-in-parts)
- [Repo ground truth](#repo-ground-truth)

## Deriving the setup

```bash
git remote get-url origin                  # owner/repo for gh
git config user.email                      # who "I" am
git log --oneline -20                      # commit + item-reference convention
git branch -r --sort=-committerdate | head # active branch naming
```

The tracker itself comes from the "Agent skills" section of the project's `AGENTS.md` (and
the `docs/agents/` file it points at), never from guessing at the host.

## GitHub Issues

Use this when the project's `AGENTS.md` names GitHub Issues. The current scope is usually a
milestone (or a label the `docs/agents/` file names). Fetch only the fields you need:

```bash
gh issue list --milestone "<current>" --state all --limit 200 \
  --json number,title,state,labels,assignees,milestone \
  --jq '.[] | [.number, .state, (.assignees[0].login // "UNASSIGNED"), ([.labels[].name]|join(",")), .title] | @tsv'
```

**If those came back as work-breakdown parents**, get the children one level down. Parents
list them as sub-issues (or a task list in the body):

```bash
gh api repos/{owner}/{repo}/issues/<parent>/sub_issues --jq '.[] | [.number, .state, .title] | @tsv'
```

Tell-tale signs you're looking at parents, not stories: a suspiciously small result set,
titles that name a whole area rather than a unit of work, and every item listing children.

**Bodies, for the dependency graph** — fetch these only for the items you actually need edges
for:

```bash
gh issue view <n> --json number,title,state,labels,assignees,milestone,body
```

## Other trackers

Linear, local files and the rest: use the read operations the `docs/agents/` file
names, and request the same narrow field set (key, title, status, assignee, parent). The
phases above do not change; only the calls do.

## Handling oversized tracker responses

When a tool saves a too-large response to a file and hands back the path, don't read it
whole — probe, then extract:

```bash
F=<path-from-the-error>
jq 'length' "$F"
jq '.[0] | keys' "$F"

# compact table: number, assignee, status, parent, title
jq -r '.[] | [
  .number,
  (.assignee // "UNASSIGNED"),
  .status,
  (.parent // "-"),
  .title
] | @tsv' "$F" | column -t -s$'\t'

# link graph, if the tracker actually has one
jq -r '.[] | .number as $n | (.links // [])[] | [$n, .type, .number] | @tsv' "$F"
```

If that link query prints nothing, the project records dependencies in prose — go to the
next section.

## Parsing prose dependencies

The common convention is a section at the foot of the body:

```markdown
## Dependencies

* **Blocked by:** CART-02-T1, CART-04-T3
* **Coordinates with:** CART-07-T1 (promotions admin)
```

Rules that matter:

- **Blocked by → a hard edge.** **Coordinates with / relates to → no edge.** Getting this
  wrong makes every ticket look blocked.
- IDs are usually **work-breakdown IDs** (`CART-02-T1`), not tracker keys. Build the map by
  matching each ID against titles — projects that use this scheme normally prefix the title
  with it (`CART-02-T1 — Shared FeedReader`), so a substring match on title is
  reliable:

```bash
jq -r '.[] | [.number, .title] | @tsv' "$F" | grep -oP '^(\d+)\t(CART-\d+-T\d+)' | column -t
```

- A blocker that maps to **no item in scope**, or to one that's **unassigned**, is the
  CANNOT CLOSE signal. Check the referenced item's assignee and scope before calling
  anything ready.

## GitHub PR state

Open-PR state — merge-state, reviews owed, threads, CI, stacks, stale bases — comes from the
`pr-overview` collector (`~/.claude/skills/pr-overview/scripts/pr-state.sh`) in one call. The
one thing it doesn't cover is what merged recently, which is what silently satisfied blockers
(an author `my-authors.sh` prints is the user):

```bash
gh pr list --state merged --limit 15 \
  --json number,title,author,mergedAt \
  --jq '.[] | "#\(.number) \(.mergedAt) [\(.author.login)] \(.title)"'
```

## Items shipping in parts

The unfinished runs say what is in flight; merged `Part of` PRs only say what has shipped:

```bash
rg -H '^next_leg:' ~/.local/share/feature-development/*/handoff.md \
  | rg -v 'next_leg: *(plan|complete|check-failed|closed|abandoned)\b'
gh pr list --state merged --search '"Part of" in:body' --limit 50 --json number,body \
  --jq '.[] | "#\(.number) \([.body | scan("[Pp]art [Oo]f (?:#|[A-Z][A-Z0-9]+-)[0-9]+")] | join(", "))"'
```

The folder of each handoff found is named for its item, and its `repo_root` says which repo's. For
`next_leg: parts`, `planner parts <its plan_id>` prints each part's status and what it waits for.
Without a planner or an answer, go by the handoff and the PRs.

## Repo ground truth

**Did the blocker's artifact actually land?** A merged PR isn't proof the component is where
consumers expect it:

```bash
git fetch origin --prune -q
git ls-tree -r --name-only origin/main | grep -i '<component-name>'
```

**How far has a branch drifted, and how bad is the rebase?**

A branch name is its author's text and may hold `$(…)`, so read it from the PR into a variable, in the
same command that uses it, and never type it:

```bash
B="$(gh pr view <n> --json headRefName -q .headRefName)"
git rev-list --left-right --count "origin/main...origin/$B" \
  | awk '{print "behind="$1" ahead="$2}'

git merge-tree --write-tree origin/main "origin/$B" 2>/dev/null | grep '^CONFLICT'
```

Fewer commits behind and fewer conflicting files means it stabilises sooner — that's the
better base when recommending a stack, and the cheaper rebase when recommending an order.

**Is a branch mid-rebase?** Compare the remote tip's age against what the user says they're
doing. A tip that hasn't moved while they describe rebasing means the force-push hasn't landed
and anything branched off it will be rewritten:

```bash
B="$(gh pr view <n> --json headRefName -q .headRefName)"
git log -1 --format='%h %cr' "origin/$B"
```

## Transitioning stale tickets

Out of scope here — the `sync-ticket-status` skill owns diffing tracker status against repo
truth and doing the confirm-and-transition step. Hand it the ticket/PR pairs collected above
rather than re-deriving transition IDs in this skill.
