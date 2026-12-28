import { existsSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { AGENT_CASES, BASELINE_RUNS, BASELINES, SKILLS } from "./config.mjs";
import { definitionFile, isAgent, targetDir } from "./agents.mjs";
import { agentNames, casesFiles, DataError, loadEvals, parseFile, shortName, skillNames } from "./cases.mjs";
import { casesHash } from "./summary.mjs";

// Messages carry a file, a case id and a rule, never a case's or a parser's text: either may be
// held-out, and these reach logs.

// `:` separates skill from id in a selector, and the id names a folder in the out dir.
const ID = /^[\w-]+$/;
const isText = (v) => typeof v === "string" && v.trim() !== "";
// What `verdict` and the gate's estimate read from a baseline.
const NUMBERS = ["medianCost", "medianTurns", "minCost", "minTurns", "passRate.mean", "passRate.min", "passRate.max"];

function brokenCaseRules(c, evalsDir, agent) {
  const broken = [];
  if (agent && c.fixture === undefined) broken.push("an agent case needs a fixture");
  if (!agent && (c.scenario === undefined) === (c.fixture === undefined)) broken.push("needs exactly one of scenario or fixture");
  if (c.scenario !== undefined && !isText(c.scenario)) broken.push("empty scenario");
  for (const key of ["name", "prompt", "expected_output"]) if (!isText(c[key])) broken.push(`empty ${key}`);
  for (const key of ["assertions", "answers"]) {
    if (c[key] !== undefined && !(Array.isArray(c[key]) && c[key].every(isText))) broken.push(`${key} must be a list of text`);
  }
  if (c.files !== undefined && !(Array.isArray(c.files) && c.files.every((f) => isText(f) && existsSync(join(evalsDir, f)))))
    broken.push("referenced file missing");
  if (c.fixture !== undefined) {
    const args = c.fixture?.args;
    if (!(Array.isArray(args) && args.length && args.every((a) => typeof a === "string"))) broken.push("fixture has no args");
    if (!existsSync(join(evalsDir, "setup-fixture.sh"))) broken.push(`fixture, but the ${agent ? "agent" : "skill"} has no setup-fixture.sh`);
  }
  return broken;
}

export function caseErrors() {
  const errors = [];
  const agents = AGENT_CASES && existsSync(AGENT_CASES) ? readdirSync(AGENT_CASES).sort() : [];
  // Cases under a misspelled or removed agent would otherwise never run, and nothing would say so.
  for (const a of agents) if (!existsSync(definitionFile(a))) errors.push(`${shortName(join(AGENT_CASES, a))}: no agent definition of that name`);
  for (const skill of [...readdirSync(SKILLS).sort(), ...agents.filter(isAgent)]) {
    const seen = new Set();
    for (const file of casesFiles(skill)) {
      let evals;
      try {
        evals = parseFile(file)?.evals;
      } catch (e) {
        if (!(e instanceof DataError)) throw e;
        errors.push(e.message);
        continue;
      }
      if (!Array.isArray(evals)) {
        errors.push(`${shortName(file)}: no evals list`);
        continue;
      }
      if (!evals.length) errors.push(`${shortName(file)}: empty evals list`);
      evals.forEach((raw, i) => {
        const c = raw ?? {};
        const usable = ["number", "string"].includes(typeof c.id) && ID.test(c.id);
        const broken = brokenCaseRules(c, join(targetDir(skill), "evals"), isAgent(skill));
        if (!usable) broken.unshift("id must be letters, digits, _ or -");
        else if (seen.has(String(c.id))) broken.unshift("duplicate case id");
        else seen.add(String(c.id));
        const at = usable ? `case ${c.id}` : `case at position ${i + 1}`;
        errors.push(...broken.map((rule) => `${shortName(file)}: ${at}: ${rule}`));
      });
    }
  }
  return errors;
}

// Needs sound case data: run it only when caseErrors() is empty.
// `stale` is what a gate run and `baseline` put right; everything else is `broken`.
export function baselineErrors() {
  const broken = [];
  const stale = [];
  if (!existsSync(BASELINES)) return { broken, stale };
  const withEvals = [...skillNames(), ...agentNames()];
  for (const f of readdirSync(BASELINES).filter((f) => f.endsWith(".json")).sort()) {
    const file = join(BASELINES, f);
    const skill = f.slice(0, -".json".length);
    let baseline;
    try {
      baseline = parseFile(file);
    } catch (e) {
      if (!(e instanceof DataError)) throw e;
      broken.push(e.message);
      continue;
    }
    if (!withEvals.includes(skill)) {
      broken.push(`${shortName(file)}: its skill has no evals`);
      continue;
    }
    const ids = loadEvals(skill).evals.map((c) => String(c.id));
    const recorded = Object.keys(baseline?.cases ?? {});
    const named = (rule) => `${shortName(file)}: ${rule}`;
    const outdated = typeof baseline?.casesHash === "string" && baseline.casesHash !== casesHash(skill);
    // Cases that disagree under a current hash were not left behind by an edit.
    (outdated ? stale : broken).push(...[
      ...ids.filter((id) => !recorded.includes(id)).map((id) => `case ${id}: not in the baseline`),
      ...recorded.filter((id) => !ids.includes(id)).map((id) => `case ${id}: not among the skill's cases`),
      ...(baseline?.casesHash === casesHash(skill) ? [] : ["cases hash differs"]),
    ].map(named));
    broken.push(...[
      ...NUMBERS.filter((path) => !Number.isFinite(path.split(".").reduce((v, k) => v?.[k], baseline))).map((path) => `${path} is not a number`),
      ...(baseline?.runs >= BASELINE_RUNS ? [] : [`fewer than ${BASELINE_RUNS} runs`]),
    ].map(named));
  }
  return { broken, stale };
}

export function assertValid(errors) {
  if (errors.length) throw new DataError(errors.join("\n"));
}
