import { createHash } from "node:crypto";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { GRADER_MODEL, INSTRUCTION_FILES, MODEL } from "./config.mjs";
import { definitionFile, isAgent, sessionAgents, targetDir } from "./agents.mjs";

// What a run of a skill or agent depends on that can change: its own folder, the instruction files
// every run is given, and the models. An agent adds its definition and its delegates'; its models
// are pinned there, so only the grader's is added. Not covered: sibling skills a run
// switches into (feature-development into quick-change) and the `claude` CLI version.
export function fingerprint(name) {
  const agent = isAgent(name);
  const files = [
    ...readdirSync(targetDir(name), { recursive: true }).map((f) => join(targetDir(name), f)),
    ...INSTRUCTION_FILES,
    ...(agent ? Object.keys(sessionAgents(name)).map(definitionFile) : []),
  ].filter((f) => statSync(f).isFile()).sort();
  const hash = createHash("sha256");
  for (const f of files) hash.update(f).update("\0").update(readFileSync(f)).update("\0");
  return hash.update(agent ? GRADER_MODEL : `${MODEL}\0${GRADER_MODEL}`).digest("hex");
}
