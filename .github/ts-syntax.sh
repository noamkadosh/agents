#!/usr/bin/env bash
# Reports TypeScript that does not parse among the given paths: bin/check ast-grep and bin/check-fast.
# Usage: .github/ts-syntax.sh [--require] path...   (--require: fail when no path is a TypeScript file)
# Findings print as `file:line: message`. esbuild comes from the PATH.
set -euo pipefail

require=false
if [ "${1-}" = --require ]; then require=true; shift; fi

ts=() tsx=()
for f in "$@"; do
  [ -f "$f" ] || continue
  case "$f" in
    *.ts) ts+=("$f") ;;
    *.tsx) tsx+=("$f") ;;
  esac
done

if [ $((${#ts[@]} + ${#tsx[@]})) -eq 0 ]; then
  if "$require"; then
    echo "no TypeScript files found" >&2
    exit 1
  fi
  exit 0
fi

out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
rc=0

# parse <file>...: esbuild has no parse-only mode, so what it compiles is thrown away.
parse() {
  local raw status=0
  # An empty tsconfig: the tree's own must not decide what parses.
  raw=$(esbuild --outdir="$out" --tsconfig-raw='{}' --log-level=error --log-limit=0 --color=false "$@" 2>&1) || status=$?
  [ "$status" -ne 0 ] || return 0
  rc=1
  printf '%s\n' "$raw" | awk '
    /\[ERROR\]/ { sub(/^.*\[ERROR\] /, ""); message = $0; next }
    message != "" && /^    [^ ].*:[0-9]+:[0-9]+:$/ {
      sub(/^    /, ""); sub(/:[0-9]+:$/, ""); print $0 ": " message; message = ""; found = 1
    }
    END { exit !found }
  ' || printf 'ts-syntax: esbuild failed (exit %s): %s\n' "$status" "$raw"
}

# Two calls: in one, x.ts and x.tsx would both compile to x.js and fail.
[ "${#ts[@]}" -eq 0 ] || parse "${ts[@]}"
[ "${#tsx[@]}" -eq 0 ] || parse "${tsx[@]}"
exit "$rc"
