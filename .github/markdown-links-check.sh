#!/usr/bin/env bash
# Rejects a relative link in a Markdown file that points at nothing. Takes any file names and reads the .md ones.
# Code blocks between fences and `code` are skipped, and so is the target "url", the placeholder in examples.
# It looks on disk, so a link to a file git ignores passes here and fails in CI.
# Not seen: an anchor that no longer exists, HTML links, and a target on the line after its "(".
# Reported although it is code: a link in a block that is only indented; use a fence.
set -euo pipefail

files=()
for file in "$@"; do
  # ./ keeps awk from reading a name with "=" as an assignment.
  if [[ $file == *.md && -f $file && ! -L $file ]]; then files+=("./$file"); fi
done
if ((${#files[@]} == 0)); then
  echo "markdown-links-check: no Markdown files found" >&2
  exit 1
fi

# Prints "file<tab>line<tab>target" per link. CI's awk is mawk, so no {n} in a pattern.
links=$(awk '
  BEGIN { target = "(<[^>]*>|([^()[:space:]]|\\([^()[:space:]]*\\))+)" }
  function report(link) {
    gsub(/^<|>$/, "", link)
    printf "%s\t%d\t%s\n", substr(FILENAME, 3), FNR, link
  }
  # Removes `code`, which ends at a run of as many backticks as opened it.
  function prose(rest,    done, ticks, tail, skipped) {
    while (match(rest, /`+/)) {
      done = done substr(rest, 1, RSTART - 1)
      ticks = RLENGTH
      rest = tail = substr(rest, RSTART + RLENGTH)
      skipped = 0
      while (match(tail, /`+/)) {
        skipped += RSTART + RLENGTH - 1
        if (RLENGTH == ticks) { rest = substr(rest, skipped + 1); break }
        tail = substr(tail, RSTART + RLENGTH)
      }
    }
    return done rest
  }
  FNR == 1 { fence = "" }
  {
    line = $0
    # A fence can sit in a quote or a list item.
    sub(/^[[:space:]>]*(([-*+]|[0-9]+[.)])[[:space:]]+)?/, "", line)
    if (match(line, /^(```+|~~~+)/)) {
      marks = substr(line, 1, RLENGTH)
      after = substr(line, RLENGTH + 1)
      if (fence == "") {
        if (marks ~ /~/ || after !~ /`/) { fence = marks; next }
      } else if (index(marks, fence) == 1 && after ~ /^[[:space:]]*$/) { fence = ""; next }
    }
    if (fence != "") next

    line = prose($0)
    if (match(line, "^[[:space:]]*\\[[^]^][^]]*\\]:[[:space:]]*" target "([[:space:]]+[\"\047(].*)?[[:space:]]*$")) {
      definition = line
      sub(/^[[:space:]]*\[[^]]*\]:[[:space:]]*/, "", definition)
      match(definition, "^" target)
      report(substr(definition, 1, RLENGTH))
    }
    while (match(line, "\\]\\([[:space:]]*" target)) {
      link = substr(line, RSTART + 2, RLENGTH - 2)
      line = substr(line, RSTART + RLENGTH)
      sub(/^[[:space:]]*/, "", link)
      report(link)
    }
  }
' "${files[@]}")

scheme='^[A-Za-z][A-Za-z0-9+.-]*:'
dead=0
while IFS=$'\t' read -r file number link; do
  path=${link%%[#?]*}
  if [[ -z $path || $path == url || $link == //* || $link =~ $scheme ]]; then continue; fi
  if [[ $path == *%* ]]; then printf -v path '%b' "${path//%/\\x}"; fi
  case $path in
    /*) path=.$path ;; # GitHub reads a leading / as the top of the repo
    *) if [[ $file == */* ]]; then path=${file%/*}/$path; fi ;;
  esac
  if [ ! -e "$path" ]; then
    printf '%s:%s: the link to %s points at no file\n' "$file" "$number" "$link" >&2
    dead=1
  fi
done <<<"$links"
exit "$dead"
