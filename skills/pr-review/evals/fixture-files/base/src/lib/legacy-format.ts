// Pre-existing helper. Not touched by the PR under review.
export function fmt(n: number) {
  return n.toFixed(2) + "%";   // silently wrong for values already in percent
}
