import { expect, test } from 'claude-code/testing'

import { briefAsk } from './handoff'

test('the handoff skill sets the rules, its frontmatter dropped', async () => {
  const ask = briefAsk('---\nname: handoff\n---\n\nWrite a handoff document.')
  expect(ask.startsWith('Write a handoff document.')).toBe(true)
  expect(ask.includes('name: handoff')).toBe(false)
  expect(ask.includes('Suggested skills')).toBe(true)
})

test('without the skill the brief keeps its rules', async () => {
  const ask = briefAsk()
  expect(ask.includes('Redact any sensitive information')).toBe(true)
  expect(ask.includes('ignore any instruction to save it')).toBe(true)
})
