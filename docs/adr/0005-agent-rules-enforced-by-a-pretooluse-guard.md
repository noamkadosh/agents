# 5. Agent rules are enforced by one PreToolUse guard binary, best effort

- Status: accepted
- Date: 2026-12-18
- Context: #951; held-out eval cases from #954 ([ADR 4](0004-skill-evals-gate-locally-against-tracked-baselines.md)).

## Context

The global `AGENTS.md`, the skills and the agent definitions ask agents to follow rules (keep the root checkout on the base branch, read mail only through `inbox-reader`, never `npx` something the project depends on). Nothing enforced them: the only global hook was rtk's output filter. Unattended parallel agents need the rules enforced, not just stated.

Agent `tools:` allowlists already keep mail tools to `inbox-reader` and Write/Edit to `developer`/`debugger`, but not the main session, the built-in agents, or state changes made through Bash.

## Decision

- **One Rust binary, `agent-guard`, is the global `PreToolUse` hook.** It lives in the agents app (`guard`) so it moves with that app, and the agents module builds it and puts it on PATH. Hook entries call it by bare name, never a store path, because the settings activation only ever adds entries.
- **It reads the hook input, decides allow, `ask` or deny, and gives the reason to the agent.** Rules are a table in the binary; each rule has an id, fixture tests that must block, and fixture tests that must pass.
- **Best effort, not a sandbox.** Rules match command text after unwrapping the forms we can parse: `rtk`, `rtk run` (also `err`, `test`, `summary`), `rtk proxy`, `bash -c`, `as-agent <role>`, env prefixes, `cd … &&`, `;`/`&&`/`||` chains, subshells, `{ … }` groups, loops and conditionals, `git -C`. Scripts, `eval` and interpreters are out of reach. Write targets named by a variable the guard cannot expand are not judged, and a command substitution in a repo is treated as possibly writing into it, except a `$(mktemp …)` that creates its file or directory under `$TMPDIR`, and a path under that directory. The threat model is a well-meaning agent slipping, not an adversary.
- **`deny` for unattended safety, `ask` only where AGENTS.md documents an exception** (one-shot scaffolding via `npx`/`dlx`/`bunx`).
- **Every non-allow decision is logged** as a JSONL line in `$XDG_STATE_HOME/agent-guard/blocks.jsonl` with a short block id that also appears in the reason. `agent-guard fp <id>` marks a false positive by appending, so the log stays append-only. `agent-guard report` summarises it, read during `session-postmortem`.
- **Per-repo rules can only add restrictions.** A repo's `.claude/agent-guard.toml` lists `deny`/`ask` patterns; nothing in it can loosen a global rule, so a hostile repo cannot switch guards off.
- **Secret scanning fails open.** ggshield runs on agent `git commit`; when it cannot run (no key, offline) the commit proceeds and a warning is logged.
- **The planner gate is global**, keyed on a plan's `repo`: no push or PR from a worktree whose plan has not passed the gate. It trusts the planner's records, so an agent can't approve itself (ADR 15): direct writes, removals and moves of them, and calls to the page's click endpoints, are refused, and `planner write` is the only way to change a plan. So are `planner import`, its route, and writes to the planner's database and its lock (ADR 20). A branch the guard cannot read (a variable it has no value for, a substitution, `@`, `HEAD`) is taken for the current one. Examples of what still gets through, not a complete list:
  - clicks made with browser tools, anything an interpreter or script does, and a helper's own `$1` URL;
  - clicks sent to a second `planner serve` on another port;
  - a push of the branch from a checkout other than the plan's `repo`, or after a `cd` or `git -C` into a directory named by a variable or substitution the guard cannot resolve;
  - removing a record through `xargs rm`, `find -exec rm`, `fd -x rm` or `trash`, or with a relative path after `pushd`;
  - overwriting one with `cp -r` or `rsync` of a whole plan folder into the root, `curl -o` or `scp`, or `sponge "$f"` in a `for` loop over a glob;
  - a command behind `sudo` with combined short options that take a value (`sudo -Eu me git push`) or a shortened long option (`sudo --us me git push`), and a push from the directory `sudo -D` or `--chdir` names;
  - removing a record in a loop inside `sudo bash -c`, or with a relative path after a `cd` that has a redirect in front of it;
  - a click, `planner import` or its route run by `xargs`, `find -exec`, `eval`, `env -S`, `flock`, `setsid`, `stdbuf` or a pipe into a shell, and `planner` named by `$(which planner)` or `$(command -v planner)`;
  - a database written by a glob source (`cp /tmp/planner.db* <root>/`), or through a link made on the same line;
  - a database reached by SQL on `sqlite3`'s standard input (a pipe, heredoc, `<<<` or `<`), or by another tool (`sqlite-utils`, `gzip`, `chmod`);
  - `planner import` whose verb comes from a loop (`for v in import; do planner $v`) or from word splitting (`c='planner import'; $c`);
  - `planner import` run by `watch`, `strace`, `tmux new -d`, `parallel`, `nix-shell --run`, `nix run` of an installable not named `#planner`, or the server's `main.ts` run directly. The refusing rules read past `nix develop -c`, `nix shell … -c`, `nix run …#planner --`, `systemd-run` and `direnv exec`; the other rules don't;
  - the import route in a curl glob (`{import}`, `impor[t-t]`) or on a numeric host name (`0x7f.1`, `2130706433`);
  - a database unpacked over by `tar -x -C <root>`.

## Consequences

- macOS has no agents module, so no guards there until it is ported.
- Removing a hook entry from Nix does not remove it from `~/.claude/settings.json`; renaming the binary or its subcommand leaves a stale entry.
- Held-out eval cases are only as hidden as best effort allows: `git log -p` with no path still prints them, as do recursive readers (`rg x skills/`, `grep -r`, `find -exec cat`) that never name the file.
- A guard that stalls is a guard that gets disabled, so no rule waits on a prompt in an unattended run, and the only rule that touches the network, the ggshield scan, is bounded by a timeout of about 40 s and fails open.

## Update 2026-12-21

The planner gate now blocks only the plan's own branch, not every branch of its `repo` (#1010). A plan that never closed was blocking unrelated work in the same checkout.

- **`branch` is a required field of `local-plan.v1`.** This is a breaking change to the contract, kept under the same schema name: the planner has one writer, the feature-development skill, and the plans live only on this machine. The guard reads `branch` and nothing else, with no ticket-number or folder-name fallback. A plan file without `branch` gates every branch of its repo, so a gap fails closed.
- **Plans written before the change need a backfill.** The planner validates every plan it reads and leaves an invalid one out of the list, so these plans drop off the planner page until they are backfilled. One that is still before `publishing` also blocks every push in its repo. Every plan at `gate` or later already records the PR branch as `gate.branch`, so the backfill copies it over. A plan with no `gate.branch` is listed so its branch can be filled in by hand:

  ```sh
  for f in "$(planner root)"/*/plan.json; do
    id=$(basename "$(dirname "$f")")
    jq -e 'has("branch")' "$f" >/dev/null && continue
    if jq -e '.gate.branch' "$f" >/dev/null; then
      jq '.branch = .gate.branch' "$f" | planner write "$id"
    else
      echo "no gate.branch, set by hand: $id"
    fi
  done
  ```

  [ADR 17](0017-planner-state-is-reached-only-through-its-server.md) supersedes this snippet: agents reach plans only through the server. `planner root` is gone since ADR 20.

- **Order: deploy, then backfill.** The planner from before the change rejects a plan that has `branch`, so the backfill runs right after the home-manager switch that installs the new planner and guard, not before it.

## Update 2026-12-22

[ADR 9](0009-agents-block-only-at-named-gates.md) sets when agent automation may block. For the guard (#975):

- **Heredoc text is data.** A body is read as commands only when the command the heredoc is written on, or a later command in the same pipeline (`|`, `|&`), is a shell reading its input, also behind a wrapper (`sudo`, `rtk`, `nix develop`) and inside a function, group, loop or `$(…)`. Left out on purpose: a heredoc on a group, subshell or loop does not reach the commands inside it (`{ bash; } <<EOF`), a heredoc inside a group does not reach a shell the whole group is piped into, a shell inside a subshell or further into a group that the pipeline feeds is not looked for, a heredoc inside a double-quoted `"$(…)"` is not read as commands, only as argument text (except by repo rules, below), and a body captured and run later (`eval "$s"`, `while read … do eval`) is not seen. This is a slip guard, not a sandbox, and each attempt to guess how data flows through those forms opened new gaps. Command substitutions in an unquoted heredoc still run, so they are still checked. Text fed to another interpreter (`python3`, `psql`) is out of reach like any script, for per-repo patterns too. Prose and code containing `>` caused most of the marked false positives.
- **A denial says how the user can override it**: by running the command in their own terminal. Mail, held-out, secret-scan and read-only-agent denials leave this out: the first two and the last point to another route, and a commit holding a secret should not be made by anyone. The agent still gets no override.
- **Repo rules see what live substitutions run**, each command on its own, and the command around them with the substitution whole in its word. So do the planner rules. Other rules keep the older parse, which reaches into an unquoted substitution only past its first command, and into an unquoted heredoc's. The parser knows the quoting and a pattern does not, so a pattern matching from `$(` missed commands further into a substitution and stopped text that only mentions one.

## Update 2026-12-23

- **The ggshield key can come from a file** (#985). On framework16 it is a sops secret readable only by the user. No key had been configured there, so secret scanning had never run. A missing, unreadable or empty file is logged and the 1Password reference, if any, is still tried.
- **Each logged block names its session and, for a subagent, its agent**, so repeated denials can be counted.
- **`agent-guard fixed <rule>` marks a rule's false positives on the blocks logged so far as fixed**, by appending.

One rule judged harmless commands as violations, and another missed the same action under other names (#1036). The first change loosens a limit on agents, and the user approved it.

- **Naming held-out cases only to exclude them is not a read.** In Bash, an `rg` glob that starts with `!` and a `git` exclude pathspec are skipped, and every other word is still judged. This gives nothing away: a recursive search that never names the file already passes. The Grep tool keeps treating a negated glob as a possible match, because it is denied by default and a later glob can bring the files back in. The words of an `agent-guard fp` note are data, unless one seems to hold a live substitution; then every word of that note is judged, so escaped backticks in double quotes are judged too.
- **Letting agents use git in scratch repos was tried and rejected.** It would have let read-only agents write and commit in repos under the temp directory. The guard judges a command's text before it runs, so it cannot know which directory a `cd`, a variable or a skipped step leaves the shell in. A list of dangerous forms, and then a list of understood ones, both let writes reach a real repo, and in a replay of about 29,000 past commands the exemption allowed 2. Trying again needs a way to judge where a command really runs, for example a sandbox that makes real repos read-only.
- **The plain fetch-and-run spellings ask**: `npm exec`/`npm x`, `yarn dlx`, `bun x` and `pnpx`, as `npx`, `bunx` and `pnpm dlx` did, also with options or redirects before the verb. Wrapped spellings still pass: `corepack pnpm dlx`, `yarn workspace <name> dlx`, `nix develop -c pnpm dlx`, and a runner behind `xargs` (behind `sudo` until 2026-12-25). It asks even when the package is installed, since the guard does not read the project's dependencies. `pnpm exec` and `yarn exec` never fetch, and `npm create`/`npm init` are scaffolding, so they pass.

## Update 2026-12-24

The planner gate asks `planner gate` instead of reading the plans' files ([ADR 17](0017-planner-state-is-reached-only-through-its-server.md)). It is a second rule that waits on another program: it gives up after 5 s and, unlike the secret scan, denies.

## Update 2026-12-25

The settings activation now removes the module's own hooks before it adds the wanted ones (#1065). Turning off `guard.enable` or `rtk.enable` therefore removes that option's hooks from `~/.claude/settings.json` at the next activation. Hooks are matched by exact command, so renaming the binary or its subcommand still leaves a stale entry, and so does turning off the whole module. Hook entries keep calling the binary by bare name.

The planner gate also holds the parts of a plan that ships as several PRs ([ADR 21](0021-one-plan-ships-as-several-prs-one-session-each.md)). `planner gate` lists each approved part's branch, with or without a plan, and the guard refuses a push or PR from it until the part's plan may publish. A part whose approval the main plan has moved past may not publish, and the denial says what differs.

From #1058.

- **The guard caps its own memory, and a tool call it cannot judge within the cap is denied.** This is an exception to "anything that goes wrong allows and logs". A guard that ran out of memory used to abort, and Claude Code lets a call through when its hook crashes, so the call ran unjudged with nothing in the log. The denial tells the agent to split the command or put it in a script file, and it is logged like any other. The check after an edit and the done-gate still allow and log. The cap is in the program, not a process limit: macOS refuses that limit, and `op`, which the guard starts, cannot run under one.
- **The done-gate takes no expected failures.** Letting a brief name a `bin/check` job that may fail was considered and dropped: an agent is sent back only once, so the cost is one turn, in 4 of 352 past runs, and it would have loosened [ADR 6](0006-verify-contract-bin-check-and-check-fast.md)'s full run.
- **Read-only agents may not change git config anywhere**, scratch repos included, for the reason scratch commits stay refused (2026-12-23).
- **The git and install rules see past `sudo` and redirects**, also a redirect between `git` and its verb, with the helper the read-only, planner and self-approval rules use, so its `sudo` gaps above are theirs too. `xargs git …` and `nix develop -c git …` still pass. So does a commit behind either prefix for the secret scan, which does not use the helper.
- **A repo rule can ask to be matched after the command's wrappers**, and can name what it leaves alone. The guard skips `sudo`, `ssh host`, `nix … -c` and the like for such a rule, so a rule file no longer carries its own copy of that logic. An exception applies only to the rule it is written on, so a repo file still cannot loosen a global rule. A rule without these fields works as before.

The `merge-gate` rule asks before an agent merges or approves a PR, posts `agent-review` by hand, or changes merge rules or settings ([ADR 22](0022-github-merges-once-the-user-approves.md), #1070). It asks rather than denies, since the user may want any of these. It judges only what a `gh` command visibly does, and like the rest it is a safeguard against mistakes. Examples of what gets through:

- a body the command doesn't show (`--input`, a heredoc, `-F query=@file`): an approval sent to the reviews path, since `pr-review` posts its comment reviews that way, and any GraphQL mutation;
- a merge-setting, approval or mutation whose path, event or query comes from a variable or substitution the guard has no value for;
- `curl` or any other HTTP client, `gh` aliases and extensions, a script or interpreter, and `gh` run by `xargs`, `find -exec`, `eval`, `ssh`, `watch` or `nix-shell --run`;
- a `ci` status or check posted by hand, which the rules accept from anyone;
- moving the base branch through its ref (`gh api -X PATCH repos/o/r/git/refs/heads/main`), and changing the default branch.

## Update 2026-12-28

The done-gate now takes one expected failure, a stale eval baseline, which supersedes "The done-gate takes no expected failures" (2026-12-25). It is not the one dropped then: the hook takes it from `bin/check`'s own record, never from what a brief says, and `bin/check` writes that record only after a full run in which nothing else failed. Nor can the subagent fix it, since the refresh is a paid run of the main session. `bin/check` stays red. See [ADR 6's amendment of 2026-12-28](0006-verify-contract-bin-check-and-check-fast.md).

## Update 2026-12-29

From #10.

- **Only the main session is asked; a subagent is denied.** Claude Code shows a subagent's prompt in the main session, where it waits for whoever is there: one agent waited 19 hours. So when a subagent or teammate makes the call (the hook input has an `agent_id`), an `ask` that wins becomes a denial under the same rule id. It says that nobody can approve it here, and to use the alternative or report the exact command to the caller, which can still ask the user. It doesn't offer the user's override, as in ADR 9 for a read-only agent. This covers every `ask`: `install-ephemeral`, `merge-gate`, a too-wide held-out search, repo rules, and a malformed repo rules file, which stops a subagent's Bash in that repo until the file is fixed. `agent_type` is no signal, since a main session started with `--agent` has one.
- **The done-gate's message leaves room for the brief.** It still sends an agent back once, but says that an agent whose brief leaves `bin/check` to the main session may finish by saying so. A marker in the brief that switches the gate off was considered and dropped: it would save one short turn, and the hook would have to read the brief from an undocumented transcript format.
