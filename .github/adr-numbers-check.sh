#!/usr/bin/env bash
# A decision number names one document, so "ADR 14" can't mean two. Gaps are fine.
set -euo pipefail
shopt -s nullglob

declare -A record=()
highest=0 clashes=()
for file in "${1:?}"/[0-9]*.md; do
  name=${file##*/}
  number=$((10#${name%%[!0-9]*}))
  if [[ -v record[$number] ]]; then
    clashes+=("${record[$number]} and $file are both number $number")
  fi
  record[$number]=$file
  if ((number > highest)); then highest=$number; fi
done

if ((${#record[@]} == 0)); then
  echo "adr-numbers-check: no numbered decision record in $1" >&2
  exit 1
fi
if ((${#clashes[@]})); then
  for clash in "${clashes[@]}"; do
    printf 'adr-numbers-check: %s; the next free number is %04d\n' "$clash" "$((highest + 1))" >&2
  done
  exit 1
fi
