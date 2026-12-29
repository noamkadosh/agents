# The local planner

Read this at step 4, and after a compaction. The user answers and approves in a local page. A plan
is read and written only through the `planner` command, never as a file. Formats and commands are
in the planner's own README, and `planner validate` is the authority on a plan.

## Is it there?

```bash
command -v planner && curl -fsS "$(planner url)" >/dev/null
```

Both succeed: use it. Either fails: **chat fallback**, at the end. Say once which one you use.

## When a command fails

It exits 1 (2 for a `--root` or `PLANNER_ROOT` refusal), and the message says which it is:

- **`may have been changed`**: a write failed or got no answer. After any `systemctl` command it
  names, check `planner show` and `planner signal`; run it again only if it isn't stored.
- Else **not running**, **did not answer** or **older than this command**: give the user the
  `systemctl --user` command it names, end the turn, and run yours again afterwards.
- **`<plan-id>: …`**: the planner refused, and nothing was stored. Fix what it names.

## Setup, once per plan

- **`<plan-id>`**: the kebab-case name of the work (`add-search-page`), also the spec folder's name.
- **Already there?** `planner show <plan-id>`. If it prints a plan and this item's run isn't over,
  continue from its `stage`, `round` and `history` instead of starting at round 1. `no plan` means
  start fresh.
- **The plan** (JSON): `schema: "local-plan.v1"`, `id`, `title` (the short description alone: the
  planner composes the session title around it), `item` (the issue number or tracker key; left out
  with none), `summary`, `repo`
  (the absolute **worktree** path), `branch` (`git branch --show-current`; the push guard matches
  on it, so republish if it is renamed), `stage: "grilling"`, `round: 1`, `questions`,
  `history: []`, `targets` and `checks` (`[]` until known, so the page shows the run's steps), and
  `session_link`. A plan with `parts` differs (`parts.md`). **Never write `gate`:** it turns the plan into one that waits for a second
  approval.
- **`session_link`**: the `link` that `get_session` returns for `self`, `claude://` or `https://`
  only. Set it in the first write, and again when another session takes the plan over. Without the
  tool or the link leave it out. If `planner write` refuses the field, write the plan without it.
- **Publish every version with `planner write <plan-id>`, the JSON on stdin**, never the Write
  tool. On a non-zero exit, read the message (above). A second output
  line, `not acted on yet: …`, names clicks and follow-up choices that wait for you: act on them
  next. A `session title: …` line is the title to set, after the project name (SKILL.md, "Show the
  status"). Use a heredoc
  (`planner write <plan-id> <<'EOF' … EOF`). To change a field of the stored plan:
  `plan=$(planner show <plan-id>) && jq '.stage="fixing"' <<<"$plan" | planner write <plan-id>`.
  The `&&` stops a failed `show` from reaching `write`.
- **Open it once** with `planner url <plan-id>` in the **built-in browser**, never the external
  Chrome. The page refreshes itself.
- **Give the user `planner link <plan-id>`**, not `planner url`, which only this machine can open.

## The round loop

1. Publish the round: `questions` for the whole frontier (every decision whose prerequisites are
   settled), each with a recommendation and its rationale. Then end the turn. The `planner-wake`
   plugin wakes the session on **Ready**, or the user sends a message. Never poll, sleep or
   schedule a wakeup.
2. On waking, set `planner_wakes: true` in the handoff if a `Planner:` message woke you. Run
   `planner answers <plan-id>` (`null`: none for this round). An answer is `answered`, `other` (free text) or
   `skipped`; partial sets are valid. **Read the top-level `notes` too, in every round:** it is the page's
   "Anything else for this round" box.
3. Move what was settled into `history` (`{ round, question, answer }`), and a non-empty note as
   its own entry with the question `Anything else for this round`. Act on the note like an answer.
   If you can't use an answer, set `rejection: { question, reason }`, which reopens the round.
4. Recompute the frontier. Publish `round + 1`, or write the spec when nothing is left to decide.

Question kinds: `single`, `multi` (the recommendation is a list), `text` (suggested text) and
`diagram` (a starting `diagram`; the answer's is the user's edit), used only where the shape of
something is the decision. Every choice question also offers "Something else". `short` (at most
40 characters) names a question in the sidebar.

A diagram (a question's `diagram`, the plan's `flow`) is exactly `{ direction, nodes, edges }`:
`direction` is one of `LR`, `RL`, `TB`, `BT`; nodes are `{ id, label, shape? }` (`id` a letter then
letters, digits or `_`; `shape` is `step`, `round` or `decision`); edges are
`{ id, source, target, label? }` between two different nodes. Mermaid-style `{ from, to }` edges
fail validation.

**Word each question so "yes" accepts your recommended answer.**

### Make every question answerable cold

The user has seen none of the research. Each question carries, in plain words:

1. **Background**: what this part of the system is and does, as to a smart person new to the
   project. Define each term the first time.
2. **What is true now**, concretely: the actual value and where it lives.
3. **Why it is a fork**: what each option costs and what it blocks.
4. **The question in one sentence**, then the `options`, each with an `explanation`.
5. **Your recommendation and why** (`recommendation`, `rationale`).

The first two go in `context`. Keep a question to about eight lines, trimming background first and
never the recommendation. One that won't fit is two questions, or doesn't change the plan. Each
stands alone: never "same as Q2".

Bad: *"Should the list envelope be `results` or `data`?"*

Good: *"What name wraps list responses? Every API reply wraps its payload in an outer box (the
"envelope") so the app knows where to look. Our mock server labels the box `results`; the real API
docs say `data`. If we pick wrong, every table screen shows empty until someone notices. A: `data`,
matching the real API. B: `results`, matching what exists today. Recommend A: the mock exists to
imitate the API, and the mock is the one that is wrong."*

**The plan's `summary` is the briefing.** Round 1: what this item builds, in three or four
sentences an outsider could repeat back. From round 2: what the code and docs provide today, and
where that differs from the item. Ask only questions whose answers change the plan.

## Spec review

Set `stage: "review"`, `change` (`.scratch/<name>`, inside `repo`), optionally `flow`, and from the
spec's Production verification:

- **`targets`** (a list of names, `[]` for none), and `target_environment` when the docs give one.
- **`checks`**: `[{ "name": … }]`, each name saying what to look at and what a pass looks like, in
  200 characters. The worktree can be gone when they run, so the plan is where they live.

After the approval the planner refuses to drop targets or checks, and after the merge to shorten
them. It doesn't guard `target_environment`: keep it in every write.

**Every publish in this stage is the same three steps:**

1. Append to `versions` (`{ "version": 1, "summary": "First draft from round 2" }`) with the next
   number. Never publish a number twice.
2. `planner write <plan-id>`.
3. Save what the user is about to read, then end the turn:
   `rm -rf "$RUN_DIR/review-v<version>" && cp -r .scratch/<name> "$RUN_DIR/review-v<version>"`

`planner signal <plan-id>` prints the click, with a growing `seq`, a `kind` and `acted_on`:

- **`changes`**: read its `note`, and the user's edited diagrams with `planner diagrams <plan-id>`.
  Fold both into the spec and `flow`, and publish the next version.
- **`approve`**: SKILL.md step 4, "On Approve". `diff -r "$RUN_DIR/review-v<version>"
  .scratch/<name>` shows what moved on a mismatch.

A chat "approved" doesn't replace the click while the planner is up: the push guard asks the
planner whether it was clicked. Ask for the click.

## The run

| Stage | When |
|---|---|
| `building` | slices are being built |
| `reviewing`, `fixing` | the local review, and its fixes |
| `publishing` | live check done; push, PR, CI |
| `pr-review`, `pr-fixing` | the PR loop |
| `ready` | waiting for the user's approval (the page says Approve) or merge (Merge). `merged`, `deployed` and `closed` are the planner's own: never write them |
| `checking`, then `done` or `check-failed` | the production checks |
| `blocked` | stopped, with `blocked: { reason, question, from }` |

Write each stage as it starts, with `planner write`, and **always write the plan after acting on a
click**, or the page keeps saying it is your turn. Fill these as the facts exist:

- `rounds`: one `{ kind: "build" | "pr", round, summary?, findings }` per review, numbered 1, 2, …
  within each kind, at most 40 in all. A finding is `{ severity, title, blocks, state, source? }`,
  `state` being `open`, `fixed` or `noted`. Update the states as they are fixed.
- From `publishing` on:
  - `pull_request`: `{ title, body?, base?, files?, additions?, deletions?, ci? }`, the body at most
    60000 characters, the three counts numbers, `ci` being
    `{ state: "running" | "passed" | "failed", detail? }`.
  - `test_plan`: `{ kind: "ui", url, steps: [{ do, expect }] }`,
    `{ kind: "api", requests: [{ method, path, status, payload?, body? }] }` (`status` a number,
    `payload` and `body` text) or `{ kind: "none", note }`.
  - `verify`: `{ result, summary, commands: [{ command, result, duration, detail? }], failure? }`,
    each `result` being `passed`, `failed` or `skipped`, `duration` text (`"42s"`). A failed one
    needs `failure`.
- `pr` (`{ repo: "owner/name", number }`), the moment the PR exists.
- `auto_merge: true`, with `ready` once `pr-loop auto-merge` exited 0: the page then asks for an
  approval instead of a merge. If `planner write` refuses the field, write the plan without it.
- `followups`, at step 9, and `failure` with `check-failed`:
  `{ issue?: { number, url }, suggestion? }`.

A **Stop** click, an **Abandon** click, or either said in chat: where the PR is open and auto-merge
may be on, first run `as-agent author gh pr merge <n> --disable-auto`, or GitHub can still merge it.

- **Stop**: finish or drop the step you are on, leave the branch at a commit, and set `blocked` with
  `from`, a reason and a question, without `auto_merge`.
- **Abandon** ends the plan for good: stop all work, write nothing more to it, set the handoff's
  `next_leg: abandoned`, and tell the user an open PR stays open. Follow-ups they chose to file are
  still filed, and recorded with `planner filed`.

## Chat fallback

Same rounds in chat, in `grilling`'s format: numbered questions with the five parts above, the
whole frontier at once, then wait. For review, present the spec's problem, solution, user stories,
tickets and production checks as prose, say what the approval covers, and ask once. Record the
user's words in the handoff's `approval`; that stands in for the click, and there is no digest to
check. Everything the plan would hold goes in the handoff, and progress goes in chat. Write no plan.

Where `planner` is installed but not answering, the push guard refuses your push and PR. Before
`publishing`, ask the user to start it (`systemctl --user start planner`) and wait. A plan published
before it went down still needs its click.
