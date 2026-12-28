#!/usr/bin/env node
// Reads one brief as JSON on stdin, validates it against ../assets/brief.schema.json and
// sends it to the dashboard with PUT $BRIEF_API_URL/api/briefs/<date>.
// Prints one line: "saved <date>", "invalid: <reason>" (nothing sent) or "error: <reason>"
// (variable unset, dashboard unreachable or refusing); the last two exit 1. No file fallback.
// No dependencies: the skill runs with plain node, so the validator covers only the
// keywords the schema uses.
import fs from 'node:fs';

const schema = JSON.parse(fs.readFileSync(new URL('../assets/brief.schema.json', import.meta.url), 'utf8'));

const typeOf = (v) => (v === null ? 'null' : Array.isArray(v) ? 'array' : Number.isInteger(v) ? 'integer' : typeof v);
const fits = (v, t) => typeOf(v) === t || (t === 'number' && typeOf(v) === 'integer');

function check(v, s, at) {
  if (s.$ref) return check(v, s.$ref.split('/').slice(1).reduce((o, k) => o[k], schema), at);
  if (s.oneOf) {
    const errs = s.oneOf.map((o) => check(v, o, at));
    return errs.some((e) => !e) ? null : errs.find((e) => !e.endsWith('should be null')) ?? errs[0];
  }
  if ('const' in s && v !== s.const) return `${at} should be ${JSON.stringify(s.const)}`;
  if (s.enum && !s.enum.includes(v)) return `${at} should be one of ${s.enum.join(', ')}`;
  if (s.type && !fits(v, s.type)) return `${at} should be ${s.type === 'null' ? 'null' : `a ${s.type}`}`;
  if (typeof v === 'string') {
    if (s.minLength && v.length < s.minLength) return `${at} should not be empty`;
    if (s.pattern && !new RegExp(s.pattern).test(v)) return `${at} has an invalid value ${JSON.stringify(v.slice(0, 40))}`;
  }
  if (typeof v === 'number' && s.minimum !== undefined && v < s.minimum) return `${at} should be at least ${s.minimum}`;
  if (Array.isArray(v)) {
    if (s.maxItems !== undefined && v.length > s.maxItems) return `${at} has ${v.length} items, at most ${s.maxItems}`;
    if (s.minItems !== undefined && v.length < s.minItems) return `${at} needs at least ${s.minItems} item`;
    for (let i = 0; i < v.length && s.items; i++) {
      const e = check(v[i], s.items, `${at}[${i}]`);
      if (e) return e;
    }
  }
  if (typeOf(v) === 'object' && s.properties) {
    for (const k of s.required ?? []) if (!(k in v)) return `${at}.${k} is missing`;
    for (const k of Object.keys(v)) {
      if (!s.properties[k]) {
        if (s.additionalProperties === false) return `${at}.${k} is not a known field`;
        continue;
      }
      const e = check(v[k], s.properties[k], `${at}.${k}`);
      if (e) return e;
    }
  }
  return null;
}

let brief;
try {
  brief = JSON.parse(fs.readFileSync(0, 'utf8'));
} catch (e) {
  console.log(`invalid: not JSON (${e.message.split('\n')[0]})`);
  process.exit(1);
}
// What the schema can't say: ids are unique across todo, goal.tasks and goal.habits (two rows
// with one id would share a checkmark); non-user to-dos and goal tasks have verb, why and link;
// at most 7 non-user to-dos; all-day events have no conflictWith; goal tasks, when present,
// have exactly one "one": true.
function rules(b) {
  const seen = new Set();
  const rows = [['todo', b.todo], ['goal.tasks', b.goal?.tasks ?? []], ['goal.habits', b.goal?.habits ?? []]];
  for (const [at, items] of rows) {
    for (let i = 0; i < items.length; i++) {
      if (seen.has(items[i].id)) return `brief.${at}[${i}].id ${JSON.stringify(items[i].id)} is already used in this brief`;
      seen.add(items[i].id);
    }
  }
  for (const [at, items] of rows.slice(0, 2)) {
    for (let i = 0; i < items.length; i++) {
      const t = items[i];
      if (t.source === 'user') continue;
      if (!t.verb) return `brief.${at}[${i}].verb should not be empty`;
      if (!t.why) return `brief.${at}[${i}].why should not be empty`;
      if (t.link === null) return `brief.${at}[${i}].link should be an object`;
    }
  }
  if (b.todo.filter((t) => t.source !== 'user').length > 7) return `brief.todo has ${b.todo.filter((t) => t.source !== 'user').length} secretary items, at most 7`;
  for (let i = 0; i < b.today.length; i++) if (b.today[i].allDay && b.today[i].conflictWith !== null) return `brief.today[${i}] is all-day and cannot overlap`;
  const tasks = b.goal?.tasks ?? [];
  const ones = tasks.filter((t) => t.one === true).length;
  if (tasks.length && ones !== 1) return `brief.goal.tasks has ${ones} items with "one": true, needs exactly 1`;
  return null;
}

const err = check(brief, schema, 'brief') ?? rules(brief);
if (err) {
  console.log(`invalid: ${err}`);
  process.exit(1);
}
const fail = (reason) => {
  console.log(`error: ${reason}`);
  process.exit(1);
};
const base = process.env.BRIEF_API_URL?.replace(/\/+$/, '');
if (!base) fail('BRIEF_API_URL is not set');
let res;
try {
  res = await fetch(`${base}/api/briefs/${brief.date}`, {
    method: 'PUT',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(brief),
  });
} catch (e) {
  fail(`could not reach ${base} (${e.cause?.code ?? e.cause?.message ?? e.message})`);
}
if (!res.ok) {
  const reason = await res.json().then((b) => b?.error, () => undefined);
  fail(`dashboard answered ${res.status}${typeof reason === 'string' ? `: ${reason.split('\n')[0]}` : ''}`);
}
console.log(`saved ${brief.date}`);
