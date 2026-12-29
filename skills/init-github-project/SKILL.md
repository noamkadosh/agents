---
name: init-github-project
description: Set up a GitHub repo for our agent workflow — tracker config, labels, issue and PR templates, merge settings, a default-branch ruleset, the verify contract (bin/check and a ci workflow) and starter lint rules. Run once per repo.
disable-model-invocation: true
---

# Init GitHub project

Bring one GitHub repo onto our workflow: Matt Pocock's engineering skills configured for
GitHub Issues, plus the labels, issue and PR templates, merge settings, branch ruleset and verify
contract our skills assume. Every step is **idempotent**: compare live state to the target and change only what differs,
so a re-run on a configured repo changes nothing.

## 1. Preflight

All of these must hold; on the first that fails, stop and say what is missing:

- `gh auth status` succeeds.
- `gh repo view --json nameWithOwner,isFork,viewerPermission,defaultBranchRef` resolves
  from this directory, `isFork` is false, and `viewerPermission` is `ADMIN`.
- The repo has a default branch (an empty repo has none: push a first commit).

Report the repo and its default branch in one line.

## 2. Configure the tracker

`setup-matt-pocock-skills` is user-invoked, so the Skill tool will not resolve it: read
`~/.agents/skills/setup-matt-pocock-skills/SKILL.md` and follow it. Its answers here are
fixed, so offer them as the recommendation in each section: **GitHub** as the tracker,
**yes** to the default triage labels, **single-context** domain docs. It writes the
`## Agent skills` section and `docs/agents/`, and creates the missing triage labels.

Done when `docs/agents/issue-tracker.md` and `docs/agents/triage-labels.md` exist and
`gh label list --limit 200` shows all five triage labels (the default stops at 30).

## 3. Draft the GitHub changes

Read live state and build one table of **current → target**, listing only rows that
differ:

| Area | Target |
|---|---|
| Label | `needs-grilling`, color `c5def5`, description "Logged idea, not yet grilled; feature-development picks it up" |
| Label | `follow-up`, only when absent: color `fef2c0`, description "Known work left over from a PR, issue or review" |
| Label | `bug`, only when absent: color `d73a4a`, description "Something isn't working" |
| `docs/agents/triage-labels.md` | the `needs-grilling` paragraph below, before the line starting "When a skill mentions a role". It replaces an older version that names only `needs-grilling` |
| `.github/pull_request_template.md` | this skill's [`pull_request_template.md`](pull_request_template.md), a copy of homelab's. An existing template that differs is shown as a diff, and replacing it is its own yes/no in the approval |
| `.github/ISSUE_TEMPLATE/` | `bug.md`, `idea.md` and `follow-up.md` from this skill's [`ISSUE_TEMPLATE/`](ISSUE_TEMPLATE/), copies of homelab's. One of these that exists and differs is handled like a differing PR template: a diff and its own yes/no. Other templates there stay; name any that covers the same kind of issue, such as `bug_report.md`, so the user can remove it |
| `docs/agents/issue-tracker.md` | the issue templates line below, after the "Create an issue" line |
| `.claude/agent-guard.toml` | only when absent: this skill's [`agent-guard.toml`](agent-guard.toml), a commented file of example `deny`/`ask` rules (deploy, `terraform apply`, prod `kubectl`). An existing file is left as it is |
| Merge methods | squash only: `allow_squash_merge` true, `allow_merge_commit` and `allow_rebase_merge` false |
| Squash commit | `squash_merge_commit_title` `PR_TITLE`, `squash_merge_commit_message` `PR_BODY` |
| Branches | `delete_branch_on_merge` true |
| Ruleset | an active branch ruleset on `~DEFAULT_BRANCH` with rules `deletion` and `non_fast_forward` and no bypass actors, so the rules bind admins and the agents acting as them too |
| Verify contract and starter rules | only when absent: one row per `create` and `append` line of `scaffold.sh plan`, the files under `lint-rules/` sharing one. Read [`verify-contract.md`](verify-contract.md) before running it |
| Required check | only when the repo **has a `ci` check**: a `required_status_checks` rule in that ruleset requiring `ci` with `integration_id` `<ci-app-id>`. A `ci` already required with no `integration_id`, or another App's, differs: any App could post an unpinned one |

Then read [`merge-rules.md`](merge-rules.md), on every run: add its rows where the repo
qualifies, and say why where it doesn't. Only those rows touch `allow_auto_merge`.

Read the labels with `gh label list --limit 200`, the settings with `gh api repos/{owner}/{repo}` and the rulesets with
`gh api repos/{owner}/{repo}/rulesets`, opening each to check its rules. An existing
ruleset that already covers the default branch with both rules and no bypass actors
satisfies the Ruleset row. One with bypass actors differs only in that.

The repo **has a `ci` check** when a check run named exactly `ci` appears on the head
commit of the default branch or of one of the last few merged or open PRs
(`gh api repos/{owner}/{repo}/commits/<sha>/check-runs --jq '.check_runs[] | [.name, .app.id, .app.slug] | @tsv'`).
`<ci-app-id>` is the `.app.id` of that check run: 15368 for GitHub Actions, another number when
another CI App posts it. If more than one App posted a `ci`, keep an existing pin that matches
one of them, else ask which to require. A `ci` already required with no `integration_id` and no
`ci` check run to read one from gets no row: report it as unpinned.
GitHub can only require a check that has already run, so a workflow file with no run yet
does not count, including one this run creates. With no `ci` check, there is no Required check
row.

The `needs-grilling` paragraph:

```markdown
Two more labels sit outside triage. `log-idea` files the user's own ungrilled ideas with
`needs-grilling`; `feature-development` removes it once the spec is approved. `follow-up`
marks known work left over from a PR, issue or review. Triage never applies either, and
`/triage` leaves items carrying one alone: they are already accepted, and an idea is just
not yet sharpened.
```

The issue templates line:

```markdown
- **Issue templates**: a new bug, idea or follow-up starts from the matching file in `.github/ISSUE_TEMPLATE/`. Fill in its sections and delete the comments, the front matter and any optional section left empty. Pass the result with `--body-file` and the front matter's labels with `--label`, since `gh` adds neither to a body you supply. Specs, implementation tickets and wayfinder issues keep their own formats.
```

## 4. One approval, then apply

Show the table and ask once whether to apply it. The guard also asks before each ruleset and
merge-setting write; expect that once per write. On yes:

```bash
gh label create needs-grilling --color c5def5 \
  --description "Logged idea, not yet grilled; feature-development picks it up"
gh label create follow-up --color fef2c0 \
  --description "Known work left over from a PR, issue or review"
gh label create bug --color d73a4a --description "Something isn't working"
gh api --method PATCH repos/{owner}/{repo} \
  -F allow_squash_merge=true -F allow_merge_commit=false -F allow_rebase_merge=false \
  -f squash_merge_commit_title=PR_TITLE -f squash_merge_commit_message=PR_BODY \
  -F delete_branch_on_merge=true
gh api --method POST repos/{owner}/{repo}/rulesets --input - <<'EOF'
{"name": "Main", "target": "branch", "enforcement": "active",
 "conditions": {"ref_name": {"include": ["~DEFAULT_BRANCH"], "exclude": []}},
 "rules": [{"type": "deletion"}, {"type": "non_fast_forward"}<, REQUIRED_CI>],
 "bypass_actors": []}
EOF
```

`<, REQUIRED_CI>` is present only with a Required check row:

```json
, {"type": "required_status_checks", "parameters": {"strict_required_status_checks_policy": false,
   "required_status_checks": [{"context": "ci", "integration_id": <ci-app-id>}]}}
```

When a ruleset already covers the default branch, change it in place instead: `GET` it, set
`bypass_actors` to `[]`, add the missing rules and required checks, set `integration_id` on the
existing `ci` entry when the Required check row is present, loosen nothing, and `PUT` the whole
ruleset back to `repos/{owner}/{repo}/rulesets/<id>`.

Run only the commands for rows in the table (`gh label edit` for a `needs-grilling` that exists
but differs), then edit `triage-labels.md` and
`issue-tracker.md`, copy the PR template into `.github/` and the issue templates into
`.github/ISSUE_TEMPLATE/`, leaving out any replacement the user declined, and, when the row is present, copy `agent-guard.toml` to
`.claude/agent-guard.toml`, then run `scaffold.sh apply` with the arguments you planned with.
A failure is
reported with its output and the rest still run; a ruleset on a private repo can fail for
lack of a paid plan, which is the user's call, not a retry.

## 5. Verify and report

Re-read every changed setting, label and ruleset and confirm it matches the target. Report
what changed, what was already in place, and anything that failed, including `bin/check` and the
script's `note:` lines. The file edits are
left uncommitted for the user to ship through their usual branch and PR.

End on the next step: the one `merge-rules.md` names for a row still waiting. With no `ci`
check: get CI running as one check named `ci` (ship the new workflow, or add one where none
was written), then re-run this skill to make it required.
