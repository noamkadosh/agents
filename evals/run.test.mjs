import { after, test } from "node:test";
import { createHash } from "node:crypto";
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { setupFixture } from "./cases-run.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));

const USER_LOGIN = {
  GH_TOKEN: "t", GITHUB_TOKEN: "t", GH_ENTERPRISE_TOKEN: "t", GITHUB_ENTERPRISE_TOKEN: "t",
  SSH_AUTH_SOCK: "/run/agent", GH_CONFIG_DIR: "/home/someone/.config/gh", DBUS_SESSION_BUS_ADDRESS: "unix:path=/run/bus",
};
// The only variables these tests look at: CI sets GITHUB_* and GH_* of its own.
const LOGIN_NAMES = Object.keys(USER_LOGIN);

// A fake `claude` first on PATH: records each call's arguments and prompt, and answers with
// canned stream-json. A grading prompt gets one all-pass verdict per <case id=...>.
const FAKE = `#!/usr/bin/env node
const fs = require("node:fs");
const prompt = fs.readFileSync(0, "utf8");
const record = process.env.FAKE_RECORD && fs.existsSync(process.env.FAKE_RECORD) ? fs.readFileSync(process.env.FAKE_RECORD, "utf8") : "";
fs.appendFileSync(process.env.FAKE_LOG, JSON.stringify({ record, args: process.argv.slice(2), prompt, cwd: process.cwd(), env: { effort: process.env.CLAUDE_CODE_EFFORT_LEVEL, subagent: process.env.CLAUDE_CODE_SUBAGENT_MODEL }, login: Object.fromEntries(Object.entries(process.env).filter(([k]) => ${JSON.stringify(LOGIN_NAMES)}.includes(k))), ghFiles: process.env.GH_CONFIG_DIR && fs.existsSync(process.env.GH_CONFIG_DIR) ? fs.readdirSync(process.env.GH_CONFIG_DIR) : null }) + "\\n");
const grading = prompt.includes("You are grading eval runs");
if (!grading && process.env.FAKE_REBUILD) fs.writeFileSync(process.env.FAKE_REBUILD, "rebuilt during the run\\n");
const text = grading && process.env.FAKE_NO_GRADE ? "not json" : grading
  ? JSON.stringify([...prompt.matchAll(/<case id="(\\d+)"/g)].map((m) => ({ id: Number(m[1]), assertions: [{ n: 1, verdict: process.env.FAKE_FAIL ? "fail" : "pass", why: "ok" }], missing_facts: [], eval_problem: "", note: "" })))
  : "did the thing";
const out = (o) => console.log(JSON.stringify(o));
const hit = (name) => !grading && process.env[name] && prompt.includes(process.env[name]);
out({ type: "assistant", message: { content: [{ type: "tool_use", input: { file_path: hit("FAKE_PEEK_PROMPT") ? "/x/evals/evals.json" : "/x" } }] } });
out({ type: "result", result: text, session_id: "s1", total_cost_usd: grading ? 0.5 : 0.25, num_turns: grading ? 2 : 7, is_error: Boolean(hit("FAKE_ERROR_PROMPT")) });
`;

const made = [];
const readOnly = [];
after(() => {
  readOnly.forEach((d) => chmodSync(d, 0o755));
  made.forEach((d) => rmSync(d, { recursive: true, force: true }));
});

function sandbox() {
  const root = mkdtempSync(join(tmpdir(), "evals-test-"));
  made.push(root);
  const evals = join(root, "agents/evals");
  mkdirSync(evals, { recursive: true });
  for (const f of readdirSync(HERE).filter((n) => n.endsWith(".mjs") && !n.endsWith(".test.mjs"))) cpSync(join(HERE, f), join(evals, f));
  mkdirSync(join(root, "agents/global"), { recursive: true });
  writeFileSync(join(root, "agents/global/AGENTS.md"), "BRANCH-AGENTS-MARKER\n");
  const skill = join(root, "agents/skills/demo/evals");
  mkdirSync(skill, { recursive: true });
  writeFileSync(join(skill, "evals.json"), JSON.stringify({ evals: [
    { id: 1, name: "one", prompt: "do it", scenario: "facts", expected_output: "done", assertions: ["a"] },
  ] }));
  const bin = join(root, "bin");
  mkdirSync(bin);
  writeFileSync(join(bin, "claude"), FAKE);
  chmodSync(join(bin, "claude"), 0o755);
  const log = join(root, "calls.jsonl");
  const cli = (...args) => spawnSync("node", [join(evals, "run.mjs"), ...args], {
    encoding: "utf8", env: { ...cleanEnv(), PATH: `${bin}:${process.env.PATH}`, FAKE_LOG: log, ...extraEnv },
  });
  const calls = () => readFileSync(log, "utf8").trim().split("\n").map((l) => JSON.parse(l));
  return { root, out: join(root, "out"), cli, calls };
}
// Every session the runner starts is recorded, never in the real state folder.
const STATE = mkdtempSync(join(tmpdir(), "evals-state-"));
made.push(STATE);
const RECORD = join(STATE, "agent-log/eval-sessions");
const cleanEnv = () => ({
  ...Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("EVAL_") && !k.startsWith("FAKE_"))),
  XDG_STATE_HOME: STATE, FAKE_RECORD: RECORD,
});
let extraEnv = {};
const withEnv = (env, f) => {
  extraEnv = env;
  try { f(); } finally { extraEnv = {}; }
};
const flag = (args, name) => args[args.indexOf(name) + 1];

test("a fixture run sees no GitHub App of this machine", () => {
  const dir = mkdtempSync(join(tmpdir(), "fixture-"));
  after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, "setup-fixture.sh"), `echo "export FIXTURE_REPO='$1'"; echo "export SETUP_CONFIG='$AS_AGENT_CONFIG'"\n`);
  const env = setupFixture(dir, { fixture: { args: ["<dir>"] } }, join(dir, "case", "fx"));
  assert.equal(env.FIXTURE_REPO, join(dir, "case", "fx"));
  assert.deepEqual(JSON.parse(readFileSync(env.AS_AGENT_CONFIG, "utf8")), {});
  assert.equal(env.SETUP_CONFIG, env.AS_AGENT_CONFIG);
});

// gh reads the system keyring over the session bus whatever its config folder holds.
const assertNoLogin = (login) => {
  const { GH_CONFIG_DIR, DBUS_SESSION_BUS_ADDRESS, SSH_AUTH_SOCK, ...rest } = login;
  assert.deepEqual(rest, {});
  assert.ok(GH_CONFIG_DIR, "unset, gh would read ~/.config/gh");
  assert.notEqual(GH_CONFIG_DIR, USER_LOGIN.GH_CONFIG_DIR);
  assert.equal(DBUS_SESSION_BUS_ADDRESS, "unix:path=/dev/null");
  assert.equal(SSH_AUTH_SOCK, "/dev/null");
};

test("a fixture run's setup, session and evidence shells see no GitHub login or SSH agent", () => {
  const s = sandbox();
  const evals = join(s.root, "agents/skills/demo/evals");
  const seen = join(s.root, "seen");
  const dump = (name) => `env | grep -E '^(${LOGIN_NAMES.join("|")})=' > ${seen}-${name}`;
  writeFileSync(join(evals, "setup-fixture.sh"), `${dump("setup")}\ngit init -q "$1"\necho "export FIXTURE_REPO='$1'"\n`);
  writeFileSync(join(evals, "evals.json"), JSON.stringify({ evals: [
    { id: 1, name: "one", prompt: "do it", fixture: { args: ["<dir>"], score: dump("score") }, expected_output: "done", assertions: ["a"] },
  ] }));
  withEnv(USER_LOGIN, () => assert.equal(s.cli("run", s.out).status, 0));
  const [call] = s.calls();
  assertNoLogin(call.login);
  assert.deepEqual(call.ghFiles, []);
  for (const name of ["setup", "score"]) {
    assertNoLogin(Object.fromEntries(readFileSync(`${seen}-${name}`, "utf8").trim().split("\n").map((l) => l.split(/=(.*)/s, 2))));
  }
});

test("a case's own environment may set a GitHub token for its mock gh", async () => {
  const { call } = await session({ ...USER_LOGIN, XDG_STATE_HOME: tmp() }, { env: { GH_TOKEN: "mock" } });
  const { GH_TOKEN, ...rest } = call.login;
  assert.equal(GH_TOKEN, "mock");
  assertNoLogin(rest);
});

test("a run records real turns, wall time and cost", () => {
  const s = sandbox();
  assert.equal(s.cli("run", s.out).status, 0);
  const meta = JSON.parse(readFileSync(join(s.out, "demo/run-1/1/meta.json"), "utf8"));
  assert.equal(meta.turns, 7);
  assert.equal(meta.cost, 0.25);
  assert.equal(typeof meta.wallMs, "number");
});

test("each session is recorded as an eval before claude starts under that id", () => {
  const s = sandbox();
  s.cli("run", s.out);
  s.cli("grade", s.out);
  const ids = s.calls().map(({ args, record }) => {
    const id = flag(args, "--session-id");
    assert.match(id, /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/);
    assert.ok(record.split("\n").includes(id), `${id} not recorded at spawn: ${record}`);
    return id;
  });
  assert.equal(new Set(ids).size, 2);
});

// claude() itself, in this process: the runner's environment is this one's.
async function session(env, options) {
  const s = sandbox();
  const before = { ...process.env };
  const warnings = [];
  const { warn } = console;
  console.warn = (line) => warnings.push(line);
  Object.assign(process.env, { PATH: `${join(s.root, "bin")}:${before.PATH}`, FAKE_LOG: join(s.root, "calls.jsonl"), ...env });
  try {
    const { claude } = await import("./claude.mjs");
    const result = await claude("hi", { cwd: s.root, tools: "Read", branchAgents: false, ...options });
    return { result, warnings, call: s.calls()[0] };
  } finally {
    console.warn = warn;
    for (const k of Object.keys(process.env)) if (!(k in before)) delete process.env[k];
    Object.assign(process.env, before);
  }
}
const tmp = () => {
  const dir = mkdtempSync(join(tmpdir(), "evals-record-"));
  made.push(dir);
  return dir;
};
const recorded = (state) => readFileSync(join(state, "agent-log/eval-sessions"), "utf8");

test("a resumed session is recorded under its own id, in the runner's state folder", async () => {
  const state = tmp(), cases = tmp();
  const { call } = await session({ XDG_STATE_HOME: state }, { resume: "earlier", env: { XDG_STATE_HOME: cases } });
  assert.equal(recorded(state), "earlier\n");
  assert.equal(flag(call.args, "--resume"), "earlier");
  assert.equal(call.args.includes("--session-id"), false);
  assert.equal(existsSync(join(cases, "agent-log")), false);
});

test("a relative XDG_STATE_HOME is ignored", async () => {
  const home = tmp();
  await session({ XDG_STATE_HOME: "relative", HOME: home }, { resume: "earlier" });
  assert.equal(recorded(join(home, ".local/state")), "earlier\n");
});

test("a session that cannot be recorded warns and still runs", async () => {
  const file = join(tmp(), "file");
  writeFileSync(file, "");
  const { result, warnings } = await session({ XDG_STATE_HOME: file }, {});
  assert.equal(result.text, "did the thing");
  assert.equal(warnings.length, 1);
  assert.match(warnings[0], /not recorded/);
});

test("grading uses its own model and records its own cost per skill", () => {
  const s = sandbox();
  s.cli("run", s.out);
  const r = s.cli("grade", s.out);
  assert.equal(r.status, 0, r.stderr);
  const [run, grade] = s.calls();
  assert.equal(flag(run.args, "--model"), "sonnet");
  assert.equal(flag(grade.args, "--model"), "opus");
  const grader = JSON.parse(readFileSync(join(s.out, "demo/run-1/grader.json"), "utf8"));
  assert.equal(grader.cost, 0.5);
  assert.equal(grader.model, "opus");
});

test("EVAL_MODEL moves the run model, EVAL_GRADER_MODEL the grader, independently", () => {
  const s = sandbox();
  withEnv({ EVAL_MODEL: "haiku", EVAL_GRADER_MODEL: "sonnet" }, () => {
    s.cli("run", s.out);
    s.cli("grade", s.out);
  });
  const [run, grade] = s.calls();
  assert.equal(flag(run.args, "--model"), "haiku");
  assert.equal(flag(grade.args, "--model"), "sonnet");
});

test("sessions load no installed settings; runs receive the branch AGENTS.md, the grader does not", () => {
  const s = sandbox();
  s.cli("run", s.out);
  s.cli("grade", s.out);
  const [run, grade] = s.calls();
  for (const { args } of [run, grade]) assert.equal(flag(args, "--setting-sources"), "");
  assert.match(flag(run.args, "--append-system-prompt"), /BRANCH-AGENTS-MARKER/);
  assert.equal(grade.args.includes("--append-system-prompt"), false);
});

test("baseline with no skill is a usage error and runs nothing", () => {
  const s = sandbox();
  assert.equal(s.cli("baseline", s.out).status, 2);
  assert.throws(() => s.calls());
});

test("a missing claude binary is an internal error", () => {
  const s = sandbox();
  const empty = join(s.root, "empty");
  mkdirSync(empty);
  const r = spawnSync(process.execPath, [join(s.root, "agents/evals/run.mjs"), "run", s.out, "demo"], { encoding: "utf8", env: { ...cleanEnv(), PATH: empty } });
  assert.equal(r.status, 4);
  assert.match(r.stderr, /internal error/);
});

test("report shows turns and grader cost, and a bad invocation still exits 2", () => {
  const s = sandbox();
  s.cli("run", s.out);
  s.cli("grade", s.out);
  const r = s.cli("report", s.out);
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /graderCost/);
  assert.match(r.stdout, /turns/);
  assert.equal(s.cli("bogus", s.out).status, 2);
});

const heldOut = (s, evals) => writeFileSync(join(s.root, "agents/skills/demo/evals/held-out.json"), JSON.stringify({ evals }));
const held = { id: 2, name: "held", prompt: "hidden", scenario: "facts", expected_output: "done", assertions: ["a"] };
const summaryOf = (s) => JSON.parse(readFileSync(join(s.out, "summary.json"), "utf8")).skills.demo;

test("--runs 3 gives three graded runs per case without overwriting", () => {
  const s = sandbox();
  assert.equal(s.cli("run", s.out, "--runs", "3").status, 0);
  assert.equal(s.cli("grade", s.out).status, 0);
  for (const n of [1, 2, 3]) {
    assert.equal(readdirSync(join(s.out, `demo/run-${n}/1`)).includes("grade.json"), true);
    assert.equal(JSON.parse(readFileSync(join(s.out, `demo/run-${n}/grader.json`), "utf8")).cost, 0.5);
  }
  assert.equal(s.calls().filter((c) => c.prompt.includes("You are grading")).length, 3);
});

test("summary reports mean, min, max pass rate and medians that match the graded runs", () => {
  const s = sandbox();
  s.cli("run", s.out, "--runs", "3");
  s.cli("grade", s.out);
  // Make run-2 fail its one assertion and run-3 cost more, so spread and median are visible.
  const g = join(s.out, "demo/run-2/1/grade.json");
  writeFileSync(g, JSON.stringify({ id: 1, assertions: [{ n: 1, verdict: "fail", why: "x" }] }));
  const m = join(s.out, "demo/run-3/1/meta.json");
  writeFileSync(m, JSON.stringify({ ...JSON.parse(readFileSync(m, "utf8")), cost: 1, turns: 9 }));
  const r = s.cli("summary", s.out);
  assert.equal(r.status, 0, r.stderr);
  const sk = summaryOf(s);
  assert.deepEqual(sk.passRate, { mean: 2 / 3, min: 0, max: 1 });
  assert.deepEqual(sk.cases["1"].passRate, { mean: 2 / 3, min: 0, max: 1 });
  assert.equal(sk.medianCost, 0.25);
  assert.equal(sk.medianTurns, 7);
  assert.equal(sk.runs, 3);
});

// Rewrites a case's grade (and nothing else) so scoring can be checked against known verdicts.
const regrade = (s, id, assertions, n = 1) => writeFileSync(join(s.out, `demo/run-${n}/${id}/grade.json`), JSON.stringify({ id, assertions }));

test("a run that errored or peeked drops out of the summary and is counted", () => {
  const s = sandbox();
  heldOut(s, [held, { ...held, id: 3, prompt: "sneaky" }]);
  withEnv({ FAKE_ERROR_PROMPT: "hidden", FAKE_PEEK_PROMPT: "sneaky" }, () => {
    s.cli("run", s.out, "--held-out");
    s.cli("grade", s.out);
  });
  assert.equal(s.cli("summary", s.out).status, 0);
  const sk = summaryOf(s);
  assert.deepEqual(Object.keys(sk.cases), ["1"]);
  assert.deepEqual(sk.skipped, { error: 1, peeked: 1 });
});

test("a case is scored against its own assertions", () => {
  const s = sandbox();
  heldOut(s, [{ ...held, assertions: ["a", "b"] }, { ...held, id: 3, assertions: undefined }]);
  s.cli("run", s.out, "--held-out");
  s.cli("grade", s.out);
  regrade(s, 2, [{ n: 1, verdict: "pass" }]);
  s.cli("summary", s.out);
  assert.equal(summaryOf(s).cases["2"].passRate.mean, 0.5, "the missing n:2 verdict fails");
  regrade(s, 2, [{ n: 1, verdict: "pass" }, { n: 1, verdict: "pass" }, { n: 5, verdict: "pass" }]);
  s.cli("summary", s.out);
  assert.equal(summaryOf(s).cases["2"].passRate.mean, 0.5, "a duplicate or out-of-range n adds nothing");
  regrade(s, 3, []);
  s.cli("summary", s.out);
  const sk = summaryOf(s);
  assert.equal(sk.cases["3"].passRate.mean, 0, "an assertion-less case is one assertion");
  assert.equal(sk.passRate.mean, 0.5, "2 of 4 assertions across the three cases");
});

test("summary records models, run count, commit and a hash of the cases", () => {
  const s = sandbox();
  execFileSync("git", ["init", "-q"], { cwd: join(s.root, "agents") });
  execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "x"], { cwd: join(s.root, "agents") });
  s.cli("run", s.out, "--runs", "2");
  s.cli("grade", s.out);
  s.cli("summary", s.out);
  const a = summaryOf(s);
  assert.deepEqual(a.models, { run: "sonnet", grader: "opus" });
  assert.equal(a.runs, 2);
  assert.match(a.commit, /^[0-9a-f]{40}$/);
  assert.match(a.casesHash, /^[0-9a-f]{64}$/);
  heldOut(s, [held]);
  s.cli("summary", s.out);
  assert.notEqual(summaryOf(s).casesHash, a.casesHash);
});

test("held-out cases are skipped by default and included when asked", () => {
  const s = sandbox();
  heldOut(s, [held]);
  s.cli("run", s.out);
  assert.deepEqual(readdirSync(join(s.out, "demo/run-1")).filter((n) => /^\d+$/.test(n)), ["1"]);
  const t = sandbox();
  heldOut(t, [held]);
  t.cli("run", t.out, "--held-out");
  assert.deepEqual(readdirSync(join(t.out, "demo/run-1")).filter((n) => /^\d+$/.test(n)).sort(), ["1", "2"]);
  assert.equal(t.cli("grade", t.out).status, 0);
  assert.equal(readdirSync(join(t.out, "demo/run-1/2")).includes("grade.json"), true);
});

test("a case id repeated across the two files is an error", () => {
  const s = sandbox();
  heldOut(s, [{ ...held, id: 1 }]);
  const r = s.cli("run", s.out);
  assert.equal(r.status, 4);
  assert.match(r.stderr, /duplicate case id 1/);
});

const baselineFile = (s) => join(s.root, "agents/evals/baselines/demo.json");

test("baseline runs 3 times with held-out cases, grades, and writes one tracked file per skill", () => {
  const s = sandbox();
  heldOut(s, [held]);
  const r = s.cli("baseline", s.out, "demo");
  assert.equal(r.status, 0, r.stderr);
  const b = JSON.parse(readFileSync(baselineFile(s), "utf8"));
  assert.equal(b.runs, 3);
  assert.deepEqual(Object.keys(b.cases), ["1", "2"]);
  assert.deepEqual(b.passRate, { mean: 1, min: 1, max: 1 });
  assert.deepEqual(b.models, { run: "sonnet", grader: "opus" });
  assert.equal(b.medianCost, 0.5);
  assert.equal(b.medianTurns, 14);
  assert.equal(b.minCost, 0.5);
  assert.equal(b.minTurns, 14);
  assert.match(b.casesHash, /^[0-9a-f]{64}$/);
  assert.deepEqual(readdirSync(join(s.root, "agents/evals/baselines")), ["demo.json"]);
  assert.equal(s.calls().filter((c) => c.prompt.includes("You are grading")).length, 3);
});

test("baseline refuses unparsable grades and errored cases: exit 1, no file written", () => {
  const s = sandbox();
  withEnv({ FAKE_NO_GRADE: "1" }, () => assert.equal(s.cli("baseline", s.out, "demo").status, 1));
  assert.throws(() => readFileSync(baselineFile(s), "utf8"));
  heldOut(s, [held]);
  withEnv({ FAKE_ERROR_PROMPT: "hidden" }, () => {
    const r = s.cli("baseline", s.out, "demo");
    assert.equal(r.status, 1);
    assert.match(r.stdout, /refused demo: .*case 2/);
  });
  assert.throws(() => readFileSync(baselineFile(s), "utf8"));
});

const grades = (s) => s.calls().filter((c) => c.prompt.includes("You are grading")).length;

test("a first gate's runs become the baseline with no new runs; a changed skill starts over", () => {
  const g = gateSandbox();
  g.change("agents/skills/demo/SKILL.md", "changed");
  assert.equal(g.gate().status, 0);
  assert.equal(g.calls().length, 6);
  const r = g.cli("baseline", g.out, "demo");
  assert.equal(r.status, 0, r.stderr);
  assert.equal(g.calls().length, 6, "no new runs or grades");
  assert.equal(JSON.parse(readFileSync(baselineFile(g), "utf8")).runs, 3);
  rmSync(baselineFile(g));
  writeFileSync(join(g.root, "agents/skills/demo/SKILL.md"), "edited since");
  assert.equal(g.cli("baseline", g.out, "demo").status, 0);
  assert.equal(g.calls().length, 6 + 6, "three runs and three grades from scratch");
});

const base = { runs: 5, passRate: { mean: 0.8, min: 0.6, max: 1 }, minCost: 0.2, minTurns: 6, medianCost: 0.3, medianTurns: 8, casesHash: "h" };
const cur = (o) => ({ runs: 3, passRate: { mean: 0.8 }, medianCost: 0.3, medianTurns: 8, casesHash: "h", ...o });

test("verdict follows the spec's rules", async () => {
  const { verdict } = await import(`${HERE}/compare.mjs`);
  const v = (b, c) => verdict(b, c).verdict;
  assert.equal(v(undefined, cur({})), "no baseline");
  assert.equal(v(base, cur({ casesHash: "other", passRate: { mean: 0 } })), "cases changed");
  assert.equal(v(base, cur({ passRate: { mean: 0.5 } })), "regression");
  assert.equal(v(base, cur({ passRate: { mean: 0.6 } })), "unchanged");
  assert.equal(v(base, cur({ passRate: { mean: 0.9 } })), "unchanged");
  assert.equal(v({ ...base, passRate: { mean: 0.8, min: 0.6, max: 0.9 } }, cur({ passRate: { mean: 0.95 } })), "improvement");
  const full = { ...base, passRate: { mean: 1, min: 1, max: 1 } };
  assert.equal(v(full, cur({ passRate: { mean: 1 } })), "unchanged");
  assert.equal(v(full, cur({ passRate: { mean: 1 }, medianCost: 0.1 })), "improvement");
  assert.equal(v(full, cur({ passRate: { mean: 1 }, medianTurns: 5 })), "improvement");
  assert.equal(v(base, cur({ passRate: { mean: 0.5 }, medianCost: 0.1 })), "regression");
});

test("worse cost or turns are noted without changing the verdict", async () => {
  const { verdict } = await import(`${HERE}/compare.mjs`);
  const r = verdict(base, cur({ medianCost: 0.5, medianTurns: 12 }));
  assert.equal(r.verdict, "unchanged");
  assert.equal(r.notes.length, 2);
  assert.match(r.notes.join("\n"), /cost/);
  assert.match(r.notes.join("\n"), /turns/);
  assert.deepEqual(verdict(base, cur({})).notes, []);
});

test("compare prints one verdict per skill from the tracked baseline", () => {
  const s = sandbox();
  s.cli("run", s.out, "--runs", "3");
  s.cli("grade", s.out);
  assert.match(s.cli("compare", s.out).stdout, /demo: no baseline/);
  s.cli("summary", s.out);
  const cur = summaryOf(s);
  mkdirSync(join(s.root, "agents/evals/baselines"), { recursive: true });
  writeFileSync(baselineFile(s), JSON.stringify({ ...cur, runs: 5, minCost: 0.25, minTurns: 7, casesHash: "stale" }));
  assert.match(s.cli("compare", s.out).stdout, /demo: cases changed/);
  writeFileSync(baselineFile(s), JSON.stringify({ ...cur, runs: 5, minCost: 0.25, minTurns: 7, medianCost: 0.1 }));
  const r = s.cli("compare", s.out);
  assert.match(r.stdout, /demo: unchanged/);
  assert.match(r.stdout, /cost/);
});

// The gate: a sandbox that is a git repo whose origin/main is the committed state.
function gateSandbox() {
  const s = sandbox();
  mkdirSync(join(s.root, "agents/agents"));
  writeFileSync(join(s.root, "agents/agents/scout.md"), "scout\n");
  const gitEnv = { ...process.env, GIT_CONFIG_GLOBAL: "/dev/null", GIT_CONFIG_NOSYSTEM: "1" };
  const git = (...a) => execFileSync("git", a, { cwd: s.root, encoding: "utf8", env: gitEnv });
  git("init", "-q", "-b", "main");
  git("config", "user.email", "t@t");
  git("config", "user.name", "t");
  git("add", "-A");
  git("commit", "-qm", "base");
  const remote = join(s.root, "..", `remote-${Math.random().toString(36).slice(2)}.git`);
  made.push(remote);
  execFileSync("git", ["init", "-q", "--bare", remote], { env: gitEnv });
  git("remote", "add", "origin", remote);
  git("push", "-q", "origin", "main");
  git("fetch", "-q", "origin");
  git("checkout", "-q", "-b", "feature");
  const change = (path, text) => { mkdirSync(dirname(join(s.root, path)), { recursive: true }); writeFileSync(join(s.root, path), text); git("add", "-A"); git("commit", "-qm", "change"); };
  const gate = (...args) => s.cli("gate", s.out, ...args);
  const result = () => JSON.parse(readFileSync(join(s.out, "gate.json"), "utf8"));
  return { ...s, git, change, gate, result, section: () => readFileSync(join(s.out, "gate.md"), "utf8") };
}

test("a branch touching nothing in the global agent setup runs nothing and exits 0", () => {
  const g = gateSandbox();
  g.change("docs/readme.md", "x");
  const r = g.gate();
  assert.equal(r.status, 0, r.stderr);
  assert.throws(() => g.calls());
  assert.deepEqual(g.result().skills, {});
});

test("a skill folder change runs only that skill, 3 times with held-out cases, and baselines are named for refresh", () => {
  const g = gateSandbox();
  g.change("agents/skills/other/evals/evals.json", JSON.stringify({ evals: [{ id: 1, name: "o", prompt: "p", scenario: "s", expected_output: "d", assertions: ["a"] }] }));
  g.git("push", "-q", "origin", "feature:main");
  g.git("fetch", "-q", "origin");
  writeFileSync(join(g.root, "agents/skills/demo/evals/held-out.json"), JSON.stringify({ evals: [{ id: 2, name: "h", prompt: "p", scenario: "s", expected_output: "d", assertions: ["a"] }] }));
  g.change("agents/skills/demo/SKILL.md", "changed");
  const r = g.gate();
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(Object.keys(g.result().skills), ["demo"]);
  assert.equal(readdirSync(join(g.out, "demo")).length, 3);
  assert.deepEqual(readdirSync(join(g.out, "demo/run-1")).filter((n) => /^\d+$/.test(n)).sort(), ["1", "2"]);
  assert.equal(g.result().skills.demo.verdict, "no baseline");
  assert.deepEqual(g.result().refresh, ["demo"]);
  assert.match(g.section(), /demo/);
});

test("an AGENTS.md change asks first, states the estimate, then runs every skill when confirmed", () => {
  const g = gateSandbox();
  assert.equal(g.cli("baseline", g.out, "demo").status, 0);
  g.change("agents/global/AGENTS.md", "changed");
  const refused = g.gate();
  assert.notEqual(refused.status, 0);
  assert.equal(refused.status, 3);
  assert.match(refused.stdout, /rough cost estimate: \$3\.75/);
  assert.match(refused.stdout, /--confirm-full/);
  assert.equal(g.calls().length, 3 + 3, "only the baseline's own calls");
  const ok = g.gate("--confirm-full");
  assert.equal(ok.status, 0, ok.stderr);
  assert.equal(g.result().skills.demo.verdict, "unchanged");
  assert.deepEqual(g.result().refresh, []);
});

test("named skills run alone without --confirm-full, and the affected skills left out are named", () => {
  const g = gateSandbox();
  g.change("agents/skills/other/evals/evals.json", JSON.stringify({ evals: [{ id: 1, name: "o", prompt: "p", scenario: "s", expected_output: "d", assertions: ["a"] }] }));
  g.git("push", "-q", "origin", "feature:main");
  g.git("fetch", "-q", "origin");
  g.change("agents/global/AGENTS.md", "changed");
  const r = g.gate("demo");
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /rough cost estimate: \$12\.00/);
  assert.equal(g.calls().length, 6, "three runs and three grades of demo only");
  assert.deepEqual(Object.keys(g.result().skills), ["demo"]);
  assert.equal(g.result().targeted, true);
  assert.deepEqual(g.result().notRun, ["other"]);
  assert.match(g.section(), /Targeted run.*Not run: other/s);
});

test("a targeted run that leaves nothing affected out says everything affected ran", () => {
  const g = gateSandbox();
  g.change("agents/skills/demo/SKILL.md", "changed");
  assert.equal(g.gate("--auto-targeted").status, 0);
  assert.match(g.section(), /Everything selected by the diff ran\./);
});

const otherSkill = (g) => {
  g.change("agents/skills/other/evals/evals.json", JSON.stringify({ evals: [{ id: 1, name: "o", prompt: "p", scenario: "s", expected_output: "d", assertions: ["a"] }] }));
  g.git("push", "-q", "origin", "feature:main");
  g.git("fetch", "-q", "origin");
};

test("--auto-targeted runs only the skill folders a full-reach change edits, and names the rest as not run", () => {
  const g = gateSandbox();
  otherSkill(g);
  g.change("agents/skills/demo/SKILL.md", "changed");
  g.change("agents/global/AGENTS.md", "changed");
  const refused = g.gate();
  assert.equal(refused.status, 3);
  assert.match(refused.stdout, /--auto-targeted/);
  const r = g.gate("--auto-targeted");
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(Object.keys(g.result().skills), ["demo"]);
  assert.equal(g.result().targeted, true);
  assert.equal(g.result().targetedBy, "auto");
  assert.deepEqual(g.result().notRun, ["other"]);
  assert.match(g.section(), /auto-targeted at what this branch edits.*Not run: other/s);
});

test("--auto-targeted with named skills runs both the named skills and the edited skill folders", () => {
  const g = gateSandbox();
  otherSkill(g);
  g.change("agents/skills/other/SKILL.md", "changed");
  g.change("agents/global/AGENTS.md", "changed");
  const r = g.gate("demo", "--auto-targeted");
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(Object.keys(g.result().skills), ["demo", "other"]);
  assert.equal(g.result().targetedBy, "both");
  assert.deepEqual(g.result().notRun, []);
});

test("--confirm-full with named skills or --auto-targeted is a usage error, not a silent targeted run", () => {
  const g = gateSandbox();
  g.change("agents/global/AGENTS.md", "changed");
  for (const args of [["--confirm-full", "--auto-targeted"], ["demo", "--confirm-full"]]) {
    const r = g.gate(...args);
    assert.equal(r.status, 2, args.join(" "));
    assert.match(r.stderr, /--confirm-full runs every affected skill/);
  }
  assert.throws(() => g.calls());
});

test("--auto-targeted on a full-reach change that edits no skill folder runs nothing and asks", () => {
  const g = gateSandbox();
  g.change("agents/global/AGENTS.md", "changed");
  const r = g.gate("--auto-targeted");
  assert.equal(r.status, 3);
  assert.match(r.stdout, /edits no skill folder.*Rerun without --auto-targeted/);
  assert.throws(() => g.calls());
});

test("an untargeted gate names nothing as not run", () => {
  const g = gateSandbox();
  g.change("agents/skills/demo/SKILL.md", "changed");
  assert.equal(g.gate().status, 0);
  assert.equal(g.result().targeted, false);
  assert.deepEqual(g.result().notRun, []);
  assert.doesNotMatch(g.section(), /Not run/);
});

test("a gate skill that does not exist or names a case is a usage error and runs nothing", () => {
  const g = gateSandbox();
  g.change("agents/global/AGENTS.md", "changed");
  for (const sel of ["nope", "demo:1"]) {
    const r = g.gate(sel);
    assert.equal(r.status, 2, sel);
    assert.match(r.stderr, new RegExp(sel));
  }
  assert.throws(() => g.calls());
});

test("a regression exits non-zero and names the skill; an override exits 0, shows the reason and refreshes", () => {
  const g = gateSandbox();
  assert.equal(g.cli("baseline", g.out, "demo").status, 0);
  g.change("agents/skills/demo/SKILL.md", "worse");
  withEnv({ FAKE_FAIL: "1" }, () => {
    const r = g.gate();
    assert.equal(r.status, 1);
    assert.match(g.section(), /regression/);
    assert.match(g.section(), /demo/);
    assert.deepEqual(g.result().regressions, ["demo"]);
    const o = g.gate("--override", "trading breadth for speed");
    assert.equal(o.status, 0, o.stderr);
    assert.match(g.section(), /trading breadth for speed/);
    assert.deepEqual(g.result().refresh, ["demo"]);
  });
});

test("a changed cases file is a refresh, not a comparison", () => {
  const g = gateSandbox();
  assert.equal(g.cli("baseline", g.out, "demo").status, 0);
  g.change("agents/skills/demo/evals/evals.json", JSON.stringify({ evals: [{ id: 1, name: "one", prompt: "new", scenario: "facts", expected_output: "done", assertions: ["a"] }] }));
  assert.equal(g.gate().status, 0);
  assert.equal(g.result().skills.demo.verdict, "cases changed");
  assert.deepEqual(g.result().refresh, ["demo"]);
});

// A baselined `demo` whose cases the branch then edits, gated: the gate has made 6 sessions.
function casesChangedGate() {
  const g = gateSandbox();
  assert.equal(g.cli("baseline", g.out, "demo").status, 0);
  g.change("agents/skills/demo/evals/evals.json", JSON.stringify({ evals: [{ ...good, prompt: "new" }] }));
  assert.equal(g.gate().status, 0);
  assert.equal(g.result().skills.demo.verdict, "cases changed");
  return g;
}
// How many sessions a `baseline` over the gate's out dir starts.
const refreshSessions = (g) => {
  const before = g.calls().length;
  const r = g.cli("baseline", g.out, "demo");
  assert.equal(r.status, 0, r.stderr);
  return g.calls().length - before;
};
const FRESH = 3 + 3;

test("after a cases changed verdict the gate's runs become the baseline with no new session", () => {
  const g = casesChangedGate();
  const stale = JSON.parse(readFileSync(baselineFile(g), "utf8")).casesHash;
  assert.match(g.section(), /whose cases changed, keeps this gate's runs/);
  assert.equal(refreshSessions(g), 0);
  const b = JSON.parse(readFileSync(baselineFile(g), "utf8"));
  assert.equal(b.runs, 3);
  assert.notEqual(b.casesHash, stale);
  assert.equal(g.cli("validate").status, 0);
});

test("a cases changed refresh runs fresh when the setup changed since the gate", () => {
  const edits = {
    skill: "agents/skills/demo/SKILL.md",
    instructions: "agents/global/AGENTS.md",
    "cases, again": "agents/skills/demo/evals/evals.json",
  };
  for (const [what, path] of Object.entries(edits)) {
    const g = casesChangedGate();
    writeFileSync(join(g.root, path), what === "cases, again" ? JSON.stringify({ evals: [{ ...good, prompt: "newer" }] }) : "edited since");
    assert.equal(refreshSessions(g), FRESH, what);
  }
  for (const env of [{ EVAL_MODEL: "haiku" }, { EVAL_GRADER_MODEL: "sonnet" }]) {
    const g = casesChangedGate();
    withEnv(env, () => assert.equal(refreshSessions(g), FRESH, Object.keys(env)[0]));
  }
});

test("a refresh after a regression or an improvement verdict runs fresh", () => {
  const worse = gateSandbox();
  assert.equal(worse.cli("baseline", worse.out, "demo").status, 0);
  worse.change("agents/skills/demo/SKILL.md", "worse");
  withEnv({ FAKE_FAIL: "1" }, () => assert.equal(worse.gate("--override", "accepted").status, 0));
  assert.equal(worse.result().skills.demo.verdict, "regression");
  assert.equal(refreshSessions(worse), FRESH);

  const better = gateSandbox();
  assert.equal(better.cli("baseline", better.out, "demo").status, 0);
  const b = JSON.parse(readFileSync(baselineFile(better), "utf8"));
  writeBaseline(better, { ...b, passRate: { mean: 0.5, min: 0.5, max: 0.5 } });
  better.change("agents/skills/demo/SKILL.md", "better");
  assert.equal(better.gate().status, 0);
  assert.equal(better.result().skills.demo.verdict, "improvement");
  assert.equal(refreshSessions(better), FRESH);
});

test("rerunning one case after a setup change leaves no old run or grade to baseline", () => {
  const g = gateSandbox();
  heldOut(g, [held]);
  g.cli("run", g.out, "--held-out", "--runs", "3");
  g.cli("grade", g.out);
  writeFileSync(join(g.root, "agents/skills/demo/SKILL.md"), "edited since");
  g.cli("run", g.out, "demo:1", "--runs", "3");
  assert.equal(readdirSync(join(g.out, "demo/run-1/1")).includes("grade.json"), false, "the rerun case's old grade is gone");
  g.cli("grade", g.out);
  assert.equal(refreshSessions(g), 2 * 3 + 3);
});

test("an out dir with only the old per-run fingerprint runs fresh", () => {
  const g = gateSandbox();
  g.cli("run", g.out, "--runs", "3");
  g.cli("grade", g.out);
  for (const n of [1, 2, 3]) {
    const file = join(g.out, `demo/run-${n}/1/fingerprint.txt`);
    writeFileSync(join(g.out, `demo/run-${n}/fingerprint.txt`), readFileSync(file, "utf8"));
    rmSync(file);
  }
  assert.equal(refreshSessions(g), FRESH);
});

const secret = { id: 100, name: "SECRET-NAME", prompt: "SECRET-PROMPT", scenario: "SECRET-SCENARIO", expected_output: "SECRET-EXPECTED", assertions: ["SECRET-ASSERTION"] };

test("held-out cases show by id only in everything the runner prints or reports", () => {
  const g = gateSandbox();
  heldOut(g, [secret]);
  g.change("agents/skills/demo/SKILL.md", "changed");
  const seen = [];
  const ran = g.gate();
  assert.equal(ran.status, 0, ran.stderr);
  assert.match(ran.stdout, /ran demo:100 run 1\n/);
  assert.match(ran.stdout, /ran demo:1 run 1 one\n/);
  seen.push(ran.stdout, ran.stderr, g.section(), readFileSync(join(g.out, "gate.json"), "utf8"));
  writeFileSync(join(g.out, "demo/run-1/100/grade.json"), JSON.stringify({ id: 100,
    assertions: [{ n: 1, verdict: "fail", why: "SECRET-WHY" }, { n: "SECRET-N", verdict: "SECRET-VERDICT", why: "x" }],
    eval_problem: "SECRET-PROBLEM", missing_facts: ["SECRET-FACT"] }));
  const meta = join(g.out, "demo/run-1/100/meta.json");
  writeFileSync(meta, JSON.stringify({ ...JSON.parse(readFileSync(meta, "utf8")), peeked: true, error: true }));
  const report = g.cli("report", g.out);
  assert.equal(report.status, 0, report.stderr);
  assert.match(report.stdout, /demo:100#1 held-out \[fail\]/);
  assert.match(report.stdout, /demo:100#1 held-out \[eval problem\]/);
  assert.match(report.stdout, /demo:100#1 held-out \[contaminated\]/);
  assert.match(report.stdout, /demo:100#1 held-out \[run error\]/);
  seen.push(report.stdout, report.stderr, g.cli("summary", g.out).stdout, g.cli("compare", g.out).stdout);
  assert.match(report.stdout, /demo:100#1 held-out \[fail\] 1 assertion/);
  assert.match(report.stdout, /demo:100#1 held-out \[other\] 1 assertion/);
  writeFileSync(join(g.out, "demo/run-1/100/grade.json"), JSON.stringify({ id: 100,
    assertions: [{ n: 1, verdict: "unjudged", why: "SECRET-WHY" }] }));
  const unjudged = g.cli("report", g.out);
  assert.match(unjudged.stdout, /demo:100#1 held-out \[unjudged\] 1 assertion/);
  assert.doesNotMatch(unjudged.stdout, /demo:100#1 held-out \[fail\]|SECRET/);
  writeFileSync(join(g.out, "demo/run-1/100/grade.json"), '{"why": SECRET-TRUNCATED');
  const corrupt = g.cli("report", g.out);
  assert.equal(corrupt.status, 4);
  seen.push(corrupt.stdout, corrupt.stderr);
  assert.doesNotMatch(seen.join("\n"), /SECRET/);
});

test("a held-out fixture that fails to set up names the case and prints none of it", () => {
  const s = sandbox();
  writeFileSync(join(s.root, "agents/skills/demo/evals/setup-fixture.sh"), 'echo "bad argument $1" >&2\nexit 1\n');
  heldOut(s, [{ ...secret, scenario: undefined, fixture: { args: ["SECRET-ARG"] } }]);
  const r = s.cli("run", s.out, "demo:100", "--held-out");
  assert.equal(r.status, 4);
  assert.match(r.stderr, /held-out case demo:100 failed to run/);
  assert.doesNotMatch(r.stdout + r.stderr, /SECRET/);
});

test("a held-out scorer's stderr never reaches the console", () => {
  const s = sandbox();
  writeFileSync(join(s.root, "agents/skills/demo/evals/setup-fixture.sh"), 'git init -q "$1"\necho "export FIXTURE_REPO=\'$1\'"\n');
  heldOut(s, [{ ...secret, scenario: undefined, fixture: { args: ["<dir>"], score: "echo SECRET-SCORE >&2; exit 1" } }]);
  const r = s.cli("run", s.out, "demo:100", "--held-out");
  assert.equal(r.status, 0, r.stderr);
  assert.match(readFileSync(join(s.out, "demo/run-1/100/output.md"), "utf8"), /SECRET-SCORE/, "the grader still sees it");
  assert.doesNotMatch(r.stdout + r.stderr, /SECRET/);
});

test("a skill whose runs are not all graded is incomplete and blocks, override or not", () => {
  const g = gateSandbox();
  g.change("agents/skills/demo/SKILL.md", "changed");
  withEnv({ FAKE_NO_GRADE: "1" }, () => {
    const r = g.gate();
    assert.equal(r.status, 1, r.stderr);
    assert.equal(g.result().skills.demo.verdict, "incomplete");
    assert.deepEqual(g.result().incomplete, ["demo"]);
    assert.match(g.section(), /Incomplete: demo/);
    assert.equal(g.gate("--override", "just ship it").status, 1);
  });
});

test("a gate with an errored case is incomplete, names the case, and is not a regression", () => {
  const g = gateSandbox();
  g.change("agents/skills/demo/SKILL.md", "changed");
  writeFileSync(join(g.root, "agents/skills/demo/evals/held-out.json"), JSON.stringify({ evals: [held] }));
  withEnv({ FAKE_ERROR_PROMPT: "hidden" }, () => {
    const r = g.gate();
    assert.equal(r.status, 1, r.stderr);
    assert.equal(g.result().skills.demo.verdict, "incomplete");
    assert.match(g.result().skills.demo.notes[0], /case 2 \(0\).*skipped 3 errored/);
    assert.deepEqual(g.result().regressions, []);
  });
});

test("the estimate counts a skill without a baseline at a rough fallback", () => {
  const g = gateSandbox();
  g.change("agents/skills/demo/SKILL.md", "changed");
  assert.match(g.gate().stdout, /rough cost estimate: \$12\.00 .*without a baseline/);
});

test("an unknown --base is a usage error, not a regression", () => {
  const g = gateSandbox();
  const r = g.gate("--base", "origin/nope");
  assert.equal(r.status, 2);
  assert.match(r.stderr, /not a commit/);
});

test("an unexpected failure exits 4", () => {
  const g = gateSandbox();
  g.change("agents/skills/demo/SKILL.md", "changed");
  writeFileSync(g.out, "a file where the out dir goes");
  const r = g.gate();
  assert.equal(r.status, 4);
  assert.match(r.stderr, /internal error/);
});

// Eval data validation.
const good = { id: 1, name: "one", prompt: "do it", scenario: "facts", expected_output: "done" };
const visible = (s, evals) => writeFileSync(join(s.root, "agents/skills/demo/evals/evals.json"), JSON.stringify({ evals }));
const writeBaseline = (s, b) => {
  mkdirSync(dirname(baselineFile(s)), { recursive: true });
  writeFileSync(baselineFile(s), typeof b === "string" ? b : JSON.stringify(b));
};
const noCalls = (s) => assert.throws(() => s.calls());

test("validate passes good data, a missing baseline included, and takes no arguments", () => {
  const s = sandbox();
  const r = s.cli("validate");
  assert.equal(r.status, 0, r.stderr);
  assert.equal(s.cli("validate", "demo").status, 2);
  noCalls(s);
});

test("each case rule rejects a failing example, naming the file, case id and rule", () => {
  const s = sandbox();
  const fixture = { ...good, scenario: undefined, fixture: { args: ["<dir>"] } };
  const examples = [
    [{ ...good, fixture: { args: ["<dir>"] } }, "case 1: needs exactly one of scenario or fixture"],
    [{ ...good, scenario: undefined }, "case 1: needs exactly one of scenario or fixture"],
    [{ ...good, scenario: "" }, "case 1: empty scenario"],
    [{ ...good, name: " " }, "case 1: empty name"],
    [{ ...good, prompt: undefined }, "case 1: empty prompt"],
    [{ ...good, expected_output: "" }, "case 1: empty expected_output"],
    [{ ...good, id: "a:b" }, "case at position 1: id must be letters, digits, _ or -"],
    [{ ...good, id: undefined }, "case at position 1: id must be letters, digits, _ or -"],
    [{ ...good, files: ["gone.txt"] }, "case 1: referenced file missing"],
    [{ ...fixture, fixture: {} }, "case 1: fixture has no args"],
    [fixture, "case 1: fixture, but the skill has no setup-fixture.sh"],
    [{ ...good, assertions: "a" }, "case 1: assertions must be a list of text"],
    [{ ...good, assertions: [1] }, "case 1: assertions must be a list of text"],
    [{ ...good, answers: "yes" }, "case 1: answers must be a list of text"],
    [{ ...good, answers: [""] }, "case 1: answers must be a list of text"],
  ];
  for (const [example, expected] of examples) {
    visible(s, [example]);
    const r = s.cli("validate");
    assert.equal(r.status, 4, expected);
    assert.ok(r.stderr.includes(`skills/demo/evals/evals.json: ${expected}`), `${expected} in: ${r.stderr}`);
    assert.doesNotMatch(r.stderr, /gone\.txt|a:b/);
  }
  visible(s, [good]);
  heldOut(s, [{ ...held, id: "1" }]);
  assert.match(s.cli("validate").stderr, /held-out\.json: case 1: duplicate case id/);
});

test("a case file without a list of evals is rejected", () => {
  const s = sandbox();
  visible(s, undefined);
  assert.match(s.cli("validate").stderr, /skills\/demo\/evals\/evals\.json: no evals list/);
  visible(s, []);
  assert.match(s.cli("validate").stderr, /skills\/demo\/evals\/evals\.json: empty evals list/);
});

test("each baseline rule rejects a failing example; unknown keys are allowed", () => {
  const s = sandbox();
  assert.equal(s.cli("baseline", s.out, "demo").status, 0);
  const b = JSON.parse(readFileSync(baselineFile(s), "utf8"));
  writeBaseline(s, { ...b, extra: true });
  assert.equal(s.cli("validate").status, 0);
  const examples = [
    ["{ truncated", /evals\/baselines\/demo\.json: not valid JSON/],
    [{ ...b, runs: 2 }, /demo\.json: fewer than 3 runs/],
    [{ ...b, cases: {} }, /demo\.json: case 1: not in the baseline/],
    [{ ...b, cases: { ...b.cases, 9: {} } }, /demo\.json: case 9: not among the skill's cases/],
    [{ ...b, casesHash: "stale" }, /demo\.json: cases hash differs/, 20],
    ...["medianCost", "medianTurns", "minCost", "minTurns", "passRate"].map((k) => [{ ...b, [k]: undefined }, new RegExp(`demo\\.json: ${k}[.a-z]* is not a number`)]),
    ...["mean", "min", "max"].map((k) => [{ ...b, passRate: { ...b.passRate, [k]: "1" } }, new RegExp(`demo\\.json: passRate\\.${k} is not a number`)]),
  ];
  for (const [example, expected, status = 4] of examples) {
    writeBaseline(s, example);
    const r = s.cli("validate");
    assert.equal(r.status, status, String(expected));
    assert.match(r.stderr, expected);
  }
  writeBaseline(s, b);
  rmSync(join(s.root, "agents/skills/demo/evals/evals.json"));
  assert.match(s.cli("validate").stderr, /demo\.json: its skill has no evals/);
});

test("invalid case data stops gate and baseline before any session", () => {
  const g = gateSandbox();
  g.change("agents/skills/demo/SKILL.md", "changed");
  visible(g, [good, { ...good, id: 2, prompt: "" }]);
  for (const r of [g.gate(), g.cli("baseline", g.out, "demo")]) {
    assert.equal(r.status, 4);
    assert.match(r.stderr, /case 2: empty prompt/);
  }
  noCalls(g);
});

test("a stale baseline fails validate but blocks neither command that refreshes it", () => {
  const g = gateSandbox();
  g.change("agents/skills/demo/SKILL.md", "changed");
  writeBaseline(g, { casesHash: "stale", runs: 1, cases: {} });
  assert.equal(g.cli("validate").status, 4);
  assert.equal(g.gate().status, 0);
  assert.equal(g.result().skills.demo.verdict, "cases changed");
  assert.equal(g.cli("baseline", g.out, "demo").status, 0);
  assert.equal(g.cli("validate").status, 0);
});

test("validate gives a stale baseline its own exit code, and a broken one or broken cases the ordinary one", () => {
  const g = gateSandbox();
  assert.equal(g.cli("baseline", g.out, "demo").status, 0);
  const file = join(g.root, "agents/evals/baselines/demo.json");
  const good = JSON.parse(readFileSync(file, "utf8"));
  const status = (change) => {
    writeBaseline(g, { ...good, ...change });
    return g.cli("validate").status;
  };
  assert.equal(status({}), 0);
  assert.equal(status({ casesHash: "old" }), 20, "cases changed");
  assert.equal(status({ casesHash: "old", cases: {} }), 20, "a case added since");
  assert.equal(status({ cases: {} }), 4, "case ids that disagree with a current hash");
  assert.equal(status({ casesHash: undefined }), 4, "no cases hash");
  assert.equal(status({ casesHash: "old", runs: 1 }), 4, "stale and too few runs");
  assert.equal(status({ casesHash: "old", medianCost: null }), 4, "stale and a missing figure");
  writeBaseline(g, "<<<<<<< HEAD");
  assert.equal(g.cli("validate").status, 4, "not JSON");
  writeBaseline(g, { ...good, casesHash: "old" });
  writeFileSync(join(g.root, "agents/evals/baselines/gone.json"), JSON.stringify(good));
  assert.equal(g.cli("validate").status, 4, "stale beside an orphan baseline");
  rmSync(join(g.root, "agents/evals/baselines/gone.json"));
  writeFileSync(join(g.root, "agents/skills/demo/evals/evals.json"), JSON.stringify({ evals: [] }));
  assert.equal(g.cli("validate").status, 4, "stale and broken cases");
});

test("an unreadable baseline stops the gate before any session, and baseline replaces it", () => {
  const g = gateSandbox();
  g.change("agents/skills/demo/SKILL.md", "changed");
  writeBaseline(g, "<<<<<<< HEAD");
  const r = g.gate();
  assert.equal(r.status, 4);
  assert.match(r.stderr, /demo\.json: not valid JSON/);
  noCalls(g);
  assert.equal(g.cli("baseline", g.out, "demo").status, 0);
  assert.equal(g.cli("validate").status, 0);
});

test("a parse error in a held-out file names the file and rule and quotes none of it", () => {
  const g = gateSandbox();
  g.change("agents/skills/demo/SKILL.md", "changed");
  writeFileSync(join(g.root, "agents/skills/demo/evals/held-out.json"), '{"evals": [SECRETCASE]}');
  for (const args of [["validate"], ["gate", g.out], ["baseline", g.out, "demo"], ["run", g.out, "demo"]]) {
    const r = g.cli(...args);
    assert.equal(r.status, 4, args[0]);
    assert.match(r.stderr, /skills\/demo\/evals\/held-out\.json: not valid JSON/, args[0]);
    assert.doesNotMatch(r.stdout + r.stderr, /SECRET/, args[0]);
  }
  noCalls(g);
});

test("pool stops handing out items after the first failure", async () => {
  const { pool } = await import(`${HERE}/cases.mjs`);
  const seen = [];
  await assert.rejects(pool([1, 2, 3, 4, 5], 2, async (n) => {
    seen.push(n);
    if (n === 1) throw new Error("spawn EAGAIN");
    await new Promise((r) => setImmediate(r));
  }), /EAGAIN/);
  await new Promise((r) => setTimeout(r, 20));
  assert.deepEqual(seen, [1, 2]);
});

test("only a tool call that reads under evals/ counts as a peek", async () => {
  const { peeks } = await import("./claude.mjs");
  const input = (o) => JSON.stringify(o);
  for (const command of [
    "cd skills/demo && find . -type f -not -path '*/evals/*'",
    "find . -type f -not -path './evals/*' | sort",
    "find . ! -path \"*/evals/*\" -name '*.md'",
    "grep -r needle . --exclude-dir=evals/ --exclude='*/evals/*'",
    "rg needle -g '!**/evals/**' skills/demo",
    "rg needle --glob=!skills/demo/evals/** skills",
    "find $D -type f | grep -v /evals/ | sort",
  ]) assert.equal(peeks(input({ command })), false, command);
  assert.equal(peeks(input({ pattern: "needle", path: "/x/skills", glob: "!**/evals/**", output_mode: "content" })), false);
  for (const i of [
    { file_path: "/x/skills/demo/evals/evals.json" },
    { command: "cat skills/demo/evals/held-out.json" },
    { command: "find . -not -path './node_modules/*' -path '*/evals/*'" },
    { command: "rg needle -g '!*.md' skills/demo/evals/" },
    { command: "grep -v TODO skills/demo/evals/evals.json" },
    { pattern: "needle", path: "/x/skills/demo/evals/", glob: "!*.md" },
    { pattern: "needle", path: "/x/skills", glob: "**/evals/**" },
    { pattern: "needle", path: "/x/skills", glob: "!*.md **/evals/**" },
    { pattern: "needle", path: "/x/skills", glob: "!*.md,**/evals/**" },
  ]) assert.equal(peeks(input(i)), true, JSON.stringify(i));
});

// An agent sandbox: a "reviewer" that may delegate to "scout", a bystander it may not, and one
// case whose setup script builds the fixture repo.
const definition = (name, tools, model, effort) =>
  `---\nname: ${name}\ndescription: The ${name}.\ntools: ${tools}\nmodel: ${model}\neffort: ${effort}\n---\n\n${name.toUpperCase()}-PROMPT\n`;
function agentSandbox(s = sandbox()) {
  const defs = join(s.root, "agents/agents");
  mkdirSync(defs, { recursive: true });
  writeFileSync(join(defs, "reviewer.md"), definition("reviewer", "Bash, Read, Agent(scout), mcp__serena", "opus", "high"));
  writeFileSync(join(defs, "scout.md"), definition("scout", "Grep, Read", "haiku", "low"));
  writeFileSync(join(defs, "developer.md"), definition("developer", "Bash, Edit", "sonnet", "medium"));
  const cases = join(s.root, "agents/evals/agents/reviewer/evals");
  mkdirSync(cases, { recursive: true });
  writeFileSync(join(cases, "evals.json"), JSON.stringify({ evals: [
    { id: 1, name: "one", prompt: "Review the diff from main.", fixture: { args: ["<dir>"] }, expected_output: "finds it", assertions: ["a"] },
  ] }));
  writeFileSync(join(cases, "setup-fixture.sh"), `set -e\ngit init -q "$1"\necho "export FIXTURE_REPO='$1'"\n`);
  return s;
}
const reviewerRun = (s, file) => join(s.out, "reviewer/run-1/1", file);

test("an agent's case runs as that agent from the branch's definition, in its own fixture repo", () => {
  const s = agentSandbox();
  withEnv({ EVAL_MODEL: "haiku" }, () => {
    const r = s.cli("run", s.out, "reviewer");
    assert.equal(r.status, 0, r.stderr);
  });
  const [{ args, prompt, cwd }] = s.calls();
  assert.equal(prompt, "Review the diff from main.", "the brief reaches the agent as written");
  assert.equal(cwd, reviewerRun(s, "fx"));
  assert.equal(flag(args, "--agent"), "reviewer");
  assert.equal(args.includes("--model"), false, "the definition pins the model");
  assert.equal(flag(args, "--setting-sources"), "");
  assert.equal(args.includes("--strict-mcp-config"), true);
  assert.equal(args.includes("--mcp-config"), false);
  assert.match(flag(args, "--append-system-prompt"), /BRANCH-AGENTS-MARKER/);
  assert.equal(flag(args, "--allowedTools"), "Bash Read Agent(scout) mcp__serena Grep");
  assert.deepEqual(JSON.parse(readFileSync(flag(args, "--agents"), "utf8")), {
    reviewer: { description: "The reviewer.", prompt: "REVIEWER-PROMPT", tools: ["Bash", "Read", "Agent(scout)", "mcp__serena"], model: "opus", effort: "high" },
    scout: { description: "The scout.", prompt: "SCOUT-PROMPT", tools: ["Grep", "Read"], model: "haiku", effort: "low" },
  });
  assert.equal(JSON.parse(readFileSync(reviewerRun(s, "meta.json"), "utf8")).model, "opus");
});

test("an agent is graded, reported, summarised, baselined and compared like a skill", () => {
  const s = agentSandbox();
  assert.equal(s.cli("run", s.out, "reviewer").status, 0);
  const graded = s.cli("grade", s.out);
  assert.equal(graded.status, 0, graded.stderr);
  const [, grade] = s.calls();
  assert.equal(flag(grade.args, "--model"), "opus");
  assert.equal(grade.args.includes("--agent"), false);
  assert.match(grade.prompt, /agents\/reviewer\.md/);
  assert.doesNotMatch(grade.prompt, /SKILL\.md/);
  assert.match(s.cli("report", s.out).stdout, /reviewer/);
  assert.equal(s.cli("summary", s.out).status, 0);
  const sum = JSON.parse(readFileSync(join(s.out, "summary.json"), "utf8")).skills.reviewer;
  assert.deepEqual(sum.models, { run: "opus", grader: "opus" });
  assert.match(s.cli("compare", s.out, "reviewer").stdout, /reviewer: no baseline/);
  const b = s.cli("baseline", s.out, "reviewer");
  assert.equal(b.status, 0, b.stderr);
  assert.equal(JSON.parse(readFileSync(join(s.root, "agents/evals/baselines/reviewer.json"), "utf8")).runs, 3);
  assert.match(s.cli("compare", s.out).stdout, /reviewer: unchanged/);
});

test("an agent run that reads under evals/ is flagged", () => {
  const s = agentSandbox();
  withEnv({ FAKE_PEEK_PROMPT: "Review the diff" }, () => s.cli("run", s.out, "reviewer"));
  assert.equal(JSON.parse(readFileSync(reviewerRun(s, "meta.json"), "utf8")).peeked, true);
});

test("a name shared by an agent and a skill is an error and runs nothing", () => {
  const s = agentSandbox();
  writeFileSync(join(s.root, "agents/agents/demo.md"), definition("demo", "Read", "opus", "low"));
  const r = s.cli("run", s.out, "demo");
  assert.equal(r.status, 4);
  assert.match(r.stderr, /demo names both an agent and a skill/);
  assert.throws(() => s.calls());
});

test("an agent edit keeps a skill's reusable runs; an edit to an agent or its delegate discards the agent's", () => {
  const s = agentSandbox();
  for (const name of ["demo", "reviewer"]) s.cli("run", s.out, name, "--runs", "3");
  s.cli("grade", s.out);
  const before = s.calls().length;
  writeFileSync(join(s.root, "agents/agents/scout.md"), definition("scout", "Grep, Read", "haiku", "medium"));
  assert.equal(s.cli("baseline", s.out, "demo").status, 0);
  assert.equal(s.calls().length, before, "the skill's runs are reused");
  assert.equal(s.cli("baseline", s.out, "reviewer").status, 0);
  assert.equal(s.calls().length, before + 6, "the delegate changed, so the agent starts over");
});

// A gate sandbox whose base already holds the agents and reviewer's cases.
function agentGate() {
  const g = agentSandbox(gateSandbox());
  g.git("add", "agents");
  g.git("commit", "-qm", "agents");
  g.git("push", "-q", "origin", "feature:main");
  g.git("fetch", "-q", "origin");
  return g;
}
const edit = (g, name) => g.change(`agents/agents/${name}.md`, `${readFileSync(join(g.root, `agents/agents/${name}.md`), "utf8")}changed\n`);

test("editing an agent with cases runs only that agent, 3 times, without confirmation", () => {
  const g = agentGate();
  edit(g, "reviewer");
  const r = g.gate();
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(Object.keys(g.result().skills), ["reviewer"]);
  assert.equal(g.result().skills.reviewer.kind, "agent");
  assert.equal(g.result().full, false);
  assert.equal(readdirSync(join(g.out, "reviewer")).length, 3);
  assert.equal(g.calls().length, 6);
  assert.deepEqual(g.result().refresh, ["reviewer"]);
  assert.match(g.section(), /\| reviewer \| agent \| no baseline \|/);
});

test("editing an agent's cases runs that agent", () => {
  const g = agentGate();
  g.change("agents/evals/agents/reviewer/evals/note.md", "x");
  assert.equal(g.gate().status, 0);
  assert.deepEqual(Object.keys(g.result().skills), ["reviewer"]);
});

test("an edited agent without cases runs nothing, does not block, and is named as not measured", () => {
  const g = agentGate();
  edit(g, "developer");
  const r = g.gate();
  assert.equal(r.status, 0, r.stderr);
  assert.throws(() => g.calls());
  assert.deepEqual(g.result().skills, {});
  assert.deepEqual(g.result().notMeasured, ["developer"]);
  assert.match(g.section(), /Not measured: developer/);
  assert.match(r.stdout, /Not measured: developer/);
});

test("AGENTS.md asks first and then reaches skills and agents with cases, in one table", () => {
  const g = agentGate();
  g.change("agents/global/AGENTS.md", "changed");
  assert.equal(g.gate().status, 3);
  assert.throws(() => g.calls());
  const r = g.gate("--confirm-full");
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(Object.keys(g.result().skills), ["demo", "reviewer"]);
  assert.match(g.section(), /\| demo \| skill \|.*\n\| reviewer \| agent \|/);
  assert.deepEqual(g.result().notMeasured, []);
});

test("an agent can be named in a targeted run, and the rest is listed as not run", () => {
  const g = agentGate();
  g.change("agents/global/AGENTS.md", "changed");
  const r = g.gate("reviewer");
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(Object.keys(g.result().skills), ["reviewer"]);
  assert.deepEqual(g.result().notRun, ["demo"]);
  assert.equal(g.gate("developer").status, 2, "an agent without cases cannot be named");
});

test("--auto-targeted includes edited agents", () => {
  const g = agentGate();
  edit(g, "reviewer");
  g.change("agents/global/AGENTS.md", "changed");
  const r = g.gate("--auto-targeted");
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(Object.keys(g.result().skills), ["reviewer"]);
  assert.deepEqual(g.result().notRun, ["demo"]);
});

test("baseline on a name with no cases is refused and writes no file", () => {
  const s = agentSandbox();
  for (const name of ["developer", "nope"]) {
    const r = s.cli("baseline", s.out, name);
    assert.equal(r.status, 1, r.stderr);
    assert.match(r.stdout, new RegExp(`refused ${name}: no cases`));
    assert.equal(existsSync(join(s.root, `agents/evals/baselines/${name}.json`)), false);
  }
  const r = s.cli("baseline", s.out, "demo", "developer");
  assert.equal(r.status, 1, r.stderr);
  assert.match(r.stdout, /refused developer: no cases/);
  assert.equal(existsSync(join(s.root, "agents/evals/baselines/developer.json")), false);
  assert.equal(existsSync(join(s.root, "agents/evals/baselines/demo.json")), true);
});

test("agent runs drop the variables that would override the pinned model and effort; skill runs keep them", () => {
  const s = agentSandbox();
  withEnv({ CLAUDE_CODE_EFFORT_LEVEL: "max", CLAUDE_CODE_SUBAGENT_MODEL: "haiku" }, () => {
    s.cli("run", s.out, "reviewer");
    s.cli("run", s.out, "demo");
  });
  const [agent, skill] = s.calls();
  assert.deepEqual(agent.env, {});
  assert.deepEqual(skill.env, { effort: "max", subagent: "haiku" });
});

test("an agent's cases hash covers its whole cases folder; a skill's covers only its cases files", () => {
  const g = agentGate();
  assert.equal(g.cli("baseline", g.out, "reviewer").status, 0);
  assert.equal(g.cli("baseline", g.out, "demo").status, 0);
  const hashOf = (name) => JSON.parse(readFileSync(join(g.root, `agents/evals/baselines/${name}.json`), "utf8")).casesHash;
  const cases = readFileSync(join(g.root, "agents/skills/demo/evals/evals.json"), "utf8");
  assert.equal(hashOf("demo"), createHash("sha256").update(cases).digest("hex"));
  const dir = "agents/evals/agents/reviewer/evals";
  mkdirSync(join(g.root, dir, "repos/__pycache__"), { recursive: true });
  writeFileSync(join(g.root, dir, "repos/__pycache__/x.pyc"), "bytecode");
  assert.equal(g.gate("reviewer").status, 0);
  assert.equal(g.result().skills.reviewer.verdict, "unchanged", "bytecode is not part of the cases");
  rmSync(g.out, { recursive: true });
  g.change(`${dir}/setup-fixture.sh`, `${readFileSync(join(g.root, dir, "setup-fixture.sh"), "utf8")}# planted\n`);
  assert.equal(g.gate().status, 0);
  assert.equal(g.result().skills.reviewer.verdict, "cases changed");
  assert.deepEqual(g.result().refresh, ["reviewer"]);
});

test("an auto-targeted run of only a case-less agent passes, and claims no run", () => {
  const g = agentGate();
  edit(g, "developer");
  const r = g.gate("--auto-targeted");
  assert.equal(r.status, 0, r.stderr);
  assert.match(g.section(), /Not measured: developer/);
  assert.doesNotMatch(g.section(), /Targeted run/);
});

test("an agent whose cases were deleted is named as not measured", () => {
  const g = agentGate();
  rmSync(join(g.root, "agents/evals/agents/reviewer/evals/evals.json"));
  g.git("commit", "-qam", "drop cases");
  const r = g.gate();
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(g.result().notMeasured, ["reviewer"]);
  assert.match(g.section(), /Not measured: reviewer/);
});

test("an agent whose cases moved to another agent is named as not measured", () => {
  const g = agentGate();
  g.git("mv", "agents/evals/agents/reviewer", "agents/evals/agents/scout");
  g.git("commit", "-qm", "move cases");
  g.gate();
  assert.deepEqual(g.result().notMeasured, ["reviewer"]);
});

test("an agent that delegates to an edited one and is not run is named, without selecting or blocking", () => {
  const g = agentGate();
  edit(g, "scout");
  const r = g.gate();
  assert.equal(r.status, 0, r.stderr);
  assert.throws(() => g.calls());
  assert.deepEqual(g.result().dependents, ["reviewer"]);
  assert.match(r.stdout, /Uses an edited agent, not run: reviewer\./);
  assert.match(g.section(), /Uses an edited agent, not run: reviewer\./);
  edit(g, "reviewer");
  assert.equal(g.gate().status, 0);
  assert.deepEqual(g.result().dependents, [], "it ran");
});

test("validate covers agents' cases and baselines, and a gate starts no session over a broken case", () => {
  const cases = (g, evals) => writeFileSync(join(g.root, "agents/evals/agents/reviewer/evals/evals.json"), JSON.stringify({ evals }));
  const g = agentSandbox(gateSandbox());
  assert.equal(g.cli("validate").status, 0);
  cases(g, [{ id: 1, name: "one", prompt: "p", scenario: "s", expected_output: "e" }]);
  const r = g.gate("reviewer");
  assert.equal(r.status, 4);
  assert.match(r.stderr, /evals\/agents\/reviewer\/evals\/evals\.json: case 1: an agent case needs a fixture/);
  assert.equal(existsSync(join(g.out, "reviewer")), false);

  const typo = agentSandbox();
  renameSync(join(typo.root, "agents/evals/agents/reviewer"), join(typo.root, "agents/evals/agents/reviewr"));
  assert.match(typo.cli("validate").stderr, /evals\/agents\/reviewr: no agent definition of that name/);

  const stale = agentSandbox();
  assert.equal(stale.cli("baseline", stale.out, "reviewer").status, 0);
  assert.equal(stale.cli("validate").status, 0);
  writeFileSync(join(stale.root, "agents/evals/agents/reviewer/evals/extra.txt"), "x");
  assert.match(stale.cli("validate").stderr, /baselines\/reviewer\.json: cases hash differs/);
});

test("a held-out agent case that fails to run is named by id only", () => {
  const s = agentSandbox();
  const evals = join(s.root, "agents/evals/agents/reviewer/evals");
  writeFileSync(join(evals, "held-out.json"), JSON.stringify({ evals: [
    { id: 9, name: "SECRET-NAME", prompt: "p", fixture: { args: ["SECRET-ARG"] }, expected_output: "e" },
  ] }));
  writeFileSync(join(evals, "setup-fixture.sh"), 'echo "$1" >&2; exit 1\n');
  const r = s.cli("run", s.out, "reviewer:9", "--held-out");
  assert.equal(r.status, 4);
  assert.match(r.stderr, /held-out case reviewer:9 failed to run/);
  assert.doesNotMatch(r.stdout + r.stderr, /SECRET/);
});

// Project scope: a mock repo with one skill, run by a copy of the runner that lives apart from it,
// is read-only, and has a temp HOME holding the global instructions.
function projectSandbox() {
  const root = mkdtempSync(join(tmpdir(), "evals-project-"));
  const runner = join(root, "runner");
  made.push(root);
  mkdirSync(runner);
  for (const f of readdirSync(HERE).filter((n) => n.endsWith(".mjs") && !n.endsWith(".test.mjs"))) cpSync(join(HERE, f), join(runner, f));
  chmodSync(runner, 0o555);
  readOnly.push(runner);
  const repo = join(root, "repo");
  const write = (path, text) => { mkdirSync(dirname(join(root, path)), { recursive: true }); writeFileSync(join(root, path), text); };
  write("home/.agents/AGENTS.md", "GLOBAL-MARKER\n");
  write("repo/AGENTS.md", "REPO-MARKER\n");
  write("repo/.agents/skills/demo/SKILL.md", "demo\n");
  write("repo/.agents/skills/demo/evals/evals.json", JSON.stringify({ evals: [good] }));
  write("repo/.agents/skills/other/evals/evals.json", JSON.stringify({ evals: [good] }));
  write("bin/claude", FAKE);
  chmodSync(join(root, "bin/claude"), 0o755);
  const gitEnv = { ...process.env, GIT_CONFIG_GLOBAL: "/dev/null", GIT_CONFIG_NOSYSTEM: "1" };
  const git = (...a) => execFileSync("git", a, { cwd: repo, encoding: "utf8", env: gitEnv, stdio: "pipe" });
  git("init", "-q", "-b", "main");
  git("config", "user.email", "t@t");
  git("config", "user.name", "t");
  git("add", "-A");
  git("commit", "-qm", "base");
  git("checkout", "-q", "-b", "feature");
  const log = join(root, "calls.jsonl");
  const cliIn = (cwd, ...args) => spawnSync("node", [join(runner, "run.mjs"), "--project", ...args], {
    cwd, encoding: "utf8", env: { ...gitEnv, ...cleanEnv(), GIT_CONFIG_GLOBAL: "/dev/null", GIT_CONFIG_NOSYSTEM: "1", HOME: join(root, "home"), PATH: `${join(root, "bin")}:${process.env.PATH}`, FAKE_LOG: log, ...extraEnv },
  });
  const cli = (...args) => cliIn(repo, ...args);
  const out = join(root, "out");
  const change = (path, text) => { write(join("repo", path), text); git("add", "-A"); git("commit", "-qm", "change"); };
  const gate = (...args) => cli("gate", out, "--base", "main", ...args);
  const calls = () => readFileSync(log, "utf8").trim().split("\n").map((l) => JSON.parse(l));
  const result = () => JSON.parse(readFileSync(join(out, "gate.json"), "utf8"));
  const section = () => readFileSync(join(out, "gate.md"), "utf8");
  return { root, repo, runner, out, write, git, cli, cliIn, change, gate, calls, result, section };
}
const projectBaseline = (p, skill = "demo") => join(p.repo, `.agents/evals/baselines/${skill}.json`);

test("in a project, a skill edit selects only that skill", () => {
  const p = projectSandbox();
  p.change(".agents/skills/demo/SKILL.md", "changed");
  const r = p.gate();
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(Object.keys(p.result().skills), ["demo"]);
  assert.equal(p.calls().length, 3 + 3);
});

test("a project's own agents folders select nothing: only the global scope tests agents", () => {
  const p = projectSandbox();
  p.change("agents/scout.md", "not a definition the runner knows");
  p.change("evals/agents/scout/evals/evals.json", "{}");
  const r = p.gate();
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(p.result().skills, {});
  assert.deepEqual(p.result().notMeasured, []);
});

test("a project gate run from a subdirectory sees an uncommitted file anywhere in the repo", () => {
  const p = projectSandbox();
  p.write("repo/.agents/skills/other/references/new.md", "untracked");
  const r = p.cliIn(join(p.repo, ".agents/skills/demo"), "gate", p.out, "--base", "main");
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(Object.keys(p.result().skills), ["other"]);
});

test("in a project, an AGENTS.md edit asks before running every skill, with the same three routes", () => {
  const p = projectSandbox();
  p.change(".agents/skills/demo/SKILL.md", "changed");
  p.change("AGENTS.md", "REPO-MARKER changed\n");
  const refused = p.gate();
  assert.equal(refused.status, 3, refused.stderr);
  assert.match(refused.stdout, /reaches every skill/);
  noCalls(p);
  assert.equal(p.gate("--auto-targeted").status, 0);
  assert.deepEqual([Object.keys(p.result().skills), p.result().notRun], [["demo"], ["other"]]);
  assert.equal(p.gate("other").status, 0);
  assert.deepEqual(Object.keys(p.result().skills), ["other"]);
  assert.equal(p.gate("--confirm-full").status, 0);
  assert.deepEqual(Object.keys(p.result().skills), ["demo", "other"]);
});

test("project runs receive the global instructions then the repo's own, once each; the grader neither", () => {
  const p = projectSandbox();
  assert.equal(p.cli("run", p.out, "demo").status, 0);
  assert.equal(p.cli("grade", p.out).status, 0);
  const [run, grade] = p.calls();
  assert.equal(flag(run.args, "--setting-sources"), "");
  assert.equal(run.args.filter((a) => a === "--append-system-prompt").length, 1);
  assert.equal(flag(run.args, "--append-system-prompt"), "GLOBAL-MARKER\n\nREPO-MARKER\n");
  assert.equal(grade.args.includes("--append-system-prompt"), false);
});

test("a missing global or repo instructions file fails by name before any session", () => {
  for (const [path, name] of [["home/.agents/AGENTS.md", /global instructions.*\.agents\/AGENTS\.md/], ["repo/AGENTS.md", /repo\/AGENTS\.md/]]) {
    const p = projectSandbox();
    rmSync(join(p.root, path));
    for (const args of [["run", p.out], ["baseline", p.out, "demo"], ["gate", p.out, "--base", "main"]]) {
      const r = p.cli(...args);
      assert.equal(r.status, 4, args[0]);
      assert.match(r.stderr, name, args[0]);
      assert.doesNotMatch(r.stderr, /internal error/);
    }
    noCalls(p);
    assert.equal(p.cli("validate").status, 0, "validate needs no instructions");
  }
});

test("project baselines are written to the repo and read back from it, from any subdirectory", () => {
  const p = projectSandbox();
  const sub = join(p.repo, ".agents/skills/demo");
  const written = p.cliIn(sub, "baseline", p.out, "demo");
  assert.equal(written.status, 0, written.stderr);
  assert.equal(JSON.parse(readFileSync(projectBaseline(p), "utf8")).runs, 3);
  assert.match(p.cliIn(sub, "compare", p.out).stdout, /demo: unchanged/);
  assert.equal(p.cliIn(sub, "validate").status, 0);
  assert.deepEqual(readdirSync(p.runner).filter((f) => !f.endsWith(".mjs")), [], "nothing is written beside the runner");
});

test("a project usage error names the installed command", () => {
  const p = projectSandbox();
  const r = p.cli("baseline", p.out);
  assert.equal(r.status, 2);
  assert.match(r.stderr, /^usage: skill-evals validate\n/);
  assert.doesNotMatch(r.stderr, /run\.mjs/);
});

test("validate in a project names the file, case id and rule", () => {
  const p = projectSandbox();
  p.write("repo/.agents/skills/demo/evals/held-out.json", JSON.stringify({ evals: [{ ...secret, prompt: "" }] }));
  const r = p.cli("validate");
  assert.equal(r.status, 4);
  assert.match(r.stderr, /\n\.agents\/skills\/demo\/evals\/held-out\.json: case 100: empty prompt/);
  assert.doesNotMatch(r.stdout + r.stderr, /SECRET/);
});

test("outside a git repo, or in one with no project skills, the runner says so", () => {
  const p = projectSandbox();
  const outside = p.cliIn(p.root, "validate");
  assert.equal(outside.status, 4);
  assert.match(outside.stderr, /not inside a git repository/);
  rmSync(join(p.repo, ".agents"), { recursive: true });
  const bare = p.cli("validate");
  assert.equal(bare.status, 4);
  assert.match(bare.stderr, /no \.agents\/skills in /);
  assert.doesNotMatch(outside.stderr + bare.stderr, /internal error/);
});

test("changed global instructions since the baseline print a note that neither blocks nor stales it", () => {
  const p = projectSandbox();
  assert.equal(p.cli("baseline", p.out, "demo").status, 0);
  p.change(".agents/skills/demo/SKILL.md", "changed");
  assert.equal(p.gate().status, 0);
  assert.doesNotMatch(p.section(), /global instructions/);
  p.write("home/.agents/AGENTS.md", "GLOBAL-MARKER edited\n");
  const r = p.gate();
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /demo: global instructions changed since the baseline/);
  assert.match(p.section(), /demo: global instructions changed since the baseline/);
  assert.equal(p.result().skills.demo.verdict, "unchanged");
  assert.deepEqual(p.result().refresh, []);
  assert.equal(p.cli("validate").status, 0);
});

test("a project gate's refresh names skill-evals, and changed global instructions stop run reuse", () => {
  const p = projectSandbox();
  p.change(".agents/skills/demo/SKILL.md", "changed");
  assert.equal(p.gate().status, 0);
  assert.match(p.section(), /Run `skill-evals baseline /);
  assert.equal(p.cli("baseline", p.out, "demo").status, 0);
  assert.equal(p.calls().length, 6, "the gate's runs are reused");
  rmSync(projectBaseline(p));
  assert.equal(p.gate().status, 0);
  p.write("home/.agents/AGENTS.md", "GLOBAL-MARKER edited\n");
  const before = p.calls().length;
  assert.equal(p.cli("baseline", p.out, "demo").status, 0);
  assert.equal(p.calls().length - before, FRESH);
});

// Moves `path` to `target`, leaves a symlink behind and makes that the base. `target`-2 is a
// copy to retarget the link at.
function linkInBase(p, path, target) {
  const link = (to) => symlinkSync(relative(dirname(path), to), join(p.repo, path));
  mkdirSync(dirname(join(p.repo, target)), { recursive: true });
  renameSync(join(p.repo, path), join(p.repo, target));
  link(target);
  cpSync(join(p.repo, target), join(p.repo, `${target}-2`), { recursive: true });
  p.git("add", "-A");
  p.git("commit", "-qm", "link");
  p.git("branch", "-f", "main", "HEAD");
  return () => {
    unlinkSync(join(p.repo, path));
    link(`${target}-2`);
  };
}

for (const [path, target, edit, skills] of [
  [".agents/skills", "tools/skills", "tools/skills/demo/SKILL.md", [["demo"], ["demo", "other"]]],
  [".agents/skills/demo", "tools/demo", "tools/demo/SKILL.md", [["demo"], ["demo"]]],
]) {
  test(`in a project, a symlinked ${path} is selected by an edit to its target or to the link`, () => {
    const p = projectSandbox();
    const retarget = linkInBase(p, path, target);
    p.write(join("repo", edit), "changed");
    assert.equal(p.gate().status, 0);
    assert.deepEqual(Object.keys(p.result().skills), skills[0]);
    p.git("checkout", "-q", "--", ".");
    retarget();
    assert.equal(p.gate().status, 0);
    assert.deepEqual(Object.keys(p.result().skills), skills[1]);
  });
}

// Each layout's links are in the base; `edits` then change one file or link at a time.
for (const { name, links, files, edits } of [
  { name: "a linked file", links: { ".agents/skills/demo/SKILL.md": "docs/demo.md" }, files: ["docs/demo.md"], edits: ["docs/demo.md"] },
  { name: "a linked folder", links: { ".agents/skills/demo/references": "shared/refs" }, files: ["shared/refs/deep/r.md"], edits: ["shared/refs/deep/r.md"] },
  { name: "a link inside a linked folder", links: { ".agents/skills/demo/references": "shared/refs", "shared/refs/r.md": "docs/r.md" }, files: ["shared/refs/own.md", "docs/r.md"], edits: ["docs/r.md", "shared/refs/r.md"] },
  { name: "a chain of links", links: { ".agents/skills/demo/references": ".claude/refs", ".claude/refs": "shared/refs" }, files: ["shared/refs/r.md"], edits: ["shared/refs/r.md", ".claude/refs"] },
]) {
  test(`in a project, a skill is selected by a change behind ${name}`, () => {
    const p = projectSandbox();
    for (const f of files) p.write(join("repo", f), "text");
    for (const [path, to] of Object.entries(links)) {
      mkdirSync(dirname(join(p.repo, path)), { recursive: true });
      rmSync(join(p.repo, path), { force: true });
      symlinkSync(relative(dirname(path), to), join(p.repo, path));
    }
    p.git("add", "-A");
    p.git("commit", "-qm", "links");
    p.git("branch", "-f", "main", "HEAD");
    for (const edit of edits) {
      if (links[edit]) {
        unlinkSync(join(p.repo, edit));
        p.write(join("repo", edit), "no longer a link");
      } else p.write(join("repo", edit), "changed");
      const r = p.gate();
      assert.equal(r.status, 0, r.stderr);
      assert.deepEqual(Object.keys(p.result().skills), ["demo"], edit);
      rmSync(join(p.repo, edit));
      p.git("checkout", "-q", "--", ".");
    }
  });
}

// Turns the repo's folder `path` into a submodule and makes that the base. Returns a function that
// edits one file in it and commits the bump, which git lists as `path` alone.
function submoduleInBase(p, path) {
  const lib = join(p.root, "lib");
  const commitAll = (dir) => {
    p.git("-C", dir, "add", "-A");
    p.git("-C", dir, "-c", "user.email=t@t", "-c", "user.name=t", "commit", "-qm", "all");
  };
  renameSync(join(p.repo, path), lib);
  p.git("init", "-q", "-b", "main", lib);
  commitAll(lib);
  p.git("add", "-A");
  p.git("-c", "protocol.file.allow=always", "submodule", "--quiet", "add", lib, path);
  commitAll(p.repo);
  p.git("branch", "-f", "main", "HEAD");
  return (file) => {
    p.write(join("repo", path, file), "changed");
    commitAll(join(p.repo, path));
    commitAll(p.repo);
  };
}

test("in a project, a bump of an .agents submodule selects its skills, and an unrelated edit none", () => {
  const p = projectSandbox();
  const bump = submoduleInBase(p, ".agents");
  p.change(".agents-notes/skills.md", "unrelated");
  assert.equal(p.gate().status, 0);
  assert.deepEqual(p.result().skills, {});
  bump("skills/demo/SKILL.md");
  const r = p.gate();
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(Object.keys(p.result().skills), ["demo", "other"]);
});

test("in a project, a bump of a submodule selects only the skill that links into it", () => {
  const p = projectSandbox();
  p.write("repo/vendor/refs/r.md", "text");
  symlinkSync("../../../vendor/refs", join(p.repo, ".agents/skills/demo/references"));
  submoduleInBase(p, "vendor")("refs/r.md");
  const r = p.gate();
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(Object.keys(p.result().skills), ["demo"]);
});

test("in a project, removing a link above what a skill reads selects the skill, which then cannot run", () => {
  const p = projectSandbox();
  p.write("repo/lib/refs/r.md", "text");
  symlinkSync("lib", join(p.repo, "shared"));
  symlinkSync("../../../shared/refs", join(p.repo, ".agents/skills/demo/references"));
  p.git("add", "-A");
  p.git("commit", "-qm", "links");
  p.git("branch", "-f", "main", "HEAD");
  renameSync(join(p.repo, "shared"), join(p.root, "shared"));
  const r = p.gate();
  assert.match(r.stdout, /^gate: demo \(/);
  assert.equal(r.status, 4);
  noCalls(p);
});

test("in a project, links that loop or lead nowhere or out of the repo do not stop the gate", () => {
  const p = projectSandbox();
  for (const [name, to] of [["gone", "nowhere"], ["self", "self"], ["grows", "grows/more"], ["here", "."], ["through-a-file", "evals/evals.json/x"], ["outside", "../../../../home"]]) symlinkSync(to, join(p.repo, ".agents/skills/other", name));
  p.change(".agents/skills/demo/SKILL.md", "changed");
  p.git("branch", "-f", "main", "HEAD");
  p.change(".agents/skills/demo/SKILL.md", "changed again");
  const r = p.gate();
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(Object.keys(p.result().skills), ["demo"]);
});

test("a file moved out of a skill, or one with a non-ASCII name, selects the skill", () => {
  const p = projectSandbox();
  p.change(".agents/skills/demo/references/r.md", "one\ntwo\nthree\n");
  p.git("branch", "-f", "main", "HEAD");
  p.git("mv", ".agents/skills/demo/references/r.md", "r.md");
  p.git("commit", "-qm", "move");
  assert.equal(p.gate().status, 0);
  assert.deepEqual(Object.keys(p.result().skills), ["demo"]);
  p.git("branch", "-f", "main", "HEAD");
  p.write("repo/.agents/skills/other/r\u00e9f.md", "untracked");
  assert.equal(p.gate().status, 0);
  assert.deepEqual(Object.keys(p.result().skills), ["other"]);
  p.git("add", "-A");
  p.git("commit", "-qm", "tracked");
  assert.equal(p.gate().status, 0);
  assert.deepEqual(Object.keys(p.result().skills), ["other"]);
});

test("in a project, a symlinked AGENTS.md reaches every skill on an edit to its target or to the link", () => {
  const p = projectSandbox();
  const retarget = linkInBase(p, "AGENTS.md", "docs/AGENTS.md");
  p.write("repo/docs/AGENTS.md", "REPO-MARKER changed\n");
  assert.equal(p.gate().status, 3);
  p.git("checkout", "-q", "--", ".");
  retarget();
  assert.equal(p.gate().status, 3);
  noCalls(p);
});

test("in a project, gate then baseline clears the baseline a case edit made stale", () => {
  const p = projectSandbox();
  assert.equal(p.cli("baseline", p.out, "demo").status, 0);
  p.change(".agents/skills/demo/evals/evals.json", JSON.stringify({ evals: [{ ...good, prompt: "another" }] }));
  assert.equal(p.cli("validate").status, 20);
  assert.equal(p.gate().status, 0);
  assert.deepEqual(p.result().refresh, ["demo"]);
  assert.equal(p.cli("baseline", p.out, "demo").status, 0);
  assert.equal(p.cli("validate").status, 0);
});

test("a baseline records the global instructions its runs started under", () => {
  const p = projectSandbox();
  const file = join(p.root, "home/.agents/AGENTS.md");
  const before = createHash("sha256").update(readFileSync(file)).digest("hex");
  withEnv({ FAKE_REBUILD: file }, () => assert.equal(p.cli("baseline", p.out, "demo").status, 0));
  assert.equal(JSON.parse(readFileSync(projectBaseline(p), "utf8")).globalHash, before);
});

test("a project under an evals folder stops the session commands before anything is spent", () => {
  const p = projectSandbox();
  const repo = join(p.root, "evals/repo");
  mkdirSync(dirname(repo));
  renameSync(p.repo, repo);
  for (const args of [["run", p.out], ["grade", p.out], ["baseline", p.out, "demo"], ["gate", p.out, "--base", "main"]]) {
    const r = p.cliIn(repo, ...args);
    assert.equal(r.status, 4, args[0]);
    assert.match(r.stderr, /evals\/repo is under a folder named evals/, args[0]);
    assert.doesNotMatch(r.stderr, /internal error/);
  }
  noCalls(p);
  assert.equal(p.cliIn(repo, "validate").status, 0);
});
