#!/usr/bin/env node
// Runs skill evals (<skills>/<name>/evals/evals.json), and in the global scope agent evals
// (agents/<name>/evals/evals.json beside this file), with headless `claude -p` sessions, grades
// them with a second session, and prints a table. Wherever a command takes a skill it also
// takes an agent's name; with none named, `run` selects skills alone, `grade`, `report`,
// `summary` and `compare` take whatever is in <out-dir>, and `gate` picks by the diff.
//
// Scope: by default the global skills beside this file (../skills, ./baselines, ../global/AGENTS.md).
// With --project (what the installed `skill-evals` command passes), the repo the command runs in:
// .agents/skills, .agents/evals/baselines, and runs given ~/.agents/AGENTS.md then its AGENTS.md.
//
//   node run.mjs validate                            checks every case file and baseline; spends nothing
//   node run.mjs run    <out-dir> [skill[:id] ...] [--runs N] [--held-out]
//                                                    N sessions per case (default 1); held-out cases only with the flag
//   node run.mjs grade  <out-dir> [skill ...]        one session per skill per run
//   node run.mjs report <out-dir>
//   node run.mjs summary <out-dir>                   pass-rate spread, medians, models, commit, cases hash; writes summary.json
//   node run.mjs compare <out-dir> [skill ...]       one verdict per skill against baselines/<skill>.json
//   node run.mjs baseline <out-dir> <skill ...>      3 graded runs, held-out included; writes baselines/<skill>.json
//   node run.mjs gate <out-dir> [name ...] [--base REF] [--confirm-full] [--auto-targeted] [--override REASON]
//                                                    runs the skills and agents the branch touched 3 times, compares, writes gate.md and
//                                                    gate.json to <out-dir>; named ones run instead (--confirm-full with them is a usage error),
//                                                    --auto-targeted runs only what the diff edits (plus any named),
//                                                    and the affected ones left out are listed as not run
//
// Exit codes: 0 ok (or regression overridden), 1 regression, incomplete gate or refused baseline, 2 usage error,
// 3 gate needs --confirm-full, 4 invalid eval data, a setup error or an internal error,
// 20 `validate` found nothing wrong but a stale baseline.
//
// `validate` checks cases and baselines. `gate` and `baseline` check the cases only, so that they
// can refresh a stale baseline; they start no session over invalid cases.
//
// Two kinds of skill case:
//   - paper: the case has a `scenario`. Its repo does not exist, so the runner
//     gets read-only tools, is told the scenario as facts, and writes what it
//     would do. `expected_output` and `assertions` never reach it.
//   - fixture: the case has a `fixture`. The skill's own setup-fixture.sh
//     builds a throwaway repo with a mock gh first on PATH and the runner works
//     in it for real. `answers` are sent one by one with --resume, which is how
//     a run gets past an approval gate.
// An agent case is always a fixture: the session runs as that agent in the repo its
// setup-fixture.sh builds, and `prompt` is sent as written.
import { resolve } from "node:path";
import { parseArgs } from "node:util";
import { run } from "./cases-run.mjs";
import { DataError } from "./cases.mjs";
import { EXIT, instructions, ROOT, SetupError, useProject } from "./config.mjs";
import { gate } from "./gate.mjs";
import { grade } from "./grade.mjs";
import { baseline, compare } from "./compare.mjs";
import { report } from "./report.mjs";
import { summary } from "./summary.mjs";
import { assertValid, baselineErrors, caseErrors } from "./validate.mjs";

const { positionals: [mode, outArg, ...selectors], values } = parseArgs({
  allowPositionals: true,
  options: { runs: { type: "string", default: "1" }, "held-out": { type: "boolean", default: false },
    base: { type: "string", default: "origin/main" }, "confirm-full": { type: "boolean", default: false }, "auto-targeted": { type: "boolean", default: false }, override: { type: "string", default: "" }, project: { type: "boolean", default: false } },
});
const runs = Number(values.runs);
if (!["validate", "run", "grade", "report", "summary", "compare", "baseline", "gate"].includes(mode) || (mode === "validate") === Boolean(outArg) || !(runs >= 1) || (mode === "baseline" && !selectors.length)) {
  const name = values.project ? "skill-evals" : "run.mjs";
  console.error(`usage: ${name} validate\n       ${name} run|grade|report|summary|compare|baseline|gate <out-dir> [skill[:id] ...] [--runs N] [--held-out] [--base REF] [--confirm-full] [--auto-targeted] [--override REASON]\n       baseline needs at least one skill`);
  process.exit(EXIT.USAGE);
}
const out = outArg && resolve(outArg);

function validate() {
  assertValid(caseErrors());
  const { broken, stale } = baselineErrors();
  // Stale lines too, so that one run names everything.
  if (broken.length) assertValid([...broken, ...stale]);
  if (stale.length) {
    console.error(`stale eval baseline:\n${stale.join("\n")}`);
    process.exitCode = EXIT.STALE_BASELINE;
    return;
  }
  console.log("eval data is valid");
}

try {
  if (values.project) useProject(process.cwd());
  // Before anything is spent or cleared.
  if (values.project && ["run", "grade", "baseline", "gate"].includes(mode) && `${ROOT}/`.includes("/evals/")) {
    throw new SetupError(`${ROOT} is under a folder named evals, so every run would count as reading the answer key; move the repo`);
  }
  if (["run", "baseline", "gate"].includes(mode)) instructions();
  await { validate, run: () => run(out, selectors, { runs, heldOut: values["held-out"] }), grade: () => grade(out, selectors), report: () => report(out), summary: () => summary(out), compare: () => compare(out, selectors), baseline: async () => { process.exitCode = await baseline(out, selectors); }, gate: async () => { process.exitCode = await gate(out, { base: values.base, confirmFull: values["confirm-full"], override: values.override, chosen: selectors, autoTargeted: values["auto-targeted"] }); } }[mode]();
} catch (e) {
  console.error(e instanceof SetupError ? e.message : e instanceof DataError ? `invalid eval data:\n${e.message}` : `internal error: ${e?.stack ?? e}`);
  process.exitCode = EXIT.INTERNAL_ERROR;
}
