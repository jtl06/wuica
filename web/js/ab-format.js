// The small pieces the A–B view's modules share: how numbers are written, and the row, tag and separator elements.

import { h } from './render.js';
import { cycles, signedCycles } from './ab-diff.js';

export const two = cycles; // (two decimals; three significant digits below 0.1)
export function percent(p) {
  if (p === null || !Number.isFinite(p)) return '';
  const a = Math.abs(p);
  return `${p < 0 ? '−' : '+'}${a < 10 ? a.toFixed(1) : String(Math.round(a))}%`;
}
export const sign2 = (v) => (v === 0 ? '0' : signedCycles(v)); // cycle counts (0: the same)
export const plural = (n, word) => `${n} ${word}${n === 1 ? '' : 's'}`;
/** what the view's numbers count (elements per iteration given: ab-work.js) */
export const unitOf = (view) => (view.cmp.perElement ? 'cycles/element' : 'cycles/iteration');

/** true for a response with a result (not an error, not missing) */
export const ok = (r) => !!r && typeof r === 'object' && !('error' in r) && Array.isArray(r.rows) && Array.isArray(r.columns);

/** a row whose content says what it is: its label is for screen readers only */
export const lead = (label, ...content) => h('div', { class: 'row lead' }, h('div', { class: 'label', text: label }), h('div', { class: 'field' }, ...content));
export const sep = () => h('span', { class: 'sep', text: ' · ' });
/** the tag of a side: 'A' or 'B' */
export const tag = (t) => h('span', { class: `ab-tag${t === 'B' ? ' b' : ''}`, text: t });
