// Why a port of the trace (trace.js) was idle in a cycle, from what the simulation logged: the uops in the scheduler then
// that dispatch on that port later. The simulator gives a uop its port when it issues it, on every CPU
// (crates/wuica-core/src/sim/scheduler.rs, add_new_uops), so the port a uop is dispatched on is the one it waited for from
// its issue on. Nothing is said where the trace does not show it: outside the log, and where a uop is in the scheduler
// whose dispatch is after the log's end, if it may be one for this port (`later`).
//
// No DOM (tests-js/web_trace_idle.mjs runs it under Node). A look costs the uops that were in the scheduler then: they are
// found in an index made once per trace, on the first look.
import { uopLabel } from './trace.js';

const SEEN = 8; // instances of a uop with a logged port, before a port none of them had is taken as not one of its ports

// What besides operands keeps a ready uop from its port in the simulator, by CPU (cfg: configs[arch] of uarch.json). Per
// port at most one of the first four, so an idle port with a ready uop names its reason (heldBy); budget and shift (ADL-P)
// come on top of them.
export function portHolds(cfg) {
  return cfg ? { split: Number(cfg.splitLoadCycles) || 0, slow256: !!cfg.slow256BitMemAcc, wb: String(cfg.wbConflictPorts ?? ''), divider: String(cfg.dividerPort ?? ''), wbGpr: !!cfg.wbGprOnly, budget: !!cfg.vecMemBudget, shift: Number(cfg.foldedShiftPortCycles) || 0 } : null;
}

const indexes = new WeakMap();
function indexOf(model) {
  let x = indexes.get(model);
  if (x) return x;
  const { uops, ports } = model;
  const portOf = new Map(ports.map((p, i) => [p.id, i]));
  const byPort = ports.map(() => /** @type {number[]} */ ([])), later = [];
  // the ports each uop of the block (the same one in every iteration) was dispatched on: {n, ports: Set}
  const ids = new Map(), seen = new Array(uops.length).fill(null);
  for (let i = 0; i < uops.length; i++) {
    const u = uops[i];
    if (!u.inRS || u.issued === null) continue;
    const id = `${u.kind}/${u.instrID}/${u.lamUopID}/${u.fUopID}/${u.uopID}`;
    let s = ids.get(id);
    if (!s) ids.set(id, s = { n: 0, ports: new Set() });
    seen[i] = s;
    const p = u.dispatched === null ? undefined : portOf.get(u.port);
    if (p === undefined) { later.push(i); continue; }
    s.n++; s.ports.add(p);
    byPort[p].push(i);
  }
  const issue = (a, b) => uops[a].issued - uops[b].issued || a - b;
  later.sort(issue);
  // by issue; last[k]: the last dispatch among the first k + 1 (where a walk back from a cycle may stop)
  const lists = byPort.map((list) => {
    list.sort(issue);
    const last = new Int32Array(list.length);
    for (let k = 0, m = -1; k < list.length; k++) last[k] = m = Math.max(m, uops[list[k]].dispatched);
    return { list, last };
  });
  indexes.set(model, x = { lists, later, seen, portOf });
  return x;
}

// the uops for port p in the scheduler at the end of cycle c: issued, and not dispatched yet; the oldest first
function waiting(model, x, p, c) {
  const { list, last } = x.lists[p], { uops } = model;
  let lo = 0, hi = list.length;
  while (lo < hi) { const mid = (lo + hi) >> 1; if (uops[list[mid]].issued <= c) lo = mid + 1; else hi = mid; }
  const out = [];
  for (let k = lo - 1; k >= 0 && last[k] > c; k--) if (uops[list[k]].dispatched > c) out.push(list[k]);
  return out.reverse();
}

// The producer a uop waited for: the input that finished last, if that is when the uop became ready (the simulator adds up
// to one cycle either way); null where the logged inputs do not explain it.
export function lastInput(model, i) {
  const u = model.uops[i];
  let best = -1, at = -1;
  for (const j of u.deps) { const e = model.uops[j].executed ?? Infinity; if (e > at) { at = e; best = j; } }
  return best >= 0 && at >= u.ready - 1 ? best : null;
}

const BUDGET = '256-bit operations share a limit with loads and stores';
// why the port did not take the uops that were ready (portHolds); null: not derivable
function heldBy(model, x, p, c, ready) {
  const h = model.holds;
  // (a port that a shift occupies takes nothing: the only reason, except for a divide)
  if (h?.shift) for (let k = 1; k < h.shift; k++) {
    const i = c >= k ? model.dispatchedAt[p][c - k] : -1;
    if (i >= 0 && /^(sh|sa|ro)/i.test(uopLabel(model, i)) && !ready.some((j) => /div|sqrt/i.test(uopLabel(model, j)))) return `the shift before takes ${h.shift} cycles`;
  }
  // the budget holds 256-bit operations (no divides); the other reasons may hold them too, except a write-back conflict of
  // general-purpose registers and the divider
  const id = model.ports[p].id, wide = h?.budget ? ready.filter((i) => /\bymm/i.test(uopLabel(model, i)) && !/div|sqrt/i.test(uopLabel(model, i))) : [];
  const own = wide.length === ready.length && (h.wbGpr && h.wb.includes(id) || h.divider === id) ? null : portHeldBy(model, x, p, c);
  return wide.length ? (own ? `${own}, or ${BUDGET}` : BUDGET) : own;
}
function portHeldBy(model, x, p, c) {
  const { ports, dispatchedAt } = model, h = model.holds, id = ports[p].id;
  const at = (q, k) => (q !== undefined && k >= 0 ? dispatchedAt[q][k] : -1);
  const pair = (a, b) => (id === a ? x.portOf.get(b) : id === b ? x.portOf.get(a) : undefined);
  const st = pair('4', '9');
  if (st !== undefined) return at(st, c) >= 0 ? `the store on ${ports[st].name} is to another cache line` : null;
  if (!h) return null;
  if (h.slow256) {
    const ld = pair('2', '3');
    if (ld !== undefined) return at(ld, c) >= 0 ? 'a 256-bit load takes both load ports' : null;
    if (id === '4') return at(p, c - 1) >= 0 ? 'the 256-bit store before takes 2 cycles' : null;
  }
  const wb = h.wb.includes(id), div = h.divider === id;
  if (wb && !div) return 'its result would collide with another on this port';
  if (div && !wb) return 'the divider is busy';
  if (!wb && !div && h.split) for (let k = 1; k <= h.split; k++) if (at(p, c - k) >= 0) return 'the load before crosses a cache line';
  return null;
}

// Port p (its index) in cycle c: null if it was busy or the trace does not show why it was idle, else
//   {operands, held, delay, ready: [uop], elsewhere: [[uop], [port]]}
// operands: waiting for an input; held: not ready, and no logged input explains it; delay: only the fixed issue → dispatch
// delay is left; ready: could have dispatched; elsewhere: ready uops that this port could take (the same uop did, in
// another iteration) but that were given another port, busy in this cycle.
export function idleWhy(model, p, c) {
  if (!(c >= 0 && c < model.nCycles) || !model.dispatchedAt[p] || model.dispatchedAt[p][c] >= 0) return null;
  const x = indexOf(model), { uops } = model;
  for (const i of x.later) {
    if (uops[i].issued > c) break;
    const s = x.seen[i];
    if (s.n < SEEN || s.ports.has(p)) return null;
  }
  const out = { operands: [], held: [], delay: [], ready: [], elsewhere: [[], []] };
  for (const i of waiting(model, x, p, c)) {
    const u = uops[i];
    if (u.ready === null) return null;
    if (u.ready <= c) out.ready.push(i);
    else if (u.ready <= u.issued + model.issueDispatchDelay) out.delay.push(i);
    else (lastInput(model, i) === null ? out.held : out.operands).push(i);
  }
  for (let q = 0; q < model.ports.length; q++) {
    if (q === p || model.dispatchedAt[q][c] < 0) continue;
    const more = waiting(model, x, q, c).filter((i) => uops[i].ready !== null && uops[i].ready <= c && x.seen[i].ports.has(p));
    if (more.length) { out.elsewhere[0].push(...more); out.elsewhere[1].push(q); }
  }
  return out;
}

// "vfmadd231ps ymm8 …": the instruction with its first operand
const short = (label) => label.replace(/^([^,]*),.*$/, '$1 …');
function oldest(model, i, inputs) {
  const u = model.uops[i], j = inputs ? lastInput(model, i) : null;
  if (j === null) return uopLabel(model, i);
  const d = model.uops[j], back = u.rnd - d.rnd;
  const own = back === 0 && d.instrID === u.instrID && d.kind === u.kind;
  const from = own ? `its uop ${d.n}/${d.of}` : `${short(uopLabel(model, j))}${back === 0 ? '' : back === 1 ? ', iteration before' : `, ${back} iterations before`}`;
  return `${uopLabel(model, i)} (from ${from})`;
}

// The reason in words for the idle ports of a cycle (indices): one line; null where the trace does not show it for one of
// them. Of several ports, some are named where the reason is not all of theirs.
export function idleText(model, ports, c) {
  /** @type {[number, NonNullable<ReturnType<typeof idleWhy>>][]} */
  const x = [];
  for (const p of ports) { const w = idleWhy(model, p, c); if (!w) return null; x.push([p, w]); }
  if (!x.length) return null;
  const order = (a, b) => model.uops[a].issued - model.uops[b].issued || a - b;
  const all = (/** @type {'operands' | 'held' | 'delay'} */ k) => x.flatMap(([, w]) => w[k]).sort(order);
  // "Port 4"; "ports 4, 7"; "ALU0, ALU2"
  const names = (list) => { const n = list.map((p) => model.ports[p].name); return n.length > 1 && n.every((s) => /^Port /.test(s)) ? `ports ${n.map((s) => s.slice(5)).join(', ')}` : n.join(', '); };
  const many = ports.length > 1;
  const parts = [];
  for (const [p, w] of x) {
    if (!w.ready.length) continue;
    const why = heldBy(model, indexOf(model), p, c, w.ready);
    parts.push(`${many ? `${names([p])}: ` : ''}${w.ready.length} ready, not dispatched${why ? `: ${why}` : ''}`);
  }
  const operands = all('operands'), held = all('held'), delay = all('delay');
  const n = [];
  if (operands.length) n.push(`${operands.length} waiting for operands`);
  if (held.length) n.push(`${held.length} not ready`);
  if (delay.length) n.push(`${delay.length} in the ${model.issueDispatchDelay}-cycle issue → dispatch delay`);
  if (n.length) {
    const first = [...operands, ...held].sort(order)[0];
    parts.push(n.join(', ') + (first === undefined ? '' : `; oldest: ${oldest(model, first, operands.includes(first))}`));
  }
  const none = x.filter(([, w]) => !w.operands.length && !w.held.length && !w.delay.length && !w.ready.length).map(([p]) => p);
  if (none.length) parts.push(!many ? 'nothing waiting for it' : none.length === ports.length ? 'nothing waiting for them' : `nothing waiting for ${names(none)}`);
  const other = new Set(x.flatMap(([, w]) => w.elsewhere[0]));
  if (other.size) parts.push(`${other.size} ready, assigned to ${names([...new Set(x.flatMap(([, w]) => w.elsewhere[1]))].sort((a, b) => a - b))}`);
  return parts.join(' · ');
}
