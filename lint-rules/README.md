# Lint rules

Global lint rules, run in place by homelab (see `docs/adr/0007`). A repo that vendors them needs:

- **TypeScript**: every rule is `language: tsx` and reaches `.ts` files only through `languageGlobs` in `sgconfig.yml` (`tsx: ["*.ts", "*.tsx"]`). Copy that block and the `ruleDirs` / `testConfigs` entries.
- **Rust**: `rust/clippy.toml` is the canonical clippy config; the repo-root `clippy.toml` symlinks to it, so plain `cargo clippy` finds it. Each crate copies `rust/lints.toml` as its `[lints.clippy]` table.
- **Ignores**: each rule's `ignores` list (`legacy/**`, `fixture-files/**`, build output) is homelab scope; edit it per repo. `typescript/check-suppression-reason.sh` repeats the same globs.
- **Non-ast-grep checks**: `rust/check-exact-versions.sh` (Cargo.toml), `typescript/check-suppression-reason.sh` (same-line `ast-grep-ignore`) and `markdown/check-inline-text.sh` (outside text typed into a command in skills and `docs/agents`) run from `bin/check`, each with a `-test.sh` self-test.
