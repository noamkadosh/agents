# Set up the two GitHub Apps

Agents act on GitHub as two private Apps of yours, an **author** and a **reviewer**
([ADR 18](adr/0018-agents-act-on-github-as-two-apps.md)). `as-agent` reads each
App's ID from the home config and its private key from a sops secret. Until both are there,
and on repos where an App isn't installed, agents act as you.

Never paste a private key into a chat or an issue. You run every step here yourself.

The commands are for a NixOS machine whose configuration is in the homelab repo, and start in its
`systems/framework16` in a checkout on a branch,
so that the encrypted file and the IDs go through a pull request.

## 1. Create each App

On github.com: your picture, **Settings**, **Developer settings**, **GitHub Apps**,
**New GitHub App**. Do this twice.

| Field | Author | Reviewer |
| --- | --- | --- |
| GitHub App name | `<your-login>-author` | `<your-login>-reviewer` |
| Homepage URL | `https://github.com/<your-login>` | the same |
| Webhook, **Active** | cleared | cleared |
| Where can this GitHub App be installed? | **Only on this account** | **Only on this account** |

Names are unique across GitHub and at most 34 characters; pick another if one is taken. The
App shows up on a PR as its name with `[bot]`. Leave every other field as it is.

Under **Permissions**, **Repository permissions**, set exactly these. `as-agent` asks for each
of them by name, so a missing one fails with a 422.

| Repository permission | Author | Reviewer |
| --- | --- | --- |
| Actions | Read-only | No access |
| Checks | Read-only | Read and write |
| Contents | Read and write | Read-only |
| Issues | Read and write | No access |
| Metadata | Read-only (set by GitHub) | Read-only (set by GitHub) |
| Pull requests | Read and write | Read and write |
| Workflows | Read and write | No access |

No organization or account permissions, and no **Administration**. Click **Create GitHub App**.

## 2. For each App: note the ID, get a key, install it

On the App's settings page (**Developer settings**, **GitHub Apps**, **Edit**):

1. Note the **App ID**, a number near the top of **General**. It isn't a secret.
2. Under **Credentials**, **Key pairs**, click **New key** (on some accounts: **Private keys**,
   **Generate a private key**, on **General**). A `.pem` file downloads.
3. Click **Install App**, then **Install** next to your account. Choose **Only select
   repositories**, pick `homelab`, and click **Install**.

## 3. Encrypt both keys

Put the two downloaded file names into this command. It reads the `.pem` files directly and
writes only the encrypted result, using the recipient in `.sops.yaml`.

```sh
jq -n \
  --rawfile author ~/Downloads/AUTHOR.private-key.pem \
  --rawfile reviewer ~/Downloads/REVIEWER.private-key.pem \
  '{"as-agent": {"author-key": $author, "reviewer-key": $reviewer}}' |
  nix shell nixpkgs#sops -c sops encrypt --filename-override secrets/as-agent.yaml \
    --input-type json --output-type yaml --output secrets/as-agent.yaml
git add -f secrets/as-agent.yaml
```

`-f` is needed because `.gitignore` covers `secrets/`. The add itself matters: a flake doesn't see an untracked file, and the secrets are declared only
once the file is there. The file needs both keys; with one missing, the build fails.

## 4. Set the App IDs

In `home/noam/default.nix`, inside `homelab.agents.asAgent`:

```nix
author.appId = 1234567;
reviewer.appId = 2345678;
```

An App is on only with both its ID and its key. With one of the two, the rebuild warns and
agents act as you in that App's place.

The IDs are also written out elsewhere, so a new App means changing each of these:

| File | IDs |
| --- | --- |
| `systems/framework16/home/noam/default.nix` | both |
| `pr-loop/src/commands/auto_merge.rs` | author |
| `pr-loop/src/checks.rs` | reviewer |
| `.github/workflows/update-claude.yml` | both |
| `skills/init-github-project/merge-rules.md` | reviewer |

`pr-loop/tests/cli/` repeats both, and repos whose rules already require
`agent-review` name the reviewer's ID in their ruleset.

## 5. Rebuild and check

```sh
sudo nixos-rebuild switch --flake .#framework16
as-agent whoami
```

`whoami` prints your login and both App logins, each with `"installed": true` for this repo. A
role whose App fails has an `"error"` there saying why.
Once it does, delete the downloaded files and commit:

```sh
rm ~/Downloads/AUTHOR.private-key.pem ~/Downloads/REVIEWER.private-key.pem
```

## 6. Give the scheduled Claude update the keys

The `update-claude` workflow opens its PR as the author App and posts `agent-review` as the
reviewer App, so GitHub needs both keys too. They go in an environment that only `main` can use,
so that a workflow on another branch can't read them. Do this before its first run.

1. On the `homelab` repo: **Settings**, **Environments**, **New environment**, name it
   `agent-apps`, **Configure environment**. If `agent-apps` is already listed, a run of the workflow
   may have created it without a branch limit: open that one, and set the limit before storing a key.
2. Under **Deployment branches and tags**, choose **Selected branches and tags**, **Add
   deployment branch or tag rule**, enter `main`, **Add rule**. Add no other rule.
3. Store both keys from the files step 5 decrypted. `gh` reads each from the file, so it is
   never shown:

   ```sh
   gh secret set AUTHOR_APP_PRIVATE_KEY --env agent-apps < /run/secrets/as-agent/author-key
   gh secret set REVIEWER_APP_PRIVATE_KEY --env agent-apps < /run/secrets/as-agent/reviewer-key
   gh secret list --env agent-apps
   ```

4. Run it once and check that it passes: `gh workflow run update-claude.yml`, then `gh run watch`.
5. Delete the token the workflow used before. First the secret:

   ```sh
   gh secret delete CLAUDE_CODE_UPDATE_TOKEN
   ```

   Then the token itself: your picture, **Settings**, **Developer settings**, **Personal access
   tokens**, find the one made for this workflow, **Delete**.

The workflow leaves auto-merge off until the repo allows it and `main` requires `ci`,
`agent-review`, your approval and the dismissal of stale approvals.
An update PR that was opened with the old token is under your login: close it, and the next run
opens a new one.

## Add another repo

Install both Apps on a repo together: with one, half of a pull request's writes are yours. For
each App: **Settings**, **Applications**, **Installed GitHub Apps**, **Configure**, add the
repo under **Repository access**, **Save**. Check with `as-agent whoami` inside that repo.
Nothing to rebuild.

## Replace a key

1. Generate a new key for the App (step 2). GitHub won't delete the only key, so this comes first.
2. Write it over the old one, naming `author-key` or `reviewer-key`:

   ```sh
   jq -Rs . ~/Downloads/NEW.private-key.pem |
     nix shell nixpkgs#sops -c sops set --value-stdin secrets/as-agent.yaml '["as-agent"]["author-key"]'
   ```

3. Rebuild, check with `as-agent whoami`, and commit `secrets/as-agent.yaml`.
4. Store the new key for the Claude update too (step 6.3, the line for that App).
5. Delete the old key on the App's settings page, and the downloaded `.pem`.

If a key leaked, delete it on GitHub as soon as the new one exists, before anything else.

## Turn an App off

The scheduled Claude update fails on `homelab` while either App is off there.

- **On one repo:** **Configure** the installation (as above) and remove the repo. Agents act
  as you there again.
- **Everywhere, for now:** **Configure**, **Uninstall**. Do not use **Suspend** for this:
  `as-agent` treats a suspended App as broken and stops with an error.
- **For good:** remove its `appId` from `home/noam/default.nix` and rebuild, then delete the
  App under **Developer settings**, **GitHub Apps**, **Advanced**. The rebuild warns that its
  `keyFile` has no `appId`. To drop both Apps without warnings, remove both IDs and
  `git rm secrets/as-agent.yaml`.

## When `as-agent` fails

| Error | Check |
| --- | --- |
| 401 | the App ID and the key belong to the same App |
| 403 | the App isn't suspended on the installation (**Configure**); if not, you are rate limited, so wait |
| 404 | the App ID is right, and the App is still installed |
| 422 | the permissions match the table. After changing them, approve the request on the installation (**Configure**) |
| no github.com repo found | you are in a checkout with a github.com `origin`, or name one: `-R owner/name` for `gh`, `GH_REPO=owner/name` for `gh api`, `git -C <checkout>` for `git` |
| this command could reach github.com | `origin` is on another host: name the GitHub repo with `-R owner/name` (`GH_REPO=owner/name` for `gh api`), or push by naming its remote |
| renamed to another name | run the `git remote set-url` command the error prints, or set `origin` to the new name |
| refused: as an App, git reaches only … | the App's token is for one repo: push anywhere else yourself |
| gh could not say who you are | `gh auth status`, then `gh auth login` |
| permission denied on the key | the rebuild finished and you are logged in as `noam` |
