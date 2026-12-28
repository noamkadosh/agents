import type { EngineInterface, Register } from 'claude-code'

import { compactFirst } from './compact.ts'
import { call, watch, type Logged } from './server.ts'
import {
  claimedPlan,
  compactNote,
  halts,
  movedOn,
  parseSignal,
  phaseOf,
  printedPlans,
  reviewText,
  wakeText,
  type Plan,
  type Watched,
} from './wake'

const POLL_MS = 2000
const RETRY_CAP_MS = 5 * 60_000
// Follow-up choices are clicked one after another: one message once they pause.
const FOLLOWUP_QUIET_MS = 20_000
// The planner takes a session for closed after 90 seconds without one.
const BEAT_MS = 30_000

// The click last submitted for a claim; `due` is unset while its prompt is queued.
type Sent = { seq: number; tries: number; due?: number; compacting?: boolean }

// The step that continues a run after its build, stored on the claim so it outlives the
// process. `run` is the approval's time, `since` the last click answered when the build ended.
type Review = { run: string; since: number; compacted?: boolean }

// `seq` is unset and `unread` holds the claim's time while the server has not been read for it;
// `checkBuild` while it could not say whether a build ended.
type Claim = { seq?: number; phase?: string; review?: Review; unread?: string; checkBuild?: boolean }

type ReviewSent = { run: string; tries: number; due?: number; busy?: 'compacting' | 'queued' }

const backoff = (tries: number) => Math.min(POLL_MS * 2 ** (tries - 1), RETRY_CAP_MS)

const seqOf = (state: Watched) => state.signal?.seq ?? 0
const phaseIn = (plan: Plan | null) => phaseOf(plan?.stage, plan?.gate?.round)

// The last click on a plan any session has answered, stored under the plan's id alone. A
// claim can't tell: its session may have closed before seeing the click.
async function answered($: EngineInterface, id: string) {
  return Number((await $.store.get(id)) ?? 0)
}

// Re-reads the claim: a tool call may have recorded a new phase since it was last read.
async function markSeen($: EngineInterface, key: string, id: string, seen: number) {
  const claim = (await $.store.get(key)) as Claim | undefined
  await $.store.set(key, { ...claim, seq: seen })
  await $.store.set(id, Math.max(await answered($, id), seen))
}

// Records what the server says of a plan this session just claimed. A claim already holding a
// count keeps it: a click made while the command ran is still unseen.
async function claim($: EngineInterface, key: string, id: string, state: Watched) {
  const { unread, ...stored } = ((await $.store.get(key)) as Claim | undefined) ?? {}
  const now = seqOf(state)
  // Read late, a click made since the claim is still this session's.
  const since = unread !== undefined && Date.parse(state.signal?.at ?? '') > Date.parse(unread)
  await $.store.set(key, { ...stored, seq: stored.seq ?? (since ? now - 1 : now), phase: phaseIn(state.plan) })
  // Only a plan recreated under the same id has fewer clicks than were answered.
  if ((await answered($, id)) > now) await $.store.set(id, now)
}

async function setReview($: EngineInterface, key: string, review: Review | undefined) {
  const stored = (await $.store.get(key)) as Claim | undefined
  if (!stored) return
  const { review: _, ...claim } = stored
  await $.store.set(key, review ? { ...claim, review } : claim)
}

// A run coming back from `blocked` ends a build only if it was blocked while building.
function canEndBuild(plan: Plan | null) {
  if (plan?.stage === 'blocked') return plan.blocked?.from === 'building'
  return plan?.stage !== 'reviewing'
}

// The plans whose build this call may end: those it names or this session claims (the command
// may hold the id in a variable) that aren't under review yet. One command can write `building`
// and `reviewing`, so the stage before it need not be `building`. One that can't be read may be:
// `buildEnded` acts once per run. None for a `claude -p` child, which must not be compacted.
async function unreviewed($: EngineInterface, call: { tool: string; command?: unknown }, outage: Logged) {
  const named = claimedPlan(call)
  const writes = call.tool === 'Bash' && /(?:^|[\s;&|(])planner\s+write\s/.test(String(call.command))
  if (!writes || (await $.env.get('CLAUDE_CODE_CHILD_SESSION'))) return []
  const prefix = await claimPrefix($)
  const claimed = (await $.store.keys()).filter(key => key.startsWith(prefix)).map(key => key.slice(prefix.length))
  const ids = [...new Set([...(named ? [named] : []), ...claimed])]
  const states = await watch($, ids, outage)
  return ids.filter(id => !states[id] || canEndBuild(states[id].plan))
}

// Once per run: a fix round or a second build under one approval finds the run recorded.
async function buildEnded($: EngineInterface, key: string, id: string, state: Watched) {
  const run = state.approval_at ?? ''
  if ((await $.store.get(`review:${id}`)) === run) return
  const since = Math.max(((await $.store.get(key)) as Claim).seq ?? 0, await answered($, id))
  await setReview($, key, { run, since })
  await $.store.set(`review:${id}`, run)
}

// What a claim made during an outage still lacks, at the first good read.
async function catchUp($: EngineInterface, key: string, id: string, state: Watched) {
  if (((await $.store.get(key)) as Claim | undefined)?.unread !== undefined) await claim($, key, id, state)
  const stored = (await $.store.get(key)) as Claim | undefined
  if (!stored?.checkBuild) return
  const { checkBuild: _, ...rest } = stored
  await $.store.set(key, rest)
  if (state.plan?.stage === 'reviewing') await buildEnded($, key, id, state)
}

// Claims live in `$.store`, one key per session and plan holding the plan's phase and
// the last signal seq this session has seen: a session outlives its process, and a click made while the
// app was down must still wake it on resume. Keyed by session so a fork claims nothing:
// by the desktop app's id where there is one, since its clear restarts the process under
// a new session id. A `claude -p` child inherits that id and must not take its clicks.
async function claimPrefix($: EngineInterface) {
  const host = (await $.env.get('CLAUDE_CODE_CHILD_SESSION')) ? undefined : await $.env.get('CLAUDE_CODE_HOST_SESSION_ID')
  return `${host || (await $.session.id())}/`
}

// `/clear` in a terminal keeps the process but changes the session id, with no
// `session.start`, and `session.end` still sees the old one. So the claims move on the
// first use under the new id.
async function carryOver($: EngineInterface, from: string) {
  const prefix = await claimPrefix($)
  if (prefix === `${from}/`) return false
  for (const key of await $.store.keys()) {
    if (!key.startsWith(`${from}/`)) continue
    const seen = await $.store.get(key)
    const moved = prefix + key.slice(from.length + 1)
    if (seen !== undefined && (await $.store.get(moved)) === undefined) await $.store.set(moved, seen)
    await $.store.delete(key)
  }
  return true
}

// Whether another session has claimed this phase of the plan, so its clicks go there.
async function heldElsewhere($: EngineInterface, own: string, id: string, phase: string) {
  for (const key of await $.store.keys()) {
    if (key === own || !key.endsWith(`/${id}`)) continue
    if (((await $.store.get(key)) as Claim | undefined)?.phase === phase) return true
  }
  return false
}

// The seq of the last Stop seen on a plan, stored apart from the claims: a follow-up click can
// replace its signal before the next step.
async function noteStop($: EngineInterface, id: string, seq: number) {
  if (seq <= (await answered($, id))) return
  if ((await $.store.get(`stop:${id}`)) !== seq) await $.store.set(`stop:${id}`, seq)
}

// The remembered Stop if it came after click `since`. One past the signal's seq belongs to an
// earlier plan of the same id.
async function stopAfter($: EngineInterface, id: string, state: Watched, since: number) {
  const stop = Number((await $.store.get(`stop:${id}`)) ?? 0)
  return stop > since && stop <= seqOf(state)
}

// Whether the run was abandoned, or told to end after click `since`.
async function ended($: EngineInterface, id: string, state: Watched, since: number) {
  if (state.abandoned) return true
  if (await stopAfter($, id, state, since)) return true
  return halts(state.signal, since)
}

// Whether an Approve still stands once the compaction it waited for is over: a later click
// other than a follow-up choice takes its place, and goes out on the next poll.
async function approvalStands($: EngineInterface, id: string, state: Watched, seq: number) {
  if (await ended($, id, state, seq)) return false
  const newer = parseSignal(state.signal)
  return !newer || newer.seq <= seq || newer.kind === 'followups'
}

// For a chain nothing awaits. The engine refuses every call once the mod is unloaded, the log
// included, and a rejection left unhandled then is reported against the mod.
function detach($: EngineInterface, chain: Promise<unknown>) {
  void chain.catch(async reason => {
    try {
      await $.ui.log(`planner-wake: ${reason}`)
    } catch {}
  })
}

// Compacts and then, on a later poll, sends: each step re-checks that the plan is still
// under review and no Stop or Abandon came in.
async function continueReview($: EngineInterface, state: Watched, key: string, id: string, reviews: Map<string, ReviewSent>, inTurn: boolean) {
  const pending = ((await $.store.get(key)) as Claim | undefined)?.review
  if (!pending || inTurn) return
  const last = reviews.get(key)
  const again = last?.run === pending.run ? last : undefined
  if (again && (again.busy || (again.due !== undefined && (await $.clock.now()) < again.due))) return
  const change = state.plan?.change
  if (state.plan?.stage !== 'reviewing' || (await ended($, id, state, pending.since))) return setReview($, key, undefined)
  const entry: ReviewSent = { run: pending.run, tries: again?.tries ?? 0, busy: pending.compacted ? 'queued' : 'compacting' }
  reviews.set(key, entry)
  if (!pending.compacted) {
    // Recorded first: a reload or a kill from here on sends without compacting again.
    await setReview($, key, { ...pending, compacted: true })
    void compactFirst($, compactNote(id, change, state.plan?.parent?.part)).then(() => {
      entry.busy = undefined
    })
    return
  }
  entry.tries += 1
  const retry = async () => {
    entry.due = (await $.clock.now()) + backoff(entry.tries)
    entry.busy = undefined
  }
  detach(
    $,
    $.prompt.submit({ text: reviewText(id, change) }).then(async entered => {
      if (entered.drop !== undefined) return retry()
      reviews.delete(key)
      await setReview($, key, undefined)
    }, retry),
  )
}

// A sign that the session which will run the production check is up, for the page to say
// when it isn't. Only while a `ready` plan can still wake it.
async function beat($: EngineInterface, key: string, id: string, state: Watched, beats: Map<string, number>) {
  if (((await $.store.get(key)) as Claim | undefined)?.phase !== 'building') return
  const now = await $.clock.now()
  if (now - (beats.get(key) ?? -BEAT_MS) < BEAT_MS) return
  if (state.plan?.stage !== 'ready') return
  beats.set(key, now)
  // Not awaited: a sign that can't be given must not hold back this poll's wakes.
  detach($, call($, `/plans/${id}/session`, 'POST'))
}

async function poll($: EngineInterface, sent: Map<string, Sent>, reviews: Map<string, ReviewSent>, beats: Map<string, number>, outage: Logged, inTurn: () => boolean) {
  const prefix = await claimPrefix($)
  const keys = (await $.store.keys()).filter(key => key.startsWith(prefix))
  const states = await watch($, keys.map(key => key.slice(prefix.length)), outage)
  for (const key of keys) {
    const id = key.slice(prefix.length)
    const state = states[id]
    if (!state) continue
    await catchUp($, key, id, state)
    await beat($, key, id, state, beats)
    const signal = parseSignal(state.signal)
    if (signal?.kind === 'stop') await noteStop($, id, signal.seq)
    await continueReview($, state, key, id, reviews, inTurn())
    // A click waits out this compaction too, so a Stop can't be overtaken by what follows it.
    if (reviews.get(key)?.busy === 'compacting') continue
    const claim = (await $.store.get(key)) as Claim | undefined
    if (!signal || claim?.seq === undefined || signal.seq <= Math.max(claim.seq, await answered($, id))) continue
    // A phase nobody claimed still wakes: a plan written by a script moves on unnoticed.
    // Not stored as seen when skipped: this claim may yet move to the click's phase.
    const clicked = phaseOf(signal.stage, signal.gate_round)
    if (clicked && claim.phase && clicked !== claim.phase && (await heldElsewhere($, key, id, clicked))) continue
    const last = sent.get(key)
    // A newer click waits too, so it can't overtake the message this compaction precedes.
    if (last && (last.compacting || signal.seq < last.seq)) continue
    const again = last?.seq === signal.seq ? last : undefined
    if (again && (again.due === undefined || (await $.clock.now()) < again.due)) continue
    if (movedOn(signal, state.plan)) {
      await markSeen($, key, id, signal.seq)
      continue
    }
    // Once per click: a retry only sends the message again.
    const compacting = signal.kind === 'approve' && !again
    // Compacting is refused while a turn runs, and the message would wait for its end anyway.
    if (compacting && inTurn()) continue
    // Held, not queued, so the choices made meanwhile share one message.
    if (signal.kind === 'followups' && (inTurn() || (await $.clock.now()) - Date.parse(signal.at ?? '') < FOLLOWUP_QUIET_MS)) continue
    // Read before the submit, which must not wait on anything once it has started.
    // Only what this kind's message uses: each wait here delays the send.
    const stopped = signal.kind === 'followups' && (await stopAfter($, id, state, Math.max(claim.seq, await answered($, id))))
    // A File or Implement choice the session hasn't acted on. Past the merge only File still holds.
    const followUps = ['changes', 'merged', 'deployed', 'parts', 'update'].includes(signal.kind) && state.choices.some(choice => choice === 'file' || signal.kind === 'changes')
    const text = wakeText(id, signal, { followUps, stopped, abandoned: state.abandoned })
    const entry: Sent = { seq: signal.seq, tries: (again?.tries ?? 0) + 1, compacting }
    sent.set(key, entry)
    // A refusal can come from a usage limit lasting hours: never give up, but slow down.
    const retry = async () => {
      if (sent.get(key) === entry) entry.due = (await $.clock.now()) + backoff(entry.tries)
    }
    // Queued as a turn of its own, and resolves only when that turn starts. A kill loses
    // the queue, so the click is stored as seen then; `sent` holds it back until then.
    const submit = () =>
      $.prompt.submit({ text }).then(
        async entered => {
          if (entered.drop === undefined) await markSeen($, key, id, signal.seq)
          else await retry()
        },
        retry,
      )
    const afterCompacting = async () => {
      let now = (await watch($, [id], outage))[id]
      // Unknown is no answer: the message stays held, and the newer clicks behind it.
      while (!now) {
        await $.clock.sleep(POLL_MS)
        now = (await watch($, [id], outage))[id]
      }
      entry.compacting = false
      if (await approvalStands($, id, now, signal.seq)) await submit()
    }
    detach($, compacting ? compactFirst($, compactNote(id, signal.change, state.plan?.parent?.part)).then(afterCompacting) : submit())
  }
}

export const register: Register = on => {
  let tick: { cancel: () => void } | undefined
  let cleared: string | undefined
  const sent = new Map<string, Sent>()
  const reviews = new Map<string, ReviewSent>()
  const beats = new Map<string, number>()
  const outage: Logged = { logged: false, plans: new Map() }
  let inTurn = false
  let polling = false

  on('session.start', async ($, e, next) => {
    tick?.cancel()
    tick = $.clock.every(POLL_MS, async () => {
      // A slow answer must not stack a second poll on the first.
      if (polling) return
      polling = true
      try {
        if (cleared && (await carryOver($, cleared))) cleared = undefined
        await poll($, sent, reviews, beats, outage, () => inTurn)
      } catch {
      } finally {
        polling = false
      }
    })
    return next(e)
  })

  on('session.end', async ($, e, next) => {
    cleared = e.reason === 'clear' ? (cleared ?? e.sessionId) : undefined
    return next(e)
  })

  on('turn.start', async ($, e, next) => {
    if (e.agentId === undefined) inTurn = true
    return next(e)
  })

  on('turn.complete', async ($, e, next) => {
    if (e.agentId === undefined) inTurn = false
    return next(e)
  })

  // Claim a plan when this session writes or opens it; clicks made before the
  // claim are not this session's to answer. Doing so again only moves the phase: a click
  // made while the command ran is still unseen.
  on('tool.call', async ($, e, next) => {
    const call = e as { tool: string; command?: unknown }
    const wasUnreviewed = await unreviewed($, call, outage)
    const result = await next(e)
    if ('deny' in result && result.deny) return result
    // A failed command has no stdout record; what it printed is in the error text.
    const stdout = result.isError ? result.text : (result.result as { stdout?: unknown } | undefined)?.stdout
    if (cleared && (await carryOver($, cleared))) cleared = undefined
    const named = [claimedPlan(call), ...printedPlans(call, stdout)].filter(id => id !== undefined)
    const states = await watch($, [...new Set([...named, ...wasUnreviewed])], outage)
    const built = wasUnreviewed.filter(id => states[id]?.plan?.stage === 'reviewing')
    const prefix = await claimPrefix($)
    for (const id of new Set([...named, ...built])) {
      const key = prefix + id
      const state = states[id]
      if (state) await claim($, key, id, state)
      else {
        const stored = (await $.store.get(key)) as Claim | undefined
        await $.store.set(key, { ...stored, unread: stored?.unread ?? new Date(await $.clock.now()).toISOString() })
      }
      if (state && built.includes(id)) await buildEnded($, key, id, state)
    }
    // Asked again by the poll, once the server says where these stand.
    for (const id of wasUnreviewed) {
      if (states[id]) continue
      const stored = (await $.store.get(prefix + id)) as Claim | undefined
      if (stored) await $.store.set(prefix + id, { ...stored, checkBuild: true })
    }
    return result
  }).catch(async ($, e, next) => next(e))
}
