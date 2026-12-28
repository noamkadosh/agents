# planner-wake

Wakes a Claude Code session when you click **Ready**, **Approve**, **Approve and publish**,
**Request changes**, **Stop** or **Abandon**, or choose what happens to a follow-up, in the local planner, so you don't have to type
"done". It also wakes it when the change is merged or deployed and the planner has something for the session to do, when a part of a main plan moves, and when a part's open
PR needs its branch brought up to date.

- A session watches only the plans it claims: running `planner write` or `planner url` on it,
  not `planner link`. The id may be a shell variable: it is also read from what `planner`
  printed. Clicks from before the claim are ignored, and a session that never claimed a plan is
  never woken for it.
- A claim covers one phase: planning (`grilling`, `review`), building (`approved`, and every
  run state from `building` to `done` and `blocked`), or one gate round. Once another session claims the next phase, the earlier one stays quiet. A
  click in a phase no session claimed wakes every session watching the plan. Two sessions
  that claimed the same phase both wake, also when an old-path run's **Stop** returns its plan to
  `review`: the next **Approve** wakes the session that planned and the one that was building.
- Once a session has answered a click, no session is woken for it later, such as an old one
  you reopen. A closed session keeps its claim, so if the plugin misses a phase change, a
  click in a phase the closed session claimed wakes nobody until you reopen it.
- The planner writes `merged` and `deployed` signals itself, from GitHub, a deploy report or a
  click. They are delivered like a click, to the session that holds the building phase. Such a
  wake waits while an earlier click is unanswered. A click taken back can leave a `withdrawn`
  signal, which wakes nobody.
- A main plan's session gets a `parts` signal when a part is ready, merged, deployed,
  done, blocked, closed or abandoned, or fails its production check. The message names the main
  plan and each part with what happened (a finished part that waits for the PR below it is said to
  ask for nothing yet), and asks for `planner parts <plan>` and then a
  `planner write` of the main plan, which marks those events as taken. Only a session that claimed
  the main plan is woken: a part's session claims its own part plan, and `planner parts` claims
  nothing. It is delivered whatever stage the main plan has reached since.
- A part's session gets an `update` signal while its PR is `ready` and conflicts with its base,
  the part it is stacked on has a new head or was merged, or another part of the item was merged.
  The message names the part plan, its place, the main plan and each reason, and asks for the branch
  to be brought up to date, checked and pushed, its review carried over (`pr-loop carry` from the
  head last reviewed; a new review when that is refused, or can't tell without a reviewer App) and auto-merge switched on (`pr-loop auto-merge`, not while it is still stacked). When the user approved a change to the part (spec, branch, target, check or `target_environment`), it asks instead
  to switch auto-merge off, take the change over and build from it. Only the session that claimed the part plan is woken. It is dropped once the plan has
  left `ready`.
- While a session holding that phase runs, the plugin sends the planner a sign of life every 30
  seconds for each `ready` plan, so the page can say a check waits for a closed session.
- Claims are stored per session, so they survive a restart and a `/clear`. A session that
  isn't running can't be woken; a click made meanwhile wakes it when you reopen it.
- Every 2 seconds it asks the planner server on this machine, in one request
  (`GET /api/agent/wake`), where each watched plan stands. The server is
  at `127.0.0.1:$PLANNER_PORT`, default 4791, as for `planner`. When it is down, older than the
  plugin, slower than 5 seconds or answers something else, the plans are unknown: nothing is
  sent, forgotten or counted as click 0, and a click made meanwhile is delivered once when it
  answers again. A claim made meanwhile counts the clicks made before it. The outage is logged
  once. One plan the server can't read, or answers in the wrong shape, is unknown the same way,
  and is logged once for each reason until it has been readable again.
- A higher `seq` submits one
  short message to the session, which runs as a turn once the session is idle. A click the
  plan has moved past (its stage, round or gate round changed) is not replayed. A **Stop** is
  delivered while the run is still in a working state, even if it has moved to another one.
  An **Abandon**, follow-up choices and part events are delivered whatever the stage.
- **File** and **Implement** choices are held until 20 seconds pass without another and no
  turn is running, so a row of clicks sends one message. In spec review the message asks for
  **Implement** to go into a new spec version for approval, later for a fix and review round
  on the PR.
- An **Approve** click compacts the session first, then sends the message. The compaction is
  told to keep the spec folder, the plan and the run's handoff file (for a part, the one under
  `<ITEM>/parts/<id>/`). It waits for a running
  turn to end. If the compaction is refused, fails or takes over 10 minutes, the message is
  sent anyway. No other click compacts.
  Desktop app sessions don't offer plugins the compact call, so there the plugin runs the
  `/compact` command with the same instructions, under the same rules.
- The plugin also compacts between the build and the review. When the session's own
  `planner write` leaves a plan in `reviewing` that wasn't there before (also when one command
  wrote `building` first), it waits for the turn to end, compacts, and tells the session to continue with the review of
  that plan. This happens once per approval, so not on fix rounds or on a return from
  `blocked` (unless the run was blocked while building), and never in a `claude -p` child. A failed compaction still sends the message.
  Nothing is sent if the plan has left `reviewing` by then, after a **Stop** (remembered even if
  a follow-up click replaced its signal) or once the plan is abandoned. The same holds for
  "start building" after the approval's compaction, which a newer **Request changes** also
  cancels.
  The pending step is stored with the claim, so a resumed session finishes it; a process
  that dies during the compaction sends the message on resume without compacting again.
- A dropped or rejected message is retried after 2 seconds, doubling up to every 5 minutes,
  with no limit. A newer click goes out at once.
- A `publish` click (the publish gate's **Approve and publish**) wakes the session to check
  the gate round and publish. **Request changes** at the gate (signal stage `gate`) wakes it
  to fix, re-verify and re-render the gate (or, with candidates set to Implement, to implement them first); at spec review it asks for a revised spec.
- **Stop** asks the session to set the plan to `blocked` with a reason and a question; an
  old-path plan in `approved` is only told to stop.
- The **Request changes**, merged, deployed, parts and update messages also point at
  `planner followups` while a choice is waiting: **File** or **Implement** for **Request changes**,
  only **File** for the others.
- The message names the plan and the click and the `planner` commands that print the details.
  Your note isn't copied into it; the agent reads it with `planner signal <id>`, or with
  `planner note <id> <seq>` for **Request changes** on a ready plan.

## Develop

```bash
claude plugin validate .
claude plugin test .
```

The `claude-code` types come from loading the `plugin-authoring` skill, which writes
`claude-code.d.ts`.
