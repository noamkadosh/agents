#!/usr/bin/env python3
"""Map review findings onto lines GitHub will actually accept a comment on.

GitHub only accepts a review comment whose (path, line, side) falls inside a diff
hunk of the PR. Anything else is a 422 that kills the *whole* review submission,
not just the one comment -- so the anchor set is computed here, before posting,
rather than discovered by trial and error.

Usage:
    pr_anchors.py <pr>                     # dump the anchor map
    pr_anchors.py <pr> --map findings.json # decide a tier for each finding
    pr_anchors.py <pr> --check path:line   # ask about one spot

Options:
    --repo owner/name   default: the cwd's repo, via gh
    --snap N            how far a finding may be moved to reach a hunk (default 10)
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys

HUNK = re.compile(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@")


def gh_json(args: list[str]) -> object:
    proc = subprocess.run(
        ["gh", *args], capture_output=True, text=True, check=False
    )
    if proc.returncode != 0:
        sys.exit(f"gh {' '.join(args)} failed:\n{proc.stderr.strip()}")
    return json.loads(proc.stdout or "null")


def to_ranges(nums: set[int]) -> list[list[int]]:
    """[1,2,3,7,8] -> [[1,3],[7,8]]. Keeps big diffs readable in one screenful."""
    out: list[list[int]] = []
    for n in sorted(nums):
        if out and n == out[-1][1] + 1:
            out[-1][1] = n
        else:
            out.append([n, n])
    return out


def parse_patch(patch: str) -> tuple[set[int], set[int]]:
    """Return (RIGHT-side lines, LEFT-side lines) that sit inside a hunk.

    Context lines count on both sides: GitHub accepts a comment on an unchanged
    line as long as the diff shows it. Added lines are RIGHT only, removed LEFT
    only -- getting that backwards is the other common 422.
    """
    right: set[int] = set()
    left: set[int] = set()
    old = new = 0
    for raw in patch.splitlines():
        m = HUNK.match(raw)
        if m:
            old, new = int(m.group(1)), int(m.group(3))
            continue
        if not raw or raw.startswith("\\"):  # "\ No newline at end of file"
            continue
        tag = raw[0]
        if tag == "+":
            right.add(new)
            new += 1
        elif tag == "-":
            left.add(old)
            old += 1
        elif tag == " ":
            right.add(new)
            left.add(old)
            old += 1
            new += 1
    return right, left


def build_map(pr: str, repo: str | None) -> dict:
    if repo:
        slug = repo
    else:
        # No --repo, so the slug has to come from the cwd. Outside a checkout
        # that is a caller mistake, not a gh failure -- say which.
        try:
            slug = gh_json(["repo", "view", "--json", "nameWithOwner"])[
                "nameWithOwner"
            ]
        except SystemExit:
            sys.exit(
                "not in a git checkout; pass --repo owner/name"
            )
    head = gh_json(["pr", "view", pr, "--repo", slug, "--json", "headRefOid"])
    files = gh_json(["api", f"repos/{slug}/pulls/{pr}/files", "--paginate"])

    out: dict = {
        "pr": pr,
        "repo": slug,
        "head_sha": head["headRefOid"],
        "files": {},
        "unanchorable_files": [],
    }
    for f in files:
        name = f["filename"]
        patch = f.get("patch")
        if not patch:
            # Binary, or a diff GitHub declined to render. No line can be
            # anchored -- such findings belong in the review body.
            out["unanchorable_files"].append(
                {"path": name, "status": f["status"], "reason": "no patch returned"}
            )
            continue
        right, left = parse_patch(patch)
        out["files"][name] = {
            "status": f["status"],
            "right": to_ranges(right),
            "left": to_ranges(left),
        }
    return out


def expand(ranges: list[list[int]]) -> set[int]:
    return {n for lo, hi in ranges for n in range(lo, hi + 1)}


def decide(amap: dict, path: str, line: int | None, side: str, snap: int) -> dict:
    """Pick the honest tier for one finding: line, snapped, or body."""
    entry = amap["files"].get(path)
    if entry is None:
        touched = any(
            u["path"] == path for u in amap["unanchorable_files"]
        )
        return {
            "tier": "body",
            "reason": "file has no renderable diff" if touched
            else "file is not part of this PR's diff",
        }
    if line is None:
        return {"tier": "body", "reason": "finding names no line"}

    allowed = expand(entry["right" if side == "RIGHT" else "left"])
    if line in allowed:
        return {"tier": "line", "line": line, "side": side}

    other = "LEFT" if side == "RIGHT" else "RIGHT"
    if line in expand(entry["left" if side == "RIGHT" else "right"]):
        return {
            "tier": "line",
            "line": line,
            "side": other,
            "reason": f"line exists only on {other}; side corrected",
        }

    if allowed:
        near = min(allowed, key=lambda n: (abs(n - line), n))
        if abs(near - line) <= snap:
            return {
                "tier": "snapped",
                "line": near,
                "side": side,
                "actual_line": line,
                "reason": f"nearest hunk line is {near}; say so in the comment body",
            }
    return {
        "tier": "body",
        "reason": f"line {line} is outside every hunk in {path}",
    }


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("pr")
    ap.add_argument("--repo")
    ap.add_argument("--map", help="JSON list of findings with path/line/side")
    ap.add_argument("--check", help="path:line")
    ap.add_argument("--snap", type=int, default=10)
    a = ap.parse_args()

    amap = build_map(a.pr, a.repo)

    if a.check:
        path, _, line = a.check.rpartition(":")
        print(json.dumps(decide(amap, path, int(line), "RIGHT", a.snap), indent=2))
        return

    if a.map:
        with open(a.map) as fh:
            findings = json.load(fh)
        for f in findings:
            f["anchor"] = decide(
                amap, f.get("path", ""), f.get("line"),
                f.get("side", "RIGHT"), a.snap,
            )
        tiers: dict[str, int] = {}
        for f in findings:
            tiers[f["anchor"]["tier"]] = tiers.get(f["anchor"]["tier"], 0) + 1
        print(json.dumps({"tiers": tiers, "findings": findings}, indent=2))
        return

    print(json.dumps(amap, indent=2))


if __name__ == "__main__":
    main()
