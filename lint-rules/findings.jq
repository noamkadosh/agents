# Maps `ast-grep scan --json=stream` lines to `file:line: message [rule]`, keeping only blocking findings.
# Only `error` blocks: ast-grep's own `unused-suppression` is a `hint` and exits 0, so a gate that
# failed on it would disagree with one that trusts the exit code. Run with `jq -R -r -f`.
fromjson? | select(.severity == "error") | "\(.file):\(.range.start.line + 1): \(.message) [\(.ruleId)]"
