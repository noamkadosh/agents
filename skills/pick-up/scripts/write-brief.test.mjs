import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { after, before, test } from 'node:test';

const script = path.join(import.meta.dirname, 'write-brief.mjs');
const example = fs.readFileSync(path.join(import.meta.dirname, '../assets/example-brief.json'), 'utf8');

// A stand-in for the dashboard: records each request and answers with `reply`.
let server;
let url;
let seen = [];
let reply = { status: 200, body: '{}' };
before(async () => {
  server = http.createServer((req, res) => {
    let body = '';
    req.on('data', (d) => (body += d));
    req.on('end', () => {
      seen.push({ method: req.method, url: req.url, type: req.headers['content-type'], body });
      res.writeHead(reply.status, { 'content-type': 'application/json' }).end(reply.body);
    });
  });
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  url = `http://127.0.0.1:${server.address().port}`;
});
after(() => server.close());

const run = (input, env = { BRIEF_API_URL: url }, answer = { status: 200, body: '{}' }) => {
  seen = [];
  reply = answer;
  const { BRIEF_API_URL: _, ...rest } = process.env;
  return new Promise((done) => {
    const p = spawn('node', [script], { env: { ...rest, ...env } });
    let stdout = '';
    p.stdout.on('data', (d) => (stdout += d));
    p.on('close', (status) => done({ status, stdout }));
    p.stdin.end(input);
  });
};

test('sends a valid brief as JSON to PUT /api/briefs/<date> and prints one line', async () => {
  const r = await run(example);
  assert.equal(r.status, 0, r.stdout);
  assert.equal(seen.length, 1);
  assert.equal(seen[0].method, 'PUT');
  assert.equal(seen[0].url, '/api/briefs/2026-12-11');
  assert.equal(seen[0].type, 'application/json');
  assert.deepEqual(JSON.parse(seen[0].body), JSON.parse(example));
  assert.equal(r.stdout.trim().split('\n').length, 1);
});

test('accepts a base URL with a trailing slash', async () => {
  assert.equal((await run(example, { BRIEF_API_URL: `${url}/` })).status, 0);
  assert.equal(seen[0].url, '/api/briefs/2026-12-11');
});

test('accepts a user item with an empty verb and why and a null link, and 15 to-dos', async () => {
  const b = JSON.parse(example);
  assert.ok(b.todo.some((t) => t.source === 'user' && t.verb === '' && t.link === null));
  b.todo.push(...userItems(15 - b.todo.length));
  const r = await run(JSON.stringify(b));
  assert.equal(r.stdout, `saved ${b.date}\n`);
});

test('accepts a brief with no goal set', async () => {
  const b = JSON.parse(example);
  b.goal = null;
  assert.equal((await run(JSON.stringify(b))).status, 0);
});

test('exits non-zero with one reason when the variable is unset', async () => {
  const r = await run(example, {});
  assert.equal(r.status, 1);
  assert.match(r.stdout, /^error: BRIEF_API_URL is not set\n$/);
});

test('exits non-zero with one reason when the connection is refused', async () => {
  const r = await run(example, { BRIEF_API_URL: 'http://127.0.0.1:1' });
  assert.equal(r.status, 1);
  assert.match(r.stdout, /^error: could not reach http:\/\/127\.0\.0\.1:1 \(.+\)\n$/);
});

test('exits non-zero with the status and the server reason on a non-2xx reply', async () => {
  const r = await run(example, undefined, { status: 400, body: '{"error":"ids repeat within the brief"}' });
  assert.equal(r.status, 1);
  assert.equal(r.stdout, 'error: dashboard answered 400: ids repeat within the brief\n');
  const r2 = await run(example, undefined, { status: 502, body: '<html>bad gateway</html>' });
  assert.equal(r2.status, 1);
  assert.equal(r2.stdout, 'error: dashboard answered 502\n');
});

const userItems = (n) =>
  Array.from({ length: n }, (_, i) => ({ id: `u-${i}`, verb: '', text: `call the school ${i}`, why: '', badge: { tone: 'none', label: '' }, link: null, carried: null, source: 'user' }));

const broken = (mutate) => {
  const b = JSON.parse(example);
  mutate(b);
  return JSON.stringify(b);
};

for (const [name, input, reason] of [
  ['eight secretary to-dos', broken((b) => b.todo.push(...b.todo.slice(0, 3).map((t, i) => ({ ...t, id: `extra-${i}` })))), 'invalid: brief.todo has 8 secretary items, at most 7'],
  ['sixteen to-dos', broken((b) => b.todo.push(...userItems(10))), 'invalid: brief.todo has 16 items, at most 15'],
  ['a missing dropped list', broken((b) => delete b.dropped), 'invalid: brief.dropped is missing'],
  ['HTML in a user item', broken((b) => (b.todo.find((t) => t.source === 'user').text = 'call <b>school</b>')), 'invalid: brief.todo[5].text has an invalid value'],
  ['a secretary item with an empty verb', broken((b) => (b.todo[0].verb = '')), 'invalid: brief.todo[0].verb should not be empty'],
  ['a secretary item with no link', broken((b) => (b.todo[0].link = null)), 'invalid: brief.todo[0].link should be an object'],
  ['a dropped item without evidence', broken((b) => delete b.dropped[0].evidence), 'invalid: brief.dropped[0].evidence is missing'],
  ['an all-day event marked false', broken((b) => b.today.unshift({ time: 'All day', title: 'Hanukkah, day 3', where: null, prep: null, conflictWith: null, allDay: false })), 'invalid: brief.today[0].allDay should be true'],
  ['an all-day event in a conflict', broken((b) => b.today.unshift({ time: 'All day', title: 'Hanukkah, day 3', where: null, prep: null, conflictWith: 'Standup', allDay: true })), 'invalid: brief.today[0] is all-day and cannot overlap'],
  ['a missing field', broken((b) => delete b.mail), 'invalid: brief.mail is missing'],
  ['an unknown topic state', broken((b) => (b.topics[0].state = 'blocked')), 'invalid: brief.topics[0].state should be one of waiting, progress, done'],
  ['HTML in a text field', broken((b) => (b.summary = 'hi <b>there</b>')), 'invalid: brief.summary has an invalid value "hi <b>there</b>"'],
  ['a bad session link', broken((b) => (b.topics[0].sessions[0].claudeLink = 'https://x')), 'invalid: brief.topics[0].sessions[0].claudeLink has an invalid value "https://x"'],
  ['the wrong version', broken((b) => (b.v = 1)), 'invalid: brief.v should be 2'],
  ['a to-do without an id', broken((b) => delete b.todo[0].id), 'invalid: brief.todo[0].id is missing'],
  ['an id that is not a slug', broken((b) => (b.goal.habits[0].id = 'Apply To')), 'invalid: brief.goal.habits[0].id has an invalid value "Apply To"'],
  ['four goal tasks', broken((b) => b.goal.tasks.push(b.goal.tasks[1])), 'invalid: brief.goal.tasks has 4 items, at most 3'],
  ['an id used twice', broken((b) => (b.goal.tasks[1].id = 'reply-priya')), 'invalid: brief.goal.tasks[1].id "reply-priya" is already used in this brief'],
  ['two one-things', broken((b) => (b.goal.tasks[1].one = true)), 'invalid: brief.goal.tasks has 2 items with "one": true, needs exactly 1'],
  ['no one-thing', broken((b) => delete b.goal.tasks[0].one), 'invalid: brief.goal.tasks has 0 items with "one": true, needs exactly 1'],
  ['an Agent runs row with no action', broken((b) => delete b.agentRuns[0].action), 'invalid: brief.agentRuns[0].action is missing'],
  ['an unknown Agent runs kind', broken((b) => (b.agentRuns[0].kind = 'other')), 'invalid: brief.agentRuns[0].kind should be one of'],
  ['a candidate with no text', broken((b) => delete b.candidates[0].text), 'invalid: brief.candidates[0].text is missing'],
  ['a candidate id of another shape', broken((b) => (b.candidates[0].id = '3')), 'invalid: brief.candidates[0].id has an invalid value "3"'],
  ['not JSON', '{"v": 1,', 'invalid: not JSON'],
]) {
  test(`rejects ${name} with one line and sends nothing`, async () => {
    const r = await run(input);
    assert.equal(r.status, 1);
    assert.deepEqual(seen, []);
    assert.equal(r.stdout.split('\n').filter(Boolean).length, 1);
    assert.ok(r.stdout.startsWith(reason), r.stdout);
  });
}

test('accepts Agent runs rows, an empty list, and a brief without the field', async () => {
  assert.ok(JSON.parse(example).agentRuns.length > 0);
  assert.equal((await run(broken((b) => (b.agentRuns = [])))).status, 0);
  assert.equal((await run(broken((b) => delete b.agentRuns))).status, 0);
});

test('accepts candidates, an empty list, and a brief without the field', async () => {
  assert.ok(JSON.parse(example).candidates.length > 0);
  assert.equal((await run(broken((b) => (b.candidates = [])))).status, 0);
  assert.equal((await run(broken((b) => delete b.candidates))).status, 0);
});

test('accepts an all-day holiday row ahead of the events', async () => {
  const r = await run(broken((b) => b.today.unshift({ time: 'All day', title: 'Hanukkah, day 3', where: null, prep: null, conflictWith: null, allDay: true })));
  assert.equal(r.status, 0, r.stdout);
  assert.match(r.stdout, /^saved /);
});
