const test = require('node:test');
const assert = require('node:assert/strict');
const { applyDiscount } = require('../src/cart');

test('applyDiscount rounds to the nearest cent', () => {
  assert.strictEqual(applyDiscount(19.99, 'SAVE10'), 17.99);
});
