// A–B's diff tab: what differs first and open (web/js/ab.js, web/js/workspace.js arrange), the uop tables under it, or
// closed where the pane has no room for both; the reader's own choice stays over new results; the tables as before where
// nothing differs; and the headline, whose verdict (delta, percent, factor) is never cut.
// Headless Chrome through tests-js/cdp.mjs; skipped (exit 0) without Chrome.
//
//   node tests-js/web_ab_changes_browser.mjs [--chrome PATH]
import fs from 'node:fs';
import path from 'node:path';
import { findChrome, launch, serve, copyDist, Page, HELPERS, checker, ROOT } from './cdp.mjs';
import { encodeState } from '../web/js/url-state.js';
import { CLASSIC_EXAMPLES } from '../web/js/examples.js';

const chrome = findChrome();
const check = checker('A-B changes browser');
if (!fs.existsSync(path.join(ROOT, 'web/dist/manifest.json'))) { console.log('web/dist is missing: run web/build.sh first'); process.exit(1); }
if (!chrome) { console.log('Chrome not found (use --chrome PATH): skipped'); process.exit(check.summary() ? 1 : 0); }

const ex = (id) => CLASSIC_EXAMPLES.find((e) => e.id === id).text.intel;
const link = (a, b, more = {}) => encodeState({ mode: 'asm', text: a, arch: 'SKL', ab: true, bMode: 'asm', bText: b, ...more });
const DEMO = link(ex('dot1'), ex('dot4')), SWAPPED = link(ex('dot4'), ex('dot1')), SAME = link(ex('dot1'), ex('dot1'));
const srv = await serve(await copyDist());
const { browser, close } = await launch(chrome);
let page, n = 0;
const PRE = `${HELPERS}
  const settle = async () => { await until(() => $('results').dataset.run && !$('results').hasAttribute('aria-busy') && $('status-wrap').classList.contains('idle') && document.querySelector('table.uops'), 60000); await wait(250); };
  const f = (name) => document.querySelector('#ab-main details.ab-fold[data-fold="' + name + '"]');
  const again = async () => { const r = $('results').dataset.run; $('ab-swap').click(); await until(() => $('results').dataset.run !== r, 60000); await settle(); };
  // the parts in the order seen: the tables' first row, Δ; which are open; whether the page scrolls; the least number of whole rows a table shows
  const S = () => { const top = (e) => (e?.getClientRects().length ? Math.round(e.getBoundingClientRect().top) : null);
    const rows = (e) => { if (!e?.getClientRects().length) return 0; const b = e.getBoundingClientRect(), t = e.querySelector('table'), hd = t.tHead.getBoundingClientRect().bottom, ft = t.tFoot ? t.tFoot.getBoundingClientRect().top : b.bottom;
      return [...t.tBodies[0].rows].filter((r) => r.getBoundingClientRect().top >= hd - 1 && r.getBoundingClientRect().bottom <= Math.min(b.bottom, ft) + 1).length; };
    return { diff: f('diff')?.open ?? null, tables: f('tables')?.open ?? null, delta: top(document.querySelector('#ab-main .ab-diff')), stack: top(document.querySelector('#ab-main .ab-stack table')),
      side: !!document.querySelector('.ab-stack.ab-side'), labels: [...document.querySelectorAll('#ab-main > .field > .row > .label')].map((e) => e.textContent).join(),
      scroll: document.documentElement.scrollHeight - innerHeight, pane: $('results').scrollHeight - $('results').clientHeight,
      dRows: rows(document.querySelector('#ab-main .ab-diff')?.closest('.table-wrap')), tRows: Math.min(...[...document.querySelectorAll('#ab-main .ab-stack .table-wrap')].map(rows)) }; };`;
const run = (js) => page.eval(`${PRE} ${js}`, { timeout: 120000 });
const load = async (frag, w, h) => { await page.size(w, h); await page.goto(`${srv.origin}/?nosw=1&n=${++n}#${frag}`); await page.ready(); return run('await settle(); return S();'); };
const J = JSON.stringify;

try {
  page = await Page.open(browser, { width: 1280, height: 720 });

  // ---- the defaults, by the pane's room -------------------------------------------------------------------------------------
  for (const [w, h] of [[1200, 700], [1280, 720], [1366, 768]]) {
    const s = await load(DEMO, w, h);
    check(s.diff === true && s.tables === false && s.labels.startsWith('Δ,tables,'), `${w}×${h}: the changes open and first, the tables closed`, J(s));
    check(s.scroll <= 0 && s.pane <= 0 && s.dRows >= 11, `${w}×${h}: every row of the changes, nothing scrolls`, J(s));
  }
  for (const [w, h] of [[1600, 900], [1920, 1080], [2560, 1440]]) {
    const s = await load(DEMO, w, h);
    check(s.diff && s.tables && s.delta < s.stack, `${w}×${h}: the changes, then the tables, both open`, J(s));
    check(s.scroll <= 0 && s.pane <= 0 && s.dRows >= 11 && s.tRows >= 8, `${w}×${h}: both usable, nothing scrolls`, J(s));
  }
  const nar = await load(DEMO, 390, 844);
  check(nar.diff && nar.tables && nar.delta < nar.stack, '390: the changes, then the tables (the page scrolls)', J(nar));
  for (const [w, h] of [[1280, 720], [1920, 1080]]) {
    const s = await load(SAME, w, h);
    check(s.diff === false && s.tables === null && s.stack !== null && s.stack < (await run(`return f('diff').getBoundingClientRect().top;`)), `${w}×${h}, nothing differs: the tables in view, the changes closed under them`, J(s));
  }

  // ---- the reader's choice --------------------------------------------------------------------------------------------------
  // short: one of the two; the choice stays over a new result, and over a taller window and back
  await load(DEMO, 1280, 720);
  const short = await run(`const out = [];
    f('tables').querySelector('summary').click(); await wait(200); out.push(S());
    await again(); out.push(S());
    f('diff').querySelector('summary').click(); await wait(200); out.push(S());
    await again(); out.push(S());
    f('tables').querySelector('summary').click(); await wait(200); f('tables').querySelector('summary').click(); await wait(200); out.push(S());
    return out;`);
  check(short[0].tables && !short[0].diff && short[0].scroll <= 0 && short[0].tRows >= 5, 'short: opening the tables closes the changes', J(short[0]));
  check(short[1].tables && !short[1].diff, 'short: the tables stay the open one after a new result', J(short[1]));
  check(short[2].diff && !short[2].tables && short[3].diff && !short[3].tables, 'short: the changes again, and after a new result', J(short.slice(2, 4)));
  check(short[4].diff && !short[4].tables, 'short: closing the tables brings the changes back', J(short[4]));
  // tall: each its own; closed ones stay closed
  await load(DEMO, 1920, 1080);
  const tall = await run(`const out = [];
    f('diff').querySelector('summary').click(); await wait(200); out.push(S());
    await again(); out.push(S());
    f('diff').querySelector('summary').click(); await wait(200); f('tables').querySelector('summary').click(); await wait(200); out.push(S());
    await again(); out.push(S());
    return out;`);
  check(!tall[0].diff && tall[0].tables && !tall[1].diff && tall[1].tables, 'tall: the changes closed stay closed after a new result', J(tall.slice(0, 2)));
  check(tall[2].diff && !tall[2].tables && tall[3].diff && !tall[3].tables, 'tall: the tables closed stay closed after a new result', J(tall.slice(2)));
  // the window's height, without a choice: the tables come and go
  await load(DEMO, 1920, 1080);
  await page.size(1280, 720); const small = await run('await wait(300); return S();');
  await page.size(1920, 1080); const large = await run('await wait(300); return S();');
  check(small.diff && !small.tables && large.diff && large.tables, 'the window resized: the tables close for the changes, and open again', J([small, large]));

  // the other folds, one at a time, over either: nothing scrolls but the parts themselves
  await load(DEMO, 1200, 700);
  const more = await run(`const out = [];
    for (const main of ['diff', 'tables']) { if (!f(main).open) f(main).querySelector('summary').click(); await wait(200);
      for (const name of ['limits', 'slots', 'text']) { const d = f(name) ?? [...document.querySelectorAll('#ab-main details.ab-fold')].at(-1); d.querySelector('summary').click(); await wait(250);
        out.push([main, name, d.open, f(main).open, [...document.querySelectorAll('#ab-main details.ab-fold[open]')].length, S().scroll]); d.querySelector('summary').click(); await wait(100); } }
    return out;`);
  check(more.length === 6 && more.every(([, , open, main, count, scroll]) => open && main && count === 2 && scroll <= 0), '1200×700: limits, slots and text open under the changes or the tables, the page does not scroll', J(more));

  // ---- keyboard, only changes, titles, the marks, a jump to a row --------------------------------------------------------
  await load(DEMO, 1280, 720);
  const kb0 = await run(`f('tables').querySelector('summary').focus(); return document.activeElement.textContent;`);
  await page.key('Enter', { keyCode: 13, text: '\r' });
  const kb = await run('await wait(250); return { ...S(), focus: document.activeElement.textContent };');
  check(kb.tables && !kb.diff && kb.focus === kb0, 'keyboard: Enter on "uops of A and B" opens them, the focus stays', J(kb));
  const marks = await run(`return [...document.querySelectorAll('#ab-main .ab-stack > .ab-col')].filter((c) => c.querySelector('table.uops')).map((c) => c.querySelectorAll('tr.abd-chg').length);`);
  check(marks.length === 2 && marks.every((k) => k === 5), 'the changed rows are marked in the full tables', J(marks));
  const only = await run(`f('diff').querySelector('summary').click(); await wait(200);
    const all = document.querySelectorAll('.ab-diff tbody tr').length, box = f('diff').querySelector('input[type="checkbox"]');
    const sm = f('diff').querySelector('summary').getBoundingClientRect(), b = box.getBoundingClientRect();
    const cut = [...document.querySelectorAll('.ab-diff tbody .ab-i > span:first-child')].filter((e) => !(e.title === e.textContent || /^jb /.test(e.title))).map((e) => [e.title, e.textContent]);
    box.click(); await wait(200);
    return { all, some: document.querySelectorAll('.ab-diff tbody tr').length, open: f('diff').open, line: Math.abs(sm.top - b.top) < 8 && b.left > sm.right, cut };`);
  check(only.all === 11 && only.some < 11 && only.open && only.line, 'only changes: on the summary\'s line, keeps the fold open', J(only));
  check(only.cut.length === 0, 'the changes: each instruction whole in its title', J(only));
  await load(DEMO, 1280, 720);
  const jump = await run(`document.dispatchEvent(new CustomEvent('wuica:show-table')); await wait(250); const a = S(); await again(); return [a, S()];`);
  check(jump.every((s) => s.tables && !s.diff && s.stack !== null), 'a jump to a row of the tables opens them', J(jump));

  // ---- the headline: the verdict whole, at every width of the pane -----------------------------------------------------------
  const HEAD = `const t = document.querySelector('.ab-tp'), d = t.querySelector('.ab-delta'), u = t.querySelector('.unit'), r = d.getBoundingClientRect(), p = $('results');
    return { text: d.innerText, cut: d.scrollWidth - d.clientWidth > 1 || r.right > p.getBoundingClientRect().left + p.clientWidth + 1 || r.left < p.getBoundingClientRect().left || (getComputedStyle(d).overflow !== 'visible' && d.scrollHeight - d.clientHeight > 1),
      unit: u.title, shown: Math.round(u.getBoundingClientRect().width), over: t.scrollWidth - t.clientWidth, lines: Math.round(t.getBoundingClientRect().height) };`;
  for (const [what, frag, want] of [['demo', DEMO, /^B better Δ −12\.00 \(−75%\) · 4\.00× faster$/], ['swapped', SWAPPED, /^B worse Δ \+12\.00 \(\+300%\) · 4\.00× slower$/]]) {
    for (const [w, h] of [[1200, 700], [1280, 720], [1366, 768], [1440, 900], [390, 844], [700, 900]]) {
      await load(frag, w, h);
      const s = await run(HEAD);
      check(want.test(s.text) && !s.cut && s.over <= 1, `headline, ${what} at ${w}: delta, percent and factor whole`, J(s));
      if (w === 1280) check(s.unit === 'cycles/iteration' && s.shown > 50, `headline, ${what} at ${w}: what gives way is the unit, whole in its title`, J(s));
    }
    // the input pane at its widest: the least width of the result
    await load(frag, 1280, 720);
    await run(`$('divider').focus();`);
    await page.key('End', { keyCode: 35 });
    const s = await run(`await wait(300); ${HEAD}`);
    check(want.test(s.text) && !s.cut && s.over <= 1, `headline, ${what}, the result pane at its least: delta, percent and factor whole`, J(s));
    await run(`localStorage.removeItem('wuica-input-width-ab');`);
    // several CPUs: the table beside the headline or above it
    await load(link(...(what === 'demo' ? ['dot1', 'dot4'] : ['dot4', 'dot1']).map(ex), { cpus: 'SKL,ZEN3,ADL-P' }), 1280, 720);
    const c = await run(HEAD);
    check(want.test(c.text) && !c.cut && c.over <= 1, `headline, ${what}, three CPUs: delta, percent and factor whole`, J(c));
  }
  check(page.problems.length === 0, 'no console errors', page.problems.join('\n'));
} finally { await page?.close?.().catch(() => {}); await close(); await srv.stop(); }
process.exit(check.summary() ? 1 : 0);
