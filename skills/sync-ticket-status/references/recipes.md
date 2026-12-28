# Recipes

## Contents

- [PR ground truth](#pr-ground-truth)
- [Verifying the artifact landed](#verifying-the-artifact-landed)
- [Stale base branch](#stale-base-branch)
- [Transitioning tickets](#transitioning-tickets)

## PR ground truth

The user's PRs are those of every author `my-authors.sh` prints (their login, then their
author App), so each list runs once per author. If it fails, stop and report its error.

Both lists end a line with the PR's `Part of` mention, when it has one.

**All open PRs for the user, one line each:**

```bash
authors="$(~/.claude/skills/pr-overview/scripts/my-authors.sh)" || exit 1
while read -r a; do
  gh pr list --state open --author "$a" --limit 40 \
    --json number,title,headRefName,baseRefName,isDraft,mergeable,mergeStateStatus,reviewDecision,statusCheckRollup,body \
    --jq '.[] | "#\(.number) base=\(.baseRefName) \(.mergeable)/\(.mergeStateStatus) review=\(if .reviewDecision=="" then "NONE" else .reviewDecision end) draft=\(.isDraft)  \(.title)  \([.body | scan("[Pp]art [Oo]f (?:#|[A-Z][A-Z0-9]+-)[0-9]+")] | join(", "))"'
done <<<"$authors"
```

**Recently merged** — these are what silently made a ticket done:

```bash
authors="$(~/.claude/skills/pr-overview/scripts/my-authors.sh)" || exit 1
while read -r a; do
  gh pr list --state merged --author "$a" --limit 15 \
    --json number,title,mergedAt,baseRefName,body \
    --jq '.[] | "#\(.number) \(.mergedAt) base=\(.baseRefName) \(.title)  \([.body | scan("[Pp]art [Oo]f (?:#|[A-Z][A-Z0-9]+-)[0-9]+")] | join(", "))"'
done <<<"$authors"
```

**Per-PR detail**, including CI:

```bash
gh pr view <N> --json number,mergeable,mergeStateStatus,reviewDecision,statusCheckRollup \
  --jq '"\(.mergeable)/\(.mergeStateStatus) review=\(.reviewDecision) checks=" +
        ([.statusCheckRollup[]? | "\(.name // .context)=\(.conclusion // .state)"]|join(","))'
```

## Verifying the artifact landed

A merged PR isn't proof the ticket's deliverable is where consumers expect it. Before calling
a ticket Done on the strength of a merge, confirm the thing it promised is actually on main:

```bash
git fetch origin --prune -q
git ls-tree -r --name-only origin/main | grep -i '<component-name>'
```

## Stale base branch

If a PR's base branch was itself squash-merged into main (this repo's convention — confirm via
`AGENTS.md`/`CLAUDE.md`), the base's tip is no longer an ancestor of main. GitHub still reports
the PR as mergeable — it's diffing against the dead branch, not main:

```bash
git fetch origin --prune -q
git merge-base --is-ancestor origin/<base> origin/main && echo "base is live" || echo "STALE BASE"
```

A stale base means the PR would merge into a branch nobody will ever look at again and its
commits would strand while GitHub and the tracker both read green. Flag this regardless of
what status the ticket is currently in — it's a repo-state emergency, not a lag.

## Transitioning tickets

Ask before changing anything — some of these are other people's tickets, and some
disagreements are judgment calls, not lag.

**Use the project's own vocabulary.** The `docs/agents/` file the "Agent skills" section
points at names the states or labels (for example which label means *in review*). If it names
none for a state, skip that transition and say so.

**GitHub Issues** keeps status as labels plus open/closed:

```bash
gh issue edit <n> --remove-label "<old status label>" --add-label "<new status label>"
gh issue close <n> --reason completed   # only when Done, not closed by its PR, and never for a `Part of` PR
```

**Other trackers** (Linear, local files, and the rest): use the transition operation the
`docs/agents/` file names. Transition IDs are per-project: list the available transitions
and read them, don't assume the common defaults.
