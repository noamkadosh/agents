import type { SessionMessage } from 'claude-code'

export type BriefKind = 'fork' | 'haiku' | 'model'

export const SECTIONS = [
  'Goal',
  'Decisions',
  'Dead ends',
  'Verified',
  'Open questions',
  'Next steps',
  'Files touched',
  'Suggested skills',
]

// Used when the `handoff` skill is not installed; mirrors its rules.
const FALLBACK = `Write a handoff document summarising the current \
conversation so a fresh agent can continue the work. Do not duplicate \
content already captured in other artifacts (specs, plans, ADRs, issues, \
commits, diffs): reference them by path or URL instead. Redact any \
sensitive information, such as API keys, passwords, or personally \
identifiable information.`

const SHAPE = `This brief is written without tools: output only the \
document's Markdown, and ignore any instruction to save it, since the \
caller saves it.

Markdown, at most about 1,200 words, with exactly these \`##\` sections in \
this order: ${SECTIONS.join(', ')}.
- Decisions: each with its reason.
- Dead ends: what was tried and why it was dropped.
- Verified: what is confirmed, and how it was checked.
- Next steps: numbered.
- Files touched: paths only.
- Suggested skills: which skills the next agent should call, and for what.

Be specific: names, paths, commands, numbers. No preamble, no closing \
remarks. Answer straight away.`

const stripFrontmatter = (text: string) =>
  text.replace(/^---\n[\s\S]*?\n---\n/, '').trim()

export function briefAsk(skill?: string) {
  const rules = skill ? stripFrontmatter(skill) : FALLBACK

  return `${rules}\n\n${SHAPE}`
}

// Haiku reads the transcript as text; cap it so the request fits its window.
const MAX_CHARS = 600_000

const clip = (s: string, n: number) =>
  s.length > n ? `${s.slice(0, n)}…` : s

export function transcriptText(messages: readonly SessionMessage[]) {
  const parts = messages.map(m => {
    const lines = [`### ${m.role === 'user' ? 'User' : 'Assistant'}`]
    if (m.text) lines.push(m.text)
    for (const use of m.toolUses) {
      const input = clip(JSON.stringify(use.input), 300)
      const out = use.text ? ` → ${clip(use.text, 400)}` : ''
      lines.push(`- ${use.tool} ${input}${out}`)
    }

    return lines.join('\n')
  })
  const text = parts.join('\n\n')

  return text.length > MAX_CHARS
    ? `[earlier conversation omitted]\n\n${text.slice(-MAX_CHARS)}`
    : text
}

export function briefPath(home: string, cwd: string, ms: number) {
  const project = cwd.split('/').filter(Boolean).at(-1) ?? 'session'
  const d = new Date(ms)
  const p = (n: number) => String(n).padStart(2, '0')
  const stamp = `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}-${p(d.getHours())}${p(d.getMinutes())}`

  return `${home}/.claude/handoffs/${project}/${stamp}.md`
}

export function composerText(brief: string, path: string) {
  return `Continue the work described in this handoff brief (saved at ${path}).\n\n${brief}`
}

export function fmtElapsed(ms: number) {
  const s = Math.max(0, Math.floor(ms / 1000))

  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`
}
