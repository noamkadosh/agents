# Verify contract and starter rules

`scaffold.sh`, beside this file, writes `bin/check`, `bin/check-fast`, `.github/workflows/ci.yml`
and, for TypeScript and Rust, the starter lint rules. It only creates what is absent. Your part
is what to pass it, all read from the repo:

```bash
bash <this skill's directory>/scaffold.sh plan --branch <default branch> \
  --job lint='pnpm run lint' --job test='pnpm run test' \
  --fast '*.ts *.tsx=pnpm exec eslint' \
  --setup 'corepack enable && pnpm install --frozen-lockfile'
```

- **`--job name=command`**, one per check the repo **already has**: a manifest script, a
  Makefile target, a CI step, a command its `AGENTS.md` names, or the stack's built-in test
  runner when the repo has tests. A check that would need a new tool or config is not one it
  has. Run each command once first and leave out, by name, any that needs secrets or a live
  service. One line each, chained with `&&`.
- **`--fast 'globs=command'`**, optional: the repo's per-file linters and format checks. The
  matching files are appended to the command, so it must accept file arguments. The globs are
  `case` patterns, so `*` also crosses `/`, and extensions are listed separately, with spaces
  and no commas.
- **`--setup command`**, one per step CI needs before the jobs run: toolchain and dependency
  install from the lockfile.

With no `--job` and no `bin/check`, a TypeScript or Rust repo still gets the starter rules, as
the single job `lint-rules`, and a `note:` that no tests run. Any other repo gets `no checks:` and
nothing is written: tell the user it has no verify contract until it has a check.

`plan` prints what `apply` with the same arguments does: `create` and `append` lines are the
changes, `keep` lines are files left as they are, and each `note:` line is work for the user
that goes into the report.

After `apply`, run `bin/check`. Starter rules often fail on existing code: report the findings
and leave the code and the rules as they are.
