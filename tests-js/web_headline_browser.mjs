// The headline of a single result, in the built site (web/js/render.js, insight-view.js, reason.js, compare-view.js,
// workspace.js): the line under the limits says why for the limit that is named, keeps its place while its details are
// on their way, and shortens a long chain to the pane's width; the next limit is marked; the divider is a limit; a block
// with instructions without data has a lower bound; the bound tab's tooltip is of the shown result; the CPU table names
// the nearest limit; n goes to the rows behind the line.
// Headless Chrome (--headless, --remote-debugging-port) through tests-js/cdp.mjs; skipped (exit 0) without Chrome.
//
//   node tests-js/web_headline_browser.mjs [--chrome PATH]
import fs from 'node:fs';
import path from 'node:path';
import { findChrome, launch, serve, copyDist, Page, HELPERS, checker, ROOT } from './cdp.mjs';
import { encodeState } from '../web/js/url-state.js';

const chrome = findChrome();
const check = checker('headline browser');
if (!fs.existsSync(path.join(ROOT, 'web/dist/manifest.json'))) { console.log('web/dist is missing: run web/build.sh first'); process.exit(1); }
if (!chrome) { console.log('Chrome not found (use --chrome PATH): skipped'); process.exit(check.summary() ? 1 : 0); }

const J = JSON.stringify;
const LOADS = '.L:\n' + [0, 32, 64].map((d) => ` vmovups ymm1, [rsi+rax+${d}]\n vaddps ymm1, ymm1, [rdi+rax+${d}]\n vmovups [rdi+rax+${d}], ymm1\n`).join('') + ' add rax, 96\n cmp rax, rdx\n jb .L\n';
const DIVS = '.L:\n' + [0, 4, 8, 12].map((d) => ` mov eax, [rdi+4*r10+${d}]\n xor edx, edx\n div esi\n mov [rdi+4*r10+${d}], eax\n`).join('') + ' add r10, 4\n cmp r9, r10\n jne .L\n';
const HASH = '.L:\n vpaddq ymm0, ymm0, [rdi]\n vpsrlq ymm5, ymm0, 47\n vpxor ymm0, ymm0, ymm5\n vpxor ymm0, ymm0, ymm9\n vpmuludq ymm6, ymm0, ymm8\n vpsrlq ymm0, ymm0, 32\n vpmuludq ymm0, ymm0, ymm8\n vpsllq ymm0, ymm0, 32\n vpaddq ymm0, ymm0, ymm6\n add rdi, 32\n cmp rdi, rdx\n jne .L\n';
const GAP = '.L:\n fsin\n dec rcx\n jnz .L\n';
// (each iteration a chain of its own that the reorder buffer has to hold: nothing is named)
const STALL = '.L:\n vmovdqu ymm0, [rsi]\n' + ' vpmuludq ymm0, ymm0, ymm1\n vpaddd ymm0, ymm0, ymm2\n'.repeat(60) + ' vmovdqu [rdi], ymm0\n add rsi, 32\n add rdi, 32\n dec rcx\n jnz .L\n';

const srv = await serve(await copyDist());
const { browser, close } = await launch(chrome);
let page, n = 0;
const PRE = `${HELPERS}
  const text = (s) => document.querySelector(s)?.innerText.replace(/\\s+/g, ' ').trim() ?? null;
  const settle = async () => { await until(() => $('results').dataset.run && !$('results').hasAttribute('aria-busy') && document.querySelector('table.uops'), 60000); await until(() => !/…$/.test(text('.ins-reason-row') ?? '…'), 20000).catch(() => {}); await wait(150); };
  const S = () => { const f = document.querySelector('.ins-reason-row > .field'); return { tp: text('.tp-main'), value: text('.tp .value'), bn: text('.bn-line'), limits: text('.limits'), limitLines: Math.round(document.querySelector('.limits').getBoundingClientRect().height / document.querySelector('.limits .lim').getBoundingClientRect().height),
    why: text('.ins-reason-row'), over: f ? f.scrollWidth - f.clientWidth : null, tip: document.querySelector('.view-tab[data-tab="bound"]').title, next: document.querySelector('.limits .next')?.title ?? null, marks: document.querySelectorAll('tr.ins-on-chain').length }; };`;
const run = (js) => page.eval(`${PRE} ${js}`);
const load = async (state) => { await page.goto(`${srv.origin}/?nosw=1&n=${++n}#${encodeState({ mode: 'asm', arch: 'SKL', ...state })}`); await page.ready(); return run('await settle(); return S();'); };

try {
  page = await Page.open(browser, { width: 1440, height: 900 });

  // ports: the port set; the next limit where its number is; pasting another loop changes the bound tab's tooltip
  const start = await load({ text: '.L:\n addss xmm1, xmm0\n dec rcx\n jnz .L\n' });
  check(start.why === 'chain addss xmm1, xmm0 ↻' && start.marks === 1, 'a chain: as before, its rows marked', J(start));
  const loads = await run(`const y = () => document.querySelector('.view-tabs').getBoundingClientRect().top; const seen = new Set(), ys = new Set();
    const watch = new MutationObserver(() => { const t = text('.ins-reason-row'); if (t && document.querySelector('.view-tabs')) { seen.add(t); ys.add(y()); } });
    watch.observe($('result-body'), { childList: true, subtree: true });
    const r0 = $('results').dataset.run; $('code').value = ${J(LOADS)}; $('code').dispatchEvent(new Event('input', { bubbles: true }));
    await until(() => $('results').dataset.run !== r0); await settle(); watch.disconnect(); ys.add(y()); return { ...S(), seen: [...seen], ys: [...ys] };`);
  check(loads.why === 'ports p23 9 uops / 2 = 4.50' && loads.marks === 0, 'ports: the set behind the limit, not the chain', J(loads));
  check(loads.seen.includes('ports …') && loads.ys.length === 1, 'the line keeps its place while the details are on their way', J([loads.seen, loads.ys]));
  const next = /(\S+) \d+\.\d\d next, ≤×(\d+\.\d)/.exec(loads.limits);
  check(next && next[1] !== 'Ports' && /^without Ports, at best /.test(loads.next), 'the next limit is marked where its number is', J([loads.limits, loads.next]));
  check(next && loads.tip === `by resource · next ${next[1]} ≤×${next[2]} (2)`, 'the bound tab\'s tooltip is of the shown result', J([start.tip, loads.tip]));
  const hot = await run(`document.dispatchEvent(new KeyboardEvent('keydown', { key: 'n', bubbles: true })); await wait(100); return document.querySelector('table.uops').vr.data.sel;`);
  check(hot >= 0 && hot < 9, 'n: a row behind the line', J(hot));

  // the divider: a limit (uiCA lists none), on one line with the six others; the tab strip as high as with fewer
  const divs = await load({ text: DIVS, cpus: ['SKL', 'ZEN3'].join() });
  check(/nearest Divider 24\.00$/.test(divs.bn) && /Ports 16\.00 Divider 24\.00/.test(divs.limits) && divs.why === 'div div esi ×4 24.00' && divs.limitLines === 1, 'four div: the divider', J(divs));

  const divCell = await run(`await until(() => document.querySelector('tr[data-arch="SKL"] td.cmp-bn')?.textContent, 20000); await wait(300); return document.querySelector('tr[data-arch="SKL"] td.cmp-bn').textContent;`);
  check(divCell === '≈ Divider 24.00', 'the CPU table: the divider is the nearest limit', divCell);
  const md = await run(`let out = ''; Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async (t) => { out = t; } } }); document.querySelector('#cmp-cpus .cmp-copy').click(); await until(() => out, 5000); return out;`);
  check(/^\| SKL .*\(nearest Divider\)/m.test(md), 'the copied table names it too', md);

  // instructions without data: a lower bound; the number itself as it was
  const gap = await load({ text: GAP, cpus: ['SKL', 'ZEN3'].join() });
  const cell = await run(`await until(() => document.querySelectorAll('.cmp-tp').length === 2 && !/…/.test([...document.querySelectorAll('.cmp-tp')].map((e) => e.textContent).join()), 20000); return document.querySelector('tr[data-arch="SKL"] .cmp-tp').textContent;`);
  check(/^≥ 1\.00 cycles\/iteration$/.test(gap.tp) && gap.value === '1.00' && cell === '≥ 1.00', 'instructions without data: ≥', J([gap, cell]));
  check(/^\d/.test(divs.tp), 'no ≥ otherwise', divs.tp);

  // a long chain: shortened to the pane, never cut; narrower: fewer steps, the slow one stays; the CPU table; n
  const hash = await load({ text: HASH, arch: 'ICX', cpus: ['ICX', 'ZEN3'].join() });
  check(/^chain vpaddq 1 → .*vpmuludq 5 → .*↻ = \d+$/.test(hash.why) && hash.over <= 0, 'a long chain: mnemonics, latencies, the total', J(hash));
  const keyed = await run(`document.dispatchEvent(new KeyboardEvent('keydown', { key: 'n', bubbles: true })); await wait(100); const i = document.querySelector('table.uops').vr.data.sel; return [i, document.querySelector('table.uops').vr.data.chain.map((x) => x.row ?? x)];`);
  check(/^bottleneck unknown/.test(hash.bn) && keyed[0] >= 0 && keyed[1].includes(keyed[0]), 'n without a named bottleneck: a row of the shown chain', J([hash.bn, keyed]));
  const narrow = await run(`document.documentElement.style.setProperty('--input-single', '736px'); await wait(400); return S();`);
  check(/^chain .*… → vpmuludq 5 → .*↻ = \d+$/.test(narrow.why) && narrow.over <= 0 && narrow.why.length < hash.why.length, 'a narrower pane: shorter, the slowest step stays', J([hash.why, narrow]));
  const bns = await run(`await until(() => document.querySelectorAll('.cmp-bn').length >= 2, 20000); await wait(500); return [...document.querySelectorAll('td.cmp-bn')].map((e) => e.textContent);`);
  check(bns.length === 2 && bns.every((t) => t && t !== 'unknown') && (!/unknown/.test(hash.bn) || bns.some((t) => /^≈ \w+ \d+\.\d\d$/.test(t))), 'the CPU table names the nearest limit', J([bns, hash.bn]));

  // nothing named, no limit near: what the simulation waited for
  const stall = await load({ text: STALL, arch: 'ZEN3' });
  check(/^bottleneck unknown · nearest /.test(stall.bn) && /^stalls .+, \d+% of the issue slots lost$/.test(stall.why), 'nothing named: the stalls', J(stall));
  // per element
  const per = await load({ text: LOADS, aWork: 24 });
  check(per.why === 'ports p23 9 uops / 2 / 24 elems = 0.19' && /Ports 0\.19/.test(per.limits), 'per element', J(per));
  check(page.problems.length === 0, 'no console errors', page.problems.join('\n'));
} catch (e) {
  check(false, 'the test ran to the end', e?.stack ?? String(e));
} finally {
  await close();
  await srv.stop();
}
process.exit(check.summary() ? 1 : 0);
