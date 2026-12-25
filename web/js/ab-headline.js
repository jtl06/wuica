// The headline of an A–B result, two lines: A → B and the verdict; the sides' cpus, the bottlenecks and what the model
// does not cover. Under them, where B does another amount of work per iteration, what the loops' indexes say.

import { h, nearestLimit, copyAllButton, invalidText, settingButtons } from './render.js';
import { two, percent, sign2, plural, unitOf, ok, lead, sep, tag } from './ab-format.js';
import { caveats, noDataText, NO_DATA_TITLE } from './caveats.js';
import { ratioText, stepText } from './steps.js';

/** the comparison in one line of text (the page's status) */
export function summary(view) {
  const t = view.cmp.tp;
  if (!t) return 'compared: one side has no result';
  return `A ${two(t.a)} · B ${two(t.b)} ${view.cmp.perElement ? 'cycles per element' : 'cycles per iteration'}${t.verdict === 'same' ? ' (the same)' : ` (Δ ${sign2(t.delta)}, ${percent(t.pct)})`}`;
}

/**
 * The headline of a view (ab-run.js). api: the page's (ab.js); work: the counts (ab-work.js): a side whose code changed since
 * its count was set is marked, and the steps line offers counts.
 */
export function headline(view, { api, work }) {
  const { a, b, cmp } = view;
  // the sides whose code their CPU cannot run, with their tags: no verdict, but why
  const bad = [['A', a], ['B', b]].filter(([, s]) => ok(s?.response) && s.invalid);
  const line = throughputs(view, work.flagged('a') || work.flagged('b'));
  if (cmp.tp) line.append(bad.length ? notComparable(bad) : verdict(view));
  line.append(copyAllButton());
  return lead('throughput', line, metaLine(view, bad, api), cmp.tp ? spoken(view, bad) : null, stepsLine(view.work, work));
}

/** "A 1.00 → B 0.50 cycles/iteration"; flag: a count may not be right any more */
function throughputs(view, flag) {
  const { a, b, cmp } = view;
  const per = cmp.perElement;
  const value = (s, work) => {
    if (!ok(s?.response)) return h('span', { class: 'value ab-none', text: '–' });
    const raw = Number(s.response.tp);
    const title = s.invalid ? `not a result: ${s.invalid.title} (${two(raw)} cycles/iteration as computed)` : per ? `${two(raw)} cycles/iteration ÷ ${work}` : null;
    return h('span', { class: `value${s.invalid ? ' invalid' : ''}`, title, text: two(raw / work) });
  };
  const unitTitle = flag ? 'a side\'s code changed since its elements per iteration were set' : per ? `cycles/element (A: ${cmp.workA}, B: ${cmp.workB} elements per iteration)` : unitOf(view);
  return h('div', { class: 'ab-tp' },
    tag('A'), value(a, cmp.workA),
    h('span', { class: 'ab-arrow', 'aria-hidden': 'true', text: '→' }),
    tag('B'), value(b, cmp.workB),
    h('span', { class: `unit${flag ? ' caveat' : ''}`, title: unitTitle, text: `${unitOf(view)}${flag ? '?' : ''}` }));
}

/** in place of the verdict: why there is none. bad: [[tag, side]] */
function notComparable(bad) {
  return h('span', { class: 'ab-delta ab-invalid caveat', 'data-verdict': 'invalid', title: bad.map(([k, s]) => `${k}: ${s.invalid.title}`).join('\n') },
    `not comparable: ${bad.map(([k, s]) => `${k} ${s.invalid.reason} on ${s.archKey}`).join(', ')}`);
}

/** "B better Δ −0.50 (−50%) · 2.00× faster"; "steps differ ×4" in place of the word when B does other work per iteration */
function verdict(view) {
  const t = view.cmp.tp, same = t.verdict === 'same';
  const word = t.verdict === 'better' ? 'B better' : t.verdict === 'worse' ? 'B worse' : 'no change';
  const speed = t.speedup >= 1 ? `${t.speedup.toFixed(2)}× faster` : `${(1 / t.speedup).toFixed(2)}× slower`;
  if (view.work) {
    const ratio = ratioText(view.work.ratio);
    return h('span', { class: 'ab-delta ab-steps', 'data-verdict': t.verdict, title: `one iteration of B does ${ratio} the work of A's; per iteration: ${word}${same ? '' : `, ${speed}`}` },
      h('span', { class: 'ab-verdict', text: `steps differ ${ratio}` }), ` Δ ${sign2(t.delta)}${same ? '' : ` (${percent(t.pct)})`}`);
  }
  return h('span', { class: `ab-delta ab-${t.verdict}`, 'data-verdict': t.verdict },
    h('span', { class: 'ab-verdict', text: word }),
    same ? null : ` Δ ${sign2(t.delta)} (${percent(t.pct)}) · ${speed}`);
}

/** the verdict in one line, for screen readers and for copying */
function spoken(view, bad) {
  const t = view.cmp.tp;
  const change = bad.length ? 'not comparable' : `Δ = ${t.verdict === 'same' ? '0' : `${sign2(t.delta)} (${percent(t.pct)})`}`;
  return h('p', { class: 'ab-sr', text: `A: ${two(t.a)} cycles, B: ${two(t.b)} cycles${view.cmp.perElement ? ' per element' : ''}, ${change}${view.work ? `, steps differ ${ratioText(view.work.ratio)}` : ''}` });
}

/** the second line: tags (other loops, settings not at their default), the sides, the bottlenecks, the blind spots */
function metaLine(view, bad, api) {
  const { a, b, cmp } = view;
  const odd = otherLoops(view);
  const set = settingButtons(api.settingTags?.()); // (the settings not at their default: both sides run with them)
  // (the tags start the second line: the first keeps its room for the verdict)
  const tags = [odd ? h('span', { class: 'ab-odd caveat', title: odd, text: 'other loops' }) : null, ...set].filter(Boolean).flatMap((t) => [t, ' ']);
  const meta = h('div', { class: `meta ab-meta${set.length > 1 ? ' ab-tags' : ''}` }, ...tags, sideMeta('A', a), sep(), sideMeta('B', b),
    cmp.okA && cmp.okB && !bad.length ? [sep(), bottlenecks(view), notModelled(view, api)] : null);
  meta.title = meta.textContent; // (one line on wider screens, cut with …: the whole of it here)
  return meta;
}

/**
 * Why the sides may not be what is meant, when A and B analyze other loops of the same text (A → B of a file, then another
 * loop picked on one side, or B's picked by default); else null. (Other code of other sizes is ordinary A–B: not said.)
 */
function otherLoops({ a, b }) {
  if (!ok(a?.response) || !ok(b?.response) || a.text !== b.text || a.loop === b.loop) return null;
  const label = (s) => String(s.loop ?? 'all of it').replace(/^loop /, '');
  return `A and B are the same text but analyze other loops: A ${label(a)}, B ${label(b)} (each side's loop menu picks one)`;
}

const ms = (s) => `${s.elapsedMs < 10 ? s.elapsedMs.toFixed(1) : Math.round(s.elapsedMs)} ms`;

/** the cpu and loop/unrolled of a side, or what went wrong; the rest in the tooltip */
function sideMeta(t, s) {
  if (!s) return [tag(t), ' no input'];
  const r = s.response;
  if (!ok(r)) {
    const msg = r?.trapped ? `analyzer crashed${r.detail ? ' (' + r.detail + ')' : ''}; restarted` : `analysis failed: ${r?.error ?? 'unexpected response'}`;
    return h('span', { class: 'caveat ab-side-error', role: 'alert' }, tag(t), ` ${msg}`);
  }
  const instrs = r.rows.filter((x) => x.kind === 'instr').length;
  const title = [s.archTitle, plural(instrs, 'instruction'), plural(s.byteCount, 'byte'), r.mock ? 'mock data' : ms(s)].join(' · ');
  return h('span', { class: 'ab-side', title }, tag(t), ` ${s.archKey} `, h('span', { class: 'tag', text: r.mode === 'loop' ? 'loop' : 'unrolled' }),
    r.mock ? h('span', { class: 'mock-tag', text: ' mock' }) : null,
    s.invalid ? h('span', { class: 'caveat', title: s.invalid.title, text: ` not a result: ${invalidText(s.invalid)}` }) : null,
    s.noData ? h('span', { class: 'hint', title: NO_DATA_TITLE, text: ` ${noDataText(s.noData)}` }) : null);
}

/** "bottleneck A Ports → B Dependencies": those that went and those that came are marked; the same ones are said once */
function bottlenecks(view) {
  const { a, b, cmp } = view;
  const bn = cmp.bottlenecks;
  const line = (title, ...content) => h('span', { class: 'ab-bn', title }, h('span', { class: 'k', text: bn.a.length > 1 || bn.b.length > 1 ? 'bottlenecks' : 'bottleneck' }), ' ', ...content);
  const both = () => h('span', { class: 'hint', text: ' (both)' });
  // none named: "≈" the nearest limit of that side (per element when counted so), as single mode says it; the words in the
  // tooltip
  const nearA = nearestLimit(a?.response, cmp.workA), nearB = nearestLimit(b?.response, cmp.workB);
  const unknown = (near) => h('span', { class: 'hint', title: near ? `no single limit explains the throughput; ≈ the nearest limit: ${near}` : 'no single limit explains the throughput', text: near ? `≈ ${near}` : 'unknown' });
  if (!bn.a.length && !bn.b.length && nearA === nearB) return line(null, unknown(nearA), both());
  if (bn.same && bn.a.length) return line(null, h('span', { class: 'bn', text: bn.a.join(', ') }), both());
  const list = (names, others, mark, near) => (names.length ? names.flatMap((n, i) => [i ? ', ' : '', h('span', { class: others.includes(n) ? 'bn' : `bn ${mark}`, text: n })]) : unknown(near));
  const change = [bn.gone.length ? `no longer: ${bn.gone.join(', ')}` : '', bn.new.length ? `new: ${bn.new.join(', ')}` : ''].filter(Boolean).join(' · ');
  return line(change || null,
    tag('A'), ' ', list(bn.a, bn.b, 'ab-gone', nearA),
    h('span', { class: 'ab-arrow', 'aria-hidden': 'true', text: ' → ' }),
    tag('B'), ' ', list(bn.b, bn.a, 'ab-new', nearB));
}

/** the model's known blind spots the blocks meet (caveats.js), each once, tagged with the side when only one has it */
function notModelled(view, api) {
  const seen = new Map(); // a caveat's id -> {c: the caveat, sides: the tags of the sides that have it}
  for (const [t, s] of [['A', view.a], ['B', view.b]]) {
    if (!ok(s?.response)) continue;
    for (const c of caveats(s.response, api.config?.(s.archKey) ?? null)) {
      const x = seen.get(c.id) ?? seen.set(c.id, { c, sides: [] }).get(c.id);
      x.sides.push(t);
    }
  }
  if (!seen.size) return null;
  return h('span', { class: 'cv-line ab-cv' }, sep(), h('span', { class: 'k', text: 'not modelled' }), ' ',
    [...seen.values()].flatMap(({ c, sides }, k) => [k ? ' · ' : '', h('span', { class: 'cv', 'data-cv': c.id, title: c.title, text: c.text }),
      sides.length === 1 ? [' ', tag(sides[0])] : null]));
}

/** "A rax += 4 B rax += 64 · compare per element: elems 1 and 16" (a click fills the two boxes); steps: view.work */
function stepsLine(steps, work) {
  if (!steps) return null;
  const { per } = steps;
  const use = per ? h('button', { type: 'button', class: 'plain ab-use', title: `count ${per[0]} elements per iteration of A and ${per[1]} of B`, text: `elems ${per[0]} and ${per[1]}` }) : null;
  use?.addEventListener('click', (e) => { work.setCounts({ aWork: per[0], bWork: per[1] }); if (e.detail === 0) work.focusA(); });
  return h('div', { class: 'meta ab-hint' }, tag('A'), ` ${stepText(steps.a)} `, tag('B'), ` ${stepText(steps.b)}`, use ? [sep(), 'compare per element: ', use] : null);
}

/**
 * Wide screens (ab.css, from 1200 px): the table per CPU and the headline side by side, only while the headline fits beside
 * it (nothing of its two lines cut); else the headline under the table, as on narrow screens.
 */
export function watchHeadlineFit(resultBody) {
  if (!resultBody || typeof ResizeObserver !== 'function') return;
  let frame = 0;
  const cut = (e) => e.scrollWidth > e.clientWidth + 1;
  const fitBeside = () => {
    frame = 0;
    resultBody.classList.add('ab-beside');
    const line = resultBody.querySelector(':scope > .row.lead .ab-tp');
    line?.classList.remove('ab-wrap');
    if ([...resultBody.querySelectorAll(':scope > .row.lead .ab-meta, :scope > .row.lead .unit'), line].some((e) => e && cut(e))) resultBody.classList.remove('ab-beside');
    // (the unit gave way first; a verdict that still does not fit goes on a line of its own, never cut)
    if (line && cut(line)) line.classList.add('ab-wrap');
  };
  const later = () => { if (!frame) frame = requestAnimationFrame(fitBeside); };
  new ResizeObserver(later).observe(resultBody);
  new MutationObserver(later).observe(resultBody, { childList: true, subtree: true, characterData: true });
}
