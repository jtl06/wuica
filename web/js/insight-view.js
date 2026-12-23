// The insight views on the result: the reason line under the limits (reason.js: the ports, the divider, the critical
// dependency chain, ... by the limit that is named; the chain also marks its rows) and
// the cost column (the cycles/iteration each instruction adds: with it minus without it). They decorate the result after render.js has drawn
// it (app.js calls decorate() after renderResult): the table's rows are the response's rows, by index (vrows.js: a long
// table draws the rows near the view); the chain's marks and the cost column are a decorator of its rows.
// The cost analyses run after the main result, on the worker pool (pool.js) if the page has one, otherwise in the
// analyzer's worker, one at a time; they stop as soon as their input is out of date and are cached (insight.js has the
// data side).

import { h } from './render.js';
import { makeRequest } from './engine.js';
import { summarize, ResultCache, latestWins } from './compare.js';
import { chainInfo, chainTitle, costUnits, costJobs, costCells, costKey, VARIANTS } from './insight.js';
import { reasonKinds, reasonParts, needsDetails, fitChain } from './reason.js';

const DELAY = 100;        // ms after a result before the cost column starts
const BUDGET_MS = 2000;   // more (estimated) waits for a click
const DETAILS_MS = 1000;  // an analysis longer than this is not run again for the reason line's details
const isCancel = (e) => e?.name === 'CancelledError';
const yieldToPage = () => new Promise((r) => setTimeout(r, 0));

// env: { engine(), details() (details.js), config(arch), work(view), pool() (the worker pool or null), onToggle() (the cost toggle or variant changed: the URL keeps them) }
export function createInsight(env) {
  const cache = new ResultCache();
  const open = { cost: false, nop: false };
  let root = null, view = null; // what was decorated last
  let job = null;               // {key, hex, arch, options, cu, jobs, count, response, variant, estimate}; jobs: null until needed
  let results = new Map();      // unit -> summary, for job.key
  let doneKey = null, forcedKey = null, waitingKey = null, runs = 0;
  let table = null;             // the decorated table (its rows: table.vr)
  let chainRows = null;         // row -> {text, title} of the chain's marks (the title made when the row is drawn)
  let chainOf = null;           // the chain (chainInfo) of chainRows
  let costCol = null;           // the cost column: {cells: costCells(...) or null}
  let paintFrame = 0;
  let tools = null;             // the status/button element next to the toggle

  const variant = () => (open.nop ? 'nop' : 'remove');
  // the cache key of a job: its block is the job's block (costKey: code, cpu, options, variant) without one unit. Not
  // the block's own text: a key of thousands of hex digits per job made a large block's setup take a second (hashing)
  const ids = new Map(); // costKey -> a short id
  let idSeq = 0;
  const jobKey = (j, x) => {
    if (!ids.has(j.key)) { if (ids.size > 64) ids.delete(ids.keys().next().value); ids.set(j.key, ++idSeq); }
    return `${ids.get(j.key)}|${x.unit}`;
  };
  const setState = (s) => { if (root) root.dataset.cost = s; };

  // ---- the reason line ------------------------------------------------------------------------------------------------

  let reason = null;            // the line of the shown result: {field, kinds, chain (its part, fitted to the width), width}
  let detailsTimer = 0, listening = false;
  const fits = typeof ResizeObserver === 'function' ? new ResizeObserver(() => { if (reason?.chain && reason.field.clientWidth !== reason.width) fitReason(); }) : null;

  const arrowTitle = (s) => `${s.operand}, ${s.latency} cycle${s.latency === 1 ? '' : 's'}${s.iterations > 1 ? `, ${s.iterations} iterations later` : s.iterations ? ', into the next iteration' : ''}`;
  function chainNodes({ items, total }) {
    const out = [];
    for (const x of items) {
      if (x.gap) { out.push(h('span', { class: 'hint', text: '…' }), ' ', h('span', { class: 'ins-arrow', text: '→' }), ' '); continue; }
      out.push(h('span', { class: 'ins-step', title: x.text === x.step.label ? null : x.step.label, text: x.text }),
        x.latency === undefined ? null : h('span', { class: x.slow ? 'ins-lat slow' : 'ins-lat', text: ` ${x.latency}` }), ' ',
        h('span', { class: 'ins-arrow', title: arrowTitle(x.step), text: x.step.arrow }), ' ');
    }
    // (the last step left out: the arrow back to the first one is the line's end)
    if (items.at(-1)?.gap) out.splice(-2, 1, h('span', { class: 'ins-arrow', text: '↻' }));
    if (total) out.push(total.trim());
    return out;
  }
  // the chain in the width the line has: in characters first, then as measured (a glyph can be wider than the font's)
  function fitReason() {
    const { field, chain, before } = reason;
    reason.width = field.clientWidth;
    const probe = h('span', { text: '0'.repeat(20) });
    field.append(probe);
    const ch = probe.getBoundingClientRect().width / 20;
    probe.remove();
    let cols = reason.width > 0 && ch > 0 ? Math.floor(reason.width / ch) - before : Infinity;
    for (let i = 0; i < 6; i++, cols -= 3) {
      chain.box.replaceChildren(...chainNodes(fitChain(chain.part.chain, cols)).filter(Boolean));
      if (!(field.scrollWidth > field.clientWidth) || cols < 12) break;
    }
  }

  // fills the line (its place is kept while the details are on their way); null: nothing to say
  function paintReason() {
    if (!reason) return;
    const v = view, r = v.response;
    const d = env.details?.();
    const had = d?.peek(v);
    const waits = needsDetails(reason.kinds) && had === undefined && !reason.gaveUp;
    const parts = reasonParts(r, { details: had ?? null, pending: waits, config: env.config?.(v.archKey) ?? null, work: env.work?.(v) ?? 1, kinds: reason.kinds });
    if (!parts.length) { reason.row.remove(); reason = null; return; }
    const { row, label, field } = reason;
    label.textContent = parts[0].label;
    row.dataset.reason = parts.map((p) => p.kind).join(',');
    row.classList.toggle('ins-chain-row', parts.some((p) => p.chain));
    if (parts.length === 1 && parts[0].title) row.title = parts[0].title; else row.removeAttribute('title');
    reason.chain = null;
    let before = 0; // the characters before the chain
    field.replaceChildren(...parts.map((p, k) => {
      const lead = k ? [' · ', h('span', { class: 'k', text: p.label }), ' '] : [];
      before += k ? p.label.length + 4 : 0;
      const box = h('span', { class: p.chain ? 'ins-chain' : `ins-why${p.warn ? ' caveat' : ''}${p.pending ? ' hint' : ''}`, title: parts.length > 1 ? p.title : null },
        p.code ? h('span', { class: 'ins-step', text: p.code }) : null, p.code ? ' ' : null, p.text ?? null);
      if (p.chain) reason.chain = { part: p, box }; else before += box.textContent.length;
      return h('span', { class: 'ins-part' }, lead, box);
    }));
    reason.before = before;
    if (reason.chain) fitReason();
    // n and p (keys.js): the chain's rows, else those behind the first part
    if (table?.vr) {
      const steps = reason.chain && [...new Set(reason.chain.part.chain.steps.map((s) => s.row))].sort((a, b) => a - b);
      table.vr.data.chain = steps ?? [];
      table.vr.data.reason = steps ? [] : parts.find((p) => p.rows.length)?.rows ?? [];
    }
    if (waits) fetchDetails(v, d);
  }

  // (after the pause of the cost column: while results follow each other, no analysis is added to each)
  function fetchDetails(v, d) {
    clearTimeout(detailsTimer);
    const current = () => view === v && reason?.view === v;
    const giveUp = () => { if (current()) { reason.gaveUp = true; paintReason(); } };
    if (!d || v.response.mock || (v.elapsedMs ?? 0) > DETAILS_MS) { reason.gaveUp = true; paintReason(); return; }
    if (!listening) { listening = true; d.onLoad((x) => { if (reason?.view === x && view === x) paintReason(); }); }
    detailsTimer = setTimeout(() => { if (current()) d.get(v).then((x) => { if (!x) giveUp(); }); }, DELAY);
  }

  function addReason(r) {
    const field = h('div', { class: 'field' }), label = h('div', { class: 'label' });
    const row = h('div', { class: 'row ins ins-reason-row' }, label, field);
    const after = root.querySelector('.limits')?.closest('.row');
    if (after) after.after(row); else table.closest('.row')?.before(row);
    reason = { view, row, label, field, kinds: reasonKinds(r), chain: null, before: 0, width: 0, gaveUp: false };
    fits?.disconnect();
    fits?.observe(field);
    paintReason();
  }

  // ---- the chain's marks ----------------------------------------------------------------------------------------------

  function markChain(info) {
    chainRows = new Map();
    chainOf = info;
    // (a title has every line of the chain: made for the rows drawn, not for each row of a chain of thousands)
    for (const [row, list] of info.onChain) chainRows.set(row, { text: `← ${[...new Set(list.map((m) => m.operand))].join(', ')}`, title: null });
  }

  // the decorator of the table's rows: the chain's marks and the cost column's cell
  function paintRow(tr, k) {
    const ch = chainRows?.get(k), th = tr.cells[0];
    tr.classList.toggle('ins-on-chain', !!ch);
    if (ch) {
      if (ch.title === null) {
        ch.title = chainTitle(chainOf, k);
        if (table?.vr) table.vr.data.chainTitles = (table.vr.data.chainTitles ?? 0) + 1; // (counted for tests-js/web_insight_browser.mjs)
      }
      th.dataset.chain = ch.text; th.title = ch.title;
    } else if (th.dataset.chain !== undefined) { delete th.dataset.chain; th.removeAttribute('title'); }
    let td = tr.querySelector(':scope > td.ins-cost');
    if (!costCol) { td?.remove(); return; }
    if (!td) { td = h('td', { class: 'ins ins-cost' }); tr.insertBefore(td, tr.cells[2] ?? null); } // after the instruction and the notes
    const c = costCol.cells?.[k];
    td.textContent = c?.text ?? '';
    td.className = c ? ['ins', 'ins-cost', `ins-${c.kind}`, c.kind === 'value' ? (c.delta > 0 ? 'adds' : c.delta < 0 ? 'helps' : 'zero') : '', c.top ? 'top' : ''].filter(Boolean).join(' ') : 'ins ins-cost';
    if (c?.title) td.title = c.title; else td.removeAttribute('title');
  }

  // ---- cost -----------------------------------------------------------------------------------------------------------

  function toggle(available, reason) {
    const box = h('input', { type: 'checkbox', class: 'ins-cost-box', checked: open.cost && available, disabled: !available });
    box.checked = open.cost && available;
    box.addEventListener('change', () => { open.cost = box.checked; env.onToggle?.(); redecorate(); });
    const sel = h('select', { class: 'ins-variant', 'aria-label': 'cost: what happens to the instruction', title: `cost: the instruction ${VARIANTS[variant()]}` },
      h('option', { value: 'remove', text: 'removed' }), h('option', { value: 'nop', text: 'as NOP' }));
    sel.value = variant();
    sel.hidden = !(open.cost && available);
    sel.addEventListener('change', () => { open.nop = sel.value === 'nop'; env.onToggle?.(); redecorate(); });
    tools = h('span', { class: 'ins-cost-status' });
    return h('span', { class: 'ins ins-cost-tools' },
      h('label', { title: available ? 'the cycles/iteration each instruction adds: with it minus without it (one analysis per instruction)' : reason }, box, ' cost'),
      ' ', sel, ' ', tools);
  }

  function addColumn(t) {
    const at = (tr) => tr.cells[2] ?? null; // after the instruction and the notes
    const head = t.tHead?.rows[0];
    if (head) head.insertBefore(h('th', { scope: 'col', class: 'ins ins-cost', title: `cycles/iteration the instruction adds: with it minus with it ${VARIANTS[variant()]} (+: it costs that much; −: the block is slower without it); macro-fused pairs together; the loop's branch is kept`, text: 'cost' }), at(head));
    const size = t.tBodies[0]?.querySelector(':scope > tr.vr-size');
    if (size) size.insertBefore(h('td', { class: 'ins ins-cost', text: '+00.00' }), at(size));
    const foot = t.tFoot?.rows[0];
    if (foot) foot.insertBefore(h('td', { class: 'ins ins-cost' }), at(foot));
    costCol = { cells: null };
  }

  // the column's cells from the results so far: at most once a frame (the results come in by the hundred), and only the
  // drawn rows are touched
  function paintNow() {
    if (paintFrame) { cancelAnimationFrame(paintFrame); paintFrame = 0; }
    if (!job || !costCol) return;
    costCol.cells = costCells(job.response, job.cu, results, job.variant);
    table?.vr?.repaint('ins');
  }
  function paint() {
    if (paintFrame || !job || !costCol) return;
    paintFrame = requestAnimationFrame(() => {
      paintFrame = 0;
      if (!job || !costCol) return;
      costCol.cells = costCells(job.response, job.cu, results, job.variant);
      table?.vr?.repaint('ins');
    });
  }

  function paintTools(state) {
    if (!tools) return;
    tools.replaceChildren();
    if (state === 'waiting') {
      const b = h('button', { type: 'button', class: 'plain', text: `compute (${job.count} analyses)`, title: `about ${Math.max(1, Math.round(job.estimate / parallel(job.count) / 1000))} s` });
      b.addEventListener('click', () => { forcedKey = job.key; runner.schedule(0); });
      tools.append(b);
    } else if (state === 'running') {
      tools.append(h('span', { class: 'hint', text: `${results.size}/${job.count}` }));
    }
  }

  const runner = latestWins(async ({ isStale, signal }) => {
    if (!job || !open.cost) return;
    const j = job;
    const stale = () => isStale() || job !== j || !open.cost;
    if (doneKey === j.key) { setState('done'); return; }
    if (!j.jobs && j.estimate / parallel(j.count) > BUDGET_MS && forcedKey !== j.key) { waitingKey = j.key; setState('waiting'); paintTools('waiting'); return; }
    buildJobs(j);
    const todo = j.jobs.filter((x) => !results.has(x.unit));
    if (todo.length && j.estimate / parallel(todo.length) > BUDGET_MS && forcedKey !== j.key) { waitingKey = j.key; setState('waiting'); paintTools('waiting'); return; }
    await runJobs(j, todo, stale, signal);
  },{ onError: () => { setState('idle'); paintTools('idle'); } });

  const parallel = (n) => Math.max(1, Math.min(n, env.pool?.()?.size ?? 1)); // analyses that run at once

  function finished(j, t0) {
    paintNow();
    doneKey = j.key;
    runs++;
    if (root) { root.dataset.costRuns = String(runs); root.dataset.costMs = (performance.now() - t0).toFixed(1); }
    setState('done');
    paintTools('done');
  }

  async function runJobs(j, todo, stale, signal) {
    setState('running');
    paintTools('running');
    const t0 = performance.now();
    const pool = env.pool?.();
    if (pool) {
      const same = new Map(); // jobKey -> the job's units
      for (const x of todo) {
        const rk = jobKey(j, x);
        const c = cache.get(rk);
        if (c) results.set(x.unit, c); else if (same.has(rk)) same.get(rk).units.push(x.unit); else same.set(rk, { rk, units: [x.unit], arch: j.arch, request: () => makeRequest(x.hex, j.arch, j.options) }); // (made when it runs)
      }
      paint();
      const ok = await pool.run([...same.values()], {
        signal, isStale: stale,
        onResult: ({ rk, units }, response, error) => {
          const r = error ? { error: error.message ?? String(error), transient: true } : summarize(response);
          if (!r.transient) cache.set(rk, r);
          if (job !== j) return;
          for (const u of units) results.set(u, r);
          paint();
          paintTools('running');
        },
      });
      if (ok && !stale()) finished(j, t0);
      return;
    }
    const engine = env.engine();
    for (const x of todo) {
      if (stale()) return;
      const rk = jobKey(j, x);
      let r = cache.get(rk);
      if (!r) {
        try {
          r = summarize(await engine.analyze(makeRequest(x.hex, j.arch, j.options)));
        } catch (e) {
          if (isCancel(e)) { if (job === j) { setState('idle'); paintTools('idle'); } return; } // the page stopped the analyzer: the next result reruns this
          r = { error: e?.message ?? String(e), transient: true };
        }
        if (!r.transient) cache.set(rk, r);
        if (!engine.capabilities?.cancel) await yieldToPage();
      }
      if (job !== j) return;
      results.set(x.unit, r);
      paint();
      paintTools('running');
    }
    if (stale()) return;
    finished(j, t0);
  }

  // ---- decorate -------------------------------------------------------------------------------------------------------

  function clean() {
    for (const e of root.querySelectorAll('.ins')) e.remove(); // (the chain line, the header's and footer's cells, the tools)
    chainRows = null;
    costCol = null;
    reason = null;
    if (table?.vr) { table.vr.data.chain = []; table.vr.data.reason = []; table.vr.repaint('ins'); }
    tools = null;
  }

  function decorate(target, v) {
    root = target;
    view = v;
    const r = v?.response;
    const t = root.querySelector('table.uops');
    if (t !== table) { chainRows = null; costCol = null; }
    table = t;
    if (!r || r.error || !Array.isArray(r.rows) || !table) { job = null; reason = null; setState('off'); return; }
    clean();
    table.vr?.decorate('ins', paintRow);

    // (no reason for a result its CPU cannot run: v.invalid, caveats.js cannotRun: its rows are not that code)
    if (!v.invalid) {
      addReason(r);
      const info = reason?.kinds.includes('Dependencies') ? chainInfo(r) : null;
      if (info) { markChain(info); table.vr?.repaint('ins'); }
    }

    const cu = r.mock ? { ok: false, reason: 'not with mock data' } : costUnits(r, v.hex);
    root.querySelector('.table-tools')?.append(toggle(cu.ok, cu.reason));
    if (!cu.ok || !open.cost) { job = null; runner.cancel(); setState(cu.ok ? 'off' : 'unavailable'); return; }

    addColumn(table);
    const opts = { ...v.request };
    delete opts.hex; delete opts.arch; delete opts.includeTrace;
    const key = costKey(v.hex, v.archKey, opts, variant());
    if (!job || job.key !== key) {
      // the blocks of the jobs (one per instruction, each almost the whole block) are made only when they run: a large
      // block waits for a click first
      const count = cu.units.filter((u) => !u.fixed).length;
      job = { key, hex: v.hex, arch: v.archKey, options: opts, cu, jobs: null, count, response: r, variant: variant(), estimate: (v.elapsedMs ?? 0) * count };
      results = new Map();
      doneKey = null;
      if (job.estimate / parallel(count) <= BUDGET_MS || forcedKey === key) {
        buildJobs(job);
        if (job.jobs.every((x) => results.has(x.unit))) doneKey = key;
      }
    } else {
      job.response = r; job.cu = cu;
    }
    paintNow();
    if (doneKey === key) { setState('done'); paintTools('done'); return; }
    if (waitingKey === key && forcedKey !== key) { setState('waiting'); paintTools('waiting'); return; }
    setState('queued');
    runner.schedule(DELAY);
  }

  function redecorate() { if (root && view) decorate(root, view); }

  function buildJobs(j) {
    if (j.jobs) return;
    j.jobs = costJobs(j.cu.units, j.hex, j.variant);
    j.count = j.jobs.length;
    for (const x of j.jobs) { const c = cache.get(jobKey(j, x)); if (c) results.set(x.unit, c); }
  }

  return {
    decorate,
    setOpen({ cost = false, nop = false }) { open.cost = !!cost; open.nop = !!nop; },
    open() { return { cost: open.cost, nop: open.nop }; },
  };
}
