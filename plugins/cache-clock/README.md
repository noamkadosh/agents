# cache-clock

A Claude Code mod that puts the prompt cache's state in a band above the prompt:
how long until it expires, what the next message costs while it is warm, and what
it costs once it has to be rebuilt. A **Handoff** button writes a brief of the
session (goal, decisions, dead ends, what's verified, next steps, files touched)
so the work can continue in a fresh, small conversation instead of paying for a
rebuild.

It never sends a message by itself: no keep-alive pings.

## States

| State | When | Shows |
| --- | --- | --- |
| No data | nothing recorded for this session yet | `Cache · no data yet` |
| Working | a turn is running (every request refreshes the cache) | `Warm · working` |
| Warm | at least 20% of the TTL left | minutes left, a draining bar, `next msg 1×` |
| Expiring | under 20% left (12 min of 1h, 1 min of 5m) | `mm:ss`, the rebuild multiplier if you wait |
| Expired | TTL passed | the rebuild multiplier, brief buttons |

`▾` expands three lines: age and TTL source, context tokens, warm vs rebuild cost.
A reading marked `~` / `est.` came from Claude Code's resume figures rather than a
live request.

## Handoff

- Warm or expiring: the session's own model writes the brief from its warm cache
  (`$.model.fork`), about the cost of one warm reply.
- Expired: **Brief with Haiku** sends the transcript as text to Haiku; **Brief with
  <model>** pays the rebuild on the session model.
- The brief follows the installed `handoff` skill (`~/.agents/skills/handoff`,
  else `~/.claude/skills/handoff`), plus a fixed section layout: Goal, Decisions,
  Dead ends, Verified, Open questions, Next steps, Files touched, Suggested skills.
  Without the skill it falls back to the same rules built in.
- The brief is saved to `~/.claude/handoffs/<project>/<yyyy-mm-dd-hhmm>.md`.
  **Start fresh** runs `/clear` and puts the brief in the prompt for review; where
  a mod cannot run `/clear`, **Copy brief** takes its place.

## Settings

`ttl` (`1h` default, or `5m`): assumed until the mod learns the real TTL from a
model switch or from a cache hit or miss after an idle gap.

## Cost figures

Multipliers use Anthropic's cache rates relative to a warm read (read 0.1×, write
2× for 1h, 1.25× for 5m). Dollar amounts are API-equivalent, from list input
prices by model family, replaced by Claude Code's own figure after a model
switch. On a subscription they indicate relative quota use, not a bill.

## Develop

```bash
claude plugin validate .
```

```bash
claude plugin test .
```

`docs/` holds the spec and the design brief this was built from.
