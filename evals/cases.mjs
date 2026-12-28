import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { AGENT_CASES, AGENT_DEFS, ROOT, SKILLS } from "./config.mjs";
import { isAgent, targetDir } from "./agents.mjs";

export const skillNames = () =>
  readdirSync(SKILLS).filter((s) => existsSync(join(SKILLS, s, "evals/evals.json"))).sort();
export const agentNames = () =>
  (AGENT_DEFS && existsSync(AGENT_DEFS) ? readdirSync(AGENT_DEFS) : [])
    .flatMap((f) => (f.endsWith(".md") ? [f.slice(0, -3)] : []))
    .filter((a) => existsSync(join(AGENT_CASES, a, "evals/evals.json")) && isAgent(a))
    .sort();
export class DataError extends Error {}
export const shortName = (file) => relative(ROOT, file);
export const readJson = (path) => JSON.parse(readFileSync(path, "utf8"));
// A parser's own message quotes the text it choked on, which may be a held-out case.
export function parseFile(file) {
  try {
    return readJson(file);
  } catch (e) {
    if (e instanceof SyntaxError) throw new DataError(`${shortName(file)}: not valid JSON`);
    throw e;
  }
}
const HELD_OUT = "evals/held-out.json";
export const casesFiles = (skill) => ["evals/evals.json", HELD_OUT].map((f) => join(targetDir(skill), f)).filter(existsSync);

// Ids are unique across the cases file and the held-out file; the held-out cases are only
// returned when asked for, but a clash is an error either way.
export function loadEvals(skill, { heldOut = true } = {}) {
  const loaded = casesFiles(skill).map((f) => {
    const held = f.endsWith(HELD_OUT);
    return { held, evals: parseFile(f).evals.map((c) => ({ ...c, heldOut: held })) };
  });
  const seen = new Set();
  for (const c of loaded.flatMap((l) => l.evals)) {
    if (seen.has(c.id)) throw new DataError(`${skill}: duplicate case id ${c.id} across evals.json and held-out.json`);
    seen.add(c.id);
  }
  return { evals: loaded.filter((l) => heldOut || !l.held).flatMap((l) => l.evals) };
}
// How a case is named in anything the runner prints: a held-out one by id only.
export const caseName = (c) => (c.heldOut ? "held-out" : c.name);
export const runDir = (out, skill, n) => join(out, skill, `run-${n}`);
export const caseDir = (out, skill, id, n) => join(runDir(out, skill, n), String(id));
export const runNumbers = (out, skill) => readdirSync(join(out, skill))
  .flatMap((d) => (/^run-\d+$/.test(d) ? [Number(d.slice(4))] : [])).sort((a, b) => a - b);

export function selected(selectors, heldOut = false) {
  const wanted = selectors.length ? selectors : skillNames();
  return wanted.flatMap((sel) => {
    const [skill, id] = sel.split(":");
    return loadEvals(skill, { heldOut }).evals
      .filter((c) => id === undefined || String(c.id) === id)
      .map((c) => ({ skill, c }));
  });
}

export async function pool(items, jobs, worker) {
  const queue = [...items];
  await Promise.all(Array.from({ length: Math.min(jobs, queue.length) }, async () => {
    // On the first failure, stop the other workers from taking more (billed) items.
    try { for (let item; (item = queue.shift()); ) await worker(item); } catch (e) { queue.length = 0; throw e; }
  }));
}
