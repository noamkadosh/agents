The graph widget

Read this at Output step 3, when a `show_widget`-style tool is available but no mermaid
MCP render tool is connected. It is the concrete template behind "render the dependency
chains as linked cards" — use it so the picture looks the same every run, rather than
being redesigned from scratch each time.

## When to use it

Only as the second choice in step 3's rendering order: no mermaid MCP render tool
connected, but a widget-rendering tool (a `show_widget`-style tool that renders inline
HTML) is. If neither is connected, skip this file and use the plain-text fallback in
`SKILL.md` step 3 — don't try to reproduce this layout as markdown.

Call that tool's own required setup call first (e.g. a `read_me`/module-load call), if it
has one, before rendering. Follow its current design-system rules (tokens, icon set, sizing
limits) over this file where they conflict — that system evolves independently of this
skill, and this file is the content template, not the authority on the platform's own
conventions. Same rule as `feature-development`'s gate widget: no `<!-- -->` HTML comments
inside the actual widget markup — they cost tokens and visibly break streaming.

## Drop done nodes — show the future, not the past

**A chain starts at its first not-yet-done node, never at a merged/Done one.** A ticket
that already merged carries no decision-relevant information — the reader needs to know
what's still moving, not the history that got it there. `#131 (done) → #127 (ready)`
renders as just `#127 (ready)`; only mention the merged prerequisite in the card's own
description if it's worth naming ("every blocker's merged"), never as its own card.

The one exception: a node that's technically "done" but is itself the finding — e.g. a
merged PR whose base branch is now stale (see `SKILL.md` Phase 4's squash-merge check).
That's not history, it's the reason the in-flight PR needs action, so it earns a card.

## The template

One card per not-yet-done ticket or PR, one row per chain, arrows between cards in a row.
A chain is a straight line to the ticket it currently blocks — not the whole scope graph,
just enough chains to explain the ready set and the cannot-close set.

Escape `&`, `<`, `>`, `"` and `'` as HTML entities in every text value you insert, since a title is
a stranger's text. `{{CARD}}` and `{{LEGEND_ITEM}}` are the exception: they hold markup built
from the blocks below. `{{URL}}` must also be an `http://` or `https://` URL.

```
<div style="background: var(--surface-2); border: 0.5px solid var(--border); border-radius: 12px; padding: 1.25rem;">
  <h2 class="sr-only">Dependency chains: what's ready, blocked, and cannot close</h2>

  <div style="display: flex; align-items: center; gap: 10px; margin-bottom: 18px;">
    <i class="ti ti-git-merge" style="font-size: 22px; color: var(--text-accent);" aria-hidden="true"></i>
    <span style="font-weight: 500; font-size: 16px;">Dependency chains</span>
  </div>

  <!-- repeat this row once per chain -->
  <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap; margin-bottom: 18px;">
    {{CARD}}
    <i class="ti ti-arrow-right" style="font-size: 16px; color: var(--text-muted); flex: none;" aria-hidden="true"></i>
    {{CARD}}
  </div>

  <div style="display: flex; flex-wrap: wrap; gap: 10px 16px; padding-top: 14px; border-top: 0.5px solid var(--border);">
    {{LEGEND_ITEM}}
  </div>
</div>
```

A single card — `{{URL}}` is the tracker URL for an item or the GitHub PR URL for a PR,
never a bare label:

```
<a href="{{URL}}" style="display: flex; flex-direction: column; gap: 5px; text-decoration: none; background: {{BG}}; border-radius: var(--radius); padding: 10px 12px; min-width: 168px; max-width: 220px;">
  <span style="display: flex; align-items: center; gap: 6px; font-family: var(--font-mono); font-size: 12px; font-weight: 600; color: {{FG}};"><i class="ti {{ICON}}" style="font-size: 15px;" aria-hidden="true"></i>{{TICKET_KEY}}</span>
  <span style="font-size: 11.5px; line-height: 1.4; color: {{FG}};">{{DESCRIPTION}}</span>
</a>
```

A legend item (one per bucket actually used, omit the rest):

```
<span style="display: inline-flex; align-items: center; gap: 7px; font-size: 12px; color: var(--text-secondary);"><span style="width: 10px; height: 10px; border-radius: 3px; background: {{FG}};"></span>{{BUCKET_LABEL}}</span>
```

## Section notes

**Color and icon by bucket** — reuse the widget host's own semantic tokens and the Tabler
icon set, don't invent new ones:

| Bucket | `{{BG}}` | `{{FG}}` | `{{ICON}}` |
| --- | --- | --- | --- |
| ready | `var(--bg-success)` | `var(--text-success)` | `ti-player-play` |
| blocked (waiting on a sibling) | `var(--bg-accent)` | `var(--text-accent)` | `ti-lock` |
| cannot close | `var(--bg-danger)` | `var(--text-danger)` | `ti-ban` |
| in flight | `var(--bg-warning)` | `var(--text-warning)` | `ti-git-pull-request` |
| unowned dependency | `var(--surface-1)` | `var(--text-muted)` | `ti-user-off` |

(No "done" row — see "Drop done nodes" above; nothing done gets a card, so nothing done
needs a color.)

**One chain per row, not one giant graph.** Rows wrap independently — this is what removes
the flowchart's node-count ceiling. Two tickets both blocking the same node are two
separate rows, not two arrows drawn into one shared box; note the convergence in the
blocked node's own description if it matters ("waits on #127 and #128").

**The description earns the card.** `{{DESCRIPTION}}` is one line naming what the ticket
actually is and, for a non-ready node, why it's stuck — "Gift wrap option at checkout — every
blocker's merged, ready now," not "Ready." The full ticket title still goes in the
surrounding chat text (Output §2 and §4); the card's line is the reason, not the title.

**Legend only for buckets actually present.** Five possible rows, but a typical run uses
two or three — omit the rest.

## Title and loading message

Whatever the widget tool asks for a title/identifier, name it after the scope or the
user's tickets (e.g. `dependency_chains`), not a generic name — this may render
more than once in a long session and the name is what disambiguates it.
