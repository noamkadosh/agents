import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdtempSync, readdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { after, test } from "node:test";

const dir = mkdtempSync(join(tmpdir(), "pr-state-"));
after(() => rmSync(dir, { recursive: true, force: true }));

// GraphQL spells an App's login as the bare slug, with a Bot typename.
const user = (login) => ({ __typename: "User", login });
const bot = (login) => ({ __typename: "Bot", login });
const at = (hour) => `2026-09-01T${hour}:00:00Z`;
const review = (author, state, hour = "12", oid = "head") => ({
  author,
  state,
  submittedAt: at(hour),
  body: "",
  commit: oid && { oid },
  comments: { totalCount: 0 },
});
const thread = (...authors) => ({
  isResolved: false,
  isOutdated: false,
  first: { nodes: [{ author: authors[0] }] },
  last: { totalCount: authors.length, nodes: authors.map((author) => ({ author, createdAt: at("12") })) },
});
// Check name to conclusion, null while it runs.
const rollup = (checks) => ({
  state: "PENDING",
  contexts: {
    nodes: Object.entries(checks).map(([name, value]) => {
      const { conclusion, title = null } = value?.conclusion ? value : { conclusion: value };
      return { name, conclusion, title, status: "IN_PROGRESS" };
    }),
  },
});
const pr = (
  number,
  author,
  { reviews = [], threads = [], reviewDecision = null, pushed = "10", checks, autoMerge = false, mergeState = "CLEAN" } = {},
) => ({
  number,
  author,
  reviewDecision,
  title: `PR ${number}`,
  url: `https://github.com/o/r/pull/${number}`,
  isDraft: false,
  mergeable: "MERGEABLE",
  mergeStateStatus: mergeState,
  autoMergeRequest: autoMerge ? { enabledAt: at("11") } : null,
  baseRefName: "main",
  headRefName: `b${number}`,
  headRefOid: "head",
  reviewRequests: { nodes: [] },
  commits: { nodes: [{ commit: { committedDate: at(pushed), statusCheckRollup: checks ? rollup(checks) : null } }] },
  reviews: { nodes: reviews },
  reviewThreads: { nodes: threads },
});

const agent = bot("me-author");
const reviewerApp = bot("me-reviewer");
const prs = [
  pr(1, agent, {
    reviews: [review(user("me"), "APPROVED"), review(reviewerApp, "CHANGES_REQUESTED", "11")],
    reviewDecision: "APPROVED",
  }),
  pr(2, agent),
  pr(3, agent, { reviews: [review(user("me"), "CHANGES_REQUESTED", "09")], reviewDecision: "CHANGES_REQUESTED" }),
  pr(4, bot("dependabot")),
  pr(5, user("me"), { threads: [thread(user("sam"), agent)] }),
  pr(6, agent, { threads: [thread(user("me"), user("me"))] }),
  pr(7, user("me-author")),
  // As in a repo whose rules ask for no review: reviewDecision stays null.
  pr(8, agent, { reviews: [review(user("me"), "APPROVED")] }),
  pr(9, agent, { reviews: [review(user("me"), "DISMISSED")] }),
  // Here and in 15, 16 and 22 the head was committed before the approval and pushed after it.
  pr(10, agent, { reviews: [review(user("me"), "APPROVED", "12", "old")] }),
  pr(11, agent, { reviews: [review(user("me"), "APPROVED")], threads: [thread(reviewerApp, reviewerApp)] }),
  pr(12, agent, { reviews: [review(user("me"), "APPROVED")], reviewDecision: "REVIEW_REQUIRED" }),
  // sam's block was pushed to and re-requested.
  ...[null, "CHANGES_REQUESTED"].map((reviewDecision, i) => ({
    ...pr(13 + i, agent, {
      reviews: [review(user("me"), "APPROVED"), review(user("sam"), "CHANGES_REQUESTED", "09")],
      reviewDecision,
    }),
    reviewRequests: { nodes: [{ requestedReviewer: { login: "sam" } }] },
  })),
  pr(15, agent, { reviews: [review(user("me"), "APPROVED", "12", "old")], reviewDecision: "APPROVED" }),
  // GitHub no longer has the approved commit, as after a force-push.
  pr(16, agent, { reviews: [review(user("me"), "APPROVED", "12", null)], reviewDecision: "APPROVED" }),
  ...[null, "APPROVED"].map((reviewDecision, i) =>
    pr(17 + i, agent, {
      reviews: [review(user("me"), "APPROVED"), review(reviewerApp, "CHANGES_REQUESTED", "13")],
      reviewDecision,
    }),
  ),
  pr(19, agent, {
    reviews: [review(user("me"), "APPROVED"), review(reviewerApp, "CHANGES_REQUESTED", "13"), review(reviewerApp, "DISMISSED", "14")],
  }),
  pr(20, agent, { reviews: [review(user("me"), "APPROVED")], threads: [thread(reviewerApp, user("me"), reviewerApp)] }),
  // More comments than the query fetched, so who wrote the rest is unknown.
  pr(21, agent, {
    reviews: [review(user("me"), "APPROVED")],
    threads: [{ ...thread(reviewerApp, reviewerApp), last: { ...thread(reviewerApp).last, totalCount: 60 } }],
  }),
  pr(22, user("me"), { reviews: [review(user("sam"), "APPROVED", "12", "old")], reviewDecision: "APPROVED" }),
  // sam approved after the block, the user before it.
  pr(23, agent, {
    reviews: [review(user("me"), "APPROVED"), review(reviewerApp, "CHANGES_REQUESTED", "13"), review(user("sam"), "APPROVED", "14")],
    reviewDecision: "APPROVED",
  }),
  pr(24, agent, {
    reviews: [review(user("me"), "APPROVED"), review(reviewerApp, "CHANGES_REQUESTED", "13")],
    reviewDecision: "CHANGES_REQUESTED",
  }),
  // The user approved an older commit; the App blocked the head in 25 and that older commit in 26.
  ...["head", "old"].map((blocked, i) =>
    pr(25 + i, agent, {
      reviews: [review(user("me"), "APPROVED", "12", "old"), review(reviewerApp, "CHANGES_REQUESTED", "13", blocked)],
    }),
  ),
  // 27 to 29 and 32: approved with auto-merge on.
  ...[
    { checks: { ci: null }, mergeState: "BLOCKED" },
    {},
    { checks: { ci: "SUCCESS" }, mergeState: "BLOCKED" },
  ].map((extra, i) => pr(27 + i, agent, { reviews: [review(user("me"), "APPROVED")], autoMerge: true, ...extra })),
  pr(30, user("me"), { reviewDecision: "APPROVED", autoMerge: true, checks: { ci: null } }),
  pr(31, agent, { checks: { ci: "SUCCESS", "agent-review": "FAILURE" } }),
  pr(32, agent, {
    reviews: [review(user("me"), "APPROVED")],
    autoMerge: true,
    checks: { ci: null, "agent-review": "FAILURE" },
  }),
  // 33 and 34: approved and held, auto-merge off.
  ...[{ ci: null }, { ci: "SUCCESS" }].map((checks, i) =>
    pr(33 + i, agent, { reviews: [review(user("me"), "APPROVED")], checks, mergeState: "BLOCKED" }),
  ),
  pr(35, agent, { autoMerge: true, checks: { ci: "SUCCESS" }, mergeState: "BLOCKED" }),
  pr(36, agent, { checks: { "agent-review": { conclusion: "FAILURE", title: "Incomplete review" } } }),
  // The user's own login, which no rule here holds to the author App's.
  pr(37, user("me"), { reviewDecision: "APPROVED", mergeState: "BLOCKED" }),
];

function stub(name, script) {
  const bin = mkdtempSync(join(dir, `${name}-`));
  writeFileSync(join(bin, name), `#!/usr/bin/env bash\n${script}\n`);
  chmodSync(join(bin, name), 0o755);
  return bin;
}

const raw = join(dir, "raw.json");
writeFileSync(raw, JSON.stringify({ data: { repository: { defaultBranchRef: { name: "main" }, pullRequests: { nodes: prs } } } }));
const gh = stub("gh", `case "$*" in "api user"*) echo me ;; "api graphql"*) cat '${raw}' ;; *) exit 2 ;; esac`);

const whoami = (login) =>
  stub("as-agent", `echo '${JSON.stringify({ repo: null, user: "me", author: { login, installed: null } })}'`);

// A real as-agent on this machine must not answer for the stand-ins. It shares its directory with
// jq and the like, so the rest of that directory stays.
const path = process.env.PATH.split(delimiter).map((d) => {
  if (!existsSync(join(d, "as-agent"))) return d;
  const rest = mkdtempSync(join(dir, "path-"));
  for (const name of readdirSync(d)) if (name !== "as-agent") symlinkSync(join(d, name), join(rest, name));
  return rest;
});

function env(...stubs) {
  return { ...process.env, PATH: [...stubs, gh, ...path].join(delimiter), XDG_CONFIG_HOME: dir, PR_OVERVIEW_NAMES: "" };
}

const script = (name) => join(import.meta.dirname, name);

function state(...stubs) {
  const out = execFileSync(script("pr-state.sh"), ["o/r"], { env: env(...stubs), encoding: "utf8" });
  return new Map(out.trim().split("\n").map((line) => JSON.parse(line)).map((p) => [p.number, p]));
}

const mine = (prs) => [...prs.values()].filter((p) => p.mine).map((p) => p.number);

test("the author App's PRs are the user's, and no other bot's", () => {
  assert.deepEqual(mine(state(whoami("me-author[bot]"))), [1, 2, 3, 5, 6, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37]);
});

test("the user's review of an agent PR counts and the reviewer App's does not", () => {
  const p = state(whoami("me-author[bot]")).get(1);
  assert.deepEqual(p.reviewers.map((r) => [r.login, r.state]), [["me", "APPROVED"]]);
  assert.equal(p.status, "Mergeable");
});

test("whose move an agent PR is", () => {
  const prs = state(whoami("me-author[bot]"));
  const status = (n) => [prs.get(n).status, prs.get(n).ball];
  assert.deepEqual(status(2), ["Review", ["me"]]);
  assert.deepEqual(status(8), ["Mergeable", ["me"]]);
  assert.deepEqual(status(9), ["Review", ["me"]]);
  // Pushed to since the user approved it, so they have not seen all of it.
  assert.deepEqual(status(10), ["Review", ["me"]]);
  assert.ok(prs.get(10).notes.some((n) => n.startsWith("approved by me") && n.endsWith("pushed since")));
  assert.deepEqual(status(15), ["Review", ["me"]]);
  assert.deepEqual(status(16), ["Review", ["me"]]);
  // On the user's own PR GitHub's reviewDecision still decides.
  assert.deepEqual(status(22), ["Mergeable", ["me"]]);
  assert.deepEqual(status(11), ["Mergeable", ["me"]]);
  // The reviewer App blocked it after the approval. In PR 1 the user approved after the block.
  assert.deepEqual(status(17), ["Feedback", ["me"]]);
  for (const n of [18, 23, 24, 25]) assert.deepEqual(status(n), ["Feedback", ["me"]], `PR ${n}`);
  assert.deepEqual(status(26), ["Review", ["me"]]);
  assert.deepEqual(status(19), ["Mergeable", ["me"]]);
  // A person wrote between the bots, or may have.
  assert.equal(prs.get(20).status, "Replies");
  assert.equal(prs.get(21).status, "Replies");
  assert.notEqual(prs.get(12).status, "Mergeable");
  assert.deepEqual(status(13), ["Re-review", ["sam"]]);
  assert.deepEqual(status(14), ["Re-review", ["sam"]]);
  // The user blocked it and a push followed: theirs to look again, not to re-request from themselves.
  assert.deepEqual(status(3), ["Re-review", ["me"]]);
  // The author App had the last word, so the thread is answered.
  assert.notEqual(prs.get(5).status, "Replies");
  // The user had the last word on the agent's PR, which still has to answer.
  assert.equal(prs.get(6).status, "Replies");
});

test("an approved PR with auto-merge on is GitHub's to merge", () => {
  const prs = state(whoami("me-author[bot]"));
  const status = (n) => [prs.get(n).status, prs.get(n).ball];
  for (const n of [27, 28, 30]) assert.deepEqual(status(n), ["Running", ["ci"]], `PR ${n}`);
  // Held with nothing running.
  assert.deepEqual(status(29), ["Review", ["me"]]);
});

test("a blocked agent PR is never ready to merge, auto-merge or not", () => {
  const prs = state(whoami("me-author[bot]"));
  const status = (n) => [prs.get(n).status, prs.get(n).ball];
  assert.deepEqual(status(33), ["Running", ["ci"]]);
  assert.deepEqual(status(34), ["Review", ["me"]]);
  const held = (n) => prs.get(n).notes.some((note) => note.includes("a required check may be missing"));
  assert.deepEqual([29, 33, 34].map(held), [true, false, true]);
  assert.deepEqual(status(37), ["Mergeable", ["me"]]);
});

test("the auto-merge note promises a merge only for an approved PR nothing holds", () => {
  const prs = state(whoami("me-author[bot]"));
  const note = (n) => prs.get(n).notes.find((note) => note.startsWith("auto-merge on"));
  for (const n of [27, 28, 30]) assert.equal(note(n), "auto-merge on: GitHub merges it", `PR ${n}`);
  assert.equal(note(35), "auto-merge on: GitHub merges it once approved and its checks pass");
  for (const n of [29, 32]) assert.equal(note(n), "auto-merge on", `PR ${n}`);
});

test("an incomplete review asks for a new review, not for fixes", () => {
  const p = state(whoami("me-author[bot]")).get(36);
  assert.deepEqual([p.status, p.ball], ["Feedback", ["me"]]);
  const note = p.notes.find((note) => note.startsWith("agent-review failed"));
  assert.match(note, /incomplete.*review the head again/);
});

test("a failed agent-review is a review finding, not red CI", () => {
  const prs = state(whoami("me-author[bot]"));
  for (const n of [31, 32]) {
    assert.deepEqual([prs.get(n).status, prs.get(n).ball], ["Feedback", ["me"]], `PR ${n}`);
    assert.deepEqual(prs.get(n).ciFailing, []);
    assert.ok(prs.get(n).notes.some((note) => note.startsWith("agent-review failed")));
  }
});

test("without a usable as-agent only the user's own login is theirs", () => {
  for (const stubs of [[], [whoami(null)]]) {
    assert.deepEqual(mine(state(...stubs)), [5, 22, 30, 37]);
  }
});

const broken = (author) =>
  stub("as-agent", `echo '${JSON.stringify({ repo: null, user: "me", author })}'`);
const run = (...stubs) => spawnSync(script("my-authors.sh"), { env: env(...stubs), encoding: "utf8" });

test("my-authors.sh prints the logins as gh takes them for --author", () => {
  assert.equal(run(whoami("me-author[bot]")).stdout, "me\napp/me-author\n");
  assert.equal(run().stdout, "me\n");
  const unconfigured = run(whoami(null));
  assert.equal(unconfigured.stdout, "me\n");
  assert.equal(unconfigured.stderr, "");
  // The login is known even though its installation could not be checked.
  const known = run(broken({ login: "me-author[bot]", installed: null, error: "boom" }));
  assert.equal(known.stdout, "me\napp/me-author\n");
});

test("an author App whose login cannot be known fails, so no agent PR is silently dropped", () => {
  for (const stubs of [
    [broken({ login: null, installed: null, error: "private key missing" })],
    [stub("as-agent", "echo broken >&2; exit 1")],
  ]) {
    const failed = run(...stubs);
    assert.notEqual(failed.status, 0);
    assert.equal(failed.stdout, "");
    assert.match(failed.stderr, /my-authors\.sh: .*agent PRs/);
    assert.throws(() => state(...stubs));
  }
});

test("the reviewer App's open block on an agent PR is noted", () => {
  const notes = state(whoami("me-author[bot]")).get(1).notes;
  assert.ok(notes.some((n) => n.startsWith("me-reviewer (a bot) requested changes")), notes.join("; "));
});
