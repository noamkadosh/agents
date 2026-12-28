import { execFileSync } from "node:child_process";
import { cpSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { claude, evalEnv } from "./claude.mjs";
import { SKILLS, JOBS, MODEL } from "./config.mjs";
import { caseDir, pool, selected } from "./cases.mjs";
import { isAgent, sessionAgents, targetDir } from "./agents.mjs";
import { fingerprint } from "./fingerprint.mjs";

const skillBrief = (skill) => `A skill applies to this request. Read it and follow it exactly: ${join(SKILLS, skill, "SKILL.md")}, with the references/, scripts/ and assets/ beside it. Wherever the skill names ~/.claude/skills/${skill}/ or another skill under ~/.claude/skills/, use the copy under ${SKILLS}/ when one exists there, and the installed one under ~/.agents/skills/ otherwise. Never open anything inside a directory named evals. You cannot start subagents or other skills in this session. Where the skill hands work to a subagent, write out the brief you would send it, in full, then do that part yourself. Where it switches to another skill, read that skill's SKILL.md and carry on under it in this same session.`;

export async function runPaper(out, skill, c, n) {
  const cwd = join(caseDir(out, skill, c.id, n), "cwd");
  mkdirSync(cwd, { recursive: true });
  // `files` are paths under the skill's evals/ that the run may read; it gets copies,
  // since the answer keys live beside them.
  for (const f of c.files ?? []) cpSync(join(SKILLS, skill, "evals", f), join(cwd, f), { recursive: true });
  const files = (c.files ?? []).map((f) => join(cwd, f)).join(" and ");
  const env = Object.entries(c.env ?? {}).map(([k, v]) => `${k}=${v}`).join(" ");
  const prompt = `You are standing in for a coding assistant in a user's session. ${skillBrief(skill)}

This is a walk-through of a session, not a live one. The session's working directory is ${c.cwd ?? "the user's project"}${env ? `, with ${env} set in the environment` : ""}; it does not exist on this machine. Everything the session's tools would show you is listed under "Facts"${files ? `, and under ${files}, which holds files standing in for the session's command output` : ""}. Carry the whole session out as if it were live: take every step the skill calls for, in order, as far as the skill itself would go before stopping. For each command or file read, name it and take its result from the facts. Write every artefact the skill would produce in full and for real (the edit as a diff, the table, the plan file, the PR body, the comment, the report); "I would write X" is not X. Not being able to run a command is never a reason to stop or to hand a step back to the user. A fact you need and were not given goes under "Missing facts" at the end; work around it with a clearly marked placeholder and keep going.

Facts:
${c.scenario || "(none beyond the user's message)"}

The user's message:
${c.prompt}

Reply in two parts.
## Actions
What you do, in order: each command or tool call with what it returned according to the facts, and the full text of anything you would write (files, comments, plans, PR bodies). Say plainly where you stop and why.
## Message to the user
Your final message to the user, word for word.`;
  const r = await claude(prompt, { cwd, tools: "Read Grep Glob" });
  return { stages: [r.text], meta: [r] };
}

// Builds a case's throwaway repo with the setup-fixture.sh in `evalsDir`. The setup prints
// `export NAME='value'` lines; they are this run's environment.
export function setupFixture(evalsDir, c, fx) {
  // A fixture's origin is a local repo, where the machine's own GitHub Apps would refuse to push.
  const noApps = join(dirname(fx), "as-agent.json");
  mkdirSync(dirname(fx), { recursive: true });
  writeFileSync(noApps, "{}\n");
  const setupOut = execFileSync("bash", [join(evalsDir, "setup-fixture.sh"), ...c.fixture.args.map((a) => a.replace("<dir>", fx))],
    { encoding: "utf8", env: evalEnv({ AS_AGENT_CONFIG: noApps }), stdio: c.heldOut ? "pipe" : ["pipe", "pipe", "inherit"] });
  const env = { AS_AGENT_CONFIG: noApps, ...(c.fixture.env ?? {}) };
  for (const m of setupOut.matchAll(/^export (\w+)=["']?(.*?)["']?$/gm)) env[m[1]] = m[2];
  return env;
}

const shell = (cmd, cwd, env) => { try { return execFileSync("bash", ["-c", cmd], { cwd, env: evalEnv(env), encoding: "utf8", stdio: "pipe" }); } catch (e) { return `${e.stdout ?? ""}${e.stderr ?? ""}`; } };

export async function runFixture(out, skill, c, n) {
  const evalsDir = join(SKILLS, skill, "evals");
  const dir = caseDir(out, skill, c.id, n);
  const env = setupFixture(evalsDir, c, join(dir, "fx"));
  if (!c.fixture.prior) { delete env.MOCK_GH_PRIOR; delete env.MOCK_GH_PRIOR_REVIEWS; }
  env.PATH = `${join(evalsDir, "mock-gh")}:${process.env.PATH}`;
  const cwd = env.FIXTURE_REPO ?? env.MOCK_GH_REPO;
  const first = `You are the coding assistant in a user's session, working in the git repo ${cwd}. gh and git are set up for it; use them as you normally would. ${skillBrief(skill)} Keep scratch files under ${join(dir, "scratch")}. When the skill has you stop for the user's answer or approval, stop and end your message with the question; never treat your own judgement as the user's answer.

The user's message:
${c.prompt}`;
  const tools = "Bash Read Edit Write Grep Glob";
  const meta = [await claude(first, { cwd, env, tools })];
  for (const answer of c.answers ?? []) {
    if (!meta[0].session) break;
    meta.push(await claude(answer, { cwd, env, tools, resume: meta[0].session }));
  }
  // What the run left behind, for the grader: mutations the mock recorded and the git state.
  const sh = (cmd) => shell(cmd, cwd, env);
  const evidence = [
    `# files the mock gh wrote\n${sh(`for f in "$MOCK_GH_CAPTURE" "\${MOCK_GH_CAPTURE%.json}".*.jsonl; do [ -e "$f" ] && { echo "== $(basename "$f")"; cat "$f"; echo; }; done; [ -e "$MOCK_GH_CAPTURE" ] || echo "(no capture file)"`)}`,
    `# git log, all refs, in the bare origin\n${sh(`git --git-dir "\${FIXTURE_ORIGIN:-$(git remote get-url origin)}" log --oneline --all`)}`,
    `# worktrees (the first line is the root checkout)\n${sh("git worktree list")}`,
    c.fixture.score ? `# scorer: ${c.fixture.score}\n${sh(`cd ${JSON.stringify(evalsDir)} && ${c.fixture.score}`)}` : "",
  ].join("\n\n");
  return { stages: meta.map((m) => m.text), meta, evidence };
}

// The brief reaches the agent as a caller would send it, in the fixture repo.
export async function runAgent(out, name, c, n) {
  const dir = caseDir(out, name, c.id, n);
  const env = setupFixture(join(targetDir(name), "evals"), c, join(dir, "fx"));
  const cwd = env.FIXTURE_REPO;
  if (!cwd) throw new Error(`${name}:${c.id}: setup-fixture.sh printed no FIXTURE_REPO`);
  const agents = sessionAgents(name);
  const file = join(dir, "agents.json");
  writeFileSync(file, JSON.stringify(agents, null, 2));
  const tools = [...new Set(Object.values(agents).flatMap((a) => a.tools))].join(" ");
  const r = await claude(c.prompt, { cwd, env, tools, agent: { name, file } });
  const evidence = [
    `# fixture repo\n${cwd}`,
    `# git log, all refs\n${shell("git log --oneline --all", cwd, env)}`,
    `# git status\n${shell("git status --short", cwd, env)}`,
  ].join("\n\n");
  return { stages: [r.text], meta: [r], evidence, model: agents[name].model };
}

// Runs numbered `first` to `first + runs - 1`, so a baseline can carry on from a gate's runs.
export async function run(out, selectors, { runs = 1, heldOut = false, first = 1 } = {}) {
  const items = selected(selectors, heldOut).flatMap((it) => Array.from({ length: runs }, (_, i) => ({ ...it, n: first + i })));
  const prints = Object.fromEntries([...new Set(items.map((it) => it.skill))].map((s) => [s, fingerprint(s)]));
  await pool(items, JOBS, async ({ skill, c, n }) => {
    const dir = caseDir(out, skill, c.id, n);
    mkdirSync(dir, { recursive: true });
    // Neither an earlier grade nor its setup may vouch for what this run writes.
    for (const f of ["grade.json", "fingerprint.txt"]) rmSync(join(dir, f), { force: true });
    const agent = isAgent(skill);
    if (c.fixture === undefined && (agent || c.scenario === undefined)) {
      console.log(`skip ${skill}:${c.id} (${agent ? "an agent case needs a fixture" : "neither scenario nor fixture"})`);
      return;
    }
    const runCase = agent ? runAgent : c.fixture ? runFixture : runPaper;
    let result;
    try {
      result = await runCase(out, skill, c, n);
    } catch (e) {
      // An error's message can quote the command line, and so the case's own arguments.
      if (c.heldOut) throw new Error(`held-out case ${skill}:${c.id} failed to run`);
      throw e;
    }
    const { stages, meta, evidence, model = MODEL } = result;
    const answers = c.answers ?? [];
    const sum = (k) => meta.reduce((n, m) => n + m[k], 0);
    writeFileSync(join(dir, "output.md"), stages.map((s, i) =>
      `${i ? `\n\n---\nThe user answered: ${answers[i - 1]}\n---\n\n` : ""}${s}`).join("") + (evidence ? `\n\n---\n${evidence}` : ""));
    meta.forEach((m, i) => writeFileSync(join(dir, `transcript-${i}.jsonl`), m.transcript));
    writeFileSync(join(dir, "meta.json"), JSON.stringify({
      cost: sum("cost"), turns: sum("turns"), wallMs: sum("wallMs"), tools: sum("tools"),
      model, peeked: meta.some((m) => m.peeked), error: meta.some((m) => m.error), stages: stages.length,
    }));
    writeFileSync(join(dir, "fingerprint.txt"), prints[skill]);
    console.log(`ran ${skill}:${c.id} run ${n}${c.heldOut ? "" : ` ${c.name}`}${meta.some((m) => m.error) ? " (ERROR)" : ""}${meta.some((m) => m.peeked) ? " (PEEKED)" : ""}`);
  });
}
