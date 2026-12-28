#!/usr/bin/env bash
# Fails on a command in agent docs that carries a title, body, quote, reason or note in the command itself.
# Such text can be someone else's: an apostrophe breaks the command, and `$(…)` or a backtick in it runs.
# The one allowed form reads a file: `--title "$(cat <title-file>)"`, `--body-file <file>`, `-F body=@<file>`.
# Usage: check-inline-text.sh [file.md...]   (no files: every skill and docs/agents page, eval cases left out)
set -euo pipefail

if [ "$#" -eq 0 ]; then
  files=()
  # A temp file, not a process substitution: its status cannot be waited for before bash 4.4, and macOS has 3.2.
  list=$(mktemp)
  trap 'rm -f "$list"' EXIT
  git ls-files -z --cached --others --exclude-standard -- 'skills/*.md' 'docs/agents/*.md' >"$list"
  while IFS= read -r -d '' f; do files+=("$f"); done <"$list"
else
  files=("$@")
fi

rc=0
for f in ${files[@]+"${files[@]}"}; do
  case "$f" in
    skills/*/evals/*) continue ;;
  esac
  [ -f "$f" ] || continue
  awk -v file="$f" '
    {
      line = $0
      gsub(/"\$\(cat <[a-z-]+>\)"/, "FILE", line)
      if (line ~ /(^|[^A-Za-z0-9-])--(title|body|quote|reason|text|notes)[ =]+["\047<$]/ ||
          line ~ /(^|[^A-Za-z0-9-])(-f|--raw-field)[ =]*["\047]?(title|body)=/ ||
          line ~ /(^|[^A-Za-z0-9-])(-F|--field)[ =]*["\047]?(title|body)=[^@]/) {
        print file ":" NR ": text inside a command; write it to a file and pass \"$(cat <text-file>)\", --body-file or -F body=@<file>"
        bad = 1
      }
    }
    END { exit bad }
  ' "$f" || rc=1
done
exit "$rc"
