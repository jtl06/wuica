// A–B of two loops that do other amounts of work per iteration (web/js/steps.js, ab.js): "steps differ ×16" in place of
// "B worse", the steps of both sides and a click that counts per element; also where the loops step other
// registers; nothing of it with counts given or the same step. Single mode: "elems 8?" for a scaled index. In headless Chrome with the real analyzer.
//
//   node tests-js/web_steps_browser.mjs [--chrome PATH] [--shots DIR]
import fs from 'node:fs';
import path from 'node:path';
import { findChrome, launch, serve, copyDist, Page, HELPERS, checker, ROOT } from './cdp.mjs';
import { encodeState } from '../web/js/url-state.js';

const check = checker('steps');
const J = JSON.stringify;
const chrome = findChrome();
if (!fs.existsSync(path.join(ROOT, 'web/dist/manifest.json'))) { console.log('web/dist is missing: run web/build.sh first'); process.exit(1); }
if (!chrome) { console.log('Chrome not found (use --chrome PATH): skipped'); process.exit(0); }
const at = process.argv.indexOf('--shots'), shots = at > 0 ? process.argv[at + 1] : null;

const A = '.L3:\n movss xmm0, [rdi+rax]\n mulss xmm0, [rsi+rax]\n addss xmm1, xmm0\n add rax, 4\n cmp rax, rdx\n jne .L3\n';
const B = '.L3:\n vmovups ymm0, [rdi+rax]\n vmovups ymm1, [rdi+rax+32]\n vfmadd231ps ymm2, ymm0, [rsi+rax]\n vfmadd231ps ymm3, ymm1, [rsi+rax+32]\n add rax, 64\n cmp rax, rdx\n jne .L3\n';
const INDEX = 'loop:\n vmovups ymm0, [rdi+rax*4]\n vaddps ymm0, ymm0, [rsi+rax*4]\n vmovups [rdi+rax*4], ymm0\n add rax, 8\n cmp rax, rdx\n jb loop\n';

const srv = await serve(await copyDist());
const { browser, close } = await launch(chrome);
let page, n = 0;
const shot = async (name) => { if (shots) await page.screenshot(path.join(shots, `${name}.png`)); };
const open = async (state) => { await page.goto(`${srv.origin}/?nosw=1&n=${++n}#${encodeState({ mode: 'asm', arch: 'ZEN3', ...state })}`); await page.ready(); };
const ab = () => page.eval(`${HELPERS} await until(() => document.querySelector('.ab-delta') && ['done', undefined].includes(document.querySelector('#ab-cpus').dataset.state), 30000);
  const q = (s) => document.querySelector(s);
  return { text: q('.ab-delta').textContent.trim(), verdict: q('.ab-delta').dataset.verdict, steps: q('.ab-delta').classList.contains('ab-steps'), hint: q('.ab-hint')?.textContent.trim() ?? null, unit: q('.ab-tp .unit').textContent,
    works: [q('#a-work').value, q('#b-work').value], sr: q('.ab-sr').textContent, neutral: !q('#ab-cpus .ab-better, #ab-cpus .ab-worse') && !/slower|×/.test(q('#ab-cpus').textContent), hash: location.hash,
    scrolls: document.documentElement.scrollHeight > innerHeight || document.documentElement.scrollWidth > innerWidth, cut: [...document.querySelectorAll('.ab-tp, .ab-hint')].some((e) => e.scrollWidth > e.clientWidth + 1) }`);
const single = () => page.eval(`${HELPERS} await until(() => document.querySelector('.tp .value'), 30000);
  const b = document.querySelector('.ab-offer');
  return { offer: b.hidden ? null : b.getAttribute('aria-label'), text: b.textContent, disabled: b.disabled, work: document.querySelector('#a-work').value, unit: document.querySelector('.tp .unit')?.textContent, bar: document.querySelector('.toolbar').getBoundingClientRect().height, box: document.querySelector('#a-work').getBoundingClientRect().left }`);
try {
  page = await Page.open(browser, { width: 1440, height: 900 });
  await open({ ab: true, text: A, bMode: 'asm', bText: B, cpus: 'SKL,ZEN3,ICL' });
  const d = await ab();
  check(d.text === 'steps differ ×16 Δ +1.00 (+33%)' && d.steps && d.verdict === 'worse' && d.neutral, 'the box says that the steps differ, the Δ stays; the table per CPU without verdicts', J(d));
  check(d.hint === 'A rax += 4 B rax += 64 · compare per element: elems 1 and 16', 'the steps and the offer', J(d.hint));
  check(/, steps differ ×16$/.test(d.sr) && !d.scrolls && !d.cut, 'said to screen readers; the page does not scroll, nothing is cut', J(d));
  await shot('ab-hint-dark');
  await page.eval(`document.querySelector('.ab-use').click(); return 0`);
  await page.waitFor(`/bw=16/.test(location.hash)`, 'the link');
  const e = await ab();
  check(/^B better Δ −2\.75 \(−92%\) · 12\.00× faster$/.test(e.text) && e.hint === null && !e.neutral && e.unit === 'cycles/element' && J(e.works) === '["1","16"]' && /bw=16/.test(e.hash), 'a click fills both boxes: per element, no hint, in the link', J(e));
  await shot('ab-after-dark');
  await open({ ab: true, text: B, bMode: 'asm', bText: A });
  check((await ab()).text === 'steps differ ×1/16 Δ −1.00 (−25%)', 'the other way round: ×1/16', J(await ab()));
  await open({ ab: true, text: A, bMode: 'asm', bText: B.replace(/rax/g, 'rcx') });
  { const r = await ab(); check(r.text === 'steps differ ×16 Δ +1.00 (+33%)' && r.neutral && r.hint === 'A rax += 4 B rcx += 64 · compare per element: elems 1 and 16', 'other registers: the same, with the register of each side', J(r)); }
  for (const [what, more] of [['counts given', { bText: B, aWork: 2, bWork: 32 }], ['the same step', { bText: A.replace('mulss', 'addss') }]]) {
    await open({ ab: true, text: A, bMode: 'asm', ...more });
    const r = await ab();
    check(r.hint === null && !r.steps && /^(?:B better|B worse|no change)/.test(r.text), `${what}: nothing of it`, J(r));
  }
  await open({ ab: true, text: A, bMode: 'asm', bText: '<img src=x>:\n' + B }); // (the text of the code is never markup)
  check(await page.eval(`return !document.querySelector('.ab-hint img, .ab-tp img')`), 'no markup from the code');

  // single mode
  await open({ text: INDEX });
  const s = await single();
  check(s.offer === 'elems 8?' && !s.disabled && s.work === '1', 'single: a scaled index offers its step', J(s));
  await shot('single-offer-dark');
  await open({ text: INDEX.replace(/\*4/g, '') });
  const none = await single();
  check(none.offer === null && none.bar === s.bar && none.box === s.box, 'single: byte steps offer nothing; the box and the row are where they were', J([none, s]));
  await open({ text: INDEX });
  await single();
  await page.eval(`document.querySelector('.ab-offer').click(); return 0`);
  const t = await single();
  check(t.offer === null && t.work === '8' && /element/.test(t.unit), 'single: a click fills the box', J(t));
  await open({ text: INDEX });
  await single();
  check(await page.eval(`const c = document.querySelector('#code'), b = document.querySelector('.ab-offer'); c.value = c.value.replace(/8/, '16'); c.dispatchEvent(new Event('input', { bubbles: true })); return b.disabled && !b.hidden`), 'single: not to click while the code is another');
  await page.waitFor(`document.querySelector('.ab-offer').textContent === '16?' && !document.querySelector('.ab-offer').disabled`, 'the new step');
  // another width, and the light theme
  await page.cmd('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'light' }] });
  await open({ text: INDEX });
  await single(); await shot('single-offer-light');
  await open({ ab: true, text: A, bMode: 'asm', bText: B, cpus: 'SKL,ZEN3,ICL' });
  await ab(); await shot('ab-hint-light');
  check(page.problems.filter((p) => !/img/.test(p)).length === 0, 'no console errors', page.problems.join('\n'));
} finally { await page?.close?.().catch(() => {}); await close(); await srv.stop(); }
process.exit(check.summary() ? 1 : 0);
