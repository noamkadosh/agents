import { expect, mock, test, type TestBody } from 'claude-code/testing'

const dir = '/home/u/.local/state/planner/add-invites'

type On = Parameters<TestBody>[1]

// The planner server, answering from what `files` holds. `mode` plays the ways it can fail.
function mockPlanner(on: On, files: Record<string, string>, clock: { now: () => number }) {
  const server: {
    mode: 'up' | 'down' | 'slow' | 'older' | 'refusing' | 'not-json' | 'wrong-shape'
    asked: string[]
    beats: { id: string; at: number }[]
    unreadable: Set<string>
    failBeats: number
    held: Promise<void> | undefined
  } = { mode: 'up', asked: [], beats: [], unreadable: new Set(), failBeats: 0, held: undefined }
  const parsed = (path: string) => (path in files ? JSON.parse(files[path] ?? '') : null)
  const state = (id: string) => {
    if (server.unreadable.has(id)) return { unreadable: 'half written' }
    const own = dir.replace('add-invites', id)
    const plan = parsed(`${own}/plan.json`)
    const open = ((plan?.followups ?? []) as { id: string; issue?: unknown; implemented?: unknown }[]).filter(f => !f.issue && !f.implemented)
    return {
      plan,
      signal: parsed(`${own}/signal.json`),
      abandoned: `${own}/abandoned.json` in files,
      approval_at: parsed(`${own}/approval.json`)?.at ?? null,
      choices: open.map(f => parsed(`${own}/followups/${f.id}.json`)?.choice).filter(c => c === 'file' || c === 'implement'),
    }
  }
  const answer = (status: number, text: string, headers: Record<string, string> = { 'x-planner-api': '1' }) => ({ value: { status, ok: status < 300, headers, text } })
  on('http.fetch', async (_, e) => {
    const { pathname, searchParams, host } = new URL(e.url)
    server.asked.push(`${e.init?.method ?? 'GET'} ${host}${pathname}`)
    if (server.mode === 'slow') await server.held
    if (server.mode === 'down') throw new Error('connect ECONNREFUSED')
    const beat = /^\/api\/agent\/plans\/([^/]+)\/session$/.exec(pathname)
    const body = beat ? {} : { plans: Object.fromEntries(searchParams.getAll('plan').map(id => [id, state(id)])) }
    if (server.mode === 'older') return answer(404, '{"error":"not found"}', {})
    if (server.mode === 'refusing') return answer(500, '{"error":"disk full"}')
    if (server.mode === 'not-json') return answer(200, '<html>gateway</html>')
    if (server.mode === 'wrong-shape') return answer(200, JSON.stringify({ plans: Object.fromEntries(searchParams.getAll('plan').map(id => [id, { signal: { seq: '9' } }])) }))
    if (beat && server.failBeats-- > 0) return answer(500, '{"error":"disk full"}')
    if (beat) server.beats.push({ id: beat[1] ?? '', at: clock.now() })
    return answer(200, JSON.stringify(body))
  })
  return server
}

function world(on: On, stored: Record<string, unknown> = {}, env: Record<string, string> = {}) {
  const clock = mock.clock(on)
  // Not `mock.store`: the tests read back what the mod stored.
  const store = new Map(Object.entries(stored))
  on('store.get', (_, e) => ({ value: store.get(e.key) }))
  on('store.keys', () => ({ value: [...store.keys()] }))
  on('store.set', (_, e) => {
    store.set(e.key, e.value)
    return { value: undefined }
  })
  on('store.delete', (_, e) => {
    store.delete(e.key)
    return { value: undefined }
  })
  const session = { id: 'session-a' }
  on('session.id', () => ({ value: session.id }))
  on('session.end', (_, e) => ({ sessionId: e.sessionId }))
  mock.env(on, { HOME: '/home/u', ...env })
  const files: Record<string, string> = {}
  const prompts: string[] = []
  const server = mockPlanner(on, files, clock)
  const submit: { held?: Promise<void>; drop?: string; reject?: boolean } = {}
  on('prompt.submit', async (_, e) => {
    prompts.push(e.text)
    await submit.held
    if (submit.reject) throw new Error('rejected')
    return submit.drop ? { drop: submit.drop } : { text: e.text }
  })
  // `sent` is how many prompts had gone out when each compact was asked for.
  const compacts: { instructions?: string; sent: number }[] = []
  const compact: { held?: Promise<void>; skip?: string; reject?: boolean } = {}
  on('session.compact', async (_, e) => {
    compacts.push({ instructions: e.instructions, sent: prompts.length })
    await compact.held
    if (compact.reject) throw new Error('a turn is running')
    return compact.skip ? { skip: compact.skip } : { messages: [{ role: 'user', text: 'summary', toolUses: [] }] }
  })
  const commands: string[] = []
  on('command.run', (_, e) => {
    commands.push(e.command)
    return {}
  })
  on('turn.start', (_, e) => ({ turnId: e.turnId }))
  on('turn.complete', (_, e) => ({ text: e.answer }))
  const logs: string[] = []
  on('ui.log', (_, e) => {
    logs.push(e.text)
    return { value: undefined }
  })
  on('session.start', (_, e) => ({ cwd: e.cwd }))
  // `run` is what the command changes on the server.
  const output: { stdout: string; error: string; run?: () => void } = { stdout: '', error: '' }
  on('tool.call', () => {
    output.run?.()
    return output.error
      ? { result: `Error: ${output.error}`, text: output.error, isError: true }
      : { result: { stdout: output.stdout, stderr: '', interrupted: false } }
  })
  const click = (seq: number, kind: string, round = 1) => {
    files[`${dir}/signal.json`] = JSON.stringify({ seq, kind, round })
  }
  return { clock, prompts, click, output, session, store, files, submit, compact, compacts, commands, logs, server }
}

test('a click on a plan this session wrote wakes it once, and older clicks never do', async ($, on) => {
  const { clock, prompts, click } = world(on)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })

  click(1, 'ready')
  await $.tool.call({ tool: 'Bash', command: 'planner write add-invites < /tmp/plan.json' })
  await clock.advance(2000)
  expect(prompts.length).toBe(0)

  click(2, 'ready', 2)
  await clock.advance(2000)
  expect(prompts.length).toBe(1)
  expect(prompts[0]?.includes('round 2')).toBe(true)

  await clock.advance(4000)
  expect(prompts.length).toBe(1)

  click(3, 'approve')
  await clock.advance(2000)
  expect(prompts.length).toBe(2)
  expect(prompts[1]?.includes('Approve')).toBe(true)
})

test('opening a plan with planner url claims it too', async ($, on) => {
  const { clock, prompts, click } = world(on)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await $.tool.call({ tool: 'Bash', command: 'planner url add-invites' })
  click(1, 'changes')
  await clock.advance(2000)
  expect(prompts.length).toBe(1)
})

test('a plan this session never claimed never wakes it', async ($, on) => {
  const { clock, prompts, click } = world(on)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await $.tool.call({ tool: 'Bash', command: 'ls' })
  click(1, 'ready')
  await clock.advance(6000)
  expect(prompts.length).toBe(0)
})

test('a plan written through a shell variable is claimed from what planner printed', async ($, on) => {
  const { clock, prompts, click, output } = world(on)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  output.stdout = 'add-invites: written\n'
  await $.tool.call({ tool: 'Bash', command: 'id=add-invites; planner write $id < /tmp/plan.json' })
  click(1, 'approve')
  await clock.advance(2000)
  expect(prompts.length).toBe(1)
})

test('a plan printed by a command that then failed is claimed too', async ($, on) => {
  const { clock, prompts, click, output } = world(on)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  output.error = 'Exit code 1\nadd-invites: written\nno such file'
  await $.tool.call({ tool: 'Bash', command: 'planner write $id < /tmp/plan.json && cat missing' })
  click(1, 'approve')
  await clock.advance(2000)
  expect(prompts.length).toBe(1)
})

test('a click made while the session was down wakes it when it resumes', async ($, on) => {
  const { clock, prompts, click } = world(on, { 'session-a/add-invites': { seq: 1 }, 'session-b/other-plan': { seq: 0 } })
  click(2, 'publish')
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await clock.advance(2000)
  expect(prompts.length).toBe(1)
  expect(prompts[0]?.includes('Publish')).toBe(true)
  await clock.advance(4000)
  expect(prompts.length).toBe(1)
})

test("another session's stored claim never wakes this one", async ($, on) => {
  const { clock, prompts, click } = world(on, { 'session-b/add-invites': { seq: 0 } })
  click(1, 'approve')
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await clock.advance(4000)
  expect(prompts.length).toBe(0)
})

test('a clear that changes the session id in the same process carries the claims over', async ($, on) => {
  const { clock, prompts, click, session, store } = world(on, { 'session-a/add-invites': { seq: 1 } })
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await $.session.end({ reason: 'clear', sessionId: 'session-a', resume: { id: 'session-a' } })
  session.id = 'session-c'
  click(2, 'stop')
  await clock.advance(4000)
  expect(prompts.length).toBe(1)
  expect([...store.keys()].filter(key => key.includes('/')).join()).toBe('session-c/add-invites')
})

test('a restart under a new session id keeps the claims of the same host session', async ($, on) => {
  const { clock, prompts, click, session } = world(on, { 'local_x/add-invites': { seq: 1 } }, { CLAUDE_CODE_HOST_SESSION_ID: 'local_x' })
  session.id = 'session-new'
  click(2, 'stop')
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await clock.advance(4000)
  expect(prompts.length).toBe(1)
})

test('resuming another session in the same process carries nothing', async ($, on) => {
  const { clock, prompts, click, session } = world(on, { 'session-a/add-invites': { seq: 1 } })
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await $.session.end({ reason: 'resume', sessionId: 'session-a', resume: { id: 'session-a' } })
  session.id = 'session-c'
  click(2, 'stop')
  await clock.advance(4000)
  expect(prompts.length).toBe(0)
})

test("a child claude process never answers its parent's claims", async ($, on) => {
  const env = { CLAUDE_CODE_HOST_SESSION_ID: 'local_x', CLAUDE_CODE_CHILD_SESSION: '1' }
  const { clock, prompts, click } = world(on, { 'local_x/add-invites': { seq: 1 } }, env)
  click(2, 'stop')
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await clock.advance(4000)
  expect(prompts.length).toBe(0)
})

test('a click the plan has moved past does not wake it, a click at its current stage does', async ($, on) => {
  const { clock, prompts, files, store } = world(on, { 'session-a/add-invites': { seq: 1 } })
  files[`${dir}/signal.json`] = JSON.stringify({ seq: 2, kind: 'publish', stage: 'gate', round: 1, gate_round: 1 })
  files[`${dir}/plan.json`] = JSON.stringify({ stage: 'publishing', round: 1, gate: { round: 1 } })
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await clock.advance(4000)
  expect(prompts.length).toBe(0)
  expect(store.get('session-a/add-invites')).toEqual({ seq: 2 })

  files[`${dir}/signal.json`] = JSON.stringify({ seq: 3, kind: 'publish', stage: 'gate', round: 1, gate_round: 2 })
  files[`${dir}/plan.json`] = JSON.stringify({ stage: 'gate', round: 1, gate: { round: 2 } })
  await clock.advance(4000)
  expect(prompts.length).toBe(1)
})

test('a click is stored as seen only once its prompt starts, and is submitted once', async ($, on) => {
  const { clock, prompts, click, store, submit } = world(on, { 'session-a/add-invites': { seq: 1 } })
  let start = () => {}
  submit.held = new Promise<void>(resolve => {
    start = resolve
  })
  click(2, 'stop')
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await clock.advance(6000)
  expect(prompts.length).toBe(1)
  expect(store.get('session-a/add-invites')).toEqual({ seq: 1 })

  start()
  await clock.advance(4000)
  expect(store.get('session-a/add-invites')).toEqual({ seq: 2 })
  expect(prompts.length).toBe(1)
})

test('a dropped prompt is submitted again', async ($, on) => {
  const { clock, prompts, click, store, submit } = world(on, { 'session-a/add-invites': { seq: 1 } })
  submit.drop = 'held back'
  click(2, 'stop')
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await clock.advance(2000)
  expect(prompts.length).toBe(1)
  expect(store.get('session-a/add-invites')).toEqual({ seq: 1 })

  submit.drop = undefined
  await clock.advance(2000)
  expect(prompts.length).toBe(2)
  expect(store.get('session-a/add-invites')).toEqual({ seq: 2 })
  await clock.advance(4000)
  expect(prompts.length).toBe(2)
})

test('a prompt that keeps being dropped is retried ever more slowly, and stays unseen', async ($, on) => {
  const { clock, prompts, click, store, submit } = world(on, { 'session-a/add-invites': { seq: 1 } })
  submit.drop = 'usage limit'
  click(2, 'stop')
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await clock.advance(60_000)
  expect(prompts.length).toBe(5)
  expect(store.get('session-a/add-invites')).toEqual({ seq: 1 })

  // 20 minutes: without the 5-minute cap on the wait this would be 10.
  await clock.advance(1_140_000)
  expect(prompts.length).toBe(11)
})

test('a rejected prompt backs off too', async ($, on) => {
  const { clock, prompts, click, store, submit } = world(on, { 'session-a/add-invites': { seq: 1 } })
  submit.reject = true
  click(2, 'stop')
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await clock.advance(60_000)
  expect(prompts.length).toBe(5)
  expect(store.get('session-a/add-invites')).toEqual({ seq: 1 })
})

test('a newer click during the backoff goes out at once, with its own backoff', async ($, on) => {
  const { clock, prompts, click, submit } = world(on, { 'session-a/add-invites': { seq: 1 } })
  submit.drop = 'held back'
  click(2, 'stop')
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await clock.advance(20_000)
  expect(prompts.length).toBe(4)

  click(3, 'approve')
  await clock.advance(2000)
  expect(prompts.length).toBe(5)
  await clock.advance(2000)
  expect(prompts.length).toBe(6)
})

test('dropping an older click does not send the newer queued one twice', async ($, on) => {
  const { clock, prompts, click, submit } = world(on, { 'session-a/add-invites': { seq: 1 } })
  const hold = () => {
    let release = () => {}
    submit.held = new Promise<void>(resolve => {
      release = resolve
    })
    return () => release()
  }
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  const older = hold()
  click(2, 'stop')
  await clock.advance(2000)
  hold()
  click(3, 'approve')
  await clock.advance(2000)
  expect(prompts.length).toBe(2)

  submit.drop = 'held back'
  older()
  await clock.advance(6000)
  expect(prompts.length).toBe(2)
})

// What `planner` leaves behind: the plan, and a click made on it.
function planner(files: Record<string, string>) {
  let seq = 0
  const at = (stage: string, gateRound?: number) => ({ stage, round: 1, ...(gateRound ? { gate: { round: gateRound } } : {}) })
  const plan = (stage: string, gateRound?: number) => {
    files[`${dir}/plan.json`] = JSON.stringify(at(stage, gateRound))
  }
  const click = (kind: string, stage: string, gateRound?: number) => {
    files[`${dir}/signal.json`] = JSON.stringify({ seq: ++seq, kind, stage, round: 1, gate_round: gateRound })
  }
  return { plan, click }
}

const write = { tool: 'Bash', command: 'planner write add-invites < /tmp/plan.json' } as const

test('a session that planned stays quiet once another session holds the gate', async ($, on) => {
  const { clock, prompts, files, session } = world(on)
  const { plan, click } = planner(files)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  plan('review')
  await $.tool.call(write)
  session.id = 'session-b'
  plan('gate', 1)
  await $.tool.call(write)

  for (const kind of ['changes', 'publish']) {
    const before = prompts.length
    click(kind, 'gate', 1)
    session.id = 'session-a'
    await clock.advance(4000)
    expect(prompts.length).toBe(before)
    session.id = 'session-b'
    await clock.advance(4000)
    expect(prompts.length).toBe(before + 1)
  }

  session.id = 'session-a'
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await clock.advance(4000)
  expect(prompts.length).toBe(2)
})

test('one session that plans, builds and gates is woken at each phase', async ($, on) => {
  const { clock, prompts, files } = world(on)
  const { plan, click } = planner(files)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  const phases = [
    ['grilling', 'ready'],
    ['approved', 'stop'],
    ['gate', 'publish', 1],
  ] as const
  for (const [index, [stage, kind, gateRound]] of phases.entries()) {
    plan(stage, gateRound)
    await $.tool.call(write)
    click(kind, stage, gateRound)
    await clock.advance(4000)
    expect(prompts.length).toBe(index + 1)
  }
})

test('a new gate round wakes the session that wrote it, not the one before', async ($, on) => {
  const { clock, prompts, files, session } = world(on)
  const { plan, click } = planner(files)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  session.id = 'session-b'
  plan('gate', 1)
  await $.tool.call(write)
  session.id = 'session-c'
  plan('gate', 2)
  await $.tool.call(write)

  click('publish', 'gate', 2)
  session.id = 'session-b'
  await clock.advance(4000)
  expect(prompts.length).toBe(0)
  session.id = 'session-c'
  await clock.advance(4000)
  expect(prompts.length).toBe(1)
})

test('a click in a phase no session claimed still wakes, once', async ($, on) => {
  const { clock, prompts, files, store } = world(on)
  const { plan, click } = planner(files)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  plan('approved')
  await $.tool.call(write)

  // Published by a script, so no command names the plan or prints its id.
  plan('gate', 1)
  click('publish', 'gate', 1)
  await clock.advance(4000)
  expect(prompts.length).toBe(1)
  await $.tool.call(write)
  expect(store.get('session-a/add-invites')).toEqual({ seq: 1, phase: 'gate-1' })
  await clock.advance(4000)
  expect(prompts.length).toBe(1)
})

test("opening a plan in another session's phase ignores the clicks it answered", async ($, on) => {
  const { clock, prompts, files, session } = world(on)
  const { plan, click } = planner(files)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  plan('review')
  await $.tool.call(write)
  session.id = 'session-b'
  plan('gate', 1)
  await $.tool.call(write)
  click('changes', 'gate', 1)
  await clock.advance(4000)
  expect(prompts.length).toBe(1)

  session.id = 'session-a'
  await $.tool.call({ tool: 'Bash', command: 'planner url add-invites' })
  await clock.advance(4000)
  expect(prompts.length).toBe(1)
})

test('a click made while the command that starts a phase still runs is kept', async ($, on) => {
  const { clock, prompts, files, store, submit } = world(on)
  const { plan, click } = planner(files)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  plan('review')
  await $.tool.call(write)

  submit.drop = 'held back'
  plan('approved')
  click('stop', 'approved')
  await clock.advance(2000)
  await $.tool.call(write)
  expect(store.get('session-a/add-invites')).toEqual({ seq: 0, phase: 'building' })
  submit.drop = undefined
  await clock.advance(4000)
  expect(prompts.length).toBe(2)
  expect(store.get('session-a/add-invites')).toEqual({ seq: 1, phase: 'building' })
})

test('a click whose session closed before seeing it goes to the session that opens the plan', async ($, on) => {
  const { clock, prompts, files } = world(on, {
    'session-a/add-invites': { seq: 0, phase: 'building' },
    'session-closed/add-invites': { seq: 0, phase: 'gate-1' },
  })
  const { plan, click } = planner(files)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  plan('gate', 1)
  click('changes', 'gate', 1)
  await clock.advance(4000)
  expect(prompts.length).toBe(0)
  await $.tool.call({ tool: 'Bash', command: 'planner url add-invites' })
  await clock.advance(4000)
  expect(prompts.length).toBe(1)
})

test('an Approve made while the plan returns to review wakes the builder, though a closed session planned', async ($, on) => {
  const { clock, prompts, files } = world(on, { 'session-closed/add-invites': { seq: 0, phase: 'planning' } })
  const { plan, click } = planner(files)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  plan('approved')
  await $.tool.call(write)
  click('stop', 'approved')
  await clock.advance(2000)
  expect(prompts.length).toBe(1)

  plan('review')
  click('approve', 'review')
  await $.tool.call(write)
  await clock.advance(4000)
  expect(prompts.length).toBe(2)
})

test('a click another session answered in a phase nobody claimed does not wake a reopened one', async ($, on) => {
  const { clock, prompts, files, session } = world(on, {
    'session-a/add-invites': { seq: 0, phase: 'planning' },
    'session-b/add-invites': { seq: 0, phase: 'building' },
  })
  const { plan, click } = planner(files)
  session.id = 'session-b'
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  plan('gate', 1)
  click('changes', 'gate', 1)
  await clock.advance(4000)
  expect(prompts.length).toBe(1)

  session.id = 'session-a'
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await clock.advance(4000)
  expect(prompts.length).toBe(1)
})

test('a plan recreated under the same id starts counting again', async ($, on) => {
  const { clock, prompts, files } = world(on, { 'add-invites': 9 })
  const { plan, click } = planner(files)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  plan('grilling')
  await $.tool.call(write)
  click('ready', 'grilling')
  await clock.advance(4000)
  expect(prompts.length).toBe(1)
})

test('a phase recorded while a prompt is queued survives its start', async ($, on) => {
  const { clock, files, store, submit } = world(on)
  const { plan, click } = planner(files)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  plan('review')
  await $.tool.call(write)
  let start = () => {}
  submit.held = new Promise<void>(resolve => {
    start = resolve
  })
  click('approve', 'review')
  await clock.advance(2000)
  plan('approved')
  await $.tool.call(write)
  start()
  await clock.advance(2000)
  expect(store.get('session-a/add-invites')).toEqual({ seq: 1, phase: 'building' })
})

test('planner link never claims, spelled out or printed', async ($, on) => {
  const { output, store } = world(on)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await $.tool.call({ tool: 'Bash', command: 'planner link add-invites' })
  output.stdout = 'https://planner.example/plans/add-invites/\n'
  await $.tool.call({ tool: 'Bash', command: 'planner link $id' })
  output.stdout = 'http://127.0.0.1:4791/plans/add-invites/\n'
  await $.tool.call({ tool: 'Bash', command: 'planner link "$id"' })
  expect(store.size).toBe(0)

  output.stdout = 'add-invites: written\nhttps://planner.example/plans/other-plan/\n'
  await $.tool.call({ tool: 'Bash', command: 'planner write $id < p.json && planner link $other' })
  expect([...store.keys()].join()).toBe('session-a/add-invites')
})

test('planner url claims through a shell variable', async ($, on) => {
  const { output, store } = world(on)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  output.stdout = 'http://127.0.0.1:4791/plans/add-invites/\nhttps://planner.example/plans/other-plan/\n'
  await $.tool.call({ tool: 'Bash', command: 'planner url $id && planner link $other' })
  expect([...store.keys()].join()).toBe('session-a/add-invites')
})

test("a claim's phase survives a clear", async ($, on) => {
  const { clock, prompts, files, session, store } = world(on, {
    'session-a/add-invites': { seq: 0, phase: 'planning' },
    'session-b/add-invites': { seq: 0, phase: 'building' },
  })
  const { click } = planner(files)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await $.session.end({ reason: 'clear', sessionId: 'session-a', resume: { id: 'session-a' } })
  session.id = 'session-c'
  click('stop', 'approved')
  await clock.advance(4000)
  expect(prompts.length).toBe(0)
  expect(store.get('session-c/add-invites')).toEqual({ seq: 0, phase: 'planning' })
})

test('a click or a claim of unknown phase still wakes', async ($, on) => {
  const { clock, prompts, click, files } = world(on, { 'session-a/add-invites': { seq: 0, phase: 'planning' } })
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  click(1, 'stop')
  await clock.advance(4000)
  expect(prompts.length).toBe(1)

  // No plan.json to read, so the claim records no phase.
  await $.tool.call(write)
  files[`${dir}/signal.json`] = JSON.stringify({ seq: 2, kind: 'stop', stage: 'approved', round: 1 })
  await clock.advance(4000)
  expect(prompts.length).toBe(2)
})

const claimed = { 'session-a/add-invites': { seq: 1 } }
const start = { cwd: '/', surface: 'desktop', isInteractive: true } as const

test('an Approve compacts first, keeping the pointers, then sends the build message', async ($, on) => {
  const { clock, prompts, files, compacts } = world(on, claimed)
  files[`${dir}/signal.json`] = JSON.stringify({ seq: 2, kind: 'approve', change: '.scratch/add-invites' })
  await $.session.start(start)
  await clock.advance(6000)
  expect(compacts.length).toBe(1)
  expect(compacts[0]?.sent).toBe(0)
  for (const pointer of ['.scratch/add-invites', 'add-invites', 'planner show add-invites', '~/.local/share/feature-development/<ITEM>/handoff.md'])
    expect(compacts[0]?.instructions?.includes(pointer)).toBe(true)
  expect(prompts.length).toBe(1)
  expect(prompts[0]?.includes('start building')).toBe(true)
})

test('other clicks do not compact', async ($, on) => {
  const { clock, prompts, click, compacts } = world(on, claimed)
  await $.session.start(start)
  for (const [index, kind] of ['ready', 'changes', 'publish', 'stop'].entries()) {
    click(index + 2, kind)
    await clock.advance(2000)
  }
  expect(prompts.length).toBe(4)
  expect(compacts.length).toBe(0)
})

for (const failure of ['skip', 'reject'] as const) {
  test(`a compact that answers with ${failure} still sends the message`, async ($, on) => {
    const { clock, prompts, click, store, compact, commands, logs } = world(on, claimed)
    if (failure === 'skip') compact.skip = 'blocked by a hook'
    else compact.reject = true
    click(2, 'approve')
    await $.session.start(start)
    await clock.advance(4000)
    expect(prompts.length).toBe(1)
    expect(store.get('session-a/add-invites')).toEqual({ seq: 2 })
    expect(logs.length).toBe(1)
    expect(commands.length).toBe(0)
  })
}

test('a compact in flight is not repeated, and holds back the message and newer clicks', async ($, on) => {
  const { clock, prompts, click, store, compact, compacts } = world(on, claimed)
  let done = () => {}
  compact.held = new Promise<void>(resolve => {
    done = resolve
  })
  click(2, 'approve')
  await $.session.start(start)
  await clock.advance(6000)
  click(3, 'followups')
  await clock.advance(6000)
  expect(compacts.length).toBe(1)
  expect(prompts.length).toBe(0)
  expect(store.get('session-a/add-invites')).toEqual({ seq: 1 })

  done()
  await clock.advance(4000)
  expect(prompts.length).toBe(2)
  expect(prompts[0]?.includes('Approve')).toBe(true)
  expect(prompts[1]?.includes('follow-up')).toBe(true)
  expect(compacts.length).toBe(1)
})

test('a compact that never settles stops holding the message', async ($, on) => {
  const { clock, prompts, click, compact } = world(on, claimed)
  compact.held = new Promise<void>(() => {})
  click(2, 'approve')
  await $.session.start(start)
  await clock.advance(9 * 60_000)
  expect(prompts.length).toBe(0)
  await clock.advance(2 * 60_000)
  expect(prompts.length).toBe(1)
})

test('a dropped build message is sent again without compacting again', async ($, on) => {
  const { clock, prompts, click, submit, compacts } = world(on, claimed)
  submit.drop = 'held back'
  click(2, 'approve')
  await $.session.start(start)
  await clock.advance(2000)
  submit.drop = undefined
  await clock.advance(6000)
  expect(prompts.length).toBe(2)
  expect(compacts.length).toBe(1)
})

test('an Approve made while a turn runs is compacted once the turn ends', async ($, on) => {
  const { clock, prompts, click, compacts } = world(on, claimed)
  await $.session.start(start)
  await $.turn.start({ turnId: 't1', text: 'publish the spec' })
  click(2, 'approve')
  await clock.advance(6000)
  expect(compacts.length).toBe(0)
  expect(prompts.length).toBe(0)

  // A subagent's end is not the session's.
  await $.turn.complete({ turnId: 't2', agentId: 'agent-1', reason: 'answer', answer: '', isAborted: false, durationMs: 1 })
  await clock.advance(2000)
  expect(compacts.length).toBe(0)

  await $.turn.complete({ turnId: 't1', reason: 'answer', answer: '', isAborted: false, durationMs: 1 })
  await clock.advance(2000)
  expect(compacts.length).toBe(1)
  expect(prompts.length).toBe(1)
})

test('follow-up choices are sent once, after they pause and no turn is running', async ($, on) => {
  const { clock, prompts, files } = world(on, claimed)
  const choose = (seq: number) => {
    files[`${dir}/signal.json`] = JSON.stringify({ seq, kind: 'followups', at: new Date(clock.now()).toISOString() })
  }
  await $.session.start(start)
  choose(2)
  await clock.advance(10_000)
  choose(3)
  await clock.advance(16_000)
  expect(prompts.length).toBe(0)
  await $.turn.start({ turnId: 't1', text: 'working' })
  await clock.advance(60_000)
  expect(prompts.length).toBe(0)
  await $.turn.complete({ turnId: 't1', reason: 'answer', answer: '', isAborted: false, durationMs: 1 })
  await clock.advance(4000)
  expect(prompts.length).toBe(1)
})

// A run of `add-invites`: `to` writes the plan the way the session's `planner write` would.
function run($: Parameters<TestBody>[0], { files, output }: ReturnType<typeof world>) {
  const approve = (at: string) => {
    files[`${dir}/approval.json`] = JSON.stringify({ at, built_at: at })
  }
  const stage = (name: string) => {
    files[`${dir}/plan.json`] = JSON.stringify({ stage: name, round: 1, change: '.scratch/add-invites' })
  }
  const to = async (name: string, command: string = write.command) => {
    output.run = () => stage(name)
    await $.tool.call({ tool: 'Bash', command })
    output.run = undefined
  }
  approve('2026-01-01T00:00:00Z')
  return { approve, stage, to }
}

async function turn($: Parameters<TestBody>[0], during: () => Promise<void>) {
  await $.turn.start({ turnId: 't1', text: 'build' })
  await during()
  await $.turn.complete({ turnId: 't1', reason: 'answer', answer: '', isAborted: false, durationMs: 1 })
}

test('the build ending compacts once the turn ends, then says to continue with the review', async ($, on) => {
  const w = world(on)
  const { to } = run($, w)
  await $.session.start(start)
  await turn($, async () => {
    await to('building')
    await to('reviewing', 'planner write "$id" < /tmp/plan.json > /dev/null')
    await w.clock.advance(6000)
    expect(w.compacts.length).toBe(0)
    expect(w.prompts.length).toBe(0)
  })
  await w.clock.advance(10_000)
  expect(w.compacts.length).toBe(1)
  expect(w.compacts[0]?.sent).toBe(0)
  expect(w.prompts.length).toBe(1)
  for (const pointer of ['Continue with the review', 'add-invites', 'planner show add-invites', '.scratch/add-invites']) {
    expect(w.prompts[0]?.includes(pointer)).toBe(true)
    expect(pointer === 'Continue with the review' || w.compacts[0]?.instructions?.includes(pointer) === true).toBe(true)
  }
})

test('a fix round and a return from blocked do not compact again', async ($, on) => {
  const w = world(on)
  const { to } = run($, w)
  await $.session.start(start)
  for (const name of ['building', 'reviewing']) await to(name)
  await w.clock.advance(10_000)
  for (const name of ['fixing', 'reviewing', 'blocked', 'reviewing', 'building', 'reviewing']) await to(name)
  await w.clock.advance(10_000)
  expect(w.compacts.length).toBe(1)
  expect(w.prompts.length).toBe(1)
})

test('leaving blocked for reviewing is not the end of a build', async ($, on) => {
  const w = world(on)
  const { to } = run($, w)
  await $.session.start(start)
  await to('blocked')
  await to('reviewing')
  await w.clock.advance(10_000)
  expect(w.compacts.length).toBe(0)
  expect(w.prompts.length).toBe(0)
})

test('a new approval of the same plan compacts again', async ($, on) => {
  const w = world(on)
  const { approve, to } = run($, w)
  await $.session.start(start)
  for (const name of ['building', 'reviewing']) await to(name)
  await w.clock.advance(10_000)
  approve('2026-01-02T00:00:00Z')
  for (const name of ['building', 'reviewing']) await to(name)
  await w.clock.advance(10_000)
  expect(w.compacts.length).toBe(2)
  expect(w.prompts.length).toBe(2)
})

test('a session that did not make the write is not compacted', async ($, on) => {
  const w = world(on)
  const { stage, to } = run($, w)
  await $.session.start(start)
  await to('building')
  stage('reviewing')
  await $.tool.call({ tool: 'Bash', command: 'planner url add-invites' })
  await to('reviewing')
  await w.clock.advance(10_000)
  expect(w.compacts.length).toBe(0)
  expect(w.prompts.length).toBe(0)
})

test('a child claude process writing the plan is not compacted', async ($, on) => {
  const w = world(on, {}, { CLAUDE_CODE_CHILD_SESSION: '1' })
  const { to } = run($, w)
  await $.session.start(start)
  for (const name of ['building', 'reviewing']) await to(name)
  await w.clock.advance(10_000)
  expect(w.compacts.length).toBe(0)
  expect(w.prompts.length).toBe(0)
})

for (const failure of ['skip', 'reject'] as const) {
  test(`a review compact that answers with ${failure} still continues the run`, async ($, on) => {
    const w = world(on)
    const { to } = run($, w)
    if (failure === 'skip') w.compact.skip = 'blocked by a hook'
    else w.compact.reject = true
    await $.session.start(start)
    for (const name of ['building', 'reviewing']) await to(name)
    await w.clock.advance(10_000)
    expect(w.commands.length).toBe(0)
    expect(w.prompts.length).toBe(1)
  })
}

test('a dropped review message is sent again without compacting again', async ($, on) => {
  const w = world(on)
  const { to } = run($, w)
  w.submit.drop = 'usage limit'
  await $.session.start(start)
  for (const name of ['building', 'reviewing']) await to(name)
  await w.clock.advance(6000)
  w.submit.drop = undefined
  await w.clock.advance(60_000)
  const sent = w.prompts.length
  expect(sent > 1).toBe(true)
  // Longer than the longest retry wait and the compact's own limit.
  await w.clock.advance(900_000)
  expect(w.prompts.length).toBe(sent)
  expect(w.compacts.length).toBe(1)
})

test('a resume continues a run whose process died before the message', async ($, on) => {
  const w = world(on, { 'session-a/add-invites': { seq: 0, phase: 'building', review: { run: 'r', since: 0 } } })
  const { stage } = run($, w)
  stage('reviewing')
  await $.session.start(start)
  await w.clock.advance(10_000)
  expect(w.compacts.length).toBe(1)
  expect(w.prompts.length).toBe(1)
})

test('a resume after the compact only sends the message', async ($, on) => {
  const w = world(on, { 'session-a/add-invites': { seq: 0, phase: 'building', review: { run: 'r', since: 0, compacted: true } } })
  const { stage } = run($, w)
  stage('reviewing')
  await $.session.start(start)
  await w.clock.advance(10_000)
  expect(w.compacts.length).toBe(0)
  expect(w.prompts.length).toBe(1)
  expect(w.store.get('session-a/add-invites')).toEqual({ seq: 0, phase: 'building' })
})

test('a turn that moves the plan on from reviewing sends nothing', async ($, on) => {
  const w = world(on)
  const { to } = run($, w)
  await $.session.start(start)
  await turn($, async () => {
    for (const name of ['building', 'reviewing', 'fixing']) await to(name)
  })
  await w.clock.advance(10_000)
  await to('reviewing')
  await w.clock.advance(10_000)
  expect(w.compacts.length).toBe(0)
  expect(w.prompts.length).toBe(0)
})

for (const kind of ['stop', 'abandon']) {
  test(`a pending ${kind} means the session is not told to continue`, async ($, on) => {
    const w = world(on)
    const { to } = run($, w)
    await $.session.start(start)
    await turn($, async () => {
      await to('building')
      w.files[`${dir}/signal.json`] = JSON.stringify({ seq: 1, kind, stage: 'building', round: 1 })
      await to('reviewing')
    })
    await w.clock.advance(10_000)
    expect(w.compacts.length).toBe(0)
    expect(w.prompts.filter(text => text.includes('Continue with the review')).length).toBe(0)
  })
}

test('a Stop clicked during the review compact is delivered, and nothing says to continue', async ($, on) => {
  const w = world(on)
  const { to } = run($, w)
  let done = () => {}
  w.compact.held = new Promise<void>(resolve => {
    done = resolve
  })
  await $.session.start(start)
  for (const name of ['building', 'reviewing']) await to(name)
  await w.clock.advance(4000)
  w.files[`${dir}/signal.json`] = JSON.stringify({ seq: 1, kind: 'stop', stage: 'reviewing', round: 1 })
  await w.clock.advance(6000)
  expect(w.prompts.length).toBe(0)
  done()
  await w.clock.advance(10_000)
  expect(w.prompts.length).toBe(1)
  expect(w.prompts[0]?.includes('Stop')).toBe(true)
})

test('a Stop answered before the build ended does not hold back the review', async ($, on) => {
  const w = world(on)
  const { to } = run($, w)
  await $.session.start(start)
  await to('building')
  w.files[`${dir}/signal.json`] = JSON.stringify({ seq: 1, kind: 'stop', stage: 'building', round: 1 })
  await w.clock.advance(4000)
  await to('reviewing')
  await w.clock.advance(10_000)
  expect(w.compacts.length).toBe(1)
  expect(w.prompts.length).toBe(2)
})

test('a deployment wakes the session that built, once', async ($, on) => {
  const { clock, prompts, files } = world(on, { 'session-a/add-invites': { seq: 1, phase: 'building' } })
  files[`${dir}/plan.json`] = JSON.stringify({ stage: 'ready', round: 1 })
  files[`${dir}/signal.json`] = JSON.stringify({ seq: 2, kind: 'deployed', stage: 'ready', round: 1 })
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await clock.advance(6000)
  expect(prompts.length).toBe(1)
  expect(prompts[0]?.includes('run its production `checks`')).toBe(true)
})

test('after a deployment a waiting Implement choice is not pointed at', async ($, on) => {
  const { clock, prompts, files } = world(on, { 'session-a/add-invites': { seq: 1, phase: 'building' } })
  files[`${dir}/plan.json`] = JSON.stringify({ stage: 'ready', round: 1, followups: [{ id: 'sizes' }] })
  files[`${dir}/followups/sizes.json`] = JSON.stringify({ choice: 'implement' })
  files[`${dir}/signal.json`] = JSON.stringify({ seq: 2, kind: 'deployed', stage: 'ready', round: 1 })
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await clock.advance(6000)
  expect(prompts.length).toBe(1)
  expect(prompts[0]?.includes('planner followups')).toBe(false)
})

test('a merge wakes it too, and not once the run has moved to checking', async ($, on) => {
  const { clock, prompts, files } = world(on, { 'session-a/add-invites': { seq: 1, phase: 'building' } })
  files[`${dir}/plan.json`] = JSON.stringify({ stage: 'ready', round: 1 })
  files[`${dir}/signal.json`] = JSON.stringify({ seq: 2, kind: 'merged', stage: 'ready', round: 1 })
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await clock.advance(2000)
  expect(prompts[0]?.includes('merge_commit')).toBe(true)

  files[`${dir}/plan.json`] = JSON.stringify({ stage: 'checking', round: 1 })
  files[`${dir}/signal.json`] = JSON.stringify({ seq: 3, kind: 'deployed', stage: 'ready', round: 1 })
  await clock.advance(4000)
  expect(prompts.length).toBe(1)
})

test('the session holding a ready plan shows a sign of life every 30 seconds', async ($, on) => {
  const { clock, files, server } = world(on, { 'session-a/add-invites': { seq: 0, phase: 'building' }, 'session-a/other-plan': { seq: 0, phase: 'planning' } })
  files[`${dir}/plan.json`] = JSON.stringify({ stage: 'building', round: 1 })
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  await clock.advance(4000)
  expect(server.beats.length).toBe(0)

  files[`${dir}/plan.json`] = JSON.stringify({ stage: 'ready', round: 1 })
  await clock.advance(62_000)
  expect(server.beats.map(beat => beat.id)).toEqual(['add-invites', 'add-invites', 'add-invites'])
})

test('one command that writes building and then reviewing still compacts and continues', async ($, on) => {
  const w = world(on)
  const { stage, to } = run($, w)
  await $.session.start(start)
  stage('review')
  await $.tool.call(write)
  await to('reviewing', 'planner write add-invites < a.json && planner write add-invites < b.json')
  await w.clock.advance(10_000)
  expect(w.compacts.length).toBe(1)
  expect(w.prompts.length).toBe(1)
})

test('a run blocked while building compacts when it goes straight to reviewing', async ($, on) => {
  const w = world(on)
  const { to } = run($, w)
  await $.session.start(start)
  await to('building')
  w.files[`${dir}/plan.json`] = JSON.stringify({ stage: 'blocked', round: 1, blocked: { from: 'building' } })
  await to('reviewing')
  await w.clock.advance(10_000)
  expect(w.prompts.length).toBe(1)
})

test('an abandoned run whose signal a follow-up replaced is not told to continue', async ($, on) => {
  const w = world(on)
  const { to } = run($, w)
  await $.session.start(start)
  await turn($, async () => {
    for (const name of ['building', 'reviewing']) await to(name)
    w.files[`${dir}/abandoned.json`] = '{}'
    w.files[`${dir}/signal.json`] = JSON.stringify({ seq: 2, kind: 'followups' })
  })
  await w.clock.advance(60_000)
  expect(w.compacts.length).toBe(0)
  expect(w.prompts.filter(text => text.includes('Continue with the review')).length).toBe(0)
})

test('a Stop is remembered after a follow-up choice replaces its signal', async ($, on) => {
  const w = world(on)
  const { to } = run($, w)
  await $.session.start(start)
  await turn($, async () => {
    await to('building')
    w.files[`${dir}/signal.json`] = JSON.stringify({ seq: 1, kind: 'stop', stage: 'building', round: 1 })
    w.submit.drop = 'held back'
    await w.clock.advance(2000)
    await to('reviewing')
    w.files[`${dir}/signal.json`] = JSON.stringify({ seq: 2, kind: 'followups' })
  })
  w.submit.drop = undefined
  await w.clock.advance(60_000)
  expect(w.prompts.filter(text => text.includes('Continue with the review')).length).toBe(0)
  expect(w.prompts.at(-1)?.includes('clicked Stop')).toBe(true)
})

for (const kind of ['abandon', 'changes', 'stop']) {
  test(`${kind} during the approval compact means nothing says to start building`, async ($, on) => {
    const w = world(on, { 'session-a/add-invites': { seq: 0, phase: 'building' } })
    let done = () => {}
    w.compact.held = new Promise<void>(resolve => {
      done = resolve
    })
    w.files[`${dir}/signal.json`] = JSON.stringify({ seq: 1, kind: 'approve' })
    await $.session.start(start)
    await w.clock.advance(4000)
    w.files[`${dir}/signal.json`] = JSON.stringify({ seq: 2, kind })
    await w.clock.advance(4000)
    done()
    await w.clock.advance(10_000)
    expect(w.prompts.filter(text => text.includes('start building')).length).toBe(0)
    expect(w.prompts.length).toBe(1)
  })
}

test('the merge and deployment messages name a follow-up choice that is waiting', async ($, on) => {
  const { clock, prompts, files } = world(on, { 'session-a/add-invites': { seq: 1, phase: 'building' } })
  files[`${dir}/plan.json`] = JSON.stringify({ stage: 'ready', round: 1, followups: [{ id: 'f1' }, { id: 'f2', implemented: true }] })
  files[`${dir}/followups/f2.json`] = JSON.stringify({ choice: 'file' })
  files[`${dir}/signal.json`] = JSON.stringify({ seq: 2, kind: 'merged', stage: 'ready', round: 1 })
  await $.session.start(start)
  await clock.advance(2000)
  expect(prompts[0]?.includes('planner followups')).toBe(false)

  files[`${dir}/followups/f1.json`] = JSON.stringify({ choice: 'file' })
  files[`${dir}/signal.json`] = JSON.stringify({ seq: 3, kind: 'deployed', stage: 'ready', round: 1 })
  await clock.advance(4000)
  expect(prompts[1]?.includes('planner followups add-invites')).toBe(true)
})

test('Stop asks for blocked, except on an old-path plan in approved', async ($, on) => {
  const { clock, prompts, files } = world(on, { 'session-a/add-invites': { seq: 0, phase: 'building' } })
  await $.session.start(start)
  files[`${dir}/signal.json`] = JSON.stringify({ seq: 1, kind: 'stop', stage: 'building', round: 1 })
  await clock.advance(4000)
  files[`${dir}/signal.json`] = JSON.stringify({ seq: 2, kind: 'stop', stage: 'approved', round: 1 })
  await clock.advance(4000)
  expect(prompts[0]?.includes('`blocked`')).toBe(true)
  expect(prompts[1]?.includes('`blocked`')).toBe(false)
})

test('claiming a plan whose signal was withdrawn keeps the answered count', async ($, on) => {
  const w = world(on, { 'add-invites': 3, 'stop:add-invites': 1 })
  w.click(3, 'withdrawn')
  await $.session.start(start)
  await $.tool.call({ tool: 'Bash', command: 'planner url add-invites' })
  expect(w.store.get('add-invites')).toBe(3)

  w.files[`${dir}/signal.json`] = JSON.stringify({ seq: 4, kind: 'followups' })
  await w.clock.advance(30_000)
  expect(w.prompts.length).toBe(1)
  expect(w.prompts[0]?.includes('clicked Stop')).toBe(false)
})

test('one request a tick asks for every watched plan, on the port PLANNER_PORT names', async ($, on) => {
  const stored = { 'session-a/add-invites': { seq: 0 }, 'session-a/other-plan': { seq: 0 }, 'session-b/third-plan': { seq: 0 } }
  const { clock, server } = world(on, stored, { PLANNER_PORT: '5123' })
  await $.session.start(start)
  await clock.advance(4000)
  expect(server.asked).toEqual(['GET 127.0.0.1:5123/api/agent/wake', 'GET 127.0.0.1:5123/api/agent/wake'])
})

test('a session watching nothing asks nothing', async ($, on) => {
  const { clock, server } = world(on)
  await $.session.start(start)
  await clock.advance(10_000)
  expect(server.asked.length).toBe(0)
})

for (const mode of ['down', 'older', 'refusing', 'not-json', 'wrong-shape'] as const) {
  test(`a planner that is ${mode} says nothing, and a click made meanwhile arrives once after it`, async ($, on) => {
    const stored = { 'session-a/add-invites': { seq: 1, phase: 'building', review: { run: 'r', since: 1 } }, 'add-invites': 1, 'stop:add-invites': 0 }
    const { clock, prompts, click, store, server, compacts, logs, files } = world(on, stored)
    files[`${dir}/plan.json`] = JSON.stringify({ stage: 'reviewing', round: 1 })
    server.mode = mode
    click(2, 'ready')
    await $.session.start(start)
    await clock.advance(60_000)
    expect(prompts.length).toBe(0)
    expect(compacts.length).toBe(0)
    expect([...store.entries()]).toEqual(Object.entries(stored))
    // Said once, not every two seconds.
    expect(logs.length).toBe(1)

    server.mode = 'up'
    await clock.advance(60_000)
    expect(prompts.filter(text => text.includes('Ready')).length).toBe(1)
    expect(prompts.filter(text => text.includes('Continue with the review')).length).toBe(1)
  })
}

test('a slow planner is not asked again while it has yet to answer', async ($, on) => {
  const { clock, prompts, click, server } = world(on, claimed)
  let release = () => {}
  server.held = new Promise<void>(resolve => {
    release = resolve
  })
  server.mode = 'slow'
  click(2, 'stop')
  await $.session.start(start)
  await clock.advance(20_000)
  expect(server.asked.length).toBe(1)
  expect(prompts.length).toBe(0)

  server.mode = 'up'
  release()
  await clock.advance(10_000)
  expect(prompts.length).toBe(1)
})

test('one plan the server cannot read does not hold back the others', async ($, on) => {
  const { clock, prompts, click, server, store } = world(on, { ...claimed, 'session-a/other-plan': { seq: 0 } })
  server.unreadable.add('other-plan')
  click(2, 'stop')
  await $.session.start(start)
  await clock.advance(4000)
  expect(prompts.length).toBe(1)
  expect(store.get('session-a/other-plan')).toEqual({ seq: 0 })
})

test('a plan the server cannot read is logged once, and again only after it was readable', async ($, on) => {
  const { clock, server, logs } = world(on, claimed)
  server.unreadable.add('add-invites')
  await $.session.start(start)
  await clock.advance(20_000)
  expect(logs.length).toBe(1)
  expect(logs[0]?.includes('add-invites')).toBe(true)
  expect(logs[0]?.includes('half written')).toBe(true)

  server.mode = 'down'
  await clock.advance(10_000)
  server.mode = 'up'
  await clock.advance(10_000)
  // The outage's own line, and no second one for the plan.
  expect(logs.length).toBe(2)

  server.unreadable.clear()
  await clock.advance(4000)
  server.unreadable.add('add-invites')
  await clock.advance(20_000)
  expect(logs.length).toBe(3)
})

test('a turn that starts while the planner is slow to answer holds the compaction', async ($, on) => {
  const { clock, prompts, click, compacts, server } = world(on, claimed)
  let release = () => {}
  server.held = new Promise<void>(resolve => {
    release = resolve
  })
  server.mode = 'slow'
  click(2, 'approve')
  await $.session.start(start)
  await clock.advance(2000)
  expect(server.asked.length).toBe(1)

  await $.turn.start({ turnId: 't1', text: 'working' })
  server.mode = 'up'
  release()
  await clock.advance(1000)
  expect(compacts.length).toBe(0)
  expect(prompts.length).toBe(0)
})

test('a claim made while the planner is down counts only the clicks made before it', async ($, on) => {
  const { clock, prompts, files, server, store } = world(on, { 'add-invites': 2 })
  const signal = (seq: number, at: number) => {
    files[`${dir}/signal.json`] = JSON.stringify({ seq, kind: 'stop', at: new Date(at).toISOString() })
  }
  await $.session.start(start)
  await clock.advance(10_000)
  signal(3, clock.now() - 5000)
  server.mode = 'down'
  await $.tool.call({ tool: 'Bash', command: 'planner url add-invites' })
  // Not 0 clicks, and nothing forgotten about the ones answered.
  expect((store.get('session-a/add-invites') as { seq?: number }).seq).toBe(undefined)
  expect(store.get('add-invites')).toBe(2)
  server.mode = 'up'
  await clock.advance(10_000)
  expect(prompts.length).toBe(0)
  expect(store.get('session-a/add-invites')).toEqual({ seq: 3 })

  server.mode = 'down'
  await $.tool.call({ tool: 'Bash', command: 'planner url other-plan' })
  files[`${dir.replace('add-invites', 'other-plan')}/signal.json`] = JSON.stringify({ seq: 4, kind: 'stop', at: new Date(clock.now() + 1000).toISOString() })
  server.mode = 'up'
  await clock.advance(10_000)
  expect(prompts.length).toBe(1)
  expect(prompts[0]?.includes('other-plan')).toBe(true)
})

test('a claim made while the planner is down records its phase once it answers', async ($, on) => {
  const { clock, files, server, store } = world(on)
  const { plan } = planner(files)
  await $.session.start(start)
  plan('gate', 1)
  server.mode = 'down'
  await $.tool.call(write)
  server.mode = 'up'
  await clock.advance(4000)
  expect(store.get('session-a/add-invites')).toEqual({ seq: 0, phase: 'gate-1' })
})

test('a build that ends while the planner cannot be read is still continued', async ($, on) => {
  const w = world(on)
  const { to } = run($, w)
  await $.session.start(start)
  await to('building')
  w.server.mode = 'down'
  await to('reviewing')
  await w.clock.advance(10_000)
  expect(w.prompts.length).toBe(0)
  w.server.mode = 'up'
  await w.clock.advance(10_000)
  expect(w.compacts.length).toBe(1)
  expect(w.prompts.length).toBe(1)
  expect(w.prompts[0]?.includes('Continue with the review')).toBe(true)
})

test('an Approve whose compaction ends during an outage is sent once after it', async ($, on) => {
  const { clock, prompts, click, compact, compacts, server } = world(on, claimed)
  let done = () => {}
  compact.held = new Promise<void>(resolve => {
    done = resolve
  })
  click(2, 'approve')
  await $.session.start(start)
  await clock.advance(4000)
  server.mode = 'down'
  done()
  await clock.advance(30_000)
  expect(prompts.length).toBe(0)
  // Chosen during the outage's last moments: it must not take the approval's place.
  click(3, 'followups')
  server.mode = 'up'
  await clock.advance(30_000)
  expect(prompts.filter(text => text.includes('start building')).length).toBe(1)
  expect(compacts.length).toBe(1)
})

test('a missed sign of life is logged, and the next one and the wakes still go', async ($, on) => {
  const { clock, prompts, files, server, logs } = world(on, { 'session-a/add-invites': { seq: 1, phase: 'building' } })
  files[`${dir}/plan.json`] = JSON.stringify({ stage: 'ready', round: 1 })
  server.failBeats = 1
  await $.session.start(start)
  await clock.advance(4000)
  expect(logs.length).toBe(1)
  files[`${dir}/signal.json`] = JSON.stringify({ seq: 2, kind: 'deployed', stage: 'ready', round: 1 })
  await clock.advance(30_000)
  expect(prompts.length).toBe(1)
  expect(server.beats.length).toBe(1)
})

test("a part's move wakes the session that owns the main plan, not the one building a part", async ($, on) => {
  const { clock, prompts, files, session } = world(on)
  const { plan } = planner(files)
  const part = dir.replace('add-invites', 'part-store')
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  plan('building')
  await $.tool.call(write)
  session.id = 'session-b'
  files[`${part}/plan.json`] = JSON.stringify({ stage: 'building', round: 1 })
  await $.tool.call({ tool: 'Bash', command: 'planner write part-store < /tmp/part.json' })
  await $.tool.call({ tool: 'Bash', command: 'planner parts add-invites' })

  files[`${dir}/signal.json`] = JSON.stringify({ seq: 1, kind: 'parts', stage: 'building', round: 1, events: [{ part: 'store', n: 1, what: 'ready', plan: 'part-store' }] })
  await clock.advance(4000)
  expect(prompts.length).toBe(0)
  session.id = 'session-a'
  await clock.advance(4000)
  expect(prompts.length).toBe(1)
  expect(prompts[0]).toContain('part 1 (`store`) is ready for the user')
  await clock.advance(4000)
  expect(prompts.length).toBe(1)
})

test("a part's update wakes the session that owns the part plan, not the main one", async ($, on) => {
  const { clock, prompts, files, session } = world(on)
  const { plan } = planner(files)
  const part = dir.replace('add-invites', 'part-store')
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  plan('building')
  await $.tool.call(write)
  session.id = 'session-b'
  files[`${part}/plan.json`] = JSON.stringify({ stage: 'ready', round: 1 })
  await $.tool.call({ tool: 'Bash', command: 'planner write part-store < /tmp/part.json' })

  files[`${part}/signal.json`] = JSON.stringify({ seq: 1, kind: 'update', stage: 'ready', round: 1, main: 'add-invites', part: 'store', n: 1, events: [{ why: 'conflict' }] })
  session.id = 'session-a'
  await clock.advance(4000)
  expect(prompts.length).toBe(0)
  session.id = 'session-b'
  await clock.advance(4000)
  expect(prompts.length).toBe(1)
  expect(prompts[0]).toContain('it conflicts with its base')
  await clock.advance(4000)
  expect(prompts.length).toBe(1)
})
