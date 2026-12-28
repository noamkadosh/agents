import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import http from 'node:http';
import path from 'node:path';
import { after, before, test } from 'node:test';

const script = path.join(import.meta.dirname, 'goal-state.mjs');

// A stand-in for the dashboard: records each request and answers with `reply`. The carry-over
// rules themselves are tested where they live, in the dashboard's goal-state tests.
let server;
let url;
let seen = [];
let reply;
before(async () => {
  server = http.createServer((req, res) => {
    seen.push({ method: req.method, url: req.url });
    res.writeHead(reply.status, { 'content-type': 'application/json' }).end(reply.body);
  });
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  url = `http://127.0.0.1:${server.address().port}`;
});
after(() => server.close());

const run = (args, env = { BRIEF_API_URL: url }, answer = { status: 200, body: '{}' }) => {
  seen = [];
  reply = answer;
  const { BRIEF_API_URL: _, ...rest } = process.env;
  return new Promise((done) => {
    const p = spawn('node', [script, ...args], { env: { ...rest, ...env } });
    let stdout = '';
    p.stdout.on('data', (d) => (stdout += d));
    p.on('close', (status) => done({ status, stdout }));
  });
};

test('asks GET /api/goal-state/<date> and prints the reply', async () => {
  const state = { previous: '2026-12-11', carry: [{ id: 'a', carried: 1 }], streaks: { apply: 2 }, lastActionDays: 3 };
  const r = await run(['2026-12-12'], { BRIEF_API_URL: `${url}/` }, { status: 200, body: JSON.stringify(state) });
  assert.equal(r.status, 0, r.stdout);
  assert.deepEqual(seen, [{ method: 'GET', url: '/api/goal-state/2026-12-12' }]);
  assert.deepEqual(JSON.parse(r.stdout), state);
});

test('defaults the date to today in PT', async () => {
  await run([]);
  assert.match(seen[0].url, /^\/api\/goal-state\/\d{4}-\d{2}-\d{2}$/);
});

test('an unset variable exits 1 with one line and sends nothing', async () => {
  const r = await run(['2026-12-12'], {});
  assert.equal(r.status, 1);
  assert.match(r.stdout, /^error: BRIEF_API_URL is not set\n$/);
  assert.equal(seen.length, 0);
});

test('an unreachable dashboard exits 1 with one line', async () => {
  const r = await run(['2026-12-12'], { BRIEF_API_URL: 'http://127.0.0.1:1' });
  assert.equal(r.status, 1);
  assert.match(r.stdout, /^error: could not reach http:\/\/127\.0\.0\.1:1 \(.*\)\n$/);
});

test('a non-2xx answer exits 1 with its status and reason', async () => {
  const r = await run(['nope'], undefined, { status: 400, body: '{"error":"bad date"}' });
  assert.equal(r.status, 1);
  assert.equal(r.stdout, 'error: dashboard answered 400: bad date\n');
  const r2 = await run(['2026-12-12'], undefined, { status: 500, body: 'oops' });
  assert.equal(r2.stdout, 'error: dashboard answered 500\n');
});

test('a 2xx answer that is not JSON exits 1 with one line', async () => {
  const r = await run(['2026-12-12'], undefined, { status: 200, body: '<html>proxy</html>' });
  assert.equal(r.status, 1);
  assert.equal(r.stdout, 'error: dashboard answered 200 with a non-JSON body\n');
});
