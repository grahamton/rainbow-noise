// A mix as a link: #mix=white,pink,brown,green,warmth in whole percentages.
// Volume is left out, so a link never changes how loud someone's device plays.
export const SHARED_KEYS = ['white', 'pink', 'brown', 'green', 'warmth'];

export function mixHash(values) {
  return `#mix=${SHARED_KEYS.map(k => Math.round(values[k] * 100)).join(',')}`;
}

// The controls in a link's hash, or null if it isn't a whole, valid mix.
export function parseMix(hash) {
  const match = /^#mix=(\d{1,3}(?:,\d{1,3}){4})$/.exec(hash);
  if (!match) return null;
  const parts = match[1].split(',').map(Number);
  if (parts.some(n => n > 100)) return null;
  return Object.fromEntries(SHARED_KEYS.map((k, i) => [k, parts[i] / 100]));
}
