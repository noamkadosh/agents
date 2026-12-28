import { expect, test } from 'claude-code/testing'

import type { Reading } from '../types'
import { costs, detectTtl, fmtLeft, modelLabel, phaseOf } from './model'

const at = 1_000_000
const reading: Reading = {
  sessionId: 's',
  at,
  context: 182_000,
  cached: 180_000,
  fresh: 2_000,
  model: 'claude-opus-5-5',
  isEstimated: false,
}
const min = 60_000

test('the phase follows the share of the TTL left', async () => {
  expect(phaseOf(null, '1h', at, false).phase).toBe('none')
  expect(phaseOf(reading, '1h', at, true).phase).toBe('working')
  expect(phaseOf(reading, '1h', at + 47 * min, false).phase).toBe('warm')
  expect(phaseOf(reading, '1h', at + 49 * min, false).phase).toBe('expiring')
  expect(phaseOf(reading, '1h', at + 61 * min, false).phase).toBe('expired')
  expect(phaseOf(reading, '5m', at + 4.5 * min, false).phase).toBe('expiring')
})

test('minutes while warm, mm:ss once expiring', async () => {
  expect(fmtLeft(52 * min, 'warm')).toBe('52m')
  expect(fmtLeft(8 * min + 41_000, 'expiring')).toBe('08:41')
})

test('a rebuild costs the write rate over the read rate', async () => {
  expect(costs(reading, '1h', 5).rebuildX).toBe(20)
  expect(costs(reading, '5m', 5).rebuildX).toBe(13)
  expect(costs(reading, '1h', 5).haikuX).toBe(2)
})

test('the TTL is learned from a hit or a miss after a gap', async () => {
  expect(detectTtl(reading, 20 * min, 180_000)).toBe('1h')
  expect(detectTtl(reading, 20 * min, 0)).toBe('5m')
  expect(detectTtl(reading, 2 * min, 0)).toBe(null)
  expect(detectTtl(reading, 70 * min, 0)).toBe(null)
})

test('model ids read as names', async () => {
  expect(modelLabel('claude-opus-5-5')).toBe('Opus 5.5')
  expect(modelLabel('claude-haiku-5-5')).toBe('Haiku 5.5')
})
