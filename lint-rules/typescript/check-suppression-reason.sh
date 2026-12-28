#!/usr/bin/env bash
# Fails on an `ast-grep-ignore` comment with no `-- <why>`.
# The require-suppression-reason rule cannot see a same-line `// ast-grep-ignore`: the comment suppresses its own finding.
# Usage: check-suppression-reason.sh [file.ts...]   (no files: every tracked or untracked-unignored .ts/.tsx)
set -euo pipefail

if [ "$#" -eq 0 ]; then
  files=()
  # A temp file, not a process substitution: its status cannot be waited for before bash 4.4, and macOS has 3.2.
  list=$(mktemp)
  trap 'rm -f "$list"' EXIT
  git ls-files -z --cached --others --exclude-standard -- '*.ts' '*.tsx' >"$list"
  while IFS= read -r -d '' f; do files+=("$f"); done <"$list"
else
  files=("$@")
fi

rc=0
for f in ${files[@]+"${files[@]}"}; do
  # Same ignores as the ast-grep rules.
  case "$f" in
    legacy/* | */node_modules/* | */dist/* | */build/* | *.d.ts | */fixture-files/*) continue ;;
  esac
  [ -f "$f" ] || continue
  awk -v file="$f" '
    {
      i = index($0, "ast-grep-ignore")
      if (i == 0) next
      rest = substr($0, i + length("ast-grep-ignore"))
      if (rest !~ /[ \t]--[ \t]+[^ \t]/) { print file ":" NR ": ast-grep-ignore needs a reason (`-- <why>`)"; bad = 1 }
    }
    END { exit bad }
  ' "$f" || rc=1
done
exit "$rc"
