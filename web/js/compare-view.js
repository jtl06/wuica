// The compare views: the table of the checked CPUs (above the detailed result, when several are checked: compare-cpus.js)
// and the focused CPU at every alignment offset (a panel below the result: compare-sweep.js). compare-panel.js runs their
// analyses and holds what a panel does whatever it shows; the data handling is compare.js's. The page (app.js) passes in
// what they need: no other module state is touched from here.

import { setCopy } from './copy-view.js';
import { createRunner } from './compare-panel.js';
import { createCpusPanel } from './compare-cpus.js';
import { createSweepPanel } from './compare-sweep.js';

// env: {
//   els: {cpus, cpusInfo, cpusBody, sweep, sweepInfo, sweepBody}   the table's box and the sweep's <details>, their hints and bodies
//   engine()                the analyzer (analyze(request), capabilities)
//   checked()               the checked CPUs in menu order ({key, title, table, experimental})
//   multi()                 true: the table of the checked CPUs is shown (several checked, single mode)
//   tableLoaded(key), ensureTable(key)
//   pool()                  the worker pool (pool.js) or null: then the analyses run in engine(), one at a time
//   work()                  the elements per iteration the table counts with
//   decorateCpus(table, {hex, options})   the table was drawn (cmp-slots.js)
//   onArch(key), onAlign(offset)   a row or a point was chosen
//   onToggle()              a panel was opened or closed (the URL keeps it)
//   wantResult()            a panel was opened before any result: analyze the input
// }
export function createComparePanels(env) {
  // the latest successful main analysis ({hex, arch, options, elapsedMs, response, code}), and whether it is out of date
  const main = { input: null, stale: false };
  const runner = createRunner(env);
  const { panel: cpus, results: cpuResults } = createCpusPanel({ env, runner, main });
  const { panel: sweep, resetCursor } = createSweepPanel({ env, runner, main });
  const panels = [cpus, sweep];

  function showCpus() {
    const on = env.multi();
    env.els.cpus.hidden = !on;
    if (!on) { cpus.cancel(); setCopy('cpus', null); }
    return on;
  }
  return {
    // a successful main analysis: {hex, arch, options, elapsedMs, response}; auto: it was a live run. Its own result
    // is the focused CPU's row and the sweep's point at its offset (the same numbers as the detailed result).
    update(next, { auto = false } = {}) {
      main.input = next;
      main.stale = false;
      resetCursor();
      if (next.response) runner.keepResponse(next.hex, next, next.response);
      showCpus();
      for (const p of panels) p.update(auto);
    },
    // the elements per iteration changed: the table again (no new analysis)
    redrawCpus() { if (showCpus() && main.input) cpus.redraw(); },
    cpuResults,
    // the checked CPUs changed (or single / A–B): show or hide the table; it computes what is missing
    refreshCpus() {
      if (!showCpus()) return;
      if (main.input) cpus.update(false); else env.wantResult();
    },
    // the main result no longer matches the input
    setStale(stale) {
      if (stale === main.stale) return;
      main.stale = stale;
      for (const p of panels) p.paintStale();
    },
    setOpen({ sweep: s = false }) {
      env.els.sweep.open = !!s;
    },
    open() { return { sweep: env.els.sweep.open }; },
  };
}
