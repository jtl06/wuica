// What the two compare views (compare-cpus.js, compare-sweep.js) share: running their analyses, and a panel's life: open or
// not, when it recomputes, its progress and its redraws.
//
// The analyses run on the worker pool (pool.js) if the page has one, in parallel and apart from the main analysis; otherwise
// in the analyzer's worker, one analysis at a time (a main analysis waits behind one of them at most). They stop as
// soon as their input is out of date, and reuse results (compare.js).

import { h } from './render.js';
import { makeRequest } from './engine.js';
import { summarize, resultKey, ResultCache, latestWins } from './compare.js';

const AUTO_DELAY = 250;   // ms after a live result before a panel recomputes (15 or 64 analyses)
const BUDGET_MS = 3000;   // a recomputation estimated to take longer waits for a click
const REDRAW_MS = 30;     // the shortest time between two redraws while results come in

export const fmtTp = (v) => Number(v).toFixed(2);
const fmtMs = (ms) => `${ms < 10 ? ms.toFixed(1) : Math.round(ms)} ms`;
const isCancel = (e) => e?.name === 'CancelledError';
const yieldToPage = () => new Promise((r) => setTimeout(r, 0));

// Keeps keyboard focus across a redraw: finds the element with the same data-focus value in the new content.
function keepFocus(root, draw) {
  const a = document.activeElement;
  const id = a && root.contains(a) ? a.getAttribute('data-focus') : null;
  draw();
  if (id) root.querySelector(`[data-focus="${CSS.escape(id)}"]`)?.focus();
}

/**
 * Runs the panels' analyses and keeps their results (one cache for both). env: the page's (compare-view.js).
 * A job is {id, arch, options}; a result is compare.js's summary of the response.
 */
export function createRunner(env) {
  const cache = new ResultCache();
  const keyOf = (hex, job) => resultKey(hex, job.arch, job.options);
  // (a transient failure, an analysis that threw or a table that did not load, is not kept: tried again the next time)
  const remember = (hex, job, r) => { if (!r.transient) cache.set(keyOf(hex, job), r); };

  /** the jobs for `hex`; onResult(job, summary) for each, onTable(job) before a table is loaded. False if it stopped early. */
  function run(hex, jobs, { isStale, signal, onResult, onTable }) {
    const pool = env.pool?.();
    return pool ? runPooled(pool, hex, jobs, { isStale, signal, onResult }) : runInOrder(hex, jobs, { isStale, onResult, onTable });
  }

  async function runInOrder(hex, jobs, { isStale, onResult, onTable }) {
    const engine = env.engine();
    for (const job of jobs) {
      if (isStale()) return false;
      let r = cache.get(keyOf(hex, job));
      if (!r && !env.tableLoaded(job.arch)) {
        onTable?.(job);
        try { await env.ensureTable(job.arch); } catch (e) { r = { error: `table not loaded: ${e?.message ?? e}`, transient: true }; }
        if (isStale()) return false;
      }
      if (!r) {
        try {
          r = summarize(await engine.analyze(makeRequest(hex, job.arch, job.options)));
        } catch (e) {
          if (isCancel(e)) return false; // the page stopped the analyzer; the next result reruns this
          r = { error: e?.message ?? String(e), transient: true };
        }
        remember(hex, job, r);
        if (!engine.capabilities?.cancel) await yieldToPage(); // the analyzer runs on the page's thread: let it breathe
      }
      onResult(job, r);
    }
    return true;
  }

  // every job at once (the pool loads the tables into its workers); results in any order
  async function runPooled(pool, hex, jobs, { isStale, signal, onResult }) {
    const todo = [];
    for (const job of jobs) {
      const r = cache.get(keyOf(hex, job));
      if (r) onResult(job, r); else todo.push({ job, request: makeRequest(hex, job.arch, job.options) });
    }
    return pool.run(todo, {
      signal, isStale,
      onResult: ({ job }, response, error) => {
        const r = error ? { error: error.message ?? String(error), transient: true } : summarize(response);
        remember(hex, job, r);
        onResult(job, r);
      },
    });
  }

  return {
    run,
    /** the result kept for a job, or undefined */
    cached: (hex, job) => cache.get(keyOf(hex, job)),
    /** keeps a result computed elsewhere (the main analysis's) */
    keepResponse: (hex, job, response) => { const r = summarize(response); if (!r.error) cache.set(keyOf(hex, job), r); },
    /** ms that n analyses take, each as long as the input's main one, as many at once as the pool has workers */
    estimate: (input, n) => ((input?.elapsedMs ?? 0) * n) / Math.max(1, Math.min(n, env.pool?.()?.size ?? 1)),
  };
}

/**
 * A panel: `draw(p)` draws p.results into p.body. It recomputes when the input (main.input) changes while it is open. Its
 * progress is in `info`, and for the tests in data-state, data-runs and data-ms of `details`.
 *
 * shared: {env, runner, main} (compare-view.js): main is {input, stale}, the latest main analysis and whether it is out of date
 * details: the element that gets the markers (a <details> element is also the open state, unless isOpen is given)
 * keyOf(input), jobsFor(input): what the results depend on, and the analyses they take; label(p): what the done panel says
 */
export function createPanel({ env, runner, main }, { details, isOpen = () => details.open, info, body, keyOf, jobsFor, draw, label }) {
  const p = {
    details, info, body,
    results: new Map(),                              // job id -> its result, for shownKey
    shownKey: null, doneKey: null, runningKey: null, // the inputs (keyOf) shown, computed in full, being computed
    forcedKey: null, waitingForClick: false,         // the input to compute whatever it takes; it waits for that click
    ms: null, runs: 0, progress: '', mock: false,
  };
  p.setState = (s) => { details.dataset.state = s; };
  p.paintInfo = () => {
    let t = p.progress;
    if (!t && p.doneKey && p.doneKey === p.shownKey) t = `${label(p)} · ${fmtMs(p.ms)}${p.mock ? ' · mock data' : ''}`;
    info.textContent = t ? `${details instanceof HTMLDetailsElement ? '· ' : ''}${t}` : '';
  };
  p.paintStale = () => {
    // dimmed while what it shows is not for the current input (the main result's, or its own, is out of date)
    body.classList.toggle('stale', main.stale || (p.shownKey !== null && main.input !== null && p.shownKey !== keyOf(main.input)));
  };

  let redrawTimer = 0, redrawn = 0;
  p.redraw = () => {
    clearTimeout(redrawTimer);
    redrawTimer = 0;
    redrawn = performance.now();
    keepFocus(body, () => draw(p)); p.paintInfo(); p.paintStale();
  };
  // while results come in (several at once from the pool): at most one redraw per REDRAW_MS, the last one included
  p.redrawSoon = () => {
    if (redrawTimer) return;
    const wait = REDRAW_MS - (performance.now() - redrawn);
    if (wait <= 0) p.redraw(); else redrawTimer = setTimeout(p.redraw, wait);
  };

  const work = latestWins(({ isStale, signal }) => compute(p, { env, runner, input: main.input, isOpen, keyOf, jobsFor, isStale, signal }), {
    onError: (e) => { p.progress = ''; p.runningKey = null; p.setState('idle'); info.textContent = `· failed: ${e?.message ?? e}`; },
  });
  p.cancel = () => work.cancel();
  /** the input is new, or the panel is needed: computes what is missing. auto: after a live result, with a delay */
  p.update = (auto) => {
    if (!isOpen() || !main.input) return;
    const key = keyOf(main.input);
    if (key === p.doneKey || key === p.runningKey) { p.redraw(); return; } // only the markers moved
    p.paintStale();
    p.setState('queued');
    work.schedule(auto ? AUTO_DELAY : 0);
  };
  const force = () => { if (main.input) { p.forcedKey = keyOf(main.input); work.schedule(0); } };

  /** the button of a panel that waits for a click, for n analyses */
  p.runButton = (n) => {
    const count = main.input ? n : 0;
    const b = h('button', { type: 'button', class: 'cmp-run', 'data-focus': 'run', text: `run ${count} analyses`, title: `about ${Math.round(runner.estimate(main.input, count) / 1000)} s` });
    b.addEventListener('click', force);
    return h('p', { class: 'cmp-wait' }, b);
  };

  if (details instanceof HTMLDetailsElement) {
    let last = details.open;
    details.addEventListener('toggle', () => {
      if (details.open === last) return;
      last = details.open;
      env.onToggle();
      if (!details.open) { p.cancel(); return; }
      if (main.input) p.update(false); else env.wantResult();
    });
  }
  return p;
}

/** One run of a panel p for `input`: what is cached is shown at once, the rest is analyzed (or waits for a click). */
async function compute(p, { env, runner, input, isOpen, keyOf, jobsFor, isStale, signal }) {
  if (!input || !isOpen()) return;
  const key = keyOf(input);
  if (key !== p.shownKey) { p.shownKey = key; p.results = new Map(); p.doneKey = null; p.mock = false; }
  if (p.doneKey === key) { p.redraw(); return; }
  const all = jobsFor(input), jobs = [];
  for (const j of all) {
    if (p.results.has(j.id)) continue;
    const r = runner.cached(input.hex, j);
    if (r) p.results.set(j.id, r); else jobs.push(j);
  }
  p.waitingForClick = jobs.length > 0 && runner.estimate(input, jobs.length) > BUDGET_MS && p.forcedKey !== key;
  if (p.waitingForClick) { p.progress = ''; p.redraw(); p.setState('waiting'); return; }

  const t0 = performance.now();
  p.runningKey = key;
  p.setState('running');
  const missing = env.pool?.() ? 0 : jobs.filter((j) => !env.tableLoaded(j.arch)).length;
  let tablesDone = 0;
  p.progress = jobs.length ? `${p.results.size}/${all.length}` : '';
  p.redraw();
  let finished = false;
  try {
    finished = await runner.run(input.hex, jobs, {
      isStale: () => isStale() || !isOpen(), signal,
      onTable: () => { tablesDone++; p.progress = `loading tables ${tablesDone}/${missing}`; p.paintInfo(); },
      onResult: (job, r) => {
        p.results.set(job.id, r);
        if (r.mock) p.mock = true;
        if (!p.progress.startsWith('loading') || env.tableLoaded(job.arch)) p.progress = `${p.results.size}/${all.length}`;
        p.paintInfo();
        p.redrawSoon();
      },
    });
  } finally {
    if (p.runningKey === key) p.runningKey = null;
  }
  if (finished && p.shownKey === key) {
    p.doneKey = key;
    p.ms = performance.now() - t0;
    p.runs++;
    p.details.dataset.runs = String(p.runs);
    p.details.dataset.ms = p.ms.toFixed(1);
  }
  p.progress = '';
  p.setState(finished ? 'done' : 'idle');
  p.redraw();
}
