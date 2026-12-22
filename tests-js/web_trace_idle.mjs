// Why a port of the trace was idle (web/js/trace-idle.js):
//  1. each case on a small model made by hand;
//  2. real traces of the page's examples on several CPUs: every idle port cycle of the steady state against a slow count
//     over all uops by their own times (the oracle below); nothing said only where a uop without a logged dispatch is in
//     the scheduler; no ready uop without a reason;
//  3. loops made for the holds of a port (divider, second store, split load, write-back, the shared limits, register reads).
//   node tests-js/web_trace_idle.mjs
import fs from 'node:fs';
import { buildModel, uopLabel } from '../web/js/trace.js';
import { idleWhy, idleText, lastInput, inputDelays, HOLDS } from '../web/js/trace-idle.js';
import { CLASSIC_EXAMPLES, EXAMPLES } from '../web/js/examples.js';
import { WasmEngine, makeRequest } from '../web/js/engine.js';
import { enginePath } from './dist-files.mjs';
import { tableBytes } from './tables.mjs';

let failed = 0, count = 0;
function check(cond, what, detail = '') { count++; if (!cond) { failed++; console.log(`FAIL ${what}${detail ? ': ' + String(detail).slice(0, 900) : ''}`); } return cond; }

const uarch = fs.readFileSync(new URL('../data/uarch.json', import.meta.url));
const configs = JSON.parse(String(uarch)).configs;
const sorted = (a) => [...a].sort((x, y) => x - y).join();

// ---- 1: by hand ---------------------------------------------------------------------------------------------------------
// uops: [rnd, instrID, port (index or null), issued, ready, dispatched, executed, deps]; 5 cycles from issue to dispatch
const LABELS = ['imul rax, rbx', 'vaddps ymm0, ymm0, ymm1', 'mov qword ptr [rsi], rax'];
const IDS = ['0', '1', '4', '9'];
function hand(list, { nCycles = 60, holds = null } = {}) {
  const uops = list.map(([rnd, instrID, p, issued, ready, dispatched, executed, deps = []]) => ({ rnd, instrID, lamUopID: 0, fUopID: 0, uopID: 0, kind: 'instr', port: p === null ? null : IDS[p], issued, ready, dispatched, executed, deps, inRS: true, n: 1, of: 1 }));
  const dispatchedAt = IDS.map(() => new Int32Array(nCycles).fill(-1));
  uops.forEach((u, i) => { if (u.dispatched !== null) dispatchedAt[IDS.indexOf(u.port)][u.dispatched] = i; });
  return { uops, labels: LABELS, ports: IDS.map((id) => ({ id, name: `Port ${id}` })), dispatchedAt, nCycles, issueDispatchDelay: 5, holds };
}
const is = (m, ports, c, want, what) => { const got = idleText(m, [].concat(ports), c); check(got === want, `by hand: ${what}`, JSON.stringify({ got, want })); };
{
  // the producer (imul, iteration 0) finishes in 20; the add of iteration 1 waits for it, a second one behind it
  const m = hand([[0, 0, 1, 2, 7, 17, 20], [1, 1, 0, 8, 20, 20, 24, [0]], [1, 0, 0, 9, 24, 24, 27, [1]], [2, 1, 0, 30, 35, 35, 39]]);
  is(m, 0, 16, '2 waiting for operands; oldest: vaddps ymm0, ymm0, ymm1 (from imul rax …, iteration before)', 'operands: how many, the oldest and its producer');
  is(m, 0, 22, '1 waiting for operands; oldest: imul rax, rbx (from vaddps ymm0 …)', 'operands: a producer of the same iteration');
  is(m, 0, 5, 'nothing waiting for it', 'none: nothing issued yet that goes to the port');
  is(m, 0, 32, '1 in the 5-cycle issue → dispatch delay', 'the fixed delay');
  is(m, 0, 20, null, 'a busy port: nothing');
  is(m, 0, 60, null, 'past the log: nothing');
  is(m, 0, -1, null, 'before the log: nothing');
  is(m, [0, 2], 32, '1 in the 5-cycle issue → dispatch delay · nothing waiting for Port 4', 'a group: the ports the reason is not of are named');
  is(m, [2, 3], 32, 'nothing waiting for them', 'a group: nothing for all of it');
  is(m, [0, 2, 3], 32, '1 in the 5-cycle issue → dispatch delay · nothing waiting for ports 4, 9', 'a group: several ports named');
}
{
  // of two inputs the one that finishes last is named; three iterations back; one that does not explain the wait is not
  const m = hand([[0, 0, 1, 1, 6, 6, 9], [0, 1, 1, 1, 6, 7, 30], [3, 1, 0, 8, 30, 30, 34, [0, 1]], [3, 0, 2, 8, 50, 50, 53, [0]]]);
  is(m, 0, 20, '1 waiting for operands; oldest: vaddps ymm0, ymm0, ymm1 (from vaddps ymm0 …, 3 iterations before)', 'the producer that finishes last, iterations back');
  is(m, 2, 20, '1 not ready; oldest: imul rax, rbx', 'no logged input explains the wait: no producer named');
  check(lastInput(m, 2) === 1 && lastInput(m, 3) === null, 'by hand: lastInput');
}
{
  // a delay between the producer and its reader (bypass delays of ICX, values of the renamer on ADL-P): the producer is named
  const late = (r, delays) => { const m = hand([[0, 0, 1, 1, 6, 6, 20], [1, r, 0, 8, 22, 22, 26, [0]]]); m.inputDelays = delays; return m; };
  is(late(1), 0, 20, '1 not ready; oldest: vaddps ymm0, ymm0, ymm1', 'two cycles after the producer, without such a delay');
  is(late(1, { any: 1, vector: 4 }), 0, 20, '1 waiting for operands; oldest: vaddps ymm0, ymm0, ymm1 (from imul rax …, iteration before)', 'a bypass delay');
  is(late(2, { any: 1, vector: 4 }), 0, 20, '1 not ready; oldest: mov qword ptr [rsi], rax', 'not of a vector operation');
  is(late(2, { any: 2, vector: 2 }), 0, 20, '1 waiting for operands; oldest: mov qword ptr [rsi], rax (from imul rax …, iteration before)', 'a value of the renamer');
  check(['SKL', 'ZEN3', 'ICX', 'ADL-P'].map((a) => Object.values(inputDelays(configs[a])).join()).join(' ') === '1,1 1,1 1,4 2,2', 'inputDelays: from the configuration');
}
{
  // two stores ready together, one per cycle; the same with no second store there
  const m = hand([[0, 2, 2, 1, 6, 6, 7], [0, 2, 3, 1, 6, 7, 8]], { holds: { 9: '......P' } });
  is(m, 3, 6, '1 ready, not dispatched: the store on Port 4 is to another cache line', 'ready, held by the other store');
  is(hand([[0, 1, 0, 1, 6, 9, 13]]), 0, 7, '1 ready, not dispatched', 'ready, no reason logged: no guess');
  // the reasons that the simulator logs (details.holds): one letter per cycle and port
  const held = (id, why, list = [[0, 1, IDS.indexOf(id), 1, 6, 9, 13]]) => hand(list, { holds: { [id]: `.......${why}` } });
  is(held('0', 'D'), 0, 7, '1 ready, not dispatched: the divider is busy', 'ready, the divider');
  is(held('0', 'D'), 0, 6, '1 ready, not dispatched', 'a cycle without a reason');
  is(held('0', 'D'), 0, 8, '1 ready, not dispatched', 'a cycle after the last reason');
  is(held('1', 'V', [[0, 1, 1, 1, 6, 9, 13], [0, 0, 1, 1, 6, 10, 13]]), 1, 7, '2 ready, not dispatched: 256-bit operations share a limit with loads and stores', 'two ready: one reason');
  is(held('9', 'P', [[0, 2, 2, 1, 6, 7, 8], [0, 2, 3, 1, 6, 8, 9]]), 3, 7, '1 ready, not dispatched: the store on Port 4 is to another cache line', 'the pair of store ports');
  is(held('1', '?'), 1, 7, '1 ready, not dispatched', 'a letter that the page does not know');
}
{
  // the add runs on both ports in other iterations; now two are ready on Port 1, one is dispatched, Port 0 has none
  const both = Array.from({ length: 4 }, (_, k) => [k, 1, k % 2, 1, 6, 6 + k, 10]);
  is(hand([...both, [5, 1, 1, 20, 25, 25, 29], [6, 1, 1, 20, 25, 26, 30]]), 0, 25, 'nothing waiting for it · 1 ready, assigned to Port 1', 'ready uops assigned to a busy sibling');
  is(hand([[0, 0, 1, 20, 25, 25, 29], [1, 0, 1, 20, 25, 26, 30]]), 0, 25, 'nothing waiting for it', 'a uop never seen on this port: not claimed for it');
}
{
  // a uop whose dispatch is past the log: silence on a port it may be for, once it is issued; not on others it never had
  const seen = Array.from({ length: 8 }, (_, k) => [k, 1, 0, 1, 6, 6 + k, 10 + k]);
  const m = hand([...seen, [9, 1, null, 40, null, null, null]]);
  is(m, 0, 45, null, 'an unlogged dispatch that may be this port\'s: nothing');
  is(m, 0, 39, 'nothing waiting for it', 'before it is issued: said');
  is(m, 1, 45, 'nothing waiting for it', 'not one of its ports in 8 iterations: said');
  is(m, [0, 1], 45, null, 'a group with such a port: nothing');
  is(hand([[0, 1, 0, 1, 6, 6, 10], [9, 1, null, 40, null, null, null]]), 1, 45, null, 'seen too rarely to rule the port out: nothing');
}
{
  // every reason of the simulator has a text ('P': the pair of ports, above)
  const src = fs.readFileSync(new URL('../crates/wuica-core/src/sim/scheduler/holds.rs', import.meta.url), 'utf8');
  const letters = [...src.matchAll(/^pub const \w+: u8 = b'(\w)';$/gm)].map((x) => x[1]);
  check(letters.length > 10 && sorted(letters.map((c) => c.charCodeAt(0))) === sorted(['P', ...Object.keys(HOLDS)].map((c) => c.charCodeAt(0))), 'the reasons of the simulator and their texts', letters.join(''));
}

// ---- 2: real traces -----------------------------------------------------------------------------------------------------
const root = new URL('../', import.meta.url), dist = new URL('web/dist/', root);
const wasmFile = fs.existsSync(new URL('manifest.json', dist)) ? enginePath(dist.pathname, 'wuica_wasm.wasm') : new URL('target/wasm32-unknown-unknown/release/wuica_wasm.wasm', root);
if (!fs.existsSync(wasmFile)) { console.log('the WASM module is missing (cargo build -p wuica-wasm --target wasm32-unknown-unknown --release)'); process.exit(1); }
const engine = await WasmEngine.create(fs.readFileSync(wasmFile));
await engine.loadUarch(uarch);
const loaded = new Set();
async function modelOf(hex, arch) {
  const cfg = configs[arch];
  if (!loaded.has(cfg.name)) { await engine.loadArch(cfg.name, tableBytes(cfg.name)); loaded.add(cfg.name); }
  const r = await engine.analyze({ ...makeRequest(hex, arch, { includeTrace: true }), details: true });
  const m = buildModel(r.trace, { portNames: cfg.portNames, retireWidth: cfg.retireWidth, issueDispatchDelay: cfg.issueDispatchDelay });
  m.holds = r.details.holds;
  m.inputDelays = inputDelays(cfg);
  return m;
}
const readyReason = /ready, not dispatched: /;
const PICK = ['dot1', 'dot4', 'gemm', 'chain', 'crc32', 'memcpy'];
const examples = [...EXAMPLES, ...CLASSIC_EXAMPLES].filter((e, i, all) => (PICK.includes(e.id) || i === 0) && all.findIndex((x) => x.hex === e.hex) === i);
check(examples.length >= 5, 'the examples', examples.map((e) => e.id).join());
for (const arch of ['SKL', 'ICX', 'ZEN3', 'ADL-P', 'ADL-E', 'SNB']) {
  let idle = 0, silent = 0, waits = 0, wrong = null, unexplained = null, named = null;
  for (const e of examples) {
    const m = await modelOf(e.hex, arch);
    const steady = (r) => m.uops.filter((u) => u.rnd === r && u.inRS);
    const from = Math.min(...steady(m.relevant.first).map((u) => u.issued)), to = Math.max(...steady(m.relevant.last).map((u) => u.dispatched ?? 0));
    for (let c = from; c <= to; c++) {
      const inRS = m.uops.map((u, i) => i).filter((i) => { const u = m.uops[i]; return u.inRS && u.issued !== null && u.issued <= c && (u.dispatched === null || u.dispatched > c); });
      for (let p = 0; p < m.ports.length; p++) {
        if (m.dispatchedAt[p][c] >= 0) continue;
        idle++;
        const at = `${arch} ${e.id} ${m.ports[p].name} cycle ${c}`;
        const w = idleWhy(m, p, c), text = idleText(m, [p], c);
        if (!w) { silent++; if (text !== null || !inRS.some((i) => m.uops[i].dispatched === null)) wrong ??= `${at}: silent without a cause`; continue; }
        const mine = inRS.filter((i) => m.uops[i].port === m.ports[p].id && m.uops[i].dispatched !== null);
        waits += mine.length;
        const u = (i) => m.uops[i];
        const want = {
          ready: mine.filter((i) => u(i).ready <= c),
          delay: mine.filter((i) => u(i).ready > c && u(i).ready <= u(i).issued + m.issueDispatchDelay),
          late: mine.filter((i) => u(i).ready > c && u(i).ready > u(i).issued + m.issueDispatchDelay),
        };
        if (sorted(want.ready) !== sorted(w.ready) || sorted(want.delay) !== sorted(w.delay) || sorted(want.late) !== sorted([...w.operands, ...w.held])) wrong ??= `${at}: ${JSON.stringify([want, w])}`;
        if (!mine.length !== /^nothing waiting for it/.test(text)) wrong ??= `${at}: ${text}`;
        // the producer named had not finished before the uop became ready, and no other input finished later
        for (const i of w.operands) { const j = lastInput(m, i), ex = (k) => m.uops[k].executed ?? Infinity; if (j === null || ex(j) <= c - 1 && ex(j) < u(i).ready - (/\b[xyz]mm/.test(uopLabel(m, i)) ? m.inputDelays.vector : m.inputDelays.any) || u(i).deps.some((k) => ex(k) > ex(j))) named ??= `${at}: ${uopLabel(m, i)} from ${j}`; }
        for (const i of w.elsewhere[0]) if (u(i).ready > c || u(i).dispatched <= c || u(i).port === m.ports[p].id) wrong ??= `${at}: elsewhere ${uopLabel(m, i)}`;
        // a reason where, and only where, a uop is ready
        const logged = HOLDS[m.holds[m.ports[p].id]?.[c]] ?? (m.holds[m.ports[p].id]?.[c] === 'P' ? 'P' : null);
        if (w.ready.length ? !readyReason.test(text) : logged !== null) unexplained ??= `${at}: ${text}`;
      }
    }
  }
  check(idle > 1000 && waits > 500 && wrong === null, `${arch}: every idle port cycle as the uops' own times say`, wrong ?? JSON.stringify([idle, waits]));
  check(named === null, `${arch}: the producer named is the input that finished last`, named);
  check(unexplained === null, `${arch}: no ready uop without a reason`, unexplained);
  check(silent <= 0.2 * idle, `${arch}: nothing said in at most a fifth of them`, `${silent} of ${idle}`);
}

// ---- 3: what holds a ready uop ----------------------------------------------------------------------------------------------
const DIVIDE = 'c5f45ec2c5dc5eddc5dc5ef5c5dc58fd49ffcf75eb', STORES = '48890648898600020000488986000400004889860008000049ffcf75e3';
const SPLIT = 'c5fc1006c5fc104e08c5fc105610c5fc105e18c5fc106620c5fc106e28c5fc107630c5fc107e384883c64049ffcf75d0', WB = '4d01c84d01d0f34d0fb8c649ffcf75f0';
// twelve 256-bit adds and eight 256-bit loads; six shifts of values that the renamer computed (ADL-P)
const WIDE = 'c4c115fec6c57e6f07c4c115fecec57e6f4f20c4c115fed6c4c115fedec57e6f5740c4c115fee6c57e6f4760c4c115feeec4c115fef6c57e6f8f80000000c4c115fefec57e6f97a0000000c4c115fec6c4c115fecec57e6f87c0000000c4c115fed6c57e6f8fe0000000c4c115fede49ffcf758c';
const FOLDED = '4d8d450549c1e8034d8d4d0549c1e9034d8d550549c1ea034d8d5d0549c1eb034d8d650549c1ec03498d550548c1ea0349ffcf75cb';
for (const [arch, hex, re, what] of /** @type {[string, string, RegExp, string][]} */ ([
  ['SKL', DIVIDE, /^Port 0: the divider is busy$/, 'three divides'], ['ADL-P', DIVIDE, /^Port 0: the divider is busy$/, 'three divides'],
  ['ICX', STORES, /^Port ([49]): the store on Port (?!\1)[49] is to another cache line$/, 'stores to other lines'],
  ['ZEN3', SPLIT, /^AGU\d: the load before crosses a cache line$/, 'loads across lines'], ['ICX', SPLIT, /^Port [23]: the load before crosses a cache line$/, 'loads across lines'],
  ['SNB', SPLIT, /^Port [23]: a 256-bit load takes both load ports$/, '256-bit loads'],
  ['ADL-P', WIDE, /^Port \w+: (.*, or )?256-bit operations share a limit with loads and stores$/, '256-bit operations and loads'],
  ['ADL-P', FOLDED, /^Port [06]: the shift before takes 2 cycles$/, 'shifts of folded values'],
  ['ICX', 'c5fe6f0406c5fe6f4c0620c5fe7f0407c5fe7f4c07204883c0404839d072e1', /^Port \w+: the cycle has no register read left$/, 'a copy with indexed addresses'],
  ['ICX', 'c5fd7f4e2062f1ff486f6c470148ffc975ee', /^Port \w+: loads and stores share a limit$/, 'a 256-bit store and a 512-bit load'],
  ['ICX', 'c5eb587608c5eb587608420f131ccf48ffc975ec', /^Port [01]: the multiply-add units share a limit with loads and stores$/, 'additions with loads, and a store'],
  ['ICX', '4883c7014883c701c44293f6e6c44293f6e648ffc975e9', /^Port [15]: its result would collide with another on this port$/, 'additions and MULX'],
  ['ADL-P', '41f7f348ffc975f8', /^Port 1: the (divide before still occupies the port|divider is busy)$/, 'DIV'],
  ['ZEN3', '410f92c04d39e37400410f92c14d39eb740048ffc975e9', /^BR: ALU3 took a uop that needs both$/, 'SETC and two branches'],
  ['ADL-P', WB, /^Port 1: its result would collide with another on this port$/, 'additions and POPCNT']])) {
  const m = await modelOf(hex, arch), got = new Map();
  for (let c = 100; c < m.nCycles - 100; c++) for (let p = 0; p < m.ports.length; p++) {
    if (!idleWhy(m, p, c)?.ready.length) continue;
    const k = `${m.ports[p].name}: ${/not dispatched: ([^·;]*)/.exec(idleText(m, [p], c))?.[1].trim() ?? 'no reason'}`;
    got.set(k, (got.get(k) ?? 0) + 1);
  }
  check(got.size > 0 && [...got.keys()].every((k) => re.test(k)), `${arch}, ${what}: the reason`, JSON.stringify([...got]));
}
console.log(`${count} idle port checks, ${failed} failed`);
process.exit(failed ? 1 : 0);
