#!/usr/bin/env bash
# Fails on a Cargo.toml dependency requirement that is not `=MAJOR.MINOR.PATCH`.
# ast-grep cannot parse TOML, and hand-parsing it misses valid spellings (single quotes, dotted keys, spaced headers),
# so the requirements come from `cargo metadata`, which has already normalised them. Needs cargo, jq and rg.
# Path and git dependencies carry no registry version and are skipped.
# Usage: check-exact-versions.sh Cargo.toml...
set -euo pipefail

rc=0
for manifest in "$@"; do
  # cargo reports manifest_path unresolved, so a manifest under a symlinked directory only matches when both sides are resolved.
  path=$(realpath "$manifest")
  meta=$(cargo metadata --no-deps --format-version 1 --manifest-path "$path") || { echo "$manifest: cargo metadata failed" >&2; rc=1; continue; }
  # No matching package (a virtual workspace root, say) would otherwise pass with nothing checked.
  if ! jq -e --arg m "$path" 'any(.packages[]; .manifest_path == $m)' <<<"$meta" >/dev/null; then
    echo "$manifest:1: no package in this manifest; only package manifests are checked" >&2
    rc=1
    continue
  fi
  deps=$(jq -r --arg m "$path" '
      .packages[] | select(.manifest_path == $m) | .dependencies[]
      | select(.source == null or (.source | startswith("registry+")))
      | select(.path == null)
      | select(.req | test("^=[0-9]+\\.[0-9]+\\.[0-9]+$") | not)
      | [(.rename // .name), .req] | @tsv' <<<"$meta")
  while IFS=$'\t' read -r name req; do
    [ -n "$name" ] || continue
    line=$(rg -n -m1 -F -o -e "$name" "$manifest" | head -n1 | cut -d: -f1 || true)
    echo "$manifest:${line:-1}: requirement \"$req\" on $name is not exact (use \"=x.y.z\")"
    rc=1
  done <<<"$deps"
done
exit "$rc"
