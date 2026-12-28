#!/usr/bin/env bash
# Gives the repo in the cwd the verify contract: bin/check, bin/check-fast, a `ci` workflow and
# the starter lint rules for its stack. It only creates what is absent.
# Usage: scaffold.sh plan|apply [--branch main] [--job name=command]... [--fast 'globs=command']...
#        [--setup command]...
# LINT_RULES overrides the installed rule set, ~/.agents/lint-rules.
set -euo pipefail

die() { echo "scaffold: $*" >&2; exit 2; }

mode=${1-}
[ "$mode" = plan ] || [ "$mode" = apply ] || die "first argument must be plan or apply"
shift
branch=main
job_names=()
job_cmds=()
fast=()
setup=()
while [ "$#" -gt 0 ]; do
  [ "$#" -ge 2 ] || die "$1 needs a value"
  case "$1" in
    --branch) branch=$2 ;;
    --job)
      [[ $2 =~ ^([a-z0-9_-]+)=(.+)$ ]] || die "--job wants name=command, got '$2'"
      [ "${BASH_REMATCH[1]}" != lint-rules ] || die "the job name lint-rules is the starter rules'"
      for name in ${job_names[@]+"${job_names[@]}"}; do
        [ "$name" != "${BASH_REMATCH[1]}" ] || die "the job name $name is used twice"
      done
      job_names+=("${BASH_REMATCH[1]}")
      job_cmds+=("${BASH_REMATCH[2]}")
      ;;
    --fast)
      [[ $2 == ?*=?* ]] || die "--fast wants 'globs=command', got '$2'"
      glob=${2%%=*}
      [[ $glob != *'{'* && $glob != *,* && $glob != *'**'* ]] ||
        die "--fast globs are case patterns separated by spaces, with no braces, commas or **: '$glob'"
      fast+=("$2")
      ;;
    --setup) setup+=("$2") ;;
    *) die "unknown option $1" ;;
  esac
  shift 2
done

templates=$(cd "$(dirname "$0")/templates" && pwd)
rules=${LINT_RULES:-$HOME/.agents/lint-rules}
cd "$(git rev-parse --show-toplevel)"

has_check=false
[ ! -e bin/check ] || has_check=true

repo_files() { git ls-files --cached --others --exclude-standard -- "$@"; }
ts=false
[ -z "$(repo_files '*.ts' '*.tsx' tsconfig.json '*/tsconfig.json' ':!*.d.ts')" ] || ts=true
manifests=()
while IFS= read -r f; do
  # .cargo-checksum.json marks a vendored crate, which is not ours to change.
  if [ -f "$f" ] && [ ! -f "$(dirname "$f")/.cargo-checksum.json" ] && grep -q '^\[package\]' "$f"; then manifests+=("$f"); fi
done < <(repo_files Cargo.toml '*/Cargo.toml')
rust=false
[ "${#manifests[@]}" -eq 0 ] || rust=true
with_rules=false
if "$ts" || "$rust"; then
  with_rules=true
  [ -f "$rules/findings.jq" ] || die "no lint rules at $rules"
fi
if ! "$has_check" && [ "${#job_names[@]}" -eq 0 ] && ! "$with_rules"; then
  echo "no checks: this repo has no bin/check, no command to make a job of and no TypeScript or Rust for the starter rules, so nothing is scaffolded"
  exit 0
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# put <target> <source> [mode]: creates the file when absent. Copies from the installed skill and
# rules are read-only, hence the explicit chmod.
put() {
  if [ -e "$1" ] || [ -L "$1" ]; then
    echo "keep $1 (exists)"
    return 0
  fi
  echo "create $1"
  [ "$mode" = apply ] || return 0
  mkdir -p "$(dirname "$1")"
  cp "$2" "$1"
  chmod "u+w${3:+,$3}" "$1"
}

# render <file> <marker> <body>: the file with the marker line replaced by the file.
render() {
  awk -v marker="$2" -v body="$3" '
    $0 == marker { while ((getline line < body) > 0) print line; next }
    { print }
  ' "$1"
}

# bin/check
if ! "$has_check"; then
  # bash 3.2 treats an empty array as unbound, hence the `-` and the counted loop.
  names=${job_names[*]-}
  "$with_rules" && names="${names:+$names }lint-rules"
  [ "${#job_names[@]}" -gt 0 ] ||
    echo "note: only the starter lint rules run, so a green bin/check does not mean tests passed"
  {
    for ((i = 0; i < ${#job_names[@]}; i++)); do
      printf 'job_%s() {\n  %s\n}\n' "${job_names[$i]}" "${job_cmds[$i]}"
    done
    "$with_rules" && printf 'job_lint-rules() {\n  lint-rules/check.sh\n}\n'
    printf 'jobs="%s"\n' "$names"
  } >"$work/jobs"
  render "$templates/check" '# @JOBS@' "$work/jobs" >"$work/check"
fi

# bin/check-fast
: >"$work/fast"
for entry in ${fast[@]+"${fast[@]}"}; do
  globs=${entry%%=*}
  cmd=${entry#*=}
  set -f
  # shellcheck disable=SC2086 # one word per glob; set -f keeps them unexpanded
  set -- $globs
  set +f
  pattern=$(IFS='|'; echo "$*")
  cat >>"$work/fast" <<EOT
match=()
for f in "\${files[@]}"; do
  case "\$f" in $pattern) match+=("\$f") ;; esac
done
if [ "\${#match[@]}" -gt 0 ]; then
  (
    $cmd "\${match[@]}"
  ) || rc=1
fi
EOT
done
render "$templates/check-fast" '# @CHECKS@' "$work/fast" | sed "s|@BRANCH@|$branch|g" >"$work/check-fast"

# Both are parsed before the first write, so a bad argument leaves the repo untouched.
for f in check check-fast; do
  [ -f "$work/$f" ] || continue
  err=$(bash -n "$work/$f" 2>&1) ||
    die "the arguments give bin/$f a syntax error; fix the --job command or the --fast globs or command: $err"
done
put bin/check "$work/check" +x
put bin/check-fast "$work/check-fast" +x

# ci workflow. A repo that already has a check named ci, or a ci.yml, keeps it.
workflows=()
for f in .github/workflows/*.yml .github/workflows/*.yaml; do
  [ ! -f "$f" ] || workflows+=("$f")
done
ci_job=
if [ "${#workflows[@]}" -gt 0 ]; then
  # The job keys are the lines at the indent of the first line under `jobs:`, whatever that is.
  # GitHub reports a job under its `name:`, a direct child of the key, and else under the key.
  # It adds to that name for a matrix, `ci (1)`, and a reusable workflow, `ci / test`.
  ci_job=$(awk '
    function value(s) {
      if (s ~ /^"/) { sub(/^"/, "", s); sub(/".*/, "", s) }
      else if (s ~ /^\047/) { sub(/^\047/, "", s); sub(/\047.*/, "", s) }
      else { sub(/[ \t]+#.*/, "", s); sub(/[ \t]+$/, "", s) }
      return s
    }
    function flush() {
      if (job != "" && !suffixed && (name != "" ? name : job) == "ci") { print file; found = 1; exit }
      job = name = ""
      suffixed = 0
    }
    { sub(/\r$/, "") }
    FNR == 1 { flush(); jobs = 0 }
    /^jobs:[ \t]*(#.*)?$/ { jobs = 1; indent = 0; next }
    !jobs || /^[ \t]*(#.*)?$/ { next }
    /^[^ ]/ { flush(); jobs = 0; next }
    {
      match($0, /^ */)
      line = substr($0, RLENGTH + 1)
      if (!indent) indent = RLENGTH
      if (RLENGTH == indent) {
        flush()
        sub(/:([ \t].*)?$/, "", line)
        job = value(line)
        file = FILENAME
        child = 0
        next
      }
      if (!child) child = RLENGTH
      if (RLENGTH != child) next
      if (line ~ /^(strategy|uses):/) suffixed = 1
      if (sub(/^name:[ \t]+/, "", line)) name = value(line)
    }
    END { if (!found) flush() }
  ' "${workflows[@]}")
fi
ci_kept=false
if [ -n "$ci_job" ] || [ -e .github/workflows/ci.yml ]; then ci_kept=true; fi
if [ -n "$ci_job" ]; then
  echo "keep $ci_job (has a ci job)"
else
  {
    sed "s|@BRANCH@|$branch|g" "$templates/ci.yml"
    step() { printf '      - run: |\n          %s\n' "$1"; }
    if "$ts"; then step 'npm install --global @ast-grep/cli@0.51.3'; fi
    if "$rust"; then step 'sudo apt-get update && sudo apt-get install -y ripgrep'; fi
    for cmd in ${setup[@]+"${setup[@]}"}; do step "$cmd"; done
    if "$has_check"; then
      echo '      - run: bin/check'
    else
      for name in $names; do echo "      - run: bin/check $name"; done
    fi
  } >"$work/ci.yml"
  put .github/workflows/ci.yml "$work/ci.yml"
  ! "$ci_kept" ||
    echo "note: no job in .github/workflows/ci.yml reports a check named ci, so none will appear; give it a job keyed ci with no other name:, no matrix and no job-level uses:"
fi
# Commented-out lines and bin/check-fast are not a run of the gate.
if "$ci_kept" && ! grep -qsE '^[^#]*bin/check([^-[:alnum:]_]|$)' ${workflows[@]+"${workflows[@]}"} </dev/null; then
  echo "note: no workflow runs bin/check; add it to the ci job"
fi

# starter rules
if "$with_rules"; then
  put lint-rules/check.sh "$templates/lint-rules-check.sh" +x
fi
if "$ts"; then
  put lint-rules/findings.jq "$rules/findings.jq"
  # The `ignores` globs are per repo: homelab's own are dropped.
  strip_homelab='/legacy\/\*\*/d;/fixture-files\/\*\*/d;/^# Homelab scope/d;/^# fixture-files holds/d'
  for dir in typescript json; do
    [ -d "$rules/$dir" ] || die "no lint rules at $rules/$dir"
    while IFS= read -r f; do
      rel=${f#"$rules"/}
      mkdir -p "$work/$(dirname "$rel")"
      case "$rel" in
        */rules/*) sed "$strip_homelab" "$f" >"$work/$rel" ;;
        */check-suppression-reason.sh) sed 's#legacy/\* | ##;s# | \*/fixture-files/\*##' "$f" >"$work/$rel" ;;
        *) cp "$f" "$work/$rel" ;;
      esac
      case "$rel" in
        *.sh) put "lint-rules/$rel" "$work/$rel" +x ;;
        *) put "lint-rules/$rel" "$work/$rel" ;;
      esac
    done < <(find -H "$rules/$dir" -type f | sort)
  done
  printf '  - lint-rules/%s/rules\n' typescript json >"$work/ruledirs"
  printf '  - testDir: lint-rules/%s/tests\n' typescript json >"$work/testdirs"
  render "$templates/sgconfig.yml" '@RULEDIRS@' "$work/ruledirs" >"$work/sgconfig.tmp"
  render "$work/sgconfig.tmp" '@TESTDIRS@' "$work/testdirs" >"$work/sgconfig.yml"
  put sgconfig.yml "$work/sgconfig.yml"
  if [ -e sgconfig.yml ] && ! grep -q lint-rules/typescript sgconfig.yml; then
    echo "note: sgconfig.yml exists without lint-rules/; merge in its ruleDirs, testConfigs and languageGlobs"
  fi
fi
if "$rust"; then
  for f in check-exact-versions.sh check-exact-versions-test.sh; do
    put "lint-rules/rust/$f" "$rules/rust/$f" +x
  done
  # The canonical file's comments are about homelab's own layout.
  sed '/^#/d' "$rules/rust/clippy.toml" >"$work/clippy.toml"
  [ -e .clippy.toml ] || put clippy.toml "$work/clippy.toml"
  lint_table() { sed -n '/^\[lints\.clippy\]/,/^\[/{/^\[lints\.clippy\]/p;/^\[/!p;}' "$1"; }
  table=$(lint_table "$rules/rust/lints.toml")
  for f in "${manifests[@]}"; do
    if grep -qE '^\[(workspace\.)?lints' "$f"; then
      [ "$(lint_table "$f")" = "$table" ] || echo "note: $f already has a lints table; merge lint-rules' [lints.clippy] by hand"
    else
      echo "append $f [lints.clippy]"
      [ "$mode" = plan ] || printf '\n%s\n' "$table" >>"$f"
    fi
  done
fi

if "$with_rules" && "$has_check" && ! grep -q 'lint-rules' bin/check; then
  echo "note: bin/check exists and does not run the starter rules; add lint-rules/check.sh to it"
fi
