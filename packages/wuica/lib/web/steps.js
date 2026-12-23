// What a loop advances per iteration, from a response's instructions (no analysis, no DOM), and what that says about two
// loops: B does N times the work of A per iteration (an unrolled or vectorized version), so their cycles per iteration do
// not compare. Used by the command line (`step:`), block-diff.js (wuica diff, the library, MCP, REST), the page's A–B
// (ab.js) and its offer beside `elems`. A hint only: no number and no verdict depends on it, except where a caller asks
// for the same work (diff-all.js).

import { family } from './accum.js';
import { untrackedWrites } from './caveats.js';

// the most elements per iteration the page takes (url-state.js LIMITS.aWork)
export const MAX_ELEMENTS = 65536;

const IMM = /^-?(?:0x[0-9a-f]+|\d+)$/;
// an immediate as the instruction adds it: "0xffffffffffffff80" is −128
const imm = (s, bits) => { const neg = s.startsWith('-'); const v = Number(BigInt.asIntN(bits, BigInt(neg ? s.slice(1) : s))); return neg ? -v : v; };

// The registers a loop advances by a constant and uses in an address or a compare, in the order of their steps:
// [{base (rax), register (as written), step, scales: [of the addresses it is in; [] for a counter only compared], unit}].
// Not a register that is also written otherwise. [] for a block without a branch at its end.
export function loopSteps(r) {
  if (r?.mode !== 'loop') return [];
  const rows = Array.isArray(r.rows) ? r.rows : [];
  const step = new Map(), used = new Set(), unit = new Map(), scales = new Map(), name = new Map();
  const base = (reg) => { const f = family(reg); return f?.kind === 'gpr' ? f.base : null; };
  for (const x of rows) {
    if (x?.kind !== 'instr') continue;
    const t = String(x.label).trim().toLowerCase().replace(/\s+/g, ' ');
    const [mn, rest = ''] = t.split(/ (.*)/);
    if (/^(?:nop|data16|cs)$/.test(mn)) continue; // (padding: nop word ptr [rax+rax*1])
    const ops = rest.split(',').map((s) => s.trim());
    const f = family(ops[0]), reg = f?.kind === 'gpr' && f.size <= 1 ? f.base : null;
    const advance = (v) => { step.set(reg, (step.get(reg) ?? 0) + v); if (!name.has(reg)) name.set(reg, ops[0]); };
    // lea rdx, [rdx+0x20]: a step, not an address
    const self = reg && mn === 'lea' ? /^(?:\w+ )?(?:ptr )?\[(\w+)([+-])(0x[0-9a-f]+|\d+)\]$/.exec(ops[1] ?? '') : null;
    if (self && self[1] === ops[0]) { advance(imm(self[3], 64) * (self[2] === '-' ? -1 : 1)); continue; }
    for (const m of t.matchAll(/\[([^\]]*)\]/g)) {
      const regs = m[1].split(/[+-]/).map((p) => p.trim()).filter((p) => /^[a-z]\w*(?:\*\d)?$/.test(p) && !/^0x/.test(p));
      regs.forEach((p, k) => {
        const [n, scale] = p.split('*');
        const b = base(n);
        if (!b) return;
        used.add(b);
        (scales.get(b) ?? scales.set(b, new Set()).get(b)).add(Number(scale ?? 1));
        if (unit.has(b)) return;
        // the first register without a scale is the base (bytes); a scaled one is an index (elements of that size)
        if (scale && scale !== '1') unit.set(b, `index; ×${scale} bytes in [${m[1]}]`);
        else unit.set(b, k === 0 && !scale ? `bytes; the base of [${m[1]}]` : `bytes; the index of [${m[1]}]`);
      });
    }
    if (mn === 'cmp' || mn === 'test') for (const op of ops) { const b = base(op); if (b) used.add(b); }
    if (!reg) continue;
    const bits = f?.kind === 'gpr' && f.size === 1 ? 32 : 64;
    if ((mn === 'add' || mn === 'sub') && IMM.test(ops[1] ?? '')) advance((mn === 'sub' ? -1 : 1) * imm(ops[1], bits));
    else if ((mn === 'inc' || mn === 'dec') && ops.length === 1) advance(mn === 'dec' ? -1 : 1);
  }
  const otherwise = untrackedWrites(rows, { lea: true });
  return [...step].filter(([b, s]) => s !== 0 && !otherwise.has(b) && used.has(b))
    .map(([b, s]) => ({ base: b, register: name.get(b), step: s, scales: [...(scales.get(b) ?? [])], unit: unit.get(b) ?? 'register step' }));
}

// "rcx += 8"
export const stepText = (s) => `${s.register} ${s.step < 0 ? '-=' : '+='} ${Math.abs(s.step)}`;

// The steps as text: "rcx += 8 per iteration (index; ×4 bytes in [rdi+rcx*4])" (an index register: elements of that
// size), "r13 += 64 per iteration (bytes; the base of [r13+0x20])", or "(register step)" when no address says (a counter
// only compared).
export const inductionSteps = (r) => loopSteps(r).map((s) => `${stepText(s)} per iteration (${s.unit})`);

// A branch inside the block (an if, an inner loop): a step may be taken on one path only, or several times.
function branchInside(r) {
  const rows = (r.rows ?? []).filter((x) => x?.kind === 'instr');
  const size = (x) => String(x.opcode ?? '').length / 2;
  const total = rows.reduce((n, x) => n + size(x), 0);
  let at = 0;
  return rows.some((x, k) => {
    const [mn, op] = String(x.label).trim().toLowerCase().split(/\s+/);
    const here = at;
    at += size(x);
    if (k === rows.length - 1 || !/^(?:j[a-z]+|loop\w*)$/.test(mn) || !/^0x[0-9a-f]+$/.test(op ?? '')) return false;
    const to = here + Number(BigInt.asIntN(64, BigInt(op)));
    return to >= 0 && to < total;
  });
}

// The elements per iteration a scaled index gives ([rdi+rcx*4], add rcx, 8: 8), or null: byte steps (the element's size
// would be a guess), other steps of other scaled registers, a step of 1, a branch inside the loop.
export function indexElements(r) {
  const n = new Set(loopSteps(r).filter((s) => s.scales.some((x) => x > 1)).map((s) => Math.abs(s.step)));
  if (n.size !== 1 || branchInside(r)) return null;
  const [v] = n;
  return v > 1 && v <= MAX_ELEMENTS ? v : null;
}

const gcd = (a, b) => { while (b) [a, b] = [b, a % b]; return a; };
const eq = (a, b) => a.length === b.length && a.every((v, k) => v === b[k]);

// B's work per iteration against A's, from the registers both loops advance and use in an address:
//   {known: 'same'}                       the same bytes (of the same registers, or of others)
//   {known: 'differ', ratio, a, b, per}   B advances ratio times as far; a, b: the step of one common register, as
//                                         loopSteps with `bytes`; per: elements per iteration of A and B (the steps of a
//                                         scaled index, else the smallest whole numbers with that ratio), null if there
//                                         are none in the page's range
//   {known: null}                         the steps differ but do not say by how much, or nothing is known
// infer: loops that advance other registers (another compiler or flag: [rdi+rax*4] against [rdi+rcx*4]) are also 'differ'
// where every address of B moves the same number of times as far as A's. Not certain, so never for the hint.
/** @param {any} ra @param {any} rb @param {{infer?: boolean}} [opts] @returns {any} */
export function compareSteps(ra, rb, { infer = false } = {}) {
  const none = { known: null };
  if (ra?.mode !== 'loop' || rb?.mode !== 'loop') return none;
  const instrs = (r) => r.rows.filter((x) => x.kind === 'instr').map((x) => x.opcode || x.label);
  const ia = instrs(ra), ib = instrs(rb);
  if (eq(ia, ib)) return { known: 'same' };
  const sa = loopSteps(ra), sb = loopSteps(rb);
  const inAddress = (s) => s.scales.length > 0;
  const pairs = sa.filter(inAddress).flatMap((a) => { const b = sb.find((x) => x.base === a.base && inAddress(x)); return b ? [{ a, b }] : []; });
  // (one scale each, or a common one: the scale of the comparison)
  const scaled = pairs.map(({ a, b }) => {
    const common = a.scales.filter((x) => b.scales.includes(x));
    const ka = common.length ? Math.max(...common) : a.scales.length === 1 ? a.scales[0] : NaN;
    const kb = common.length ? ka : b.scales.length === 1 ? b.scales[0] : NaN;
    return { a: { ...a, bytes: a.step * ka }, b: { ...b, bytes: b.step * kb }, scale: ka === kb ? ka : 0 };
  });
  const branches = branchInside(ra) || branchInside(rb);
  const differ = (list) => {
    const { a, b } = list[0];
    const ratio = b.bytes / a.bytes;
    if (!(ratio > 0) || !list.every((x) => x.b.bytes * a.bytes === x.a.bytes * b.bytes)) return none;
    if (ratio === 1) return { known: 'same' };
    const index = list.find((x) => x.scale > 1);
    const na = Math.abs(a.bytes), nb = Math.abs(b.bytes), g = gcd(na, nb);
    const per = [index ? [Math.abs(index.a.step), Math.abs(index.b.step)] : null, [na / g, nb / g]].find((p) => p?.every((n) => n >= 1 && n <= MAX_ELEMENTS)) ?? null;
    const shown = index ?? list[0];
    return { known: 'differ', ratio, a: shown.a, b: shown.b, per };
  };
  if (scaled.length && !branches) return differ(scaled);
  // no common register (or branches): the same distances of other registers are the same work
  const distances = (list) => list.filter(inAddress).map((x) => ({ ...x, bytes: x.step * Math.max(...x.scales) })).sort((x, y) => Math.abs(x.bytes) - Math.abs(y.bytes));
  const da = distances(sa), db = distances(sb);
  if (da.length || db.length) {
    if (eq(da.map((x) => Math.abs(x.bytes)), db.map((x) => Math.abs(x.bytes)))) return { known: 'same' };
    if (!infer || branches || da.length !== db.length) return none;
    return differ(da.map((a, k) => ({ a, b: db[k], scale: Math.max(...a.scales) === Math.max(...db[k].scales) ? Math.max(...a.scales) : 0 })));
  }
  // no address says it: the same counters, and blocks of about the same length
  const counts = (s) => s.map((x) => Math.abs(x.step)).sort((x, y) => x - y);
  return eq(counts(sa), counts(sb)) && Math.max(ia.length, ib.length) <= 1.3 * Math.min(ia.length, ib.length) ? { known: 'same' } : none;
}

// "×16", "×1.5", "×1/4" (B does a quarter of A's work)
export function ratioText(ratio) {
  const short = (v) => String(Number(v.toFixed(2)));
  return ratio >= 1 ? `×${short(ratio)}` : `×1/${short(1 / ratio)}`;
}
