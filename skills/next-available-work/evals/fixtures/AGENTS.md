# acme/shop — agent notes

Fictional repo. This file stands in for the repo-root
`AGENTS.md`; `git/main-tree.txt` lists the real one at the root.

## Agent skills

### Issue tracker

Issues live in this repo's GitHub Issues (`acme/shop`), worked with the `gh` CLI.

- **Status** is a `status:*` label, one per issue: `status:todo`, `status:in-progress`,
  `status:in-review`, `status:done`. Move an item by swapping the label with
  `gh issue edit <n> --remove-label status:<old> --add-label status:<new>`.
- **Current scope** is the open milestone `Sprint 14`. Items outside it, or with no
  milestone, are backlog.
- **Hierarchy**: work-breakdown parents (`CART-NN`, #101-#105) hold the implementable stories
  as sub-issues (`CART-NN-Tn`).
- **Dependencies** are not recorded as GitHub links. Each story carries a `## Dependencies`
  section with a **Blocked by:** line (work-breakdown IDs, not issue numbers) and a
  **Coordinates with:** line.
- **Branches** are `<type>/<issue-number>-<slug>`; commits are `type(#<issue>): description`.
