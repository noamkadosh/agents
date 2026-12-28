---
name: file-size
description: Doctrine for keeping source files focused and small — thresholds, split heuristics, and when refactoring makes things worse. Use when a file is growing, when deciding whether to split a module, or during review.
---

# File Size

Keep source files reviewable and single-purpose by applying concrete size thresholds
and split heuristics.

**If the repo enforces this with a lint rule, the lint rule wins** — its numbers are the
team's decision. Use this skill for the judgment the rule can't express: *where* to cut.

## Thresholds

- Soft target: ≤ 200 lines per source file.
- Hard ceiling: 400 lines — split before adding more.
- Functions: ≤ 50 lines; nesting ≤ 3 levels.
- Exemptions: generated code, vendored files, test fixtures, schemas, config/manifests,
  and language-specific boilerplate. Apply judgment.

Crossing a threshold is a prompt to look, not an order to split. A file over the line
that reads cleanly and has one job is fine; say so and move on.

## Split heuristics

Split when you see:

- Multiple responsibilities in one file.
- Mixed abstraction levels — orchestration sitting beside byte-twiddling.
- Repeated prefixes or suffixes in symbol names (`userFetch`, `userParse`, `userCache`).
- An import block growing disproportionately to the file's job.
- "utils" / "helpers" drift — a file accumulating things that belong nowhere else.

## How to split

- Extract by responsibility, not by line count. Cutting a 400-line file into two 200-line
  files that must be read together makes it worse.
- Co-locate types with their primary consumer.
- Prefer named sibling modules over deep nesting.
- Name the new module for what it *is*, not for what was left over.

## When not to split

- A single cohesive concept that would lose readability when scattered.
- Splitting would create circular imports.
- The file is config, manifest, schema, or generated.
- The only available cut leaves two halves with a chatty interface between them —
  that's a worse module boundary than the long file.

## Output

None — this skill informs implementation and review decisions.
