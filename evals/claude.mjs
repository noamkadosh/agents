import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { appendFileSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import { instructions, MODEL } from "./config.mjs";

// One headless session. Returns its final text, session id, cost, real turns, wall time,
// and whether any tool call touched an evals/ directory (which would leak the answer key).
//
// Isolation: an empty --setting-sources loads no user, project or local settings, which
// also drops the installed ~/.claude/CLAUDE.md and the AGENTS.md it imports. The scope's
// instruction files are appended instead: in the global scope the branch's own
// global/AGENTS.md, so an edit is measured before it is installed; in a project the installed
// global instructions, then the repo's AGENTS.md. A grader session (branchAgents: false) gets
// neither, so editing them cannot change the grader.
// An exclusion (find -not -path, grep --exclude or -v, rg -g '!…', the Grep tool's glob "!…") names
// evals/ only to skip it, so it is dropped before looking for one. The Grep tool splits glob on spaces
// and commas, so a glob with either is kept: a later part could still open evals/.
const EXCLUSION = /(?:-not|!)\s+-path\s+\S+|(?:grep|rg)\s+-v\s+\S+|--exclude(?:-dir)?[=\s]\S+|(?:-g|--glob)[=\s]['"\\]*!\S+|"glob":"![^"\\\s,]*"/g;
export const peeks = (input) => input.replace(EXCLUSION, "").includes("/evals/");

// `agent-log agent-runs` leaves out the sessions listed here, and finds the file as this does.
function recordSession(id) {
  const { XDG_STATE_HOME, HOME } = process.env;
  try {
    const state = [XDG_STATE_HOME, HOME && join(HOME, ".local/state")].find((p) => p && isAbsolute(p));
    if (!state) throw new Error("neither XDG_STATE_HOME nor HOME names a folder");
    mkdirSync(join(state, "agent-log"), { recursive: true });
    appendFileSync(join(state, "agent-log/eval-sessions"), `${id}\n`);
  } catch (e) {
    console.warn(`warning: eval session ${id} not recorded, so agent-log may report it: ${e.message}`);
  }
}

const TOKENS = ["GH_TOKEN", "GITHUB_TOKEN", "GH_ENTERPRISE_TOKEN", "GITHUB_ENTERPRISE_TOKEN"];
let ghConfig;

// The environment of every process a run starts: the runner's, without the user's GitHub login or SSH
// agent, then the case's own, which may set a token for its mock gh. HOME stays, for Claude's login.
export function evalEnv(overrides) {
  if (!ghConfig) {
    ghConfig = mkdtempSync(join(tmpdir(), "evals-gh-"));
    process.on("exit", () => rmSync(ghConfig, { recursive: true, force: true }));
  }
  // `gh auth token` reads the system keyring whatever the config folder holds, so the bus to it is cut.
  // The agent's socket is a dead path, not unset: a NixOS shell can set an empty one again.
  const env = { ...process.env, GH_CONFIG_DIR: ghConfig, DBUS_SESSION_BUS_ADDRESS: "unix:path=/dev/null", SSH_AUTH_SOCK: "/dev/null" };
  for (const k of TOKENS) delete env[k];
  return { ...env, ...overrides };
}

export function claude(prompt, { cwd, env = {}, tools, resume, model = MODEL, branchAgents = true, agent }) {
  // Run as an agent, the session takes its model and effort from the definition.
  const who = agent ? ["--agents", agent.file, "--agent", agent.name] : ["--model", model];
  const args = ["-p", ...who, "--strict-mcp-config", "--setting-sources", "",
    "--output-format", "stream-json", "--verbose", "--allowedTools", tools];
  if (branchAgents) args.push("--append-system-prompt", instructions());
  const id = resume ?? randomUUID();
  // Before the spawn, so a killed session is listed too.
  recordSession(id);
  args.push(resume ? "--resume" : "--session-id", id);
  const started = Date.now();
  const childEnv = evalEnv(env);
  // These outrank the definition's pins, so an agent run would measure something else.
  if (agent) for (const k of ["CLAUDE_CODE_EFFORT_LEVEL", "CLAUDE_CODE_SUBAGENT_MODEL"]) delete childEnv[k];
  return new Promise((done, reject) => {
    const child = spawn("claude", args, { cwd, env: childEnv });
    let stdout = "";
    child.stdout.on("data", (d) => (stdout += d));
    // A missing binary fails the spawn, and the prompt write then hits a closed pipe; only the spawn error is reported.
    child.on("error", reject);
    child.stdin.on("error", () => {});
    child.stdin.end(prompt);
    child.on("close", () => {
      const events = stdout.split("\n").filter(Boolean).flatMap((l) => { try { return [JSON.parse(l)]; } catch { return []; } });
      const result = events.findLast((e) => e.type === "result") ?? {};
      const toolInputs = events.flatMap((e) => (e.type === "assistant" ? e.message.content : []))
        .filter((b) => b.type === "tool_use").map((b) => JSON.stringify(b.input));
      done({
        transcript: stdout, text: result.result ?? "", session: result.session_id, cost: result.total_cost_usd ?? 0,
        turns: result.num_turns ?? 0, wallMs: Date.now() - started,
        error: result.is_error ?? !result.result, tools: toolInputs.length,
        peeked: toolInputs.some(peeks),
      });
    });
  });
}
