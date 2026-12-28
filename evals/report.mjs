import { existsSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { isTarget } from "./agents.mjs";
import { caseDir, caseName, loadEvals, parseFile, readJson, runDir, runNumbers } from "./cases.mjs";

export function report(out) {
  const rows = [];
  const problems = [];
  for (const skill of readdirSync(out).filter(isTarget).sort()) {
    const tally = { cases: 0, pass: 0, fail: 0, unjudged: 0, clean: 0, evalProblems: 0, cost: 0, turns: 0 };
    let graderCost = 0;
    for (const n of runNumbers(out, skill)) {
      const graderFile = join(runDir(out, skill, n), "grader.json");
      if (existsSync(graderFile)) graderCost += readJson(graderFile).cost;
      for (const c of loadEvals(skill).evals) {
        const dir = caseDir(out, skill, c.id, n);
        if (!existsSync(join(dir, "grade.json"))) continue;
        const g = parseFile(join(dir, "grade.json"));
        const meta = readJson(join(dir, "meta.json"));
        tally.cases++;
        tally.cost += meta.cost;
        tally.turns += meta.turns ?? 0;
        for (const a of g.assertions) if (["pass", "fail", "unjudged"].includes(a.verdict)) tally[a.verdict]++;
        if (!g.assertions.some((a) => a.verdict === "fail")) tally.clean++;
        if (g.eval_problem) tally.evalProblems++;
        const at = `${skill}:${c.id}#${n} ${caseName(c)}`;
        const texts = c.assertions ?? [c.expected_output];
        const failed = g.assertions.filter((x) => x.verdict !== "pass");
        // Everything the grader wrote about a held-out case may restate it, verdicts included.
        if (c.heldOut) {
          const kinds = failed.map((x) => (["fail", "unjudged"].includes(x.verdict) ? x.verdict : "other"));
          for (const kind of new Set(kinds)) problems.push(`${at} [${kind}] ${kinds.filter((k) => k === kind).length} assertion(s)`);
          if (g.eval_problem) problems.push(`${at} [eval problem]`);
          if (g.missing_facts?.length) problems.push(`${at} [missing facts]`);
        } else {
          for (const a of failed) problems.push(`${at} [${a.verdict}] ${texts[a.n - 1] ?? ""}\n    ${a.why}`);
          if (g.eval_problem) problems.push(`${at} [eval problem] ${g.eval_problem}`);
          if (g.missing_facts?.length) problems.push(`${at} [missing facts] ${g.missing_facts.join("; ")}`);
        }
        if (meta.peeked) problems.push(`${at} [contaminated] the run opened a file under evals/`);
        if (meta.error) problems.push(`${at} [run error] the session ended in an error`);
      }
    }
    if (!tally.cases) continue;
    rows.push({ skill, ...tally, cost: tally.cost.toFixed(2), graderCost: graderCost.toFixed(2) });
  }
  console.table(rows);
  console.log(problems.join("\n"));
}

