# 10. The PR scorecard is local and derived from existing records

- Status: accepted
- Date: 2026-12-22
- Context: #972

## Context

The scorecard was meant to show whether the 100x Claude Code items worked. PR CI began on 2026-12-16, within days of those items merging, so there is no usable "before". Its sources are GitHub and Claude Code's transcripts, and old transcripts appear to be deleted.

## Decision

- **It tracks a trend; it does not prove past items worked.**
- **One saved record per merged PR, with the session totals and typed-message ids its cost and count are worked out from, in a local file outside git.** It holds personal spending, changes on every run, and must outlive the transcripts. A later run never replaces a known value with a missing one.
- **Cost comes from Claude Code's own per-session total**, not from token counts and a price table.
- **A session is joined to a PR by the PR links in its transcript and by branch.** A homelab session also counts for a merged PR when it has a record, made in a homelab folder, on the PR's head branch, no later than the merge and after the previous merged PR from a branch of the same name; `main` and a detached `HEAD` never match. Links alone read low. A match is not marked as an estimate: 13 of 15 sampled were right, 1 wrong and 1 unclear. A fork starts with a copy of its parent's records. Those are not its own work, nor is its time on the parent's branch until five minutes after its first reply, when it may not have moved yet. Nor are its parent's PR links, which Claude Code writes again in the fork: it counts for those PRs only by branch. A session that touched several PRs is split evenly and marked as an estimate.
- **A forked session adds its total less its parent's**, since the fork's total carries on from it. No transcript says what the parent's total was when it was forked, so a fork is marked as an estimate.
- **First-push verdicts are read from jobs, not runs**, because a newer push cancels the run and hides a job that had already failed.
- **It runs on a weekly timer**, an exception to the on-demand default that the user asked for.

## Considered and left out

- *Merged without human edits*: agents commit under the user's name, so it can't be told until agents have their own identity (#956).
- *Guard blocks per PR*: the guard log records no session or PR.
- *Corrections* (how often the user had to correct an agent): model labels were not accurate enough. Opus upheld 6 to 12 of 20 corrections labelled by Haiku over three prompts, and 14 of 20 once Sonnet confirmed them; the bar was 16. The scorecard counts typed messages only.
- *Lint exceptions*: computable from git history at any time, so nothing is lost by waiting.

## Consequences

- Planning sessions that neither linked a PR nor were on its branch are not counted, unless a PR's session was forked from one. Nor is one that left the branch to its subagents.
- To match after a transcript is deleted, the file keeps when each homelab session was on each branch, in spans joined across pauses under an hour.
- A PR's cost can fall later: when another branch of the same session, or of one in its family of forks, merges.
- Matches can be wrong where a branch name was reused from before 2026-11-24, or a PR was merged within a pause of under an hour. Older forks don't mark what they copied, so they also count for their parent's PRs.
- A fork reads low when its parent went on spending after the fork, and high when its parent's transcript went before it was read. Forks from before Claude Code recorded what they came from can only be told apart by their totals.
- It cannot show whether lint rules and hooks reduce corrections, only whether the user types less.
- The daily brief also lists what Claude Code writes itself (compaction summaries, command wrappers, scripted prompts) as typed, and the scorecard counts only messages marked as human. The brief's output was frozen when it moved to Rust.
