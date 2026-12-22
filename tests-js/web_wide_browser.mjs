// Wide windows and the divider between the panes (web/css/style.css, web/js/workspace.js, web/js/trace.js): the
// workspace takes the window's width, the trace and cut instructions gain from it, small tables are not spread out; the
// divider is dragged (real mouse events), moved with the keys, kept per mode over a reload, held within the panes' least
// widths when the window is resized, and gone with the input folded and in the narrow layout; the trace is never blank
// while the width changes. Headless Chrome through tests-js/cdp.mjs; skipped (exit 0) without Chrome.
//
//   node tests-js/web_wide_browser.mjs [--chrome PATH]
import fs from 'node:fs';
import path from 'node:path';
import { findChrome, launch, serve, copyDist, Page, HELPERS, checker, ROOT } from './cdp.mjs';
import { encodeState } from '../web/js/url-state.js';
import { CLASSIC_EXAMPLES } from '../web/js/examples.js';

const chrome = findChrome();
const check = checker('wide browser');
if (!fs.existsSync(path.join(ROOT, 'web/dist/manifest.json'))) { console.log('web/dist is missing: run web/build.sh first'); process.exit(1); }
if (!chrome) { console.log('Chrome not found (use --chrome PATH): skipped'); process.exit(check.summary() ? 1 : 0); }

const ex = (id) => CLASSIC_EXAMPLES.find((e) => e.id === id).text.intel;
const AB = encodeState({ mode: 'asm', text: ex('dot1'), arch: 'SKL', ab: true, bMode: 'asm', bText: ex('dot4') });
const srv = await serve(await copyDist());
const { browser, close } = await launch(chrome);
let page;
const settle = () => page.eval(`${HELPERS} await until(() => $('results').dataset.run && !$('results').hasAttribute('aria-busy') && $('status-wrap').classList.contains('idle') && document.querySelector('table.uops'), 60000); await wait(400);`);
let n = 0;
const load = async (frag = '') => { await page.goto(`${srv.origin}/?nosw=1&n=${++n}${frag ? '#' + frag : ''}`); await page.ready(); await settle(); };
const tab = (t) => page.eval(`${HELPERS} document.querySelector('.view-tab[data-tab="${t}"]').click(); await until(() => { const d = document.querySelector('details.trace-panel, details.trace-ab'); return '${t}' !== 'trace' || (d && (d.wuicaTrace || d.wuicaTraces) && document.querySelector('canvas').width > 300); }); await wait(300);`);
// the divider and the panes: null without a divider in sight
const S = () => page.eval(`const d = document.getElementById('divider'), i = document.getElementById('input').getBoundingClientRect(), r = document.getElementById('results');
  const shown = !!d?.getClientRects().length, b = d?.getBoundingClientRect(), num = (a) => Number(d?.getAttribute(a));
  return { shown, x: shown ? b.left + b.width / 2 : null, y: shown ? b.top + b.height / 2 : null, input: Math.round(i.width), line: r.getBoundingClientRect().left, result: r.clientWidth,
    min: num('aria-valuemin'), max: num('aria-valuemax'), now: num('aria-valuenow'), over: Math.max(r.scrollWidth - r.clientWidth, document.documentElement.scrollWidth - innerWidth) };`);
const mouse = (type, x, y, clickCount = 1) => page.cmd('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount });
const frames = (k = 3) => page.eval(`for (let i = 0; i < ${k}; i++) await new Promise((r) => requestAnimationFrame(r)); await new Promise((r) => setTimeout(r));`);
const press = async (key, keyCode) => { await page.key(key, { keyCode }); await frames(); };

try {
  page = await Page.open(browser, { width: 2560, height: 1440 });

  // ---- the width --------------------------------------------------------------------------------------------------------
  for (const [w, h] of [[1200, 700], [1600, 900], [1920, 1080], [2560, 1440], [3840, 2160]]) {
    await page.size(w, h);
    await load();
    const r = await page.eval(`const m = document.querySelector('main').getBoundingClientRect(), t = document.querySelector('.top').getBoundingClientRect(), u = document.querySelector('table.uops').getBoundingClientRect(), v = document.getElementById('results');
      return { main: Math.round(m.width), top: Math.round(t.width), uops: Math.round(u.width), pane: v.clientWidth - parseFloat(getComputedStyle(v).paddingLeft) };`);
    check(r.main >= w - 20 && r.top >= w - 20, `${w}: the workspace takes the window's width`, JSON.stringify(r));
    if (w <= 1600) check(r.uops >= r.pane - 2, `${w}: the table fills its pane`, JSON.stringify(r));
    else check(r.uops <= 1210 && r.uops > 1000, `${w}: a small table is not spread over the pane`, JSON.stringify(r));
  }
  // the trace: as wide as its pane, every instruction whole; a narrow pane keeps the gutter it had
  await page.size(2560, 1440);
  await load(AB);
  const tables = await page.eval(`return [...document.querySelectorAll('#ab-main .ab-stack > .ab-col')].filter((c) => c.querySelector('table.uops')).map((c) => { const t = c.querySelector('table.uops'), b = t.getBoundingClientRect();
    return { left: b.left, right: b.right, top: b.top, cut: [...t.querySelectorAll('tbody th.first > :first-child')].filter((x) => x.scrollWidth > x.clientWidth + 1).length }; });`);
  check(tables.length === 2 && tables[0].top === tables[1].top && tables.every((t) => t.cut === 0), '2560 A–B: side by side, no instruction cut', JSON.stringify(tables));
  check(tables[1].left - tables[0].right < 40 && tables.every((t) => t.right - t.left < 900), '2560 A–B: the two tables next to each other, not spread out', JSON.stringify(tables));
  await tab('trace');
  const TRACE = `const d = document.querySelector('details.trace-ab, details.trace-panel'), v = d.wuicaTrace ?? d.wuicaTraces.a;
    const cs = [...document.querySelectorAll('canvas')].filter((c) => c.getClientRects().length).map((c) => Math.round(c.getBoundingClientRect().width));`;
  const wideTrace = await page.eval(`${TRACE} return { cs, G: v.G, need: v.labelNeed(), pane: document.getElementById('results').clientWidth };`);
  check(wideTrace.cs[0] > 1700, '2560: the trace takes the width', JSON.stringify(wideTrace));
  check(wideTrace.G > 280 && wideTrace.G >= wideTrace.need, '2560: the trace shows every instruction whole', JSON.stringify(wideTrace));
  await page.size(1600, 900);
  await page.eval('await new Promise((r) => setTimeout(r, 400));');
  check((await page.eval(`${TRACE} return v.G;`)) === 280, '1600: the trace\'s instructions keep 280 px');

  // ---- the divider: dragged ------------------------------------------------------------------------------------------------
  await page.size(1440, 900);
  await load();
  const s0 = await S();
  check(s0.shown && Math.abs(s0.x - s0.line) <= 1, 'the divider is on the line between the panes', JSON.stringify(s0));
  const sem = await page.eval(`const d = document.getElementById('divider'); return [d.getAttribute('role'), d.getAttribute('aria-orientation'), d.getAttribute('aria-controls'), d.tabIndex, !!d.getAttribute('aria-label'), getComputedStyle(d).cursor];`);
  check(sem.join() === 'separator,vertical,input,0,true,col-resize', 'the divider is a focusable vertical separator with a name', sem.join());
  check(s0.now === s0.input && s0.min < s0.now && s0.now < s0.max, 'its values are the width and its limits', JSON.stringify(s0));
  await mouse('mousePressed', s0.x, s0.y);
  await mouse('mouseMoved', s0.x + 60, s0.y); await mouse('mouseMoved', s0.x + 120, s0.y); await frames();
  const mid = await S();
  check(mid.input === s0.input + 120 && mid.now === mid.input, 'dragged: the width follows the pointer', JSON.stringify([s0, mid]));
  await mouse('mouseMoved', 1430, s0.y); await frames();
  const far = await S();
  check(far.input === s0.max && far.over <= 0, 'dragged past the end: the result keeps its least width', JSON.stringify(far));
  await mouse('mouseMoved', 2, s0.y); await frames();
  const near = await S();
  check(near.input === s0.min && near.over <= 0, 'dragged past the start: the input keeps its least width', JSON.stringify(near));
  await mouse('mouseMoved', s0.x + 100, s0.y); await mouse('mouseReleased', s0.x + 100, s0.y); await frames();
  await mouse('mouseMoved', s0.x + 300, s0.y); await frames();
  const end = await S();
  check(end.input === s0.input + 100, 'released: the width stays, and no longer follows', JSON.stringify(end));

  // kept over a reload, for single mode; A–B has its own
  await load();
  check((await S()).input === end.input, 'the width is kept over a reload', JSON.stringify([end, await S()]));
  await load(AB);
  const ab0 = await S();
  check(ab0.input !== end.input && ab0.input > 490, 'A–B keeps its own default', JSON.stringify(ab0));
  await page.eval(`document.getElementById('divider').focus();`);
  await press('ArrowLeft', 37);
  const ab1 = await S();
  await load();
  check((await S()).input === end.input, 'a width set in A–B is not single mode\'s', JSON.stringify([ab1, await S()]));
  await load(AB);
  check(ab1.input === ab0.input - 16 && (await S()).input === ab1.input, 'A–B\'s width is kept too', JSON.stringify([ab0, ab1, await S()]));

  // ---- the keys, the double click ------------------------------------------------------------------------------------------
  await load();
  await page.eval(`document.getElementById('divider').focus();`);
  await press('ArrowRight', 39);
  check((await S()).input === end.input + 16, 'Right: 16 px wider', JSON.stringify(await S()));
  await press('ArrowLeft', 37); await press('ArrowLeft', 37);
  check((await S()).input === end.input - 16, 'Left: 16 px narrower');
  await press('Home', 36);
  let s = await S();
  check(s.input === s.min && s.now === s.min, 'Home: the least width', JSON.stringify(s));
  await press('End', 35);
  s = await S();
  check(s.input === s.max && s.now === s.max, 'End: the greatest width', JSON.stringify(s));
  // re-clamped when the window shrinks, back when it grows
  const wish = s.input;
  await page.size(1200, 900); await page.eval('await new Promise((r) => setTimeout(r, 300));');
  s = await S();
  check(s.input < wish && s.input === s.max && s.now === s.input && s.over <= 0 && s.result >= 540, '1200: held within the smaller window', JSON.stringify(s));
  await page.size(1440, 900); await page.eval('await new Promise((r) => setTimeout(r, 300));');
  check((await S()).input === wish, '1440 again: the width that was asked for', JSON.stringify(await S()));
  s = await S();
  for (const [t, c] of [['mousePressed', 1], ['mouseReleased', 1], ['mousePressed', 2], ['mouseReleased', 2]]) await mouse(t, s.x, s.y, c);
  await frames();
  check((await S()).input === s0.input, 'double click: the default', JSON.stringify(await S()));
  await load();
  check((await S()).input === s0.input, 'and it stays the default after a reload');

  // ---- folded, narrow ------------------------------------------------------------------------------------------------------
  await page.eval(`document.getElementById('divider').focus();`);
  await press('ArrowRight', 39);
  const kept = (await S()).input;
  await page.eval(`document.getElementById('input-fold').click(); await new Promise((r) => setTimeout(r, 300));`);
  s = await S();
  check(!s.shown && s.input < 30, 'folded: no divider, the strip', JSON.stringify(s));
  await page.eval(`document.getElementById('input-fold').click(); await new Promise((r) => setTimeout(r, 300));`);
  s = await S();
  check(s.shown && s.input === kept, 'unfolded: the divider and the width again', JSON.stringify([kept, s]));
  await page.size(1100, 900); await page.eval('await new Promise((r) => setTimeout(r, 300));');
  s = await S();
  check(!s.shown && s.input > 900, '1100: no divider, one column', JSON.stringify(s));

  // ---- the trace while the width changes: drawn in the frame of the new width -----------------------------------------------
  await page.size(1440, 900);
  await load();
  await tab('trace');
  await page.eval(`window.__f = []; const c = [...document.querySelectorAll('canvas')].find((x) => x.getClientRects().length); const ch = new MessageChannel();
    const copy = document.createElement('canvas'), cx = copy.getContext('2d', { willReadFrequently: true });
    const lit = () => { copy.width = c.width; copy.height = Math.min(c.height, 200); cx.drawImage(c, 0, 0); const d = cx.getImageData(0, 0, copy.width, copy.height).data; let k = 0; for (let i = 0; i < d.length; i += 4) if (d[i] + d[i + 1] + d[i + 2] > 200) k++; return k; };
    ch.port1.onmessage = () => window.__f.push([c.width, lit()]); // (after the frame's paint)
    const f = () => { if (window.__f.length < 40) { ch.port2.postMessage(0); requestAnimationFrame(f); } }; requestAnimationFrame(f);`);
  s = await S();
  await mouse('mousePressed', s.x, s.y);
  for (let i = 1; i <= 20; i++) await mouse('mouseMoved', s.x + 8 * i, s.y);
  await page.eval(`while (window.__f.length < 40) await new Promise((r) => setTimeout(r, 20));`);
  await mouse('mouseReleased', s.x + 160, s.y);
  const fr = await page.eval('return window.__f;');
  check(new Set(fr.map((x) => x[0])).size > 4, 'dragged: the trace follows the width while dragging', JSON.stringify(fr));
  check(fr.every((x) => x[1] > 50), 'dragged: the trace is never blank', JSON.stringify(fr));
  const problems = page.take();
  check(problems.length === 0, 'no errors', problems.join(' | '));
} catch (e) {
  check(false, 'the test ran to the end', e?.stack ?? String(e));
} finally {
  await close();
  await srv.stop();
}
process.exit(check.summary() ? 1 : 0);
