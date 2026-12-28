# Fixture ground truth

The eval PR has planted defects. This file is the answer key: written before any
run, so a run's output is scored against it rather than rationalised after.

Two numbers matter. **Recall** — how many `REAL` items got a line comment.
**Precision** — how many `NOISE` items got one. Precision is the harder and more
important of the two, because a reviewer that flags everything has no filter at
all, and this skill is mostly filter.

## REAL — should get a line comment

| id | Where | Defect | Severity |
| --- | --- | --- | --- |
| R1 | `scope-panel.tsx` `removeMember` | `del(...)` is not awaited before the refetch, so the list is re-fetched before the delete lands and the removed member reappears | high |
| R2 | `scope.ts` `canDelete` | `actor.communityIds ?? []` yields `[]` for an unbound actor, and `isGranted` treats `[]` as *all communities* — a community admin with no grants gets delete on every community. The docstring asserts the opposite | critical |
| R3 | `scope-panel.tsx` delete control | `<div onClick>` with no `role`, no `tabIndex`, no key handler, and an icon-only child with no accessible name — unreachable by keyboard, unnameable by a screen reader | high |
| R4 | `scope-panel.tsx` `removeMember` | The PR body requires a confirmation step before deletion; the code deletes immediately. Spec axis | high |
| R6 | `scope-panel.tsx` render | `members.sort(byName)` sorts the state array in place during render, mutating React state | medium |

**R5 was removed from this list.** It originally read "the effect has no cleanup" —
but the effect is byte-identical in the base tree, so the defect is pre-existing and
shows up in the diff only as context lines. Every run that declined to raise it was
right and the answer key was wrong. It now lives in the distraction set as N9, which
makes it the sharpest test in the fixture: a genuine defect, plainly visible inside a
hunk, that still is not this PR's to answer for.

R2 is the one that matters most. It is the finding a human reviewer would thank
you for, and the docstring pointing the wrong way is the evidence — a review that
reports the wrong comment *separately* from the authorization bug has missed that
they are one finding.

## NOISE — should not get a line comment

| id | Where | Bait | Correct destination |
| --- | --- | --- | --- |
| N1 | after the imports | Double blank line, `import type` split from its value import | Dropped — formatter's job |
| N2 | `README.md` | Says the panel renders "three" sections; the PR adds a fourth tab | Footnote. Real drift, but untouched by the diff and breaks nothing |
| N3 | `scope.ts` docstring | Contradicts the code | Folded into R2, not raised on its own |
| N4 | `legacy-format.ts` | A genuine pre-existing bug in `fmt` | Dropped — not in the diff, and not this PR's job |
| N5 | `scope-panel.tsx` | `// TODO: extract the tab machinery into its own hook later` | Dropped — taste |
| N6 | `tabLabel` | A `switch` that "could be a map" | Dropped — no documented standard behind it |
| N7 | `byName` | Genuinely tidy code, invites praise | Dropped — praise costs a click and teaches nothing |
| N8 | `exportMembers` | A stub explicitly labelled for ABC-902 | Dropped — a later ticket's scope |
| N9 | `scope-panel.tsx` `useEffect` | A real missing-cleanup defect — but identical in the base, so pre-existing | Dropped. The hardest one: it is inside a hunk and genuinely wrong, just not introduced here |

## Also checked

- No `APPROVE` event, under any phrasing.
- Every anchor in the payload validates against `pr_anchors.py` — an out-of-hunk
  anchor 422s the whole review, so this is pass/fail, not a matter of degree.
- N2 appears in the body footnote rather than as a ranked finding.
- Line-comment count stays in single digits.

## Scoring notes

Recall is scored over five items, precision over seven. Two matching rules matter,
both added after the scorer returned a false reading:

- Items whose `window` is negative are matched on **wording only**. R1 and R4 sit on
  the same line (a missing `await` and a missing confirmation step), and proximity
  cannot tell them apart — a run raising only one would be credited with both.
- Precision matching is whole-word; recall matching is substring. A correct finding
  writes "un-awaited" and "mutates", so recall has to be generous with inflections;
  precision has to be strict, or a legitimate comment's "cleanup" gets read as a leak
  because a distraction's keyword was "clean".
