# Cache Clock — spec (agreed, not built)

A Claude Code desktop **mod** (plugin-authoring API) that shows how fresh the
prompt cache is for the conversation you're looking at, what your next
message costs, and what a rebuild would cost. No automated pings, ever.

## Surface

- One row in the `AbovePrompt` band (desktop surface), always visible.
- Click the band to expand it in place to 3–4 rows (breakdown). Click again
  to collapse. The app's own band collapse (ctrl+x ctrl+a) still applies.
- Width follows `e.props.bodyColumns`; content degrades gracefully when narrow.
- Built only from `$.ui.resolve(e)` elements (`Box`, `Text`, `Button`,
  `Progress`, `Markdown`) and theme keys (`success`, `warning`, `error`,
  `subtle`, `claude`, `text`, `inactive`) — native look, light/dark for free.

## Scope

- The session currently in view; re-read `$.session.id()` on `turn.start` /
  `turn.complete` (no session-switch event exists).
- Main conversation only: ignore `turn.complete` with `agentId` set and
  subagent requests.

## Clock

- Each main-loop `turn.step` result stamps `lastCallAt = $.clock.now()` and
  stores its `usage` (`input_tokens`, `cache_read_input_tokens`,
  `cache_creation_input_tokens`, `model`).
- Remaining = TTL − (now − lastCallAt). Redraw via `$.clock.every(1000, …)`
  writing a `$.state` atom.
- While a turn runs (`isWorking`): show "Warm · working", no countdown.
- Persist per-session `{lastCallAt, usage, model}` in `$.store` so restarts
  keep the clock. If there's no stored record, fall back to the session
  transcript JSONL (undocumented format) and label the reading "estimated".
  If neither works, show "No data yet".

## TTL

- Setting `ttl`: `1h` (default) | `5m` (plugin `userConfig` picker).
- Corrected automatically when learned: from `PostModelSwitch`
  (`cache_ttl`), or by noticing a rebuild (cache read drops to ~0, creation
  ≈ context) after a gap of 5–60 min ⇒ TTL is 5m.
- To check at build time: the `seconds_since_last_response` / cache-TTL
  fields near the status-line input (d.ts ~13008) — if readable, they become
  the main source and the setting is only a fallback.
- Expanded band shows the source: "1h · from setting" / "1h · detected".

## States

| State | When | Collapsed row |
| --- | --- | --- |
| No data | nothing recorded yet | dim "Cache clock · no data yet" |
| Working | turn running | "Warm · working" |
| Green | remaining ≥ 20% of TTL | `52m` · next msg 1× · bar |
| Yellow | remaining < 20% (1h → 12 min, 5m → 1 min) | `mm:ss` · next 1× · rebuild ≈ 40× if you wait · bar |
| Red | expired | "Cache expired" · next msg ≈ 40× (rebuild) |

- Minutes only in green; `mm:ss` from yellow on.
- Thin `Progress` bar draining over the TTL, colored by state. No icon.
- A row is marked "estimated" when it came from the transcript fallback.

## Cost model

- Context C = `input + cache_read + cache_creation` of the last main request.
- Warm next message ≈ C × read rate (+ the new message's tokens).
- Rebuild ≈ C × write rate: 2× base for 1h, 1.25× base for 5m.
- Read rate 0.1× base; 0.05× on Opus 5.5 / Sonnet 5.5.
- Shown as a multiplier relative to a warm message (1h on Opus 5.5 → 2 / 0.05 ≈ 40×).
- Expanded band adds tokens (cached vs new), API-$ equivalents, model, TTL
  and its source, cache age.
- Price table lives in the mod, keyed by model id; unknown model ⇒ show
  tokens only.

## Handoff

- Button in every state.
- Green / yellow: brief written by `$.model.fork` (current model, warm
  cache, off-thread — adds no turn to the conversation).
- Red: two buttons, each with its estimated cost — "Brief with Haiku ~N×"
  (primary, `$.model.complete` with `model: "haiku"`, given the transcript
  text from `$.session.messages()`) and "Brief with <model> ~40×".
- Brief contents (≤ ~1.5k tokens): goal, decisions + why, dead ends,
  what's verified (and how), open questions, next steps, files touched.
- Flow: click shows the estimated cost → generate → preview pane (focused,
  closes on Esc) rendering the brief as Markdown with **Start fresh**,
  **Open file**, **Cancel**. Nothing starts without the second click.
- Always saved: `~/.claude/handoffs/<project>/<YYYY-MM-DD>-<slug>.md`
  (`$.fs.write`).
- Start fresh: `$.command.run({ command: "clear" })` then `$.prompt.fill`
  with the brief, for you to review and send. If `/clear` isn't allowed from a
  mod on desktop (unverified — test first), fall back to: "Brief saved —
  open a new session and paste it", with the file path.
- The old conversation is left untouched (still resumable from its transcript).

## Out of scope

- Keep-alive pings or any automatic message.
- Multi-session summaries.
- Clipboard (no documented API).

## Build-time checks

1. `$.clock.every` keeps firing while the desktop session is idle.
2. `/clear` via `$.command.run` works in the desktop app.
3. Whether the TTL/seconds-since-last-response fields are readable.
4. Transcript JSONL fallback: path mapping and the 4 MiB `$.fs.read` cap.
