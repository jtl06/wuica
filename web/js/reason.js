// The line under the limits: why the throughput is what it is, for the limit that is named (insight-view.js draws it):
//   ports   p23 12 uops / 2 = 6.00           the port set behind the Ports limit (the response's details, portset.js)
//   ports   p1 4.00 uops, the busiest port; evenly spread 3.50        ("Scheduling")
//   div     div esi ×4 24.00                 the instructions that keep the divider busy
//   issue   18 uops / 4 = 4.50               (and DSB, LSD, decode, predec: what the front end delivers)
//   chain   addss xmm1, xmm0 ↻               the critical dependency chain, or the chain through memory; short where it
//                                            does not fit: vpaddq 1 → … → vpmuludq 3 → … ↻ = 11
//   stalls  ROB full, 75% of the issue slots lost   where nothing is named: what the simulation waited for (an
//                                            observation, not a limit; details.issue, slots.js)
// Several limits: one part each, the chain last. Nothing named, but the nearest limit explains most of the throughput
// (NEAR): that limit's part.
//
// No DOM (tests-js/web_reason.mjs runs it under Node).

import { blame, dividerCycles, dividerLimit, largestLimit, limitsOf, memoryChains, memoryChainText, failedForwards } from './bound-core.js';
import { chainInfo } from './insight.js';
import { portSetBlame } from './portset.js';
import { slotParts } from './slots.js';

const NEAR = 2 / 3; // of the throughput: the nearest limit is the reason shown, though not named
const f2 = (x) => Number(x).toFixed(2);
const num = (x) => String(+Number(x).toFixed(2));
const cyc = (v) => (v !== 0 && Math.abs(v) < 0.1 ? v.toPrecision(3) : f2(v)); // (render.js cyc)

// What the line explains: the bottlenecks' names (Dependencies last), 'memory' (a chain through memory) or 'stalls'.
export function reasonKinds(r) {
  const last = (a) => [...a.filter((x) => x !== 'Dependencies'), ...a.filter((x) => x === 'Dependencies')];
  if (r?.bottlenecks?.length) return last(r.bottlenecks);
  if (memoryChains(r).length) return ['memory'];
  const near = largestLimit(r);
  return near && near.tp >= NEAR * r.tp && !failedForwards(r).length ? last(near.names) : ['stalls'];
}
// ... and whether that needs the details of the response (details.js), a second analysis
export const needsDetails = (kinds) => kinds.some((k) => k === 'Ports' || k === 'stalls');

// "= 6.00", per element "/ 16 elems = 0.38"
const equals = (tp, work) => `${work > 1 ? ` / ${work} elems` : ''} = ${work > 1 ? cyc(tp / work) : f2(tp)}`;
const value = (tp, work) => (work > 1 ? `${f2(tp)}${equals(tp, work)}` : f2(tp));
const uops = (n) => `${num(n)} uop${num(n) === '1' ? '' : 's'}`;
const hotRows = (b) => (b ? [...b.weights].map((x, row) => ({ row, weight: x / b.max })).filter((x) => x.weight > 0) : []);

const STALLS = Object.freeze({ ROB: 'ROB full', RS: 'scheduler full', 'load buffer': 'load buffer full', 'store buffer': 'store buffer full',
  'vector registers': 'no free vector register', registers: 'no free register', 'front end': 'front end too slow', other: 'uops that did not fit' });
const FRONT = Object.freeze({ DSB: 'DSB', LSD: 'LSD', Decoder: 'decode', Predecoder: 'predec', Issue: 'issue' });
const WIDTH = Object.freeze({ DSB: 'DSBWidth', LSD: 'issueWidth', Issue: 'issueWidth' });

// The parts of the line: [{kind, label, code?, text?, chain?, title, rows, pending?}]
//   code, text: what is shown (code: ports, instructions); chain: {steps: [{row, label, operand, latency, iterations, arrow}],
//   total} (chainText fits it); rows: [{row, weight}] the instructions behind it, for n and p
// details: the response's details, or null (none: what the response alone says); pending: they are on their way (a "…" where they go)
// config: the CPU's configuration in uarch.json (widths); work: elements per iteration
/**
 * @param {any} r
 * @param {{details?: any, pending?: boolean, config?: any, work?: number, kinds?: string[]}} [opts]
 * @returns {any[]}
 */
export function reasonParts(r, { details = null, pending = false, config = null, work = 1, kinds = reasonKinds(r) } = {}) {
  const limit = (name) => limitsOf(r).find((l) => l.name === name)?.tp ?? 0;
  const label = (row) => r.rows[row]?.label ?? '';
  const chain = () => {
    const info = chainInfo(r);
    if (!info) return null;
    const sum = info.steps.reduce((n, s) => n + s.latency, 0), per = info.iterations || 1;
    const total = per > 1 ? ` = ${num(sum)} / ${per} iterations${equals(info.ratio, work)}` : ` = ${num(sum)}${work > 1 ? equals(info.ratio, work) : ''}`;
    return { kind: 'Dependencies', label: 'chain', chain: { steps: info.steps, total }, rows: [], info,
      title: `${f2(info.ratio)} cycles/iteration${per > 1 ? ` (over ${per} iterations)` : ''}; → same iteration · ↻ a later iteration\n\n${info.text}` };
  };
  const parts = {
    Dependencies: chain,
    memory: () => {
      const c = memoryChains(r)[0], n = c.instructions.length;
      const steps = c.instructions.map((x, k) => ({ row: x.index, label: x.instr, operand: x.address ?? '', latency: x.latency, iterations: k === n - 1 ? 1 : 0, arrow: k === n - 1 ? '↻' : '→' }));
      return { kind: 'memory', label: 'chain', chain: { steps, total: equals(c.cycles, work) }, rows: [], title: `through memory (store forwarding): ${memoryChainText(c)}` };
    },
    Ports: () => {
      if (pending) return { kind: 'Ports', label: 'ports', text: '…', title: null, rows: [], pending: true };
      const b = portSetBlame(r, details?.ports);
      if (b) return { kind: 'Ports', label: 'ports', code: b.set.name, text: `${uops(b.set.uops)} / ${b.set.n}${equals(b.set.tp, work)}`, rows: hotRows(b),
        title: `${f2(b.set.uops)} uops/iteration can only use these ${b.set.n} ports: at least ${f2(b.set.tp)} cycles/iteration` };
      const hot = blame(r, 'Ports');
      return hot && { kind: 'Ports', label: 'ports', code: hot.ports.join(' '), text: `the busiest, ${value(hot.total / hot.ports.length, work)}`, rows: hotRows(hot), title: 'the busiest ports, uops/iteration each' };
    },
    // the simulation gave a port more uops than an even spread would
    Scheduling: () => {
      const hot = blame(r, 'Ports');
      if (!hot) return null;
      const many = hot.ports.length > 1, most = hot.total / hot.ports.length;
      return { kind: 'Scheduling', label: 'ports', code: hot.ports.join(' '), text: `${f2(most)} uops${many ? ' each, the busiest ports' : ', the busiest port'}; evenly spread ${value(limit('Ports'), work)}`, rows: hotRows(hot),
        title: `the busiest port is the limit: an even spread of the uops over their ports would allow ${f2(limit('Ports'))} cycles/iteration` };
    },
    Divider: () => {
      const b = blame(r, 'col:Div');
      if (!b) return null;
      const n = new Map();
      hotRows(b).forEach((x) => n.set(label(x.row), (n.get(label(x.row)) ?? 0) + 1));
      const names = [...n].map(([t, k]) => (k > 1 ? `${t} ×${k}` : t));
      return { kind: 'Divider', label: 'div', code: names.slice(0, 3).join(' · ') + (names.length > 3 ? ` +${names.length - 3}` : ''), text: dividerLimit(r) ? value(dividerLimit(r), work) : '', rows: hotRows(b),
        title: dividerLimit(r) ? `the divider is busy ${f2(dividerLimit(r))} cycles/iteration` : `the integer and the floating-point divider are busy ${f2(dividerCycles(r))} cycles/iteration together` };
    },
    stalls: () => {
      if (pending) return { kind: 'stalls', label: 'stalls', text: '…', title: null, rows: [], pending: true };
      const all = slotParts(details?.issue);
      if (!all) return chain() ?? { kind: 'stalls', label: 'stalls', text: 'not known', title: null, rows: [] };
      const pct = (x) => `${Math.round(x.share * 100)}%`;
      const lost = all.slice(1).reduce((a, x) => (x.share > a.share ? x : a));
      return { kind: 'stalls', label: 'stalls', rows: [], warn: true, text: lost.share < 0.005 ? 'no issue slot lost' : `${STALLS[lost.name] ?? lost.name}, ${pct(lost)} of the issue slots lost`,
        title: `what the simulation waited for, not a limit (the bound view has all): ${all.filter((x) => x.share >= 0.005).map((x) => `${x.name} ${pct(x)}`).join(', ')}` };
    },
  };
  // the front end and issue: the uops (or bytes, instructions) and, where they give the limit, the width
  const front = (name) => {
    const b = blame(r, name), tp = limit(name);
    if (!b) return { kind: name, label: FRONT[name] ?? name, text: value(tp, work), title: null, rows: [] };
    const width = Number(config?.[WIDTH[name]]) || 0;
    const jcc = r.rows.some((x) => x.notes === 'J') && (name === 'Decoder' || name === 'Predecoder');
    return { kind: name, label: FRONT[name] ?? name, rows: hotRows(b), title: `${name}: ${num(b.total)} ${b.unit}/iteration, at least ${f2(tp)} cycles${jcc ? '; not in the DSB because of the JCC erratum (note J)' : ''}`,
      text: `${b.unit === 'uops' ? uops(b.total) : `${num(b.total)} ${b.unit}`}${width && Math.abs(b.total / width - tp) < 0.006 ? ` / ${width}${equals(tp, work)}` : `, ${value(tp, work)}`}${jcc ? ' · JCC erratum' : ''}` };
  };
  return kinds.map((k) => (parts[k] ?? (() => front(k)))()).filter(Boolean);
}

// ---- a chain in the room there is ------------------------------------------------------------------------------------

const PREFIX = /^(?:lock|rep\w*|xacquire|xrelease|notrack|bnd|\{\w+\})$/i;
export const mnemonic = (label) => { const w = String(label).trim().split(/\s+/); return PREFIX.test(w[0]) && w[1] ? `${w[0]} ${w[1]}` : w[0]; };

// The chain's steps to show in `cols` characters: the whole instructions if they fit; else each one's mnemonic and latency
// and the total; else the first step and the slowest ones, "…" for what is left out.
//   -> {items: [{step, text, latency? (shown), slow?} | {gap: true}], total: '' | ' = 11'}; the arrow after a gap is '→'
export function fitChain({ steps, total }, cols) {
  const len = (items, t) => items.reduce((n, x) => n + (x.gap ? 1 : x.text.length + (x.latency === undefined ? 0 : 1 + String(x.latency).length)) + 3, 0) - 1 + t.length;
  const full = steps.map((step) => ({ step, text: step.label }));
  if (len(full, '') <= cols) return { items: full, total: '' };
  const most = Math.max(...steps.map((s) => s.latency)), least = Math.min(...steps.map((s) => s.latency));
  const short = steps.map((step) => ({ step, text: mnemonic(step.label), latency: step.latency, slow: step.latency === most && most > least }));
  if (len(short, total) <= cols) return { items: short, total };
  const pick = (keep) => {
    const out = [];
    short.forEach((x, k) => { if (keep.has(k)) out.push(x); else if (!out.at(-1)?.gap) out.push({ gap: true }); });
    return out;
  };
  // (the first step, then by latency, in order: as many as fit; at least the slowest one)
  const order = steps.map((_, k) => k).sort((a, b) => steps[b].latency - steps[a].latency || a - b);
  const keep = new Set([order[0]]);
  for (const k of [0, ...order]) {
    if (keep.has(k)) continue;
    keep.add(k);
    if (len(pick(keep), total) > cols) { keep.delete(k); if (k !== 0) break; }
  }
  return { items: pick(keep), total };
}
