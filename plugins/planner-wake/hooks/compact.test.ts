import type { EngineInterface } from 'claude-code'
import { expect, test } from 'claude-code/testing'
import { compactFirst } from './compact.ts'

// What a desktop app session answers, 2.1.354. A fake engine, because a mocked hook can't
// reject with a text of its own.
const headless = new Error('$.session.compact: not available in a headless (-p / SDK) session yet')

type Answers = { compact: () => Promise<unknown>; command?: () => Promise<unknown> }

function start({ compact, command = async () => ({}) }: Answers) {
  const commands: unknown[] = []
  const logs: string[] = []
  const state = { finished: false, expire: () => {} }
  // ast-grep-ignore: no-double-cast -- only the four calls compactFirst makes are faked
  const engine = {
    clock: {
      after: (_: number, run: () => void) => {
        state.expire = run
        return { cancel: () => {} }
      },
    },
    session: { compact },
    command: {
      run: (input: unknown) => {
        commands.push(input)
        return command()
      },
    },
    ui: { log: (text: string) => logs.push(text) },
  } as unknown as EngineInterface
  void compactFirst(engine, 'keep the plan').then(() => {
    state.finished = true
  })
  return { commands, logs, state }
}

// Enough turns of the promise queue for every step to settle.
async function settle() {
  for (let i = 0; i < 20; i++) await Promise.resolve()
}

test('a desktop app session compacts with the command, and waits for it', async () => {
  let finish = () => {}
  const held = new Promise<unknown>(resolve => {
    finish = () => resolve({ text: 'Compacted' })
  })
  const { commands, logs, state } = start({ compact: () => Promise.reject(headless), command: () => held })
  await settle()
  expect(commands).toEqual([{ command: 'compact', args: 'keep the plan' }])
  expect(state.finished).toBe(false)
  finish()
  await settle()
  expect(state.finished).toBe(true)
  expect(logs).toEqual(['planner-wake: /compact: Compacted'])
})

for (const [name, compact] of [
  ['a success', async () => ({ messages: [] })],
  ['a veto', async () => ({ skip: 'blocked by a hook' })],
  ['another rejection', () => Promise.reject(new Error('cancelled'))],
] as const) {
  test(`${name} runs no command`, async () => {
    const { commands, state } = start({ compact })
    await settle()
    expect(commands.length).toBe(0)
    expect(state.finished).toBe(true)
  })
}

for (const [name, command] of [
  ['rejects', () => Promise.reject(new Error('no such command'))],
  ['throws', () => { throw new Error('no such call') }],
] as const) {
  test(`a command that ${name} still lets the message go`, async () => {
    const { logs, state } = start({ compact: () => Promise.reject(headless), command })
    await settle()
    expect(state.finished).toBe(true)
    expect(logs.length).toBe(1)
    expect(logs[0]?.includes('not compacted')).toBe(true)
  })
}

test('a refusal after the limit runs no command', async () => {
  let refuse = () => {}
  const held = new Promise<unknown>((_, reject) => {
    refuse = () => reject(headless)
  })
  const { commands, state } = start({ compact: () => held })
  state.expire()
  await settle()
  expect(state.finished).toBe(true)
  refuse()
  await settle()
  expect(commands.length).toBe(0)
})
