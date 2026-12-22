// The tags of the model settings that are not at their default (web/js/app.js settingTags, web/js/render.js
// settingButtons): alignment offset, simple front end, no micro-fusion, no macro-fusion; shown next to the headline in
// single and A–B mode, none at the defaults, a click sets the setting back (checkbox, link and count follow); with all
// four on, the headline and the verdict are whole at 1280 × 720 and on a phone.
// Headless Chrome through tests-js/cdp.mjs; skipped (exit 0) without Chrome.
//
//   node tests-js/web_setting_tags_browser.mjs [--chrome PATH]
import fs from 'node:fs';
import path from 'node:path';
import { findChrome, launch, serve, copyDist, Page, HELPERS, checker, ROOT } from './cdp.mjs';
import { encodeState } from '../web/js/url-state.js';
import { CLASSIC_EXAMPLES } from '../web/js/examples.js';

const chrome = findChrome();
const check = checker('setting tags browser');
if (!fs.existsSync(path.join(ROOT, 'web/dist/manifest.json'))) { console.log('web/dist is missing: run web/build.sh first'); process.exit(1); }
if (!chrome) { console.log('Chrome not found (use --chrome PATH): skipped'); process.exit(check.summary() ? 1 : 0); }

const J = JSON.stringify;
const ex = (id) => CLASSIC_EXAMPLES.find((e) => e.id === id).text.intel;
const single = (more = {}) => encodeState({ mode: 'asm', text: ex('dot1'), arch: 'SKL', ...more });
const ab = (more = {}) => encodeState({ mode: 'asm', text: ex('dot1'), arch: 'SKL', ab: true, bMode: 'asm', bText: ex('dot4'), ...more });
const ALL = { alignmentOffset: 43, simpleFrontEnd: true, noMicroFusion: true, noMacroFusion: true };
const SET = [['simpleFrontEnd', 'opt-sfe', 'sfe', 'simple front end'], ['noMicroFusion', 'opt-nmi', 'nmi', 'no micro-fusion'], ['noMacroFusion', 'opt-nma', 'nma', 'no macro-fusion']];
const srv = await serve(await copyDist());
const { browser, close } = await launch(chrome);
let page, n = 0;
const PRE = `${HELPERS}
  const settle = async () => { await until(() => $('results').dataset.run && !$('results').hasAttribute('aria-busy') && $('status-wrap').classList.contains('idle') && document.querySelector('table.uops'), 60000); await wait(200); };
  const rerun = async (f) => { const r = $('results').dataset.run; f(); await until(() => $('results').dataset.run !== r, 20000).catch(() => {}); await settle(); }; // (no new run: the check says so)
  const tags = () => [...document.querySelectorAll('#result-body .row.lead .set-tag')];
  const S = () => ({ tags: tags().map((b) => b.textContent), boxes: ['opt-sfe', 'opt-nmi', 'opt-nma'].map((id) => $(id).checked).join(), count: $('advanced-summary').textContent, hash: location.hash.replace(/&?[bc]=[^&]*/g, ''),
    tp: [...document.querySelectorAll('.tp .value, .ab-tp .value')].map((e) => e.textContent).join() });`;
const run = (js) => page.eval(`${PRE} ${js}`, { timeout: 120000 });
const load = async (frag) => { await page.goto(`${srv.origin}/?nosw=1&n=${++n}#${frag}`); await page.ready(); return run('await settle(); return S();'); };

try {
  page = await Page.open(browser, { width: 1280, height: 720 });
  for (const [mode, link] of [['single', single], ['A–B', ab]]) {
    const plain = await load(link());
    check(plain.tags.length === 0 && plain.count === '', `${mode}: at the defaults, no tag`, J(plain));
    for (const [id, box, key, text] of SET) {
      // on with its box: the tag, its words; off with the tag: as unticking the box
      const on = await run(`await rerun(() => $('${box}').click()); const b = tags()[0]; return { ...S(), title: b?.title, label: b?.getAttribute('aria-label'), id: b?.dataset.setting, tag: b?.tagName };`);
      check(J(on.tags) === J([`${text} ×`]) && on.id === id && on.tag === 'BUTTON' && on.label === `${text}: turn off` && / click to set it back$/.test(on.title), `${mode}, ${text}: a tag, with its title and label`, J(on));
      const off = await run(`await rerun(() => tags()[0].click()); return S();`);
      check(off.tags.length === 0 && off.boxes === 'false,false,false' && off.count === '' && !new RegExp(`[#&]${key}=`).test(off.hash) && off.tp === plain.tp, `${mode}, ${text}: a click on the tag turns it off (box, link, count, result)`, J([off, plain]));
    }
    // a link with sfe=1, the click by keyboard
    const opened = await load(link({ simpleFrontEnd: true }));
    check(/[#&]sfe=1(&|$)/.test(opened.hash) && J(opened.tags) === J(['simple front end ×']) && opened.count === ' · 1 changed', `${mode}: a link with sfe=1 shows the tag`, J(opened));
    await run(`tags()[0].focus();`);
    await page.key('Enter', { keyCode: 13, text: '\r' });
    const key = await run('await until(() => tags().length === 0, 30000).catch(() => {}); await settle(); return S();');
    check(key.tags.length === 0 && key.boxes === 'false,false,false', `${mode}: Enter on the tag turns it off`, J(key));
    // all four: in this order; one off leaves the others
    const all = await load(link(ALL));
    check(J(all.tags) === J(['offset 43 ×', 'simple front end ×', 'no micro-fusion ×', 'no macro-fusion ×']) && all.count === ' · 4 changed', `${mode}: all four`, J(all));
    const three = await run(`await rerun(() => tags()[2].click()); return S();`);
    check(J(three.tags) === J(['offset 43 ×', 'simple front end ×', 'no macro-fusion ×']) && three.count === ' · 3 changed' && three.boxes === 'true,false,true', `${mode}: one off, three stay`, J(three));
  }
  // ---- all four on: nothing of the headline cut ---------------------------------------------------------------------------
  for (const [w, h] of [[1280, 720], [390, 844]]) for (const [mode, link] of [['single', single], ['A–B', ab]]) {
    await page.size(w, h);
    await load(link(ALL));
    const s = await run(`const lead = document.querySelector('#result-body > .row.lead'), p = $('results').getBoundingClientRect(), right = p.left + $('results').clientWidth;
      const all = [...lead.querySelectorAll('.set-tag, .value, .ab-delta, .bn, .copy-all, .ab-meta, .meta')].filter((e) => e.getClientRects().length);
      return { cut: all.filter((e) => { const r = e.getBoundingClientRect(); return r.right > right + 1 || r.left < p.left - 1 || (getComputedStyle(e).overflowX !== 'visible' && e.scrollWidth > e.clientWidth + 1); }).map((e) => e.className),
        tags: tags().length, delta: document.querySelector('.ab-delta')?.innerText ?? null, page: document.documentElement.scrollWidth - innerWidth, down: document.documentElement.scrollHeight - innerHeight };`);
    check(s.tags === 4 && s.cut.length === 0 && s.page <= 0 && (w < 1200 || s.down <= 0), `${w}×${h}, ${mode}: four tags, the headline whole`, J(s));
    if (mode === 'A–B') check(/^B (better|worse) Δ [−+][\d.]+ \([−+]\d+%\) · [\d.]+× (faster|slower)$/.test(s.delta), `${w}×${h}: the verdict in full`, J(s));
  }
  check(page.problems.length === 0, 'no console errors', page.problems.join('\n'));
} finally { await page?.close?.().catch(() => {}); await close(); await srv.stop(); }
process.exit(check.summary() ? 1 : 0);
