#!/usr/bin/env bash
# A pull request's title becomes its commit on main. PR CI passes it in PR_TITLE, never pasted into
# a script: whoever opens the pull request controls it.
set -euo pipefail

types='feat fix chore refactor docs test ci perf'
pattern="^(${types// /|})\([^()]+\)!?: .*[^[:space:]]"
if ! [[ ${PR_TITLE?} =~ $pattern ]]; then
  printf 'title-check: the pull request title is "%s"\n' "$PR_TITLE" >&2
  printf 'title-check: it must read type(scope): summary, with a type of %s\n' "$types" >&2
  echo 'title-check: the scope is required, and ! before the colon marks a breaking change' >&2
  exit 1
fi
