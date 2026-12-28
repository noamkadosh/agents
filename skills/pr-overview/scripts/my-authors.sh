#!/usr/bin/env bash
# Usage: my-authors.sh
# The authors whose PRs are the user's, one per line, as `gh` takes them in `--author` and prints
# them in `--json author`: the user's login, then the author App as `app/<slug>`. Without
# `as-agent` or an author App, the login alone. Fails when there is an App whose login cannot be
# known: a list without it would silently drop the agents' PRs.
set -euo pipefail

if ! command -v as-agent >/dev/null; then
  gh api user --jq .login
  exit
fi
unknown() {
  echo "my-authors.sh: $1, so which PRs are agent PRs is unknown. Fix as-agent (\`as-agent whoami\`) first" >&2
  exit 1
}
# Asked from /, whoami looks at no repo, so the cwd's remote cannot make it fail.
who="$(cd / && env -u GH_REPO as-agent whoami)" || unknown "as-agent whoami failed"
error="$(jq -r 'select(.author.login == null) | .author.error // empty' <<<"$who")"
[[ -z "$error" ]] || unknown "the author App failed: $error"
jq -r '.user, (.author.login // empty | "app/" + rtrimstr("[bot]"))' <<<"$who"
