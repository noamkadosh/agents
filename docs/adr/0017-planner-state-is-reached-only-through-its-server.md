# 17. Planner state is reached only through its server, the push gate included

- Status: accepted, amended by ADR 26 (who reaches the planner through the gateway)
- Date: 2026-12-24
- Context: #949. Applies ADR 0003 to the planner; changes how the push gate of ADR 0005 and the approval of ADR 0015 are checked.

## Context

ADR 0003 lets one process open an app's state. The planner's was read by four others: its own command, the wake plugin, the feature-development skill, and `agent-guard`, whose push gate reads the plan and the approval record from disk. Moving the state to SQLite would leave the gate judging folders that no longer change. A gate that asks a server also has to decide what a stopped server means.

## Decision

- **Every reader and writer asks the planner server**, through the `planner` command or its HTTP API. There is no file fallback.
- **The push gate runs a `planner` command**, and denies when the planner is installed but gives no valid answer in time. The message says how to start it. Without the command and without a plans folder there are no plans, so the push goes ahead.
- **Agent routes accept only connections from this machine**, judged by the socket's address, and only when the request names this machine as its host, so a proxy here that keeps the original host doesn't open them. The tailnet can still read plans and click, as before.
- **`planner deployed` needs the server.** It retries while the server restarts, then says the deployment was not recorded. The deployment itself never fails for it.
- **Storage sits behind one interface.** The server's rules are tested on an in-memory one, and the same storage tests run on it and on the real one.
- **Two steps.** Everything moves to the server first, with the files underneath. The database replaces them only once that is live and open sessions have restarted (ADR 20).

## Consequences

- While the planner is down, no agent can push or open a PR in any repo on that machine. The user's own terminal is not affected.
- The guard has a second rule that depends on another program answering, after ggshield.
- The deployment report no longer works with the server stopped. Where GitHub tracking is on, GitHub's own deployment records still count.
- Rejected: a status file for the guard, a second copy that can disagree; the guard opening the database, a second copy of its schema; allowing pushes while the planner is down, which would turn the approval off silently.
