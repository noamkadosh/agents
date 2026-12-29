# agents

One person's setup for coding agents: a global `AGENTS.md`, skills, Claude Code subagents, plugins,
lint rules and settings, installed by a home-manager module.

## Install

Add the flake to your system's flake inputs:

```nix
agents = {
  url = "github:noamkadosh/agents";
  inputs.nixpkgs.follows = "nixpkgs";
  inputs.home-manager.follows = "home-manager";
};
```

Then add the module and turn it on. It works with NixOS, nix-darwin and standalone home-manager:

```nix
home-manager.sharedModules = [ agents.homeManagerModules.default ];
home-manager.users.<you>.homelab.agents.enable = true;
```

The options live under `homelab.agents`, a name kept from the repo this came from. To update a
machine, run `nix flake update agents` in its configuration and rebuild. To try a local edit first,
rebuild with `--override-input agents git+file://$HOME/Developer/agents`.

The command-line tools are also packages: `nix build github:noamkadosh/agents#agent-guard`
(or `agent-log`, `as-agent`, `pr-loop`, `skill-evals`).

| Path | What |
| --- | --- |
| `global/AGENTS.md` | Global instructions, read by Claude Code through `~/.claude/CLAUDE.md` |
| `skills/` | Hand-authored skills, one directory each with a `SKILL.md` |
| `agents/` | Claude Code subagent definitions (`developer`, `reviewer`, `scout`, …) |
| `plugins/` | Claude Code plugins, listed in `plugins/.claude-plugin/marketplace.json` |
| `module.nix` | The `homelab.agents` home-manager module |
| `docs/github-apps.md` | How to create, install and turn off the two agent GitHub Apps |
| `docs/workflow.md` | The target agent workflow: tracker, planning, build, next steps |

## Layout on a system

Everything is installed once under `~/.agents/`, then linked into Claude Code:

| Installed | Claude Code |
| --- | --- |
| `~/.agents/AGENTS.md` | `~/.claude/CLAUDE.md` imports it (`@~/.agents/AGENTS.md`) |
| `~/.agents/skills/<name>` | `~/.claude/skills/<name>` |
| `~/.agents/agents/<name>.md` | `~/.claude/agents/<name>.md` |
| `~/.agents/plugins/` | the `homelab` marketplace in `~/.claude/settings.json` |

`~/.agents/` is read-only Nix store content: edit the source here and rebuild.

## Skill sources

| Option | Default | Source |
| --- | --- | --- |
| `skills.own.enable` | off | `skills/` in this directory; `skills.own.exclude` (default `[]`) lists skill names to leave out, their directories stay |
| `skills.mattpocock.enable` | on | [mattpocock/skills](https://github.com/mattpocock/skills), pinned in `flake.lock`; `categories` and `exclude` pick the set, `extra` adds single skills as `<category>/<name>` |
| `skills.eli5.enable` | on | [DreambigOu/ELI5](https://github.com/DreambigOu/ELI5), pinned in `flake.lock` |

A skill name installed from two sources fails evaluation. Update a pinned source with
`nix flake update <input>` here, then refresh each consuming system's lock.

## Plugins

`plugins.own.enable` (off by default) installs `plugins/` to `~/.agents/plugins` and adds it
to the Claude Code settings as the `homelab` directory marketplace, with every plugin
`marketplace.json` lists under `enabledPlugins`. Claude Code registers and installs them at
the next session start and reads them in place; a rebuild picks up edits. To add one, give
it a folder under `plugins/` and an entry in `marketplace.json`.

## Claude Code settings

`claude.settings` is merged into `~/.claude/settings.json` on activation instead of
replacing it, so Claude Code can keep writing its own keys (theme, model, allow rules).
Managed keys win; `permissions.deny` and each `hooks.<event>` list are unioned, so removing
an entry here does not remove it from an existing file. Hooks you set here are
concatenated with the ones the module adds (rtk's `PreToolUse` entry, for one), not replaced.

The module's own hooks are the exception. Each activation removes every hook running one of
their commands (`rtk hook claude`, `agent-guard pre-tool-use`, `agent-guard post-tool-use`)
and adds back those of the enabled options, so turning `rtk.enable` or `guard.enable` off
removes its hooks. That includes a hook you added by hand with exactly one of these commands:
it is removed when its option is off, and replaced by the module's entry when it is on.
Turning off the whole module (`homelab.agents.enable` or `claude.enable`) skips this step, so
turn the options off and rebuild first, or remove the hooks by hand.

`claude.dailyBriefTask.enable` is off by default. It writes the instructions of the
`daily-pick-up` scheduled task to `~/.claude/scheduled-tasks/daily-pick-up/SKILL.md` as a
writable copy. Prompt edits made in the app are overwritten at the next rebuild; the schedule
and the on/off state stay with the app.

`claude.env` adds environment variables for sessions and the commands they run. Use it rather
than `claude.settings.env`: setting any key of `claude.settings` drops that option's defaults.

## rtk

`rtk.enable` (on by default) installs [rtk](https://github.com/rtk-ai/rtk) and adds its
`PreToolUse` hook (`rtk hook claude`) to the Claude Code settings, the same entry
`rtk init -g` writes.
`rtk.package` defaults to `pkgs.rtk`, which every supported system's release channel ships.

The module also writes `~/.config/rtk/config.toml`, which stops rtk rewriting `cat`, `head`
and `tail`. In auto mode a rewritten command can void the review of the calls after it in the
same response, which Claude Code then refuses with "gave no verdict"
([anthropics/claude-code#109300](https://github.com/anthropics/claude-code/issues/109300)).
Rewriting plain file reads has saved no tokens since rtk 1.2.1, so check again after an rtk
update. Commands that follow any other rewritten command can still be refused. The file is a
read-only link, so change rtk settings in Nix rather than with `rtk config`. On macOS rtk reads
`~/Library/Application Support/rtk/config.toml` instead, which the module does not write.


## Code navigation

`astGrep.enable` and `serena.enable` (both on by default) install
[ast-grep](https://ast-grep.github.io/) and [Serena](https://github.com/oraios/serena), the
first two rungs of the navigation order in `AGENTS.md`.

- **Serena** comes from its upstream flake, pinned in `flake.lock`; nixpkgs has no package.
  Activation registers it as the `serena` MCP server in `~/.claude.json`, replacing only
  that entry (a corrupt file is left alone with a warning). It runs with the `claude-code`
  context, the `tools` interface (one MCP tool per operation, not the default Python REPL),
  the project taken from the working directory, and the dashboard not opened.
- **Start command.** The registered command is `serena-start`, built from
  `serena-start`, which replaces itself with Serena. The desktop app starts Serena
  in the main checkout even when the session works in a worktree, so it first moves to Claude's
  own working directory (read from `/proc`) when that is another checkout of the same
  repository, and otherwise stays put. A linked worktree with no `.serena/project.yml` gets the
  main checkout's, plus its `project.local.yml`; existing files are never overwritten, the cache
  is not copied, and later changes in the main checkout don't reach the copy. Serena's memories
  belong to the worktree too: a session there doesn't see the main checkout's, and its own go
  away with it. Those named `global/…` are shared. `serena` on `PATH` uses your current
  directory.
- **Language servers** come from `serena.languageServers`, added to the end of Serena's
  `PATH` so a project's dev shell wins: `nodejs` (Serena installs the TypeScript server
  itself), `nixd` and `rust-analyzer` by default. Serena's own downloads do not run on NixOS.
- **Per-project config.** Serena writes `.serena/` (`project.yml`, memories) into each
  project it opens; the module adds `.serena/` to the global git ignores. It detects one
  language per project, so a repo mixing languages lists the rest under `language_servers`
  in its `.serena/project.yml`.
- `astGrep.package` defaults to `pkgs.ast-grep`.

## Guard

`guard.enable` (default on) installs `agent-guard`, built from `guard`
(`guard.package`; `cargo test` runs in its check phase), and registers
`agent-guard pre-tool-use` as a PreToolUse hook for Bash, Read, Grep, Glob, Write, Edit, the
Gmail/Calendar read tools and Serena's tools. It denies or asks about calls that break a rule,
with a reason ending in a block id, and logs each refusal to `$XDG_STATE_HOME/agent-guard/blocks.jsonl`;
`agent-guard fp <id> [note]` marks a false positive, and `agent-guard fixed <rule>` marks that
rule's false positives on the blocks logged so far as fixed, including ones marked later (the rule
must have a logged block). `agent-guard report`
counts blocks, open and fixed false positives per rule. Only the main session is asked. A subagent
(a call with an `agent_id`) has nobody to answer it, so whatever would be a question is a denial
under the same rule, which tells it to use the alternative or report the command to its caller.
`agent_type` alone, as in a session started with `--agent`, still asks. A denial also tells the
agent to hand the user the command to run themselves, except for mail and held-out reads, the secret
scan, Serena calls, subagents refused in place of a question, and read-only agents. Internal errors
allow the call, with one exception: the guard stops at 256 MB of memory. A call it cannot judge
within that is denied under the rule `memory-limit`, while the check after an edit and the done-gate
allow and log a warning under that code.
The `merge-gate` rule, in every repo, asks before an agent goes around the merge rules (ADR 22):
`gh pr merge` other than `--disable-auto` (`--auto` and `--admin` too), an approval,
posting the `agent-review` check or status, and writing rulesets, branch protection or merge
settings, by `gh pr`, `gh repo edit` or `gh api` (REST and GraphQL). Reads, comment reviews and
`pr-loop` pass. With nobody to answer, as under `claude -p`, Claude Code refuses the call. ADR 5
lists what gets through.
Commits are scanned with `ggshield`. Its key is `GITGUARDIAN_API_KEY`, else the file
`guard.secretScan.keyFile` names, else the 1Password reference `guard.secretScan.opReference`
(both default null, delivered to the guard as `env.AGENT_GUARD_KEY_FILE` and
`env.AGENT_GUARD_OP_REF` in Claude's settings, so the hook command stays constant). A missing,
unreadable or empty key file logs a `warn` and the reference is still tried; with no key, or on a
scanner failure, the commit is allowed with a logged `warn`.

The log is one JSON object per line, told apart by its keys (lines from older builds lack
`session_id`, `agent_id` and a crash's `rule`):

- a block: `ts`, `id`, `rule`, `decision`, `session_id`, `agent_id` (null outside a subagent),
  `agent_type`, `repo`, `tool`, `subject`
- `kind: "fp"`: `ts`, `ref` (a block's `id`), `note`
- `kind: "fixed"`: `ts`, `rule`; it covers that rule's blocks above it, whether their `fp` line is
  above or below
- `kind: "warn"`: `ts`, `message`, and `code` where `agent-log` tells the warning apart; an
  unreadable repo rules file also has `repo`
- `kind: "error"`: `ts`, `message`, and `code` as above, or `rule` (the module) when a rule
  panicked

A `code` stays when its message is reworded: `held-out-search-too-broad`, `malformed-hook-input`,
`repo-config-unreadable`, `secret-scan-failed`, `secret-scan-key-file`, `secret-scan-no-key`,
`subagent-stop-no-tree`, `subagent-stop-no-transcript`, `subagent-stop-worktree-gone`,
`subagent-stop-long-loop`, `subagent-stop-unknown-directory`, `check-fast-not-started`,
`check-fast-timed-out`, `check-fast-killed`, `check-fast-failed` and `memory-limit`.
`agent-log` prints only what comes before the first `": "` of a message with no code it knows,
since the rest can quote a tool call. A repo rules file that exists and cannot be read is logged,
and the call goes ahead.

The done-gate (`agent-guard subagent-stop`, ADR 6) holds `developer` and `debugger` to a green
`bin/check`, or one that fails only on a stale eval baseline, in every repo they wrote to, including
the common shell writes (ADR 6 lists those it misses), and in the session's repo when no write is
found. It sends an agent back once, and its message says that one whose brief leaves `bin/check` to
the main session may finish by saying so. A write in a removed worktree only logs a warning, if no
other repo is left to check. A script on an interpreter's input counts only when nothing else does.

A heredoc body is data to the rules unless the command it is written on, or a later one in that
pipeline, is a shell that may read it. An unquoted body still has its `$(…)` and backticks
checked. A heredoc inside a double-quoted `"$(…)"` is read as commands only by repo rules.
The read-only agents (`reviewer`, `scout`, `researcher`, `secretary`, `verifier`, and the
built-in `Explore` and `Plan`) are denied
every Serena tool that changes code, and every Serena tool the guard doesn't know. Its lookup and
memory tools still run, and so does the dry run of `replace_in_files`.
When the Serena server's project is a different checkout from the session's, every Serena tool that
returns code or changes it is denied, the dry run of `replace_in_files` included, since Serena
resolves paths against its own (Linux only: the server is found in `/proc`). Its memory,
instructions and configuration tools still run. A subfolder with its own `.serena/project.yml`
counts as the checkout it is in. A tool the guard doesn't know counts as an edit. With a matching
project, an edit is denied when `relative_path` leads into another checkout nested under it, or is
`.claude/worktrees` itself. An unscoped replace passes: Serena skips ignored paths, so a repo that
nests worktrees lists `.claude/worktrees/` in its `.gitignore`.
Best effort, not a sandbox (ADR 5).

A repo's `.claude/agent-guard.toml` patterns match one command's words joined by spaces, with the
shell's quotes removed, except that a word holding whitespace keeps quotes around it
(`NAME="a b"` and `--flag="a b"` around the value alone; a word holding both kinds of quote stays
bare). A live substitution (`$(…)`, backticks, `<(…)`, `>(…)`) stays whole in its word, and repo
rules also see each command inside it as a command of its own. Other rules see only the commands
after the first in an unquoted substitution, and those in an unquoted heredoc's.

Each `[[rule]]` has a `pattern`, a `decision` (`deny` or `ask`) and a `reason`, and may add:

- `after_wrappers = true`: the pattern sees each command without redirects and without what
  stands in front of it (assignments, shell keywords, `sudo`, `env`, `command`, `exec`, `nohup`,
  `nice`, `timeout`, `xargs`, `find -exec`, `direnv exec`, `nix … -c`), and the commands inside
  the shell string of `sh -c` (also `bash`, `zsh`, `dash`, `fish`, `ksh`), `ssh`, `su -c`, `env -S`,
  `nixos-enter -c` and `nix-shell --run`. Past `sudo` or `direnv exec` it also reads the string of a
  shell named further on (`sudo systemd-run bash -c '…'`). So it names only the command it means.
- `except`: a second pattern. A command that matches both is left alone by this rule, and by no
  other rule. With `after_wrappers` it sees the same stripped command as `pattern`.

A `pattern` or `except` that is no valid regex, a field of the wrong type or an unknown field asks.
So deploy a guard that knows a new field before any rule file uses it: an older one asks on every
call in that repo, and denies a subagent's.

A rule is one module in `guard/src/rules/` exposing `check(&Call) -> Option<Verdict>`,
registered in `rules/mod.rs`, with fixture rows in `guard/tests/`. What two rules share is a
module there of its own, such as `writes.rs`, with no `check`.

After a parser or rule-engine change, `agent-guard compare` shows which verdicts moved. It replays
the distinct Bash commands of past transcripts (`~/.claude/projects`, or the files and directories
given) through two builds, without running any of them, and exits 1 when a verdict changed, or 2
when nothing could be compared, as when a build failed on every command:

```sh
agent-guard compare ./old/agent-guard target/debug/agent-guard --cwd ~/Developer/homelab
```

The rules file of `--cwd` applies to the builds; `--agent TYPE` judges as that subagent, so a
question shows as a denial. Each guard process is capped at 512 MB and 5 s, and `--jobs` (default 2)
bounds how many run at once. Where `ulimit -v` cannot set that cap (macOS) it exits 2 rather than
run uncapped.

`--cwd` and `--plan none|pending|approved` cover both builds when given once, and the old then the
new one when given twice, so two checkouts compare two versions of a rule file. `--plan` (default
`none`) pretends the branch checked out in `--cwd` has a plan waiting for approval or approved;
the live plans are never asked. `--same PATTERN` lists the commands matching the regex that got
the same verdict on both sides, instead of the changed ones. This lists the pushes and PRs that get
past a pending approval:

```sh
agent-guard compare ./guard ./guard --plan approved --plan pending --same 'push|gh pr create'
```

A command longer than 160 characters is cut; `--full` prints it whole, control characters escaped.

`--finish` replays past developer and debugger runs instead: each run's transcript goes through both
builds' done-gate, and the runs whose answer or named repos differ are listed with both answers:

```sh
agent-guard compare ./old/agent-guard target/debug/agent-guard --finish
```

The replay uses today's repo state, not the state the run finished on, so a difference between the
builds means something and an answer on its own does not. A run whose folder is gone is skipped and
counted. The check runs git in the repos the run wrote to and changes nothing in their work trees;
it never runs `bin/check`. The memory, time and `--jobs` limits are the same. `--agent developer` or
`--agent debugger` replays that type only; `--cwd`, `--plan`, `--same` and `--full` are refused.

## as-agent

`as-agent`, built from `as-agent` (`asAgent.package`; `cargo test` runs in its check
phase), runs `gh` or `git` as one of the two agent GitHub Apps
([ADR 18](docs/adr/0018-agents-act-on-github-as-two-apps.md)). `asAgent.author` and
`asAgent.reviewer` each take an `appId` and a `keyFile`; a role is written to
`~/.config/as-agent/config.json` only when both are set, and with no role set there is no file.
[Setting up the Apps](docs/github-apps.md).

## pr-loop

`pr-loop`, built from `pr-loop` (`prLoop.package`; `cargo test` runs in its check
phase), is installed with the `pr-review`, `address-pr-review`, `unblock-pr`, `feature-development`
and `quick-change` skills. The first two have a loop mode that runs it: an unattended review-and-fix
loop on one PR, with one result file that holds the findings and the verdict. It is that loop's only
way to post, reply and push. Commands and file format: `skills/pr-review/references/loop-mode.md`.

The verdict also goes on the reviewed commit as the `agent-review` check of the reviewer App
(ADR 22); `record`, `comments`, `mark`, `decide`, `new-series` and `reply --answer` keep it
current. `record` takes `--standards` and `--spec`, or `--report` for a single review.
Without the reviewer App no check is posted.

The check says what was reviewed, in its `external_id`: the PR's base branch and the patch-id
of its diff, as `record` saw them; the later commands keep both. A diff GitHub does not give
whole leaves the base alone. `pr-loop carry --repo <owner/repo> --pr <n> --from <sha>` moves a
passed check to the PR's new head when the diff there has the patch-id recorded at `<sha>`, so
a stacked PR is carried once its parent is squash-merged and it is rebased, and not while its
parent's commits are in the diff. While GitHub still shows `<sha>` as the head, as it can for
a moment after a push, it sends nothing and exits 1.

`pr-loop cut --repo <owner/repo> --onto <new base> [--pr <n>] [--parent <n>] [--head <ref>]`
prints where a stacked branch leaves its parent PRs, the commit to rebase from. It reads and
fetches, in the repo in the current directory. Run it on the PR's branch, since `--head` defaults
to `HEAD`. Exit 3 means it can't tell, and says why; exit 1,
that a request, a fetch or the arguments failed. Exit 0 also names on stderr a merged PR of the
branch's own name, or found only by the lowest commit above a cut: its commits are left out, so
ask the user first if it was reverted.

`pr-loop auto-merge --repo <owner/repo> --pr <n>` switches on squash auto-merge as the author
App. It needs no result file, and it sends nothing unless the PR is open, has the default branch
as its base and was opened by the author App, its head has a passed `agent-review` check whose
review covered that base or the same diff, and:

- both Apps are installed and the repo allows auto-merge;
- the default branch requires `ci`, `agent-review` from the reviewer App alone, code owner
  approval, and the dismissal of stale approvals, in rulesets nobody may bypass;
- `CODEOWNERS` on that branch has no errors and makes you, the `user` of `as-agent whoami`, the
  only owner of every file: a `*` line naming only you, and no later line naming anyone else or
  no one.

| Exit | Meaning |
| --- | --- |
| 0 | auto-merge is on, now or already, or the PR is merged |
| 3 | the repo lacks something in the list above: merge by hand |
| 1 | refused for another reason, or a request failed; it can be run again |

A PR that already meets every rule is merged at once. The bypass list is read as the user, since
GitHub shows it only to an admin; where it is hidden, a note says it was not checked.

## agent-log

`agent-log`, built from `log` (`agentLog.package`; `cargo test` runs in its check
phase), is installed with the `pick-up` skill. `agent-log sessions` lists the Claude Code
sessions active since `--since` (default `yesterday`), one JSON object each. macOS does not
import this module, so `systems/macos/home.nix` installs the package itself.

`agent-log agent-runs` prints the daily brief's Agent runs rows from the guard log, the session
transcripts and the dashboard as
`{"agentRuns": [{"kind", "what", "action"}], "unreadable": [...], "candidates": [...]}`. The rows are
open false positives per rule whatever their age, and, since `--since`:

- checks that did not run;
- days before today with no saved brief, asked of the dashboard at `$BRIEF_API_URL` (plain http);
- subagents that never finished (Claude Code 2.1.309 on, and not stopped by the user) and
  sessions ending in an API error, once the session has been quiet for 30 minutes; those within
  30 minutes of the one before share a row;
- repeated denials: 3 by one rule in one agent's run within 10 minutes;
- outliers: sessions over $20 (subagents' cost included) and subagents over 50 turns (one per
  assistant message), at most three: the sessions first, costliest first, then the subagents,
  longest first.

Rows print in that order, false positives last. Eval sessions are left out: those the eval
runner listed in `$XDG_STATE_HOME/agent-log/eval-sessions` and those run under
`~/.local/share/feature-development`. No row holds a block's `subject` or an fp's `note`. `--guard-log`, `--projects` and `--app` (the desktop app's
session records, for titles) override where it reads (ADR 13). `agentRuns` is left out when there
are no rows and the guard log, transcripts or saved briefs could not be read in full;
`unreadable` says which. A relative `$XDG_STATE_HOME` is ignored.

`agent-log candidates` keeps the improvements agents suggested that nobody has answered, one JSON
line per change in `$XDG_STATE_HOME/agent-log/candidates.jsonl`:

```sh
agent-log candidates add --kind <kind> --home <home> --repo <repo> --text <text>   # prints the id, c1, c2, …
agent-log candidates list
agent-log candidates settle <id> implemented|ignored
agent-log candidates settle <id> filed <issue>
```

A candidate is open until it is settled, ticked on the dashboard (asked of `$BRIEF_API_URL`) or
14 days old. `list` and the `candidates` of `agent-runs` print the open ones as `id`, `date`,
`kind`, `home`, `repo` and `text`; `agent-runs` leaves the field out when the log can't be read.

`agent-log scorecard update` reads the merged homelab PRs from 2026-11-24 on through `gh`
(first-push CI verdict, review comments and rounds, reverts) and saves them in
`$XDG_STATE_HOME/agent-log/scorecard.json` (default `~/.local/state`; `--file` overrides).
It also reads the transcripts in `~/.claude/projects` (`--projects` overrides) for what each
session cost, the PRs it linked, the homelab branches it was on and when, and the ids and times
of typed messages, never their text. A session counts for a PR it linked or whose head branch
it was on before the merge (ADR 10).
`agent-log scorecard show` prints a row per Los Angeles week from that file, offline, and
`--week <date>` lists that week's PRs; `~` marks an estimate: a
session split between PRs, or a forked one (ADR 10).

`scorecard.enable` (off by default; Linux only) adds the `agent-log-scorecard` user timer: it
runs `update` on Mondays at 9:00 local time, or at the next start when that was missed, and
notifies with last week's numbers or why it failed, through `scorecard.notifier`'s
`notify-send`. Run it by hand with `agent-log scorecard update` (no notification) or
`systemctl --user start agent-log-scorecard`; its log is
`journalctl --user -u agent-log-scorecard`.

## Planner

`planner.enable` (off by default; Linux only) installs
`planner.package`, which you supply since this repo does not ship the planner, and runs it as the `planner` user service on
`${planner.listenAddress}:${planner.port}` (default `127.0.0.1:4791`), with `PLANNER_PORT` set for
`planner url`.
With `planner.allowedHosts` set, `PLANNER_PUBLIC_URL` is `https://<first host>` and
`planner link` prints that, the address to give the user.
Planning sessions publish grilling rounds and specs there and read the user's
answers and Ready / Approve clicks back with the `planner` command; only the service touches
`~/.local/state/planner`. While it is down, agents' pushes and PRs are refused.

`planner.githubTokenFile` (default null) is a file holding a read-only GitHub token, so the
planner notices merges and deployments. The service gets a copy as a systemd credential when it
starts, and a renewed token changes no unit file, so no switch restarts it: after renewing, run
`systemctl --user restart planner`.

The module always adds `.scratch/` to the global git ignores: planning writes each
item's spec and tickets to `.scratch/<name>/` in the worktree, and they are never committed.

## Skill evals

Each skill's `evals/evals.json` holds cases a headless `claude` session runs and a grader
scores. Run from this checkout, as `node evals/run.mjs <command> <out-dir> [skill[:id] ...]`:

| Command | What |
| --- | --- |
| `validate` | Check every case file and baseline (below). Takes no out dir and starts no session |
| `run [--runs N] [--held-out]` | Run the cases N times (default 1); `--held-out` adds `evals/held-out.json` |
| `grade` | Grade the recorded runs |
| `report` | Print a table and the problems for one set of runs |
| `summary` | Pass rate (mean, min, max), median cost and turns per skill |
| `baseline <skills>` | Run 3 times with held-out cases, grade, write `evals/baselines/<skill>.json` (tracked); needs at least one skill. A skill that does not end with 3 clean graded runs of every case is refused (exit 1). Pointed at a gate's out dir, a skill with no baseline, or whose cases changed, keeps the gate's 3 runs as its baseline, if complete and made against the same skill (cases included), `AGENTS.md` and models, and runs nothing more |
| `compare` | Verdict against the baseline: `regression` (mean below the baseline's minimum), `improvement`, `unchanged`, `cases changed`, `no baseline` |
| `gate [names] --base REF [--confirm-full] [--auto-targeted] [--override REASON]` | Compare the branch's diff against `REF` (default `origin/main`), run the affected skills and agents 3 times each, held-out included, and print a markdown section for the PR body, with one table that says which is which. Named skills or agents run instead of the affected ones, `--auto-targeted` runs only what the diff edits (plus any named), and the section lists the affected ones left out as not run. `--confirm-full` with names or `--auto-targeted` is a usage error |

- **Settings:** `EVAL_MODEL` runs the cases (default `sonnet`); `EVAL_GRADER_MODEL` grades
  them (default `opus`, so by default a model does not grade itself on a skill; `reviewer`,
  pinned to Opus, is graded by Opus, see ADR 0004); `EVAL_JOBS` is the parallelism (6).
- **Isolation:** runs load no user, project or local settings and no installed `CLAUDE.md`;
  the branch's own `global/AGENTS.md` is appended instead, so an edit is measured before
  it is installed. A run that reads an `evals/` directory is flagged. Sessions, fixture setups and
  evidence shells get an empty GitHub config folder, no GitHub token, no SSH agent and no session
  bus (`gh` reads the Linux keyring over it; a macOS keychain stays readable). `HOME` stays for
  Claude's login, so files under it, SSH keys included, are still readable.
- **Session record:** before it starts a session (runs, agents and the grader), the runner
  appends its id to `$XDG_STATE_HOME/agent-log/eval-sessions` (`~/.local/state` when unset or
  relative), which `agent-log agent-runs` reads to leave evals out. A failed write only warns.
- **Held-out cases:** `evals/held-out.json` beside `evals.json` (ids unique across both). The
  runner does not pass them to the run, and a read of one is flagged as `peeked`; `baseline`
  and `gate` always include them. Runner output shows them by id only; files in the out dir
  still hold their text (`docs/agents/eval-gate.md`, "Held-out cases").
- **Gate scope:** a skill folder maps to that skill; an agent definition or its cases folder
  maps to that agent, with no confirmation. An agent with no cases whose definition was edited,
  or whose cases were deleted, runs nothing, does not block, and the section names it as not
  measured. An agent with cases that delegates to an edited one and is not run is named too, and
  nothing else changes for it. `global/AGENTS.md` reaches every
  skill and every agent with cases and needs `--confirm-full`, `--auto-targeted` (only what the
  diff edits) or names; a targeted run skips the confirmation and reports the rest as not run.
- **Valid data:** a skill's case has exactly one of `scenario` (not empty) or `fixture`; a non-empty `name`,
  `prompt` and `expected_output`; `assertions` and `answers`, when present, as lists of text; an id of letters, digits, `_` or `-`, unique across both case
  files; `files` that exist under `evals/`; and, for a fixture, `args` and a
  `setup-fixture.sh`; and a file's list of cases is not empty. An agent's case follows the same rules but always needs a `fixture`, and its cases folder is named after an agent definition. A baseline parses, belongs to a skill or agent that still has evals, matches its
  case ids and cases hash, has a number for each pass-rate, cost and turn figure a verdict reads, and holds at least 3 runs; a missing baseline and unknown keys are
  fine. `validate` checks both, and PR CI runs it. `gate` and `baseline` check the cases only,
  before any session, since they are how a stale baseline gets refreshed. An error names the
  file, case id and rule, never the text, which may be held-out.
- **Exit codes:** 0 ok or overridden, 1 regression, incomplete (a skill without 3 clean graded
  runs of every case; an override does not cover it) or a refused baseline (incomplete, or no cases), 2 usage error, 3 full run unconfirmed
  (nothing ran), 4 invalid eval data, a setup error (for example a missing instructions file) or an
  internal error, 20 from `validate` when a stale baseline is all that is wrong (`bin/check` reads it).
- **Clean runs:** a run that errored or read an `evals/` directory is left out of the summary
  and counted as skipped; each case is scored against its own assertions.
- **Baselines:** the gate never writes them. Its output lists skills to `refresh`; the calling
  skill runs `baseline <gate out-dir> <skills>` and commits the files with the change. The
  procedure to follow, once before a PR and once after its last fix if a fix touched what it covers, is in `docs/agents/eval-gate.md`.
- **Costs:** by the gate's own estimate, a skill times 3 runs is roughly $5-30 notional and
  a full suite times 3 a little over $200. On a subscription the real cost is the usage window and wall time. The gate prints
  a rough estimate before it runs (baseline medians, about $3 a run where there is no
  baseline, plus a grading allowance). CI runs no eval session, only `validate`.

### Project skills

The module installs the runner as `skill-evals`, on `PATH` after the next home-manager
rebuild. It takes the same commands and runs them on the repo it is run in (its git top
level), including this one, where it covers `.agents/skills/` and not the global skills. It runs
on its own node and adds its git only at the end of `PATH`, so your project's tools win. It uses
the `claude` on your `PATH`, so sessions run the one you have installed. What a repo adds to opt in is in `docs/agents/eval-gate.md`, "Another repo".

What differs from the global scope above:

- **Files:** skills in `.agents/skills/`, baselines in `.agents/evals/baselines/` (commit
  them).
- **Instructions:** runs get the installed `~/.agents/AGENTS.md`, then the repo's
  `AGENTS.md`; both must exist. No `CLAUDE.md` is loaded, `@` imports are not expanded and
  the repo's agent definitions are not included.
- **Gate scope:** a skill folder maps to that skill; the repo's `AGENTS.md` reaches every
  skill. An edit behind a symlink counts the same: a linked `AGENTS.md` or skill folder, a
  link inside a skill, or a link to a link. Git cannot see a target outside the repo.
- **Global instructions:** a baseline records their hash as `globalHash`. When they differ,
  the gate notes it beside the verdict; the note never blocks or fails `validate`.
- **Base:** `--base` defaults to `origin/main`; pass it in a repo with another base branch.
- **Exit 4:** also a setup the runner cannot work in: not a git repo, no `.agents/skills/`,
  or a missing instructions file. A repo under a folder named `evals` cannot start sessions.

### Agent cases

An agent definition in `agents/` is tested by name with the same commands as a
skill. With no name given, `run` selects skills alone; `grade`, `report`, `summary` and
`compare` take whatever is in the out dir, and `gate` picks by the diff. A name shared by an agent
and a skill is an error.

Its cases live in `evals/agents/<name>/evals/`, outside the folder that is
installed as agent definitions:

- `evals.json`, and optionally `held-out.json`, shaped as a skill's:
  `{"evals": [{"id": 1, "name": "...", "prompt": "...", "fixture": {"args": ["<dir>"]}, "expected_output": "...", "assertions": ["..."]}]}`.
  `prompt` is the brief a caller would send, passed as written. A case without `fixture` is
  invalid (`validate`), and a plain `run` skips it; `scenario`, `files` and `answers` are not used.
- `setup-fixture.sh`, run as `bash setup-fixture.sh <fixture.args...>` with `<dir>` replaced by
  a path under the case's out dir. It builds the throwaway repo and prints
  `export FIXTURE_REPO='PATH'`, where the session then runs. Other `export` lines, and
  `fixture.env`, go into the session's environment. No mock `gh` is put on `PATH`.

The session runs with `--agents` and `--agent <name>`, so the model and effort are the ones the
definition pins and `EVAL_MODEL` does not apply; `CLAUDE_CODE_EFFORT_LEVEL` and
`CLAUDE_CODE_SUBAGENT_MODEL` are dropped from its environment, since they would override those
pins. An agent's cases hash covers its whole `evals/` folder, so an edit to the setup script or
the files it copies reads as `cases changed`. It can delegate only to the agents named in
the definition's `Agent(...)` tools, which are passed along from the same branch. Isolation and
grading are as for skills. The definition's `hooks` and `skills:` preloads are not passed, so a
case for `developer` or `debugger` would run without `coding-discipline`.

## Notes

- `developer` and `debugger` preload the `coding-discipline` skill (`skills:` frontmatter). It is
  only present when `skills.own.enable` is on; Claude Code skips a missing one silently.
- Hand-authored skills with evals (`pr-review`, `address-pr-review`, …) build fixtures inside
  their own directory; run those from this checkout, not from the read-only install.
