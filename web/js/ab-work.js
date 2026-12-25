// Elements per iteration (state.aWork, state.bWork): the elements (or bytes) one iteration of each side processes. Given, A
// and B are compared per element: the headline, the limits and the table per CPU. They apply as they are typed, without a
// new analysis. Code that replaces a side's code (a paste or typing over most of it, an import, an example, A → B) resets
// its count; an edit of the code marks the count (it may no longer be right) until the field is visited or the count typed.
//
// In single mode A's count is the page's, and the box offers the number of elements the loop's index says ("4?").

import { h } from './render.js';
import { ok } from './ab-format.js';
import { indexElements } from './steps.js';
import { LIMITS } from './url-state.js';

const REMEMBERED = 64; // codes whose count is kept, per side

// (per mode: single mode has one count, the page's)
const workTitle = (ab) => `elements per iteration: the elements (or bytes) one iteration processes; ${ab ? 'A and B are then compared per element' : 'the result is then per element'}`;

/** a small number field for a side's row: {input, label} */
function workField(side, ab) {
  const input = h('input', { type: 'number', id: `${side}-work`, class: 'ab-work-in', min: 1, max: LIMITS.aWork[1], step: 1, inputmode: 'numeric', value: 1 });
  const label = h('label', { class: 'inline ab-work', title: workTitle(ab) }, h('span', { class: 'ab-work-k', text: 'elems' }), input);
  return { input, label };
}

/**
 * Single mode: "4?" in the box's free half, when the loop's scaled index advances by 4 (steps.js; a click fills the box).
 * In the box, as the row has no room for it at 1440 px and must not wrap; not to click while the code is not the one it
 * is from. field: A's field; codeA(): the code in A's box; accept(n): the offer was clicked.
 */
function createOffer(state, field, codeA, accept) {
  const button = h('button', { type: 'button', class: 'plain ab-offer', hidden: true });
  field.input.after(button);
  let offered = { n: /** @type {number | null} */ (null), code: '' };
  function paint() {
    const on = offered.n !== null && !state.ab && state.aWork === 1;
    button.hidden = !on;
    field.label.classList.toggle('offered', on);
    if (!on) return;
    button.textContent = `${offered.n}?`;
    button.setAttribute('aria-label', `elems ${offered.n}?`);
    button.title = `the loop's index advances by ${offered.n} per iteration: count cycles per element`;
    button.disabled = codeA() !== offered.code;
  }
  button.addEventListener('click', (e) => { accept(offered.n); if (e.detail === 0) field.input.focus(); });
  return { paint, set(n, code) { offered = { n, code }; paint(); } };
}

/**
 * The counts of both sides and their fields.
 * api: the page's (ab.js); codeB(): the code in B's box; onCounts(): A–B: the counts were painted, and may differ from those
 * the shown comparison was weighed with.
 */
export function createWorkCounts(api, { codeB, onCounts }) {
  const { state } = api;
  const codeA = () => api.el.code.value;
  // given: the code the count was given for (an edit of the code marks a count that is not 1); known: code -> its count, in
  // this session: an undo that brings the code back brings its count back
  const sides = {
    a: { ...workField('a', state.ab), code: codeA, key: 'aWork', given: '', known: new Map() },
    b: { ...workField('b', state.ab), code: codeB, key: 'bWork', given: '', known: new Map() },
  };
  const offer = createOffer(state, sides.a, codeA, (n) => setCounts({ aWork: n }));

  /** true when the side's code changed since its count was set */
  function flagged(s) { const x = sides[s]; return state[x.key] !== 1 && x.code() !== x.given; }

  let single = [1, false]; // (single mode: the count and its mark the result was last drawn with)
  function paint() {
    for (const s of ['a', 'b']) {
      const x = sides[s];
      if (document.activeElement !== x.input || Number(x.input.value) !== state[x.key]) x.input.value = state[x.key];
      const flag = flagged(s);
      x.label.classList.toggle('flag', flag);
      x.input.setAttribute('aria-invalid', flag ? 'true' : 'false');
      x.label.title = flag ? `${workTitle(state.ab)}. ${state.ab ? `${s.toUpperCase()}'s code` : 'The code'} changed since it was set: check it (or confirm it: type it again)` : workTitle(state.ab);
    }
    offer.paint();
    // a count changed by any route (typed, swap, A → B, a link, an example): the shown comparison is weighed again;
    // in single mode the result (A's count, or its mark)
    if (state.ab) onCounts();
    else if (single[0] !== state.aWork || single[1] !== flagged('a')) { single = [state.aWork, flagged('a')]; api.redraw?.(); }
  }

  /** the side's count is right for the code shown now (set, confirmed, or the code was replaced), and remembered for it */
  function settle(s) {
    const { code, key, known } = sides[s], text = code();
    sides[s].given = text;
    known.delete(text); known.set(text, state[key]);
    if (known.size > REMEMBERED) known.delete(known.keys().next().value);
  }

  /** the count of other code put in place of the old one: 1; typed or pasted (remember), the one that code had in this
   * session (an undo of a paste), else 1 */
  function replaced(s, remember) {
    const x = sides[s], w = (remember ? x.known.get(x.code()) : undefined) ?? 1;
    if (state[x.key] !== w) { state[x.key] = w; api.changed(); }
    settle(s); paint();
  }

  // a count typed: applied at once (no new analysis: the shown result is weighed again); a field left (final) empty or out
  // of range goes back to the count in use
  function typed(s, { final = false } = {}) {
    const { input, key } = sides[s], n = Number(input.value);
    const valid = input.value !== '' && Number.isInteger(n) && n >= LIMITS[key][0] && n <= LIMITS[key][1];
    if (!valid) { if (final) input.value = state[key]; return; }
    const other = n !== state[key];
    state[key] = n;
    settle(s);
    paint();
    if (other) api.changed();
  }

  /** counts offered by the page ({aWork, bWork} or one of them), all at once */
  function setCounts(counts) {
    Object.assign(state, counts);
    for (const s of ['a', 'b']) if (sides[s].key in counts) settle(s);
    paint();
    api.changed();
  }

  for (const s of ['a', 'b']) {
    const { input } = sides[s];
    input.addEventListener('input', () => typed(s));
    input.addEventListener('change', () => typed(s, { final: true }));
    input.addEventListener('focus', () => { settle(s); paint(); }); // visited: the count is confirmed for this code
  }
  api.el.code.addEventListener('input', () => paint()); // (single mode too: the result's "?" follows the mark)

  return {
    labelA: sides.a.label, labelB: sides.b.label,
    flagged, paint, settle, replaced, setCounts,
    /** the side's count is marked as after an edit, whatever its code */
    mark(s) { sides[s].given = '\u0000'; paint(); },
    /** single mode: the result shown (null: none) and the code it is of: offers the elements its index says */
    offer(response, code = '') { offer.set(ok(response) ? indexElements(response) : null, code); },
    focusA() { sides.a.input.focus(); },
  };
}
