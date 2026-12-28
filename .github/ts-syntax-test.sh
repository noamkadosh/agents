#!/usr/bin/env bash
# Runs ts-syntax.sh with the real parser: bin/check ast-grep. esbuild comes from the PATH.
set -euo pipefail

check=$(cd "$(dirname "$0")" && pwd)/ts-syntax.sh
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
failures=0

# expect <what> <exit code> <output prefix> <file>...
expect() {
  local what=$1 want=$2 prefix=$3 out rc=0
  shift 3
  out=$(bash "$check" "$@" 2>&1) || rc=$?
  if [ "$rc" != "$want" ] || [[ $out != "$prefix"* ]] || { [ -z "$prefix" ] && [ -n "$out" ]; }; then
    printf 'FAIL: %s: expected exit %s "%s", got exit %s\n%s\n' "$what" "$want" "$prefix" "$rc" "$out" >&2
    failures=$((failures + 1))
  fi
}

printf 'const a = 1;\nconst b = ;\n' >value.ts
printf 'function f() {\n  return 1;\n' >brace.ts
printf 'const a = [1,\n  2;\n' >bracket.ts
printf 'export const A = () => (\n  <div>\n    <span>\n  </div>\n);\n' >tag.tsx
printf 'const a = <string>b;\n' >cast.ts
printf 'export const A = () => <div />;\n' >cast.tsx
printf 'const o = { a: 1, a: 2 };\n' >warning.ts

expect "a missing value" 1 "value.ts:2: " value.ts
expect "an unclosed brace" 1 "brace.ts:3: " brace.ts
expect "an unclosed bracket" 1 "bracket.ts:2: " bracket.ts
expect "an unclosed tag" 1 "tag.tsx:4: " tag.tsx
# cast.ts and cast.tsx would compile to one name.
expect "an angle-bracket cast, a warning and two files of one stem" 0 "" cast.ts cast.tsx warning.ts
# A tree's own tsconfig.json must not decide what parses.
echo 'not json' >tsconfig.json
expect "a broken tsconfig.json beside the file" 0 "" cast.ts
rm tsconfig.json
# Broken content, so it is red if the name no longer skips it.
echo 'const b = ;' >value.ts.orig
expect "a file that is not there, and one that is not TypeScript" 0 "" gone.ts value.ts.orig
if [ -n "$(find . -name '*.js')" ]; then
  echo "FAIL: ts-syntax.sh wrote into the tree" >&2
  failures=$((failures + 1))
fi

if [ "$failures" -gt 0 ]; then
  echo "ts-syntax-test: $failures failed" >&2
  exit 1
fi
