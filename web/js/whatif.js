// What-if experiments: the whole block re-analyzed with one change each (Facile's and MAQAO CQA's counterfactuals):
// unrolled ×2/×4/×8, N accumulators (unrolled with the chain's register renamed in each copy: accum.js; the best N is
// marked, and with several CPUs checked, the best N of each), an ideal front end, macro- or micro-fusion switched, and
// the estimate without the critical chain.
// The table: the original, then the changes to the code (unrolled, accumulators) and those to the model alone, each group
// under its heading. Each is shown per original iteration, with Δ and the speedup; a link opens the variant in a new tab. The analyses run
// only while the view is open (on the worker pool if the page has one), are cached, and a large block waits for a click.
//
// The experiments and their results (no DOM) are whatif-core.js, which the npm package shares; this file runs them on
// the page's engines and renders them.

import { h, sideTag } from './render.js';
import { makeRequest } from './engine.js';
import { summarize, resultKey, ResultCache, latestWins } from './compare.js';
import { encodeState, LIMITS } from './url-state.js';
import { experiments, outcome, weight, bestOf, shownOutcome } from './whatif-core.js';
import { toHex } from './hex-input.js';
import { setCopy } from './copy-view.js';
import { whatIf as whatIfText } from './markdown.js';

export { instrRanges, unrollHex, experiments, outcome, weight, bestOf } from './whatif-core.js';

const IN_CODE = /^(?:unroll|acc)/; // the experiments one can make in the code; the others change only the model
// Floating-point operations whose result depends on the order (add, multiply, divide, fused): as mnemonics.
const ROUNDS = /^v?(?:(?:add|sub|addsub|hadd|hsub|mul|div|sqrt|dp)(?:ps|pd|ss|sd|ph|sh)|fn?m(?:add|sub|addsub|subadd)\d*(?:ps|pd|ss|sd|ph|sh)|fc?m(?:add|ul)c(?:ph|sh)|dpbf16ps)$/;
// true if a variant with more accumulators exists (results: a Map id -> summary) and the chain it splits is a
// floating-point operation: the sum is then taken in another order, so it is rounded differently.
export function accumulatorsRound(response, exps, results = new Map()) {
  if (!exps.some((x) => x.renamed && !results.get(x.id)?.error)) return false;
  return (response?.criticalPath?.edges ?? []).some((e) => [e.from, e.to].some((k) => ROUNDS.test(String(response.rows?.[k]?.label ?? '').trim().split(/\s+/)[0].toLowerCase())));
}

const BUDGET_MS = 2000; // more (estimated) waits for a click
const f2 = (x) => Number(x).toFixed(2);
const isCancel = (e) => e?.name === 'CancelledError';

export const formatDelta = (d) => (Math.abs(d) < 0.005 ? '0.00' : `${d < 0 ? '−' : '+'}${Math.abs(d).toFixed(2)}`);
export const formatSpeedup = (s) => (Number.isFinite(s) ? `×${s.toFixed(2)}` : '—');

// The fragment of the page with a variant (machine code without spaces: the fragment takes up to 200,000 characters,
// enough for 100 kB of code, e.g. SHA-256 unrolled ×8). work: the elements per iteration of the original; the variant's
// iteration does exp.per of the original's (unrolled ×4: 4), so its tab counts work × per, and its headline (cycles per
// element) is the original's unit (an A–B link with the original would not fit SHA-256 ×8). The code has its branches at the
// right place (whatif-core.js variantCode), so as assembly it is the whole loop; where that takes long branches (exp.open),
// its number can differ from the table's, which counts the original's: the link's tooltip says so.
export const variantFragment = (exp, arch, work = 1) => encodeState({ mode: 'hex', text: exp.open ?? exp.hex, arch, cpus: '', ...exp.options,
  aWork: Math.min(LIMITS.aWork[1], Math.max(1, Math.round(work)) * (exp.per ?? 1)) });

// ---- the view ----------------------------------------------------------------------------------------------------

// env: { engine(), pool(), onToggle(open), assemble(text) -> promise of the assembler's result (Intel syntax; the
// accumulator variants) or null, cpus() -> the checked CPUs' keys (the best number of accumulators of each),
// work(view) -> the elements per iteration of the result shown (the links of the variants carry them) }
export function createWhatIf(env) {
  const cache = new ResultCache(512);
  const asmCache = new Map(); // accumulator text -> {hex} | {error}
  let open = false;
  let row = null, details = null, body = null;
  let view = null;
  let job = null;        // {key, base, exps, results: Map id -> summary, others: [arch], cpuResults: Map 'arch|id' -> summary}
  let forcedKey = null;

  // the accumulator variants as machine code (once per text)
  async function assembleAll(j, stale) {
    for (const x of j.exps) {
      if (!x.text || x.hex || j.results.has(x.id)) continue;
      let a = asmCache.get(x.text);
      if (!a) {
        let r = null;
        try { r = await env.assemble?.(x.text); } catch (e) { r = { ok: false, diagnostics: [{ message: e?.message ?? String(e) }] }; }
        if (stale()) return false;
        a = r?.ok && r.bytes?.length ? { hex: toHex(r.bytes) } : { error: r ? `does not assemble: ${r.diagnostics?.find((d) => d.severity !== 'warning')?.message ?? 'error'}` : 'no assembler' };
        asmCache.set(x.text, a);
      }
      if (a.hex) Object.assign(x, x.code(a.hex)); else j.results.set(x.id, { error: a.error });
    }
    return true;
  }

  // the analyses still to do: [{key, arch, x, store(r)}]; the other CPUs' only with the worker pool
  function todoOf(j, pool) {
    const out = [];
    for (const x of j.exps) {
      if (x.estimate !== undefined || x.error || !x.hex || j.results.has(x.id)) continue;
      out.push({ key: x.id, arch: j.arch, x, store: (r) => j.results.set(x.id, r) });
    }
    if (!pool) return out;
    const accs = j.exps.filter((x) => /^acc\d+$/.test(x.id) && x.hex);
    if (!accs.length) return out;
    for (const arch of j.others) {
      const base = { id: 'base', hex: j.hex, options: j.options };
      for (const x of [base, ...accs]) {
        const key = `${arch}|${x.id}`;
        if (j.cpuResults.has(key)) continue;
        out.push({ key, arch, x, store: (r) => j.cpuResults.set(key, r) });
      }
    }
    return out;
  }

  const runner = latestWins(async ({ isStale, signal }) => {
    const j = job;
    if (!j || !open) return;
    const stale = () => isStale() || job !== j || !open;
    setState('running');
    if (!(await assembleAll(j, stale))) return;
    paint();
    const pool = env.pool?.();
    const todo = todoOf(j, pool);
    if (!todo.length) { setState('done'); return; }
    if (pool) {
      const ok = await pool.run(todo.map((t) => ({ t, arch: t.arch, request: makeRequest(t.x.hex, t.arch, t.x.options) })), {
        signal, isStale: stale,
        onResult: ({ t }, response, error) => {
          const r = error ? { error: error.message ?? String(error), transient: true } : summarize(response);
          if (!r.transient) cache.set(resultKey(t.x.hex, t.arch, t.x.options), r);
          if (job !== j) return;
          t.store(r);
          paint();
        },
      });
      if (ok && !stale()) setState('done');
      return;
    }
    const engine = env.engine?.();
    for (const t of todo) {
      if (stale()) return;
      let r;
      try { r = summarize(await engine.analyze(makeRequest(t.x.hex, t.arch, t.x.options))); } catch (e) {
        if (isCancel(e)) { setState('idle'); return; }
        r = { error: e?.message ?? String(e), transient: true };
      }
      if (!r.transient) cache.set(resultKey(t.x.hex, t.arch, t.x.options), r);
      if (job !== j) return;
      t.store(r);
      paint();
      await new Promise((res) => setTimeout(res, 0));
    }
    if (!stale()) setState('done');
  }, { onError: () => setState('idle') });

  function setState(s) { if (body) body.dataset.state = s; if (s === 'done' || s === 'idle') paint(); }

  function ensureRow() {
    if (row?.isConnected) return row;
    details = h('details', { class: 'wi', id: 'whatif' }, h('summary', { title: 'the block re-analyzed with one change each' }, 'experiments'));
    details.open = open;
    let last = open;
    details.addEventListener('toggle', () => {
      if (details.open === last) return;
      last = open = details.open;
      env.onToggle?.(open);
      update();
    });
    body = h('div', { class: 'wi-body' });
    details.append(body);
    row = h('div', { class: 'row', id: 'whatif-row' }, h('div', { class: 'label', text: 'try', title: 'what if' }), h('div', { class: 'field' }, details));
    const more = document.getElementById('more');
    const before = document.getElementById('sweep-row');
    if (before?.parentNode === more) more.insertBefore(row, before); else more?.append(row);
    return row;
  }

  function variantLink(x) {
    const work = () => Math.max(1, env.work?.(view) ?? 1);
    const per = () => work() * (x.per ?? 1);
    const a = h('a', { class: 'wi-open', href: '#', target: '_blank', rel: 'noopener', 'aria-label': `open "${x.label}" in a new tab`,
      title: `open this variant in a new tab (as machine code${per() > 1 ? `; elems ${per()}${x.per > 1 ? `: unrolled ×${x.per}` : ''}, so its cycles per element compare` : ''})${x.open ? `\nits branches are ${(x.open.length - x.hex.length) / 2} bytes longer than in this table, to reach over the copies: its number can differ` : ''}`, text: '↗' });
    const fill = () => {
      a.href = `${location.pathname}#${variantFragment(x, job.arch, work())}`;
    };
    for (const ev of ['pointerenter', 'focus', 'pointerdown', 'click']) a.addEventListener(ev, fill);
    return a;
  }

  // "best N: SKL 3 · ZEN3 3" for the checked CPUs (this one from the table's results), when there are several
  function bestLine() {
    const { base, exps, results, others, cpuResults, arch } = job;
    if (!others.length || !exps.some((x) => /^acc\d+$/.test(x.id) && x.hex)) return null;
    const parts = [arch, ...others].map((a) => {
      let best;
      if (a === arch) best = bestOf(base.tp, exps, results);
      else {
        const b = cpuResults.get(`${a}|base`);
        const rs = new Map(exps.map((x) => [x.id, cpuResults.get(`${a}|${x.id}`)]).filter(([, r]) => r));
        best = b && !b.error && exps.every((x) => !/^acc\d+$/.test(x.id) || !x.hex || rs.has(x.id)) ? bestOf(b.tp, exps, rs) : undefined;
      }
      return `${a} ${best === undefined ? '…' : best ? best.n : '—'}`;
    });
    return h('p', { class: 'wi-best', title: 'the best number of accumulators on each checked CPU: the smallest within 1% of the fastest (1: as it is)' }, `best N: ${parts.join(' · ')}`);
  }

  function paint() {
    if (!row || !open || !job) return;
    const { base, exps, results } = job;
    const best = bestOf(base.tp, exps, results);
    const done = exps.filter((x) => /^acc\d+$/.test(x.id) && !x.error).every((x) => results.has(x.id));
    const line = (x) => {
      const r0 = outcome(base, x, results.get(x.id));
      const o = r0 && !r0.error ? { ...r0, ...shownOutcome(r0, base.tp) } : r0; // (as shown: at its limit when approx)
      // (a chain whose parts do not combine to the same result, accum.js: in words; the tooltip has the instruction)
      const split = /^the chain cannot be split/.exec(o?.error ?? '')?.[0];
      if (split) return h('tr', { 'data-id': x.id }, h('th', { scope: 'row', title: x.title, text: x.label }), h('td', { class: 'wi-no', colspan: '4', title: o.error, text: split }));
      const cells = !o ? [h('td', { class: 'wi-tp hint', text: '…' }), h('td'), h('td')]
        : o.error ? [h('td', { class: 'wi-tp hint', title: o.error, text: '—' }), h('td'), h('td')]
          : [h('td', { class: 'wi-tp', title: o.approx ? `simulated ${f2(r0.tp)}, under its ${o.approx.limit} limit (a short steady state): shown at the limit` : null, text: `${o.estimate ? '≥' : o.approx ? '≈' : ''}${f2(o.tp)}` }),
            h('td', { class: `wi-d ${o.delta < -0.005 ? 'neg' : o.delta > 0.005 ? 'pos' : ''}`, text: formatDelta(o.delta) }),
            h('td', { class: `wi-x ${o.speedup > 1.005 ? 'neg' : o.speedup < 0.995 ? 'pos' : ''}`, text: `${o.estimate ? '≤' : ''}${formatSpeedup(o.speedup)}` })];
      const isBest = done && best && best.n > 1 && x.id === `acc${best.n}`;
      return h('tr', { 'data-id': x.id, class: isBest ? 'wi-best-row' : null }, h('th', { scope: 'row', title: x.title + (isBest ? '\nthe best number of accumulators: the smallest within 1% of the fastest' : ''), text: x.label + (isBest ? ' ★' : '') }), cells,
        h('td', { class: 'wi-link' }, x.estimate === undefined && x.hex ? variantLink(x) : null));
    };
    const original = h('tr', { 'data-id': 'original' }, h('th', { scope: 'row', title: 'the block as it is', text: 'original' }), h('td', { class: 'wi-tp', text: f2(base.tp) }), h('td'), h('td'), h('td'));
    const group = (name, title, list) => (list.length ? h('tbody', { 'data-group': name }, h('tr', { class: 'wi-group' }, h('th', { scope: 'rowgroup', colspan: '5', title, text: name })), list.map(line)) : null);
    const table = h('table', { class: 'grid wi-table' },
      h('thead', null, h('tr', null, h('th', { scope: 'col' }, ...[sideTag(view), view?.side ? ' ' : null, 'variant'].filter(Boolean)), h('th', { scope: 'col', title: 'cycles per original iteration', text: 'cycles/iteration' }),
        h('th', { scope: 'col', title: `change from ${f2(base.tp)}`, text: 'Δ' }), h('th', { scope: 'col', title: 'speedup', text: '×' }), h('th', null, h('span', { class: 'vh', text: 'open' })))),
      h('tbody', null, original),
      group('code', 'changes one can make to the code', exps.filter((x) => IN_CODE.test(x.id))),
      group('model', 'changes to the model alone: what a part of it costs', exps.filter((x) => !IN_CODE.test(x.id))));
    const rounds = accumulatorsRound(view?.response, exps, results) ? h('p', { class: 'wi-note', text: 'accumulators can change floating-point rounding' }) : null;
    const waiting = body.dataset.state === 'waiting';
    let go = null;
    if (waiting) {
      go = h('button', { type: 'button', class: 'plain wi-go', text: `compute (${exps.filter((x) => x.estimate === undefined && !x.error).length} analyses)`, title: `about ${Math.max(1, Math.round(job.estimate / 1000))} s` });
      go.addEventListener('click', () => { forcedKey = job.key; body.dataset.state = 'queued'; runner.schedule(0); });
    }
    body.replaceChildren(...(go ? [h('p', { class: 'wi-wait' }, go)] : []), h('div', { class: 'table-wrap' }, table), ...(rounds ? [rounds] : []), ...(waiting ? [] : [bestLine()].filter(Boolean)));
    const j = job;
    const side = view?.side ? view.side.toUpperCase() : null;
    setCopy('try', { what: 'the what-if variants', md: () => whatIfText(textOf(j, side)) });
  }

  // the table as markdown.js whatIf takes it (the library's whatIf result): per original iteration, as shown
  function textOf({ base, exps, results, arch }, side = null) {
    const variants = exps.map((x) => {
      const o = outcome(base, x, results.get(x.id));
      if (!o) return { id: x.id, label: x.label, error: 'not computed yet' };
      if (o.error) return { id: x.id, label: x.label, error: o.error };
      return { id: x.id, label: x.label, tp: o.tp, delta: o.delta, speedup: Number.isFinite(o.speedup) ? o.speedup : null, ...(o.estimate ? { estimate: true } : {}), ...(o.approx ? { approx: o.approx } : {}) };
    });
    const done = exps.filter((x) => /^acc\d+$/.test(x.id) && !x.error).every((x) => results.has(x.id));
    const best = done && exps.some((x) => /^acc\d+$/.test(x.id)) ? bestOf(base.tp, exps, results) : null;
    return { arch: side ? `${arch}, ${side}` : arch, tp: base.tp, variants, ...(best ? { accumulators: { best: best.n } } : {}) };
  }

  function update() {
    ensureRow();
    const r = view?.response;
    const ok = r && !r.error && Array.isArray(r.rows) && !r.mock && view.hex;
    row.hidden = !ok;
    if (!ok) { job = null; runner.cancel(); setCopy('try', null); return; }
    if (!open) { body.replaceChildren(); body.dataset.state = 'closed'; runner.cancel(); setCopy('try', null); return; }
    // a result its CPU cannot run (caveats.js cannotRun): no variants (none would compare with it): said once
    if (view.invalid) {
      job = null; runner.cancel();
      const line = `not a result for ${view.archKey}: ${view.invalid.reason}: no variants`;
      body.dataset.state = 'done';
      body.replaceChildren(h('p', { class: 'caveat wi-invalid', title: view.invalid.title }, ...[sideTag(view), view.side ? ' ' : null, line].filter(Boolean)));
      setCopy('try', { what: 'the what-if variants', md: () => `**What if (${view.archKey}):** ${line}\n` });
      return;
    }
    const options = { ...view.request };
    delete options.hex; delete options.arch; delete options.includeTrace;
    // the other checked CPUs (only with the worker pool: their analyses run there)
    const others = env.pool?.() ? (env.cpus?.() ?? []).filter((a) => a !== view.archKey) : [];
    const key = `${resultKey(view.hex, view.archKey, options)}|${others.join(',')}`;
    if (!job || job.key !== key) {
      const exps = experiments(r, view.hex, options);
      const bytes = view.hex.length / 2;
      const results = new Map();
      const cpuResults = new Map();
      for (const x of exps) {
        if (x.text) { const a = asmCache.get(x.text); if (a?.hex) Object.assign(x, x.code(a.hex)); else if (a?.error) results.set(x.id, { error: a.error }); }
        if (x.estimate !== undefined || !x.hex) continue;
        const c = cache.get(resultKey(x.hex, view.archKey, x.options));
        if (c) results.set(x.id, c);
      }
      for (const a of others) {
        const c = cache.get(resultKey(view.hex, a, options));
        if (c) cpuResults.set(`${a}|base`, c);
        for (const x of exps) if (x.hex && /^acc\d+$/.test(x.id)) { const cx = cache.get(resultKey(x.hex, a, x.options)); if (cx) cpuResults.set(`${a}|${x.id}`, cx); }
      }
      const pending = exps.filter((x) => x.estimate === undefined && !x.error && !results.has(x.id));
      const estimate = (view.elapsedMs ?? 0) * pending.reduce((s, x) => s + weight(x, bytes), 0) / Math.max(1, env.pool?.()?.size ?? 1);
      job = { key, base: { tp: Number(r.tp), mode: r.mode }, exps, results, arch: view.archKey, hex: view.hex, options, others, cpuResults, estimate };
    }
    const todo = job.exps.some((x) => x.estimate === undefined && !x.error && !job.results.has(x.id))
      || (job.others.length && job.exps.some((x) => /^acc\d+$/.test(x.id) && !x.error) && job.others.some((a) => !job.cpuResults.has(`${a}|base`)));
    if (!todo) body.dataset.state = 'done';
    else if (job.estimate > BUDGET_MS && forcedKey !== job.key) body.dataset.state = 'waiting';
    else { body.dataset.state = 'queued'; runner.schedule(50); }
    paint();
  }

  return {
    decorate(target, v) { view = v; update(); },
    setOpen(o) { open = !!o; if (details) details.open = open; },
    open: () => open,
  };
}
