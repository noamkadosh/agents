#!/usr/bin/env bash
# Reduce a session bundle (one or more /clear segments) to a context-cheap digest.
# usage: digest.sh <bundle-dir produced by locate.sh>
set -uo pipefail
B="${1:?bundle dir}"
SEGDIRS=$(find "$B" -maxdepth 1 -type d -name 'segment-*' 2>/dev/null | sort)
if [ -z "$SEGDIRS" ]; then
  [ -f "$B/parent.jsonl" ] || { echo "no segment-*/ dirs and no parent.jsonl in $B"; exit 1; }
  SEGDIRS="$B"   # backward compat: a bundle made before segment support existed
fi
NSEG=$(echo "$SEGDIRS" | grep -c . || true)

agents() { echo "$1/parent.jsonl"; find "$1/subagents" -name '*.jsonl' 2>/dev/null | sort; }
nm() { basename "$1" .jsonl | sed 's/^agent-//'; }
w() { jq -s '[.[]|select(.type=="assistant")|.message.usage|select(.!=null)]
  | (map(.input_tokens//0)|add//0) + (map(.cache_creation_input_tokens//0)|add//0)*1.25
  + (map(.cache_read_input_tokens//0)|add//0)*0.1 + (map(.output_tokens//0)|add//0)*5 | floor' "$1" 2>/dev/null; }

[ "$NSEG" -gt 1 ] && { echo "### $NSEG SEGMENTS — /clear or resume boundaries. No context carries between them:"
  echo "### each pays its own fixed preamble from scratch. See SEGMENTS.md for exact gaps."; echo; }

GRAND=0
for SD in $SEGDIRS; do
  segname=$(basename "$SD")
  TOT=0; for f in $(agents "$SD"); do TOT=$((TOT + $(w "$f") )); done
  [ "$TOT" -eq 0 ] && TOT=1
  GRAND=$((GRAND + TOT))

  echo "### [$segname] COST TREE  (weighted input-equivalent tokens; segment total=$TOT)"
  for f in $(agents "$SD"); do
    id=$(nm "$f"); cw=$(w "$f"); m="$SD/subagents/agent-$id.meta.json"
    if [ -f "$m" ]; then
      d=$(jq -r '.spawnDepth//1' "$m"); t=$(jq -r '.agentType//"?"' "$m"); ds=$(jq -r '.description//"-"' "$m")
      pad=$(printf '%*s' $((d*2)) '')
    else pad=""; t="parent"; ds="-"; fi
    mdl=$(jq -r 'select(.type=="assistant")|.message.model//empty' "$f" 2>/dev/null | sort -u | grep -v '^<' | paste -sd, -)
    printf "%s%-11s %5.1f%%  w=%-10s model=%-28s [%s] %s\n" \
      "$pad" "${id:0:10}" "$(echo "$cw*100/$TOT"|bc -l)" "$cw" "${mdl:-?}" "$t" "$ds"
  done
  echo
done
[ "$NSEG" -gt 1 ] && echo "### GRAND TOTAL across all $NSEG segments: weighted=$GRAND"
echo

for SD in $SEGDIRS; do
  segname=$(basename "$SD")
  echo "### [$segname] PREAMBLE  (cumulative over the segment's whole life, not just its opening — see FIRST-TURN INPUT for the seam cost)"
  for f in $(agents "$SD"); do
    jq -rs --arg a "$(nm "$f")" '[.[]|select(.type=="attachment")] as $at
      | ($at|map(.attachment|tostring|length)|add//0) as $tot
      | "\($a|.[0:11]) total=\($tot)B  " + ([$at|group_by(.attachment.type//"?")[]
          | "\(.[0].attachment.type//"?"):\(map(.attachment|tostring|length)|add)"]|join(" "))' "$f" 2>/dev/null
  done
done
if [ "$NSEG" -gt 1 ]; then
  echo
  echo "### SEGMENTATION COST"
  echo "each segment paid its own opening cost in FIRST-TURN INPUT above — that IS the price of the"
  echo "seam, paid $NSEG times instead of once. It is normally near-identical across segments (a fresh"
  echo "segment does not open cheaper than the first one did): the seam is not free, but it is flat."
  echo "Weigh that flat, known cost against what it prevented: check CONTEXT GROWTH below for what"
  echo "cache_read would have peaked at if this had stayed one segment instead of $NSEG."
fi

echo; echo "### FIRST-TURN INPUT  (cost before any work happens, per segment)"
for SD in $SEGDIRS; do for f in $(agents "$SD"); do
  jq -rs --arg a "$(basename "$SD")/$(nm "$f")" '[.[]|select(.type=="assistant")|.message.usage|select(.!=null)][0] as $u
    | "\($a) \(($u.input_tokens//0)+($u.cache_creation_input_tokens//0)+($u.cache_read_input_tokens//0)) tokens"' "$f" 2>/dev/null
done; done

echo; echo "### TOOL MIX"
for SD in $SEGDIRS; do for f in $(agents "$SD"); do
  echo "-- $(basename "$SD")/$(nm "$f")"
  jq -r 'select(.type=="assistant")|.message.content[]?|select(.type=="tool_use")|.name' "$f" 2>/dev/null \
    | sort | uniq -c | sort -rn | head -6 | sed 's/^/   /'
done; done

echo; echo "### PROCESS: repeated Bash commands  (reflexive re-runs — each is a full round trip)"
for SD in $SEGDIRS; do for f in $(agents "$SD"); do
  jq -r 'select(.type=="assistant")|.message.content[]?|select(.type=="tool_use" and .name=="Bash")
    |(.input.command//""|gsub("\\s+";" ")|gsub("^(cd [^&;]+ (&&|;) )+";"")|.[0:90])' "$f" 2>/dev/null \
    | sort | uniq -c | sort -rn | awk -v a="$(basename "$SD")/$(nm "$f")" '$1>1{n=$1;$1="";printf "  %-24s %dx %s\n", substr(a,1,24), n, $0}' | head -5
done; done

echo; echo "### PROCESS: re-read files  (already in context, paid for again)"
for SD in $SEGDIRS; do for f in $(agents "$SD"); do
  jq -r 'select(.type=="assistant")|.message.content[]?|select(.type=="tool_use" and .name=="Read")
    |(.input.file_path//""|split("/")|.[-2:]|join("/"))' "$f" 2>/dev/null \
    | sort | uniq -c | sort -rn | awk -v a="$(basename "$SD")/$(nm "$f")" '$1>1{printf "  %-24s %dx  %s\n", substr(a,1,24), $1, $2}' | head -5
done; done

echo; echo "### PROCESS: biggest tool results  (bytes pushed into context)"
for SD in $SEGDIRS; do for f in $(agents "$SD"); do
  jq -r --arg a "$(basename "$SD")/$(nm "$f")" 'select(.toolUseResult!=null)|"\(.toolUseResult|tostring|length)\t\($a)"' "$f" 2>/dev/null
done; done | sort -rn | head -10

echo; echo "### PROCESS: human steering  (non-tool-result user turns, per segment's parent)"
for SD in $SEGDIRS; do
  echo "-- $(basename "$SD")"
  jq -r 'select(.type=="user" and .isSidechain!=true)|.message.content
    | if type=="string" then . else ([.[]?|select(.type=="text")|.text]|join(" ")) end
    | select(length>0) | .[0:100]' "$SD/parent.jsonl" 2>/dev/null | grep -v '^$' | head -10
done

echo; echo "### PROCESS: duplicate or retried subagent briefs"
for SD in $SEGDIRS; do
  jq -r 'select(.type=="assistant")|.message.content[]?|select(.type=="tool_use" and (.name=="Agent" or .name=="Task"))
    | "\(.input.description//"-")\t\(.input.model//"INHERITED")\t\(.input.prompt|length)B"' "$SD/parent.jsonl" 2>/dev/null
done | sort | uniq -c | sort -rn

echo; echo "### CONTEXT GROWTH  (cache_read re-paid every turn — NEVER summed across a segment boundary)"
for SD in $SEGDIRS; do for f in $(agents "$SD"); do
  jq -r 'select(.type=="assistant")|.message.usage.cache_read_input_tokens//empty' "$f" 2>/dev/null \
  | awk -v a="$(basename "$SD")/$(nm "$f")" 'NR==1{fi=$1}{if($1>m)m=$1}END{if(NR)printf "  %-24s first=%-8d peak=%-8d turns=%d\n",a,fi,m,NR}'
done; done
