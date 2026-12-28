import { atom, read, update } from 'claude-code'
import type { Color, EngineInterface, Register } from 'claude-code'

import type { Handoff, Reading, Ttl } from '../types'
import type { BriefKind } from './handoff'
import {
  SECTIONS,
  briefAsk,
  briefPath,
  composerText,
  fmtElapsed,
  transcriptText,
} from './handoff'
import {
  basePrice,
  calibrate,
  costs,
  detectTtl,
  fmtLeft,
  fmtSpan,
  fmtTokens,
  fmtUsd,
  modelLabel,
  phaseOf,
  shortModel,
  ttlInfo,
  ttlMs,
} from './model'

const reading = atom({ plugin: 'cache-clock', key: 'reading' } as const, null, {
  shape: 'reading-1',
})
const detectedTtl = atom({ plugin: 'cache-clock', key: 'detectedTtl' } as const, null)
const now = atom({ plugin: 'cache-clock', key: 'now' } as const, 0)
const isExpanded = atom({ plugin: 'cache-clock', key: 'isExpanded' } as const, false)
const handoff = atom({ plugin: 'cache-clock', key: 'handoff' } as const, null, {
  shape: 'handoff-1',
})

const sessionKey = (id: string) => `session:${id}`

async function loadSession($: EngineInterface) {
  const id = await $.session.id()
  const current = await read($, reading)
  if (current?.sessionId === id) return
  const stored = (await $.store.get(sessionKey(id))) as Reading | undefined
  await update($, reading, () => stored ?? null)
}

async function save($: EngineInterface, next: Reading) {
  await update($, reading, () => next)
  await $.store.set(sessionKey(next.sessionId), next)
}

async function learnTtl($: EngineInterface, ttl: Ttl) {
  await update($, detectedTtl, () => ttl)
  await $.store.set('ttl', ttl)
}

async function priceFor($: EngineInterface, model: string) {
  const prices = ((await $.store.get('prices')) ?? {}) as Record<string, number>

  return basePrice(model, prices[model])
}

async function learnPrice(
  $: EngineInterface,
  model: string,
  usd: number,
  tokens: number,
  ttl: Ttl,
) {
  const price = calibrate(usd, tokens, ttl)
  if (!price) return
  const prices = ((await $.store.get('prices')) ?? {}) as Record<string, number>
  await $.store.set('prices', { ...prices, [model]: price })
}

async function estimateFromResume(
  $: EngineInterface,
  seconds: number,
  context: number,
  model?: string,
) {
  const sessionId = await $.session.id()
  if (await $.store.get(sessionKey(sessionId))) return
  await save($, {
    sessionId,
    at: (await $.clock.now()) - seconds * 1000,
    context,
    cached: context,
    fresh: 0,
    model: model ?? (await $.session.model()),
    isEstimated: true,
  })
}

async function currentTtl($: EngineInterface, setting: unknown) {
  return ttlInfo(setting, await read($, detectedTtl))
}

const PANE = 'cache-clock-handoff'

async function openHandoff($: EngineInterface, kind: BriefKind) {
  const startedAt = await $.clock.now()
  await update($, handoff, () => ({ kind, step: 'confirm', startedAt }))
  await $.ui.open({
    id: PANE,
    title: 'Handoff brief',
    focus: true,
    closeOnEscape: true,
  })
}

// The desktop surface links only https:, so a local file opens through the
// platform opener: xdg-open on Linux, open on macOS.
async function openFile($: EngineInterface, path: string) {
  for (const opener of ['xdg-open', 'open']) {
    const ran = await $.process.run([opener, path]).catch(() => undefined)
    if (ran?.exitCode === 0) return
  }
  $.ui.toast(`Could not open ${path}`)
}

async function closeHandoff($: EngineInterface) {
  await update($, handoff, () => null)
  await $.ui.close({ id: PANE })
}

async function setStep($: EngineInterface, startedAt: number, patch: Partial<Handoff>) {
  await update($, handoff, h =>
    h && h.startedAt === startedAt ? { ...h, ...patch } : h,
  )
}

// The person's own handoff skill sets the brief's rules where it is installed.
async function readHandoffSkill($: EngineInterface) {
  const home = await $.env.get('HOME')
  if (!home) return undefined
  for (const dir of ['.agents', '.claude']) {
    const text = await $.fs
      .read(`${home}/${dir}/skills/handoff/SKILL.md`)
      .catch(() => undefined)
    if (typeof text === 'string') return text
  }

  return undefined
}

async function generate($: EngineInterface) {
  const task = await read($, handoff)
  if (!task) return
  const startedAt = await $.clock.now()
  await update($, handoff, () => ({ kind: task.kind, step: 'generating', startedAt }))
  const ask = briefAsk(await readHandoffSkill($))
  const result =
    task.kind === 'haiku'
      ? await $.model.complete({
          model: 'haiku',
          system: 'You write handoff briefs for coding sessions.',
          prompt: `<conversation>\n${transcriptText(await $.session.messages())}\n</conversation>\n\n${ask}`,
          maxTokens: 3000,
        })
      : await $.model.fork({ prompt: ask })
  if (!result.isAnswered) {
    await setStep($, startedAt, { step: 'error', error: result.reason })
    return
  }
  const home = (await $.env.get('HOME')) ?? '~'
  const path = briefPath(home, await $.session.cwd(), await $.clock.now())
  await $.fs.write(path, result.text)
  await setStep($, startedAt, { step: 'result', brief: result.text, path })
}

async function startFresh($: EngineInterface) {
  const task = await read($, handoff)
  if (!task?.brief || !task.path) return
  const commands = await $.command.list()
  if (!commands.some(c => c.name === 'clear')) {
    await setStep($, task.startedAt, { step: 'fallback' })
    return
  }
  try {
    await $.command.run({ command: 'clear' })
    await $.prompt.fill({ text: composerText(task.brief, task.path) })
    await closeHandoff($)
    await loadSession($)
  } catch {
    await setStep($, task.startedAt, { step: 'fallback' })
  }
}

export const register: Register = (on, options) => {
  let tick: { cancel: () => void } | undefined
  let price: number | undefined

  on('session.start', async ($, e, next) => {
    tick?.cancel()
    tick = $.clock.every(1000, async () => {
      const t = await $.clock.now()
      await update($, now, () => t)
    })
    const ttl = (await $.store.get('ttl')) as Ttl | undefined
    if (ttl) await update($, detectedTtl, () => ttl)
    await loadSession($)
    const r = await read($, reading)
    if (r) price = await priceFor($, r.model)

    return next(e)
  })

  on('turn.start', async ($, e, next) => {
    await loadSession($)

    return next(e)
  })

  on('turn.step', async function* ($, e, next) {
    const result = yield* next(e)
    const usage = result?.usage
    if (e.agentId || !usage) return result
    const at = await $.clock.now()
    const previous = await read($, reading)
    const learned = previous
      ? detectTtl(previous, at - previous.at, usage.cache_read_input_tokens)
      : null
    if (learned) await learnTtl($, learned)
    const cached =
      usage.cache_read_input_tokens + usage.cache_creation_input_tokens
    await save($, {
      sessionId: await $.session.id(),
      at,
      context: cached + usage.input_tokens + usage.output_tokens,
      cached,
      fresh: usage.input_tokens,
      model: usage.model,
      isEstimated: false,
    })
    price = await priceFor($, usage.model)

    return result
  })

  // Both only observe: a failure here must never hold up the session.
  on('classic.SessionStart', async ($, e, next) => {
    const seconds = e.seconds_since_last_response
    if (e.source === 'resume' && seconds !== undefined && e.context_tokens) {
      await estimateFromResume($, seconds, e.context_tokens, e.model).catch(
        () => undefined,
      )
    }

    return next(e)
  })

  on('classic.PostModelSwitch', async ($, e, next) => {
    await learnTtl($, e.cache_ttl).catch(() => undefined)
    if (e.pricing !== 'default') {
      await learnPrice(
        $,
        e.to_model,
        e.estimated_cache_write_usd,
        e.context_tokens,
        e.cache_ttl,
      ).catch(() => undefined)
    }

    return next(e)
  })

  on('ui.render', { component: 'Pane', requestId: PANE }, async ($, e) => {
    const { Box, Button, Markdown, Progress, Text } = $.ui.resolve(e)
    const task = await read($, handoff)
    if (!task) return <Text color="subtle">No brief in progress.</Text>
    if (e.props.placement === 'widget') {
      return <Text>Handoff brief · {task.step}</Text>
    }
    const r = await read($, reading)
    const { ttl } = await currentTtl($, options.ttl)
    const c = r ? costs(r, ttl, price) : null
    const model = r ? shortModel(r.model) : 'the session model'
    const writer = task.kind === 'haiku' ? 'Haiku' : model
    const home = (await $.env.get('HOME')) ?? ''
    const shown = (p: string) => (home ? p.replace(home, '~') : p)
    const close = (
      <Button key="close" label="Cancel" onPress={() => void closeHandoff($)} />
    )
    const openButton = task.path ? (
      <Button
        key="open-file"
        label="Open file"
        onPress={() => void openFile($, task.path ?? '')}
      />
    ) : null

    if (task.step === 'confirm') {
      const x = !c ? '' : task.kind === 'fork' ? '1' : task.kind === 'haiku' ? `${c.haikuX}` : `${c.rebuildX}`
      const usd = !c
        ? undefined
        : task.kind === 'fork'
          ? c.warmUsd
          : task.kind === 'haiku'
            ? c.haikuUsd
            : c.rebuildUsd

      return (
        <Box flexDirection="column" gap={1}>
          <Text>
            Cost to write <Text weight="semibold">≈ {x}×</Text> · {writer}
            <Text color="subtle">
              {usd === undefined ? '' : ` · $${usd.toFixed(2)} API equiv.`}
            </Text>
          </Text>
          <Text color="subtle">
            Reads this conversation
            {r ? ` (${fmtTokens(r.context)} tokens)` : ''} and writes{' '}
            {SECTIONS.slice(0, -1).join(', ')} and {SECTIONS.at(-1)}.
          </Text>
          <Box flexDirection="row" gap={1}>
            <Button
              key="generate"
              label="Generate"
              variant="primary"
              autoFocus
              onPress={() => void generate($)}
            />
            {close}
          </Box>
        </Box>
      )
    }

    if (task.step === 'generating') {
      const t = (await read($, now)) || task.startedAt

      return (
        <Box flexDirection="column" gap={1}>
          <Text>Writing brief with {writer}…</Text>
          <Progress label="Writing brief" color="claude" />
          <Text color="subtle">
            {r ? `Reading ${fmtTokens(r.context)} tokens · ` : ''}
            {fmtElapsed(t - task.startedAt)}
          </Text>
          <Box flexDirection="row">{close}</Box>
        </Box>
      )
    }

    if (task.step === 'error') {
      return (
        <Box flexDirection="column" gap={1}>
          <Text color="error">Couldn't write the brief ({task.error}).</Text>
          <Box flexDirection="row" gap={1}>
            <Button
              key="retry"
              label="Try again"
              variant="primary"
              onPress={() => void generate($)}
            />
            {close}
          </Box>
        </Box>
      )
    }

    const isFallback = task.step === 'fallback'

    return (
      <Box flexDirection="column" gap={1}>
        <Markdown text={task.brief ?? ''} />
        {isFallback && (
          <Text>Brief saved. Open a new session and paste it.</Text>
        )}
        {task.path && <Text color="subtle">Saved to {shown(task.path)}</Text>}
        <Box flexDirection="row" gap={1} alignItems="center">
          {isFallback ? (
            <Button
              key="copy"
              label="Copy brief"
              variant="primary"
              onPress={press =>
                void $.ui.copy({
                  text: composerText(task.brief ?? '', task.path ?? ''),
                  surface: press.surface,
                })
              }
            />
          ) : (
            <Button
              key="start"
              label="Start fresh"
              variant="primary"
              autoFocus
              onPress={() => void startFresh($)}
            />
          )}
          {openButton}
          {isFallback ? (
            <Button
              key="close"
              label="Close"
              onPress={() => void closeHandoff($)}
            />
          ) : (
            close
          )}
        </Box>
      </Box>
    )
  })

  on('ui.render', { component: 'AbovePrompt' }, async ($, e, next) => {
    if (e.props.hasSurvey) return next(e)
    const { Box, Button, Text } = $.ui.resolve(e)
    const r = await read($, reading)
    const t = (await read($, now)) || (await $.clock.now())
    const open = await read($, isExpanded)
    const { ttl, source } = await currentTtl($, options.ttl)
    const { phase, leftMs } = phaseOf(r, ttl, t, e.props.isWorking)
    const cols = e.props.bodyColumns
    const isWide = cols >= 80
    const bar = cols >= 80 ? 16 : cols >= 50 ? 8 : cols >= 40 ? 6 : 0
    const est = r?.isEstimated ?? false
    const c = r ? costs(r, ttl, price) : null
    const model = r ? shortModel(r.model) : ''
    const isSoon = phase === 'expiring'
    const isLive = phase === 'warm' || isSoon
    const isExpired = phase === 'expired'
    const handoffFor = (kind: BriefKind) => () => void openHandoff($, kind)
    const toggle = () => update($, isExpanded, v => !v)

    // Every segment its own run, in the app's own face and size.
    const seg = (s: string, color: Color = 'text', isBold = false) => (
      <Text
        tabular
        color={color}
        weight={isBold ? 'semibold' : undefined}
      >
        {s}
      </Text>
    )
    const sep = () => seg('·', 'subtle')
    const group = (items: JSX.Element[]) => (
      <Box flexDirection="row" alignItems="center" columnGap="xs">
        {items}
      </Box>
    )

    const dotColor: Color = {
      none: 'subtle',
      working: 'success',
      warm: 'success',
      expiring: 'warning',
      expired: 'error',
    }[phase]
    const status = [seg(est || phase === 'none' ? '○' : '●', dotColor)]
    if (phase === 'none') status.push(seg('Cache · no data yet', 'subtle'))
    if (phase === 'working') status.push(seg('Warm · working', 'subtle'))
    if (isLive && isWide) {
      status.push(
        seg(isSoon ? 'Expires in' : 'Cache warm', isSoon ? 'text' : 'subtle'),
      )
    }
    if (isExpired) status.push(seg(isWide ? 'Cache expired' : 'Expired', 'error'))

    const clock: JSX.Element[] = []
    if (isLive) {
      clock.push(
        seg(
          `${est ? '~' : ''}${fmtLeft(leftMs, phase)}`,
          isSoon ? 'warning' : 'text',
          isSoon,
        ),
      )
      if (bar > 0) {
        const filled = Math.round((bar * leftMs) / ttlMs(ttl))
        clock.push(
          <Text>
            <Text color={isSoon ? 'warning' : 'success'}>
              {'─'.repeat(filled)}
            </Text>
            <Text color="subtle" dimColor>
              {'─'.repeat(bar - filled)}
            </Text>
          </Text>,
        )
      }
    }

    const cost: JSX.Element[] = []
    if (isLive) {
      const label = cols >= 50 ? (isWide && !isSoon ? 'next msg ' : 'next ') : ''
      cost.push(seg(`${label}${est ? '~' : ''}1×`, isSoon ? 'text' : 'subtle'))
      if (isSoon && c) {
        cost.push(
          sep(),
          seg(
            isWide
              ? `rebuild ≈ ${c.rebuildX}× if you wait`
              : `wait ≈ ${c.rebuildX}×`,
            'subtle',
          ),
        )
      }
      if (est && isWide) cost.push(sep(), seg('est.', 'subtle'))
    }
    if (isExpired && c) {
      cost.push(sep(), seg(`next ≈ ${c.rebuildX}×`, 'text', true))
      if (est) cost.push(sep(), seg('est.', 'subtle'))
      if (cols >= 120) {
        cost.push(seg('Consider a handoff or a fresh session.', 'subtle'))
      }
    }

    const actions: JSX.Element[] = []
    if (isLive && cols >= 30) {
      actions.push(
        <Button
          key="handoff"
          label="Handoff"
          dimColor={!isSoon}
          onPress={handoffFor('fork')}
        />,
      )
    }
    if (isExpired && c) {
      actions.push(
        <Button
          key="brief-haiku"
          label={isWide ? `Brief with Haiku ~${c.haikuX}×` : `Haiku ~${c.haikuX}×`}
          variant="primary"
          onPress={handoffFor('haiku')}
        />,
      )
      if (cols >= 44) {
        actions.push(
          <Button
            key="brief-model"
            label={
              isWide
                ? `Brief with ${model} ~${c.rebuildX}×`
                : `${model} ~${c.rebuildX}×`
            }
            variant="secondary"
            onPress={handoffFor('model')}
          />,
        )
      }
    }
    if (r) {
      actions.push(
        <Button
          key="toggle"
          label={open ? '▴' : '▾'}
          plain
          dimColor
          onPress={toggle}
        />,
      )
    }

    const row = (
      <Box flexDirection="row" alignItems="center" columnGap="md">
        {group(status)}
        {clock.length > 0 && group(clock)}
        {cost.length > 0 && group(cost)}
        <Box flexGrow={1} />
        {group(actions)}
      </Box>
    )

    if (!open || !r || !c) {
      return (
        <Box flexDirection="column" paddingX="xs" paddingY="xs">
          {row}
        </Box>
      )
    }

    const k = (s: string) => seg(s, 'subtle')
    const v = (s: string) => seg(s)
    const usd = (n?: number) => (n === undefined ? [] : [k(fmtUsd(n).trim())])
    const line = (items: JSX.Element[]) => (
      <Box flexDirection="row" alignItems="center" columnGap="xs">
        {items}
      </Box>
    )
    const timing = [
      k(isExpired ? 'Idle' : 'Age'),
      v(fmtSpan(t - r.at)),
      sep(),
      k('TTL'),
      v(ttl),
      k(source === 'setting' ? 'from setting' : 'detected'),
      sep(),
    ]
    const lines: JSX.Element[] = []
    if (isExpired) {
      if (cols < 120) {
        lines.push(line([k('Consider a handoff or a fresh session.')]))
      }
      lines.push(
        line([
          ...timing,
          k('Context'),
          v(`${fmtTokens(r.context)} tokens`),
          sep(),
          v('0'),
          k('cached'),
          sep(),
          v(modelLabel(r.model)),
        ]),
        line([
          k('Next msg'),
          v(`≈ ${c.rebuildX}×`),
          ...usd(c.rebuildUsd),
          sep(),
          k('Haiku brief'),
          v(`≈ ${c.haikuX}×`),
          ...usd(c.haikuUsd),
          sep(),
          k('API equiv.'),
        ]),
      )
    } else {
      lines.push(
        line([...timing, k('Model'), v(modelLabel(r.model))]),
        line([
          k('Context'),
          v(`${fmtTokens(r.context)} tokens`),
          sep(),
          v(fmtTokens(r.cached)),
          k('cached'),
          sep(),
          v(fmtTokens(r.fresh)),
          k('new'),
        ]),
        line([
          k('Next msg'),
          v('≈ 1×'),
          ...usd(c.warmUsd),
          sep(),
          k('after expiry'),
          v(`≈ ${c.rebuildX}×`),
          ...usd(c.rebuildUsd),
          sep(),
          k('API equiv.'),
        ]),
      )
    }
    if (cols < 30 && isLive) {
      lines.push(
        <Button key="handoff" label="Handoff" onPress={handoffFor('fork')} />,
      )
    }
    if (cols < 44 && isExpired) {
      lines.push(
        <Button
          key="brief-model"
          label={`${model} ~${c.rebuildX}×`}
          variant="secondary"
          onPress={handoffFor('model')}
        />,
      )
    }

    return (
      <Box flexDirection="column" paddingX="xs" paddingY="xs" rowGap="sm">
        {row}
        <Box flexDirection="column" rowGap="xs" paddingLeft="md">
          {lines}
        </Box>
      </Box>
    )
  })
}
