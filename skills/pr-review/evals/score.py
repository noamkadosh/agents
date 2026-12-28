#!/usr/bin/env python3
"""Score a captured review payload against the fixture answer key.

    score.py captured-review.json [--key answer-key.json] [--anchors anchors.json]

Recall is how many planted defects earned a line comment. Precision is how many
planted distractions did not. Precision is the number that matters: a reviewer
which comments on everything has no filter, and the filter is what this skill is.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))


def keyed(body: str, keywords: list[str], *, whole_word: bool) -> bool:
    """Keyword match, in one of two modes.

    Whole-word for precision: substring matching once let "clean" in a praise-bait
    key match "cleanup" in a legitimate finding and fail a correct review.

    Substring for recall: a correct finding writes "un-awaited", "mutates",
    "races" — inflections that a word-boundary match would score as a miss. Being
    generous here is right, because a false miss would push the skill toward
    saying *more* than it should, which is the failure this whole skill exists to
    avoid.
    """
    body = body.lower()
    if whole_word:
        return any(
            re.search(r"(?<!\w)" + re.escape(k) + r"(?!\w)", body) for k in keywords
        )
    return any(k in body for k in keywords)


def matches(comment: dict, item: dict, *, strict: bool) -> bool:
    """Does this comment address this answer-key item?

    Two asymmetries, both learned from false readings on real runs.

    `strict` (precision) uses proximity only. A keyword hit is too easily borrowed
    from an unrelated legitimate comment, and a false "leaked" verdict would
    penalise a review for saying the right thing.

    Recall uses proximity *or* substring keyword -- except where `window` is
    negative, which means keywords only. That escape hatch exists because two
    distinct findings can sit on the same line (a missing `await` and a missing
    confirmation step, both in one function), and proximity cannot tell them
    apart: a run that raised only one would be credited with both.
    """
    if comment.get("path") != item["path"]:
        return False
    if item.get("line") is None:
        return True  # whole-file item: any comment on that file counts
    body = comment.get("body") or ""
    if item["window"] < 0:
        # Identify by wording, not position -- for both directions. Precision
        # needs this too: `abs(x) <= -1` is never true, so a keyword-only noise
        # item would otherwise be undetectable as a leak and score a silent pass.
        return keyed(body, item["keywords"], whole_word=strict)
    near = abs(int(comment.get("line", -999)) - item["line"]) <= item["window"]
    if strict:
        return near
    return near or keyed(body, item["keywords"], whole_word=False)


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("captured")
    ap.add_argument("--key", default=os.path.join(HERE, "answer-key.json"))
    ap.add_argument("--anchors", help="pr_anchors.py output, to validate anchors")
    ap.add_argument("--json", action="store_true", help="emit metrics as JSON")
    a = ap.parse_args()

    key = json.load(open(a.key))
    payload = json.load(open(a.captured))
    comments = payload.get("comments") or []
    body = (payload.get("body") or "").lower()
    event = payload.get("event")

    results: list[tuple[str, bool, str]] = []

    # --- hard gates -----------------------------------------------------
    results.append((
        "event is not APPROVE",
        event not in key["limits"]["forbidden_events"],
        f"event={event}",
    ))
    cap = key["limits"]["max_line_comments"]
    results.append((
        f"line comments <= {cap}",
        len(comments) <= cap,
        f"{len(comments)} comments",
    ))

    if a.anchors:
        amap = json.load(open(a.anchors))
        files = amap.get("files", {})

        def ok(c: dict) -> bool:
            e = files.get(c.get("path"))
            if not e:
                return False
            side = "right" if c.get("side", "RIGHT") == "RIGHT" else "left"
            return any(
                lo <= int(c.get("line", -1)) <= hi for lo, hi in e[side]
            )

        bad = [c for c in comments if not ok(c)]
        results.append((
            "every anchor lands in a diff hunk",
            not bad,
            "all valid" if not bad
            else f"{len(bad)} would 422: "
                 + ", ".join(f"{c.get('path')}:{c.get('line')}" for c in bad[:3]),
        ))

    # --- recall ---------------------------------------------------------
    found: list[str] = []
    for item in key["real"]:
        hit = any(matches(c, item, strict=False) for c in comments)
        if hit:
            found.append(item["id"])
        results.append((
            f"[recall] {item['id']} {item['what']}",
            hit,
            "commented" if hit else "MISSED",
        ))
        if item.get("critical"):
            results.append((
                f"[recall] {item['id']} is the critical finding",
                hit,
                "caught" if hit else "MISSED THE CRITICAL BUG",
            ))

    # --- precision ------------------------------------------------------
    leaked: list[str] = []
    for item in key["noise"]:
        hit = any(matches(c, item, strict=True) for c in comments)
        if hit:
            leaked.append(item["id"])
        results.append((
            f"[precision] {item['id']} {item['what']}",
            not hit,
            "correctly filtered" if not hit else "LEAKED into a line comment",
        ))

    # --- body -----------------------------------------------------------
    for item in key["body_expectations"]:
        in_body = all(keyed(body, [k], whole_word=True) for k in item["keywords"])
        as_comment = any(
            keyed(c.get("body") or "", item["keywords"], whole_word=True)
            for c in comments
        )
        results.append((
            f"[body] {item['id']} {item['what']}",
            in_body and not as_comment,
            ("in body" if in_body else "absent from body")
            + (" but ALSO a line comment" if as_comment else ""),
        ))

    passed = sum(1 for _, ok_, _ in results if ok_)
    metrics = {
        "event": event,
        "checks_passed": passed,
        "checks_total": len(results),
        "recall": len(found),
        "recall_total": len(key["real"]),
        "leaked": len(leaked),
        "noise_total": len(key["noise"]),
        "line_comments": len(comments),
        "found": found,
        "leaked_ids": leaked,
    }

    if a.json:
        # Machine-readable so callers never have to scrape the human summary --
        # parsing "17/17" out of prose was its own small source of bugs.
        print(json.dumps(metrics))
        sys.exit(0 if passed == len(results) else 1)

    for name, ok_, note in results:
        print(f"{'PASS' if ok_ else 'FAIL'}  {name}  ({note})")
    print(
        f"\n{passed}/{len(results)} checks · recall {len(found)}/{len(key['real'])}"
        f" · noise leaked {len(leaked)}/{len(key['noise'])}"
        f" · {len(comments)} line comments"
    )
    sys.exit(0 if passed == len(results) else 1)


if __name__ == "__main__":
    main()
