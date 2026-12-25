// The tables of A–B's diff tab (ab.js puts them in order):
//   deltaFold    what differs (B − A), instruction by instruction, with the uops per column (the alignment is ab-diff.js's)
//   limitsFold   the limits of both, and the change
//   uopTables    the uop table of each side, whose rows scroll together and mark what differs
//   reportsFold  uiCA's text report of each side

import { h, uopTable, NOTES, watchFit, columnGroup } from './render.js';
import { colorInstr } from './asm-hl.js';
import { signed } from './ab-diff.js';
import { two, sign2, unitOf, ok, tag } from './ab-format.js';
import { VRows, ALL_UP_TO } from './vrows.js';

const STATUS_MARK = { same: '', changed: '•', modified: '~', added: '+', removed: '−' };
const STATUS_TEXT = {
  same: 'same', changed: 'same instruction, other uops', modified: 'changed operands', added: 'only in B', removed: 'only in A',
};

/** the number of rows that differ; d: a comparison's diff (ab-diff.js diffTables) */
export const changes = (d) => Object.entries(d.counts).filter(([k]) => k !== 'same').reduce((n, [, c]) => n + c, 0);

function deltaCell(d, { lowerIsBetter = true, cycles = false } = {}) {
  const cls = d === 0 ? 'ab-d' : `ab-d ${(d < 0) === lowerIsBetter ? 'ab-better' : 'ab-worse'}`;
  return h('td', { class: cls, text: cycles ? (d === 0 ? '' : sign2(d)) : signed(d) });
}

// ---- Δ -----------------------------------------------------------------------------------------------------------------

/** column k starts a group (a line to its left): the issued uops, and the first column after them */
const startsGroup = (columns, k) => k === 0 || (k === 1 && columns[0].name === 'Issued');
const deltaCells = (values, columns) => values.map((v, k) => {
  const td = deltaCell(v);
  if (startsGroup(columns, k)) td.classList.add('grp');
  return td;
});

/**
 * The Δ fold. filter: {onlyChanges}, the checkbox above the table, kept from one result to the next; redraw(): it changed.
 */
export function deltaFold(view, { fold, filter, redraw }) {
  const d = view.cmp.diff;
  const changed = changes(d);
  const detail = Object.entries(d.counts).filter(([, n]) => n > 0).map(([k, n]) => `${n} ${STATUS_TEXT[k]}`).join(', ');
  const only = h('input', { type: 'checkbox', id: 'ab-only-changes', checked: filter.onlyChanges });
  only.checked = filter.onlyChanges;
  only.addEventListener('change', () => { filter.onlyChanges = only.checked; redraw(); });
  const rows = filter.onlyChanges ? d.rows.filter((r) => r.status !== 'same') : d.rows;
  const hidden = d.rows.length - rows.length;
  const foot = h('tr', null, h('td', { class: 'ab-m first' }), h('th', { scope: 'row', class: 'ab-i', text: 'Total' }), h('td', { class: 'ab-i' }), deltaCells(d.totals, d.columns));
  const table = h('table', { class: 'grid ab-diff' }, h('thead', null, deltaHead(d.columns)), deltaBody(rows, d.columns, shownLabels(view)), h('tfoot', null, foot));
  const legend = Object.entries(STATUS_MARK).filter(([k]) => k !== 'same').map(([k, m]) => `${m} ${STATUS_TEXT[k]}`).join(' · ');
  return fold('diff', 'Δ', h('span', { title: `${detail}; B − A, uops per iteration`, text: changed ? `${changed} changed` : 'no change' }),
    h('div', { class: 'table-tools' }, h('label', null, only, ` only changes${hidden ? ` (${hidden} hidden)` : ''}`)),
    watchFit(h('div', { class: 'table-wrap', tabindex: '0', role: 'region', 'aria-label': 'Instruction-by-instruction difference of A and B (B − A)', title: legend }, table)),
    d.portsComparable ? null : h('p', { class: 'hint', text: `${view.a.archKey} and ${view.b.archKey} have different ports: uop counts only` }));
}

/** a response's row -> its shown label (branch targets as labels), for the rows of both sides that have one */
function shownLabels(view) {
  const labels = new Map();
  for (const s of [view.a, view.b]) if (s?.shown) s.response.rows.forEach((r, i) => { if (s.shown[i]) labels.set(r, s.shown[i]); });
  return labels;
}

/** the head row: ports under their group's name, one number each, as in the uop tables (render.js columnGroup) */
function deltaHead(columns) {
  return h('tr', null, h('th', { scope: 'col', class: 'ab-m first', 'aria-label': 'change' }),
    h('th', { scope: 'col', class: 'ab-i', text: 'A' }), h('th', { scope: 'col', class: 'ab-i', text: 'B' }),
    columns.map((c, k) => {
      const cls = startsGroup(columns, k) ? 'grp' : null, g = columnGroup(c.name);
      if (!g) return h('th', { scope: 'col', class: cls, title: c.name, text: c.name === 'Issued' ? 'Δ uops' : c.name });
      const first = k === 0 || columnGroup(columns[k - 1].name)?.group !== g.group;
      return h('th', { scope: 'col', class: [cls, 'pg'].filter(Boolean).join(' '), 'data-col': c.name, title: c.name }, first ? h('span', { class: 'cg', text: g.group }) : null, g.n);
    }));
}

/** the body: a long block is drawn in a window of rows (vrows.js); its sizing row holds each column's widest text */
function deltaBody(rows, columns, labels) {
  const body = h('tbody');
  if (rows.length > ALL_UP_TO) body.append(sizingRow(rows, columns, labels));
  body.vr = new VRows(body, rows.length, (i) => {
    const r = rows[i];
    return h('tr', { class: `ab-${r.status}`, title: STATUS_TEXT[r.status] },
      h('td', { class: 'ab-m first', text: STATUS_MARK[r.status] }),
      instrCell(r.a, labels), instrCell(r.b, labels), deltaCells(r.deltas, columns));
  });
  return body;
}

function sizingRow(rows, columns, labels) {
  const widest = (texts) => texts.reduce((a, t) => (t.length > a.length ? t : a), '');
  const label = (u) => (u ? `${labels.get(u.row) ?? u.label}${u.notes ? ` ${u.notes}` : ''}${u.extras.length ? ` +${u.extras.length}` : ''}` : '');
  const cell = (side) => h('td', { class: 'ab-i' }, h('span', { text: widest(rows.map((r) => label(r[side]))) }));
  return h('tr', { class: 'vr-size', 'aria-hidden': 'true' }, h('td', { class: 'ab-m first', text: '±' }), cell('a'), cell('b'),
    columns.map((c, k) => h('td', { class: startsGroup(columns, k) ? 'ab-d grp' : 'ab-d', text: widest(rows.map((r) => signed(r.deltas[k]))) })));
}

/** an instruction of one side (u: a unit of ab-diff.js, or null: the other side only) */
function instrCell(u, labels) {
  if (!u) return h('td', { class: 'ab-i ab-empty' });
  const extras = u.extras.length ? h('span', { class: 'ab-x', title: `includes ${u.extras.length} uop${u.extras.length === 1 ? '' : 's'} the renamer inserts before it (${u.extras.join(', ')})`, text: ` +${u.extras.length}` }) : null;
  const note = u.notes ? h('span', { class: 'ab-note', title: NOTES[u.notes] ?? null, text: ` ${u.notes}` }) : null;
  return h('td', { class: 'ab-i' }, colorInstr(h('span', { title: u.label }), labels.get(u.row) ?? u.label), note, extras); // (the column can be cut: the whole text)
}

// ---- the limits ----------------------------------------------------------------------------------------------------------

/** The limits fold: each limit of A and B, a bar each on one scale, and the change. */
export function limitsFold(view, { fold }) {
  const cmp = view.cmp;
  const max = Math.max(1e-9, ...cmp.limits.flatMap((l) => [l.a ?? 0, l.b ?? 0]));
  const side = (v, hot) => { // the value and its bar
    const gauge = h('span', { class: 'gauge' + (hot ? ' is-bottleneck' : ''), 'aria-hidden': 'true' }, h('span'));
    gauge.firstChild.style.width = `${Math.min(100, (100 * (v ?? 0)) / max).toFixed(1)}%`;
    return [h('td', { class: hot ? 'is-bottleneck' : null, text: two(v) }), h('td', { class: 'ab-g' }, gauge)];
  };
  const body = h('tbody', null, cmp.limits.map((l) => h('tr', null,
    h('th', { scope: 'row', class: 'first', text: l.name }),
    side(l.a, l.bottleneckA), side(l.b, l.bottleneckB),
    l.delta === null ? h('td', { class: 'ab-d' }) : deltaCell(l.delta, { cycles: true }))));
  const head = h('tr', null, h('th', { scope: 'col', class: 'first', text: cmp.perElement ? 'cycles/element' : 'limit' }), h('th', { scope: 'col', text: 'A' }), h('th', { scope: 'col' }),
    h('th', { scope: 'col', text: 'B' }), h('th', { scope: 'col' }), h('th', { scope: 'col', text: 'Δ' }));
  return fold('limits', 'limits', h('span', { title: `${unitOf(view)} if each were the only bottleneck`, text: 'A vs B' }),
    h('div', { class: 'table-wrap', tabindex: '0', role: 'region', 'aria-label': 'Limits of A and B' }, h('table', { class: 'grid ab-limits' }, h('thead', null, head), body)));
}

// ---- the uop tables ------------------------------------------------------------------------------------------------------

const DIFFERS = 0.005; // two cells that differ by less show the same number

const rowsOf = (s) => s?.response?.rows ?? [];
/** a side's rows by object: row -> index */
const indexOfRows = (s) => new Map(rowsOf(s).map((r, k) => [r, k]));

/** The uop tables of A and B, next to each other or one above the other (workspace.js sideBySide). */
export function uopTables(view) {
  const side = (t, s) => {
    const col = h('div', { class: 'ab-col', 'data-side': t.toLowerCase() });
    if (!s || !ok(s.response)) { col.append(h('div', { class: 'ab-cap' }, tag(t), ' no result')); return col; }
    const r = uopTable(s.response, true, Infinity, { shown: s.shown });
    markChanges(r.table, view, t === 'A' ? 'a' : 'b');
    col.append(h('div', { class: 'ab-cap' }, tag(t), ` ${s.archKey} · ${two(Number(s.response.tp))} cycles/iteration`),
      watchFit(h('div', { class: 'table-wrap', tabindex: '0', role: 'region', 'aria-label': `Uops per instruction of ${t}, average per iteration` }, r.table)));
    return col;
  };
  const stack = h('div', { class: 'ab-stack' }, side('A', view.a), side('B', view.b));
  scrollTogether(stack, view);
  return stack;
}

/** which row of the other side each row goes with (ab-diff.js; without a diff, by number): [A -> B, B -> A] */
function alignedRows(view) {
  const map = [new Map(), new Map()];
  const pair = (ia, ib) => { map[0].set(ia, ib); map[1].set(ib, ia); };
  const d = view.cmp?.diff;
  if (d) {
    const at = [indexOfRows(view.a), indexOfRows(view.b)];
    for (const x of d.rows) {
      if (!x.a || !x.b) continue;
      const ia = at[0].get(x.a.row), ib = at[1].get(x.b.row);
      if (ia !== undefined && ib !== undefined) pair(ia, ib);
    }
  } else for (let k = 0; k < Math.min(rowsOf(view.a).length, rowsOf(view.b).length); k++) pair(k, k);
  return map;
}

/**
 * The two tables' rows scroll together: the row at the top of one brings the row the diff aligns with it to the top of the
 * other; a row only one side has leaves the other where it is.
 */
function scrollTogether(stack, view) {
  const wraps = [...stack.querySelectorAll(':scope > .ab-col > .table-wrap')];
  if (wraps.length !== 2) return;
  const map = alignedRows(view);
  let following = false;
  // (by rows: the row at the top of one table and how far into it, the same in the other; vrows.js offsetOf and rowAt
  // measure a short table's rows, a long one's by its row height)
  const vrOf = (w) => w.querySelector('table')?.vr ?? null;
  wraps.forEach((w, k) => w.addEventListener('scroll', () => {
    if (following) return;
    const other = wraps[1 - k];
    const va = vrOf(w), vb = vrOf(other);
    if (!va || !vb) return;
    const top = va.rowAt(w.scrollTop);
    const j = map[k].get(top);
    if (j === undefined) return;
    const t = vb.offsetOf(j) + (w.scrollTop - va.offsetOf(top));
    if (Math.abs(other.scrollTop - t) < 1) return;
    following = true;
    other.scrollTop = t;
    requestAnimationFrame(() => { following = false; });
  }, { passive: true }));
}

/**
 * What differs, in a side's table itself (the alignment of the Δ fold, ab-diff.js): a row of a changed instruction gets a
 * bar in its side's color and its differing cells a frame; a row only this side has is tinted.
 * (as a decorator of the table's rows, vrows.js: registered first, so the cell positions are the table's own)
 */
function markChanges(table, view, side) {
  const other = side === 'a' ? view.b : view.a;
  if (!view.cmp?.diff || !ok(other?.response) || !table.vr) return;
  const marks = changedRows(table, view, side);
  table.vr.decorate('ab', (tr, k) => {
    const m = marks.get(k);
    if (!m) return;
    if (m.only) { tr.classList.add('abd-only'); tr.title = m.only; return; }
    tr.classList.add('abd-chg');
    for (const c of m.cells) tr.cells[c]?.classList.add('abd-cell');
  });
}

/** the rows of a side's table to mark: index -> {only: the row's title} or {cells: [the index of each differing cell]} */
function changedRows(table, view, side) {
  const names = [...table.tHead.rows[0].cells].slice(2).map((th) => th.dataset.col); // (after the instruction and the notes)
  const columns = view[side].response.columns, otherColumns = view[side === 'a' ? 'b' : 'a'].response.columns;
  const at = indexOfRows(view[side]);
  const marks = new Map();
  for (const x of view.cmp.diff.rows) {
    const mine = side === 'a' ? x.a : x.b, theirs = side === 'a' ? x.b : x.a;
    if (!mine || x.status === 'same') continue;
    const row = at.get(mine.row);
    if (row === undefined) continue;
    if (!theirs) { marks.set(row, { only: side === 'a' ? 'only in A' : 'only in B' }); continue; }
    const cells = [];
    names.forEach((name, k) => {
      const i = columns.indexOf(name), j = otherColumns.indexOf(name);
      if (i < 0 || j < 0) return;
      if (Math.abs((mine.values[i] ?? 0) - (theirs.values[j] ?? 0)) >= DIFFERS) cells.push(k + 2);
    });
    marks.set(row, { cells });
  }
  return marks;
}

// ---- the reports ---------------------------------------------------------------------------------------------------------

const SMALL_REPORT = 50000; // characters

/**
 * uiCA's text reports, a fold. The texts go into the page when it is opened (a long block's reports are hundreds of kB to
 * lay out); a short block's at once.
 */
export function reportsFold(view, { fold }) {
  const pres = []; // [the element, its text]
  const report = (t, s) => {
    const pre = h('pre', { class: 'report', tabindex: '0', 'aria-label': `uiCA report of ${t}` });
    pres.push([pre, typeof s?.response?.text === 'string' ? s.response.text : '']);
    return h('div', { class: 'ab-col' }, h('div', { class: 'ab-cap' }, tag(t)), pre);
  };
  const row = fold('report', 'text', 'uiCA reports', h('div', { class: 'ab-pair' }, report('A', view.a), report('B', view.b)));
  const details = row.querySelector('details');
  const small = pres.every(([, text]) => text.length < SMALL_REPORT);
  const fill = () => { if (details.open || small) for (const [pre, text] of pres) if (!pre.firstChild && text) pre.textContent = text; };
  details.addEventListener('toggle', fill);
  fill();
  return row;
}
