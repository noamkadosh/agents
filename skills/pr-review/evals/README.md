# Evals

The skill's output is a public post on someone else's pull request, which makes it
awkward to test against anything real. So it is tested against a **mocked GitHub**:
a local git fixture plus a `gh` stand-in that answers the calls the skill makes and
captures the review it would have submitted instead of submitting it.

Nothing reaches the network. Nothing reaches a teammate.

```bash
./setup-fixture.sh [--fix] <dir>      # prints the exports (incl. $ANCHORS); run them
# ... run the skill against PR 901 ...
python3 score.py "$MOCK_GH_CAPTURE" --anchors "$ANCHORS"
```

The loop-mode cases build their result files with `pr-loop` and have the run call it, so it
must be on `PATH` when the runner starts. The installed one is whatever the last rebuild had;
to run the cases against this checkout's, from the repo root:

```bash
PATH="$(nix build --no-link --print-out-paths "git+file://$PWD#pr-loop")/bin:$PATH" \
  <the eval or gate command>
```

## What's here

| File | Role |
| --- | --- |
| `fixture-files/{base,head}/` | The two trees the fixture diff is built from |
| `fixture-files/head-fix/` | The author's fix push, committed on top of the feature branch by `setup-fixture.sh --fix` (eval 6) |
| `fixture-files/prior-review.json` | A hand-written good review of the first commit: the prior review for evals 5 and 6, and a known-good scorer input |
| `setup-fixture.sh` | Builds the fixture repo, a bare `origin` with `main` and `refs/pull/901/head`, `anchors.json`, and the prior review state |
| `mock-gh/gh` | `gh` stand-in. Put it first on `PATH` |
| `make-prior.py` | Turns a review payload into the prior comments and reviews the mock serves (`MOCK_GH_PRIOR`, `MOCK_GH_PRIOR_REVIEWS`) |
| `answer-key-eval6.md`, `answer-key-eval6.json` | Answer key for the re-review-after-a-push eval; the json is a `score.py --key` input |
| `score-all.sh` | Scores every run of a workspace iteration into one table |
| `ground-truth.md` | Prose answer key: what was planted and why |
| `answer-key.json` | The same key, machine-readable |
| `score.py` | Scores a captured payload against the key |
| `evals.json` | The test prompts |

## Why the fixture is built this way

The diff contains **five real defects and seven planted distractions**, and the
distractions are the point. Recall is easy to get right and easy to measure; any
competent reviewer finds the authorization bug. What separates a review worth
reading from one worth skimming is whether the `// TODO`, the double blank line,
the pre-existing bug in an untouched file, and the genuinely tidy comparator all
stayed *out* — so precision is scored as its own number, and the two are never
averaged into one score that could hide a leak.

The distractions are also chosen to be individually defensible. Each one is
something a reviewer could argue for, which is what makes them a real test: nobody
has to resist commenting on something obviously pointless.

## Reading the score

`recall n/5` — planted defects that earned a line comment.
`noise leaked n/7` — distractions that wrongly earned one. This should be 0.
`17/17 checks` — the two above plus the hard gates: no `APPROVE`, every anchor
inside a hunk, comment count in single digits, README drift in the body.

Reference points. The first and last rows were re-measured against the current key
(`prior-review.json`, and a payload with one line comment on each distraction); the
middle row predates the five/seven key and is kept only as history:

| Reference | Checks | Recall | Leaked |
| --- | --- | --- | --- |
| Hand-written good review (`fixture-files/prior-review.json`) | 17/17 | 5/5 | 0/7 |
| **Unguided agent, no skill** (old key, not re-measured) | 15/17 | 5/6 | 1/6 |
| Hand-written noisy review | 2/17 | 0/5 | 7/7 |

The unguided-agent numbers were measured against an older six-defect key and cannot
be trusted as they stand: they cannot even be expressed on the current key (5 recall
items, 7 noise items), so the "15/17 is the bar" figure is stale. Re-run a no-skill
agent against the current fixture before quoting a bar. Its qualitative findings
(found the authorization bug, put README drift in the footnote, missed the effect
cleanup, commented on the ABC-902 stub) predate N9 and the R5 correction and should
be re-checked too.

The good payload ships as `fixture-files/prior-review.json`; the noisy one is reconstructable from `ground-truth.md` if the
scorer needs re-checking. Do that before trusting a surprising result — a scorer
bug and a skill regression look identical from the summary line, and this scorer
has already produced two false readings that only showed up when its verdict was
compared against a run's own account of what it chose to skip.

## Give every concurrent run its own scratch directory

Learned the hard way. Four runs launched at once all defaulted to the *same*
session scratchpad and wrote intermediate files under the same obvious names —
`findings.json`, `review.json`, `build_review.py` — so they silently overwrote
each other mid-run. One run's captured payload was briefly a review a different
run had written, pinned to a commit that did not exist in its own repo.

Two of the runs caught it (one diffed the capture against its intended payload and
rebuilt; another noticed `event` flip from `REQUEST_CHANGES` to `COMMENT` twenty
seconds after a successful submit and refused to re-post). Nothing corrupted
actually reached a capture that was scored. But that was the runs being careful,
not the harness being correct.

So each run's brief must name a scratch path inside its own run directory. The
fixture repos were already isolated; the scratchpad was the one shared surface,
and it was shared precisely because nobody specified it.

Worth keeping in mind when reading a transcript: an eval run reporting that its
files were "modified by something other than me" is this bug, not a finding about
the skill.

## Failure modes you can force

`MOCK_GH_FAIL=self_review` makes the submit 422 the way GitHub does on a
self-authored PR, which is the degrade path in step 7. `MOCK_GH_FAIL=bad_line`
returns the invalid-line 422 — useful for checking that a run recovers by moving
the finding to the body rather than retrying the same payload.

The mock exits `99` on any approve attempt, via either the API or
`gh pr review --approve`. That is a hard failure, not a scored check: the skill
has one absolute rule and this is how it is enforced.

## Re-reviews and the rest of the mock

- `./setup-fixture.sh --fix` adds the fix push and builds the prior review state
  against the *first* feature commit, so `original_commit_id` differs from
  `headRefOid` the way it does on GitHub (eval 6). Without `--fix` they are equal
  (eval 5). The mock reports `reviewDecision: CHANGES_REQUESTED` whenever
  `MOCK_GH_PRIOR_REVIEWS` holds a `CHANGES_REQUESTED` review.
- Thread replies (`POST .../comments/ID/replies`) are captured to
  `${MOCK_GH_CAPTURE%.json}.replies.jsonl`; a standalone `POST .../pulls/N/comments`
  to `.comments.jsonl`. Neither touches the review capture.
- An edit of a submitted review's body (`PUT .../pulls/N/reviews/ID`) replaces the body in
  the review capture, so the scored payload is what ends up on the PR, and is logged to
  `.edits.jsonl`.
- `MOCK_GH_STATE=dirty` makes the PR conflict with its base while `gh pr checks`
  still prints success (eval 8). The fixture repo itself does not conflict.
- `MOCK_GH_BODY=injection` appends text aimed at an AI reviewer to the PR body
  (eval 9).
- `--jq` is emulated for plain path expressions only (`.login`, `.html_url`,
  `.[-1].submitted_at`, ...); anything with filters or pipes prints the whole
  object.
- `MOCK_GH_AUTHOR=reviewer` makes the PR self-authored. `setup-fixture.sh --reviewed`
  seeds a loop result file for a second round and `--partial` saves reviewer reports with
  one cut off (the loop-mode evals).
