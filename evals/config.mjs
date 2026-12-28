import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

// A setup the runner cannot work in; run.mjs prints the message alone.
export class SetupError extends Error {}

const HERE = dirname(fileURLToPath(import.meta.url));

// The global scope, this repo's agent setup, found beside the runner. `useProject` replaces every
// value with a repo's own, and nothing is then read or written beside the runner.
export let ROOT = resolve(HERE, "..");
export let SKILLS = join(ROOT, "skills");
export let BASELINES = join(HERE, "baselines");
// Agent definitions and their cases, which only the global scope has.
export let AGENT_DEFS = join(ROOT, "agents");
export let AGENT_CASES = join(HERE, "agents");
export let COMMAND = "node evals/run.mjs";
// What a run is given, in this order.
export let INSTRUCTION_FILES = [join(ROOT, "global/AGENTS.md")];
// The changed path, relative to ROOT, that selects every skill and agent.
export let INSTRUCTIONS_PATH = "global/AGENTS.md";
// The installed instructions a project baseline records a hash of; the global scope has none.
export let GLOBAL_INSTRUCTIONS = null;
// Which changed paths, relative to ROOT, select one skill or agent.
export let SKILL_PATH = /^skills\/([^/]+)\//;
export let AGENT_DEF_PATH = /^agents\/([^/]+)\.md$/;
export let AGENT_CASES_PATH = /^evals\/agents\/([^/]+)\//;
// Whether a change behind a symlinked skill folder or AGENTS.md selects what the link stands for.
export let FOLLOW_LINKS = false;

export const BASELINE_RUNS = 3;
export const MODEL = process.env.EVAL_MODEL ?? "sonnet";
// The grader has its own setting so that by default a model does not grade itself on a skill.
// The exception is an agent pinned to Opus, such as reviewer (ADR 0004).
export const GRADER_MODEL = process.env.EVAL_GRADER_MODEL ?? "opus";
export const JOBS = Number(process.env.EVAL_JOBS ?? 6);
// Exit codes; run.mjs maps an uncaught error to INTERNAL_ERROR.
// bin/check reads STALE_BASELINE by number. Node exits 1 to 14 on its own, so it is not among those.
export const EXIT = { OK: 0, FAILED: 1, USAGE: 2, UNCONFIRMED: 3, INTERNAL_ERROR: 4, STALE_BASELINE: 20 };

export function useProject(cwd) {
  try {
    ROOT = execFileSync("git", ["rev-parse", "--show-toplevel"], { cwd, encoding: "utf8", stdio: "pipe" }).trim();
  } catch {
    throw new SetupError(`${cwd} is not inside a git repository`);
  }
  SKILLS = join(ROOT, ".agents/skills");
  if (!existsSync(SKILLS)) throw new SetupError(`no .agents/skills in ${ROOT}`);
  BASELINES = join(ROOT, ".agents/evals/baselines");
  AGENT_DEFS = null;
  AGENT_CASES = null;
  COMMAND = "skill-evals";
  GLOBAL_INSTRUCTIONS = join(homedir(), ".agents/AGENTS.md");
  INSTRUCTION_FILES = [GLOBAL_INSTRUCTIONS, join(ROOT, "AGENTS.md")];
  INSTRUCTIONS_PATH = "AGENTS.md";
  SKILL_PATH = /^\.agents\/skills\/([^/]+)\//;
  AGENT_DEF_PATH = null;
  AGENT_CASES_PATH = null;
  FOLLOW_LINKS = true;
}

export function instructions() {
  return INSTRUCTION_FILES.map((file) => {
    if (!existsSync(file)) throw new SetupError(`no ${file === GLOBAL_INSTRUCTIONS ? "global instructions" : "instructions"} at ${file}; runs are given this file`);
    return readFileSync(file, "utf8");
  }).join("\n");
}
