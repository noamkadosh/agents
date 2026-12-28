---
name: consolidate-memory
description: 'Audit an auto-memory store aggressively — measure its cost, verify each entry against AGENTS.md and the code, delete most of it, and rebuild survivors as a few short entries. Use when memory has become a per-session tax — "clean up my memory", "prune the memory files", "memory is eating my context", "why is memory costing so much", "is memory worth keeping", "consolidate my memories", or a usage breakdown shows Memory files near the top — or when an entry needs re-homing to a global rule, a repo convention or a skill step.'
---

# Memory audit

Tidying is not the goal. Default verdict on every entry is **retire**, and the burden is on the
entry to earn its permanent place.

## Ground rules

**Measure before and after.** Call `get_usage` (`mcp__ccd_session_mgmt__get_usage`) first and quote
the Memory files figure. It is the number that justifies the work and the only honest way to report
the result. Re-measure at the end; note that the reading only drops in a *new* session, since this
one already loaded the old set.

**Do not delegate this.** Classification needs the user's own taxonomy and their judgement about
their own preferences. A subagent returns a plausible list of keepers that all restate AGENTS.md.

**Aggressive is the point.** A previous pass that kept 22 of 41 entries was wrong. Expect to delete
80–90%. If the survivor list runs past a handful, the tests below are being applied too gently.

**Back up before deleting.** `tar czf /tmp/<project>-memory-backup-<date>.tgz .` in the memory
directory, then verify the archive lists the expected file count before `rm`. Cheap insurance
against your own misjudgement.

## 1. Inventory in one call

The memory directory is `~/.claude/projects/<cwd-with-slashes-as-dashes>/memory/`.

Dump everything in a single call — `for f in *.md; do echo "=== $f ==="; cat "$f"; done` — rather
than reading files one at a time. On a large store this overflows into a persisted output file;
read that file's pages instead of re-running per-file reads.

Note the aliases: `ls` is eza and `du` is dust on this machine, and both reject flags a chained
command assumes. Use `command ls` inside chains.

## 2. Verify upstream before classifying — not after

**This is the step that gets skipped, and skipping it produces a confidently wrong audit.** Before
judging any entry, read what the always-loaded instructions currently say: `~/.agents/AGENTS.md`,
the repo's `AGENTS.md` and `CLAUDE.md`, and the relevant code or docstring.

Drift runs both directions. An entry may be *already absorbed* upstream (delete it), or it may
*contradict* a stale line upstream (fix the line, then delete the entry). A memory that has quietly
become a patch layer over stale documentation is the worst case: it costs every session and hides a
fix nobody made.

## 3. Three tests — any yes means retire

Load the `knowledge-routing` skill now: its residency tests are the bar here, and steps 4 and 5 use
the rest of it. Applied to an existing entry:

1. **Already stated upstream.** Conventions, branch and commit formats, ticket discipline and
   architecture rules are usually already in one of the AGENTS.md files.
2. **Self-announcing.** The mirror image earns a keep: a failure that reports *success*, or one that
   stays silent, is exactly what memory is for.
3. **Spent.** Status narratives ("ticket unblocked", "access granted") age into pure cost.

What survives is narrow: **silent or false-positive failure modes, and corrections the user
actually issued about how they want to be worked with.**

## 4. Route what does not belong in memory

Deleting is not the only outcome. For each entry that carries real information but fails the memory
test, name its true home per "Pick the home" in `knowledge-routing`, and offer the move; a small
burn, this repo *and* this machine, personal, stays in memory.

**Migration does not save tokens** — AGENTS.md is always loaded too. Migrate for reach and
correctness (a repo fact should ship with the repo; a global preference should fire in every repo),
and delete for cost. Say which you are doing; conflating them is how an audit produces no saving.

## 5. Rebuild, don't append

Write survivors fresh rather than editing in place:

- **Five lines, not fifty**, per "Write the rule, not the post-mortem" in `knowledge-routing`, plus
  how to apply it. Collapse layered "superseded, actually…" sections to the current rule.
- **Minimal frontmatter** — `name`, `description`, `metadata.type`. Drop `originSessionId` and
  `modified`.
- **Rewrite `MEMORY.md` from scratch**: one line per survivor, no orphan pointers.
- Check `[[wikilinks]]` in survivors still resolve; drop links to retired entries.

## 6. Report

Give the before/after file count and bytes, the measured token figure, where the backup is, and —
briefly — the *shape* of what went, grouped by which test it failed. The grouping is what teaches
the user's future sessions to write fewer bad entries; a flat list of 36 filenames teaches nothing.

Flag honestly if a deletion carries risk: entries capturing corrections the user issued are cheap as
one-liners but costly to re-earn, so they usually survive in compressed form rather than dying.
