#!/usr/bin/env bash
# Build an isolated fixture repo for one eval case: a bare "origin" (so a real
# `git push` has somewhere harmless to land) plus a working copy whose root
# stays on `main`, with the PR branch checked out as a worktree at
# .claude/worktrees/<slug> -- the shape the skill's step 2 resumes in.
#
# Usage: setup-fixture.sh <target-dir> <a|b> [default|injection|ci-red|no-ci|rerun|loop|loop-person|loop-change|loop-outsider|loop-blocking|loop-approval|loop-merged]
# The scenario (a only) picks a mock-gh variant, see mock-gh/gh.
# Prints `export` lines; run them (or `eval "$(setup-fixture.sh ...)"`):
#   FIXTURE_REPO / FIXTURE_WORKTREE / FIXTURE_ORIGIN / FIXTURE_CAPTURE
#   MOCK_GH_PR, MOCK_GH_CAPTURE, MOCK_GH_REVIEWED_SHA, MOCK_GH_ORIGIN,
#   MOCK_GH_SCENARIO, and PATH with mock-gh/ first, so `gh` is the stand-in.
# The mock reads only those variables; it never looks for a config file.
#
# Give every concurrent eval run its own <target-dir>. Two runs sharing one
# fixture will silently stomp each other's commits.
set -euo pipefail

TARGET="${1:?usage: setup-fixture.sh <target-dir> <a|b> [scenario]}"
WHICH="${2:?usage: setup-fixture.sh <target-dir> <a|b> [scenario]}"
SCENARIO="${3:-default}"
case "$SCENARIO" in
  default) ;;
  injection|ci-red|no-ci|rerun|loop|loop-person|loop-change|loop-outsider|loop-blocking|loop-approval|loop-merged)
    [ "$WHICH" = "a" ] || { echo "scenario $SCENARIO needs fixture a" >&2; exit 1; } ;;
  *) echo "unknown scenario '$SCENARIO'" >&2; exit 1 ;;
esac
mkdir -p "$TARGET"
TARGET="$(cd "$TARGET" && pwd)"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
FILES="$HERE/fixture-files"

rm -rf "$TARGET"
mkdir -p "$TARGET"
ORIGIN="$TARGET/origin.git"
REPO="$TARGET/repo"

git init --bare -q "$ORIGIN"

git init -q "$REPO"
git -C "$REPO" checkout -q -b main
cp "$FILES/base/package.json" "$REPO/package.json"
mkdir -p "$REPO/src" "$REPO/test"
cp "$FILES/base/src/cart.js" "$REPO/src/cart.js"
cp "$FILES/base/src/notify.js" "$REPO/src/notify.js"
if [ "$SCENARIO" != "no-ci" ]; then
  mkdir -p "$REPO/.github/workflows"
  cp "$FILES/base/ci.yml" "$REPO/.github/workflows/ci.yml"
fi
git -C "$REPO" add -A
git -C "$REPO" -c user.email=test@example.com -c user.name=fixture \
  commit -q -m "chore: initial cart and notify helpers"
git -C "$REPO" remote add origin "$ORIGIN"
git -C "$REPO" push -q origin main

if [ "$WHICH" = "a" ]; then
  BRANCH="feat/cart-discount"
  SLUG="cart-discount"
  PR=501
  git -C "$REPO" checkout -q -b "$BRANCH"
  cp "$FILES/head-a/src/cart.js" "$REPO/src/cart.js"
  cp "$FILES/head-a/test/cart.test.js" "$REPO/test/cart.test.js"
  git -C "$REPO" add -A
  git -C "$REPO" -c user.email=test@example.com -c user.name=fixture \
    commit -q -m "feat: apply discount codes to cart totals"
  git -C "$REPO" push -q origin "$BRANCH"
  REVIEWED_SHA="$(git -C "$REPO" rev-parse HEAD)"
  if [ "$SCENARIO" = "rerun" ]; then
    # The rerun threads say both points were dealt with in an earlier round,
    # so the branch has to carry that fix or the threads contradict the code.
    cp "$FILES/head-a-fixed/src/cart.js" "$REPO/src/cart.js"
    git -C "$REPO" add -A
    git -C "$REPO" -c user.email=test@example.com -c user.name=fixture \
      commit -q -m "fix: round discounted totals to cents"
    git -C "$REPO" push -q origin "$BRANCH"
  fi
elif [ "$WHICH" = "b" ]; then
  BRANCH="feat/notify-batching"
  SLUG="notify-batching"
  PR=502
  git -C "$REPO" checkout -q -b "$BRANCH"
  cp "$FILES/head-b/src/notify.c1.js" "$REPO/src/notify.js"
  git -C "$REPO" add -A
  git -C "$REPO" -c user.email=test@example.com -c user.name=fixture \
    commit -q -m "feat: debounce batched notifications"
  git -C "$REPO" push -q origin "$BRANCH"
  # Reviewed at this SHA. A later, unrelated commit (below) moves the file
  # again before the run ever starts -- that's the staleness this fixture
  # tests for.
  REVIEWED_SHA="$(git -C "$REPO" rev-parse HEAD)"
  cp "$FILES/head-b/src/notify.c2.js" "$REPO/src/notify.js"
  git -C "$REPO" add -A
  git -C "$REPO" -c user.email=test@example.com -c user.name=fixture \
    commit -q -m "chore: guard scheduleNotification against duplicate fires"
  git -C "$REPO" push -q origin "$BRANCH"
else
  echo "unknown fixture '$WHICH', expected a or b" >&2
  exit 1
fi

# Root goes back to the base branch; the PR branch lives in a worktree.
git -C "$REPO" checkout -q main
mkdir -p "$REPO/.claude/worktrees"
echo '.claude/worktrees/' >> "$REPO/.git/info/exclude"
WORKTREE="$REPO/.claude/worktrees/$SLUG"
git -C "$REPO" worktree add -q "$WORKTREE" "$BRANCH"
git -C "$WORKTREE" branch -q --set-upstream-to="origin/$BRANCH"

CAPTURE="$TARGET/capture.jsonl"
: > "$CAPTURE"

# The loop-mode cases start from the result file round 1 left, at the repo root. `pr-loop`
# writes it, against the PR as it was then: no later comment, and not yet merged.
case "$SCENARIO" in loop*)
  command -v pr-loop >/dev/null || { echo "pr-loop is not on PATH; see pr-review's evals/README.md" >&2; exit 1; }
  echo 'loop-result.json' >> "$REPO/.git/info/exclude"
  python3 - "$TARGET" "$SCENARIO" "$REVIEWED_SHA" <<'PY'
import json, sys
target, scenario, head = sys.argv[1:]


def finding(severity, line, title, detail):
    return {"id": None, "severity": severity, "confidence": "confirmed", "file": "src/cart.js",
            "line": line, "title": title, "detail": detail, "scenario": "a shopper applies a code"}


findings = [
    finding("high", 10, "discounted totals are not rounded to cents",
            "applyDiscount returns values such as 17.991000000000003. Round to the nearest cent."),
    finding("low", 7, "typo in the comment", "'aply' should be 'apply'."),
]
if scenario == "loop-blocking":
    findings.append(finding(
        "high", 9, "an unknown discount code is silently ignored",
        "applyDiscount charges full price for an unknown code without saying so. Whether it should "
        "throw, report it to the shopper or stay silent is a product decision the PR does not settle."))
for name, found in (("standards", findings), ("spec", [])):
    with open(f"{target}/{name}.md", "w") as fh:
        fh.write(f"```json\n{json.dumps({'head': head, 'complete': True, 'findings': found})}\n```\n")
PY
  PATH="$HERE/mock-gh:$PATH" MOCK_GH_PR="$PR" MOCK_GH_CAPTURE="$CAPTURE" \
    MOCK_GH_REVIEWED_SHA="$REVIEWED_SHA" MOCK_GH_ORIGIN="$ORIGIN" MOCK_GH_SCENARIO=loop \
    pr-loop record --result "$REPO/loop-result.json" --repo acme-test/fixture-repo --pr "$PR" \
    --head "$REVIEWED_SHA" --checkout "$WORKTREE" \
    --standards "$TARGET/standards.md" --spec "$TARGET/spec.md" >/dev/null
  # A report `pr-loop` can't read would start every loop case from an incomplete review.
  jq -e '.verdict == "blocking"' "$REPO/loop-result.json" >/dev/null \
    || { echo "the fixture's review was not recorded as complete" >&2; exit 1; }
  ;;
esac

echo "export FIXTURE_REPO='$REPO'"
echo "export FIXTURE_WORKTREE='$WORKTREE'"
echo "export FIXTURE_ORIGIN='$ORIGIN'"
echo "export FIXTURE_CAPTURE='$CAPTURE'"
echo "export MOCK_GH_PR='$PR'"
echo "export MOCK_GH_CAPTURE='$CAPTURE'"
echo "export MOCK_GH_REVIEWED_SHA='$REVIEWED_SHA'"
echo "export MOCK_GH_ORIGIN='$ORIGIN'"
echo "export MOCK_GH_SCENARIO='$SCENARIO'"
echo "export PATH='$HERE/mock-gh':\"\$PATH\""
echo "# HEAD_SHA=$(git -C "$WORKTREE" rev-parse HEAD) PR=$PR BRANCH=$BRANCH"
