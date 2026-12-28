# Writing to GitHub as an App

`as-agent` runs a command as one of the agents' GitHub Apps. **Without it on `PATH`**, run every
command with plain `git` and `gh`, dropping any `as-agent <role>` prefix, assign `@me`, say in one
line of the final report that the PR, push or post is under the user's own login, and skip the
rest.

With it, every write to an agent's PR goes through it: push, `gh pr create`, `gh pr edit`,
replies, thread resolves and re-requests as `as-agent author`, review posts as
`as-agent reviewer`. Reads stay plain.

- **A failed `as-agent` call stops the run.** Report its error. Plain `git` or `gh` would act as
  the user, and a PR opened that way is one they can't approve.
- **Fallback.** Where the App isn't installed or configured, `as-agent` runs the command as the
  user and says so on stderr. Carry on, with that same line in the final report.
- **Assignee:** an App has no `@me`. Run `as-agent whoami` and assign its `.user`.
- **Whose PR:** it is an agent's when its `author.login` is the `app/<slug>` line of
  `~/.claude/skills/pr-overview/scripts/my-authors.sh`. If that script fails, stop. An `error` in
  `whoami` on the role you are using is a failed `as-agent` call.
- **Forks:** every `gh` write needs `-R <parent>`. **Stacks:** `gh stack link` still runs as the user.
