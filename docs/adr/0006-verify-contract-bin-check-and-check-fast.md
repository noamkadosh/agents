# 6. Every repo verifies through `bin/check` and `bin/check-fast`

- Status: accepted
- Date: 2026-12-20
- Context: #952; builds on the guard in [ADR 5](0005-agent-rules-enforced-by-a-pretooluse-guard.md) and the path-gated CI in ADR 2.

## Context

Skills derived each repo's verify commands on every run, and nothing tied what an agent ran locally to what gates the merge. Homelab's merge gate is twelve path-gated CI jobs behind one `ci` check, each with commands written inline in the workflow, so no local command reproduced it.

## Decision

- **Two fixed paths, the verify contract.** `bin/check-fast [files…]` answers "is what I touched obviously broken" in seconds (no arguments: files changed since the merge base). `bin/check [job…]` answers "is this mergeable". Exit code is the verdict; failures print `file:line: message`. Fixed paths, not native names mapped in `AGENTS.md`, because hooks can only find a fixed path. Skills look for `bin/check` first and keep their derivation as the fallback for repos without it.
- **CI keeps its parallel path-gated jobs; each job runs `bin/check <job>`.** `bin/check` with no arguments runs the jobs the path map selects for the merge-base diff, serially. One command source, without collapsing CI into one slow job.
- **Hermetic means pinned, not offline.** Every tool comes from a lockfile or `flake.lock`; fetching pinned inputs and binary caches is allowed. `check-fast` takes its tools from one pinned bundle, cached with a GC root until the lock changes, so it costs no Nix evaluation per edit.
- **Heavy Nix steps take a machine-wide lock**, so concurrent worktrees queue rather than run the laptop out of memory. `check-fast` runs its checks without a lock; only its one-off tool-bundle build takes a separate lock (waiting up to 15s, then skipping with exit 0), so the build can finish while `bin/check` holds the machine-wide one.
- **Formatting is nixfmt, whole tree.** alejandra would have reformatted nearly every file and contradicted the flake `formatter`. statix and shellcheck stay out until their cleanup, per ADR 2's "only clean lints block" (both: see the 2026-12-22 amendment on them).
- **Two hooks consume the contract, as `agent-guard` subcommands.** `post-tool-use` runs `bin/check-fast` on an edited file and feeds failures back to the agent; it never rewrites. It runs only in repos whose GitHub owner is on a trust list in home-manager config, never on a flag the repo itself could ship. `subagent-stop` refuses to let the `developer` and `debugger` agents finish when the tree differs from the **green stamp** and from the merge base; it only compares hashes and never runs `bin/check`. The gate is declared in those agent definitions, not as a global filter on agent names. The gate blocks once: on the retry the harness sets `stop_hook_active` and the stop goes through, so it is a strong nudge, not a hard lock. It gates the edited repos that have a `bin/check`, read from the subagent's transcript, counting Serena edits as edits of the cwd repo; with no edited repos it gates the cwd repo, so Bash-only changes are caught. Bash-only changes in the cwd next to an edit elsewhere go ungated on purpose: gating the cwd always would block agents whose cwd holds someone else's changes. The main session is not gated, so it can stop mid-work to ask a question. Which repos are gated was changed by the 2026-12-23 amendment below.

## Consequences

- A cloned third-party repo never has its scripts run by a hook; a repo of the user's runs its own `bin/check-fast` on every agent edit.
- The green stamp is the tree hash taken before the jobs and again after; a run during which the tree changed writes none. The hash starts from `HEAD`'s tree, so tracked files that match an ignore rule still count.
- `bin/check` also runs the cross-tree path-map check (`cross-tree`), the same step CI's `changes` job runs, so a locally green tree cannot fail it in CI.
- Partial runs (`bin/check <job>`) never satisfy the gate, so a stamp always means everything the path map selected passed.
- Adopting the contract elsewhere needs scaffolding per stack; that is a follow-up to `init-github-project`, not part of this decision.
- No flaky-test quarantine convention exists yet; the first flaky suite forces one.
- macOS gets no hooks until the agents module is ported (ADR 5).

## Update 2026-12-22

`init-github-project` now scaffolds the contract in other repos (#957): `bin/check`, `bin/check-fast` and a `ci` workflow, for the checks a repo already has and the TypeScript or Rust starter rules. A repo with neither gets none.

## Amendment, 2026-12-22: any failing step fails its job

`run_job` called each job under `if`, where bash ignores errexit, so a failing step stayed green unless its line ended in `|| return 1` (#963). Each job body now runs in a fresh `bin/check` process with errexit, pipefail and `inherit_errexit`, inside the machine-wide lock, so job authors need no suffix.

Bash still loses the status of a process substitution (`< <(cmd)`: follow it with `wait "$!"`, or read from a temp file when the loop body starts processes, since bash can then forget the substitution) and of a command substitution used as an argument (`dirname "$(cmd)"`: assign it first). An inner `bash -c` needs its own options. The `cross-tree` job enforces the process-substitution `wait` in `bin/check`, `bin/check-fast` and `.github/*.sh` (`.github/procsub-check.sh`).

`.github/check-self-test.sh` breaks a copy of the script on purpose and expects red. It runs in the `cross-tree` job, so on every pull request.

## Amendment, 2026-12-22: statix and shellcheck join the contract

statix is no longer waiting on its cleanup (#963): `bin/check statix` and `bin/check-fast` run it from the pinned `check-fast-tools` bundle, with `statix.toml` turning off `repeated_keys`, and skip `legacy/`.

shellcheck joins the same way: `bin/check shellcheck` and `bin/check-fast` both go through `.github/shellcheck.sh`, which selects the scripts, takes bash for a `.sh` file without a shebang, and follows sourced files. A finding is fixed or suppressed at the line, or once per file for one intended pattern, with the reason in the directive.

## Amendment, 2026-12-23: the done-gate follows what the agent wrote, Bash included

The decision to gate only edited repos missed that the subagent's transcript holds every command, Bash writes included. Developers edit almost only through Bash, so the gate usually fell back to the cwd, which is the coordinating session's. Of 88 developer and debugger runs from 2026-12-21, 24 committed in another worktree; 8 of those were blocked on a tree they had not changed, and some of the others finished unchecked (#1036).

- **The gate covers every repo with a `bin/check` that the agent wrote to**, by an edit tool or by a write read out of its Bash commands, counted for the directory it lands in. Only reading in a tree does not count. The writes read are git writes, redirects, `sed -i`, `perl -i`, `sd`, `patch`, `tee`, `touch`, `cp`, `mv`, `rm`, and a script fed to an interpreter on its input (which counts only as below). The gate counts `perl -i`, `sd`, `patch`, `touch` and `cp --target-directory=` alone; the read-only rule does not refuse them.
- **A script on an interpreter's input is weak evidence**, since it often only reads. Its repo is added only when the agent left no other gated write (one in a repo with a `bin/check`) and no write in a removed worktree. Alone, it still counts. The cost: beside another gated write, what the script itself changed where it ran goes unchecked.
- **The gate follows more ways of naming a directory than the command rules do:** `export` and `declare`, `for` over literal words, `pushd` and `popd`, and `env -C`. When a git write's directory still cannot be known, the call's own directory is gated too and a warning is logged, unless the path is spelled under the temp directory with no repo above it. A `$(mktemp …)` substitution that creates under the temp directory counts as such a path: bare, with `-d`, `-q`, `-u`, `-t` or `--tmpdir`, or with an absolute template spelled there, which is judged as that path. `-p`, `--suffix`, `--directory`, a relative template, one elsewhere, one holding `..`, a variable or a substitution, and a redirect inside the substitution do not. The name `mktemp` picks is not known, so a missing path of this kind is a removed worktree only when a `git worktree remove` names it. A redirect to a name built by a substitution is judged by the path spelled before it.
- **Dry runs and comparisons are not writes:** `git apply --check`, `clean -n`, `add -n`, `commit --dry-run`, `--help`, `[[ 3 > 2 ]]` and `(( 3 > 2 ))`.
- **One block names every unchecked repo,** since the retry after a block always passes.
- **The cwd repo is gated only when no such write is found.** Writes outside any repo, in a repo without a `bin/check`, or under the temp directory with no repo left there are not evidence, so they do not hide a dirty cwd.
- **`git branch`, `tag`, `remote`, `worktree` and `push` are not git writes here**, since `git worktree add` run from the session's tree would gate that tree.
- **A write in a worktree that is gone allows the stop and logs a warning**, when nothing else is left to gate. A missing directory is a removed worktree only on evidence: a `git worktree add` or `remove` in the transcript names it or a parent, git still lists it, or it sits beside the repo's other linked worktrees (neither the directory that holds the main checkout nor the temp directory itself counts). Exit status is no evidence, since `;`, a pipe and `||` hide a failed `cd`. Without evidence the nearest live checkout is gated, else, when the command's own directory is missing, the call's.
- **A shell write to a git-ignored, untracked file is not evidence:** it cannot change the tree hash.
- **Still missed:** writes made by a script run by path, `python3 -c`, `node -e` or `uv run python -`; by formatters and generators (`cargo fmt`); by `ln`, `truncate`, `rsync`, `install`, `dd`, `tar`, `yq -i`, `find -delete` or `-exec`, and `xargs`; by commands behind `sudo`, `flock`, `nix develop -c` or `direnv exec`; `--git-dir` with `--work-tree`; `| while read`; a `for` loop over a glob or a substitution, its words past the 64th (logged), and nested loops that need two words at once; shell functions called by name; a write to a path the guard cannot expand (`sed -i … "${files[@]}"`). A mistyped name beside the repo's worktrees reads as a removed one.

## Amendment, 2026-12-26: TypeScript syntax and Rust join `check-fast`

`esbuild` parses every `.ts` and `.tsx` file, in `bin/check ast-grep` and `bin/check-fast` (#1037). An ast-grep rule for parse errors was rejected: its parser repairs an unclosed bracket and reports nothing.

`bin/check clippy` also checks formatting. `bin/check-fast` checks only formatting for the files it is given, and adds clippy on each changed crate when run without arguments. Clippy compiles, so after every edit it would be slow in a new worktree and would report a change across two files as broken halfway.

The Rust toolchain is a second bundle, built only when a Rust file is checked. rustfmt alone pulls in 1.7 GB, which would otherwise reach every job that uses `check-fast-tools`.

The edit hook kills `bin/check-fast` after 20 seconds, too soon to fetch that bundle. So given files, a missing or stale Rust bundle is built in a session of its own that outlives the hook; the call waits 10 seconds for it, then skips the Rust checks with exit 0. It prints that, but the edit hook shows output only on a failure, so the agent does not see it. A later call picks up the bundle, or retries a failed build, whose output is in `clippy-tools.log` in the worktree's git dir. Without arguments nothing has a timeout, so the call waits for the build.

The self-test is now three files, `.github/check-self-test.sh` (`bin/check`), `check-fast-self-test.sh` (`bin/check-fast`) and `check-scripts-self-test.sh` (the small check scripts), which share `self-test-lib.sh` and all run in the `cross-tree` job.

## Amendment, 2026-12-28: a stale eval baseline alone lets a subagent stop

Superseded by the amendment of 2026-12-29.

A stale eval baseline fails `bin/check` until the main session runs the paid eval gate, so a subagent that changed a skill's cases could never show a green run. After a full run in which that is the only failure, `bin/check` now writes the tree hash to `check-eval-due` in the worktree's git dir, and `subagent-stop` accepts it like the green stamp. `bin/check` still exits non-zero and writes no green stamp, so what may merge does not change. The next full run drops the record first.

## Amendment, 2026-12-29: an outdated eval baseline only warns (#28)

[ADR 23](0023-skill-evals-run-daily-on-main.md) moves skill evals from each PR to a daily run on `main`, so a PR cannot be asked to refresh a baseline. That run is not built yet (it comes with later parts of #28); until then `main` is measured only by hand, when the user asks. When `validate` finds only outdated (stale) baselines, the `agents` job of `bin/check` prints them and passes, and in GitHub Actions adds a warning annotation naming them. Broken eval data still fails, and `validate` keeps its exit codes. A full run with only outdated baselines writes the green stamp.

`bin/check` no longer writes `check-eval-due`, and a full run removes one left behind. `subagent-stop` still accepts the record until a later part of #28 removes that code.
