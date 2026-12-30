#!/usr/bin/env bash
# Runs the real bin/check and eval validator in a throwaway repo, to see which eval data fails it.
set -euo pipefail
shopt -s inherit_errexit

src=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

unset "${!GIT_@}" GITHUB_ACTIONS
export HOME=$tmp GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
# bin/check locks a file there, and whoever runs this test already holds the real one.
export XDG_RUNTIME_DIR=$tmp/run
mkdir "$XDG_RUNTIME_DIR" "$tmp/path"

# Only the agents job's tool shell runs its command; every other nix call just succeeds.
cat >"$tmp/path/nix" <<'NIX'
#!/usr/bin/env bash
case " $* " in *'#agents-tools --command '*) ;; *) exit 0 ;; esac
while [ "$1" != --command ]; do shift; done
shift
exec "$@"
NIX
chmod +x "$tmp/path/nix"
export PATH=$tmp/path:$PATH

repo=$tmp/repo
put() { # put <file> <line>...
  mkdir -p "$(dirname "$repo/$1")"
  printf '%s\n' "${@:2}" >"$repo/$1"
}

git init -q "$repo"
mkdir -p "$repo/bin" "$repo/guard" "$repo/evals/baselines" "$repo/.github/workflows" "$repo/.github/actions"
cp "$src/bin/check" "$repo/bin/check"
cp "$src/guard/tree-hash.sh" "$repo/guard/tree-hash.sh"
for f in "$src"/evals/*.mjs; do
  [[ $f == *.test.mjs ]] || cp "$f" "$repo/evals/"
done
# What the other jobs need in order to pass.
for f in .github/adr-numbers-check.sh .github/markdown-links-check.sh \
  lint-rules/typescript/check-suppression-reason-test.sh lint-rules/typescript/check-suppression-reason.sh \
  lint-rules/markdown/check-inline-text-test.sh lint-rules/markdown/check-inline-text.sh; do
  put "$f" 'exit 0'
done
put flake.nix '{ }'
put demo.ts 'export {};'
put crate/Cargo.toml '[lints.clippy]'
put lint-rules/rust/lints.toml '[lints.clippy]'
put crate/main.rs 'fn main() {}'
# shellcheck disable=SC2016 # expands when the fixture's test runs
put tests/demo-test.sh 'exit "${DEMO_TEST_RC:-0}"'
put tests/demo.test.mjs 'process.exitCode = Number(process.env.DEMO_NODE_TEST_RC ?? 0);'
for skill in first second; do
  put "skills/$skill/evals/evals.json" \
    '{"evals":[{"id":1,"name":"n","prompt":"p","expected_output":"e","scenario":"s"}]}'
done

outdated() {
  for skill in first second; do
    put "evals/baselines/$skill.json" '{"casesHash":"old","runs":3,"cases":{"1":{}},
      "medianCost":1,"medianTurns":1,"minCost":1,"minTurns":1,"passRate":{"mean":1,"min":1,"max":1}}'
  done
}
broken() { put evals/baselines/orphan.json '{}'; }
broken_case() { put skills/third/evals/evals.json '{'; }
data() { # data outdated|broken|broken_case...
  rm -rf "$repo"/evals/baselines/*.json "$repo/skills/third"
  local kind
  for kind in "$@"; do "$kind"; done
}

fail() {
  echo "bin-check-test: $1" >&2
  sed 's/^/  | /' "$tmp/out" >&2
  exit 1
}
check() { # check pass|fail <case> [bin/check job]...
  local got=pass
  (cd "$repo" && bash bin/check "${@:3}") >"$tmp/out" 2>&1 || got=fail
  [ "$got" = "$1" ] || fail "$2: expected $1, got $got"
}
has() { grep -qE -- "$1" "$tmp/out" || fail "$2: no line matches $1"; }
lacks() { ! grep -qE -- "$1" "$tmp/out" || fail "$2: a line matches $1"; }

data outdated
check pass 'outdated only' agents
has 'first\.json: cases hash differs' 'outdated only'
has 'second\.json: cases hash differs' 'outdated only'
has '^bin/check: warning: outdated eval baseline' 'outdated only'
lacks '^::warning' 'outdated only, outside Actions'

GITHUB_ACTIONS=true check pass 'outdated in Actions' agents
has '^::warning::.*first\.json' 'outdated in Actions'
has '^::warning::.*second\.json' 'outdated in Actions'

DEMO_TEST_RC=20 check fail 'a test exiting 20' agents
DEMO_NODE_TEST_RC=1 check fail 'a failing node test' agents

data broken
check fail 'broken' agents
has 'orphan\.json' 'broken'

data broken_case
check fail 'broken case file' agents
has 'third/evals/evals\.json' 'broken case file'

data outdated broken
GITHUB_ACTIONS=true check fail 'outdated and broken' agents
has 'orphan\.json' 'outdated and broken'
has 'first\.json' 'outdated and broken'
lacks '^::warning' 'outdated and broken'

gitdir=$repo/.git
data outdated
echo left-behind >"$gitdir/check-eval-due"
check pass 'full run, outdated only'
git -C "$repo" add -A
tree=$(git -C "$repo" write-tree)
[ "$(cat "$gitdir/check-green")" = "$tree" ] || fail 'full run, outdated only: no stamp of this tree'
[ ! -e "$gitdir/check-eval-due" ] || fail 'full run, outdated only: an eval-due record exists'

data broken
rm "$gitdir/check-green"
echo left-behind >"$gitdir/check-eval-due"
check fail 'full run, broken'
[ ! -e "$gitdir/check-green" ] || fail 'full run, broken: a stamp was written'
[ ! -e "$gitdir/check-eval-due" ] || fail 'full run, broken: an eval-due record exists'
