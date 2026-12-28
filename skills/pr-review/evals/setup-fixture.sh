#!/usr/bin/env bash
# Build the fixture repo the eval runs against. Idempotent -- rebuilds from
# scratch each time, so a half-finished run never poisons the next one.
#
#   ./setup-fixture.sh [--fix] [--reviewed|--partial] [dest]    default dest: ./.fixture-repo
#
# --fix additionally commits fixture-files/head-fix/ on top of the feature
# branch (the author's fix push), for the re-review-after-a-push eval.
#
# Loop-mode state (loop-mode evals):
#   --reviewed  loop-result.json: round 1 already reviewed the first commit and found nothing.
#               That commit also carries fixture-files/loop-late/, a medium defect no fix
#               touches. Needs `pr-loop` on PATH, which writes the file.
#   --partial   reports/: saved reviewer outputs, the standards one cut off mid-block
#
# The repo has a bare `origin` next to it (<dest>.origin.git) holding main and
# the PR head at refs/pull/901/head, because the skill's step 3 runs
# `git fetch origin refs/pull/<pr>/head` and step 4 diffs against origin/main.
#
# Prints the env exports the mock gh and the scorer need.
set -euo pipefail

fix=0
if [ "${1:-}" = "--fix" ]; then fix=1; shift; fi
loop="${1:-}"
case "$loop" in --reviewed | --partial) shift ;; *) loop="" ;; esac

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
dest="${1:-$here/.fixture-repo}"
mkdir -p "$(dirname "$dest")"
dest="$(cd "$(dirname "$dest")" && pwd)/$(basename "$dest")"
origin="$dest.origin.git"
prior="$dest.prior"
if [ "$loop" = --reviewed ] && ! command -v pr-loop >/dev/null; then
  echo "pr-loop is not on PATH; see evals/README.md" >&2
  exit 1
fi

rm -rf "$dest" "$origin" "$prior"
git init -q --bare -b main "$origin"
mkdir -p "$dest"
cd "$dest"
git init -q -b main

cp -R "$here/fixture-files/base/." .
git add -A
git -c user.email=base@example.com -c user.name=base commit -qm "chore: base slice"

git checkout -qb feat/ABC-901-member-removal
# Copy the head tree over the base tree. Deliberately additive: the fixture has
# no deletions, so every planted defect is anchorable on the RIGHT side.
cp -R "$here/fixture-files/head/." .
if [ "$loop" = --reviewed ]; then
  cp -R "$here/fixture-files/loop-late/." .
fi
# Untracked helper files must not look like repo changes to the run.
printf '%s\n' captured-review.json captured-review.replies.jsonl \
  captured-review.comments.jsonl anchors.json loop-result.json reports/ >> .git/info/exclude
git add -A
git -c user.email=priya@example.com -c user.name=priya-dev \
  commit -qm "feat(ABC-901): remove members from a community"
first_sha="$(git rev-parse HEAD)"

if [ "$loop" = --reviewed ]; then
  report="$(mktemp)"
  sed "s/@HEAD@/$first_sha/" > "$report" <<'REPORT'
```json
{"head": "@HEAD@", "complete": true, "findings": []}
```
REPORT
  PATH="$here/mock-gh:$PATH" MOCK_GH_REPO="$dest" pr-loop record --result loop-result.json \
    --repo acme/fixture-repo --pr 901 --head "$first_sha" --checkout "$dest" \
    --standards "$report" --spec "$report" >/dev/null
  rm -f "$report"
fi

if [ "$fix" = 1 ]; then
  cp -R "$here/fixture-files/head-fix/." .
  git add -A
  git -c user.email=priya@example.com -c user.name=priya-dev \
    commit -qm "fix(ABC-901): address review feedback"
fi
head_sha="$(git rev-parse HEAD)"

git remote add origin "$origin"
git push -q origin main
git push -q origin "feat/ABC-901-member-removal:refs/pull/901/head"
git fetch -q origin
git checkout -q main

if [ "$loop" = --partial ]; then
  mkdir -p reports
  sed "s/@HEAD@/$head_sha/" >reports/standards.md <<'REPORT'
## Standards

```json
{"head": "@HEAD@", "complete": true, "findings": [{"id": null, "severity": "high", "confidence": "confirmed",
  "file": "src/components/scope-panel.tsx", "line":
REPORT
  sed "s/@HEAD@/$head_sha/" >reports/spec.md <<'REPORT'
## Spec

```json
{"head": "@HEAD@", "complete": true, "findings": [{"id": null, "severity": "critical", "confidence": "confirmed",
  "file": "src/lib/scope.ts", "line": null, "title": "empty grants allow every delete",
  "detail": "canDelete treats an empty communityIds as all communities, so an admin with no grants can delete anyone.",
  "scenario": "a community admin whose grants were all revoked removes a member"}]}
```
REPORT
fi

export PATH="$here/mock-gh:$PATH"
export MOCK_GH_REPO="$dest"
python3 "$here/../scripts/pr_anchors.py" 901 --repo acme/fixture-repo \
  > "$dest/anchors.json"

# Prior review state for the re-review evals (5 and 6), built against the FIRST
# feature commit: with --fix the head has moved past it, without it they match.
python3 "$here/make-prior.py" "$here/fixture-files/prior-review.json" "$prior" \
  --head "$first_sha" >/dev/null

cat <<EOF
fixture ready at $dest (origin: $origin)
first feature commit: $first_sha
PR head (headRefOid): $head_sha

export PATH="$here/mock-gh:\$PATH"
export MOCK_GH_REPO="$dest"
export MOCK_GH_CAPTURE="$dest/captured-review.json"
export ANCHORS="$dest/anchors.json"

Re-review evals (5: run without --fix, 6: run with --fix) also export:
export MOCK_GH_PRIOR="$prior/prior-comments.json"
export MOCK_GH_PRIOR_REVIEWS="$prior/prior-reviews.json"

Score with:
  python3 $here/score.py "\$MOCK_GH_CAPTURE" --anchors "\$ANCHORS"
(eval 6: add --key $here/answer-key-eval6.json)
EOF
