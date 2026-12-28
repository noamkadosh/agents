#!/usr/bin/env bash
# Exercises check-inline-text.sh against flagged and allowed recipes.
# shellcheck disable=SC2016 # the cases are recipe text, not shell to expand
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

expect() { # expect pass|fail <name> <markdown>
  printf '%s\n' "$3" >"$tmp/a.md"
  if bash "$here/check-inline-text.sh" "$tmp/a.md" >/dev/null 2>&1; then got=pass; else got=fail; fi
  [ "$got" = "$1" ] || { echo "check-inline-text: case '$2' expected $1, got $got" >&2; exit 1; }
}

expect pass title-file 'gh issue create --title "$(cat <title-file>)" --body-file <file>'
expect pass quote-file 'pr-loop new-series --result <file> --quote "$(cat <quote-file>)" --from session'
expect pass field-file 'gh api x --method POST -F body=@<reply-file>'
expect pass fixed-word 'gh issue close <n> --reason completed'
expect pass json-fields 'gh pr view <n> --json title,body'
expect pass prose 'Pass it with `--body-file <file>`; `--quote` leaves it open.'
expect fail body-double 'gh issue comment <n> --body "<text>"'
expect fail body-single "gh issue comment <n> --body '<text>'"
expect fail body-equals 'gh issue comment <n> --body="<text>"'
expect fail title-inline '  --title "<title>" --body-file <file>'
expect fail quote-inline "pr-loop decide --quote '<their words>' --from session"
expect fail reason-bare 'pr-loop decide --id <id> --reason <why it was not fixed>'
expect fail heredoc 'agent-log candidates add --text "$(cat <<'\''EOF'\'''
expect fail raw-field 'gh api x -f body="<text>"'
expect fail raw-field-at 'gh api x -f body=@<file>'
expect fail typed-field 'gh api x -F body="<text>"'
expect fail second-on-line 'x --title "$(cat <title-file>)" --body "<text>"'

# With no files named it lists them with git: skills and docs/agents, never eval cases.
git init -q "$tmp/repo"
cd "$tmp/repo"
bash "$here/check-inline-text.sh" || { echo "check-inline-text: an empty repo was rejected" >&2; exit 1; }
mkdir -p skills/a/evals/files skills/a/references docs/agents
echo 'gh pr create --title "<title>"' >skills/a/evals/files/case.md
bash "$here/check-inline-text.sh" >/dev/null || { echo "check-inline-text: an eval case was read" >&2; exit 1; }
for f in skills/a/references/x.md docs/agents/x.md; do
  echo 'gh pr create --title "<title>"' >"$f"
  if bash "$here/check-inline-text.sh" >/dev/null; then echo "check-inline-text: $f was not read" >&2; exit 1; fi
  rm "$f"
done
if GIT_DIR=$tmp/missing bash "$here/check-inline-text.sh" >/dev/null 2>&1; then
  echo "check-inline-text: a failed file listing passed" >&2
  exit 1
fi
echo "check-inline-text: ok"
