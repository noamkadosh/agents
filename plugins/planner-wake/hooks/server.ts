// What the planner-wake mod asks this machine's planner, and how it reads the answer.
import type { EngineInterface } from 'claude-code'

import type { Watched } from './wake'

// A tick waits out a slow answer, and so does a tool call that claims a plan.
const ANSWER_MS = 5000

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value)

function isWatched(value: unknown): value is Watched {
  if (!isRecord(value)) return false
  const { plan, signal, abandoned, approval_at, choices } = value
  return (
    (plan === null || isRecord(plan)) &&
    (signal === null || (isRecord(signal) && Number.isSafeInteger(signal.seq) && typeof signal.kind === 'string')) &&
    typeof abandoned === 'boolean' &&
    (approval_at === null || typeof approval_at === 'string') &&
    Array.isArray(choices)
  )
}

// A plan left out is unknown: nothing may be concluded about it. `dropped` gets why, for each
// entry that was in the answer. Throws on an answer that is none.
export function parseStates(text: string, dropped?: Map<string, string>): Record<string, Watched> {
  const { plans } = JSON.parse(text) ?? {}
  if (!isRecord(plans)) throw new Error('not an answer from the planner')
  const states: Record<string, Watched> = {}
  for (const [id, value] of Object.entries(plans)) {
    if (isWatched(value)) states[id] = value
    else dropped?.set(id, isRecord(value) && typeof value.unreadable === 'string' ? value.unreadable : 'the answer has the wrong shape')
  }
  return states
}

// A request to this machine's planner, on the port `planner` itself would use.
export async function call($: EngineInterface, path: string, method = 'GET') {
  const url = `http://127.0.0.1:${(await $.env.get('PLANNER_PORT')) ?? '4791'}`
  const response = await $.http.fetch(`${url}/api/agent${path}`, { method, timeoutMs: ANSWER_MS })
  if (!(Number(response.headers['x-planner-api']) >= 1)) throw new Error(`the planner at ${url} is older than this plugin: restart it with \`systemctl --user restart planner\``)
  if (!response.ok) throw new Error(`the planner at ${url} answered ${response.status}`)
  return response.text
}

// The engine refuses every call once the mod is unloaded, the log included.
async function say($: EngineInterface, text: string) {
  try {
    await $.ui.log(`planner-wake: ${text}`)
  } catch {}
}

// What has been logged: the outage, and per plan each reason it couldn't be read since it last was.
export type Logged = { logged: boolean; plans: Map<string, Set<string>> }

// Where the plans stand, in one request. One that is missing is unknown, all of them when the
// server gives no usable answer; `outage` keeps either from being logged every tick.
export async function watch($: EngineInterface, ids: string[], outage: Logged): Promise<Record<string, Watched>> {
  if (ids.length === 0) return {}
  const dropped = new Map<string, string>()
  let states: Record<string, Watched>
  try {
    states = parseStates(await call($, `/wake?${ids.map(id => `plan=${encodeURIComponent(id)}`).join('&')}`), dropped)
  } catch (error) {
    const first = !outage.logged
    outage.logged = true
    if (first) await say($, `clicks wait until the planner answers: ${error}`)
    return {}
  }
  outage.logged = false
  for (const id of Object.keys(states)) outage.plans.delete(id)
  for (const [id, reason] of dropped) {
    const reasons = outage.plans.get(id) ?? new Set<string>()
    if (reasons.has(reason)) continue
    outage.plans.set(id, reasons.add(reason))
    await say($, `clicks on ${id} wait until the planner can read it: ${reason}`)
  }
  return states
}
