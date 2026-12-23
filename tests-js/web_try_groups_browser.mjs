// The try tab's table (web/js/whatif.js): the original on top, the experiments in two row groups, `code` and `model`, and
// the note on rounding: only when an accumulator variant exists and the chain it splits is a floating-point operation.
// The rounding test on its own runs without Chrome; the page's checks are skipped (exit 0) without it.
//
//   node tests-js/web_try_groups_browser.mjs [--chrome PATH]
import fs from 'node:fs';
import path from 'node:path';
import { findChrome, launch, serve, copyDist, Page, HELPERS, checker, ROOT } from './cdp.mjs';
import { encodeState } from '../web/js/url-state.js';
import { CLASSIC_EXAMPLES } from '../web/js/examples.js';
import { accumulatorsRound } from '../web/js/whatif.js';

const check = checker('try groups');
const J = JSON.stringify;

// ---- which chains round -----------------------------------------------------------------------------------------------
const chainOf = (label) => ({ rows: [{ label }], criticalPath: { edges: [{ from: 0, to: 0 }] } });
const ACC = [{ id: 'acc2', renamed: [{ from: 'ymm0', to: ['ymm1'] }] }];
for (const m of ['vfmadd231ps', 'vfnmadd213sd', 'vfmaddsub132pd', 'vaddps', 'addsd', 'mulss', 'vdivpd', 'vsubph', 'vhaddps', 'vdpbf16ps', 'dpps']) {
  check(accumulatorsRound(chainOf(`${m} ymm0, ymm0, ymm1`), ACC), `${m}: rounds`);
}
for (const m of ['add', 'imul', 'vpaddd', 'vpmulld', 'paddq', 'vmaxps', 'vminsd', 'vandps', 'vxorpd', 'vpdpbusd', 'crc32', 'vmovaps', 'vpmaddwd']) {
  check(!accumulatorsRound(chainOf(`${m} ymm0, ymm0, ymm1`), ACC), `${m}: does not`);
}
check(!accumulatorsRound(chainOf('vaddps ymm0, ymm0, ymm1'), [{ id: 'acc', error: 'no' }]) && !accumulatorsRound(chainOf('vaddps ymm0, ymm0, ymm1'), ACC, new Map([['acc2', { error: 'no assembler' }]])), 'no accumulator variant: no note');

const chrome = findChrome();
if (!fs.existsSync(path.join(ROOT, 'web/dist/manifest.json'))) { console.log('web/dist is missing: run web/build.sh first'); process.exit(1); }
if (!chrome) { console.log('Chrome not found (use --chrome PATH): skipped'); process.exit(check.summary() ? 1 : 0); }

const srv = await serve(await copyDist());
const { browser, close } = await launch(chrome);
let page, n = 0;
const T = async (text, more = {}) => {
  await page.goto(`${srv.origin}/?nosw=1&n=${++n}#${encodeState({ mode: 'asm', text, arch: 'SKL', whatif: true, ...more })}`);
  await page.ready();
  return page.eval(`${HELPERS} await until(() => document.querySelector('#whatif .wi-body')?.dataset.state === 'done' && document.querySelector('.wi-table'), 30000);
    const t = document.querySelector('.wi-table');
    return { bodies: [...t.tBodies].map((b) => ({ head: b.querySelector('th[scope="rowgroup"]')?.textContent ?? null, first: b.rows[0].querySelector('th[scope="rowgroup"]') !== null, span: b.querySelector('th[scope="rowgroup"]')?.colSpan ?? null,
        ids: [...b.rows].map((r) => r.dataset.id).filter(Boolean), rows: [...b.querySelectorAll('th[scope="row"]')].length })), cols: t.tHead.rows[0].cells.length,
      base: t.querySelector('tr[data-id="original"]')?.innerText.replace(/\\s+/g, ' ').trim(), tp: document.querySelector('.tp .value').textContent, notes: [...document.querySelectorAll('.wi-note')].map((e) => e.textContent),
      no: [...document.querySelectorAll('.wi-no')].map((e) => [e.closest('tr').dataset.id, e.textContent, e.title, e.closest('.table-wrap').scrollWidth <= e.closest('.table-wrap').clientWidth]) };`, { timeout: 60000 });
};
const loop = (...l) => `loop:\n${l.map((x) => `  ${x}\n`).join('')}  dec rcx\n  jnz loop\n`;
const NOTE = 'accumulators can change floating-point rounding';
try {
  page = await Page.open(browser, { width: 1280, height: 720 });
  const d = await T(CLASSIC_EXAMPLES.find((e) => e.id === 'dot1').text.intel);
  check(J(d.bodies.map((b) => [b.head, b.ids])) === J([[null, ['original']], ['code', ['unroll2', 'unroll4', 'unroll8', 'acc2', 'acc3', 'acc4', 'acc8']], ['model', ['simpleFrontEnd', 'noMacroFusion', 'noMicroFusion', 'nochain']]]),
    'dot product: the original, then `code`, then `model`', J(d));
  check(d.bodies.slice(1).every((b) => b.first && b.span === d.cols) && d.base === `original ${d.tp}`, 'each heading is its row group\'s first row, over the whole table; the original with its throughput', J(d));
  check(J(d.notes) === J([NOTE]), 'a floating-point chain with accumulators: the note, once', J(d.notes));
  for (const [what, text] of [['imul', loop('imul rax, rdx')], ['vpaddd', loop('vpaddd ymm0, ymm0, ymm1')], ['vmaxps', loop('vmaxps ymm0, ymm0, ymm1')]]) {
    const r = await T(text);
    check(r.bodies[1]?.ids.includes('acc2') && r.notes.length === 0, `${what}: accumulators, no note`, J(r));
  }
  // chains whose parts do not combine to the same result: one row that says so in words, the instruction in the tooltip
  for (const [what, text, why] of [['FNV-1a', loop('xor rax, rdx', 'imul rax, rcx'), 'it mixes xor and imul'], ["Horner's scheme", loop('vfmadd213ss xmm0, xmm1, dword ptr [rdi]'), 'it is a factor of vfmadd213ss']]) {
    const r = await T(text);
    check(J(r.no) === J([['acc', 'the chain cannot be split', `the chain cannot be split: ${why}`, true]]) && !r.bodies.some((b) => b.ids.includes('acc2')) && r.notes.length === 0, `${what}: no accumulators, in words`, J(r));
  }
  const mem = await T(loop('vaddss xmm0, xmm0, dword ptr [rdi]', 'vmovss dword ptr [rdi], xmm0', 'vmovaps xmm0, xmm1', 'vaddss xmm2, xmm2, dword ptr [rsi + rcx*4]', 'vmovss dword ptr [rdx + rcx*4], xmm2'));
  check(!mem.bodies.some((b) => b.ids.includes('acc2')) && mem.notes.length === 0, 'a floating-point chain that cannot be split: no note', J(mem));
  const flat = await T('  vaddps ymm0, ymm0, ymm1\n  vaddps ymm2, ymm2, ymm1\n');
  check(J(flat.bodies.map((b) => b.head)) === J([null, 'model']) && flat.notes.length === 0, 'not a loop: no `code` group', J(flat));
  check(page.problems.length === 0, 'no console errors', page.problems.join('\n'));
} finally { await page?.close?.().catch(() => {}); await close(); await srv.stop(); }
process.exit(check.summary() ? 1 : 0);
