import { execFileSync } from "node:child_process";
import { existsSync, lstatSync, mkdirSync, readdirSync, readlinkSync, realpathSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { AGENT_CASES_PATH, AGENT_DEF_PATH, INSTRUCTIONS_PATH, COMMAND, EXIT, FOLLOW_LINKS, ROOT, SKILL_PATH } from "./config.mjs";
import { agentNames, skillNames } from "./cases.mjs";
import { definitionFile, delegatesOf } from "./agents.mjs";
import { run } from "./cases-run.mjs";
import { clearRuns, globalNotes, loadBaseline, verdict } from "./compare.mjs";
import { grade } from "./grade.mjs";
import { shortfall, summarise } from "./summary.mjs";
import { assertValid, caseErrors } from "./validate.mjs";

export const GATE_RUNS = 3;
const git = (...args) => execFileSync("git", args, { cwd: ROOT, encoding: "utf8" }).trim();
// Rough figures for the pre-run estimate: a skill with no baseline has no measured cost, and the
// baselines record run cost only, so grading is an allowance on top.
const FALLBACK_RUN_COST = 3;
const GRADER_RUN_COST = 1;
const money = (n) => `$${n.toFixed(2)}`;

// The mapping (see config.mjs): a skill's folder selects that skill; an agent's definition or cases
// folder selects that agent; AGENTS.md selects every skill and agent with cases. Other paths select
// nothing. `direct` is what the diff edits itself, whatever `full` says. `edited` is every changed
// agent definition, with cases or not; `editedCases` every agent with a changed cases folder.
function affectedUnits(changed, prefix, skills, agents) {
  const touched = new Set();
  const edited = new Set();
  const editedCases = new Set();
  let full = false;
  for (const f of changed) {
    if (!f.startsWith(prefix)) continue;
    const rel = f.slice(prefix.length);
    if (rel === INSTRUCTIONS_PATH) full = true;
    const def = AGENT_DEF_PATH && rel.match(AGENT_DEF_PATH);
    if (def) edited.add(def[1]);
    const cases = AGENT_CASES_PATH && rel.match(AGENT_CASES_PATH);
    if (cases) editedCases.add(cases[1]);
    const m = def ?? cases ?? rel.match(SKILL_PATH);
    if (m) touched.add(m[1]);
  }
  const all = [...skills, ...agents];
  const direct = all.filter((s) => touched.has(s));
  return { units: full ? all : direct, direct, full, edited: [...edited], editedCases: [...editedCases] };
}

// Every repo path that `start` reads through a symlink: each link on the way, what it leads to, and
// the same for links inside a folder. A target outside the repo is left out, since git cannot see it.
function linkedPaths(start) {
  const root = realpathSync(ROOT);
  const found = new Set();
  // Undefined for a path that leads nowhere, through a file too, which throwIfNoEntry still throws on.
  const stat = (path) => {
    try {
      return lstatSync(join(root, path));
    } catch (e) {
      if (e.code === "ENOENT" || e.code === "ENOTDIR") return undefined;
      throw e;
    }
  };
  const visit = (path) => {
    let at = "";
    let hops = 0;
    const rest = path.split("/");
    while (rest.length) {
      at = join(at, rest.shift());
      if (at === ".." || at.startsWith("../")) return;
      if (!stat(at)?.isSymbolicLink()) continue;
      // The limit Linux puts on one path, so links that loop end.
      if (++hops > 40) return;
      found.add(at);
      rest.unshift(...relative(root, resolve(root, dirname(at), readlinkSync(join(root, at)))).split("/"));
      at = "";
    }
    if (found.has(at)) return;
    found.add(at);
    if (!stat(at)?.isDirectory()) return;
    for (const e of readdirSync(join(root, at), { withFileTypes: true }))
      if (e.name !== ".git" && (e.isSymbolicLink() || e.isDirectory())) visit(join(at, e.name));
  };
  visit(start);
  return [...found];
}

// git names a symlink's target, never the path through the link, so a change behind a link that
// AGENTS.md or a skill folder reads through, or to the link, is also listed under the linked path.
// A submodule bump, or a link that is gone, is listed as a path above the ones read.
function throughLinks(changed, all) {
  const linkable = [["AGENTS.md", "AGENTS.md"], ...all.map((s) => [`.agents/skills/${s}`, `.agents/skills/${s}/`])];
  return [...changed, ...linkable.flatMap(([path, listed]) => {
    const reads = linkedPaths(path);
    return changed.some((f) => reads.some((r) => f === r || f.startsWith(`${r}/`) || r.startsWith(`${f}/`))) ? [listed] : [];
  })];
}

function changedPaths(base) {
  const mergeBase = git("merge-base", "HEAD", base);
  // NUL-separated, since git quotes a non-ASCII path otherwise. Without --no-renames, a file moved
  // out of a skill is listed only where it went.
  const paths = (s) => s.split("\0").filter(Boolean);
  const root = relative(git("rev-parse", "--show-toplevel"), ROOT).replaceAll("\\", "/");
  return {
    mergeBase,
    changed: [...paths(git("diff", "--name-only", "--no-renames", "-z", mergeBase)), ...paths(git("ls-files", "--others", "--exclude-standard", "--full-name", "-z"))],
    prefix: root && `${root}/`,
  };
}

const needsRefresh = (v, overridden) => v === "improvement" || v === "cases changed" || v === "no baseline" || (v === "regression" && overridden);

const notMeasuredLine = (names) => `Not measured: ${names.join(", ")} (edited agent with no cases).`;
const dependentsLine = (names) => `Uses an edited agent, not run: ${names.join(", ")}.`;

function section(result, out) {
  const lines = ["## Skill eval gate", ""];
  if (result.targeted && Object.keys(result.skills).length) lines.push(`Targeted run: only ${Object.keys(result.skills).join(", ")} ran, ${{ chosen: "as chosen", auto: "auto-targeted at what this branch edits", both: "as chosen plus what this branch edits" }[result.targetedBy]}. ${result.notRun.length ? `Not run: ${result.notRun.join(", ")}, also affected by this branch, so this is not full coverage.` : "Everything selected by the diff ran."}`, "");
  if (!Object.keys(result.skills).length) lines.push("No skill or agent with cases was affected by this branch; nothing ran.");
  else {
    lines.push(`Ran ${GATE_RUNS} times each against the baselines, held-out cases included.`, "", "| Name | Kind | Verdict | Pass rate | Median cost | Median turns |", "| --- | --- | --- | --- | --- | --- |");
    for (const [s, r] of Object.entries(result.skills))
      lines.push(r.summary
        ? `| ${s} | ${r.kind} | ${r.verdict} | ${(r.summary.passRate.mean * 100).toFixed(0)}% (min ${(r.summary.passRate.min * 100).toFixed(0)}%, max ${(r.summary.passRate.max * 100).toFixed(0)}%) | ${money(r.summary.medianCost)} | ${r.summary.medianTurns} |`
        : `| ${s} | ${r.kind} | ${r.verdict} | none | none | none |`);
    for (const [s, r] of Object.entries(result.skills)) for (const n of r.notes) lines.push("", `- ${s}: ${n}`);
  }
  if (result.notMeasured.length) lines.push("", notMeasuredLine(result.notMeasured));
  if (result.dependents.length) lines.push("", dependentsLine(result.dependents));
  if (result.regressions.length) lines.push("", result.override ? `Regression in ${result.regressions.join(", ")} overridden: ${result.override}` : `Regression: ${result.regressions.join(", ")} fell below the baseline minimum. Blocked.`);
  if (result.incomplete.length) lines.push("", `Incomplete: ${result.incomplete.join(", ")} did not produce ${GATE_RUNS} clean graded runs of every case. Blocked; an override does not cover this. Re-run the gate.`);
  if (result.refresh.length) lines.push("", `Baseline refresh needed: ${result.refresh.join(", ")}. Run \`${COMMAND} baseline ${out} ${result.refresh.join(" ")}\` and commit the baselines. A skill with no baseline yet, or whose cases changed, keeps this gate's runs as its baseline; the others run 3 fresh.`);
  return lines.join("\n") + "\n";
}

// Returns the exit code (see EXIT). An incomplete run blocks even under an override.
// `chosen` names the skills and agents to run instead of every affected one; `autoTargeted` runs
// what the diff edits instead of everything a full-reach change reaches, alongside any chosen.
// Affected ones left out are reported as not run.
export async function gate(out, { base, confirmFull = false, override = "", chosen = [], autoTargeted = false }) {
  // Cases only: a stale baseline is what a gate and its refresh repair.
  assertValid(caseErrors());
  const skillList = skillNames();
  const agents = agentNames();
  const all = [...skillList, ...agents];
  const bad = chosen.filter((s) => !all.includes(s));
  if (bad.length) {
    console.error(`gate: not a skill or agent with evals: ${bad.join(", ")} (name whole ones, not cases)`);
    return EXIT.USAGE;
  }
  if (confirmFull && (chosen.length || autoTargeted)) {
    console.error("gate: --confirm-full runs every affected skill and agent; drop it, or drop the names and --auto-targeted");
    return EXIT.USAGE;
  }
  let ref;
  try {
    ref = git("rev-parse", "--verify", "--end-of-options", `${base}^{commit}`);
  } catch {
    console.error(`gate: --base ${base} is not a commit here; fetch it or pass another ref`);
    return EXIT.USAGE;
  }
  const { mergeBase, changed, prefix } = changedPaths(ref);
  const affected = affectedUnits(FOLLOW_LINKS ? throughLinks(changed, skillList) : changed, prefix, skillList, agents);
  const notMeasured = [...new Set([...affected.edited, ...affected.editedCases])]
    .filter((a) => !agents.includes(a) && existsSync(definitionFile(a)))
    .sort();
  const { full } = affected;
  const targetedBy = chosen.length && autoTargeted ? "both" : chosen.length ? "chosen" : autoTargeted ? "auto" : null;
  const targeted = Boolean(targetedBy);
  const skills = targeted ? all.filter((s) => chosen.includes(s) || (autoTargeted && affected.direct.includes(s))) : affected.units;
  const notRun = affected.units.filter((s) => !skills.includes(s));
  const dependents = !affected.edited.length ? [] : agents.filter((a) => !skills.includes(a) && delegatesOf(a).some((d) => affected.edited.includes(d)));
  const estimate = skills.reduce((sum, s) => sum + ((loadBaseline(s)?.medianCost ?? FALLBACK_RUN_COST) + GRADER_RUN_COST) * GATE_RUNS, 0);
  const unmeasured = skills.filter((s) => !loadBaseline(s)).length;
  console.log(`gate: ${skills.length ? skills.join(", ") : "nothing to run"} (${GATE_RUNS} runs each, held-out included)${notRun.length ? `; not run: ${notRun.join(", ")}` : ""}`);
  if (skills.length) console.log(`rough cost estimate: ${money(estimate)} (baseline run medians${unmeasured ? `, ~${money(FALLBACK_RUN_COST)}/run for ${unmeasured} without a baseline` : ""}, plus ~${money(GRADER_RUN_COST)}/run for grading)`);
  if (notMeasured.length) console.log(notMeasuredLine(notMeasured));
  if (dependents.length) console.log(dependentsLine(dependents));
  if (full && !confirmFull && (!targeted || !skills.length)) {
    console.log(`This change reaches every skill and agent with cases${targeted ? " and edits no skill folder or agent with cases" : ""}. Nothing was run. ${targeted ? "Rerun without --auto-targeted, either with --confirm-full to spend it or naming what to run" : "Pass --confirm-full to spend it, name what to run, or pass --auto-targeted to run only what it edits"}.`);
    return EXIT.UNCONFIRMED;
  }
  mkdirSync(out, { recursive: true });
  clearRuns(out, skills);
  if (skills.length) {
    await run(out, skills, { runs: GATE_RUNS, heldOut: true });
    await grade(out, skills);
  }
  const current = skills.length ? summarise(out, skills).skills : {};
  const results = {};
  const incomplete = [];
  for (const s of skills) {
    const summary = current[s];
    const short = shortfall(summary, s, GATE_RUNS);
    if (short) incomplete.push(s);
    results[s] = short ? { verdict: "incomplete", notes: [short], summary }
      : { ...verdict(loadBaseline(s), summary), summary };
    results[s].kind = agents.includes(s) ? "agent" : "skill";
    results[s].notes.push(...globalNotes(loadBaseline(s)));
  }
  const regressions = Object.keys(results).filter((s) => results[s].verdict === "regression");
  const refresh = Object.keys(results).filter((s) => needsRefresh(results[s].verdict, Boolean(override)));
  const result = { base, mergeBase, full, targeted, targetedBy, notRun, notMeasured, dependents, override: override || null, skills: results, regressions, incomplete, refresh };
  writeFileSync(join(out, "gate.json"), JSON.stringify(result, null, 2) + "\n");
  const md = section(result, out);
  writeFileSync(join(out, "gate.md"), md);
  console.log(md);
  return incomplete.length || (regressions.length && !override) ? EXIT.FAILED : EXIT.OK;
}
