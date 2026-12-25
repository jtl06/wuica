// A–B mode: two versions of a block. Side A is the page's own editor (#code, with the format, examples, cpu and
// options in the toolbar above it, which is A's row); this module adds the "single / A–B" switch, side B under A (one
// row of its own: format, cpu, elements per iteration), swap and copy, and the comparison view: a two-line headline,
// the table of A and B per checked CPU (ab-cpus.js, from app.js), and the "diff" tab of the result workspace
// (workspace.js): what differs, instruction by instruction (open), the uop tables of A and B, the limits, the issue slots
// and the text reports; the tables first where nothing differs. The other tabs are the page's views, of one side at a time (app.js).
//
// This file wires the parts together:
//   ab-side-b.js    side B's editor, its messages and its machine code
//   ab-work.js      the elements per iteration of both sides (aWork, bWork) and their fields
//   ab-run.js       the analyses of both sides, and what a drawn view holds
//   ab-headline.js  the headline
//   ab-folds.js     the parts of the diff tab that open and close (fold, arrange)
//   ab-tables.js    what is in them: what differs (Δ), the limits, the uop tables of A and B (markChanges), the reports
//   ab-format.js    numbers, tags and rows, as all of them write them
//   ab-diff.js      the comparison itself (no DOM)
//
// Its state is part of the page's state (url-state.js: ab, bMode, bSyntax, bArch, bText, aWork, bWork), so a link
// carries both sides. The page (app.js) runs the analyses: inputs() gets the machine code of both sides,
// analyze() runs them, draw() shows the result. All text goes in through textContent.

import { h } from './render.js';
import { createWorkCounts } from './ab-work.js';
import { createSideB } from './ab-side-b.js';
import { analyzeSides, weigh } from './ab-run.js';
import { headline, summary, watchHeadlineFit } from './ab-headline.js';
import { createFolds } from './ab-folds.js';
import { deltaFold, limitsFold, uopTables, reportsFold, changes } from './ab-tables.js';

/** The switch "single / A–B", with swap and copy beside it in A–B mode, above the code: {single, ab, swap, copy} */
function addSwitch(codeBox) {
  const single = h('input', { type: 'radio', name: 'compare', value: 'single', id: 'cmp-single' });
  const ab = h('input', { type: 'radio', name: 'compare', value: 'ab', id: 'cmp-ab' });
  const swap = h('button', { type: 'button', id: 'ab-swap', title: 'exchange the two sides: code, input format, cpu and elements' }, 'swap');
  const copy = h('button', { type: 'button', id: 'ab-copy', title: 'replace B with a copy of A' }, 'A → B');
  const row = h('div', { class: 'ab-switch' },
    h('div', { class: 'choice', role: 'radiogroup', 'aria-label': 'compare', title: 'one block, or two versions' },
      h('label', null, single, 'single'), h('label', null, ab, 'A–B')),
    h('span', { class: 'ab-tools ab-only' }, swap, copy));
  const heading = document.getElementById('h-input');
  if (heading) heading.after(row); else codeBox.closest('section')?.prepend(row);
  return { single, ab, swap, copy };
}

/**
 * What the switch, copy and swap do. api: the page's (createAB); sideB, work: B's editor and the counts; paint(): every
 * control from the state
 */
function wireSwitch({ single, ab, swap, copy }, { api, sideB, work, paint }) {
  const { state } = api;
  /** B becomes a copy of A, its count and its loop too */
  function copyA() {
    sideB.setCode(api.getA(), { work: state.aWork });
    api.copiedA?.();
  }
  function setActive(on) {
    if (on === state.ab) return;
    state.ab = on;
    if (on && state.bText.trim() === '') {
      const demo = api.demo?.(); // the default example in A: a demo pair
      if (demo) { api.setA(demo.a, { run: false }); sideB.setCode(demo.b); state.aWork = 1; work.settle('a'); } else copyA();
    }
    paint();
    api.toggled();
  }
  function swapSides() {
    const a = api.getA();
    const b = { mode: state.bMode, syntax: state.bSyntax, text: state.bText };
    const { aWork, bWork } = state;
    const loops = { loopA: state.loop, loopB: state.bLoop };
    if (sideB.hasOtherCpu()) [state.arch, state.bArch] = [state.bArch, state.arch];
    sideB.setCode(a, { work: aWork });
    api.setA(b, { run: false });
    api.swapped?.(loops); // (the loops change sides too)
    state.aWork = bWork;
    work.settle('a');
    paint();
    api.changed({ rerun: true, now: true });
  }
  single.addEventListener('change', () => { if (single.checked) setActive(false); });
  ab.addEventListener('change', () => { if (ab.checked) setActive(true); });
  copy.addEventListener('click', () => {
    copyA();
    paint();
    api.changed({ rerun: true, now: true });
    sideB.code.focus();
  });
  swap.addEventListener('click', swapSides);
}

/**
 * Side A: the page's toolbar is its row (a tag in front, the elements at the end: single mode too, A's count is the page's).
 * The editor's own elements go into a column (display: contents outside A–B mode: the layout does not change).
 * {field: the page's code field, about: the hidden text that says A's format and CPU}
 */
function addSideA(el, workLabel) {
  const field = el.code.closest('.code-field') ?? el.code.parentElement; // (the box itself is in asm-hl.js's wrapper)
  const column = h('div', { class: 'field ab-a-col' });
  column.append(...field.childNodes);
  field.append(column);
  const about = h('span', { class: 'ab-desc vh' });
  const head = h('span', { class: 'ab-head ab-a ab-only', title: 'A: the input format here and the marked CPU' }, h('span', { class: 'ab-tag', text: 'A' }), about);
  const toolbar = el.toolbar ?? field.previousElementSibling;
  if (toolbar) { toolbar.prepend(head); toolbar.append(workLabel); } else column.prepend(head, workLabel);
  return { field, about };
}

/**
 * The diff tab of a view: something differs: Δ first, open, then the tables, a fold too (closed where the pane has no room
 * for both: ab-folds.js arrange); else the tables, and Δ closed under them.
 */
function diffTab(view, { folds, filter, redraw }) {
  const { fold } = folds;
  const parts = [uopTables(view)];
  let arranged = null;
  folds.forget();
  if (view.cmp.okA && view.cmp.okB) {
    const delta = deltaFold(view, { fold, filter, redraw });
    if (changes(view.cmp.diff)) {
      const tables = fold('tables', 'tables', 'uops of A and B', parts[0]);
      parts.splice(0, 1, delta, tables);
      for (const r of parts) r.classList.add('ab-part');
      arranged = folds.arrange(delta.querySelector('details'), tables.querySelector('details'));
    } else parts.push(delta);
    parts.push(limitsFold(view, { fold }));
  }
  parts.push(h('div', { class: 'ab-slots-slot', hidden: true }), reportsFold(view, { fold }));
  // the first tab of the result (workspace.js): its content says what it is
  const main = h('div', { class: 'row lead ws-main', id: 'ab-main', 'data-tab': 'diff' }, h('div', { class: 'label', text: 'uops' }), h('div', { class: 'field' }, ...parts));
  return Object.assign(main, { arrange: arranged }); // (for workspace.js)
}

// api (from app.js):
//   state, el: {code, body, toolbar}, archItems() -> Map, archTitle(key, experimental), ensureAssembler(), ensureTable(key),
//   machineCodeA(runId) -> bytes | null (shows A's messages), getA() / setA({mode, syntax, text}, {run}),
//   changed({rerun}), toggled() (the mode changed), writeControls(), watchLinks(textarea, side, messages), demo() -> {a, b} | null,
//   srcA() -> side A's analyzed assembly lines (branch-label.js), replaced(inputEvent) -> true for a paste rather than typing, redraw() (the shown comparison again: the counts changed), cpusBox (the table per CPU, ab-cpus.js)
export function createAB(api) {
  const { state, el } = api;
  const filter = { onlyChanges: false }; // (of the Δ table)
  let shown = null; // the view on the page

  const buttons = addSwitch(el.code);
  const work = createWorkCounts(api, {
    codeB: () => sideB.code.value,
    onCounts() { if (shown && (shown.workA !== state.aWork || shown.workB !== state.bWork)) reweigh(); },
  });
  const sideA = addSideA(el, work.labelA);
  const sideB = createSideB({ api, field: sideA.field, work, paint });
  watchHeadlineFit(document.getElementById('result-body'));
  const folds = createFolds();

  /** every control from the state */
  function paint() {
    document.body.classList.toggle('ab-on', state.ab);
    sideA.field.classList.toggle('ab-grid', state.ab);
    buttons.single.checked = !state.ab;
    buttons.ab.checked = state.ab;
    sideB.paint();
    sideA.about.textContent = `${state.mode === 'asm' ? `asm (${state.syntax === 'att' ? 'AT&T' : 'Intel'})` : 'hex'} · ${state.arch}`;
    work.paint();
  }
  wireSwitch(buttons, { api, sideB, work, paint });

  // ---- running ----------------------------------------------------------------------------------------------------------
  // The machine code of both sides ({a: {bytes, arch} | null, b: ...}), or null if neither side has any (the
  // messages say why).
  async function inputs(runId, current) {
    const a = await api.machineCodeA(runId);
    if (!current()) return null;
    const b = await sideB.machineCode(current);
    if (!current() || (!a && !b)) return null;
    return { a: a ? { bytes: a, arch: state.arch } : null, b: b ? { bytes: b, arch: sideB.arch() } : null };
  }

  /** what ab-run.js needs to know of a side besides its machine code */
  const about = (side) => ({
    ...(side === 'a' ? { text: api.getA().text, mode: state.mode, source: api.srcA?.() ?? null } : { text: sideB.code.value, mode: state.bMode, source: sideB.source() }),
    loop: api.picks?.()[side] ?? null,
  });
  // analyzeFn(hex, archKey) -> response
  async function analyze(input, analyzeFn, current) {
    const view = await analyzeSides(input, { api, analyzeFn, current, about });
    return view && weigh(view, state);
  }

  // what a result depends on, besides side A and the options (app.js adds this to its own key); not the counts: they
  // weigh the result without a new analysis
  const key = () => (state.ab ? JSON.stringify([state.bMode, state.bMode === 'asm' ? state.bSyntax : '', sideB.code.value, sideB.arch()]) : '');

  // ---- the view -----------------------------------------------------------------------------------------------------------
  // On top the headline; under it the result's tabs, of which this module draws the first one, "diff".
  function draw(view) {
    shown = view;
    if (!view) return;
    const main = diffTab(view, { folds, filter, redraw: () => draw(shown) });
    // the tab row (workspace.js) and the table per CPU stay in the page, and the focus with them (a tab, a row's button)
    const keep = el.body.contains(document.activeElement) ? /** @type {HTMLElement} */ (document.activeElement) : null;
    const strip = el.body.querySelector(':scope > .view-tabs');
    el.body.replaceChildren(...[api.cpusBox, headline(view, { api, work }), strip, main].filter(Boolean));
    if (keep?.isConnected && document.activeElement !== keep) keep.focus({ preventScroll: true });
    api.drawn?.(el.body, view); // more parts of other modules (ab-slots.js)
  }
  // the counts changed: the shown comparison is weighed again and drawn
  function reweigh() { if (shown) { weigh(shown, state); if (api.redraw) api.redraw(); else draw(shown); } }

  paint();
  work.settle('a'); work.settle('b');
  return {
    active: () => state.ab,
    paint, inputs, analyze, draw, summary, key,
    setB(code) { sideB.setCode(code); paint(); api.changed({ now: true }); },
    // side A's code was replaced (an example, an import): its count starts again at 1
    replacedA({ remember = false } = {}) { work.replaced('a', remember); },
    // B's code was replaced by other code (a paste over it): its count starts again at 1
    replacedB({ remember = false } = {}) { work.replaced('b', remember); },
    // another loop of the same text picked: its count is marked as after an edit (another loop does other work)
    markWork: (s) => work.mark(s),
    // a side's code is the same machine code in another form (asm <-> hex), or came with its count (a link): its count
    // stays right
    settleCode(s) { work.settle(s); work.paint(); },
    flagged: (s) => work.flagged(s),
    // single mode: the result shown (null: none) and the code it is of: offers the elements its index says
    offer: work.offer,
    // the root of a side's table (the page's views of that side shade and point at its rows)
    sideRoot: (s) => el.body.querySelector(`#ab-main .ab-col[data-side="${s}"]`),
    getB: () => ({ mode: state.bMode, syntax: state.bSyntax, text: sideB.code.value }),
    hasMessages: () => state.ab && sideB.hasMessages(),
    clearMessages: () => sideB.clearMessages(),
    textareaB: sideB.code,
  };
}
