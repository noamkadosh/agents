function calculateTotal(items) {
  return items.reduce((sum, item) => sum + item.price * item.qty, 0);
}

const DISCOUNTS = { SAVE10: 0.1, SAVE20: 0.2 };

// apply discount code to a total, if valid
function applyDiscount(total, code) {
  const pct = DISCOUNTS[code] || 0;
  return Math.round((total - total * pct) * 100) / 100;
}

module.exports = { calculateTotal, applyDiscount };
