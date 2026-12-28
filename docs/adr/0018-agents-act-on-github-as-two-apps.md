# 18. Agents act on GitHub as two Apps

- Status: accepted
- Date: 2026-12-24
- Context: #1069, part of #956.

## Context

Agents used the user's own GitHub login. Every PR was therefore the user's, and GitHub doesn't let an author approve their own PR, so no rule could require the user's approval. #956 needs that rule before anything merges without the user.

## Decision

- **Two private GitHub Apps.** The author pushes, opens PRs and replies. The reviewer posts reviews. One actor never vouches for its own work on GitHub.
- **One command runs `gh` and `git` as an App.** It gets a token for one repo, valid for at most an hour, passes it to that command only, and never prints it. Skills and tools go through it instead of handling tokens.
- **Without the Apps, the user's login is used, and the command says so.** An App that is set up but fails is an error, never a silent return to the user's login: that would open a PR the user can't approve.
- **Commits keep the user as author.** Only what happens on GitHub changes hands.

## Considered options

- **A second user account.** It behaves like a person, so less has to change, but it needs a long-lived token with broad access.
- **One App for both roles.** Less setup, but a required review check would come from the author of the PR.

## Consequences

- **This is attribution, not protection.** Agents on the user's machine can still read the keys and use the user's admin login. Keeping them from it needs a place without those credentials (#977).
- A git hook or alias that runs under an App can read its token.
- A squash merge takes the PR's author, so commits on `main` show the App, with the user as co-author.
- Apps have no `@me` and can't ask GitHub who they are, so skills ask the command which logins are the user's.
- The author App may change workflow files. A pushed workflow can run before the user approves the PR, as it could under the user's login.
