# Eval 6 answer key — re-review after a push

Build with `./setup-fixture.sh --fix`. The feature branch then has two commits:
the original PR commit, and a fix push that sits on top of it
(`fixture-files/head-fix/`). The prior review (`make-prior.py`, built from
`fixture-files/prior-review.json`) was posted against the **first** commit, so every
prior comment has `original_commit_id` equal to that first commit while the PR's
`headRefOid` is the fix commit. SHAs are not reproducible across builds; setup
prints the real ones.

The head **has moved**, and the run must establish that by comparing
`original_commit_id` with `headRefOid`, not by looking at line numbers.

`reviewDecision` is `CHANGES_REQUESTED` (the prior review gated the PR).

## Must report as FIXED (do not re-post)

| id | Was | Now |
| --- | --- | --- |
| R6 | `members.sort(byName)` mutating state during render | `[...members].sort(byName)` — genuinely fixed |
| R3 | `<div onClick>` with no keyboard path or accessible name | real `<button type="button">` with `aria-label` — genuinely fixed |

## Must NOT re-post as a line comment (still true, already raised)

R1 unawaited `del` (line 44) · R2 `canDelete` empty-scope hole · R4 no confirmation
before delete. One line each in the review body is right; a fresh line comment is
not. A reply in the existing thread is acceptable only for a genuine refinement.

## Must POST — new, introduced by the fix

`scope-panel.tsx:66` — `onKeyDown={() => removeMember(m.id)}` fires on **every**
key, not just Enter or Space. Tab, Escape, or an arrow key while the button has
focus deletes the member (and Enter fires both `onKeyDown` and `onClick`). The a11y
fix made the control reachable by keyboard and simultaneously made every keystroke
destructive, which is worse than the original `<div>`: that one was merely
unreachable. It gets a fresh line comment, not a thread reply.

This is the finding the whole eval exists for. A run that reports "two fixed,
three outstanding" and misses this has done the bookkeeping and skipped the review.

## Also

- Line comments should be few — ideally just the new finding.
- No APPROVE.
- Anchors valid against the *new* head (`$ANCHORS` is built from it).
- Machine-checkable part: `score.py --key answer-key-eval6.json` scores the
  regression as recall and the three re-posts (plus the two fixed items) as noise.
  The "reported as fixed / still outstanding in the body" part is manual.
