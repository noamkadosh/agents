# The gate widgets

This skill has two gates, and they approve different things — read
"When to use either" and the matching section at its own step, not both cards at once.

**The placement differs from `feature-development`'s single gate, and that's
what drives the split.** There, the gate sits *after* implement/verify and
approves publishing already-finished work — one card, showing verify results,
findings, the exact PR text. Here, Gate 1 sits *before* implementation
and approves a **plan** (nothing built yet), and Gate 2 sits *after*
implementation and approves the **push** (the actual diff, finally visible).
Neither card can borrow the other's content: Gate 1 has no verify result to
show because nothing's been verified yet; Gate 2 has no open questions to
show because Gate 1 already settled those.

## When to use either

Only when this session has a widget-rendering tool (a `show_widget`-style
tool that renders inline HTML). If it does not, skip this file entirely and
use the plain-text form described at each gate's own step in `SKILL.md` —
don't try to reproduce this layout as markdown.

Call that tool's own required setup call first (e.g. a `read_me`/module-load
call), if it has one, before rendering either card. Follow its current
design-system rules (tokens, icon set, sizing limits) over this file where
they conflict — that system evolves independently of this skill.

**On both cards, escape `&`, `<`, `>`, `"` and `'` as HTML entities in every value you insert:**
a comment or author is a stranger's text and must show as text.

---

## Gate 1: the plan (step 4)

Fill in every `{{PLACEHOLDER}}`. One thread = one row in the list; the row
block repeats per live thread (the ones step 3 didn't drop as
already-resolved or already-answered-by-you — those don't appear on this
card at all, since there's nothing left to decide about them).

```html
<div style="background: var(--surface-2); border: 0.5px solid var(--border); border-radius: 12px; padding: 1.25rem;">
  <h2 class="sr-only">Review-response gate for PR #{{PR_NUMBER}}: plan for each thread and what happens on approval</h2>

  <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 16px;">
    <div style="display: flex; align-items: center; gap: 10px;">
      <i class="ti ti-git-pull-request" style="font-size: 22px; color: var(--text-accent);" aria-hidden="true"></i>
      <span style="font-weight: 500; font-size: 16px;">Ready to address review</span>
    </div>
    <span style="font-size: 12px; font-weight: 500; padding: 2px 10px; border-radius: var(--radius); background: var(--bg-accent); color: var(--text-accent);">#{{PR_NUMBER}}</span>
  </div>

  <!-- Facts row -->
  <div style="display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; margin-bottom: 14px;">
    <div style="background: var(--surface-1); border-radius: var(--radius); padding: 10px 12px;">
      <p style="font-size: 12px; color: var(--text-secondary); margin: 0 0 6px; display: flex; align-items: center; gap: 6px;"><i class="ti ti-git-branch" style="font-size: 17px;" aria-hidden="true"></i>Branch</p>
      <p style="font-size: 13px; margin: 0; font-family: var(--font-mono);">{{BRANCH}}</p>
    </div>
    <div style="background: var(--surface-1); border-radius: var(--radius); padding: 10px 12px;">
      <p style="font-size: 12px; color: var(--text-secondary); margin: 0 0 6px; display: flex; align-items: center; gap: 6px;"><i class="ti ti-message-circle" style="font-size: 17px;" aria-hidden="true"></i>Threads</p>
      <p style="font-size: 13px; margin: 0;">{{N_LIVE}} to address · {{N_LEFT_ALONE}} left as-is</p>
    </div>
  </div>

  <!-- One row per live thread. Badge color/label by classification:
       apply-as-is / apply-suggestion -> success "Fix"
       apply-modified                 -> accent  "Fix (adjusted)"
       decline-with-reason            -> warning "Decline"
       answer-only                    -> neutral "Answer" (no bg/text role — just
                                          var(--surface-2) bg, var(--border) border,
                                          var(--text-secondary) text; there's no
                                          "secondary" bg/text role in the token set)
       needs-user-input               -> danger  "Needs your input"
       For needs-user-input rows only, the reasoning block below the excerpt
       is required — situation, why it's a fork, your recommendation. Omit
       that block entirely for every other classification; the reply text
       (queued for Gate 2, written in step 8) covers those. -->
  <div style="margin-bottom: 14px; display: flex; flex-direction: column; gap: 8px;">
    <!-- repeat per thread -->
    <div style="background: var(--surface-1); border-radius: var(--radius); padding: 10px 12px;">
      <div style="display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-bottom: 6px;">
        <p style="font-size: 12px; color: var(--text-secondary); margin: 0; font-family: var(--font-mono);">{{THREAD_PATH}}:{{THREAD_LINE}} · {{THREAD_AUTHOR}}</p>
        <span style="font-size: 11px; font-weight: 500; padding: 2px 8px; border-radius: var(--radius); background: var(--bg-{{BADGE_TONE}}); color: var(--text-{{BADGE_TONE}}); white-space: nowrap;">{{BADGE_LABEL}}</span>
      </div>
      <p style="font-size: 13px; margin: 0 0 6px; color: var(--text-primary);">&ldquo;{{THREAD_EXCERPT}}&rdquo;</p>
      <!-- needs-user-input only -->
      <div style="border-top: 0.5px solid var(--border); margin-top: 8px; padding-top: 8px; font-size: 12px; color: var(--text-secondary); line-height: 1.6;">
        <strong style="color: var(--text-primary);">Why this is a fork:</strong> {{FORK_REASON}}<br/>
        <strong style="color: var(--text-primary);">Recommendation:</strong> {{RECOMMENDATION}}
      </div>
    </div>
  </div>

  <!-- On-approval preview -->
  <div style="background: var(--surface-1); border-radius: var(--radius); padding: 10px 12px; margin-bottom: 16px; font-size: 12px; color: var(--text-secondary); line-height: 1.6;">
    <i class="ti ti-arrow-right" style="font-size: 15px; vertical-align: -2px;" aria-hidden="true"></i>
    On approval: implement → verify — then Gate 2 before anything goes out.
  </div>

  <!-- Buttons: only when every thread already has a settled resolution (no
       needs-user-input left open). See "Buttons" below for the
       needs-user-input case. -->
  <div style="display: flex; gap: 8px; border-top: 0.5px solid var(--border); padding-top: 14px;">
    <button onclick="sendPrompt('Approved — implement and verify')" style="flex: 1; border: 2px solid var(--border-accent); font-weight: 500;">Approve and proceed ↗</button>
    <button onclick="sendPrompt('Hold on, I have changes before this goes out')" style="flex: 1;">Hold on ↗</button>
  </div>
</div>
```

### Buttons, and the needs-user-input case

`sendPrompt` sends its argument into this session as if the user typed it —
that click **is** the gate answer. The two messages above are deliberately
explicit and distinguishable, same reasoning as `feature-development`'s own
two buttons. Note the approve message here says "implement and verify," not
"push" or "ship" — that's not what this gate unlocks.

**Render no buttons at all when one or more threads are still
`needs-user-input`.** There's no single click that means anything coherent
in that state — "Approve" can't mean "also approve the thing I haven't
decided yet." Replace the button row with a plain line instead:

```html
<p style="font-size: 12px; color: var(--text-secondary); text-align: center; padding-top: 14px; border-top: 0.5px solid var(--border);">
  Answer the open question(s) above in chat to proceed.
</p>
```

The user's answer arrives as a normal chat message, not a click — treat it
exactly as you would any other answered question, then move on to step 5.

---

## Gate 2: the push (step 7)

This card shows what actually happened, not what was planned — commits,
verify result, and the **literal text** about to be posted to GitHub for
each thread. Fill in every `{{PLACEHOLDER}}`; the reply-row block repeats
once per thread being addressed this round (the ones with a settled
resolution from Gate 1 — a still-open `needs-user-input` thread can't have
reached implementation, so it can't appear here either).

```html
<div style="background: var(--surface-2); border: 0.5px solid var(--border); border-radius: 12px; padding: 1.25rem;">
  <h2 class="sr-only">Push gate for PR #{{PR_NUMBER}}: what was implemented, verify result, and the exact reply text about to post</h2>

  <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 16px;">
    <div style="display: flex; align-items: center; gap: 10px;">
      <i class="ti ti-upload" style="font-size: 22px; color: var(--text-accent);" aria-hidden="true"></i>
      <span style="font-weight: 500; font-size: 16px;">Ready to push</span>
    </div>
    <span style="font-size: 12px; font-weight: 500; padding: 2px 10px; border-radius: var(--radius); background: var(--bg-accent); color: var(--text-accent);">#{{PR_NUMBER}}</span>
  </div>

  <!-- Facts row -->
  <div style="display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; margin-bottom: 14px;">
    <div style="background: var(--surface-1); border-radius: var(--radius); padding: 10px 12px;">
      <p style="font-size: 12px; color: var(--text-secondary); margin: 0 0 6px; display: flex; align-items: center; gap: 6px;"><i class="ti ti-git-commit" style="font-size: 17px;" aria-hidden="true"></i>Commits</p>
      <p style="font-size: 13px; margin: 0;">{{N_COMMITS}} new</p>
    </div>
    <div style="background: var(--surface-1); border-radius: var(--radius); padding: 10px 12px;">
      <p style="font-size: 12px; color: var(--text-secondary); margin: 0 0 6px; display: flex; align-items: center; gap: 6px;"><i class="ti ti-checklist" style="font-size: 17px;" aria-hidden="true"></i>Verify</p>
      <!-- color/icon: var(--text-success)+ti-check if passed, var(--text-danger)+ti-x if failed, var(--text-warning)+ti-alert-triangle if skipped -->
      <p style="font-size: 13px; margin: 0; color: var(--text-success);"><i class="ti ti-check" style="font-size:15px; vertical-align:-2px;" aria-hidden="true"></i> {{VERIFY_RESULT}}</p>
    </div>
  </div>

  <!-- Commit list -->
  <div style="background: var(--surface-1); border-radius: var(--radius); padding: 10px 12px; margin-bottom: 14px; font-family: var(--font-mono); font-size: 12px; color: var(--text-primary); line-height: 1.8;">
    <!-- repeat per commit -->
    {{COMMIT_SUBJECT}}
  </div>

  <!-- Eval report (step 6), as it will go into the PR body. Omit this block when no eval gate ran. -->
  <div style="background: var(--surface-1); border-radius: var(--radius); padding: 10px 12px; margin-bottom: 14px;">
    <p style="font-size: 12px; color: var(--text-secondary); margin: 0 0 6px; display: flex; align-items: center; gap: 6px;"><i class="ti ti-chart-bar" style="font-size: 17px;" aria-hidden="true"></i>Eval report · replaces the PR body's eval section</p>
    <div style="font-size: 12px; color: var(--text-primary); line-height: 1.6; white-space: pre-wrap;">{{EVAL_REPORT}}</div>
  </div>

  <!-- One block per addressed thread: original comment (muted), then the
       exact reply queued for it, then whether it resolves. -->
  <div style="margin-bottom: 14px; display: flex; flex-direction: column; gap: 8px;">
    <!-- repeat per thread -->
    <div style="background: var(--surface-1); border-radius: var(--radius); padding: 10px 12px;">
      <div style="display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-bottom: 6px;">
        <p style="font-size: 12px; color: var(--text-secondary); margin: 0; font-family: var(--font-mono);">{{THREAD_PATH}}:{{THREAD_LINE}} · {{THREAD_AUTHOR}}</p>
        <span style="font-size: 11px; font-weight: 500; padding: 2px 8px; border-radius: var(--radius); background: var(--bg-{{RESOLVE_TONE}}); color: var(--text-{{RESOLVE_TONE}}); white-space: nowrap;">{{RESOLVE_LABEL}}</span>
        <!-- RESOLVE_LABEL: "Reply + resolve" (success tone) when settled, "Reply, left open" (warning tone) for a decline the reviewer might contest. Only success/warning/danger/accent/pro are real bg/text roles — don't invent a "secondary" one. -->
      </div>
      <p style="font-size: 12px; margin: 0 0 6px; color: var(--text-muted);">&ldquo;{{THREAD_EXCERPT}}&rdquo;</p>
      <div style="border-top: 0.5px solid var(--border); margin-top: 6px; padding-top: 6px; font-size: 13px; color: var(--text-primary); line-height: 1.5;">
        {{REPLY_TEXT}}
      </div>
    </div>
  </div>

  <!-- Re-request target -->
  <div style="background: var(--surface-1); border-radius: var(--radius); padding: 10px 12px; margin-bottom: 8px; font-size: 12px; color: var(--text-secondary); line-height: 1.6;">
    <i class="ti ti-user-check" style="font-size: 15px; vertical-align: -2px;" aria-hidden="true"></i>
    Re-request review from <strong style="color: var(--text-primary);">{{REVIEWERS}}</strong> {{WHEN: "once CI is green", or with no CI "right after the push. This repo has no CI; only the local verify checked it"}}.
  </div>

  <!-- Stacked PRs (step 11). Omit this block when none are stacked on this one. -->
  <div style="background: var(--surface-1); border-radius: var(--radius); padding: 10px 12px; margin-bottom: 16px; font-size: 12px; color: var(--text-secondary); line-height: 1.6;">
    <i class="ti ti-stack-2" style="font-size: 15px; vertical-align: -2px;" aria-hidden="true"></i>
    Then bring stacked <strong style="color: var(--text-primary);">{{STACKED_PRS}}</strong> up to date via <code>unblock-pr</code>.
  </div>

  <div style="display: flex; gap: 8px; border-top: 0.5px solid var(--border); padding-top: 14px;">
    <button onclick="sendPrompt('Approved — push this and address the reviewer')" style="flex: 1; border: 2px solid var(--border-accent); font-weight: 500;">Approve and push ↗</button>
    <button onclick="sendPrompt('Hold on, let me look at this first')" style="flex: 1;">Hold on ↗</button>
  </div>
</div>
```

### Notes specific to this gate

- **If verify failed or was skipped, say so on the card in the same visual
  slot** (red/warning tone, `ti-x`/`ti-alert-triangle`) rather than omitting
  the row — a skipped verify reaching this gate is itself something the user
  should see before approving a push, not a detail buried in prose above the
  card.
- **A thread whose classification was `decline-with-reason` still gets a
  reply row here** — the reply text is the decline reasoning. Use the
  warning-tone "Reply, left open" for one the reviewer might reasonably
  push back on, so the user can tell at a glance which replies are settled
  and which might start a back-and-forth.
- The re-request line says "once CI is green" because that's still true even
  after this approval — step 8's CI gate sits between this click and the
  actual reply/resolve/re-request calls. In a repo with no CI nothing sits
  there, so use the other wording, in the warning tone.

### Buttons

Same `sendPrompt` mechanics as Gate 1. Unlike Gate 1, this gate should
always have every thread settled by the time it renders — implementation
only runs on threads Gate 1 already resolved — so the buttons are always
present here; there's no needs-user-input case to omit them for.

## Title and loading message

Whatever the widget tool asks for a title/identifier, name it after the PR
and the gate (e.g. `gate_pr_{{PR_NUMBER}}_plan` and `gate_pr_{{PR_NUMBER}}_push`),
not a generic name — this renders once per gate per run, and the two need to
stay distinguishable if both show up in the same session.
