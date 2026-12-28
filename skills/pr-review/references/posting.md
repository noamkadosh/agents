# Posting the review

Read this before the first `gh api` call. The failure modes here are unforgiving:
a review either lands whole or 422s whole, and a malformed anchor takes the entire
submission down with it.

## One atomic review, not a pile of comments

Everything goes through a single call:

```
POST /repos/{owner}/{repo}/pulls/{pull_number}/reviews
```

The tempting alternative — `POST /pulls/{n}/comments` once per finding — is worse
in a way that only shows up on the author's end: each standalone comment becomes
its own review event, so eight findings arrive as eight separate notifications and
eight entries in the PR timeline, with no shared summary and no review status. One
call means one notification, one body, one `REQUEST_CHANGES`.

It also means one atomic failure, which is why anchors get computed first.

## The payload

`gh api -f` cannot express a nested array, so build the JSON with `jq` and pass it with
`--input`. Comment text quotes the diff and a path is a stranger's file name, so neither is typed
into the shell or the jq program. Make a folder outside the checkout with `mktemp -d` and note
the path it prints: a shell variable does not last to your next command. With a file tool, write
there each body and each comment's path to its own file, and the payload's shape to `review.jq`:

```jq
{
  commit_id: $sha,
  event: "REQUEST_CHANGES",
  body: $summary,
  comments: [
    {path: ($p1 | rtrimstr("\n")), line: 214, side: "RIGHT", body: $c1}
  ]
}
```

```bash
d=<folder> HEAD_SHA=<headRefOid from step 1> SLUG=<owner/repo> PR=<n>
jq -n --arg sha "${HEAD_SHA:?}" --rawfile summary "$d/summary.md" \
  --rawfile p1 "$d/p1.txt" --rawfile c1 "$d/c1.md" \
  -f "$d/review.jq" > "$d/review.json" &&
gh api "repos/$SLUG/pulls/$PR/reviews" --input "$d/review.json" --jq '.html_url'
```

`summary.md` holds the summary, the footnote and the Not anchorable section. `rtrimstr` drops
the newline a file tool may add, which a path must not keep.

**Set `commit_id` explicitly** to the `headRefOid` you captured. It defaults to
the latest commit, so omitting it means a push that lands mid-review silently
re-anchors your comments against code you never read.

### Fields a review comment accepts

`path` and `body` are required. Then `line`, `side`, `start_line`, `start_side` —
and `position`, which is deprecated and should not be used; it counts offsets into
the diff rather than file lines, and it is the reason older scripts break whenever
a hunk moves.

- **`side`** is `RIGHT` for the post-image (added and context lines) and `LEFT` for
  the pre-image (removed lines). A finding about deleted code needs `LEFT`, and
  `pr_anchors.py` corrects this when it can tell.
- **Multi-line** comments set `start_line` + `line` (and optionally `start_side`),
  where `start_line` is the first line of the range. Both ends must be anchorable.
  Worth using when the defect *is* the shape of a block rather than one line.

**`subject_type` is not available here.** It accepts `line` or `file` on the
standalone `POST /pulls/{n}/comments` endpoint only — the reviews endpoint's
`comments` array does not take it. So a genuinely file-scoped finding ("this whole
new module duplicates `lib/scope`") goes in the review body by default. Posting it
as a standalone `subject_type: file` comment is a real option, but it costs the
atomicity above, so spend it only when the finding is truly about the file as a
whole and reads badly as a body bullet.

## Replying into an existing thread

On a re-review, a sharper version of a point already raised belongs *under* that
point, not beside it:

```bash
SLUG=<owner/repo> PR=<n> COMMENT_ID=<top-level comment id>
gh api "repos/$SLUG/pulls/$PR/comments/$COMMENT_ID/replies" \
  --method POST -F body=@<reply-file>
```

Write the reply with a file tool, into a file outside the checkout. A reply quotes code and other people's
words, which the shell would run or cut inside a quoted argument. Only `-F` reads the file:
`-f` posts the string `@<path>` itself.

`$COMMENT_ID` is the `id` of the **top-level** comment in the thread. Replies to
replies are not supported, so when a thread already has replies, target the
original comment's id rather than the newest one — `in_reply_to_id` on a fetched
comment tells you which is which: a comment carrying it *is* a reply, and the
value points at the thread root.

This is the one place a standalone comment call is right. It is not a review, so
it doesn't fragment anything — a thread reply is exactly what it looks like.

## Suggestion blocks

GitHub renders this as a one-click commit:

````
```suggestion
const next = Math.max(0, index - 1);
```
````

The replacement applies to exactly the anchored line range, so the block must
contain the *whole* replacement for those lines — including indentation, and
including lines you are not changing if they fall inside the range. Half a
statement in a suggestion block produces a commit that does not compile.

Use one only when the fix is mechanical and certain. For anything requiring a
judgement call, prose is more honest: a suggestion block implies "this is the
fix", and being wrong there costs more than being vague.

## When it 422s

A 422 is validation, and the message names the cause. The four you will actually
see:

| Message contains | Cause | Fix |
| --- | --- | --- |
| anything naming *your own pull request* | Self-review (see below) | Resubmit with `event: COMMENT`, keeping `comments` unchanged. Tell the user the blocking flag was dropped and why |
| `line must be part of the diff` / `pull_request_review_thread.line` | Anchor outside a hunk | Re-run `pr_anchors.py`; the finding almost certainly belongs in the `body` tier |
| `path` … `not part of the pull request` | File not in the diff, or a stale path | Move to the body |
| `for 'properties/event'` | Bad event value | Only `APPROVE`, `REQUEST_CHANGES`, and `COMMENT` are valid; omitting `event` creates a `PENDING` draft |

### On self-review specifically

GitHub documents that *"Pull request authors cannot approve their own pull
requests"*, and `APPROVE` is never something this skill sends anyway. Whether
`REQUEST_CHANGES` is blocked by the same rule is **not** documented in the REST
reference, so do not hard-code an expected message: match the 422 loosely on
"your own pull request" and degrade. Either way the handling is identical, and
either way the user needs to be told the review is not gating the merge.

If a run establishes the actual behaviour one way or the other, that is worth
writing down here — it turns a defensive branch into a known one.

Recover by fixing the payload, not by dropping to per-comment posting. If a
finding cannot be anchored, the body tier exists for exactly that — the finding
still reaches the author, just without a gutter marker.

**Never retry a 422 unchanged.** And check before retrying at all: a submission
that errored after partially registering would double-post on retry, so
`gh api repos/$SLUG/pulls/$PR/reviews --jq '.[-1].submitted_at'` first.

## Verifying it landed

The response's `html_url` is the review. Report it. A review described as posted
without a URL is indistinguishable from one that failed silently, and the two
have very different consequences for whoever is waiting on the merge.

```bash
gh pr view "$PR" --json reviewDecision,reviews --jq '.reviewDecision'
```

`REVIEW_REQUIRED` after a `COMMENT`-event submission is expected, not a failure —
a comment review does not gate the merge. That is exactly the degrade the
self-review path takes, and the reason it has to be stated out loud.
