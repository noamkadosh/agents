#!/usr/bin/env bash
# Find every /clear segment of a session and bundle them all.
#
# There is no field linking segments — confirmed empty on disk (no previousSessionId,
# no rootSessionId). A /clear just starts a new session id.
#
# TITLE IS NOT THE KEY. Measured failure: "Dashboard page wiring" -> "dashboards-panel ·
# next: build (sonnet)", two segments of one ticket, 10 SECONDS apart, joined by nothing
# but the clock. A title-only chainer misses that entirely and silently under-reports the
# run (in that case by 27%). feature-development no longer renames at each seam (it keeps
# one "Issue #<n>: ..." title, then "PR #<n>: ..." once the PR opens), but older runs,
# harness-generated titles and that PR rename still split one run across titles.
#
# So chaining is: same repo + time-adjacency (default 15 min), with title and ticket key
# printed as corroborating signals for a human to sanity-check. Every chain found is
# printed with its gaps; nothing is merged silently.
#
# usage: locate.sh "<title>" | locate.sh <uuid> [--out DIR] [--gap-hours N] [--adjacent-minutes N]
set -uo pipefail
Q="${1:?session title or uuid}"; shift || true
OUT_ROOT="$HOME/postmortem"; GAP_SECONDS=$((4*3600)); ADJ_SECONDS=$((15*60))
while [ $# -gt 0 ]; do
  case "$1" in
    --out) OUT_ROOT="$2"; shift 2 ;;
    --gap-hours) GAP_SECONDS=$(( ${2} * 3600 )); shift 2 ;;
    --adjacent-minutes) ADJ_SECONDS=$(( ${2} * 60 )); shift 2 ;;
    *) echo "unknown arg: $1"; exit 1 ;;
  esac
done
PROJ="$HOME/.claude/projects"
epoch() { date -j -f "%Y-%m-%dT%H:%M:%S" "${1%%.*}" +%s 2>/dev/null || date -d "$1" +%s 2>/dev/null; }
# a worktree session lives in "<repo>--claude-worktrees-<branch>"; both belong to <repo>
repo_of() { basename "$1" | sed 's/--claude-worktrees-.*$//'; }

# --- resolve the query to a title + anchor id (never grep raw transcript text — that also
# matches a session merely *mentioning* the string, e.g. the analyzing session itself) ---
ALLTITLES=$(mktemp)
find "$PROJ" -name '*.jsonl' -exec jq -r \
  'select(.type=="custom-title" or .type=="ai-title")|"\(.sessionId)\t\(.customTitle // .aiTitle)"' {} \; \
  2>/dev/null | sort -u > "$ALLTITLES"

if [[ "$Q" =~ ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$ ]]; then
  ANCHOR_SID="$Q"
  TITLE=$(awk -F'\t' -v s="$Q" '$1==s{print $2; exit}' "$ALLTITLES")
  [ -z "$TITLE" ] && TITLE="(untitled)"
else
  TITLE="$Q"
  ANCHOR_SID=$(awk -F'\t' -v t="$TITLE" '$2==t{print $1}' "$ALLTITLES" | sort -u | head -1)
  [ -z "$ANCHOR_SID" ] && { echo "No session titled exactly: $Q"; rm -f "$ALLTITLES"; exit 1; }
fi

# --- the anchor's repo(s). A session that moved into a worktree mid-run writes under two
# cwd dirs; both map to the same repo, and so do all its sibling worktrees. ---
REPOS=$(find "$PROJ" -name "$ANCHOR_SID.jsonl" 2>/dev/null | while IFS= read -r h; do repo_of "$(dirname "$h")"; done | sort -u)
[ -z "$REPOS" ] && { echo "No transcript on disk for $ANCHOR_SID"; rm -f "$ALLTITLES"; exit 1; }

# --- candidate pool: EVERY session in that repo (root checkout + all its worktrees),
# not just ones sharing the title. Title is now a display column, not a filter. ---
ROWS=$(mktemp)
for repo in $REPOS; do
  for d in "$PROJ/$repo" "$PROJ/$repo"--claude-worktrees-*; do
    [ -d "$d" ] || continue
    for f in "$d"/*.jsonl; do
      [ -f "$f" ] || continue
      sid=$(basename "${f%.jsonl}")
      first=$(head -20 "$f" 2>/dev/null | jq -r '.timestamp? // empty' 2>/dev/null | grep . | head -1)
      [ -z "$first" ] && continue
      # NOT `tail -1`: the final line is often a title/summary record with no timestamp,
      # and falling back to `first` inflates the gap to the next segment — measured turning
      # a real 10s seam into 3115s and splitting one run in two.
      last=$(tail -40 "$f" 2>/dev/null | jq -r '.timestamp? // empty' 2>/dev/null | grep . | tail -1)
      [ -z "$last" ] && last=$(jq -r '.timestamp? // empty' "$f" 2>/dev/null | grep . | tail -1)
      [ -z "$last" ] && last="$first"
      # A post-mortem session is never part of the run it analyzes. Match the skill
      # INVOCATION, not the name — every session's preamble lists the whole skill
      # catalogue, so a bare name grep excludes everything including the anchor.
      if [ "$sid" != "$ANCHOR_SID" ] \
         && grep -qF 'skills/session-postmortem' "$f" 2>/dev/null; then continue; fi
      t=$(awk -F'\t' -v s="$sid" '$1==s{print $2; exit}' "$ALLTITLES"); [ -z "$t" ] && t="(untitled)"
      # ticket keys are the durable spine across a seam — worktree path, branch and
      # commits all carry them while the title does not. Top key, as corroboration.
      tk=$(grep -oE '\b[A-Z]{2,5}-[0-9]{2,5}\b' "$f" 2>/dev/null | sort | uniq -c | sort -rn | head -1 | awk '{print $2}')
      [ -z "$tk" ] && tk="-"
      printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$sid" "$first" "$last" "$f" "$t" "$tk"
    done
  done
done | sort -t$'\t' -k2 -u > "$ROWS"
rm -f "$ALLTITLES"

# a session id appearing in two cwd dirs: keep the largest transcript as that segment's parent
awk -F'\t' '{sz=0; "wc -c < \"" $4 "\"" | getline sz; if (sz > best[$1]) { best[$1]=sz; row[$1]=$0 } }
            END { for (s in row) print row[s] }' "$ROWS" | sort -t$'\t' -k2 > "$ROWS.d" && mv "$ROWS.d" "$ROWS"

N=$(grep -c . "$ROWS" || true)
[ "$N" -eq 0 ] && { echo "No readable transcripts in repo(s): $REPOS"; rm -f "$ROWS"; exit 1; }

# --- chain: adjacency is the primary rule (a /clear reopens in seconds). Same exact title
# still joins across a longer gap, for a run genuinely resumed hours later. ---
CHAINS=$(mktemp)
prev_end=""; prev_title=""; chain=0
while IFS=$'\t' read -r sid first last path title ticket; do
  if [ -n "$prev_end" ]; then
    gap=$(( $(epoch "$first") - $(epoch "$prev_end") ))
    if [ "$gap" -gt "$ADJ_SECONDS" ]; then
      if [ "$title" != "$prev_title" ] || [ "$gap" -gt "$GAP_SECONDS" ]; then chain=$((chain+1)); fi
    fi
  fi
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$chain" "$sid" "$first" "$last" "$path" "$title" "$ticket" >> "$CHAINS"
  prev_end="$last"; prev_title="$title"
done < "$ROWS"
rm -f "$ROWS"

SEL=$(awk -F'\t' -v s="$ANCHOR_SID" '$2==s{print $1; exit}' "$CHAINS")
[ -z "$SEL" ] && { echo "Anchor $ANCHOR_SID not in pool — unexpected"; rm -f "$CHAINS"; exit 1; }

NSEG=$(awk -F'\t' -v c="$SEL" '$1==c' "$CHAINS" | grep -c .)
echo "Anchor: $ANCHOR_SID  ($TITLE)"
echo "Repo(s): $REPOS   adjacency: $((ADJ_SECONDS/60))m, same-title gap: $((GAP_SECONDS/3600))h"
echo "Chain selected: $NSEG segment(s) —"
awk -F'\t' -v c="$SEL" '$1==c{printf "      %s  %s -> %s  [%s]  %s\n",$2,$3,$4,$7,$6}' "$CHAINS"
if [ "$NSEG" -gt 1 ]; then
  echo
  echo "NOTE: segments are chained by time-adjacency, NOT by title — check the titles and"
  echo "ticket keys above actually belong to one run before trusting the totals."
fi
echo

# --- bundle the selected chain, one segment-NN/ per session id, chronological ---
KEY=$(awk -F'\t' -v c="$SEL" '$1==c{print $2; exit}' "$CHAINS")
OUT="$OUT_ROOT/$KEY"; mkdir -p "$OUT"
{ echo "# $TITLE"
  echo "$NSEG segment(s) — each is a separate session id (a /clear or a resumed-after-limit"
  echo "boundary), no context carried between them. Chained by repo + time-adjacency."
  echo; } > "$OUT/SEGMENTS.md"

i=0; prev_end=""
while IFS=$'\t' read -r c sid first last path title ticket; do
  [ "$c" != "$SEL" ] && continue
  i=$((i+1)); seg=$(printf "segment-%02d" "$i")
  mkdir -p "$OUT/$seg/subagents"
  cp "$path" "$OUT/$seg/parent.jsonl"
  found=0
  while IFS= read -r h; do
    d="$(dirname "$h")/$sid/subagents"
    [ -d "$d" ] && { cp "$d"/*.jsonl "$d"/*.meta.json "$OUT/$seg/subagents/" 2>/dev/null; found=1; }
  done < <(find "$PROJ" -name "$sid.jsonl" 2>/dev/null)
  turns=$(jq -rs '[.[]|select(.type=="assistant")]|length' "$OUT/$seg/parent.jsonl" 2>/dev/null)
  nsub=$(find "$OUT/$seg/subagents" -name '*.jsonl' 2>/dev/null | wc -l | tr -d ' ')
  gapline=""
  if [ -n "$prev_end" ]; then
    gapline=" (gap from previous segment: $(( $(epoch "$first") - $(epoch "$prev_end") ))s)"
  fi
  { echo "## $seg — $sid$gapline"
    echo "title: $title   ticket: $ticket"
    echo "$first -> $last, $turns parent turns, $nsub subagent(s)$([ "$found" -eq 0 ] && echo ', NO subagents dir found')"
    echo; } >> "$OUT/SEGMENTS.md"
  prev_end="$last"
done < "$CHAINS"
rm -f "$CHAINS"
chmod -R u+rw "$OUT" 2>/dev/null

echo "bundle: $OUT  ($i segment(s))"
cat "$OUT/SEGMENTS.md"
tb=$(cat "$OUT"/segment-*/parent.jsonl "$OUT"/segment-*/subagents/*.jsonl 2>/dev/null | wc -c | tr -d ' ')
echo "total bytes: $tb (never open these with Read)"
