// The table of the checked CPUs, above the detailed result when several are checked: a row per CPU with its throughput, a bar
// and its bottleneck. A click on a row shows that CPU's details.

import { h, cyc, nearestLimit } from './render.js';
import { setCopy } from './copy-view.js';
import { cpuTable } from './markdown.js';
import { ARCH_INFO, PROTOTYPE } from './archs.js';
import { cannotRun, noData, noDataText, NO_DATA_TITLE } from './caveats.js';
import { compareRows, compareKey } from './compare.js';
import { createPanel, fmtTp } from './compare-panel.js';

/** The panel of the table: {panel, results()}. shared: {env, runner, main} (compare-view.js) */
export function createCpusPanel(shared) {
  const { env, main } = shared;
  let sort = 'menu'; // or 'tp' (fastest first), 'tp-desc'
  const panel = createPanel(shared, {
    details: env.els.cpus, isOpen: () => env.multi(), info: env.els.cpusInfo, body: env.els.cpusBody,
    keyOf: (i) => `${compareKey(i.hex, i.options)}|${env.checked().map((it) => it.key).join()}`,
    jobsFor: (i) => env.checked().map((it) => ({ id: it.key, arch: it.key, options: i.options })),
    label: (p) => `${[...p.results.values()].filter((r) => !r.error).length} CPUs`,
    draw,
  });
  const sortBy = (id) => {
    sort = id === 'menu' ? 'menu' : sort === 'tp' ? 'tp-desc' : 'tp';
    panel.redraw();
  };

  /** the table as markdown.js cpuTable takes it (null: one CPU); a CPU not analyzed yet says so */
  function results() {
    if (!env.multi() || !main.input) return null;
    return env.checked().map((it) => {
      const r = panel.results.get(it.key);
      const info = ARCH_INFO[it.key];
      const row = { arch: it.key, name: info?.name ?? '', year: info?.year ?? '' };
      if (!r || r.error) return { ...row, code: 1, error: r?.error ?? 'not analyzed yet' };
      const bad = cannotRun(r, { arch: it.key, code: main.input.code ?? null }), gaps = noData(r, { arch: it.key });
      return {
        ...row, tp: r.tp, bottlenecks: r.bottlenecks,
        ...(r.memoryChain ? {} : { limits: r.limits, divider: r.divider }), decodeErrors: r.decodeErrors,
        ...(bad ? { unsupported: bad.reason } : {}), ...(gaps ? { noData: gaps } : {}), ...(it.experimental ? { prototype: true } : {}),
      };
    });
  }

  function draw(p) {
    const { input } = main;
    const work = env.work?.() ?? 1; // elements per iteration: per element
    const rows = compareRows(env.checked(), p.results, { sort, current: input?.arch ?? null, code: input?.code ?? null });
    setCopy('cpus', { what: 'the table of the checked CPUs', md: () => cpuTable(results(), { per: work }) });
    const body = h('tbody', null, rows.map((r) => {
      const tr = cpuRow(r, work);
      tr.addEventListener('click', () => env.onArch(r.key));
      return tr;
    }));
    const table = h('table', { class: 'grid cmp-cpus' }, h('thead', null, headRow(sort, sortBy)), body);
    const parts = [h('div', { class: 'table-wrap', role: 'region', 'aria-label': 'Throughput on the checked CPUs' }, table)];
    if (p.waitingForClick) parts.unshift(p.runButton(env.checked().length));
    p.body.replaceChildren(...parts);
    if (input) env.decorateCpus?.(table, { hex: input.hex, options: input.options }); // cmp-slots.js
  }

  return { panel, results };
}

/** the head row: two of its columns sort the table; sortBy(id): 'menu' or 'tp' was clicked */
function headRow(sort, sortBy) {
  const button = (id, text, title) => {
    const b = h('button', { type: 'button', class: 'plain sort', 'data-focus': `sort-${id}`, title, text });
    b.addEventListener('click', () => sortBy(id));
    return b;
  };
  const byTp = sort === 'tp' ? 'ascending' : sort === 'tp-desc' ? 'descending' : null;
  return h('tr', null,
    h('th', { scope: 'col', class: 'first', 'aria-sort': sort === 'menu' ? 'ascending' : null }, button('menu', 'cpu', 'sort by release date')),
    h('th', { scope: 'col', class: 'cmp-name' }, ''),
    h('th', { scope: 'col', 'aria-sort': byTp }, button('tp', sort === 'tp' ? 'cycles ↑' : sort === 'tp-desc' ? 'cycles ↓' : 'cycles', 'sort by throughput (cycles/iteration)')),
    h('th', { scope: 'col', class: 'cmp-bar', 'aria-hidden': 'true' }),
    h('th', { scope: 'col', class: 'cmp-bn' }, 'bottleneck', copyButton()));
}

/** the table's copy control (copy-view.js; the same look as the tab row's) */
function copyButton() {
  const b = h('button', { type: 'button', class: 'plain ws-copy cmp-copy', title: 'copy this table as Markdown', text: 'copy' });
  b.addEventListener('click', (e) => { e.stopPropagation(); document.dispatchEvent(new CustomEvent('wuica:copy', { detail: { tab: 'cpus', format: 'md' } })); });
  return b;
}

/** a CPU's row; r: a row of compare.js compareRows; work: elements per iteration */
function cpuRow(r, work) {
  const info = ARCH_INFO[r.key];
  const name = info ? `${info.name}${info.year ? ` (${info.year})` : ''}` : '';
  const gauge = h('span', { class: 'gauge' }, h('span'));
  gauge.firstChild.style.width = `${(100 * r.bar).toFixed(1)}%`;
  const state = [r.current ? 'current' : '', r.fastest ? 'fastest' : '', r.state !== 'ok' ? r.state : '', r.invalid ? 'invalid' : ''].filter(Boolean).join(' ');
  return h('tr', { class: state || null, 'aria-current': r.current ? 'true' : null, 'data-arch': r.key },
    h('th', { scope: 'row', class: 'first' },
      h('button', { type: 'button', class: 'plain pick', 'data-focus': `cpu-${r.key}`, title: `details for ${r.title}`, 'aria-pressed': r.current ? 'true' : 'false', text: r.key })),
    h('td', { class: 'cmp-name' }, name, r.experimental ? h('span', { class: 'caveat', text: ` · ${PROTOTYPE}` }) : null),
    cyclesCell(r, work),
    h('td', { class: 'cmp-bar', 'aria-hidden': 'true' }, gauge),
    // a CPU that cannot run the code (caveats.js cannotRun): why, instead of a bottleneck
    h('td', { class: 'cmp-bn' }, r.state !== 'ok' ? '' : r.invalid ? invalidNote(r.invalid) : r.bottlenecks.length ? r.bottlenecks.join(', ') : unnamed(r, work),
      // instructions without data (gaps in the tables): a note; the row keeps its bar and rank
      r.noData ? h('span', { class: 'hint', title: NO_DATA_TITLE, text: ` · ${noDataText(r.noData)}` }) : null));
}

function cyclesCell(r, work) {
  let title = null, text = '…';
  if (r.state === 'error') { title = r.error; text = 'failed'; } else if (r.state === 'ok') {
    if (r.invalid) title = `not a result: ${r.invalid.title} (${fmtTp(r.tp)} cycles/iteration as computed)`;
    else if (work > 1) title = `${fmtTp(r.tp)} cycles/iteration ÷ ${work}`;
    text = (r.noData ? '≥ ' : '') + (work > 1 ? cyc(r.tp / work) : fmtTp(r.tp));
  }
  return h('td', { class: 'cmp-tp', title, text });
}

/** no bottleneck named: the chain through memory, else "≈" the nearest limit, as A–B's headline (ab-headline.js) */
function unnamed(r, work) {
  const near = nearestLimit(r, work);
  return h('span', { class: 'hint', title: `no single limit explains the throughput${r.memoryChain ? '; a chain through memory does (store forwarding)' : near ? `; ≈ the nearest limit: ${near}` : ''}`,
    text: r.memoryChain ?? (near ? `≈ ${near}` : 'unknown') });
}

/** "needs AVX-512 · 12 undecodable skipped", "3 instructions not supported" */
function invalidNote(x) {
  const parts = [x.needs.length ? `needs ${x.needs.join(', ')}` : '', x.decodeErrors ? `${x.decodeErrors} undecodable skipped` : '',
    x.unsupported ? `${x.unsupported} not supported` : ''].filter(Boolean);
  return h('span', { class: 'caveat', title: x.title, text: parts.join(' · ') });
}
