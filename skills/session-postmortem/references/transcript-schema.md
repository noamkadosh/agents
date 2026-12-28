# Claude Code transcript schema

What's on disk, and the jq that gets at it. Read this when the digest doesn't answer a
question and you need to write a new probe.

## Contents
- [Where files live](#where-files-live)
- [Segments — /clear and usage-limit boundaries](#segments--clear-and-usage-limit-boundaries)
- [Record types](#record-types)
- [Token accounting](#token-accounting)
- [Attachments — the preamble](#attachments--the-preamble)
- [Subagents](#subagents)
- [Tool calls and results](#tool-calls-and-results)
- [Probe recipes](#probe-recipes)

## Where files live

```
~/.claude/projects/<encoded-cwd>/<session-id>.jsonl            parent transcript
~/.claude/projects/<encoded-cwd>/<session-id>/subagents/
    agent-<agentId>.jsonl                                      full subagent transcript
    agent-<agentId>.meta.json                                  spawn metadata
/private/tmp/claude-<uid>/<encoded-cwd>/<session-id>/tasks/
    a<agentId>.output -> symlink to the durable .jsonl above
    b<taskId>.output  -> background Bash output (not a subagent)
```

`<encoded-cwd>` is the working directory with `/` and `.` replaced by `-`. **A session that
changed directory mid-run (into a worktree) writes a transcript under each encoded cwd**;
the subagents directory sits beside whichever one recorded them, so check every match for
the session id. The `/tmp` copies are symlinks into the durable store — the transcripts
themselves are not temporary, though the symlinks can be cleaned up.

## Segments — /clear and usage-limit boundaries

`/clear`, and resuming a session after a usage limit resets, both start a **new session id**
with a **new `.jsonl` file**. Verified on disk: there is no field anywhere in either file
linking the two — no `previousSessionId`, no `rootSessionId`, nothing. The only continuity
is that the UI carries the same custom title forward into the new session.

That makes chaining segments a title match plus a time-adjacency heuristic, not a lookup:

- Every session id whose title record exactly equals the target title is a *candidate*.
- Candidates get sorted by first timestamp and split into chains wherever the gap to the
  next one exceeds a threshold (`locate.sh` defaults to 4 hours, `--gap-hours` to change it).
- **Same title does not prove same conversation.** Verified: two sessions titled identically
  a full calendar day apart, sharing nothing else — an auto-generated title recurring by
  coincidence. Never merge across a large gap silently; surface every chain found, with
  its gaps, and let a human pick when more than one exists.

A real `/clear` boundary looked like this on inspection (one measured case): the new
segment's *very first* assistant turn cost the same as the first segment's first turn —
not cheaper, not carrying a large re-injected summary. The `prompt_snapshot` attachment at
the true opening (before the first assistant turn) was small and equal-sized in both
segments; a naive whole-file sum of `prompt_snapshot` across a segment's entire life looks
much larger, because that attachment recurs during a segment's life, not just at its start.
Don't let that whole-life sum be mistaken for the seam's opening cost — they're different
numbers answering different questions. Treat this as one data point, not a universal
constant: check whether it holds in whatever session you're looking at rather than assuming it.

## Record types

Each line is one JSON object with a `type`:

| type | meaning |
|---|---|
| `assistant` | a model turn; carries `.message.usage`, `.message.model`, `.message.content[]` |
| `user` | a human turn *or* a tool result — distinguish by content shape (below) |
| `attachment` | injected context (instructions, skill listing, tool schemas…) |
| `system` | hook output, errors |
| `custom-title` / `ai-title` | the session's title, **with `sessionId`** |
| `queue-operation`, `last-prompt`, `mode` | UI bookkeeping, usually ignorable |

Useful fields elsewhere on the record: `isSidechain` (true inside subagent transcripts),
`agentId`, `parentUuid`, `timestamp`, `cwd`, `gitBranch`, `toolUseResult`.

Titles carry `sessionId`, which makes title lookup exact — grepping raw text instead also
matches any session that merely *mentions* the title, including the analyzing session.

## Token accounting

Every `assistant` record carries `.message.usage`:

| field | note |
|---|---|
| `input_tokens` | uncached input, usually tiny |
| `cache_creation_input_tokens` | written to cache; billed ~1.25x base input |
| `cache_read_input_tokens` | read from cache; billed ~0.1x — **re-paid every turn** |
| `output_tokens` | generated |

`.message.model` is on the same record, so per-model splits are exact. A `<synthetic>`
model value marks a harness-generated turn, not a real inference.

Cost proxy used by `digest.sh`:
`input + cache_write*1.25 + cache_read*0.1 + output*5`
The cache multipliers are real billing ratios; the output weight approximates the
output:input price ratio. **Ranking and share-of-spend are sound; absolute figures are
not billing truth** — say so whenever you quote them.

The single most important derived number is context growth: `cache_read` at the first turn
versus its peak. A session that reaches 300k and then runs 200 more turns pays that 300k
two hundred times.

## Attachments — the preamble

`type=="attachment"` records carry injected context in `.attachment`, typed by
`.attachment.type`. Observed types include:

`instructions` (AGENTS.md + CLAUDE.md), `skill_listing`, `deferred_tools_delta`,
`deferred_tools_record`, `mcp_instructions_delta`, `output_style`, `prompt_snapshot`,
`nested_memory`, `session_context`, `environment`, `agent_listing_delta`,
`edited_text_file`, `hook_success`, `hook_additional_context`, `total_tokens_reminder`,
`command_permissions`, `date`, `model`, `auto_mode`, `queued_command`.

This is how to attribute the fixed cost of an agent existing, and it's where most
surprises turn up. Every subagent pays its own copy.

`prompt_snapshot` appears on parents and recurs through a session's life (compaction,
resume); summed over a whole segment it looks large, but at the true opening — before that
segment's first assistant turn — it's been small and roughly constant-sized in every case
checked so far. Filter to before the first `assistant` line if you want the opening figure
rather than the cumulative one.

To check whether a given instruction actually reached an agent, search the attachment
records rather than assuming from the current file on disk: instruction files change, and
**the transcript is the only record of what the agent was really told.**

## Subagents

`agent-<id>.meta.json`:

```json
{"agentType":"Explore","description":"…","toolUseId":"toolu_…",
 "parentAgentId":"a2e152e89335959d5","spawnDepth":2}
```

`parentAgentId` and `spawnDepth` reconstruct the real tree — including agents spawned by
other agents, which the parent transcript never sees. `agentType` against the model in the
transcript catches exploration accidentally running on an expensive model.

The parent's `Agent` tool result records `agentId`, `status`, `outputFile`,
`resolvedModel` — enough to join parent launch records to subagent transcripts.

## Tool calls and results

Calls: `.message.content[]` entries with `.type=="tool_use"`, carrying `.name` and `.input`.
Results: a sibling `.toolUseResult` object; its serialized length approximates the bytes
pushed into context.

Human turns vs tool results — both are `type=="user"`:
- human: `.message.content` is a string, or an array containing `{"type":"text"}`
- tool result: array containing `{"type":"tool_result"}`

## Probe recipes

```bash
# cost per agent
jq -s '[.[]|select(.type=="assistant")|.message.usage]|map(.output_tokens//0)|add' F

# context growth
jq -r 'select(.type=="assistant")|.message.usage.cache_read_input_tokens//empty' F \
  | awk 'NR==1{f=$1}{if($1>m)m=$1}END{print "first="f, "peak="m, "turns="NR}'

# preamble breakdown
jq -rs '[.[]|select(.type=="attachment")]|group_by(.attachment.type)[]
  |"\(.[0].attachment.type): \(map(.attachment|tostring|length)|add)B"' F

# repeated Bash commands — gsub keeps a heredoc on one line, else it fakes repeats
jq -r 'select(.type=="assistant")|.message.content[]?
  |select(.type=="tool_use" and .name=="Bash")
  |(.input.command//""|gsub("\\s+";" ")|.[0:70])' F | sort | uniq -c | sort -rn

# human steering turns only
jq -r 'select(.type=="user" and .isSidechain!=true)|.message.content
  |if type=="string" then . else ([.[]?|select(.type=="text")|.text]|join(" ")) end
  |select(length>0)' F

# was this instruction actually present?
rg -c 'the exact phrase' F

# every session id sharing an exact title (candidates for chaining into segments)
find ~/.claude/projects -name '*.jsonl' -exec jq -r \
  'select(.type=="custom-title" or .type=="ai-title")|"\(.sessionId)\t\(.customTitle // .aiTitle)"' {} \; \
  2>/dev/null | awk -F'\t' -v t="$TITLE" '$2==t'

# true opening cost only — before the first assistant turn, not summed over the file
n=$(jq -r 'if .type=="assistant" then "HIT" else "-" end' F | grep -n HIT | head -1 | cut -d: -f1)
head -n "$n" F | jq -rs '[.[]|select(.type=="attachment")]|group_by(.attachment.type)[]
  |"\(.[0].attachment.type): \(map(.attachment|tostring|length)|add)B"'
```

Watch for: `.message.content` is sometimes a string and sometimes an array — guard with
`if type=="string"`. Use `[]?` rather than `[]` so records without content don't abort the
filter.
