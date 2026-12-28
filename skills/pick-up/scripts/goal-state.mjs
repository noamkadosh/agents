#!/usr/bin/env node
// Asks the dashboard what today's brief carries forward and prints its reply, as JSON:
//   { previous, carry, streaks, lastActionDays }
// previous: the newest brief before today, or null. carry: its to-dos and goal tasks left
// unchecked, each with "carried" already counted up and its "one"/"goal" flags dropped for
// today's brief to set afresh. streaks: days in a row each of its habits was checked off, up
// to yesterday. lastActionDays: days since any goal item was checked off (0 today), or null
// when none in 30 days. The dashboard computes it all from its database.
// Usage: goal-state.mjs [YYYY-MM-DD, default today in PT]. Reads $BRIEF_API_URL.
// Unset variable, unreachable dashboard or a refusal prints "error: <reason>" and exits 1.
const today = process.argv[2] || new Intl.DateTimeFormat('en-CA', { timeZone: 'America/Los_Angeles' }).format(new Date());

const fail = (reason) => {
  console.log(`error: ${reason}`);
  process.exit(1);
};
const base = process.env.BRIEF_API_URL?.replace(/\/+$/, '');
if (!base) fail('BRIEF_API_URL is not set');
let res;
try {
  res = await fetch(`${base}/api/goal-state/${today}`);
} catch (e) {
  fail(`could not reach ${base} (${e.cause?.code ?? e.cause?.message ?? e.message})`);
}
if (!res.ok) {
  const reason = await res.json().then((b) => b?.error, () => undefined);
  fail(`dashboard answered ${res.status}${typeof reason === 'string' ? `: ${reason.split('\n')[0]}` : ''}`);
}
let state;
try {
  state = await res.json();
} catch {
  fail(`dashboard answered ${res.status} with a non-JSON body`);
}
console.log(JSON.stringify(state, null, 2));
