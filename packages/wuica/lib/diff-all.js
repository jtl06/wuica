// `wuica diff A B -loop all`: every function with a loop, by name, one row each (the loop -func NAME picks), and the
// check of -max-slowdown. The two sides of a function are compared for the same work: where the loops' steps say that
// one iteration of B does N times the work of A's (web/steps.js), B's cycles are divided by N; where the steps differ
// and do not say by how much, the row is marked and not judged.

import { diffResult, functionKey, stepFields } from './web/block-diff.js';
import { compareSteps, ratioText } from './web/steps.js';
import { verdict } from './web/ab-diff.js';
import { table, text as mdText } from './web/markdown.js';
import { listLoops } from './index.js';

// B against A for the same work: {steps, workRatio (where they differ), sameWork: {a, b, delta, percent, speedup, verdict}
// (b: B's cycles divided by the ratio)}, or null where the steps do not say it
export function sameWork(ra, rb) {
  const work = compareSteps(ra, rb, { infer: true });
  if (work.known === null) return null;
  if (work.known === 'same') return { sameWork: judged(ra.tp, rb.tp) };
  return { ...stepFields(work), sameWork: judged(ra.tp, rb.tp / work.ratio) };
}
const r2 = (v) => Math.round(v * 100) / 100;
function judged(a, b) {
  const v = verdict(a, b), d = v === 'same' ? 0 : b - a;
  return { a, b, delta: r2(d), percent: a > 0 ? r2((100 * d) / a) : null, speedup: b > 0 ? r2(a / b) : null, verdict: v };
}

// The functions of a side with a loop: Map key -> {name, request, loops: how many}, and has(key): the text has the
// function, with a loop or not. An object file's text (or objdump's): each function's part of it alone, as -func gives it.
function functionsOf({ source, syntax }) {
  const out = new Map();
  const lines = source.split(/\r?\n/);
  const heads = lines.flatMap((l, k) => { const m = /^[0-9a-f]+ <(.+)>:\s*$/.exec(l); return m ? [{ name: m[1], at: k }] : []; });
  const put = (name, request, loops) => {
    let key = String(name ?? '').replace(/^_/, '');
    for (let n = 2; out.has(key); n++) key = `${String(name).replace(/^_/, '')}#${n}`; // (a name twice in objdump's text)
    out.set(key, { name, request, loops });
  };
  if (heads.length) {
    const intro = lines.slice(0, heads[0].at).filter((l) => /file format/.test(l)).slice(0, 1);
    heads.forEach(({ name, at }, k) => {
      const part = [...intro, '', 'Disassembly of section .text:', '', ...lines.slice(at, heads[k + 1]?.at ?? lines.length).filter((l) => !/^Disassembly of section/.test(l))].join('\n');
      const ls = listLoops(part);
      if (Array.isArray(ls) && ls.length) put(name, { source: part, syntax, func: name }, ls.length);
    });
    const names = new Set(heads.map((h) => h.name.replace(/^_/, '')));
    return { functions: out, has: (key) => names.has(key) };
  }
  const ls = listLoops(source);
  if (!Array.isArray(ls)) return { error: ls.error };
  const names = [...new Set(ls.map((l) => l.function ?? null))];
  for (const name of names) {
    const mine = ls.filter((l) => (l.function ?? null) === name);
    if (name !== null) put(name, { source, syntax, func: name }, mine.length);
    else put(null, { source, syntax, ...(names.length > 1 ? { loop: mine[0].index } : {}) }, mine.length); // (loops outside any function)
  }
  return { functions: out, has: (key) => [key, `_${key}`].some((f) => Array.isArray(listLoops(source, { func: f }))) };
}

// (the same code at another address: a change of the number is the alignment's)
const offsetOf = (r) => r.loop?.alignmentOffset ?? 0;
const RANK = { changed: 0, unclear: 1, failed: 2, 'not comparable': 3, same: 4, 'only in A': 5, 'only in B': 6 };

// sides: [{source, syntax}, {source, syntax}] -> {code, arch, functions: [...]} or {code, error}. A row: {function,
// status, a, b (as diffResult's sides; the side a function is missing from: none), delta, speedup, verdict (per
// iteration), steps, workRatio, sameWork, noLoop: 'A' | 'B' (the function is there, without a loop), loops: {a, b},
// error}. code: the largest of the failures' codes.
export async function diffAll(w, arch, sides, options) {
  const [A, B] = sides.map(functionsOf);
  for (const [k, x] of [A, B].entries()) if (x.error) return { code: 1, error: `${'AB'[k]}: ${x.error}` };
  if (!A.functions.size && !B.functions.size) return { code: 1, error: 'no loops in A or B' };
  const runs = [];
  for (const s of [A, B]) {
    const list = [...s.functions.values()];
    const rs = await w.analyzeMany(arch, list.map((f) => ({ ...f.request, options })));
    runs.push(new Map([...s.functions.keys()].map((k, j) => [k, rs[j]])));
  }
  const rows = [];
  for (const key of new Set([...A.functions.keys(), ...B.functions.keys()])) {
    const fa = A.functions.get(key), fb = B.functions.get(key);
    const ra = runs[0].get(key), rb = runs[1].get(key);
    const row = { function: (fa ?? fb).name, status: '', ...(fa && fb && fa.name !== fb.name ? { functionB: fb.name } : {}), loops: { a: fa?.loops ?? 0, b: fb?.loops ?? 0 } };
    const failed = [['A', ra], ['B', rb]].filter(([, r]) => r?.code);
    if (failed.length) { rows.push({ ...row, status: 'failed', code: Math.max(...failed.map(([, r]) => r.code)), error: failed.map(([k, r]) => `${k}: ${r.error}`).join('\n') }); continue; }
    if (!ra || !rb) {
      const only = ra ? 'A' : 'B', missing = ra ? B : A, r = ra ?? rb;
      const { a } = diffResult(r, r);
      rows.push({ ...row, status: `only in ${only}`, ...(only === 'A' ? { a } : { b: a }), ...(missing.has(key) ? { noLoop: only === 'A' ? 'B' : 'A' } : {}) });
      continue;
    }
    const d = diffResult(ra, rb);
    if (d.code || d.verdict === 'not comparable') {
      const why = [['A', ra], ['B', rb]].filter(([, r]) => r.unsupported).map(([k, r]) => `${k} ${r.unsupported}`).join(', ');
      rows.push({ ...row, status: 'not comparable', ...(d.code ? {} : { a: d.a, b: d.b, verdict: d.verdict }), error: d.error ?? `not comparable: ${why}` });
      continue;
    }
    const same = sameWork(ra, rb);
    rows.push({ ...row, status: !same ? 'unclear' : same.sameWork.verdict === 'same' ? 'same' : 'changed', a: d.a, b: d.b, delta: d.delta, speedup: d.speedup, verdict: d.verdict,
      ...(same ?? {}), ...(ra.hex && ra.hex === rb.hex && offsetOf(ra) !== offsetOf(rb) ? { alignment: { a: offsetOf(ra), b: offsetOf(rb) } } : {}) });
  }
  // changed first, the largest slowdown on top; else as in the text
  rows.sort((x, y) => RANK[x.status] - RANK[y.status] || (x.status === 'changed' ? y.sameWork.percent - x.sameWork.percent : 0));
  return { code: Math.max(0, ...rows.map((x) => x.code ?? 0)), arch: w.resolveArch(arch), functions: rows };
}

const f2 = (v) => (typeof v === 'number' ? v.toFixed(2) : '-');
const sg = (v, digits) => `${v > 0 ? '+' : ''}${v.toFixed(digits)}`;
const bottleneck = (x) => (x.bottlenecks.length ? x.bottlenecks.join(', ') : 'unknown');
// [function, A, B, delta, %, bottleneck, notes] of a row
function cellsOf(x) {
  const s = x.sameWork;
  const change = x.status === 'unclear' ? ['?', '?'] : !s ? ['', ''] : s.verdict === 'same' ? ['0', ''] : [sg(s.delta, 2), `${sg(s.percent, 1)}%`];
  const bn = !x.a || !x.b ? (x.a ?? x.b ? bottleneck(x.a ?? x.b) : '') : bottleneck(x.a) === bottleneck(x.b) ? bottleneck(x.a) : `${bottleneck(x.a)} -> ${bottleneck(x.b)}`;
  const more = Math.max(x.loops.a, x.loops.b) - 1;
  const notes = [
    x.functionB && functionKey(x.functionB) !== functionKey(x.function) ? `B: ${x.functionB}` : null,
    x.workRatio ? `B does ${ratioText(x.workRatio)} the work per iteration` : null,
    x.status === 'unclear' ? 'the work per iteration may differ' : null,
    x.alignment && x.status === 'changed' ? `the same code, aligned at ${x.alignment.a} and ${x.alignment.b}` : null,
    x.status.startsWith('only') ? (x.noLoop ? `no loop in ${x.noLoop}` : x.status) : null,
    x.error ? x.error.split('\n')[0] : null,
    more > 0 ? `${more} other loop${more === 1 ? '' : 's'} not compared` : null,
  ].filter(Boolean).join('; ');
  return [x.function ?? '(no function)', f2(x.a?.tp), f2(x.b?.tp), ...change, bn, notes];
}
const HEAD = ['function', 'A', 'B', 'delta', '%', 'bottleneck', 'notes'];
const legend = (r) => [
  'A, B: cycles per iteration of one loop per function (the one -func NAME picks). delta: B - A for the same work.',
  r.functions.some((x) => x.workRatio) ? 'Where one iteration of B does ×N the work of A\'s, B is divided by N.' : null,
  r.functions.some((x) => x.status === 'unclear') ? '?: the loops\' steps differ and do not say by how much: wuica diff -func NAME -per A,B compares them.' : null,
].filter(Boolean);

export function diffAllText(r) {
  const cells = [HEAD, ...r.functions.map(cellsOf)];
  const width = HEAD.map((_, k) => Math.max(...cells.map((c) => c[k].length)));
  const line = (c) => c.map((v, k) => (k >= 1 && k <= 4 ? v.padStart(width[k]) : v.padEnd(width[k]))).join('  ').trimEnd();
  return `${r.arch}:\n${cells.map(line).join('\n')}\n\n${legend(r).join('\n')}\n`;
}

export function diffAllMarkdown(r, { archTitle = r.arch } = {}) {
  return `**A–B on ${mdText(archTitle)}**\n\n${table(HEAD, r.functions.map((x) => cellsOf(x).map((v) => mdText(v).replace(' -> ', ' → '))), ['l', 'r', 'r', 'r', 'r', 'l', 'l'])}\n\n${legend(r).map(mdText).join(' ')}\n`;
}

// ---- -max-slowdown P ----------------------------------------------------------------------------------------------------
// {percent, exceeded, slower: [{function, percent}], notJudged: [function]}. One pair: per element with -per, else for
// the same work where the steps say it (workRatio, change: in percent), else per iteration.
const check = (percent, slower, notJudged) => ({ percent, exceeded: slower.length > 0, slower, notJudged });
const over = (percent, j) => j.verdict === 'worse' && j.percent !== null && j.percent > percent + 1e-9;

export function checkAll(r, percent) {
  return check(percent, r.functions.filter((x) => x.status === 'changed' && over(percent, x.sameWork)).map((x) => ({ function: x.function, percent: x.sameWork.percent })),
    r.functions.filter((x) => x.status !== 'changed' && x.status !== 'same').map((x) => x.function));
}
export function checkPair({ a, b, per, result }, percent) {
  const name = b.loop?.function ?? null;
  if (result.verdict === 'not comparable') return check(percent, [], [name]);
  const same = per ? null : sameWork(a, b);
  const j = per ? judged(a.tp / per[0], b.tp / per[1]) : same?.sameWork ?? judged(a.tp, b.tp);
  return { ...check(percent, over(percent, j) ? [{ function: name, percent: j.percent }] : [], []), ...(same?.workRatio ? { steps: same.steps, workRatio: same.workRatio, change: j.percent } : {}) };
}
