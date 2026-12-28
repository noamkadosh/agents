#!/usr/bin/env bash
# Runs shellcheck on the shell scripts among the given paths, relative to the repo root: bin/check shellcheck, bin/check cross-tree and bin/check-fast.
# Usage: .github/shellcheck.sh [--require | --names-only] path...   (--require: fail when no path is a shell script; --names-only: check names, lint nothing)
# Findings print as `file:line: message`. shellcheck comes from the PATH.
# A script is selected by a bash, sh or dash shebang, or by a .sh or .bash name. legacy/ is not linted, nor is zsh, which shellcheck cannot parse.
# A shebang under any other extension is an error: path-map.sh sees only names, so CI would skip the script.
set -euo pipefail

require=false names_only=false
case "${1-}" in
  --require) require=true; shift ;;
  --names-only) names_only=true; shift ;;
esac

rc=0
own=() default=()
for f in "$@"; do
  [[ $f != legacy/* && -f $f ]] || continue
  first=
  IFS= read -r first <"$f" || true
  if [[ $first =~ ^'#!'.*[/[:space:]](ba|da)?sh([[:space:]]|$) ]]; then
    if [[ ${f##*/} == *.* && ! $f =~ \.(ba)?sh$ ]]; then
      echo "$f:1: shell script that CI cannot recognise by name: end it in .sh or .bash, or drop the extension"
      rc=1
    else
      own+=("$f")
    fi
  elif [[ $f =~ \.(ba)?sh$ && ! $first =~ ^'#!'.*zsh ]]; then
    default+=("$f") # no shebang, or a placeholder such as @BASH@: checked as bash
  fi
done

if "$names_only"; then exit "$rc"; fi

if [ $((${#own[@]} + ${#default[@]})) -eq 0 ]; then
  if "$require"; then
    echo "no shell scripts found" >&2
    exit 1
  fi
  exit "$rc"
fi

# --norc: nothing outside the file's own directives may turn a rule off. -x follows sourced files.
lint() { shellcheck --norc -x -f gcc "$@" | sed 's/^\([^:]*:[0-9]*\):[0-9]*: /\1: /'; }
[ "${#own[@]}" -eq 0 ] || lint "${own[@]}" || rc=1
[ "${#default[@]}" -eq 0 ] || lint --shell=bash "${default[@]}" || rc=1
exit "$rc"
