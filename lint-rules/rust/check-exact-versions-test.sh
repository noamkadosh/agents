#!/usr/bin/env bash
# Exercises check-exact-versions.sh against flagged and allowed manifests, each a minimal crate.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

expect() { # expect pass|fail <name> <manifest body after [package]>
  rm -rf "$tmp/c" && mkdir -p "$tmp/c/src" "$tmp/local/src"
  touch "$tmp/c/src/lib.rs" "$tmp/local/src/lib.rs"
  printf '[package]\nname = "local"\nversion = "0.1.0"\nedition = "2021"\n' >"$tmp/local/Cargo.toml"
  printf '[package]\nname = "a"\nversion = "0.1.0"\nedition = "2021"\n\n%s\n' "$3" >"$tmp/c/Cargo.toml"
  if bash "$here/check-exact-versions.sh" "$tmp/c/Cargo.toml" >"$tmp/out" 2>&1; then got=pass; else got=fail; fi
  [ "$got" = "$1" ] || { echo "check-exact-versions: case '$2' expected $1, got $got" >&2; cat "$tmp/out" >&2; exit 1; }
}

expect pass exact $'[dependencies]\nregex = "=1.11.1"\nserde = { version = "=1.0.228", features = ["derive"] }'
expect pass path-dep $'[dependencies]\nlocal = { path = "../local" }'
expect pass quoted-exact $'[dependencies]\n"regex" = "=1.2.3"'
expect fail caret $'[dependencies]\nregex = "^1.11"'
expect fail bare $'[dependencies]\nregex = "1.11.1"'
expect fail bare-major $'[dependencies]\ncolored = "3"'
expect fail inline-table $'[dependencies]\nserde = { version = "1.0.228", features = ["derive"] }'
expect fail dev-deps $'[dev-dependencies]\ntempfile = "3.0.0"'
expect fail dotted-table $'[dependencies.serde]\nversion = "1"\nfeatures = ["derive"]'
expect fail target-deps $'[target.\'cfg(unix)\'.dependencies]\nlibc = "0.2.1"'
expect fail partial-exact $'[dependencies]\nbar = "=1.2"'
expect fail compound $'[dependencies]\nbar = "=1.2.3, <2"'
expect fail single-quoted $'[dependencies]\nregex = \'^1\''
expect fail dotted-key $'[dependencies]\nserde.version = "1"'
expect fail indented-version $'[dependencies.foo]\n  version = "^2"'
expect fail spaced-header $'[ dev-dependencies ]\nbar = "^3"'

# A manifest reached through a symlinked directory: cargo reports the unresolved path.
expect_via_link() { # expect_via_link pass|fail <name> <body>
  rm -rf "$tmp/c" "$tmp/link" && mkdir -p "$tmp/c/src" && touch "$tmp/c/src/lib.rs"
  printf '[package]\nname = "a"\nversion = "0.1.0"\nedition = "2021"\n\n%s\n' "$3" >"$tmp/c/Cargo.toml"
  ln -s "$tmp/c" "$tmp/link"
  if bash "$here/check-exact-versions.sh" "$tmp/link/Cargo.toml" >"$tmp/out" 2>&1; then got=pass; else got=fail; fi
  [ "$got" = "$1" ] || { echo "check-exact-versions: case '$2' expected $1, got $got" >&2; cat "$tmp/out" >&2; exit 1; }
}
expect_via_link fail symlinked-bare $'[dependencies]\nserde = "1"'
expect_via_link pass symlinked-exact $'[dependencies]\nserde = "=1.0.228"'

# A virtual workspace root has no package, so nothing would be checked.
rm -rf "$tmp/ws" && mkdir -p "$tmp/ws"
printf '[workspace]\nmembers = []\n\n[workspace.dependencies]\nserde = "1"\n' >"$tmp/ws/Cargo.toml"
if bash "$here/check-exact-versions.sh" "$tmp/ws/Cargo.toml" >"$tmp/out" 2>&1; then
  echo "check-exact-versions: case 'virtual-workspace' expected fail, got pass" >&2; exit 1
fi
echo "check-exact-versions: ok"
