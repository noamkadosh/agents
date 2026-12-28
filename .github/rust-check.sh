#!/usr/bin/env bash
# Rust formatting and clippy for bin/check clippy and bin/check-fast, so both use the same settings.
# Usage, from the repo root: .github/rust-check.sh format|clippy|clippy-short path...
#   format        rustfmt on each .rs path
#   clippy        clippy, once on each crate that owns a .rs, Cargo.toml or Cargo.lock path, which need not exist
#   clippy-short  the same, one line for each finding
# legacy/ is skipped. format and clippy-short print `file:line: message`, clippy its full diagnostics, with paths
# from the crate. The toolchain comes from the PATH.
set -euo pipefail

mode=$1
shift
rc=0
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT

# crate_of <file>: the directory of the nearest Cargo.toml above it.
crate_of() {
  local dir
  dir=$(dirname "$1")
  until [ -f "$dir/Cargo.toml" ]; do
    [ "$dir" != . ] && [ "$dir" != / ] || return 1
    dir=$(dirname "$dir")
  done
  echo "$dir"
}

format() {
  local f=$1 crate edition dir line hunks
  if ! crate=$(crate_of "$f"); then
    echo "$f:1: no Cargo.toml above it, so its edition is unknown"
    rc=1
    return
  fi
  edition=$(sed -n 's/^edition *= *"\([0-9]*\)".*/\1/p' "$crate/Cargo.toml")
  if [ -z "$edition" ]; then
    echo "$crate/Cargo.toml:1: no edition"
    rc=1
    return
  fi
  dir=$(dirname "$f")
  # Through stdin, so rustfmt reads this file alone and not the modules it declares. From its
  # directory, so the config is the one `cargo fmt` would find.
  if ! (cd "$dir" && rustfmt --edition "$edition") <"$f" >"$out/formatted" 2>"$out/errors"; then
    awk -v file="$f" '
      /^error/ && message == "" { message = $0 }
      match($0, /<stdin>:[0-9]+/) { print file ":" substr($0, RSTART + 8, RLENGTH - 8) ": rustfmt " message; found = 1; exit }
      END { exit !found }
    ' "$out/errors" || printf '%s:1: rustfmt failed: %s\n' "$f" "$(<"$out/errors")"
    rc=1
    return
  fi
  # One finding per differing hunk, at the line where the file stops matching rustfmt.
  hunks=$(diff -U0 "$f" "$out/formatted" | sed -n 's/^@@ -\([0-9]*\).*/\1/p' || true)
  for line in $hunks; do
    echo "$f:$line: not formatted by rustfmt (run: cargo fmt --manifest-path $crate/Cargo.toml)"
    rc=1
  done
}

clippy() {
  local cargo bin host crate
  # clippy takes its default limits, without a word, from a config directory that has no clippy.toml.
  [ -e clippy.toml ] || { echo "rust-check: no clippy.toml in $PWD" >&2; exit 1; }
  export CLIPPY_CONF_DIR=$PWD
  cargo=$(command -v cargo) # on its own line: a failure inside an argument substitution is lost
  bin=$(dirname "$cargo")
  # Resolved, so a linked bundle and `nix shell` name the same path and cargo does not rebuild between them.
  OPENSSL_DIR=$(realpath "$bin/..")
  export OPENSSL_DIR
  host=$(rustc -vV | sed -n "s/^host: //p")
  for crate in "$@"; do
    # Every crate is built for the host: the pinned toolchain carries no wasm32 target (statusbar's
    # .cargo/config.toml sets one), and clippy needs none. cargo's paths are relative to the crate.
    if [ "$mode" = clippy ]; then
      (cd "$crate" && cargo clippy --quiet --all-targets --locked --target "$host" -- -D warnings) || rc=1
    else
      (cd "$crate" && cargo clippy --quiet --all-targets --locked --target "$host" --message-format=short -- -D warnings 2>&1) |
        sed "s|^\([^ :/][^:]*\.rs\):\([0-9]*\):[0-9]*: |$crate/\1:\2: |" || rc=1
    fi
  done
}

case "$mode" in
  format)
    for f in "$@"; do
      if [[ $f == *.rs && $f != legacy/* && -f $f ]]; then format "$f"; fi
    done
    ;;
  clippy | clippy-short)
    crates=()
    declare -A seen=()
    for f in "$@"; do
      [[ $f != legacy/* ]] || continue
      case "$f" in
        *.rs | Cargo.toml | */Cargo.toml | Cargo.lock | */Cargo.lock) ;;
        *) continue ;;
      esac
      # A .rs file outside every crate has nothing to lint; format reports it.
      crate=$(crate_of "$f") || continue
      [ -z "${seen[$crate]-}" ] || continue
      seen[$crate]=1
      crates+=("$crate")
    done
    [ "${#crates[@]}" -eq 0 ] || clippy "${crates[@]}"
    ;;
  *)
    echo "rust-check: unknown mode '$mode'" >&2
    exit 2
    ;;
esac
exit "$rc"
