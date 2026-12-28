# Prompt for Claude design

Paste everything below the line.

---

Design a small status band for the **Claude Code desktop app** (the Code tab)
that looks like a first-party Claude feature, not a third-party add-on. It
sits directly above the message box and tells the person how fresh their
conversation's **prompt cache** is and what their next message will cost.

## Why it exists

Claude re-sends the whole conversation on every message. A cached
conversation is cheap to continue; once the cache expires (after 1 hour idle,
sometimes 5 minutes), the next message re-processes everything at roughly
**40× the cost** of a warm reply. People lose a big chunk of their usage by
taking a break and sending one small follow-up. The band makes that cliff
visible before they hit it, and offers a cheap way out: a **handoff brief**
that summarizes the work so they can continue in a fresh, small conversation.

## Hard constraints (the design must be buildable with these)

- No HTML/CSS. The band is built only from the app's native components:
  **Box** (flex rows/columns, padding, optional border), **Text** (theme
  color, dim, bold), **Button** (primary / secondary), **Progress** (thin
  bar), **Markdown** (in the preview pane only). No custom fonts, shadows,
  gradients, or images. A tiny inline SVG is possible but discouraged.
- Colors come from the app theme only, so light and dark mode follow
  automatically: `text`, `subtle`/`inactive` (secondary text), `success`
  (green), `warning` (yellow/amber), `error` (red), `claude` (Claude's
  orange, reserve for the primary action). Show both light and dark.
- **Collapsed: exactly one line.** Expanded: at most 4 lines. Width varies
  with the window; show a wide (~100 columns) and a narrow (~50 columns)
  version, and say what drops first when space runs out.
- Visually quiet. It's always on screen, so green should read almost like
  metadata. Urgency should escalate with the state, not with decoration.
- No hover states (the band can't do hover). Click toggles expand/collapse;
  buttons are the only other interaction.

## States to design (collapsed row for each)

1. **No data yet**: new or reopened session with no history. Dim, one short phrase.
2. **Working**: Claude is mid-turn, so the cache is being refreshed constantly.
   "Warm · working". No countdown.
3. **Green, warm**: ≥ 20% of the TTL left. Minutes only (`52m`), "next msg 1×",
   a thin draining progress bar, and a low-key "Handoff" button.
4. **Yellow, expiring soon**: < 20% left (under 12 min of 1 h). Live `mm:ss`
   countdown, "next 1×", plus "rebuild ≈ 40× if you wait", bar in warning
   color, Handoff button slightly more prominent.
5. **Red, expired**: "Cache expired". The headline is the cost of the next
   message (≈ 40×). Two buttons: **Brief with Haiku ~1×** (primary) and
   **Brief with Opus ~40×** (secondary). A short hint: "Consider a handoff
   or a fresh session."
6. **Estimated**: any of the above, with a subtle marker that the numbers
   come from reconstructed history rather than a live reading.

## Expanded band (click to toggle) — design for green and red

Up to 4 lines, adding: cache age, TTL and where it came from
("1h · from setting" / "1h · detected"), context size in tokens (cached vs
new), the warm vs rebuild math, an API-dollar equivalent shown as secondary
info, and the model name.

## Handoff preview pane

A focused side pane that opens after the person clicks a Handoff button:

- Before generating: one line with the estimated cost of writing the brief, plus Generate / Cancel.
- While generating: progress state.
- Result: the brief rendered as Markdown with sections: Goal, Decisions
  (and why), Dead ends, Verified, Open questions, Next steps, Files touched.
  A line showing where it was saved (`~/.claude/handoffs/<project>/…md`).
- Buttons: **Start fresh** (primary: clears the conversation and puts the
  brief in the message box for review), **Open file**, **Cancel**. Esc closes.
- A fallback variant: when "Start fresh" isn't available, show "Brief saved.
  Open a new session and paste it" instead.

## Deliverables

- Mockups of every state above, light and dark, wide and narrow.
- The expanded band (green and red) and the three pane steps.
- A copy deck: the exact strings for every state, kept short. Use sentence
  case, no emoji, and the `≈` / `×` glyphs.
- Truncation rules: what drops first as width shrinks.
- Color mapping: which theme key each element uses, per state.

Tone: calm and factual, like Claude Code's own context indicator. Don't
use alarm language, and don't make the band look like an ad for itself.
