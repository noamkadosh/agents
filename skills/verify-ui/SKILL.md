---
name: verify-ui
description: Prove a user-facing UI change actually works before calling it done — design fidelity, all four states, keyboard and screen-reader paths, build targets, and evidence. Use after building or changing any screen, component, or interaction.
---

# Verify UI

"It renders" is not "it works". A UI change is done when its states, its keyboard path,
and its target environments have been checked — not when the happy path appears on screen.

Run this before reporting a user-facing change complete. Skip a section only when it
genuinely does not apply, and say which one you skipped and why.

## 1. Find the design source of truth first

Before checking anything, establish what "correct" looks like. In order:

1. A prototype, Figma file, or design system doc the project names as authoritative.
2. The project's own design tokens / component library.
3. **The nearest existing screen.** When nothing is written down, a sibling screen is the
   spec — match its density, spacing, typography, and interaction states.

Use the design system's values, not arbitrary ones. When existing code diverges from the
design system, that is a code bug: flag it and propose a fix rather than copying the
divergence forward or editing the design system to match.

## 1b. Verify at the highest rung the change actually reaches

*Where* you verify decides what the pass can prove. Take the highest rung that
is genuinely available, and **say which rung you used**:

1. **The real screen in the running app.** The only rung that exercises the data
   path — providers, query layer, mocks, routing, the shape the API actually
   returns. Use it whenever the change is reachable in a screen.
2. **Storybook or an isolated harness.** Correct — not a fallback — when the
   component is not wired into a screen yet, which is the normal state of a
   component landing ahead of the screen that will host it. It proves rendering,
   states, and interaction. It cannot prove the data path.
3. **Unit or E2E output alone.** Only when neither of the above can run, and it
   is a stated gap, not a pass.

**At rung 2, confirm the harness's own mocks actually loaded before reading
anything into what you see.** An unmocked story and a broken component render
identically: both are empty. In one run the pie panel was
verified in Storybook — the right rung, since no dashboard hosted it yet — but
the pass noticed a missing `mockServiceWorker.js`, checked the console, and
proceeded anyway. The user then opened the app and found *every* pie chart
showing "No data for this range". Fetch the worker URL, or assert one known
fixture value is on screen; a screenshot of an empty chart is not evidence.

**Name the rung's blind spot in the evidence.** "Verified in Storybook; the data
path is unverified because no screen mounts this panel yet" is a complete report.
"Verified" is not.

## 2. Check all four states

Agents build the success path and stop. Walk each state deliberately:

- **Loading** — is there a skeleton or spinner, or does layout jump when data lands?
- **Empty** — zero results, first-run, nothing configured. Does it explain what to do next?
- **Error** — request failed, permission denied, validation rejected. Is the message actionable?
- **Success** — including the long-content case: overflow, wrapping, truncation, many rows.

Trigger them for real where you can (throttle, force a 500, clear the data) rather than
reasoning about the code.

## 3. Keyboard and screen reader

Check the things that are **not** accessible by default. Standard semantic HTML mostly is;
these are not:

- Custom widgets built from `div`/`span` — role, name, state, and keyboard operability.
- Drag-and-drop, reordering, resizable grids — needs a non-pointer path to the same outcome.
- Maps and charts — a text or tabular equivalent of the information conveyed visually.
- Modals, popovers, menus — focus moves in, is trapped, and returns to the trigger on close.
- Icon-only controls — accessible name present.
- Focus visibility on every interactive element, and a sane tab order.

Verify by tabbing through the change yourself and reading the accessibility tree, not by
asserting that ARIA attributes are present.

## 4. Target environments

Check the axes the project actually ships on:

- Responsive breakpoints — at minimum the narrowest supported width.
- Color scheme — light and dark, if both are supported.
- **Second build target** — if the project has one (static export, native wrapper,
  embedded widget, email client), confirm the change does not depend on something that
  target lacks. Server-only features in a shared screen break the static build.

## 5. Produce evidence

Do not ask the user to check manually. Anything a tool you have can do (click, hover,
Tab, resize, switch theme) you do, and report the result. Verify, then show:

- A screenshot for visual changes.
- Console and network output for errors — an empty console is part of the proof.
- The specific state you exercised, not "should work".

**Screenshots are the most expensive evidence you produce, and they never leave
context.** A full-size browser screenshot lands as ~80KB of base64 and is
re-read on every subsequent turn of that session — in one run, 23 browser calls put 353KB into the parent, **52% of all its
tool-result bytes**. So pass `scale` (0.4–0.5 reads fine for layout, spacing and
state) and take one screenshot per state rather than one per interaction step.
The exception is judging a colour, a contrast ratio or a hover tint —
downscaling is exactly wrong there, and that call is worth the full-size image.

**That advice did not hold on its own — so pick the tool by the claim, not by
habit.** A later run went the wrong way: 25
screenshots, **1.38MB — 71% of every tool-result byte in the parent**, up from
52%. The rule that would have caught it:

- **Structural claims** — is the heading there, does the control render in the
  right slot, what is the accessible name, what is the computed value — go to
  `read_page` or `javascript_tool`. They answer in bytes, and `read_page` hands
  back refs you can act on. That same run made 29 `javascript_tool` calls, and
  they settled most of these already.
- **Visual claims** — colour, contrast, spacing, a hover tint, "does this look
  like the prototype" — need the image. That run's hover bug was a real defect
  (design tokens serving CSS `lab()` strings that zrender cannot parse) that no
  accessibility tree would have shown.

One screenshot per state you are *claiming something visual about*. Navigating,
clicking and waiting are not states.

## Output — the human checklist

Automated checks cover logic; humans catch UX and visual regressions. For anything you
could not exercise yourself, hand over a short checklist of `Do` / `Expect` pairs:

```markdown
1. Do: Submit the form with an empty email field
   Expect: Inline validation message below the field; submit stays disabled
2. Do: Tab from the last row into the pagination control
   Expect: Focus ring visible; Enter advances the page
```

Group by feature area, cover happy path and error scenarios, and be specific enough to
follow without reading the code.
