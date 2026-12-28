# 7. Code-visible corrections become lint rules

- Status: accepted
- Date: 2026-12-21
- Context: #953; enforced through the verify contract in [ADR 6](0006-verify-contract-bin-check-and-check-fast.md).

## Context

When an agent was corrected, the correction ended in auto-memory or an `AGENTS.md` line: paid for in context every session, binding only on the agent, and easy to miss. The global `AGENTS.md` already ranked "lint rule, type, test" as the best home, but its candidate step only offered hooks, skills and `AGENTS.md` entries. TypeScript had no linter at all; `tsc` was the only gate, and clippy ran in no gate.

## Decision

- **A correction a tool could see in the code becomes a lint rule with a test.** Judgement calls (design before UI, comment policy) stay as prose. The rule is still a candidate: offered, and written only on the user's yes.
- **ast-grep for syntax rules, the stack's native linter where it already covers the rule.** TypeScript and JSON rules are ast-grep, each shipping one snippet it must flag and one it must allow. Rust uses clippy's own lints. Rules that need type information wait for a type-aware linter; none is installed.
- **No baseline.** A rule fails on existing code as well as new code, so the PR that adds it fixes every current violation or annotates it.
- **Every suppression carries a reason**, enforced by a rule of its own: `ast-grep-ignore: <rule-id> -- <reason>`, `@ts-expect-error -- <reason>`, and in Rust `#[expect(<lint>, reason = "…")]`. `@ts-ignore` and `#[allow]` are banned. A bare `ast-grep-ignore` silences every rule on its line, so the reason rule is not optional.
- **Global rules have one canonical home, `lint-rules/<stack>/`.** Homelab runs them in place; the agents module installs them to `~/.agents/lint-rules` for other repos to copy. A repo's `sgconfig.yml` cannot reference `~`, and CI runners have no `~/.agents`, so other repos vendor the rules rather than point at them.
- **Starter rules are on from day one** for each stack, because every agent makes these mistakes without being corrected first: TypeScript bans explicit `any`, double casts, `@ts-ignore` and non-null assertions, tests included; Rust bans `unwrap`, `expect`, `panic`, placeholder and debug macros, undocumented `unsafe`, and reasonless `#[allow]`, with `unwrap` and `expect` allowed in tests, where they fail at the line that broke.
- **Rules run inside the verify contract**: an `ast-grep` and a `clippy` job in `bin/check`, path-gated in CI, and `bin/check-fast` scans each edited `.ts`/`.tsx` file.

## Consequences

- Plain `as T` casts and numeric `as` in Rust stay allowed; removing redundant ones needs a type-aware linter, a follow-up.
- Other repos get the starter rules only once `init-github-project` scaffolds `bin/check` per stack (the ADR 6 follow-up), so the prose they replace stays in the global `AGENTS.md` until then.
- Clippy lints live in each crate's `Cargo.toml`, which cannot include a shared file, so each crate carries a copy of the canonical table.

## Update 2026-12-22

`init-github-project` now scaffolds `bin/check` in other repos and vendors the TypeScript and Rust starter rules into them (#957), so this is no longer a follow-up.

## Amendment, 2026-12-26: Rust limits function length and flags, not file length

Clippy denies functions over 100 lines, and more than three `bool`s in a struct or a parameter list, tests included (#1037).

A file length limit was rejected for Rust. A file is usually a module, and so the privacy boundary: cutting one to meet a count makes private helpers visible to its siblings. Length also picks the wrong files. The longest one exposed 1 of its 20 functions, while a shorter one exposed 10 items. The 996-line file that prompted the idea held a 147-line function, which the function limit catches.
