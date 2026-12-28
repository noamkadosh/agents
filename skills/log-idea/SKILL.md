---
name: log-idea
description: 'Park an idea on the tracker, ungrilled, as a needs-grilling item to plan later. Use when the user wants to capture something without working on it now: "log this", "park that idea", "add it to the backlog", "remind me to do X", "file an issue for that", often mid-way through unrelated work. Not for planning or building it (feature-development) or for evaluating someone else''s report (/triage).'
---

# Log idea

Capture an idea in the tracker in under a minute, with enough context that the grilling
later starts warm. This is a **parking** step: no interview, no spec, no design. Grilling
happens when the user picks it up, inside `feature-development`.

## 1. Resolve the tracker

Read the project's `AGENTS.md` "Agent skills" section and the docs it points at for the
tracker's create, search and label operations, and the label string for the
`needs-grilling` role.

**With no tracker configured**, the idea still gets written down: draft it (step 2), give
the user the full title and body in chat to keep, and say it was not filed because the repo
has no tracker. Suggest `/init-github-project` (`/setup-matt-pocock-skills` for a tracker
other than GitHub), and skip steps 3-5. Don't guess a tracker.

## 2. Draft the item from what is already in context

- **Title**: a short imperative naming the outcome ("Pin Uptime Kuma's resolver"), in
  the repo's glossary terms.
- **Body**: the repo's idea template (`.github/ISSUE_TEMPLATE/idea.md` on GitHub) when it has
  one, without its front matter and comments; otherwise these sections:
  - **Idea**: what the user wants, in their words, tightened. Settle nothing.
  - **Why it came up**: the problem or moment that prompted it.
  - **Open questions**: what the user left undecided, as questions. Leave the section out when
    there are none.
  - **Context**: pointers, not copies: files and symbols, PRs, issues, ADRs, the session
    it surfaced in. These are what make the later grilling cheap.

Ask the user one question only when you cannot tell what the idea is. Everything else is
a decision for grilling.

## 3. Check for a duplicate

Search open items by domain concept, not just the title's wording. A match → show it and
ask whether to comment the new context onto it instead of filing a second item.

## 4. File it

Create the item with the `needs-grilling` label. Report its number and link in one line.

**A missing label never blocks filing.** If the tracker has no such label, file the item
without it, say so, and give the command that creates and applies it.

## 5. Ask what's next

End on one question: start on it now with `feature-development` (grill, spec, build), or
leave it parked. Either answer is normal; parking is what this skill is for.
