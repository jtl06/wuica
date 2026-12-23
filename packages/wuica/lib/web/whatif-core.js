// What-if experiments without the DOM: the whole block re-analyzed with one change each: unrolled ×2/×4/×8 (n copies of
// the body and the loop's branch once, per original iteration), N accumulators (unrolled ×N with the chain's register
// renamed in each copy: accum.js, assembled), the front end limited only by the issue width, macro- or micro-fusion
// switched; and the estimate without the loop-carried chain (the largest other limit, no analysis). One module for the
// page (whatif.js runs the experiments on its engines and renders them) and the npm package (whatIf(), the MCP tool
// what_if; its copy in packages/wuica/lib/web, web-modules.json).

import { ACCUMULATORS, accumulatorText, bestAccumulators } from './accum.js';
import { branchTargets } from './branch-label.js';

export const VARIANTS = Object.freeze(['unroll2', 'unroll4', 'unroll8', 'acc2', 'acc3', 'acc4', 'acc8', 'simpleFrontEnd', 'noMacroFusion', 'noMicroFusion', 'nochain']);
// Variants that run only when asked for (not in the default set): align, the block at each of the 64 alignment offsets
// (64 analyses: min, median, max, the best and the worst offset, the spread).
export const OPT_IN_VARIANTS = Object.freeze(['align']);
const ALL_VARIANTS = [...VARIANTS, ...OPT_IN_VARIANTS];

const UNROLL = [2, 4, 8];

// The instructions of a response as byte ranges of the code: [{row, start, end, fused}], or null if the rows do not
// make up the code (undecodable bytes).
export function instrRanges(response, hex) {
  const rows = response?.rows;
  if (!Array.isArray(rows)) return null;
  const out = [];
  let at = 0;
  rows.forEach((x, row) => {
    if (x.kind !== 'instr') return;
    const op = String(x.opcode ?? '').toLowerCase();
    out.push({ row, start: at, end: at + op.length / 2, op, fused: x.notes === 'M' });
    at += op.length / 2;
  });
  if (!out.length || out.map((i) => i.op).join('') !== String(hex ?? '').toLowerCase()) return null;
  return out;
}

// The loop unrolled n times: n copies of the body, then the loop's branch once (with the instruction it is macro-fused
// with). Registers are not renamed: the dependencies stay; what goes is the loop overhead (n − 1 branches and their
// compares) and the front end sees a longer body. {ok, hex, tail} or {ok: false, reason}.
export function unrollHex(response, hex, n) {
  if (response?.mode !== 'loop') return { ok: false, reason: 'not a loop' };
  const ins = instrRanges(response, hex);
  if (!ins) return { ok: false, reason: 'the code has bytes that are not instructions' };
  const last = ins.length - 1;
  const tailFrom = ins[last].fused && last > 0 ? ins[last - 1].start : ins[last].start;
  if (tailFrom === 0) return { ok: false, reason: 'nothing but the branch' };
  const code = String(hex).toLowerCase();
  return { ok: true, hex: code.slice(0, 2 * tailFrom).repeat(n) + code.slice(2 * tailFrom), tail: tailFrom === ins[last].start ? 1 : 2 };
}

// The machine code of a variant with its branches at the right place: the loop's branch goes to the top of the copies (the
// block's own bytes would go to the last copy: as assembly, a loop of that copy alone), an exit past the end of all copies.
// code: the variant as made (unrollHex; an accumulator variant assembled, with `measured` lengths after it: accum.js).
// Returns {hex, open?}: hex is as long as `code`, so its cycles are the ones of `code` (they do not depend on where a branch
// goes); if a short branch does not reach that far, open is the code with the long form of it, the one to show and to run.
/** @param {any} response @param {string} code @param {number} n @param {number} [measured] @returns {{hex: string, open?: string}} */
export function variantCode(response, code, n, measured = 0) {
  const { targets, instrRows, starts, size } = branchTargets(response.rows);
  const bytes = code.toLowerCase().match(/../g) ?? [];
  const lengths = measured ? bytes.splice(-measured).map((b) => parseInt(b, 16)) : [];
  const rows = instrRows.map((r) => ({ branch: targets[r], start: starts[r], length: response.rows[r].opcode.length / 2 }));
  const last = rows.length - 1;
  const tailFrom = response.rows[instrRows[last]].notes === 'M' && last > 0 ? last - 1 : last;
  const body = rows.slice(0, tailFrom), end = rows[last];
  if (!end.branch) return { hex: bytes.join('') };
  const index = new Map(rows.map((r, i) => [r.start, i]));
  const t0 = end.branch.external ? 0 : end.branch.target; // (a rotated loop: an instruction of the first copy; else the top)
  const back = (index.get(t0) ?? last) < tailFrom ? t0 : 0;
  // the code in pieces: {op: bytes, to: null or (starts of the pieces) => the offset it goes to}
  if (!body.some((r) => r.branch)) return point([{ op: bytes.slice(0, -end.length), to: null }, { op: bytes.slice(-end.length), to: () => back }]);
  const copies = Array.from({ length: n }, (_, k) => body.map((r) => ({ r, k }))).flat().concat(rows.slice(tailFrom).map((r) => ({ r, k: n - 1 })));
  const to = (b, k) => {
    if (!b || b.external) return null;
    if (b.target < 0) return () => b.target;
    if (b.target >= size) return (s) => s.at(-1) + b.target - size;
    const i = index.get(b.target); // (the loop's compare: the next copy)
    return i === undefined ? null : (s) => s[k * tailFrom + (k < n - 1 ? Math.min(i, tailFrom) : i)];
  };
  let at = 0;
  return point(copies.map(({ r, k }, j) => {
    const from = at;
    at += lengths[j] ?? r.length;
    return { op: bytes.slice(from, at), to: r === end ? (s) => s[index.get(back) ?? 0] : to(r.branch, k) };
  }));
}
// The pieces with their branches encoded: {hex, open?} (variantCode). A branch that has no long form (jrcxz, loop) stays.
function point(list) {
  const layout = (ops) => { const s = [0]; let at = 0; for (const o of ops) s.push(at += o.length); return s; };
  const isLong = (op) => /(?:e[89]|0f8.)$/.test(op.slice(0, -4).join(''));
  const fits = (op, d) => isLong(op) || (d >= -128 && d <= 127);
  const le = (d, n) => Array.from({ length: n }, (_, k) => ((d >> (8 * k)) & 255).toString(16).padStart(2, '0'));
  const put = (op, d) => (isLong(op) ? [...op.slice(0, -4), ...le(d, 4)] : [...op.slice(0, -1), ...le(d, 1)]);
  const longOf = (op) => { const c = op[op.length - 2] ?? ''; const o = c === 'eb' ? ['e9'] : c[0] === '7' ? ['0f', `8${c[1]}`] : null; return o && [...op.slice(0, -2), ...o, ...le(0, 4)]; };
  // each branch that reaches gets its displacement: {hex, far: the ones that do not}
  const encode = (ops) => {
    const s = layout(ops), far = [];
    const out = ops.map((op, j) => {
      if (!list[j].to) return op;
      const d = list[j].to(s) - s[j + 1];
      if (fits(op, d)) return put(op, d);
      far.push(j);
      return op;
    });
    return { hex: out.map((o) => o.join('')).join(''), far };
  };
  let ops = list.map((x) => x.op);
  const first = encode(ops);
  let r = first;
  while (r.far.length) {
    if (r.far.some((j) => !longOf(ops[j]))) return { hex: first.hex };
    ops = ops.map((op, j) => (r.far.includes(j) ? /** @type {string[]} */ (longOf(op)) : op));
    r = encode(ops);
  }
  return ops.length && r !== first ? { hex: first.hex, open: r.hex } : { hex: first.hex };
}

const FLAGS = [
  ['simpleFrontEnd', 'simple front end', 'detailed front end', 'a front end limited only by the issue width (uiCA -simpleFrontEnd); not always faster'],
  ['noMacroFusion', 'no macro-fusion', 'macro-fusion', 'compare and branch not fused (uiCA -noMacroFusion)'],
  ['noMicroFusion', 'no micro-fusion', 'micro-fusion', 'load and operation not fused (uiCA -noMicroFusion)'],
];

// The experiments for a response: [{id, label, title, hex, options, per}] (analyses) and, if the chain is a limit,
// {id: 'nochain', label, estimate, title} (no analysis: the largest other limit, as uiCA computes them).
// The accumulator variants have `text` (assembly, accum.js) instead of hex until it is assembled: code(assembled hex) gives
// {hex, open?} (variantCode, as the unrolled ones have); and `renamed` (the chain's registers and those of the copies); one that cannot be made has `error` (one row, 'acc').
//   options: the request's options (alignmentOffset, ..., without hex, arch, includeTrace)
export function experiments(response, hex, options) {
  const out = [];
  for (const n of UNROLL) {
    const u = unrollHex(response, hex, n);
    if (u.ok) out.push({ id: `unroll${n}`, label: `unroll ×${n}`, per: n, ...variantCode(response, /** @type {string} */ (u.hex), n), options,
      title: `${n} copies of the loop body and one branch${u.tail === 2 ? ' (with its macro-fused compare)' : ''}; registers not renamed, so the dependencies stay; per original iteration` });
  }
  if (response?.mode === 'loop' && response.criticalPath?.edges?.length) {
    for (const n of ACCUMULATORS) {
      const a = accumulatorText(response, hex, n);
      // none possible: one row with the reason; a larger N alone (no free registers left): its row with the reason
      if (!a.ok && n === ACCUMULATORS[0]) { out.push({ id: 'acc', label: 'accumulators', per: 1, error: a.reason, options, title: `N accumulators: ${a.reason}` }); break; }
      if (!a.ok) { out.push({ id: `acc${n}`, label: `${n} accumulators`, per: n, error: a.reason, options, title: `${n} accumulators: ${a.reason}` }); continue; }
      const names = a.renamed.map((x) => `${x.from} → ${x.to.join(', ')}`).join('; ');
      out.push({ id: `acc${n}`, label: `${n} accumulators`, per: n, text: a.text, code: (assembled) => variantCode(response, assembled, n, a.lengths), options, renamed: a.renamed,
        title: `unrolled ×${n} with the chain's register renamed in each copy (${names}): ${n} independent chains; per original iteration` });
    }
  }
  for (const [k, on, off, what] of FLAGS) {
    const v = !options?.[k];
    out.push({ id: k, label: v ? on : off, per: 1, hex: String(hex).toLowerCase(), options: { ...options, [k]: v }, title: v ? what : `${off} (as without uiCA -${k})` });
  }
  const lims = Array.isArray(response?.limits) ? response.limits : [];
  const dep = lims.find((l) => l.name === 'Dependencies');
  const others = lims.filter((l) => l.name !== 'Dependencies').map((l) => Number(l.tp));
  if (dep && others.length) {
    const est = Math.max(...others);
    out.push({ id: 'nochain', label: 'no chain', estimate: est, per: 1,
      title: `at best the largest other limit (${lims.filter((l) => l.name !== 'Dependencies' && Number(l.tp) === est).map((l) => l.name).join(', ')}): an estimate without the loop-carried dependencies, not a simulation` });
  }
  return out;
}

// The limits a simulation cannot beat in its steady state: port pressure and the issue width (uiCA's Ports and Issue
// limits). A variant's analysis measures its steady state over the iterations the simulation runs (fewer for an unrolled
// copy), and can come out a little under them: 8 accumulators on a dot product on SKL gave 63.75 cycles per 8 original
// iterations under its Ports limit of 64 (64.00 with minCycles 20000). The data keeps the simulated number (tp) and says
// so (approx: {limit, shown}: the limit per original iteration); the text, the Markdown and the page show such a variant
// at the limit, marked as approximate (≈; ~ in plain text): shownOutcome. Only within SAMPLING of the limit: uiCA's own results
// are under these limits too, by more (of 21,184 fixture responses, 278 under Ports, by up to 10%, and 68 under Issue,
// by up to 1.7%: its model, not sampling), and the loop-carried chain's limit is no floor at all (156, up to 86%).
const HARD_LIMITS = ['Ports', 'Issue'];
export const SAMPLING = 0.01; // relative
/** @param {any} limits @returns {{name: string, tp: number} | null} the largest of them */
export function hardLimit(limits) {
  /** @type {{name: string, tp: number} | null} */
  let best = null;
  for (const l of Array.isArray(limits) ? limits : []) {
    const tp = Number(l?.tp);
    if (HARD_LIMITS.includes(l?.name) && Number.isFinite(tp) && (!best || tp > best.tp)) best = { name: l.name, tp };
  }
  return best;
}
// a variant's cycles per original iteration (r: its analysis, with limits): {tp (simulated), approx?: {limit, shown}}
function perOriginal(r, per) {
  const tp = Number(r.tp) / per, hard = hardLimit(r.limits);
  if (!hard) return { tp };
  const floor = hard.tp / per;
  if (!(tp < floor - 0.005) || floor - tp > SAMPLING * floor) return { tp };
  return { tp, approx: { limit: hard.name, shown: floor } };
}
// What a display shows for a variant ({tp, delta, speedup, approx?}) against the base's cycles: at its limit when approx.
/** @param {any} v @param {number} baseTp @returns {{tp: number, delta: number, speedup: number | null}} */
export function shownOutcome(v, baseTp) {
  if (!v.approx) return { tp: v.tp, delta: v.delta, speedup: v.speedup };
  const tp = v.approx.shown;
  return { tp, delta: tp - baseTp, speedup: tp > 0 ? baseTp / tp : null };
}

// One result line of the page: {tp (per original iteration, simulated), delta, speedup, comparable, approx?} from a
// summary ({tp, mode, limits} or {error}).
/** @returns {any} */
export function outcome(base, exp, r) {
  if (exp.error) return { error: exp.error };
  if (exp.estimate !== undefined) {
    const tp = exp.estimate;
    return { tp, delta: tp - base.tp, speedup: tp > 0 ? base.tp / tp : Infinity, estimate: true };
  }
  if (!r) return null;
  if (r.error) return { error: r.error };
  if (r.mode && base.mode && r.mode !== base.mode) return { error: `analyzed ${r.mode === 'loop' ? 'as a loop' : 'unrolled'}: not comparable` };
  const { tp, approx } = perOriginal(r, exp.per);
  return { tp, delta: tp - base.tp, speedup: tp > 0 ? base.tp / tp : Infinity, ...(approx ? { approx } : {}) };
}

// The size of an experiment relative to the block (the time of its analysis grows about linearly).
export const weight = (exp, baseBytes) => (exp.estimate !== undefined || exp.error ? 0 : exp.hex ? (exp.hex.length / 2) / Math.max(1, baseBytes) : exp.per);

// The best number of accumulators from the base throughput and the results of the accumulator variants ({n, tp} or
// null if none has a result).
export function bestOf(baseTp, exps, results) {
  const tps = new Map([[1, Number(baseTp)]]);
  for (const x of exps) {
    if (!/^acc\d+$/.test(x.id)) continue;
    const r = results.get(x.id);
    if (r && !r.error && Number.isFinite(r.tp)) { const p = perOriginal(r, x.per); tps.set(x.per, p.approx?.shown ?? p.tp); } // (as shown)
  }
  return tps.size > 1 ? bestAccumulators(tps) : null;
}

// ---- the package's whatIf (the MCP tool what_if, the CLI's -whatif) -------------------------------------------------

// The label of a variant as experiments() gives it (for the variants it does not make).
function labelOf(id, options) {
  if (id.startsWith('unroll')) return `unroll ×${id.slice(6)}`;
  if (id.startsWith('acc')) return `${id.slice(3)} accumulators`;
  if (id === 'align') return 'alignment 0-63';
  const f = FLAGS.find(([k]) => k === id);
  return f ? (options?.[id] ? f[2] : f[1]) : 'no chain';
}

const round = (x) => Math.round(x * 100) / 100;

// What the package returns for one experiment, from the base result and the variant's (or its estimate).
export function toolOutcome(base, exp, r) {
  const row = { id: exp.id, label: exp.label };
  if (exp.renamed) row.renamed = exp.renamed;
  let tp;
  if (exp.error) return { ...row, error: exp.error };
  if (exp.estimate !== undefined) { tp = exp.estimate; row.estimate = true; }
  else if (!r || r.code !== 0) {
    const error = r?.error ?? 'not analyzed';
    // a limit or failure of the unrolled code, not of the caller's block: say so
    return { ...row, error: exp.per > 1 && exp.hex ? `the block unrolled ×${exp.per} (${exp.hex.length} hex characters) could not be analyzed: ${error}` : error };
  }
  else if (r.mode !== base.mode) return { ...row, error: `analyzed ${r.mode === 'loop' ? 'as a loop' : 'unrolled'}: not comparable` };
  else {
    const p = perOriginal(r, exp.per);
    tp = p.tp; row.bottlenecks = r.bottlenecks;
    if (p.approx) row.approx = { limit: p.approx.limit, shown: round(p.approx.shown) };
  }
  return { ...row, tp: round(tp), delta: round(tp - base.tp), speedup: tp > 0 ? round(base.tp / tp) : null };
}

// Runs the experiments with analyze(arch, {hex, options}) (one after another). request: as analyze's ({source | hex,
// syntax, loop, options}); variants: ids of VARIANTS (default: all); assemble(text) -> {code, hex} (the accumulator
// variants; Intel syntax). Resolves to {code: 0, arch, tp, mode, bottlenecks, loop?, variants: [{id, label, tp, delta,
// speedup, estimate?, bottlenecks?, renamed?, error?}], accumulators?: {best, tp}} or the base's failure.
//   accumulators: the best number of accumulators (the smallest within 1% of the fastest, 1 = as it is) among those run.
/**
 * @param {(arch: string, request: any) => Promise<any>} analyze
 * @param {string} arch
 * @param {any} request
 * @param {readonly string[] | null} [variants]
 * @param {{assemble?: ((text: string) => Promise<any>) | null}} [tools]
 */
export async function whatIf(analyze, arch, request, variants = VARIANTS, { assemble = null } = {}) {
  const unknown = (variants ?? []).filter((v) => !ALL_VARIANTS.includes(v));
  if (unknown.length) return { code: 1, error: `unknown variant(s): ${unknown.join(', ')} (known: ${ALL_VARIANTS.join(', ')})`, stderr: [] };
  const base = await analyze(arch, request);
  if (base.code !== 0) return base;
  // a base its CPU cannot run (unsupported: caveats.js cannotRun, the library's analyze): its number is no result, so no
  // variant compares with it: said once, no variants
  if (base.unsupported) {
    return { code: 0, arch: base.arch, tp: base.tp, mode: base.mode, bottlenecks: base.bottlenecks, ...(base.loop ? { loop: base.loop } : {}),
      ...(base.decodeErrors ? { decodeErrors: base.decodeErrors } : {}), ...(base.stderr?.length ? { stderr: base.stderr } : {}),
      unit: 'cycles per original iteration', unsupported: base.unsupported, variants: [] };
  }
  // the code as the rows have it (the analyzed bytes, if every byte was decoded), for the unrolled copies; the other
  // variants analyze the caller's code as given (hex in any form the library accepts, or the assembled bytes)
  const rowsHex = base.decodeErrors ? '' : base.rows.filter((x) => x.kind === 'instr').map((x) => String(x.opcode ?? '').toLowerCase()).join('');
  const code = base.hex !== undefined ? { hex: base.hex } : { hex: request.hex };
  const options = { ...(request.options ?? {}) };
  const want = new Set(variants ?? VARIANTS);
  const out = [];
  // the alignment offset the base got from the code's addresses (objdump input) holds for the variants too
  if (options.alignmentOffset === undefined && request.alignmentOffset === undefined && base.loop?.alignmentOffset !== undefined) options.alignmentOffset = base.loop.alignmentOffset;
  const exps = experiments(base, rowsHex, options);
  const accError = exps.find((x) => x.id === 'acc')?.error;
  // an analysis that says the request stops (notRun: a server's deadline for the whole request, a busy server): the
  // variants without a result are "not run: <why>"; what finished stays
  let halt = null;
  const notRun = (exp) => ({ id: exp.id, label: labelOf(exp.id, options), error: `not run: ${halt}` });
  for (const exp of exps) {
    if (!want.has(exp.id)) continue;
    if (exp.estimate !== undefined) { out.push(toolOutcome(base, exp, null)); continue; } // (no analysis: nochain)
    if (halt) { out.push(notRun(exp)); continue; }
    if (exp.text && !exp.hex) {
      const a = assemble ? await assemble(exp.text) : null;
      if (a?.notRun) { halt = a.notRun; out.push(notRun(exp)); continue; }
      if (a?.code === 0 && a.hex) Object.assign(exp, exp.code(a.hex));
      else { out.push(toolOutcome(base, { ...exp, error: a ? `the variant does not assemble: ${a.error}` : 'no assembler' }, null)); continue; }
    }
    const r = await analyze(base.arch, exp.per > 1 ? { hex: exp.hex, options: exp.options } : { ...code, options: exp.options });
    if (r?.notRun) { halt = r.notRun; out.push(notRun(exp)); continue; }
    out.push(toolOutcome(base, exp, r));
  }
  if (want.has('align')) {
    if (halt) out.push(notRun({ id: 'align' }));
    else {
      const { notRun: why, ...a } = await alignment(analyze, base, code, options);
      if (why) halt = why;
      out.push(a);
    }
  }
  for (const id of want) {
    if (!out.some((x) => x.id === id)) {
      out.push({ id, label: labelOf(id, options), error: base.mode !== 'loop' && (id.startsWith('unroll') || id.startsWith('acc')) ? 'not a loop' : id === 'nochain' || id.startsWith('acc') ? (id.startsWith('acc') && accError) || 'no loop-carried chain' : 'not applicable' });
    }
  }
  out.sort((a, b) => ALL_VARIANTS.indexOf(a.id) - ALL_VARIANTS.indexOf(b.id));
  // (the best number of accumulators only when every accumulator variant asked for has run)
  const accs = out.filter((x) => x.id.startsWith('acc') && x.tp !== undefined);
  const accsCut = out.some((x) => x.id.startsWith('acc') && /^not run: /.test(x.error ?? ''));
  const best = accs.length && !accsCut ? bestAccumulators(new Map([[1, base.tp], ...accs.map((x) => /** @type {[number, number]} */ ([Number(x.id.slice(3)), x.tp]))])) : null;
  // (the base's decode errors and warnings: they hold for the variants too; and how many variants were not run)
  const skipped = halt ? out.filter((x) => /^not run: /.test(x.error ?? '')).length : 0;
  const stderr = [...(base.stderr ?? []), ...(halt ? [{ text: `Warning: ${skipped} of ${out.length} variant(s) not run: ${halt}` }] : [])];
  return { code: 0, arch: base.arch, tp: base.tp, mode: base.mode, bottlenecks: base.bottlenecks, ...(base.loop ? { loop: base.loop } : {}),
    ...(base.decodeErrors ? { decodeErrors: base.decodeErrors } : {}), ...(stderr.length ? { stderr } : {}), ...(halt ? { notRun: halt } : {}),
    unit: 'cycles per original iteration', variants: out, ...(best ? { accumulators: { best: best.n, tp: round(best.tp) } } : {}) };
}

// The variant align: the code at each alignment offset 0-63 (64 analyses with the other options as given). tp is the
// median; alignment: {min, median, max, best, worst (the first offset with the minimum, the maximum), spread (max - min),
// offset (the base's, 0-63: the analyzer reads an offset modulo 64)}. A failed analysis at any offset: the variant's error.
/** @returns {Promise<any>} */
async function alignment(analyze, base, code, options) {
  const row = { id: 'align', label: labelOf('align') };
  const tps = [];
  for (let k = 0; k < 64; k++) {
    const r = await analyze(base.arch, { ...code, options: { ...options, alignmentOffset: k } });
    if (r.notRun) return { ...row, notRun: r.notRun, error: `not run: ${r.notRun} (${k} of the 64 offsets analyzed)` };
    if (r.code !== 0) return { ...row, error: `alignment offset ${k}: ${r.error}` };
    if (r.mode !== base.mode) return { ...row, error: `alignment offset ${k}: analyzed ${r.mode === 'loop' ? 'as a loop' : 'unrolled'}` };
    tps.push(r.tp);
  }
  const sorted = [...tps].sort((a, b) => a - b);
  const min = sorted[0], max = sorted[63], median = round((sorted[31] + sorted[32]) / 2);
  return { ...row, tp: median, delta: round(median - base.tp), speedup: median > 0 ? round(base.tp / median) : null,
    alignment: { min, median, max, best: tps.indexOf(min), worst: tps.indexOf(max), spread: round(max - min), offset: ((Number(options.alignmentOffset ?? 0) % 64) + 64) % 64 } };
}

// ---- per element and as text (the CLI's -whatif, the REST API's text/plain) ------------------------------------------------

// A what-if result with cycles per element (`per` elements per original iteration): elementsPerIteration and perElement on
// it, perElement on each variant with a tp. Unchanged without `per` or for a failure.
export function whatIfPerElement(x, per) {
  if (!per || x.code) return x;
  return { ...x, elementsPerIteration: per, perElement: x.tp / per, variants: x.variants.map((v) => (v.tp !== undefined ? { ...v, perElement: v.tp / per } : v)) };
}

const fmt2 = (x) => Number(x).toFixed(2);
// cycles per element: 3 significant digits under 0.1 (0.0625, 0.0313), else two decimals
const fmtEl = (x) => (x !== 0 && Math.abs(x) < 0.1 ? Number(x).toPrecision(3) : fmt2(x));
const VARIANT_W = 18;

// The what-if table as text (per element with elementsPerIteration); a failure as one line.
export function whatIfText(x) {
  if (x.code) return `What if (${x.arch ?? ''}): ${x.error}\n`;
  if (x.unsupported) {
    return [`What if (${x.arch}): not a result: ${x.unsupported} (the base ${fmt2(x.tp)} leaves out what ${x.arch} cannot run): no variants`,
      ...(x.stderr ?? []).map((l) => `  warning: ${String(l.text).replace(/^Warning: /, '')}`)].join('\n') + '\n';
  }
  const per = x.elementsPerIteration;
  const f = per ? (v) => fmtEl(v / per) : fmt2;
  const rows = x.variants.map((v) => { if (v.error) return `  ${v.label.padEnd(VARIANT_W)} ${'-'.padStart(8)}  ${v.error}`;
    const s = shownOutcome(v, x.tp);
    return `  ${v.label.padEnd(VARIANT_W)} ${`${v.estimate ? '>=' : v.approx ? '~' : ''}${f(s.tp)}`.padStart(8)} ${`${s.delta > 0 ? '+' : ''}${f(s.delta)}`.padStart(8)} ${`${fmt2(s.speedup ?? 0)}x`.padStart(7)}${v.approx ? `  at its ${v.approx.limit} limit (simulated ${per ? Number(v.tp / per).toPrecision(3) : fmt2(v.tp)})` : ''}`; });
  return [per ? `What if (${x.arch}), cycles per element (${per} per original iteration; base ${fmtEl(x.tp / per)}):` : `What if (${x.arch}), cycles per original iteration (base ${fmt2(x.tp)}):`,
    `  ${'variant'.padEnd(VARIANT_W)} ${'cycles'.padStart(8)} ${'delta'.padStart(8)} ${'speedup'.padStart(7)}`, ...rows,
    ...(x.accumulators ? [`  best number of accumulators: ${x.accumulators.best}${x.accumulators.best === 1 ? ' (as it is)' : ''}`] : []),
    ...x.variants.filter((v) => v.alignment).map((v) => { const a = v.alignment; return `  alignment over 64 offsets: min ${f(a.min)} (offset ${a.best}), median ${f(a.median)}, max ${f(a.max)} (offset ${a.worst}), spread ${f(a.spread)}; this block at offset ${a.offset}`; }),
    ...(x.stderr ?? []).map((l) => `  warning: ${String(l.text).replace(/^Warning: /, '')}`)].join('\n') + '\n';
}

// The what-if of a request as the interfaces take it (the library's whatIf method, the MCP tool what_if, the REST API's
// POST /api/what-if/<arch>): w has analyze(arch, request) and assemble(text, syntax); request is analyze's ({source | hex,
// syntax, loop, func, options}) with `variants` (ids of VARIANTS, default all) and `per` (elements per original
// iteration: also cycles per element). Resolves to whatIf's result (whatIfPerElement with `per`) or a failure.
/** @param {any} w @param {string} arch @param {any} [request] @returns {Promise<any>} */
export async function whatIfRequest(w, arch, request = {}) {
  const bad = (error) => ({ code: 1, error, stderr: [{ text: error }] });
  if (request === null || typeof request !== 'object' || Array.isArray(request)) return bad('the request must be an object');
  const { variants, per, ...rest } = request;
  if (variants !== undefined && !Array.isArray(variants)) return bad('`variants` must be an array of variant ids');
  if (per !== undefined && !(typeof per === 'number' && Number.isFinite(per) && per > 0)) return bad('`per` must be a positive number (elements per iteration)');
  const x = await whatIf((a, r) => w.analyze(a, r), arch, rest, variants ?? VARIANTS, { assemble: (text) => w.assemble(text, 'intel') });
  return whatIfPerElement(x, per);
}
