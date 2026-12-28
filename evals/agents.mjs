// Agent definitions as eval targets: a unit is named like a skill, and its cases live under
// evals/agents/<name>/, outside the folder that is installed as agent definitions.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { AGENT_CASES, AGENT_DEFS, SKILLS } from "./config.mjs";

export const definitionFile = (name) => join(AGENT_DEFS, `${name}.md`);

export function isAgent(name) {
  if (!AGENT_DEFS || !existsSync(definitionFile(name))) return false;
  if (existsSync(join(SKILLS, name))) throw new Error(`${name} names both an agent and a skill; rename one`);
  return true;
}
export const isTarget = (name) => isAgent(name) || existsSync(join(SKILLS, name));
export const targetDir = (name) => join(isAgent(name) ? AGENT_CASES : SKILLS, name);

// Only top-level `key: value` lines are read, which leaves out nested blocks such as `hooks`.
function definition(name) {
  const [, head, body] = readFileSync(definitionFile(name), "utf8").match(/^---\n([\s\S]*?)\n---\n([\s\S]*)$/);
  const { description, tools, model, effort } = Object.fromEntries([...head.matchAll(/^(\w+):[ \t]*(.*)$/gm)].map((m) => [m[1], m[2]]));
  return { description, prompt: body.trim(), tools: tools.split(/,(?![^()]*\))/).map((t) => t.trim()), model, effort };
}

const delegatesIn = (tools) => tools.flatMap((t) => t.match(/^Agent\((.*)\)$/)?.[1].split(",") ?? []).map((d) => d.trim());
export const delegatesOf = (name) => delegatesIn(definition(name).tools);

// The `--agents` value for a session run as `name`: it and the agents its tools let it delegate to.
export function sessionAgents(name) {
  const own = definition(name);
  return { [name]: own, ...Object.fromEntries(delegatesIn(own.tools).map((d) => [d, definition(d)])) };
}
