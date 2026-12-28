# GitHub mechanics: threads, reply, resolve, re-request

Four things, four different shapes. None of them is the `POST
/pulls/{n}/reviews` call `pr-review` uses to submit a fresh review — that's
for opening a new review with new line comments. Everything here acts on
threads and reviewers that already exist.

## Fetching thread state (do this in step 1, not step 8)

REST's `/pulls/{pr}/comments` has no `is_resolved` field — that only exists
on GraphQL's `reviewThreads`, so this query is how you tell a thread nobody's
touched apart from one already resolved weeks ago, and how you tell "the
reviewer spoke last" apart from "I already replied." Fetch the *comments*
list, not just the first one:

```bash
gh api graphql -f query='
  query($owner:String!, $name:String!, $pr:Int!) {
    repository(owner:$owner, name:$name) {
      pullRequest(number:$pr) {
        reviewThreads(first: 100) {
          nodes {
            id
            isResolved
            comments(first: 20) {
              nodes { databaseId author { login } }
            }
          }
        }
      }
    }
  }' -f owner="$OWNER" -f name="$NAME" -F pr="$PR"
```

Paginate if a PR has more than 100 threads or a thread has more than 20
comments (rare, but a thread that long is worth reading in full regardless).
Match `comments.nodes[0].databaseId` back to the REST comment `id` you
already have (the thread root) to line this thread's `id` (`PRRT_...`) and
`isResolved` up with everything else you fetched in step 1. The *last*
entry's `author.login` is what tells step 3 whether the thread is still
waiting on the reviewer or on you.

## Replying into an existing thread

```bash
SLUG=<owner/repo> PR=<n> COMMENT_ID=<top-level comment id>
gh api "repos/$SLUG/pulls/$PR/comments/$COMMENT_ID/replies" \
  --method POST -F body=@<reply-file>
```

Write the reply with a file tool, into a file outside the checkout. A reply quotes code and other people's
words, which the shell would run or cut inside a quoted argument. Only `-F` reads the file:
`-f` posts the string `@<path>` itself.

`$COMMENT_ID` must be the **top-level** comment's `id` — the thread root, not
the newest reply. `in_reply_to_id` on a fetched comment tells you which is
which: a comment carrying it *is* a reply, and the value points at the root.
Replies to replies aren't supported by this endpoint, so always resolve back
to the root id before calling it.

Keep the reply short and concrete: what changed (commit or file:line), or the
one-sentence reason it wasn't. This is what the reviewer reads to decide
whether to look again — a vague "done" is nearly as unhelpful as no reply.

## Resolving a thread

There's no REST endpoint for this — it's GraphQL-only, and it needs the
thread's **node id** (`PRRT_...`) from the query above, not the REST comment
id. Resolve with that id directly — no need to re-fetch it:

```bash
gh api graphql -f query='
  mutation($threadId: ID!) {
    resolveReviewThread(input: { threadId: $threadId }) {
      thread { id isResolved }
    }
  }' -f threadId="$THREAD_ID"
```

**Reply before you resolve, not after.** A resolved thread with no reply
looks, to the reviewer, like it was dismissed rather than addressed — GitHub
collapses it and it's easy to miss that anything was said at all.

Only the PR author, a repo maintainer, or the reviewer who opened the thread
can resolve it. As the PR author addressing your own review, this should
always succeed; a permission error here means you're pointed at the wrong
PR or repo.

## Re-requesting a reviewer

Same endpoint GitHub uses for the original request — calling it again after a
review already came back is exactly what puts the "Re-request review" state
back on their queue and clears their "changes requested" badge on the PR:

```bash
gh api repos/$SLUG/pulls/$PR/requested_reviewers \
  --method POST -f "reviewers[]=$LOGIN" [-f "reviewers[]=$LOGIN2" ...]
```

Pass every reviewer being re-requested in one call — one call, one set of
notifications, rather than one call per person.

**Don't reach for `gh pr edit --add-reviewer`.** It hits the same underlying
endpoint but is meant for adding someone new to the PR; behaviorally it's
equivalent here, but `gh api` on the documented endpoint is the version worth
trusting to do exactly this and nothing else.

A re-request is not a comment and not an `@mention` — those don't change
`reviewDecision` or reset the reviewer's dashboard entry, they just add
noise. If `gh auth status` lacks the scope to call this endpoint, say so
plainly rather than substituting a comment and calling it done.

### Picking who to re-request

Take the reviews fetched in step 1, keep each reviewer's most recent
submission, and re-request the logins whose review this round is actually
responding to. Don't re-request:

- someone who only left an `APPROVED` review with nothing you needed to act
  on,
- someone currently listed under `requested_reviewers` who never actually
  reviewed (they're already in the queue; re-requesting them does nothing
  and may double-notify),
- a bot reviewer that doesn't accept re-requests the same way (check
  `user.type` on the review; if it 404s or no-ops, say so instead of
  treating silence as success).
