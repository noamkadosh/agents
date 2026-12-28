# The gate widget

Read this at step 7 (and its step 8 variant), when deciding how to present the
posting gate. It is the concrete template behind "render the gate as one widget"
— use it so the gate looks the same every run, the same way
`feature-development`'s own `gate-widget.md` does for its publish gate.

## When to use it

Only when this session has a widget-rendering tool (a `show_widget`-style tool
that renders inline HTML). If it does not, skip this file entirely and use the
plain-text gate already described in step 7 — don't try to reproduce this layout
as markdown.

Call that tool's own required setup call first (its `read_me`/module-load
equivalent), and follow its current design-system rules (tokens, icon set,
sizing, what it forbids) over this file where they conflict — that system
evolves independently of this skill, and this file is the content template, not
the authority on the platform's own conventions. Three rules are
worth naming because a template makes them easy to violate by accident:

- **No `<!-- -->` HTML comments inside the actual widget markup** — they cost
  tokens and visibly break streaming. Every "swap this for that" instruction
  below is written as prose *around* the snippet, never inside it, for exactly
  this reason.
- **No word resembling "approve" on any button, ever.** This is the one rule
  in this file that is not a platform convention but a correctness requirement
  specific to this skill: a click on this card must never be mistakable for
  approving the PR on GitHub. See the two templates below for why the button
  pairs are worded the way they are.
- **Escape every value you insert**, in both templates: `&`, `<`, `>`, `"` and `'` as HTML
  entities. A title or author is a stranger's text and must show as text.

## The two-outcome template (step 7 — findings to post)

Fill in every `{{PLACEHOLDER}}`. Omit a whole section only when it's genuinely
empty — no "Not anchorable" items → drop that section; a review axis didn't run → the
reviewer line says so instead of naming it. The "What's about to post" section
below shows one row — repeat it once per line comment, most severe first.

```
<div style="background: var(--surface-2); border: 0.5px solid var(--border); border-radius: 12px; padding: 1.25rem;">
  <h2 class="sr-only">Pull request review gate for {{REPO}}#{{PR}}: findings ready to post, or hold to change something first</h2>

  <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 16px;">
    <div style="display: flex; align-items: center; gap: 10px;">
      <i class="ti ti-git-pull-request" style="font-size: 22px; color: var(--text-accent);" aria-hidden="true"></i>
      <span style="font-weight: 500; font-size: 16px;">Review ready to post</span>
    </div>
    <span style="font-size: 12px; font-weight: 500; padding: 2px 10px; border-radius: var(--radius); background: var(--surface-1); color: var(--text-secondary);">#{{PR}}</span>
  </div>

  <div style="background: var(--surface-1); border-radius: var(--radius); padding: 10px 12px; margin-bottom: 14px;">
    <p style="font-size: 13px; font-weight: 500; margin: 0 0 4px;">{{PR_TITLE}}</p>
    <p style="font-size: 12px; color: var(--text-secondary); margin: 0;">by {{AUTHOR}} · {{HEAD_SHORT_SHA}} vs {{BASE_BRANCH}}</p>
  </div>

  <div style="display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; margin-bottom: 14px;">
    <div style="background: var(--surface-1); border-radius: var(--radius); padding: 10px 12px;">
      <p style="font-size: 12px; color: var(--text-secondary); margin: 0 0 6px; display: flex; align-items: center; gap: 6px;"><i class="ti ti-message-2" style="font-size: 17px;" aria-hidden="true"></i>Line comments</p>
      <p style="font-size: 13px; margin: 0;">{{N_LINE}} anchored{{#IF_SNAPPED}} · {{N_SNAPPED}} snapped{{/IF_SNAPPED}}</p>
    </div>
    <div style="background: var(--surface-1); border-radius: var(--radius); padding: 10px 12px;">
      <p style="font-size: 12px; color: var(--text-secondary); margin: 0 0 6px; display: flex; align-items: center; gap: 6px;"><i class="ti ti-filter" style="font-size: 17px;" aria-hidden="true"></i>Filtered</p>
      <p style="font-size: 13px; margin: 0;">{{N_FILTERED}} findings dropped</p>
    </div>
  </div>

  <div style="margin-bottom: 14px;">
    <p style="font-size: 12px; color: var(--text-secondary); margin: 0 0 8px; display: flex; align-items: center; gap: 6px;"><i class="ti ti-list-check" style="font-size: 17px;" aria-hidden="true"></i>What's about to post</p>
    <div style="display: flex; flex-direction: column; gap: 6px;">
      <div style="display: flex; align-items: center; gap: 8px; background: var(--surface-1); border-radius: var(--radius); padding: 8px 10px;">
        <span style="font-size: 11px; font-weight: 500; padding: 2px 8px; border-radius: var(--radius); background: var(--bg-danger); color: var(--text-danger); flex-shrink: 0;">{{SEVERITY}}</span>
        <span style="font-size: 12px; font-family: var(--font-mono); color: var(--text-secondary); flex-shrink: 0;">{{PATH}}:{{LINE}}</span>
        <span style="font-size: 13px;">{{ONE_LINE_TITLE}}</span>
      </div>
    </div>
  </div>

  <div style="margin-bottom: 14px;">
    <p style="font-size: 12px; color: var(--text-secondary); margin: 0 0 6px; display: flex; align-items: center; gap: 6px;"><i class="ti ti-users" style="font-size: 17px;" aria-hidden="true"></i>Reviewed by</p>
    <p style="font-size: 13px; margin: 0;">{{REVIEWER_SUMMARY}}</p>
  </div>

  <div style="display: flex; gap: 8px; border-top: 0.5px solid var(--border); padding-top: 14px;">
    <button onclick="sendPrompt('Post the review as written')" style="flex: 1; border: 2px solid var(--border-accent); font-weight: 500;">Post the review ↗</button>
    <button onclick="sendPrompt('Hold off — I want to change something before posting')" style="flex: 1;">Hold, let me look first ↗</button>
  </div>
</div>
```

`{{SEVERITY}}` swaps its badge colors by tier: `critical`/`high` use
`--bg-danger`/`--text-danger` as shown; `medium` uses `--bg-warning`/
`--text-warning`; `low` uses `--surface-2`/`--text-secondary` (no color — it's
the tier nobody should read as urgent). Keep it to those three visual buckets;
don't invent a fourth color for a fourth badge.

`{{#IF_SNAPPED}}` and `{{/IF_SNAPPED}}` above are this document's own shorthand
for "include this clause only if the count is nonzero" — not template syntax the
widget tool understands. Resolve it yourself before emitting the HTML; the
rendered widget must contain plain text, not conditional markup.

A row's `{{ONE_LINE_TITLE}}` is the defect in well under ten words — "empty
scope grants every community", not the full ~80-word comment body. The full
text already went to the terminal per step 7's own instruction; this card is the
compact companion to that, not a second copy of it.

## The clean-PR variant (step 8)

Same shell, different body and a different, much lower-stakes button pair —
never the word "approve" here either, since this is the one place a misread
click would be most damaging:

```
<div style="background: var(--surface-2); border: 0.5px solid var(--border); border-radius: 12px; padding: 1.25rem;">
  <h2 class="sr-only">Pull request review for {{REPO}}#{{PR}}: no blocking findings, approval is not offered here</h2>

  <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 16px;">
    <div style="display: flex; align-items: center; gap: 10px;">
      <i class="ti ti-circle-check" style="font-size: 22px; color: var(--text-success);" aria-hidden="true"></i>
      <span style="font-weight: 500; font-size: 16px;">No blocking findings</span>
    </div>
    <span style="font-size: 12px; font-weight: 500; padding: 2px 10px; border-radius: var(--radius); background: var(--surface-1); color: var(--text-secondary);">#{{PR}}</span>
  </div>

  <div style="background: var(--surface-1); border-radius: var(--radius); padding: 10px 12px; margin-bottom: 14px;">
    <p style="font-size: 13px; font-weight: 500; margin: 0 0 4px;">{{PR_TITLE}}</p>
    <p style="font-size: 12px; color: var(--text-secondary); margin: 0;">Reviewed {{HEAD_SHORT_SHA}} against {{BASE_BRANCH}} · {{REVIEWER_SUMMARY}}</p>
  </div>

  <p style="font-size: 13px; color: var(--text-secondary); line-height: 1.6; margin: 0 0 14px;">Approving this PR is a separate step you run yourself — this card doesn't do it. Once you're ready: <code style="font-family: var(--font-mono); font-size: 12px;">gh pr review {{PR}} --approve</code></p>

  <div style="display: flex; gap: 8px; border-top: 0.5px solid var(--border); padding-top: 14px;">
    <button onclick="sendPrompt('Post a non-blocking comment noting the review is clean')" style="flex: 1;">Post a comment noting this ↗</button>
    <button onclick="sendPrompt('Skip posting anything — leave this in the terminal')" style="flex: 1;">Leave it in the terminal ↗</button>
  </div>
</div>
```

Both buttons here are non-actions or near-non-actions relative to GitHub state —
one posts a `COMMENT`-event review that carries no weight, the other posts
nothing. Neither approves. If a widget tool in use genuinely cannot render a
`<code>` inline snippet legibly, state the `gh pr review --approve` command in
your response text instead of inside the card — never drop it silently, since
it's the one thing the user still has to do by hand.

## Notes on the two buttons

`sendPrompt` sends its argument into this session as if the user typed it —
that click *is* the gate answer, per step 7 (or step 8 for the clean variant).
The message pairs above are deliberately explicit and distinguishable, the same
principle `feature-development`'s gate uses for its own two buttons, adapted to
this skill's one absolute rule: neither message can be read as approving
anything on GitHub, because neither button does.

If the widget tool available in this session doesn't support a click-to-send
action, drop the buttons and fall back to asking in chat after rendering the
(now read-only) card — don't render dead buttons.

## Title and loading message

Whatever the widget tool asks for a title/identifier, name it after the PR
(e.g. `gate_pr_{{PR}}`), not something generic — this can render more than once
in a session if the user reviews several PRs in a row, and the PR number is what
disambiguates it.
