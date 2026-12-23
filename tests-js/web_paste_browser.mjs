// End-to-end test of text pasted from Compiler Explorer (web/js/compiler-names.js) and of a paste that does not show its
// syntax (app.js, machineCode) in the built site, in headless Chrome. Run web/build.sh first. Skipped (exit 0) without
// Chrome.
//
//   node tests-js/web_paste_browser.mjs [--chrome PATH] [--shots DIR]
import fs from 'node:fs';
import path from 'node:path';
import { findChrome, launch, serve, copyDist, Page, HELPERS, checker, ROOT } from './cdp.mjs';

const args = process.argv.slice(2);
const shots = args.includes('--shots') ? args[args.indexOf('--shots') + 1] : null;
const chrome = findChrome();
if (!fs.existsSync(path.join(ROOT, 'web/dist/wuica_asm.wasm'))) { console.log('web/dist has no assembler: run web/build.sh first'); process.exit(1); }
if (!chrome) { console.log('Chrome not found (use --chrome PATH): skipped'); process.exit(0); }
const check = checker('paste browser');
const ce = JSON.parse(fs.readFileSync(path.join(ROOT, 'tests-js/fixtures/compiler-names/ce.json'), 'utf8')).texts;
const gcc = ce.find((t) => t.syntax === 'intel').text, gccAtt = ce.find((t) => t.syntax === 'att').text;

const srv = await serve(copyDist());
const { browser, close } = await launch(chrome);
try {
  const page = await Page.open(browser, { width: 1440, height: 900 });
  await page.goto(`${srv.origin}/?nosw=1#v=1&m=asm&a=ZEN3`);
  await page.ready();
  const chip = `const chip = () => { const c = $('loop-chip'); return c && !c.hidden ? c.options[c.selectedIndex].text : ''; }; const rows = () => [...document.querySelectorAll('table.uops tbody tr:not(.extra)')].length;`;
  const paste = (text) => page.eval(`${HELPERS} ${chip} await done(() => set($('code'), ${JSON.stringify(text)})); await wait(200);
    return { tp: tp(), chip: chip(), rows: rows(), msgs: msgs(), syntax: $('syntax').value, kept: $('code').value === ${JSON.stringify(text)}, stale: !!$('input-stale'), overflow: overflow(), hash: location.hash, title: $('loop-chip').title,
      options: [...$('loop-chip').options].map((o) => o.text) };`);
  const shot = async (name) => { if (shots) for (const v of ['dark', 'light']) { await page.cmd('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: v }] }); await page.eval('scrollTo(0, 0); await new Promise((r) => setTimeout(r, 200));'); await page.screenshot(path.join(shots, `${name}-${v}.png`)); } };

  const a = await paste(gcc);
  check(Number(a.tp) > 0 && a.syntax === 'intel' && a.rows > 2 && !a.msgs.length, "GCC's text with C++ names: a result, no message", JSON.stringify(a));
  check(a.kept, "the editor's text is as pasted");
  check(a.options.some((o) => o.includes('dot(float const*, float const*, unsigned long)')), 'the loops are named by their C++ functions', JSON.stringify(a.options));
  check(a.overflow <= 0, 'no sideways scrolling');
  await shot('paste-gcc');
  const b = await paste(gccAtt);
  check(Number(b.tp) > 0 && b.syntax === 'att' && b.kept && !b.msgs.length, 'the same in AT&T', JSON.stringify(b));

  // loops with C++ names in them (a table of a class, calls): the uop table shows them, and every tab opens
  for (const fn of ['look(', 'each(', 'virt(']) {
    const r = await page.eval(`${HELPERS} ${chip} const c = $('loop-chip'); const o = [...c.options].find((x) => x.text.includes(${JSON.stringify(fn)}));
      await done(() => { c.value = o.value; c.dispatchEvent(new Event('change', { bubbles: true })); }); await wait(200);
      const out = { tp: tp(), labels: [...document.querySelectorAll('table.uops tbody tr:not(.extra)')].map((x) => x.firstElementChild.textContent), msgs: msgs(), tabs: 0 };
      const tabs = () => [...document.querySelectorAll('#result-body > .view-tabs > .view-tab')];
      for (let i = 0; i < tabs().length; i++) { tabs()[i].click(); await wait(400); out.tabs += tabs()[i].getAttribute('aria-selected') === 'true'; if (errorBox()) out.error = errorBox(); }
      tabs()[0].click(); await wait(100);
      return out;`);
    check(Number(r.tp) > 0 && r.tabs === 8 && !r.error && !page.problems.length && !r.msgs.length, `${fn}: a result, every tab opens`, JSON.stringify([r, page.problems]));
    if (fn === 'each(') check(r.labels.some((l) => /^call each\(std::vector<int, std::allocator<int>>&, int\)::'lambda'\(int\)::operator\(\)\(int\) const/.test(l)), 'the call in the table has its C++ name', JSON.stringify(r.labels));
    await shot(`paste-${fn.slice(0, -1)}`);
  }

  // a mistyped line of such a text: the message at the place in the text as pasted
  const line = gcc.split('\n').findIndex((l) => /^\s+mulss/.test(l)) + 1;
  const e = await page.eval(`${HELPERS} set($('code'), ${JSON.stringify(gcc.replace(/mulss/, 'mulzz'))}); await until(() => msgs().some((m) => m.includes('mulzz'))); return msgs();`);
  check(e.some((m) => m.includes(`${line}`) && m.includes("invalid instruction mnemonic 'mulzz'")), 'a mistyped line: an error with its line', JSON.stringify(e));
  await shot('paste-error');
  const br = await page.eval(`${HELPERS} set($('code'), '.L3:\\n  addss xmm0, dword ptr [rdi\\n  add rdi, 4\\n  cmp rdi, rsi\\n  jne .L3\\n'); await until(() => msgs().some((m) => m.includes("'[' is not closed"))); return { m: msgs(), stale: !!$('input-stale') };`);
  check(br.m.length === 1 && br.m[0].includes('2:') && br.stale, 'an unclosed bracket: an error, the old result stale', JSON.stringify(br));
  await shot('paste-bracket');

  // a few lines without registers of either syntax's look, after AT&T text: read as Intel, and said
  await paste(gccAtt);
  const c = await paste('  inc rax\n  imul rbx\n  inc rcx\n');
  check(c.syntax === 'intel' && c.rows === 3 && c.msgs.length === 1 && c.msgs[0].includes('read as Intel syntax') && !c.stale && c.kept, 'Intel lines after AT&T text: read as Intel, with a note', JSON.stringify(c));
  await shot('paste-syntax');
  const again = await page.eval(`${HELPERS} const n = runId(); await wait(800); return runId() === n;`);
  check(again, 'and it is run once');
  await page.reload(); await page.ready();
  await page.waitFor(`document.querySelector('#result-body .tp .value')`, 'the result of the link');
  const l = await page.eval(`${HELPERS} return { syntax: $('syntax').value, tp: tp(), msgs: msgs() };`);
  check(l.syntax === 'intel' && l.tp === c.tp && !l.msgs.length, 'the link has the syntax that was used', JSON.stringify(l));
  // AT&T chosen by hand: an error, as before
  const d = await page.eval(`${HELPERS} set($('syntax'), 'att'); await until(() => msgs().length); await wait(300); return { syntax: $('syntax').value, msgs: msgs() };`);
  check(d.syntax === 'att' && !d.msgs.some((m) => m.includes('read as')), 'a syntax chosen by hand stays', JSON.stringify(d));
  check(page.problems.length === 0, 'no console errors', page.problems.join('\n'));
} catch (e) {
  check(false, 'the test ran to the end', e?.stack ?? String(e));
} finally {
  await close();
  await srv.stop();
}
process.exit(check.summary() ? 1 : 0);
