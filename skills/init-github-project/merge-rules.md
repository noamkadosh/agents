# Merge rules

With these, GitHub merges an agent's PR by itself once `ci` passes, the reviewer App's
`agent-review` passes and the user approves.

## Whether the repo qualifies

All three, with `<user>` the login from `gh api user --jq .login`:

- The user owns it: `gh repo view --json owner --jq .owner.login` is `<user>`.
- It has a `ci` check.
- Both Apps are installed on it: `as-agent whoami`, run in the repo, shows
  `"installed": true` for `author` and `reviewer`. A missing `as-agent`, an `error` or `false`
  is not installed (homelab's `docs/github-apps.md`, "Add another repo").

Otherwise add none of the rows below and report what is missing. Rules, `CODEOWNERS` and
auto-merge already there stay; report an auto-merge that is on, since these rules don't back it.

## Rows

| Area | Target | In the table |
|---|---|---|
| Approval rule | a `pull_request` rule with `required_approving_review_count` 0, `require_code_owner_review` true and `dismiss_stale_reviews_on_push` true | at once |
| `.github/CODEOWNERS` | `* @<user>` | when neither the default branch nor the checkout has a `CODEOWNERS` in `.github/`, the root or `docs/` |
| Review check | `agent-review` with `integration_id` 6382191 among the required checks | once it has been posted here |
| Auto-merge | `allow_auto_merge` true | when the Approval rule and Review check are each live or in this table, and the default branch's `CODEOWNERS` already makes `<user>` the only owner of every path |

The approval rule goes first because it only adds a gate. Auto-merge goes last, so no run of
this skill leaves it on with a gate missing.

`agent-review` has been posted when this counts above 0 for the head of the default branch or
of a recent merged or open PR, whatever the check concluded:

```bash
gh api 'repos/{owner}/{repo}/commits/<sha>/check-runs?check_name=agent-review&app_id=6382191' \
  --jq .total_count
```

An existing setting that is stricter than the target stays, such as a higher approval count:
change only what falls short and report the difference. Never edit an existing `CODEOWNERS`:
when it leaves a path without an owner or gives one to anyone else, report those lines and leave out Auto-merge.
An auto-merge already on while a gate is missing stays on; report it.

With the rows, tell the user: a PR under their own login merges **without an approval** once
its checks pass, and once `agent-review` is required every open PR needs that check.

## Apply

The approval rule goes in the ruleset's `rules`:

```json
{"type": "pull_request", "parameters": {"required_approving_review_count": 0,
  "require_code_owner_review": true, "dismiss_stale_reviews_on_push": true,
  "require_last_push_approval": false, "required_review_thread_resolution": false}}
```

The review check is `{"context": "agent-review", "integration_id": 6382191}`, added beside
`ci`, which keeps the `integration_id` `SKILL.md` gives it, in the `required_status_checks`
list. Write `CODEOWNERS` with the other files. Switch auto-merge on last, only after re-reading the ruleset shows the two rules:

```bash
gh api --method PATCH repos/{owner}/{repo} -F allow_auto_merge=true
```

## Still waiting

Report each row left out with how to get it, then run this skill again:

- Review check: review an open PR and record it; `pr-loop record` posts `agent-review`. The
  PR that ships `CODEOWNERS` will do.
- Auto-merge: merge the `CODEOWNERS` PR.
