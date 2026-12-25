// The alignment sweep, a panel below the result: the focused CPU's throughput at every alignment offset, as a chart. A click
// on a point or the arrow keys set the page's offset.

import { h } from './render.js';
import { setCopy } from './copy-view.js';
import { sweep as sweepText, offsetRanges } from './markdown.js';
import { sweepData, sweepLayout, sweepKey, SWEEP_OFFSETS } from './compare.js';
import { createPanel, fmtTp } from './compare-panel.js';

const SVG = 'http://www.w3.org/2000/svg';
const HEIGHT = 120;
const LAST = SWEEP_OFFSETS - 1;
const OFFSETS = Array.from({ length: SWEEP_OFFSETS }, (_, k) => k);

function svg(tag, attrs, ...children) {
  const el = document.createElementNS(SVG, tag);
  for (const [k, v] of Object.entries(attrs ?? {})) if (v !== null && v !== undefined && v !== false) el.setAttribute(k, String(v));
  for (const c of children) if (c) el.append(c instanceof Node ? c : document.createTextNode(String(c)));
  return el;
}

/** The panel of the sweep: {panel, resetCursor()}. shared: {env, runner, main} (compare-view.js) */
export function createSweepPanel(shared) {
  const { env, main } = shared;
  let cursor = null; // the offset shown as current (moves at once on a click or key, before the page reruns)
  const panel = createPanel(shared, {
    details: env.els.sweep, info: env.els.sweepInfo, body: env.els.sweepBody,
    keyOf: (i) => sweepKey(i.hex, i.arch, i.options),
    jobsFor: (i) => OFFSETS.map((k) => ({ id: k, arch: i.arch, options: { ...i.options, alignmentOffset: k } })),
    label: () => `${main.input?.arch ?? ''}`,
    draw,
  });

  function pick(k) {
    k = Math.max(0, Math.min(LAST, k));
    cursor = k;
    panel.redraw();
    env.onAlign(k);
  }

  function draw(p) {
    const d = sweepData(OFFSETS.map((k) => p.results.get(k)));
    const arch = main.input?.arch ?? '';
    setCopy('sweep', { what: 'the sweep', md: () => sweepText(d, arch), csv: () => `offset,cycles\r\n${d.values.map((v, i) => `${i},${v === null ? '' : v}`).join('\r\n')}\r\n` });
    const current = cursor ?? main.input?.options.alignmentOffset ?? 0;
    const width = Math.max(240, Math.round((p.body.clientWidth || 602) - 2)); // inside the 1px border
    const parts = [
      sweepHead(d, current),
      h('div', { class: 'sweep-wrap', title: 'cycles/iteration at each alignment offset (0–63) of the first byte' }, chart(d, current, width, pick)),
    ];
    if (p.waitingForClick) parts.unshift(p.runButton(SWEEP_OFFSETS));
    p.body.replaceChildren(...parts);
  }

  // redraw the chart for a new width
  if (typeof ResizeObserver === 'function') {
    let w = 0;
    new ResizeObserver(() => {
      const nw = Math.round(panel.body.clientWidth);
      if (nw && nw !== w && panel.shownKey) { w = nw; panel.redraw(); }
      else w = nw;
    }).observe(panel.body);
  }

  /** the page's offset is the current one again */
  function resetCursor() { cursor = null; }

  return { panel, resetCursor };
}

/** "min 1.00 · max 2.00 · offset 3: 1.00 cycles/iteration"; d: compare.js sweepData */
function sweepHead(d, current) {
  const value = (v) => h('span', { class: 'v', text: v });
  const sep = () => h('span', { class: 'sep', text: ' · ' });
  let head;
  if (d.min === null) head = h('span', { class: 'hint', text: d.failed.length === SWEEP_OFFSETS ? 'failed' : '…' });
  else if (d.flat && d.complete) head = h('span', null, value(fmtTp(d.min)), ' cycles/iteration at every offset');
  else {
    head = [
      h('span', { class: 'min', title: `offsets ${offsetRanges(d.minAt)}` }, 'min ', value(fmtTp(d.min))),
      sep(),
      h('span', { class: 'max', title: `offsets ${offsetRanges(d.maxAt)}` }, 'max ', value(fmtTp(d.max))),
    ];
  }
  const at = d.values[current];
  return h('p', { class: 'sweep-head' }, head, d.flat && d.complete ? null
    : [sep(), h('span', { class: 'at' }, `offset ${current}: `, value(at === null ? '…' : fmtTp(at)), ' cycles/iteration')]);
}

/** the chart, a slider over the offsets; onPick(offset): a click on a point, or a key */
function chart(d, current, width, onPick) {
  const L = sweepLayout(d, { width, height: HEIGHT, left: 44, right: 8, top: 8, bottom: 20 });
  const valueText = (k) => (d.values[k] === null ? (d.failed.includes(k) ? 'failed' : 'not analyzed yet') : `${fmtTp(d.values[k])} cycles/iteration`);
  const g = svg('svg', {
    class: 'sweep-chart', width, height: HEIGHT, viewBox: `0 0 ${width} ${HEIGHT}`, role: 'slider', tabindex: '0', 'data-focus': 'chart',
    'aria-label': 'alignment offset', 'aria-orientation': 'horizontal', 'aria-valuemin': 0, 'aria-valuemax': LAST,
    'aria-valuenow': current, 'aria-valuetext': `offset ${current}: ${valueText(current)}`,
  });
  g.append(...axes(d, L), ...lineAndPoints(d, L, current));
  // a column per offset: hover target, tooltip and click
  for (const pt of L.points) {
    g.append(svg('rect', { class: 'hit', x: (pt.x - L.step / 2).toFixed(1), y: 0, width: L.step.toFixed(2), height: HEIGHT, 'data-offset': pt.offset },
      svg('title', null, `offset ${pt.offset}: ${valueText(pt.offset)}`)));
  }
  g.addEventListener('click', (e) => {
    const k = e.target?.getAttribute?.('data-offset');
    if (k !== null && k !== undefined) onPick(Number(k));
  });
  g.addEventListener('keydown', (e) => {
    const moves = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1, PageDown: -8, PageUp: 8 };
    let k = null;
    if (e.key in moves) k = current + moves[e.key];
    else if (e.key === 'Home') k = 0;
    else if (e.key === 'End') k = LAST;
    if (k === null) return;
    e.preventDefault();
    onPick(k);
  });
  return g;
}

/** guides at the 16-byte boundaries, and the axis labels; L: compare.js sweepLayout */
function axes(d, L) {
  const out = [16, 32, 48].map((k) => { const x = L.x0 + k * L.step; return svg('line', { class: 'guide', x1: x, x2: x, y1: L.y0, y2: L.y1 }); });
  for (const k of [0, 16, 32, 48, 63]) out.push(svg('text', { class: 'ax', x: L.points[k].x, y: HEIGHT - 5, 'text-anchor': 'middle' }, String(k)));
  if (d.min === null) return out;
  const cycles = (v) => svg('text', { class: 'ax', x: L.x0 - 6, y: L.yOf(v) + 4, 'text-anchor': 'end' }, fmtTp(v));
  out.push(cycles(d.max));
  if (!d.flat) out.push(cycles(d.min));
  return out;
}

/** the line (broken where there is no value), the points, the current offset */
function lineAndPoints(d, L, current) {
  const out = [];
  let run = [];
  const flush = () => { if (run.length > 1) out.push(svg('polyline', { class: 'line', points: run.join(' ') })); run = []; };
  for (const pt of L.points) { if (pt.y === null) flush(); else run.push(`${pt.x.toFixed(1)},${pt.y.toFixed(1)}`); }
  flush();
  const cur = L.points[current];
  out.push(svg('line', { class: 'cur', x1: cur.x, x2: cur.x, y1: L.y0 - 4, y2: L.y1 + 4 }));
  for (const pt of L.points) {
    if (pt.y === null) continue;
    const cls = ['pt', !d.flat && d.minAt.includes(pt.offset) ? 'min' : '', !d.flat && d.maxAt.includes(pt.offset) ? 'max' : ''].filter(Boolean).join(' ');
    out.push(svg('circle', { class: cls, cx: pt.x.toFixed(1), cy: pt.y.toFixed(1), r: 2.5 }));
  }
  if (cur.y !== null) out.push(svg('circle', { class: 'cur-pt', cx: cur.x.toFixed(1), cy: cur.y.toFixed(1), r: 5 }));
  return out;
}
