// What the planner-wake mod decides, apart from the engine: which plan a tool
// call claims for this session, and what the wake-up message says.

export const PLAN_ID = /^[a-z0-9][a-z0-9-]{2,63}$/

export type Signal = {
  seq: number
  kind: 'ready' | 'approve' | 'publish' | 'changes' | 'stop' | 'abandon' | 'followups' | 'merged' | 'deployed' | 'parts' | 'update'
  stage?: string
  round?: number
  gate_round?: number
  change?: string
  note?: string
  choices?: Record<string, string>
  diagrams?: string[]
  events?: (PartEvent | UpdateReason)[]
  // An `update` signal goes to a part's own plan: its main plan, and which part it is.
  main?: string
  part?: string
  n?: number
  at?: string
}

// What one part of a main plan came to, in a `parts` signal.
// `waits`: it is finished, but the PR below it has to merge before it asks for anything.
export type PartEvent = { part: string; n: number; what: string; plan: string; waits?: boolean }

// Why a part's open PR needs its branch brought up to date; `part` is the other part it is about.
export type UpdateReason = { why: string; part?: string; n?: number }

// The fields of plan.json the mod judges by.
export type Plan = { stage?: string; round?: number; gate?: { round?: number }; change?: string; blocked?: { from?: string }; parent?: { part?: string } }

// One plan as the server answers for it. `plan` is null when there is none.
export type Watched = {
  plan: Plan | null
  signal: { seq: number; kind: string; at?: string } | null
  abandoned: boolean
  approval_at: string | null
  choices: string[]
}

// A session watches the plans it writes or opens, by running `planner write` or `planner url`
// on them. Not `planner link`: a session coordinating others asks for the address and must not be woken.
export function claimedPlan(call: { tool: string; command?: unknown }) {
  if (call.tool === 'Bash' && typeof call.command === 'string') {
    const id = /(?:^|[\s;&|(])planner\s+(?:url|write)\s+["']?([a-z0-9][a-z0-9-]{2,63})(?=$|["'\s;&|)<>])/.exec(call.command)?.[1]
    return id && PLAN_ID.test(id) ? id : undefined
  }
  return undefined
}

// The id is often a shell variable (`planner write $id`), so it is read from what
// planner printed too: `<id>: written`, or the address alone on a line. `link` prints
// an address as well, so only the loopback one `url` prints counts.
export function printedPlans(call: { tool: string; command?: unknown }, stdout: unknown) {
  const { command } = call
  if (call.tool !== 'Bash' || typeof command !== 'string' || typeof stdout !== 'string') return []
  const runs = (verb: string) => new RegExp(`(?:^|[\\s;&|(])planner\\s+${verb}\\s`).test(command)
  const lines = [
    ...(runs('write') ? stdout.matchAll(/^(\S+): written$/gm) : []),
    ...(runs('url') ? stdout.matchAll(/^http:\/\/127\.0\.0\.1:\d+\/plans\/([^\s/]+)\/$/gm) : []),
  ]
  return lines.map(match => match[1] ?? '').filter(id => PLAN_ID.test(id))
}

// Where a run is at work and a Stop applies. `publishing` only without a gate.
const WORKING = ['approved', 'building', 'reviewing', 'fixing', 'publishing', 'pr-review', 'pr-fixing', 'checking']
const AFTER_WORK = ['ready', 'done', 'check-failed', 'blocked']

// The stretch of a plan one claim covers. Each gate round is its own; a run without a gate
// stays in `building` from the approval on.
export function phaseOf(stage: unknown, gateRound: unknown) {
  if (stage === 'grilling' || stage === 'review') return 'planning'
  if ((stage === 'gate' || stage === 'publishing' || stage === 'published') && typeof gateRound === 'number') return `gate-${gateRound}`
  return typeof stage === 'string' && [...WORKING, ...AFTER_WORK].includes(stage) ? 'building' : undefined
}

export function parseSignal(value: unknown): Signal | undefined {
  const { seq, kind } = (value ?? {}) as Partial<Signal>
  return Number.isSafeInteger(seq) && ['ready', 'approve', 'publish', 'changes', 'stop', 'abandon', 'followups', 'merged', 'deployed', 'parts', 'update'].includes(kind as string) ? (value as Signal) : undefined
}

// `planner` copies stage, round and gate round (none without a gate) from plan.json into
// the signal, so a difference means the plan has moved past the click. A Stop is not about one
// stage: it stands while the run is still at work, whichever stage it reached by the poll.
// An Abandon ends the plan, and follow-up choices and part events are kept apart from it, so these
// always stand.
export function movedOn(signal: Signal, plan: Plan | null) {
  if (!plan || signal.stage === undefined || ['abandon', 'followups', 'parts'].includes(signal.kind)) return false
  const stageMoved = signal.kind === 'stop' ? !WORKING.includes(plan.stage ?? '') : plan.stage !== signal.stage
  return stageMoved || plan.round !== signal.round || plan.gate?.round !== signal.gate_round
}

// Whether the run was told to end after click `since`. Read raw, so an Abandon counts
// whether or not `parseSignal` knows the kind.
export function halts(signal: Watched['signal'], since: number) {
  return signal !== null && signal.seq > since && (signal.kind === 'stop' || signal.kind === 'abandon')
}

export function reviewText(id: string, change?: unknown) {
  const spec = change ? `, spec folder \`${change}\`` : ''
  return `Planner: the build of plan \`${id}\` is done and the plan is \`reviewing\`. Continue with the review of that plan: \`planner show ${id}\`${spec}.`
}

// What a compaction between phases has to keep. The mod doesn't know the item, so the
// handoff is named by its path pattern.
export function compactNote(id: string, change: unknown, part?: unknown) {
  const spec = change ? `the spec folder \`${change}\`, ` : ''
  const run = isPartId(part) ? `<ITEM>/parts/${part}` : '<ITEM>'
  return `Keep these pointers, the next phase starts from them: ${spec}plan \`${id}\` (\`planner show ${id}\`), and this run's handoff file \`~/.local/share/feature-development/${run}/handoff.md\`.`
}

const CAME_TO: Record<string, string> = {
  ready: "is ready for the user's approval or merge",
  merged: 'is merged',
  deployed: 'is deployed',
  done: 'is done',
  blocked: 'is blocked',
  closed: 'was closed or abandoned',
  failed: 'failed its production check',
}

// Only ids of the planner's own shape are repeated, so no other text reaches the message.
const isPartId = (part: unknown): part is string => typeof part === 'string' && /^[a-z0-9][a-z0-9-]{0,63}$/.test(part)
const named = (part: unknown, n: unknown) => isPartId(part) && Number.isSafeInteger(n)

function partsText(events: PartEvent[] = []) {
  const said = events
    .filter(e => named(e.part, e.n))
    .map(e => `part ${e.n} (\`${e.part}\`) ${e.what === 'ready' && e.waits ? 'is finished and waits for the PR below it, so it asks for nothing yet' : (CAME_TO[e.what] ?? 'moved')}`)
  return said.length ? `: ${said.join('; ')}` : ''
}

const REASONS: Record<string, string> = {
  'base-changed': ', which it is stacked on, has a new head',
  'base-merged': ', which it is stacked on, was merged',
  'part-merged': ' was merged',
}

function updateText(id: string, { main, part, n, events = [] }: Signal) {
  const place = named(part, n) && PLAN_ID.test(main ?? '') ? ` (part ${n}, \`${part}\`, of plan \`${main}\`)` : ''
  const reasons = (events as UpdateReason[]).filter(e => e.why !== 'spec-changed')
  const said = reasons.map(e => {
    if (e.why === 'conflict') return 'it conflicts with its base'
    const reason = REASONS[e.why]
    return reason && named(e.part, e.n) ? `part ${e.n} (\`${e.part}\`)${reason}` : 'what it builds on changed'
  })
  const stand = place ? ` Run \`planner parts ${main}\` to see how the parts stand.` : ''
  if (reasons.length < events.length) {
    const also = said.length ? ` Its branch also needs bringing up to date: ${said.join('; ')}.` : ''
    return `Planner: the user approved a change to plan \`${id}\`${place}, so its open PR no longer matches and may not be pushed.${stand} First switch auto-merge off if it is on (\`as-agent author gh pr merge <n> --disable-auto\`), or GitHub can merge the old version. Take over what the approval changed (the spec, the branch, a target, a check or target_environment): copy the part's approved spec into the plan's spec folder, match the rest, write the plan with stage \`building\` and without \`auto_merge\`, then build, check and review what changed before it is \`ready\` again; the merge stays the user's.${also}`
  }
  return `Planner: the open PR of plan \`${id}\`${place} needs its branch brought up to date: ${said.join('; ') || 'what it builds on changed'}.${stand} Set the plan to \`pr-fixing\`, bring the branch up to date, run the checks, push and wait for CI. Carry the review over with \`pr-loop carry --repo <owner/repo> --pr <n> --from <the reviewed head>\`, which \`pr-loop status\` prints as \`reviewedHead\`, and review the PR again only when that is refused, or when it compared nothing for want of a reviewer App and the rebase had a conflict or was GitHub's own. Then run \`pr-loop auto-merge --repo <owner/repo> --pr <n>\`, or the user's approval on GitHub merges nothing; skip it while the PR is still stacked on another open PR. Set the plan back to \`ready\`, with \`auto_merge: true\` only if that command exited 0; the approval and the merge stay the user's. If the branch needs nothing, write the plan back as it is (\`planner write ${id}\`) so this is not sent again.`
}

// Names the click and the commands that print its details. The user's note stays with the planner:
// the agent reads it there as the user's input, not as text this mod relays.
export function wakeText(id: string, signal: Signal, waiting: { followUps?: boolean; stopped?: boolean; abandoned?: boolean } = {}) {
  const click = `\`planner signal ${id}\``
  const followUps = waiting.followUps ? ` Also act on the follow-up choices (\`planner followups ${id}\`).` : ''
  // Old-path plans stop in `approved`, which has no `blocked` to go to.
  const stop = signal.stage === 'approved' ? 'stop the build at a safe point' : 'stop at a safe point and set the plan to `blocked`, with `from` the stage you stopped in, a `reason` and a `question` for the user'
  switch (signal.kind) {
    case 'ready':
      return `Planner: Ready on plan \`${id}\`, round ${signal.round ?? '?'}. Read the answers with \`planner answers ${id}\` (and the click with ${click}), then publish the next round or the spec.`
    case 'changes':
      if (signal.stage === 'ready')
        return `Planner: Request changes on ready plan \`${id}\`. Set it to \`pr-fixing\`, then address the note from \`planner note ${id} ${signal.seq}\`.${followUps}`
      if (signal.stage === 'gate') {
        const head = `Planner: Request changes at the publish gate on plan \`${id}\`, gate round ${signal.gate_round ?? '?'}.`
        const implement = Object.entries(signal.choices ?? {}).filter(([, choice]) => choice === 'implement').map(([key]) => `\`${key}\``)
        if (implement.length === 0) return `${head} Read the note in ${click}, fix it, re-verify, and re-render the gate as the next round.`
        const note = signal.note ? ` Also read the note in ${click} and address it.` : ''
        return `${head} Implement ${implement.join(', ')} (chosen at the gate, in ${click}).${note} Then re-verify and publish the next gate round.`
      }
      return `Planner: Request changes on plan \`${id}\`${signal.diagrams?.length ? `, with ${signal.diagrams.length} edited diagram${signal.diagrams.length === 1 ? '' : 's'} (\`planner diagrams ${id}\`)` : ''}. Read the note in ${click}, revise the spec, and publish it again.${followUps}`
    case 'approve':
      return `Planner: Approve on plan \`${id}\`${signal.change ? ` for \`${signal.change}\`` : ''}. Check that the change_sha256 in ${click} equals \`planner digest ${id}\`, then start building.`
    case 'publish':
      return `Planner: Publish on plan \`${id}\`, gate round ${signal.gate_round ?? '?'}. Check the gate round and hash in ${click} against \`planner show ${id}\` and \`planner digest ${id} --gate\`, then publish per the publish reference, writing progress to the plan's \`publish\` object.`
    case 'stop':
      return `Planner: Stop on plan \`${id}\`. Read ${click}, then ${stop}.`
    case 'abandon':
      return `Planner: Abandon on plan \`${id}\` (${click}). Stop all work on it now: no more commits, pushes or posts, and no issues but follow-ups the user chooses to file. The plan can't be written or resumed.`
    case 'merged':
      return `Planner: the change of plan \`${id}\` is merged. Read \`planner show ${id}\`. Without a \`pr\`, write the full SHA of the commit that landed on the base branch as \`merge_commit\`. With no \`targets\`, there is nothing to deploy: set it to \`checking\` and run its \`checks\`, or to \`done\` if it lists none. With \`targets\`, leave the stage: another wake follows once they have the change.${followUps}`
    case 'deployed':
      return `Planner: every target of plan \`${id}\` has the change (\`planner state ${id}\` says \`deployed\`). Read \`planner show ${id}\`, confirm the change is live, set it to \`checking\`, run its production \`checks\`, and end it as \`done\` or \`check-failed\` with each check's result and evidence; a check left \`needs-user\` keeps the plan in \`checking\` until the user confirms it.${followUps}`
    case 'parts':
      return `Planner: parts of plan \`${id}\` moved${partsText(signal.events as PartEvent[] | undefined)}. Run \`planner parts ${id}\` and act on what it says, then write the plan back (\`planner write ${id}\`) so these are not sent again.${followUps}`
    case 'update':
      return `${updateText(id, signal)}${followUps}`
    case 'followups': {
      const stopped = waiting.stopped ? ` The user clicked Stop before these choices: after the step you are on, stop at a safe point and set the plan to \`blocked\`.` : ''
      const abandoned = waiting.abandoned ? ` The plan was abandoned: do no other work on it, and record each issue with \`planner filed ${id} <follow-up id> <number> <url>\`.` : ''
      // Before a PR exists there is no round to add it in.
      const implement = signal.stage === 'review'
        ? 'Implement adds it to the spec: publish a new version for approval.'
        : "Implement adds it to the PR in a fix and review round, unless the PR is merged or closed or the plan abandoned: then leave that one, it is the user's to decide again."
      return `Planner: follow-up choices on plan \`${id}\`. Read \`planner followups ${id}\` and act on each \`file\` or \`implement\` choice whose follow-up in \`planner show ${id}\` has neither \`issue\` nor \`implemented\`: File opens the issue (or comments on \`existing\`), ${implement} Then record \`issue\` or \`implemented: true\` on it. If a run is under way, finish the step you are on first.${abandoned}${stopped}`
    }
  }
}
