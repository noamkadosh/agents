export type Ttl = '5m' | '1h'

export type Reading = {
  sessionId: string
  at: number
  context: number
  cached: number
  fresh: number
  model: string
  isEstimated: boolean
}

export type Handoff = {
  kind: 'fork' | 'haiku' | 'model'
  step: 'confirm' | 'generating' | 'result' | 'fallback' | 'error'
  startedAt: number
  brief?: string
  path?: string
  error?: string
}

export type TtlInfo = { ttl: Ttl; source: 'setting' | 'detected' }

declare module 'claude-code' {
  interface PluginState {
    'cache-clock': {
      reading: Shaped<Reading | null>
      detectedTtl: Ttl | null
      now: number
      isExpanded: boolean
      handoff: Shaped<Handoff | null>
    }
  }
}
