import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, relative } from "node:path";
import { ROOT } from "./config.mjs";
import { casesFiles, caseDir, loadEvals, parseFile, readJson, runDir, runNumbers } from "./cases.mjs";
import { isAgent, isTarget, targetDir } from "./agents.mjs";

const mean = (xs) => xs.reduce((a, b) => a + b, 0) / xs.length;
const median = (xs) => {
  const s = [...xs].sort((a, b) => a - b);
  const mid = s.length >> 1;
  return s.length % 2 ? s[mid] : (s[mid - 1] + s[mid]) / 2;
};
const spread = (xs) => ({ mean: mean(xs), min: Math.min(...xs), max: Math.max(...xs) });

// A case is graded against its own assertions (one, for a case with none). Counting distinct
// passing numbers within 1..total means a missing verdict counts against and a repeated or
// out-of-range one cannot lift the rate.
const caseScore = (c, g) => {
  const total = c.assertions?.length || 1;
  const pass = new Set(g.assertions.filter((a) => a.verdict === "pass" && a.n >= 1 && a.n <= total).map((a) => a.n));
  return { pass: pass.size, total };
};

// An agent's planted defects live in the files its setup script copies, so its whole cases folder
// counts, paths included. A skill's cases files alone count.
export function casesHash(name) {
  const hash = createHash("sha256");
  if (!isAgent(name)) return hash.update(casesFiles(name).map((f) => readFileSync(f, "utf8")).join("\0")).digest("hex");
  const dir = join(targetDir(name), "evals");
  const files = readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((e) => e.isFile() && !e.name.endsWith(".pyc"))
    .map((e) => relative(dir, join(e.parentPath, e.name)))
    .filter((f) => !f.split("/").includes("__pycache__"))
    .sort();
  for (const f of files) hash.update(f).update("\0").update(readFileSync(join(dir, f))).update("\0");
  return hash.digest("hex");
}

function commit() {
  try {
    return execFileSync("git", ["rev-parse", "HEAD"], { cwd: ROOT, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
  } catch {
    return null;
  }
}

export function summarise(out, only) {
  const skills = {};
  for (const skill of readdirSync(out).filter((s) => isTarget(s) && (!only || only.includes(s)))) {
    const perRun = [];
    const perCase = {};
    const models = { run: new Set(), grader: new Set() };
    const skipped = { error: 0, peeked: 0 };
    for (const n of runNumbers(out, skill)) {
      let pass = 0, total = 0, cost = 0, turns = 0;
      for (const c of loadEvals(skill).evals) {
        const dir = caseDir(out, skill, c.id, n);
        if (!existsSync(join(dir, "grade.json"))) continue;
        const g = parseFile(join(dir, "grade.json"));
        const meta = readJson(join(dir, "meta.json"));
        if (meta.error || meta.peeked) {
          skipped[meta.error ? "error" : "peeked"]++;
          continue;
        }
        if (meta.model) models.run.add(meta.model);
        const { pass: p, total: t } = caseScore(c, g);
        pass += p; total += t; cost += meta.cost; turns += meta.turns ?? 0;
        (perCase[c.id] ??= { rates: [], costs: [], turns: [] });
        perCase[c.id].rates.push(t ? p / t : 0);
        perCase[c.id].costs.push(meta.cost);
        perCase[c.id].turns.push(meta.turns ?? 0);
      }
      if (!total) continue;
      const graderFile = join(runDir(out, skill, n), "grader.json");
      if (existsSync(graderFile)) models.grader.add(readJson(graderFile).model);
      perRun.push({ rate: pass / total, cost, turns });
    }
    if (!perRun.length) continue;
    skills[skill] = {
      runs: perRun.length,
      skipped,
      passRate: spread(perRun.map((r) => r.rate)),
      medianCost: median(perRun.map((r) => r.cost)),
      medianTurns: median(perRun.map((r) => r.turns)),
      minCost: Math.min(...perRun.map((r) => r.cost)),
      minTurns: Math.min(...perRun.map((r) => r.turns)),
      models: { run: [...models.run].join(",") || null, grader: [...models.grader].join(",") || null },
      commit: commit(),
      casesHash: casesHash(skill),
      cases: Object.fromEntries(Object.entries(perCase).map(([id, v]) => [id, {
        runs: v.rates.length, passRate: spread(v.rates), medianCost: median(v.costs), medianTurns: median(v.turns),
      }])),
    };
  }
  return { skills };
}

// Why a skill lacks `runs` clean graded runs of every case, or null when it has them.
export function shortfall(entry, skill, runs) {
  const short = loadEvals(skill).evals.map((c) => c.id).filter((id) => (entry?.cases[id]?.runs ?? 0) < runs);
  if (!short.length) return null;
  const skips = entry && (entry.skipped.error || entry.skipped.peeked) ? `; skipped ${entry.skipped.error} errored and ${entry.skipped.peeked} peeked run(s)` : "";
  return `expected ${runs} clean graded runs of every case; short: ${short.map((id) => `case ${id} (${entry?.cases[id]?.runs ?? 0})`).join(", ")}${skips}`;
}

export function summary(out) {
  const result = summarise(out);
  writeFileSync(join(out, "summary.json"), JSON.stringify(result, null, 2));
  console.log(JSON.stringify(result, null, 2));
}
