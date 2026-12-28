---
name: coding-discipline
description: Keep non-trivial code work simple, surgical, and verifiable. Use before coding, refactoring, bug fixes, test writing, or review.
---

# Coding Discipline

For non-trivial code work: coding, refactoring, bug fixes, test writing, and review.
For obvious one-line changes, apply judgment and keep moving.

Adapted from Andrej Karpathy-inspired guidance on common LLM coding pitfalls.

**Project instructions outrank this skill.** Where a repo's `AGENTS.md`/`CLAUDE.md`, a
ticket, or an ADR already settles something this skill would have you decide, that decision
is made — follow it and don't re-open it.

## Method

### 1. Think before coding

Bias toward caution over speed.

- State your assumptions. Where one is uncertain, ask.
- When the request has more than one reading, present them instead of picking silently.
- When something is unclear, stop, name what is confusing, and ask.
- Surface the tradeoffs. When a simpler approach exists, say so and push back.

### 2. Prefer the simplest sufficient solution

Choose the smallest design that satisfies the current request.

- Build only what was asked for.
- Keep single-use logic local.
- Add abstractions only when the current code needs them in more than one place.
- Add configurability only when the spec or an existing pattern requires it.
- Handle the errors that can happen, and write no handling for impossible scenarios.
- Match the project's current style even when a different style is personally preferable.

Senior-engineer check: if the solution feels clever, generalized, or framework-like
for a narrow request, simplify it. If 200 lines could be 50, rewrite it.

When the request itself points at the wrong layer — caching in a transport that sits under
a query library, retry logic beside a framework that owns retries — say so and name the
right layer. Building it as asked is the expensive kind of compliance.

### 3. Make surgical changes

Every changed line should trace to the user request, the spec, or cleanup caused by
this change.

- Preserve unrelated code, formatting, and names.
- Clean up imports, variables, tests, and helpers made unused by this change.
- Report unrelated dead code or design issues instead of folding them into the diff.
- Keep refactors inside the requested scope unless the refactor is required to make
  the change correct.
- Do not create new documentation, notes, or rule files as a side effect. Write them
  when asked, not because the change felt worth memorializing. The one exception is a one-liner
  under `knowledge-routing`, named in the report.

A behaviour change nobody asked for is still a behaviour change when it rides along in a
larger diff. If it belongs, say it out loud; if it doesn't, leave it.

**Edit whole symbols through Serena** when it is connected and the change is a function,
method or type: `replace_symbol_body`, `insert_after_symbol`, `rename_symbol`. A rename there
updates every reference; a text edit reaches only the lines you matched. Line-level tweaks
inside a body stay with `Edit`.

### 4. Comment what the code cannot say

Most comments an LLM writes restate the code and should not exist. A comment earns its
place when it carries what the artifact cannot. Four things qualify:

- **Why** — the rationale, and the alternative that was rejected.
- **An invariant that isn't locally visible** — "callers hold the lock", "sorted by the
  query, not re-sorted here".
- **An external constraint** — a workaround that names what it works around, a vendor
  quirk, a spec oddity. Otherwise it reads as a bug and gets "fixed".
- **A deliberate deviation** — this looks wrong and isn't.

Nothing else. No restating the line beneath it, no narrating the diff (`// added retry
logic`, `// now handles null`), no labelling structure (`// loop over users`), no
restating a signature (`@param userId The user ID`), no explaining the language.

- **Test derivability, not obviousness.** "Is this obvious?" needs a model of the reader
  you don't have. "Could someone holding only this file recover this?" is mechanical, and
  it is the question that predicts value.
- **Prefer an encoding over a comment.** A type that rejects the wrong value, a lint rule
  with a message, a helper left unexported — none of these can go stale, be skipped, or be
  argued with. Prose is for what the tooling cannot absorb.
- **Name the dependency, so the comment is falsifiable.** "The gateway drops the connection
  at 6s" is greppable when that changes; "handles the timeout edge case" will outlive its
  truth silently.
- **Match the file's density.** A file with no comments is a signal, not an omission to
  correct. Never comment code you weren't otherwise changing.

**Migrate on touch.** When a file you are already changing breaks these rules, bring it in
line: strip the comments that restate the code, narrate a past diff or label obvious structure.
Keep the ones carrying a *why*, an invariant or a named workaround, and leave JSDoc/TSDoc on
exports alone. Put the migration in its own commit so the functional diff stays reviewable. Files you are not
otherwise touching stay untouched.

**JSDoc/TSDoc is a different beast — exempt it from both checks below.** A `/** */`
block documenting an exported function, type, or component is API documentation, not
an inline clarification: it legitimately runs longer and denser than the thresholds
here, because its job is describing params, return shape, and usage for a consumer who
never sees the implementation. Count it separately, or not at all, rather than letting
it inflate a file's density number or trip the length check.

**Check density mechanically on the diff, not just by eye.** Outside JSDoc, up to 15%
of added lines being comments is fine — 2% is fine, zero is fine. Past 15% is the
prompt to re-apply the four-thing test above line by line, not an automatic defect,
since a config file or a gnarly workaround can earn it honestly. Count the ratio, not
the raw number: a five-line diff with one comment trips a naive threshold trivially.

```bash
git diff <base>...HEAD -- '*.ts' '*.tsx' | rg '^\+' | rg -v '^\+\+\+' \
  | rg -c '^\+\s*(//|\*(?!/))'
```

against the same diff's total added lines. The pattern catches `//` and JSDoc body
lines (`*`) but not `/**`/`*/` delimiters or the export signature itself — close
enough for a ratio check; don't over-invest in the regex.

**A touched file whose own comment density (not just the diff's) tops 50% is a
different tier — a hard stop, not a look-closer prompt.** Run the same ratio against
the whole file's current line count, JSDoc excluded. Above 15% is worth a closer read;
above 50% means comments now outweigh code as the file's content, which is worth
blocking on in review rather than filing as a nit.

**Judge a single non-JSDoc comment's length by words, not lines.** Line count alone is
a bad signal — a comment wrapped for formatting reads as many lines while saying
little, and a dense one-liner can pack a paragraph's worth of claims into a single
line. A comment past roughly 60 words is the prompt to check it's still earning its
place, and past ~3 lines is worth a glance for the same reason — but neither is an
automatic defect: a precise comment that uses its length to stay unambiguous, rather
than to restate or hedge, has earned it. Prefer linking out (an ADR, a README, the
ticket) only when the comment is padding, not when it's precision.

The asymmetry worth naming: a stale comment costs more than a missing one, and the cost
rises with every agent that reads it. A human hitting a comment that contradicts the code
discounts the comment; an agent weights it heavily, may follow it as an instruction, and
writes its next file at whatever density it just read. Comment volume is a style lever on
everything written after it.

### 5. Fail loudly, not silently

A wrong value that flows onward costs more than a crash at the boundary.

- No fallback values for required configuration. Read it, assert it, throw at startup
  with the variable's name in the message.
- No empty catch blocks and no catch that swallows into a default. Handle it or let it
  propagate.
- Prefer an explicit error over a plausible-looking default when input is missing or
  malformed.

```ts
// WRONG — the app boots and misbehaves in an environment nobody notices for a week
const apiUrl = process.env.API_URL || "http://localhost:3000";

// CORRECT — fails at startup, names the cause
const API_URL = process.env.API_URL;
if (!API_URL) throw new Error("API_URL is not defined");
```

The trap worth naming: when you add a guard, check what an invalid value does to it. A
timeout that silently becomes *no timeout* on a malformed input has reintroduced the exact
bug it was added to fix, and every happy-path test still passes.

### 6. Define verifiable success

Translate the task into observable checks before you start, and loop until they pass.

- Bug fix → reproduce the failure first, fix the root cause, rerun the failing check.
- Validation change → cover invalid and valid inputs, then run the relevant tests.
- Refactor → verify behavior before and after through existing tests or equivalent checks.
- UI change → verify loading, empty, error, and success states when applicable.

For multi-step work, use a compact plan:

```text
1. <step> → verify: <check>
2. <step> → verify: <check>
3. <step> → verify: <check>
```

A suite that passes proves less than you think. When a check matters, break the fix
deliberately and confirm the check fails — a test that cannot fail is measuring nothing.

## Pick a scripting language

**Match the surrounding repo first.** An established language that fits wins over everything
below. Otherwise pick by what the code is and how long it lives:

1. **Shell**: command composition, chaining `git`, `nix`, `gh`, `kubectl` and the data tools
   (`jq`, `yq`, `sd`, `rg`). Leave it once you need data structures, real error handling, or
   more than about 15 lines.
2. **Python**: throwaway scripts that are never committed. The stdlib covers most of them
   without a dependency.
3. **Rust**: the default for anything committed or reused outside the frontend (CLIs, services,
   tools). The compiler and memory safety are the point.
4. **TypeScript**: frontend, Node-adjacent code, and small committed scripts that don't earn a
   Rust crate. `node file.ts` runs it directly.
5. **Nix** for Nix; **Lua** where the config is Lua (Neovim, WezTerm).
6. **Go**: a fallback, or where the ecosystem expects it (k8s and infra tooling).

## Review checklist

Before handing off, confirm:

- The solution is the simplest sufficient implementation, at the right layer.
- The diff is surgical: every changed line belongs to the request.
- Nothing fails silently: no config fallbacks, no swallowed errors, no guard that
  degrades to the original bug on bad input.
- Comments carry only what the code cannot: no restatement, nothing that will drift
  unnoticed, and nothing the tooling could have enforced instead.
- Comment density on the diff stays at or under ~15% of added lines (JSDoc/TSDoc
  excluded — lower or zero is fine), no single non-JSDoc comment runs past ~60 words
  without earning it on precision, and no touched file's own density tops 50%.
- Verification is concrete: tests, typecheck, lint, build, manual check, or a clear
  reason why a check is unavailable.

Key rule: prefer a small, verified change over a broad, speculative improvement.
