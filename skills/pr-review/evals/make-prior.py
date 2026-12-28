#!/usr/bin/env python3
"""Turn a captured review into the prior state a re-review would find.

    make-prior.py <captured-review.json> <out-dir> --head <sha> [--current <sha>]

Writes prior-comments.json and prior-reviews.json, which the mock serves via
MOCK_GH_PRIOR and MOCK_GH_PRIOR_REVIEWS. Both are needed: line comments alone let
a re-review dedupe findings but not footnotes, and a run that reads only the
comments will resend every body note it already sent.

--head is the SHA the review was posted against: it becomes every comment's
`original_commit_id` and the review's `commit_id`. The skill detects a moved PR by
comparing `original_commit_id` with the current `headRefOid`, so for a re-review
after a push build the prior state with the SHA of the *first* feature commit and
let the fixture's head be a later one (setup-fixture.sh --fix). --current sets the
comments' `commit_id` (GitHub re-attaches a surviving comment to the newer commit);
it defaults to --head.
"""

from __future__ import annotations

import argparse
import json
import os
import re


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("captured")
    ap.add_argument("out_dir")
    ap.add_argument("--head", required=True, help="the SHA comments were posted at")
    ap.add_argument("--current", help="commit_id the comments are attached to now "
                    "(default: --head)")
    a = ap.parse_args()

    pay = json.load(open(a.captured))
    os.makedirs(a.out_dir, exist_ok=True)

    current = a.current or a.head
    comments = []
    for i, c in enumerate(pay.get("comments") or [], start=100):
        line = c.get("line")
        comments.append({
            "id": i,
            "pull_request_review_id": 1,
            "in_reply_to_id": None,
            "path": c["path"],
            "line": line,
            "original_line": line,
            "side": c.get("side", "RIGHT"),
            "start_line": c.get("start_line"),
            "original_start_line": c.get("start_line"),
            "body": c["body"],
            "commit_id": current,
            "original_commit_id": a.head,
            "user": {"login": "reviewer"},
            "created_at": "2026-08-27T10:00:00Z",
            "html_url": f"https://github.com/acme/fixture-repo/pull/901#discussion_r{i}",
        })

    # The body is reused from an earlier review that named its own SHA in prose.
    # Left alone, the prior review says "Reviewed <other-sha>" while its commit_id
    # says something else -- a fixture inconsistency that reads as a real drift
    # signal and wastes a run's time. Rewrite it to agree.
    body = re.sub(r"(?<=Reviewed )`?[0-9a-f]{7,40}`?", f"`{a.head[:7]}`",
                  pay.get("body", ""), count=1)

    reviews = [{
        "id": 1,
        "state": "CHANGES_REQUESTED" if pay.get("event") == "REQUEST_CHANGES"
        else "COMMENTED",
        "body": body,
        "commit_id": a.head,
        "user": {"login": "reviewer"},
        "submitted_at": "2026-08-27T10:00:00Z",
        "html_url": "https://github.com/acme/fixture-repo/pull/901#pullrequestreview-1",
    }]

    for name, data in (("prior-comments.json", comments),
                       ("prior-reviews.json", reviews)):
        with open(os.path.join(a.out_dir, name), "w") as fh:
            json.dump(data, fh, indent=2)

    print(f"{len(comments)} prior comments, review state={reviews[0]['state']}, "
          f"original_commit_id={a.head[:7]}")


if __name__ == "__main__":
    main()
