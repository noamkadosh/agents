#!/usr/bin/env bash
# Usage: setup-fixture.sh <dir> <bookings|billing|inventory>
# Deletes <dir>, then builds a repo there with a base commit on main and one commit on a feature
# branch, checked out.
set -euo pipefail

dir=$1
variant=$2
src="$(cd "$(dirname "$0")" && pwd)/repos/$variant"

case $variant in
  bookings) branch=feat/cancellations base="Initial booking service" head="Add cancellation, search and CSV export" ;;
  billing) branch=feat/payment-reconcile base="Initial invoicing service" head="Add payment reconciliation job" ;;
  inventory) branch=feat/reports-and-import base="Initial inventory service" head="Add movement report and catalogue import" ;;
  *) echo "unknown variant: $variant" >&2; exit 2 ;;
esac

# Commit ids must not depend on who or when this runs.
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME="Sam Ortiz" GIT_AUTHOR_EMAIL="sam@example.com"
export GIT_COMMITTER_NAME="$GIT_AUTHOR_NAME" GIT_COMMITTER_EMAIL="$GIT_AUTHOR_EMAIL"

commit() {
  git -C "$dir" add -A
  GIT_AUTHOR_DATE="$1" GIT_COMMITTER_DATE="$1" git -C "$dir" commit -qm "$2"
}

rm -rf "$dir"
mkdir -p "$dir"
git init -q --template= -b main "$dir"
cp -R "$src/base/." "$dir/"
commit "2026-03-02T09:00:00Z" "$base"
git -C "$dir" checkout -qb "$branch"
cp -R "$src/head/." "$dir/"
commit "2026-03-09T15:30:00Z" "$head"

echo "export FIXTURE_REPO='$(cd "$dir" && pwd)'"
