import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { BASELINE_RUNS, BASELINES, EXIT, GLOBAL_INSTRUCTIONS } from "./config.mjs";
import { caseDir, DataError, loadEvals, parseFile, runNumbers } from "./cases.mjs";
import { fingerprint } from "./fingerprint.mjs";
import { run } from "./cases-run.mjs";
import { grade } from "./grade.mjs";
import { casesHash, shortfall, summarise } from "./summary.mjs";
import { assertValid, caseErrors } from "./validate.mjs";

const baselineFile = (skill) => join(BASELINES, `${skill}.json`);
export const loadBaseline = (skill) => (existsSync(baselineFile(skill)) ? parseFile(baselineFile(skill)) : undefined);

// `current` is a summary entry from a gate's runs. Median cost or turns below the baseline's
// minimum count as an improvement; worse ones come back as notes and never block.
export function verdict(baseline, current) {
  if (!baseline) return { verdict: "no baseline", notes: [] };
  if (baseline.casesHash !== current.casesHash) return { verdict: "cases changed", notes: [] };
  const notes = [];
  if (current.medianCost > baseline.medianCost) notes.push(`cost up: median $${current.medianCost.toFixed(2)} vs baseline $${baseline.medianCost.toFixed(2)}`);
  if (current.medianTurns > baseline.medianTurns) notes.push(`turns up: median ${current.medianTurns} vs baseline ${baseline.medianTurns}`);
  const rate = current.passRate.mean;
  if (rate < baseline.passRate.min) return { verdict: "regression", notes };
  const improved = (baseline.passRate.mean < 1 && rate > baseline.passRate.max)
    || current.medianCost < baseline.minCost || current.medianTurns < baseline.minTurns;
  return { verdict: improved ? "improvement" : "unchanged", notes };
}

export function compare(out, skills) {
  const result = summarise(out, skills.length ? skills : undefined).skills;
  for (const [skill, current] of Object.entries(result)) {
    const { verdict: v, notes } = verdict(loadBaseline(skill), current);
    console.log(`${skill}: ${v}`);
    for (const n of notes) console.log(`  note: ${n}`);
  }
}

// A project baseline also depends on the installed instructions, which no branch of the project
// changes; their hash only explains a shift, so it is noted and never compared as staleness.
const globalHash = () => createHash("sha256").update(readFileSync(GLOBAL_INSTRUCTIONS)).digest("hex");
export const globalNotes = (baseline) => (GLOBAL_INSTRUCTIONS && baseline && baseline.globalHash !== globalHash()
  ? [`global instructions changed since the baseline (${GLOBAL_INSTRUCTIONS}); a shift may not come from this branch`] : []);

export const clearRuns = (out, skills) => skills.forEach((s) => rmSync(join(out, s), { recursive: true, force: true }));

// No baseline, or one made over other cases: what a gate calls `no baseline` or `cases changed`.
// An unreadable one is not reused over.
function outdated(skill) {
  try {
    const baseline = loadBaseline(skill);
    return !baseline || baseline.casesHash !== casesHash(skill);
  } catch (e) {
    if (e instanceof DataError) return false;
    throw e;
  }
}

// How many of a skill's existing runs in `out` can count towards a new baseline: a gate's runs
// on a skill with an outdated one, if they cover every case cleanly and were made against the
// current setup. Anything else starts over; the fingerprint covers the case files, so cases
// edited again since the gate do too.
function reusable(out, skill) {
  if (!existsSync(join(out, skill)) || !outdated(skill)) return 0;
  const have = runNumbers(out, skill);
  if (!have.length || have.length > BASELINE_RUNS || have.some((n, i) => n !== i + 1)) return 0;
  const current = fingerprint(skill);
  const ids = loadEvals(skill).evals.map((c) => c.id);
  const same = have.every((n) => ids.every((id) => {
    const file = join(caseDir(out, skill, id, n), "fingerprint.txt");
    return existsSync(file) && readFileSync(file, "utf8") === current;
  }));
  return same && !shortfall(summarise(out, [skill]).skills[skill], skill, have.length) ? have.length : 0;
}

// Returns the exit code (see EXIT). A skill that does not come out complete is refused.
export async function baseline(out, skills) {
  // Cases only: a stale baseline is what this command repairs.
  assertValid(caseErrors());
  let code = EXIT.OK;
  const names = skills.map((s) => s.split(":")[0]).filter((s) => {
    if (loadEvals(s).evals.length) return true;
    console.log(`refused ${s}: no cases`);
    code = EXIT.FAILED;
    return false;
  });
  if (!names.length) return code;
  // Before any run, so a rebuild during them cannot be recorded as what they ran under. Reused
  // runs match it too: their fingerprint covers the file.
  const recorded = GLOBAL_INSTRUCTIONS && { globalHash: globalHash() };
  const kept = Object.fromEntries(names.map((s) => [s, reusable(out, s)]));
  clearRuns(out, names.filter((s) => !kept[s]));
  for (const k of new Set(Object.values(kept))) {
    if (k === BASELINE_RUNS) continue;
    const group = names.filter((s) => kept[s] === k);
    await run(out, group, { runs: BASELINE_RUNS - k, first: k + 1, heldOut: true });
    await grade(out, group, { only: Array.from({ length: BASELINE_RUNS - k }, (_, i) => k + 1 + i) });
  }
  mkdirSync(BASELINES, { recursive: true });
  const current = summarise(out, names).skills;
  for (const skill of names) {
    const short = shortfall(current[skill], skill, BASELINE_RUNS);
    if (short) {
      console.log(`refused ${skill}: ${short}`);
      code = EXIT.FAILED;
      continue;
    }
    writeFileSync(baselineFile(skill), JSON.stringify({ ...current[skill], ...recorded }, null, 2) + "\n");
    console.log(`wrote ${baselineFile(skill)}`);
  }
  return code;
}
