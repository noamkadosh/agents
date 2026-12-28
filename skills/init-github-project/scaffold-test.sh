#!/usr/bin/env bash
# Scaffolds throwaway repos with scaffold.sh and runs what it wrote. bin/check ast-grep runs it.
# shellcheck disable=SC2329 # the cases, and so their helpers, are called by name
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'chmod -R u+w "$tmp"; rm -rf "$tmp"' EXIT

# Read-only copies, as the installed skill and lint rules are.
mkdir "$tmp/skill"
cp -r "$here/scaffold.sh" "$here/templates" "$tmp/skill/"
cp -r "$here/../../lint-rules" "$tmp/rules"
chmod -R a-w,a-x+X "$tmp/skill" "$tmp/rules"
export LINT_RULES=$tmp/rules
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=a@b.c GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=a@b.c
scaffold() { bash "$tmp/skill/scaffold.sh" "$@"; }

# Each case runs in its own subshell and repo; $out holds the last command's output.
failed=0
fail() {
  echo "scaffold-test: case '$case_name': $*"
  sed 's/^/  | /' "$out" | tail -n 8
  failed=1
}
expect() { # expect pass|fail <what> <command...>
  local want=$1 what=$2 got=pass
  shift 2
  "$@" >"$out" 2>&1 || got=fail
  [ "$got" = "$want" ] || fail "$what: expected $want, got $got"
}
has() { grep -qE -- "$1" "$out" || fail "$2"; }
lacks() { ! grep -qE -- "$1" "$out" || fail "$2"; }
# CI provides every tool, so there a missing one is a failure.
missing() { if [ -n "${CI:-}" ]; then fail "$1"; else echo "skip: $1"; fi; }
new_repo() {
  git init -q -b main "$tmp/$case_name"
  cd "$tmp/$case_name"
  printf 'target/\n' >.gitignore
}
commit() { git add -A && git commit -qm x --allow-empty && git update-ref refs/remotes/origin/main HEAD; }
twice() { # a second application changes nothing
  commit
  expect pass 'second apply' scaffold apply "$@"
  lacks '^(create|append) ' 'second apply still creates'
  [ -z "$(git status --porcelain)" ] || fail 'second apply changed files'
}

case_ts() {
  new_repo
  printf '{"name":"s","type":"module","devDependencies":{}}\n' >package.json
  printf 'export const one: number = 1\n' >a.ts
  commit
  local args=(--job 'test=grep -q "one.*= 1" a.ts' --fast '*.mjs=grep -qv broken')
  expect pass plan scaffold plan "${args[@]}"
  [ ! -e bin ] || fail 'plan wrote files'
  expect pass apply scaffold apply "${args[@]}"
  { [ -x bin/check ] && [ -x bin/check-fast ] && [ -x lint-rules/check.sh ] && [ -w lint-rules/typescript/rules/no-explicit-any.yml ]; } || fail 'file modes'
  ! grep -rqE 'legacy/|fixture-files' lint-rules sgconfig.yml || fail "homelab's ignores were vendored"
  if command -v actionlint >/dev/null; then expect pass actionlint actionlint .github/workflows/ci.yml; else missing 'actionlint is not installed'; fi
  if command -v shellcheck >/dev/null; then expect pass shellcheck shellcheck bin/check bin/check-fast lint-rules/check.sh; else missing 'shellcheck is not installed'; fi
  commit
  expect pass 'clean tree' bin/check
  [ -f .git/check-green ] || fail 'no green stamp'
  expect pass 'one job' bin/check test
  expect fail 'unknown job' bin/check nope
  expect pass 'nothing changed' bin/check-fast
  printf 'export const bad: any = 1\n' >b.ts
  expect fail 'starter rule, changed files' bin/check-fast
  expect fail 'starter rule, gate' bin/check lint-rules
  printf 'export const q = 1 as any // ast-grep-ignore\n' >b.ts
  expect fail 'suppression without a reason' bin/check-fast b.ts
  printf 'broken\n' >b.mjs
  expect fail '--fast command' bin/check-fast b.mjs
  rm b.ts b.mjs
  printf 'export const one: number = 2\n' >a.ts
  expect fail 'failing job' bin/check
  git checkout -q a.ts
  twice "${args[@]}"
}

case_fast() {
  new_repo
  mkdir sub
  touch a.txt sub/c.txt
  commit
  expect pass apply scaffold apply --job 'test=true' \
    --fast '*.none=true && touch ran-unmatched' \
    --fast '*.txt=cd sub && true' \
    --fast '*.txt=test -f a.txt && true' \
    --fast '*.txt=ls {a.txt,sub} >/dev/null && true'
  expect pass 'a cd in one --fast command stays in it' bin/check-fast a.txt
  [ ! -e ran-unmatched ] || fail 'a --fast command ran with no matching file'
}

case_paths() {
  new_repo
  mkdir sub gone
  touch sub/a.txt gone/g.txt staged.txt committed.txt
  commit
  expect pass apply scaffold apply --job 'test=true' --fast '*.txt=echo checked'
  cd sub
  expect pass 'relative to a subdirectory' ../bin/check-fast a.txt
  has '^checked sub/a.txt$' 'a path relative to a subdirectory was dropped'
  expect pass 'dot-dot path' ../bin/check-fast ../sub/a.txt
  has '^checked sub/a.txt$' 'a ../ path was not normalized'
  expect pass 'absolute path' ../bin/check-fast "$PWD/a.txt"
  has '^checked sub/a.txt$' 'an absolute path was not made relative'
  expect fail 'missing path' ../bin/check-fast nope.txt
  cd ..
  rm -r gone
  expect pass 'unstaged delete' bin/check-fast gone/g.txt
  git rm -q staged.txt
  expect pass 'staged delete' bin/check-fast staged.txt
  git rm -q committed.txt
  git commit -qm rm
  expect pass 'committed delete' bin/check-fast committed.txt
}

case_duplicate() {
  new_repo
  commit
  expect fail 'repeated job name' scaffold apply --job 'test=false' --job 'test=true'
  has 'test' 'the error does not name the job'
  [ ! -e bin ] || fail 'files written despite the error'
}

case_globs() {
  new_repo
  commit
  local glob
  for glob in '*.{ts,tsx}' 'src/**/*.ts' '*.ts,*.tsx'; do
    expect fail "--fast $glob" scaffold apply --job 'test=true' --fast "$glob=true"
    has 'case' 'the error does not say the globs are case patterns'
  done
  [ -z "$(git status --porcelain --untracked-files=all)" ] || fail 'files written despite the error'
}

# Arguments that would render a script bash cannot parse.
case_syntax() {
  new_repo
  commit
  local mode
  for mode in plan apply; do
    expect fail "$mode, extglob" scaffold "$mode" --job 'test=true' --fast '*.@(ts|tsx)=true'
    has 'bin/check-fast.*syntax error' 'the error does not name bin/check-fast and the cause'
    lacks '^create' 'a file was announced before the error'
    expect fail "$mode, unfinished job" scaffold "$mode" --job 'test=if true'
    has 'bin/check .*syntax error' 'the error does not name bin/check and the cause'
  done
  [ -z "$(git status --porcelain --untracked-files=all)" ] || fail 'files written despite the error'
}

case_nojobs() {
  new_repo
  printf '{"name":"s","type":"module","devDependencies":{}}\n' >package.json
  printf 'export const one: number = 1\n' >a.ts
  commit
  expect pass apply scaffold apply
  has '^note: only the starter lint rules run' 'no note that no tests run'
  grep -q 'run: bin/check lint-rules$' .github/workflows/ci.yml 2>/dev/null || fail 'ci does not run the rules'
  commit
  expect pass 'clean tree' bin/check
  printf 'export const bad: any = 1\n' >b.ts
  expect fail 'starter rule, changed files' bin/check-fast
  rm b.ts
  twice
}

# A repo with a bin/check and CI of its own.
own_repo() { # own_repo <workflow file> <workflow body>
  new_repo
  mkdir -p bin .github/workflows
  printf '#!/bin/sh\necho mine\n' >bin/check
  chmod +x bin/check
  printf '%b' "$2" >".github/workflows/$1"
  printf 'export {}\n' >a.ts
  commit
  expect pass apply scaffold apply
}

case_existing() {
  own_repo build.yml 'jobs:\n  ci:\n    runs-on: x\n    steps:\n      - run: bin/check\n'
  [ "$(bin/check)" = mine ] || fail 'existing bin/check replaced'
  [ ! -e .github/workflows/ci.yml ] || fail 'second ci job created'
  [ -x bin/check-fast ] || fail 'no bin/check-fast'
  has '^note: .*lint-rules/check.sh' 'no note to wire the rules in'
  lacks '^note: .*(workflow|named ci)' 'CI note although a workflow runs bin/check'
  twice
}

case_indent() {
  own_repo build.yml 'on: push\njobs:\n    # the gate\n    ci:\n        runs-on: x\n        steps:\n            - run: bin/check-fast\n'
  [ ! -e .github/workflows/ci.yml ] || fail 'a ci job at 4 spaces was missed'
  has '^note: no workflow runs bin/check' 'no note that CI skips bin/check'
}

case_ciyml() {
  own_repo ci.yml 'jobs:\n  test:\n    steps:\n      # bin/check\n      - run: make\n        env:\n          ci: true\n'
  has '^keep .github/workflows/ci.yml' 'ci.yml not kept'
  has '^note: no workflow runs bin/check' 'no note that CI skips bin/check'
}

# GitHub reports a job under its name: when set, else its key.
case_jobname() {
  own_repo build.yml 'jobs:\n  build:\n    name: "ci" # the gate\n    steps:\n      - run: bin/check\n'
  has '^keep .github/workflows/build.yml' 'a job named ci was missed'
  [ ! -e .github/workflows/ci.yml ] || fail 'second ci check created'
}

case_renamed() {
  own_repo build.yml 'jobs:\n  ci:\n    env:\n      name: ci\n    name: Build # ci\n    steps:\n    - name: ci\n      run: bin/check\n'
  [ -f .github/workflows/ci.yml ] || fail 'a ci key reported under another name counted as a ci check'
}

case_quoted() {
  own_repo build.yml 'jobs:\n  "ci":\n    steps:\n      - name: x\n        run: bin/check\n'
  [ ! -e .github/workflows/ci.yml ] || fail 'a quoted ci key was missed'
}

# A matrix job is reported as `ci (1)`, a reusable workflow's as `ci / <job>`.
case_matrix() {
  own_repo build.yml 'jobs:\n  ci:\n    strategy:\n      matrix:\n        n: [1, 2]\n    steps:\n      - run: bin/check\n'
  [ -f .github/workflows/ci.yml ] || fail 'a matrix job counted as a ci check'
  lacks '^note: .*named ci' 'note although a ci workflow was created'
}

case_uses() {
  own_repo build.yml 'jobs:\n  build:\n    name: ci\n    uses: ./.github/workflows/x.yml\n  test:\n    steps:\n      - run: bin/check\n'
  [ -f .github/workflows/ci.yml ] || fail 'a reusable workflow job counted as a ci check'
}

case_stepuses() {
  own_repo build.yml 'jobs:\n  call:\n    uses: ./x.yml\n  ci:\n    steps:\n    - uses: actions/checkout@v4\n    - name: x\n      uses: actions/cache@v4\n    - run: bin/check\n'
  has '^keep .github/workflows/build.yml' "a step's uses: hid the ci job"
  [ ! -e .github/workflows/ci.yml ] || fail 'second ci check created'
}

case_crlf() {
  own_repo build.yml 'jobs:\r\n  ci:\r\n    steps:\r\n      - run: bin/check\r\n'
  has '^keep .github/workflows/build.yml' 'a ci job in a CRLF workflow was missed'
  [ ! -e .github/workflows/ci.yml ] || fail 'second ci check created'
  lacks '^note: no workflow runs' 'CI note although a CRLF workflow runs bin/check'
}

# ci.yml is never overwritten, so the missing check is the user's to fix.
case_ciyml_renamed() {
  own_repo ci.yml 'jobs:\n  ci:\n    name: Build\n    steps:\n      - run: bin/check\n'
  has '^keep .github/workflows/ci.yml' 'ci.yml not kept'
  has '^note: .*named ci' 'no note that no ci check will appear'
}

case_ciyml_matrix() {
  own_repo ci.yml 'jobs:\n  ci:\n    strategy:\n      matrix:\n        n: [1, 2]\n    steps:\n      - run: bin/check\n'
  has '^keep .github/workflows/ci.yml' 'ci.yml not kept'
  has '^note: .*named ci' 'no note that no ci check will appear'
}

case_none() {
  new_repo
  echo '# docs only' >README.md
  commit
  expect pass apply scaffold apply
  has '^no checks' 'did not say why nothing was written'
  [ -z "$(git status --porcelain --untracked-files=all)" ] || fail 'wrote files'
}

case_rust() {
  new_repo
  mkdir src
  printf '[package]\nname = "s"\nversion = "0.1.0"\nedition = "2021"\n' >Cargo.toml
  printf 'pub fn one() -> u8 {\n    1\n}\n' >src/lib.rs
  mkdir -p vendor/foo/src
  printf '[package]\nname = "foo"\nversion = "0.1.0"\nedition = "2021"\n\n[dependencies]\nbar = "1"\n' >vendor/foo/Cargo.toml
  touch vendor/foo/src/lib.rs
  echo '{"files":{}}' >vendor/foo/.cargo-checksum.json
  local run_cargo=false
  if cargo clippy --version >/dev/null 2>&1 && command -v rg >/dev/null; then
    run_cargo=true
    cargo generate-lockfile -q --offline
  else
    missing 'running bin/check in the Rust repo needs cargo clippy and rg'
  fi
  commit
  expect pass apply scaffold apply --job 'test=true'
  lacks '^append vendor/' 'a vendored crate got a lints table'
  git diff --quiet -- vendor || fail 'a vendored crate was changed'
  { grep -q '^\[lints.clippy\]' Cargo.toml && [ -w clippy.toml ] && grep -q '^allow-unwrap-in-tests' clippy.toml; } || fail 'no clippy table or config'
  ! grep -q '^#' clippy.toml || fail "homelab's comments were vendored in clippy.toml"
  commit
  if "$run_cargo"; then
    expect pass 'clean tree' bin/check
    expect pass 'nothing changed' bin/check-fast
    expect pass 'vendored manifest as an argument' bin/check-fast vendor/foo/Cargo.toml
    printf 'pub fn one() -> u8 {\n    Some(1).unwrap()\n}\n' >src/lib.rs
    expect fail 'clippy lint' bin/check lint-rules
    git checkout -q src/lib.rs
    printf '\n[dependencies]\nserde = "1"\n' >>Cargo.toml
    expect fail 'inexact version' bin/check-fast
    git checkout -q Cargo.toml
  fi
  twice --job 'test=true'
  printf '[package]\nname = "s"\nversion = "0.1.0"\nedition = "2021"\n\n[lints.clippy]\npanic = "warn"\n' >Cargo.toml
  expect pass 'own lints table' scaffold apply --job 'test=true'
  has '^note: Cargo.toml already has a lints table' 'own lints table not reported'
  grep -q 'panic = "warn"' Cargo.toml || fail 'own lints table replaced'
}

cases=(ts fast paths duplicate globs syntax nojobs existing indent ciyml jobname renamed quoted matrix uses stepuses crlf ciyml_renamed ciyml_matrix none rust)
pids=()
for c in "${cases[@]}"; do
  (
    case_name=$c
    out=$tmp/$c.out
    : >"$out"
    "case_$c"
    exit "$failed"
  ) >"$tmp/$c.log" 2>&1 &
  pids+=($!)
done
rc=0
for i in "${!pids[@]}"; do
  s=0
  wait "${pids[$i]}" || s=$?
  cat "$tmp/${cases[$i]}.log"
  [ "$s" -eq 0 ] || {
    echo "scaffold-test: case '${cases[$i]}' failed (exit $s)"
    rc=1
  }
done
[ "$rc" -ne 0 ] || echo "scaffold-test: ok"
exit "$rc"
