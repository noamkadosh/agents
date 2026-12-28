#!/usr/bin/env bash
# Starter lint rules. Edit the ignore globs in lint-rules/ to fit this repo.
# Usage: lint-rules/check.sh [files...]
#   no files: rule self-tests, the whole tree and clippy
#   files:    just those, without clippy
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"
rc=0

if [ -d lint-rules/typescript ]; then
  scan=()
  sources=()
  for f in "$@"; do
    case "$f" in
      *.ts | *.tsx)
        scan+=("$f")
        sources+=("$f")
        ;;
      package.json | */package.json) scan+=("$f") ;;
    esac
  done
  if [ "$#" -eq 0 ]; then
    ast-grep test
    bash lint-rules/typescript/check-suppression-reason-test.sh
  fi
  if [ "$#" -eq 0 ] || [ "${#scan[@]}" -gt 0 ]; then
    sg_rc=0
    raw=$(ast-grep scan --json=stream ${scan[@]+"${scan[@]}"} 2>&1) || sg_rc=$?
    found=$(printf '%s\n' "$raw" | jq -R -r -f lint-rules/findings.jq)
    if [ -n "$found" ]; then
      printf '%s\n' "$found"
      rc=1
    elif [ "$sg_rc" -ne 0 ]; then
      printf 'ast-grep failed: %s\n' "$raw"
      rc=1
    fi
  fi
  # A same-line `// ast-grep-ignore` hides its own finding from the rule, so this check covers it.
  if [ "$#" -eq 0 ] || [ "${#sources[@]}" -gt 0 ]; then
    bash lint-rules/typescript/check-suppression-reason.sh ${sources[@]+"${sources[@]}"} || rc=1
  fi
fi

if [ -d lint-rules/rust ]; then
  manifests=()
  # .cargo-checksum.json marks a vendored crate, which is not ours to lint.
  own_package() { [ ! -f "$(dirname "$1")/.cargo-checksum.json" ] && grep -q '^\[package\]' "$1"; }
  if [ "$#" -eq 0 ]; then
    while IFS= read -r f; do
      if [ -f "$f" ] && own_package "$f"; then manifests+=("$f"); fi
    done < <(git ls-files --cached --others --exclude-standard -- Cargo.toml '*/Cargo.toml')
    bash lint-rules/rust/check-exact-versions-test.sh
  else
    for f in "$@"; do
      case "$f" in
        Cargo.toml | */Cargo.toml)
          if own_package "$f"; then manifests+=("$f"); fi
          ;;
      esac
    done
  fi
  if [ "${#manifests[@]}" -gt 0 ]; then
    bash lint-rules/rust/check-exact-versions.sh "${manifests[@]}" || rc=1
    if [ "$#" -eq 0 ]; then
      for f in "${manifests[@]}"; do
        cargo clippy -q --all-targets --manifest-path "$f" -- -D warnings || rc=1
      done
    fi
  fi
fi

exit "$rc"
