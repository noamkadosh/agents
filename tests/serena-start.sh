#!/usr/bin/env bash
# Runs the registered Serena command as Claude does: from a parent whose working directory is
# the session's, with the server started somewhere else.
# Usage: serena-start.sh <claude-serena-server.json>, with git and jq on PATH.
set -euo pipefail

command=$(jq -r .command "$1")
mapfile -t args < <(jq -r '.args[]' "$1")

root=$(mktemp -d)
main=$root/main
tree=$main/.claude/worktrees/tree
other=$root/other
outside=$root/outside

repository() {
  git init -q "$1"
  git -C "$1" -c user.name=t -c user.email=t@example.com commit -qm init --allow-empty
}
repository "$main"
repository "$other"
git -C "$main" worktree add -q "$tree"
mkdir -p "$outside" "$main/sub" "$tree/sub" "$main/.serena/cache"
echo main-project >"$main/.serena/project.yml"
echo main-local >"$main/.serena/project.local.yml"
chmod 444 "$main/.serena/project.local.yml"
echo cached >"$main/.serena/cache/symbols"

# serve <Claude's directory> <the server's start directory>
# PATH is empty, so whatever the command runs it has to bring itself.
serve() {
  # shellcheck disable=SC2016 # expanded by the inner shell, which stands in for Claude
  (cd "$1" && bash -c '"$1" -C "$2" PATH=/var/empty CLAUDE_PID=$$ "${@:3}"; :' \
    claude "$(command -v env)" "$2" "$command" "${args[@]}")
}
# The stand-in's report: its directory, PWD, parent, and arguments. The first registered argument
# is Serena itself.
report() { printf '%s\n' "$1" "$1" claude "${args[@]:1}"; }
starts_in() { # <expected> <Claude's directory> <start directory>
  serve "$2" "$3" >"$root/got"
  diff <(report "$1") "$root/got" || {
    echo "serena-start: Claude in $2, started in $3" >&2
    exit 1
  }
}
no_settings() { rm -rf "$tree/.serena"; }

starts_in "$tree" "$tree" "$main"
starts_in "$tree/sub" "$tree/sub" "$main"
test ! -e "$tree/sub/.serena"
starts_in "$main" "$main" "$main"
starts_in "$main" "$main/sub" "$main"
starts_in "$tree" "$tree" "$tree"
starts_in "$tree" "$tree/sub" "$tree"
starts_in "$main" "$other" "$main"
starts_in "$main" "$outside" "$main"
starts_in "$main" "$main/.git" "$main"
starts_in "$outside" "$tree" "$outside"

# A directory that is gone by the time Claude's is read.
mkdir "$tree/gone"
# shellcheck disable=SC2016
(cd "$tree/gone" && bash -c 'rmdir "$PWD"; "$1" -C "$2" PATH=/var/empty CLAUDE_PID=$$ "${@:3}"; :' \
  claude "$(command -v env)" "$main" "$command" "${args[@]}") >"$root/got"
diff <(report "$main") "$root/got"

# Inherited git variables neither steer the choice nor get taken from Serena.
GIT_DIR=$other/.git GIT_WORK_TREE=$other serve "$tree" "$main" >"$root/got"
diff <(report "$tree" && echo "GIT_DIR=$other/.git") "$root/got"

# A linked worktree gets the main checkout's settings, writable, and never its cache.
for start in "$main" "$tree"; do
  no_settings
  starts_in "$tree" "$tree" "$start"
  diff "$main/.serena/project.yml" "$tree/.serena/project.yml"
  diff "$main/.serena/project.local.yml" "$tree/.serena/project.local.yml"
  test -w "$tree/.serena/project.local.yml"
  test "$(ls -A "$tree/.serena")" = $'project.local.yml\nproject.yml'
done

# Settings the worktree already has are left alone.
echo own-project >"$tree/.serena/project.yml"
rm -f "$tree/.serena/project.local.yml"
starts_in "$tree" "$tree" "$main"
test "$(cat "$tree/.serena/project.yml")" = own-project
test ! -e "$tree/.serena/project.local.yml"
no_settings
mkdir "$tree/.serena"
echo own-local >"$tree/.serena/project.local.yml"
starts_in "$tree" "$tree" "$main"
test "$(cat "$tree/.serena/project.local.yml")" = own-local
diff "$main/.serena/project.yml" "$tree/.serena/project.yml"

# A copy that fails does not stop Serena.
no_settings
echo "not a directory" >"$tree/.serena"
starts_in "$tree" "$tree" "$main"
# Not even when the reason can't be written either.
starts_in "$tree" "$tree" "$main" 2>/dev/full
no_settings

# Only regular files are copied: a pipe would keep Serena waiting for its writer.
mv "$main/.serena/project.local.yml" "$root/project.local.yml"
mkfifo "$main/.serena/project.local.yml"
echo from-a-pipe >"$main/.serena/project.local.yml" &
writer=$!
starts_in "$tree" "$tree" "$main"
kill "$writer"
test ! -e "$tree/.serena/project.local.yml"
diff "$main/.serena/project.yml" "$tree/.serena/project.yml"
mv "$root/project.local.yml" "$main/.serena/project.local.yml"
no_settings

# Without project.yml, Serena would replace the copied local file, so nothing is copied.
mv "$main/.serena/project.yml" "$root/project.yml"
starts_in "$tree" "$tree" "$main"
test ! -e "$tree/.serena"
mv "$root/project.yml" "$main/.serena/project.yml"

# A main checkout without settings gives nothing to copy.
mv "$main/.serena" "$root/serena"
starts_in "$tree" "$tree" "$main"
test ! -e "$tree/.serena"
test ! -e "$main/.serena"

# Without a Serena to run it fails and says why.
fails_with() { # <status> <message> <command>...
  local status=0
  "${@:3}" 2>"$root/err" || status=$?
  test "$status" = "$1"
  grep -qF -- "$2" "$root/err"
}
fails_with 2 "usage: serena-start" "$command"
fails_with 127 "serena-start: $root/missing:" "$command" "$root/missing"
