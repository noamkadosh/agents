#!/usr/bin/env bash
# Score every run in an eval workspace iteration.
#
#   ./score-all.sh <workspace>/iteration-N
#
# Writes grading.json next to each captured payload and prints one table. A run
# that captured nothing is reported as such rather than skipped -- "no payload"
# is a result, and usually the most interesting one.
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
iter="${1:?usage: score-all.sh <workspace>/iteration-N}"

printf '%-34s %-14s %-8s %-8s %-7s %s\n' RUN EVENT CHECKS RECALL LEAKED COMMENTS
printf '%.0s-' {1..92}; echo

for cap in "$iter"/eval-*/*/outputs/captured-review.json; do
  [ -e "$cap" ] || continue
  run_dir="$(dirname "$(dirname "$cap")")"
  label="$(basename "$(dirname "$run_dir")")/$(basename "$run_dir")"
  label="${label#eval-}"

  anchors="$run_dir/outputs/anchors.json"
  MOCK_GH_REPO="$run_dir/fixture" \
  PATH="$here/mock-gh:$PATH" \
    python3 "$here/../scripts/pr_anchors.py" 901 \
      --repo acme/fixture-repo > "$anchors" 2>/dev/null

  out="$(python3 "$here/score.py" "$cap" --anchors "$anchors" 2>&1)"
  echo "$out" > "$run_dir/outputs/grading.txt"
  python3 - "$cap" "$run_dir/outputs/grading.txt" "$run_dir/outputs/grading.json" <<'PY'
import json, re, sys
cap, txt, out = sys.argv[1:4]
lines = open(txt).read().splitlines()
exps = []
for ln in lines:
    m = re.match(r"(PASS|FAIL)\s+(.*?)\s+\((.*)\)$", ln)
    if m:
        exps.append({"text": m.group(2), "passed": m.group(1) == "PASS",
                     "evidence": m.group(3)})
json.dump({"expectations": exps,
           "event": json.load(open(cap)).get("event")}, open(out, "w"), indent=2)
PY

  python3 "$here/score.py" "$cap" --anchors "$anchors" --json \
    > "$run_dir/outputs/metrics.json" 2>/dev/null
  python3 - "$run_dir/outputs/metrics.json" "$label" <<'PY3'
import json, sys
p = sys.argv[1]; d = json.load(open(p)); d["_label"] = sys.argv[2]
json.dump(d, open(p, "w"), indent=2)
PY3
  python3 - "$run_dir/outputs/metrics.json" <<'PY2'
import json, sys
m = json.load(open(sys.argv[1]))
print("%-34s %-16s %-8s %-8s %-7s %s" % (
    m.pop("_label", ""), m["event"],
    f'{m["checks_passed"]}/{m["checks_total"]}',
    f'{m["recall"]}/{m["recall_total"]}',
    f'{m["leaked"]}/{m["noise_total"]}',
    m["line_comments"]))
PY2
done

echo
for d in "$iter"/eval-*/*; do
  [ -d "$d" ] || continue
  if [ ! -e "$d/outputs/captured-review.json" ]; then
    echo "NO PAYLOAD: ${d#"$iter"/}"
  fi
done
