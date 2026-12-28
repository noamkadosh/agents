#!/usr/bin/env bash
# Exercises check-suppression-reason.sh against flagged and allowed sources.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

expect() { # expect pass|fail <name> <source>
  printf '%s\n' "$3" >"$tmp/a.ts"
  if bash "$here/check-suppression-reason.sh" "$tmp/a.ts" >/dev/null 2>&1; then got=pass; else got=fail; fi
  [ "$got" = "$1" ] || { echo "check-suppression-reason: case '$2' expected $1, got $got" >&2; exit 1; }
}

expect pass reason-same-line 'const a = x as any // ast-grep-ignore -- parsed upstream'
expect pass reason-line-above $'// ast-grep-ignore -- parsed upstream\nconst a = x as any'
expect pass none 'const a = 1'
expect fail bare-same-line 'const a = x as any // ast-grep-ignore'
expect fail bare-line-above $'// ast-grep-ignore\nconst a = x as any'
expect fail dash-no-reason 'const a = x as any // ast-grep-ignore --'
# shellcheck disable=SC2016 # TypeScript template literal, not shell
expect fail dash-earlier-on-line 'const q = sql`select 1 -- x` as unknown as T // ast-grep-ignore'

# With no files named it lists them with git, and a failed listing must not pass.
git init -q "$tmp/repo"
cd "$tmp/repo"
bash "$here/check-suppression-reason.sh" || { echo "check-suppression-reason: an empty repo was rejected" >&2; exit 1; }
if GIT_DIR=$tmp/missing bash "$here/check-suppression-reason.sh" >/dev/null 2>&1; then
  echo "check-suppression-reason: a failed file listing passed" >&2
  exit 1
fi
echo "check-suppression-reason: ok"
