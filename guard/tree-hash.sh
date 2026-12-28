# The tree as git would commit it with every non-ignored file staged, via a throwaway index so the
# real index is untouched. Seeded from HEAD so tracked files that match an ignore rule stay in.
# The agent-guard subagent-stop gate computes the same hash.
tree_hash() {
  local dir idx rc
  dir=$(mktemp -d) || return
  idx=$dir/index
  {
    if git rev-parse -q --verify HEAD >/dev/null; then GIT_INDEX_FILE=$idx git read-tree HEAD; fi &&
      GIT_INDEX_FILE=$idx git add -A >/dev/null &&
      GIT_INDEX_FILE=$idx git write-tree
  }
  rc=$?
  rm -rf "$dir"
  return "$rc"
}
