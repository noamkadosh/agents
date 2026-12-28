import type { Reading, Ttl, TtlInfo } from '../types'

export type Phase = 'none' | 'working' | 'warm' | 'expiring' | 'expired'

export const ttlMs = (ttl: Ttl) => (ttl === '1h' ? 3_600_000 : 300_000)

// Anthropic cache pricing as multiples of the base input rate.
const WRITE: Record<Ttl, number> = { '1h': 2, '5m': 1.25 }
const READ = 0.1

// List input price per million tokens by family; a resume or model switch
// reports the engine's own figure, which `calibrate` prefers.
const HAIKU = 1
const BASE: Record<string, number> = { opus: 5, sonnet: 3, haiku: HAIKU }

export function basePrice(model: string, calibrated?: number) {
  if (calibrated) return calibrated
  const family = Object.keys(BASE).find(f => model.includes(f))

  return family ? BASE[family] : undefined
}

export function calibrate(usd: number, tokens: number, ttl: Ttl) {
  return tokens > 0 ? (usd / (tokens * WRITE[ttl])) * 1e6 : undefined
}

export function phaseOf(
  reading: Reading | null,
  ttl: Ttl,
  now: number,
  isWorking: boolean,
) {
  if (isWorking && reading) return { phase: 'working' as Phase, leftMs: 0 }
  if (!reading) return { phase: 'none' as Phase, leftMs: 0 }
  const span = ttlMs(ttl)
  const leftMs = span - (now - reading.at)
  if (leftMs <= 0) return { phase: 'expired' as Phase, leftMs: 0 }

  return {
    phase: (leftMs < span * 0.2 ? 'expiring' : 'warm') as Phase,
    leftMs,
  }
}

export function costs(reading: Reading, ttl: Ttl, price?: number) {
  const warm = reading.context * READ
  const rebuild = reading.context * WRITE[ttl]
  const haikuPrice = HAIKU
  const usd = (tokens: number, rate = price) =>
    rate === undefined ? undefined : (tokens * rate) / 1e6

  return {
    rebuildX: Math.round(rebuild / warm),
    haikuX: price ? Math.max(1, Math.round(haikuPrice / (price * READ))) : 1,
    warmUsd: usd(warm),
    rebuildUsd: usd(rebuild),
    haikuUsd: usd(reading.context, haikuPrice),
  }
}

// A cache read of ~nothing on a request that re-sent the context means the
// cache had lapsed; a hit after a gap longer than 5m means the TTL is 1h.
export function detectTtl(
  previous: Reading | null,
  gapMs: number,
  cacheRead: number,
): Ttl | null {
  if (!previous || previous.context < 4096) return null
  const isHit = cacheRead > previous.context * 0.5
  if (isHit && gapMs > ttlMs('5m')) return '1h'
  if (!isHit && gapMs > ttlMs('5m') && gapMs < ttlMs('1h')) return '5m'

  return null
}

export function ttlInfo(setting: unknown, detected: Ttl | null): TtlInfo {
  if (detected) return { ttl: detected, source: 'detected' }

  return { ttl: setting === '5m' ? '5m' : '1h', source: 'setting' }
}

export function fmtLeft(ms: number, phase: Phase) {
  const s = Math.ceil(ms / 1000)
  if (phase !== 'expiring') return `${Math.ceil(s / 60)}m`
  const pad = (n: number) => String(n).padStart(2, '0')

  return `${pad(Math.floor(s / 60))}:${pad(s % 60)}`
}

export function fmtSpan(ms: number) {
  const m = Math.floor(ms / 60_000)
  if (m < 60) return `${m}m`

  return `${Math.floor(m / 60)}h ${m % 60}m`
}

export function fmtTokens(n: number) {
  if (n < 1000) return String(n)
  if (n < 1e6) return `${Math.round(n / 1000)}k`

  return `${(n / 1e6).toFixed(1)}M`
}

export const fmtUsd = (usd?: number) =>
  usd === undefined ? '' : ` ($${usd.toFixed(2)})`

export function modelLabel(id: string) {
  const m = id.match(/(opus|sonnet|haiku|fable)-(\d+)(?:-(\d))?/)
  if (!m) return id
  const family = m[1] ?? ''
  const name = family.charAt(0).toUpperCase() + family.slice(1)

  return m[3] ? `${name} ${m[2]}.${m[3]}` : `${name} ${m[2]}`
}

export const shortModel = (id: string) => modelLabel(id).split(' ')[0]
