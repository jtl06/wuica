// The parts of A–B's diff tab: folds (<details>) that stay as the user left them from one result to the next, and which of
// them are open where the pane has no room for all.
//
// Δ and the tables: where the pane has no room for both, one of them, Δ unless the user opened the tables (arrange). The
// others, where the page does not scroll (from 1200 × 700), one at a time.

import { h, row } from './render.js';

const MAIN = ['diff', 'tables'];
const allFolds = () => /** @type {HTMLDetailsElement[]} */ ([...document.querySelectorAll('#ab-main details.ab-fold')]);

/** The folds of the diff tab, for the life of the page: {fold, arrange, forget}. */
export function createFolds() {
  // open: the parts the user opened or closed, by name (not set: the page decides); last: the one of Δ and tables opened
  // last; roomy: whether both had room (workspace.js arrange), for the next drawing
  const user = { open: /** @type {Record<string, boolean>} */ ({}), last: 'diff', roomy: true };
  let arranged = null; // Δ and the tables of the drawn view (arrange), or null: nothing differs, Δ is one of the others
  const still = window.matchMedia?.('(min-width: 1200px) and (min-height: 700px)');
  const given = new WeakMap(); // a fold -> its state as last given by the page or noted; another one is the user's choice

  const put = (d, open) => { given.set(d, open); d.open = open; };
  const note = (d) => {
    if (d.open === given.get(d)) return;
    const name = d.dataset.fold;
    given.set(d, d.open);
    user.open[name] = d.open;
    if (d.open && MAIN.includes(name)) user.last = name;
  };

  // A fold that opens closes the others there is no room for (in the click, before it opens: the page is never drawn with both)
  document.addEventListener('click', (e) => {
    const d = e.target instanceof Element ? /** @type {HTMLDetailsElement | undefined} */ (e.target.closest('#ab-main details.ab-fold > summary')?.parentElement) : null;
    if (!d || d.open) return;
    const isMain = (x) => !!arranged && MAIN.includes(x.dataset.fold ?? '');
    const main = isMain(d);
    if (main ? user.roomy : !still?.matches) return;
    for (const o of allFolds()) if (o !== d && o.open && isMain(o) === main) { if (main) put(o, false); else o.open = false; }
  }, true);

  /** a row of the tab with a fold in it, open as the user left it */
  function fold(name, label, summary, ...content) {
    const d = h('details', { class: 'ab-fold', 'data-fold': name }, h('summary', null, summary), ...content);
    put(d, !!user.open[name]);
    d.addEventListener('toggle', () => { note(d); if (MAIN.includes(name)) arranged?.set(user.roomy); });
    return row(label, d);
  }

  /**
   * Δ and the tables in the drawn view, for workspace.js, which measures (`arrange` of #ab-main): {diff, tables: the folds,
   * set(roomy): the pane has room for both or not, both(f): f with both open, show(): the tables are asked for (a jump to
   * one of their rows)}. The user's choice comes first, then Δ.
   */
  function arrange(diff, tables) {
    const set = (roomy) => {
      note(diff); note(tables);
      user.roomy = roomy;
      let d = user.open.diff ?? true, t = user.open.tables ?? (roomy || !d);
      if (d && t && !roomy) { if (user.last === 'tables' && user.open.tables) d = false; else t = false; }
      put(diff, d); put(tables, t);
    };
    const both = (f) => {
      note(diff); note(tables);
      const was = [diff.open, tables.open];
      put(diff, true); put(tables, true);
      f();
      put(diff, was[0]); put(tables, was[1]);
    };
    const show = () => { user.open.tables = true; user.last = 'tables'; set(user.roomy); };
    set(user.roomy);
    arranged = { diff, tables, set, both, show };
    return arranged;
  }

  /** another view is drawn: no Δ and tables to arrange yet */
  function forget() { arranged = null; }

  return { fold, arrange, forget };
}
