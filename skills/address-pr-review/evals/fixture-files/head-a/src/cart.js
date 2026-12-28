function calculateTotal(items) {
  return items.reduce((sum, item) => sum + item.price * item.qty, 0);
}

const DISCOUNTS = { SAVE10: 0.1, SAVE20: 0.2 };

// aply discount code to a total, if valid
function applyDiscount(total, code) {
  const pct = DISCOUNTS[code] || 0;
  return total - total * pct;
}

module.exports = { calculateTotal, applyDiscount };
