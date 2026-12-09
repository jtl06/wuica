// trace.js buildModel (numeric keys, with the string keys as the fallback for traces whose ids do not fit them) against
// the model as it was made before (string keys only: the oracle, copied below from web/js/trace.js as of 61f9e28, not
// shipped). The models must be deep-equal, and in the same key order, on (the real module: web/dist, else target/):
//  1. the page's examples (the basic, classic and showcase menus: 14): by default each example on two CPUs (one of them at
//     500 cycles, the other at 1,000; the SHA-256 showcase on one, at 500), all 16 CPUs among them; in full every example on
//     all 16 CPUs at 500 and 1,000 cycles;
//  2. three real loops from the development set (16, 114 and 616 bytes): by default on SKL and ADL-E at 1,000 cycles; in
//     full also at 500 and 2,000;
//  3. every 20th trace of the simulation fixtures (if present): by default the first 10 of each set;
//  4. constructed traces (always all of them): ids beyond what the numeric keys can hold, ids that are not integers, missing
//     or negative, duplicated events; these must take the fallback (idRanges null), and large ids that fit must not.
// The default (about 5 s) is the gate. The full corpus (about 40 s):
//   WUICA_TRACE_MODEL_ALL=1 node tests-js/web_trace_model.mjs
// is to be run whenever buildModel (web/js/trace.js) changes (docs/PORTING.md, "Checks").
//   node tests-js/web_trace_model.mjs [EVERY_NTH_FIXTURE=20]
import fs from 'node:fs';
import zlib from 'node:zlib';
import readline from 'node:readline';
import assert from 'node:assert';
import { buildModel, relevantRounds, idRanges } from '../web/js/trace.js';
import { EXAMPLES, CLASSIC_EXAMPLES, SHOWCASE_EXAMPLES } from '../web/js/examples.js';
import { WasmEngine, makeRequest } from '../web/js/engine.js';
import { enginePath } from './dist-files.mjs';
import { tableBytes } from './tables.mjs';

let failed = 0, count = 0;
function check(cond, what, detail = '') { count++; if (!cond) { failed++; console.log(`FAIL ${what}${detail ? ': ' + String(detail).slice(0, 1500) : ''}`); } return cond; }
const root = new URL('../', import.meta.url);
const every = Number(process.argv[2] || 20);
const ALL = !!process.env.WUICA_TRACE_MODEL_ALL && process.env.WUICA_TRACE_MODEL_ALL !== '0';

// ---- the oracle: buildModel before the numeric keys (61f9e28), unchanged ------------------------------------------------
function list(v) { return Array.isArray(v) ? v : []; }
const lamKey = (r) => `${r.rnd}/${r.instrID}/${r.lamUopID}`;
const fusedKey = (r) => `${r.rnd}/${r.instrID}/${r.lamUopID}/${r.fUopID}`;
const uopKey = (r) => `${r.rnd}/${r.instrID}/${r.lamUopID}/${r.fUopID ?? '-'}/${r.uopID ?? '-'}`;

// trace: the `trace` of a response (as web/js/trace.js buildModel at 61f9e28)
function oracleBuildModel(trace, { portNames = null, retireWidth = null, issueDispatchDelay = null } = {}) {
  if (!trace || !Array.isArray(trace.cycles) || !Array.isArray(trace.instructions)) throw new Error('not a trace');
  const params = trace.parameters ?? {};
  const instructions = trace.instructions;
  const nInstr = instructions.length;

  // labels: a macro-fused branch has no uops of its own; it is shown with the instruction it is fused with
  const labels = instructions.map((x, i) => {
    let s = String(x.asm ?? `instruction ${i}`);
    if (x.macroFusedWithNextInstr && instructions[i + 1]) s += ` + ${instructions[i + 1].asm}`;
    return s;
  });

  const iq = new Map(), lams = new Map(), fused = new Map(), unfused = new Map();
  const obj = (m, k, init) => { let o = m.get(k); if (!o) { o = init(); m.set(k, o); } return o; };
  const lamOf = (r) => obj(lams, lamKey(r), () => ({ rnd: r.rnd, instrID: r.instrID, lamUopID: r.lamUopID, kind: r.regMergeUop ? 'regMerge' : r.stackSyncUop ? 'stackSync' : 'instr', idq: null, source: null }));
  const fusedOf = (r) => { lamOf(r); return obj(fused, fusedKey(r), () => ({ ...r, issued: null, retired: null, retireIdx: null, idqOut: null, n: 0 })); };
  const uopOf = (r) => { fusedOf(r); return obj(unfused, uopKey(r), () => ({ rs: null, ready: null, dispatched: null, port: null, executed: null, deps: [] })); };

  const nCycles = trace.cycles.length;
  const portIds = Array.isArray(params.allPorts) ? params.allPorts.map(String) : [];
  const portIndex = new Map(portIds.map((p, i) => [p, i]));
  const dispatchedAt = []; // per port: Int32Array(nCycles), the uop's key until resolved, -1 if none
  const portKeys = [];
  for (const cy of trace.cycles) {
    const c = cy.cycle;
    for (const r of list(cy.addedToIQ)) obj(iq, `${r.rnd}/${r.instr}`, () => ({ in: null, out: null })).in = c;
    for (const r of list(cy.removedFromIQ)) obj(iq, `${r.rnd}/${r.instr}`, () => ({ in: null, out: null })).out = c;
    for (const r of list(cy.addedToIDQ)) { const l = lamOf(r); l.idq = c; l.source = r.source ?? null; }
    for (const r of list(cy.removedFromIDQ)) fusedOf(r).idqOut = c;
    for (const r of list(cy.addedToRB)) fusedOf(r).issued = c;
    list(cy.removedFromRB).forEach((r, i) => { const f = fusedOf(r); f.retired = c; f.retireIdx = i; });
    for (const r of list(cy.addedToRS)) { const u = uopOf(r); u.rs = c; u.deps = list(r.dependsOn).map(uopKey); }
    for (const r of list(cy.readyForDispatch)) uopOf(r).ready = c;
    for (const [name, r] of Object.entries(cy.dispatched ?? {})) {
      const p = name.startsWith('Port') ? name.slice(4) : name;
      const u = uopOf(r); u.dispatched = c; u.port = p;
      if (!portIndex.has(p)) { portIndex.set(p, portIds.length); portIds.push(p); }
      portKeys.push([portIndex.get(p), c, uopKey(r)]);
    }
    for (const r of list(cy.executed)) uopOf(r).executed = c;
  }

  // the rows: every unfused uop; a fused uop without unfused uops, and a laminated uop that was never issued,
  // get a row of their own
  const rowsOfFused = new Map();
  for (const k of unfused.keys()) {
    const fk = k.slice(0, k.lastIndexOf('/'));
    obj(rowsOfFused, fk, () => []).push(k);
  }
  const fusedOfLam = new Map();
  for (const [fk, f] of fused) obj(fusedOfLam, lamKey(f), () => []).push(fk);

  const uops = [];
  const depKeys = new Map(); // uop -> the keys of the uops it depends on (not part of the model: it is posted to the page)
  const push = (lam, f, u, key) => {
    const ii = iq.get(`${lam.rnd}/${lam.instrID}`);
    const row = {
      key, rnd: lam.rnd, instrID: lam.instrID, lamUopID: lam.lamUopID, fUopID: f ? f.fUopID : null, uopID: u ? Number(key.slice(key.lastIndexOf('/') + 1)) : null,
      kind: lam.kind, source: lam.source,
      iq: lam.kind === 'instr' && ii ? ii.in : null,
      idq: lam.idq, issued: f ? f.issued : null, retired: f ? f.retired : null, retireIdx: f ? f.retireIdx : null,
      ready: u ? u.ready : null, dispatched: u ? u.dispatched : null, port: u ? u.port : null, executed: u ? u.executed : null,
      inRS: !!(u && u.rs !== null),
      deps: [], users: [], n: 0, of: 0,
    };
    uops.push(row);
    if (u) depKeys.set(row, u.deps);
  };
  for (const lam of lams.values()) {
    const fks = fusedOfLam.get(lamKey(lam));
    if (!fks) { push(lam, null, null, `${lamKey(lam)}/-/-`); continue; }
    for (const fk of fks) {
      const f = fused.get(fk);
      const ks = rowsOfFused.get(fk);
      if (!ks) { push(lam, f, null, `${fk}/-`); continue; }
      for (const k of ks) push(lam, f, unfused.get(k), k);
    }
  }
  const num = (v) => (v === null ? -1 : v);
  uops.sort((a, b) => a.rnd - b.rnd || a.instrID - b.instrID || a.lamUopID - b.lamUopID || num(a.fUopID) - num(b.fUopID) || num(a.uopID) - num(b.uopID));
  const index = new Map(uops.map((u, i) => [u.key, i]));
  for (let i = 0; i < uops.length; i++) {
    const u = uops[i];
    u.deps = (depKeys.get(u) ?? []).map((k) => index.get(k) ?? -1).filter((j) => j >= 0);
    for (const j of u.deps) uops[j].users.push(i);
  }
  // uop n of m within its group (an instruction instance's own uops, or its merge / sync uops)
  for (let i = 0; i < uops.length;) {
    let j = i;
    const same = (a, b) => a.rnd === b.rnd && a.instrID === b.instrID && a.kind === b.kind;
    while (j < uops.length && same(uops[j], uops[i])) j++;
    for (let k = i; k < j; k++) { uops[k].n = k - i + 1; uops[k].of = j - i; }
    i = j;
  }

  // dispatches per port and cycle (the uop index, -1 for none), and prefix sums for the zoomed-out strips
  for (let p = 0; p < portIds.length; p++) dispatchedAt.push(new Int32Array(nCycles).fill(-1));
  for (const [p, c, k] of portKeys) if (c >= 0 && c < nCycles) dispatchedAt[p][c] = index.get(k) ?? -1;
  const prefix = dispatchedAt.map((a) => {
    const s = new Int32Array(nCycles + 1);
    for (let c = 0; c < nCycles; c++) s[c + 1] = s[c] + (a[c] >= 0 ? 1 : 0);
    return s;
  });
  const ports = portIds.map((id, i) => ({ id, name: portNames?.[id] ?? `Port ${id}`, short: portNames?.[id] ?? id, used: prefix[i][nCycles] }));

  let nRounds = 0;
  for (const u of uops) nRounds = Math.max(nRounds, u.rnd + 1);
  const model = { params, instructions, labels, uops, index, ports, dispatchedAt, prefix, nCycles, nRounds, nInstr,
    retireWidth: retireWidth ?? ((params.issueWidth ?? 4) > 4 ? 8 : 4), issueDispatchDelay: issueDispatchDelay ?? 0 };
  model.relevant = relevantRounds(model);
  return model;
}

// ---- the comparison --------------------------------------------------------------------------------------------------
// deep-equal (Maps, typed arrays, NaN) and the same order of keys and entries (as JSON, Maps and typed arrays as arrays)
const ordered = (m) => JSON.stringify(m, (k, v) => (v instanceof Map ? [...v] : ArrayBuffer.isView(v) ? Array.from(v) : Number.isNaN(v) ? 'NaN' : v));
const paths = { numbers: 0, strings: 0 };
function same(what, trace, opts = {}, wantPath = null) {
  let want, got;
  try { want = oracleBuildModel(trace, opts); } catch (e) { want = e; }
  try { got = buildModel(trace, opts); } catch (e) { got = e; }
  const path = !Array.isArray(trace?.cycles) || !Array.isArray(trace?.instructions) ? 'none' : idRanges(trace) ? 'numbers' : 'strings';
  if (path !== 'none') paths[path]++;
  if (wantPath) check(path === wantPath, `${what}: made with ${wantPath} keys`, path);
  if (want instanceof Error || got instanceof Error) return check(want instanceof Error && got instanceof Error && want.message === got.message, `${what}: the same error`, `${want?.message ?? 'model'} / ${got?.message ?? 'model'}`);
  let deep = true, detail = '';
  try { assert.deepStrictEqual(got, want); } catch (e) { deep = false; detail = e.message.slice(0, 1200); }
  return check(deep && ordered(got) === ordered(want), `${what}: the same model`, detail || 'the order of keys or entries differs');
}

// ---- the real module ---------------------------------------------------------------------------------------------------
const dist = new URL('web/dist/', root);
const wasmFile = fs.existsSync(new URL('manifest.json', dist)) ? enginePath(dist.pathname, 'wuica_wasm.wasm') : new URL('target/wasm32-unknown-unknown/release/wuica_wasm.wasm', root);
if (!fs.existsSync(wasmFile)) { console.log('the analyzer is not built (web/build.sh or ./build-wasm.sh)'); process.exit(1); }
const engine = await WasmEngine.create(fs.readFileSync(wasmFile));
const uarchBytes = fs.readFileSync(new URL('data/uarch.json', root));
await engine.loadUarch(uarchBytes);
const configs = JSON.parse(new TextDecoder().decode(uarchBytes)).configs;
const CPUS = Object.keys(configs).filter((k) => !k.includes('_'));
const loaded = new Set();
async function trace(arch, hex, options) {
  const name = configs[arch].name;
  if (!loaded.has(name)) { await engine.loadArch(name, tableBytes(name)); loaded.add(name); }
  const r = await engine.analyze(makeRequest(hex, arch, { ...options, includeTrace: true }));
  if (r.error) throw new Error(`${arch}: ${r.error}`);
  return r.trace;
}
const optsOf = (arch) => ({ portNames: configs[arch].portNames ?? null, retireWidth: configs[arch].retireWidth ?? null, issueDispatchDelay: configs[arch].issueDispatchDelay ?? null });

// 1. the examples: in full on every CPU at both windows; by default example k on CPUs 2k and 2k + 1 (of 16), one at each
// window, and the showcase (2,949 instructions) once
let n1 = 0;
const examples = [...EXAMPLES, ...CLASSIC_EXAMPLES, ...SHOWCASE_EXAMPLES];
const exampleRuns = ALL
  ? examples.flatMap((ex) => CPUS.flatMap((arch) => [500, 1000].map((minCycles) => [ex, arch, minCycles])))
  : examples.flatMap((ex, k) => (SHOWCASE_EXAMPLES.includes(ex) ? [[ex, CPUS[(2 * k) % CPUS.length], 500]]
    : [[ex, CPUS[(2 * k) % CPUS.length], 500], [ex, CPUS[(2 * k + 1) % CPUS.length], 1000]]));
for (const [ex, arch, minCycles] of exampleRuns) {
  same(`example ${ex.id} ${arch} ${minCycles}`, await trace(arch, ex.hex, { minCycles }), optsOf(arch), 'numbers');
  n1++;
}
check(CPUS.length === 16, 'the 16 CPUs', CPUS.join());
check(examples.every((ex) => exampleRuns.some(([e]) => e === ex)) && CPUS.every((a) => exampleRuns.some(([, b]) => b === a)), 'every example, and every CPU, among the compared traces', JSON.stringify(exampleRuns.map(([e, a, w]) => `${e.id} ${a} ${w}`)));

// 2. three real loops (the 16-byte loop, the median and the 90th percentile of the development set by length)
const LOOPS = [
  ['memset (16 bytes)', '0f11004883c0200f1140f04839c875f0', 48],
  ['siphash (114 bytes)', '488b0a4d01d349c1c20d4883c2084d31da49c1c3204831c84801c348c1c0104831d84c01d349c1c2114901c348c1c0154931da4c31d848c1c3204d01d34801c349c1c20d48c1c0104d31da49c1c3204831d84c01d349c1c2114901c348c1c0154931da4c31d848c1c3204931cb4839fa758e', 32],
  ['sha256-shani (616 bytes)', 'c5fa6f26c5797ff1c5f96fd74883c640c5fa6f76d0c5fa6f6ee0c4c25900e0c5fa6f5ef0c591fec4c4c24900f0c4c25100e80f38cbcfc5f970c00ec4c26100d80f38cbd1c599fec60f38cce6c463610ffd040f38cbcac5f970c00e0f38cbd1c4c159fee7c5a1fec50f38cde30f38cbcac5f970c00ec463590ffb040f38cbd10f38ccf5c5a9fec3c4c149fef70f38cceb0f38cbcac5f970c00e0f38cdf40f38cbd1c4c159fec10f38ccdcc463490ffc040f38cbcac5f970c00e0f38cbd1c4c151feef0f38cce6c5c9fe0592ec1e000f38cdeec463510ffe040f38ccf50f38cbcac5f970c00ec4c161fedf0f38cbd1c5d1fe057aec1e000f38cdddc463610ffd040f38cceb0f38cbcac5f970c00ec4c159fee70f38cbd1c5e1fe0562ec1e000f38cde3c463590ffb040f38ccdc0f38cbcac5f970c00ec4c149fef70f38cbd1c5d9fe054aec1e000f38cdf4c463490ffc040f38cce60f38cbcac5f970c00ec4c151feef0f38cbd1c5c9fe0532ec1e000f38cdeec463510ffe040f38ccf50f38cbcac5f970c00ec4c161fedf0f38cbd1c5d1fe051aec1e000f38cdddc463610ffd040f38cceb0f38cbcac5f970c00ec4c159fee70f38cbd1c5e1fe0502ec1e000f38cde3c463590ffb040f38ccdc0f38cbcac5f970c00ec4c149fef70f38cbd1c5d9fe05eaeb1e000f38cdf4c4e3490fe4040f38cbcac5f970c00ec5d1feec0f38cbd1c5c9fe05d7eb1e000f38cdeec5d1fe25dbeb1e00c4e3510ff6040f38cbcac5f970c00ec5e1fede0f38cbd1c5f96fc40f38cddd0f38cbcac5f970c40e0f38cbd1c5e1fe05b7eb1e000f38cbcac5f970c00e0f38cbd1c44171fef6c5e9feff4839d60f8598fdffff', 48],
];
let n2 = 0;
for (const arch of ['SKL', 'ADL-E']) for (const [name, hex, alignmentOffset] of LOOPS) for (const minCycles of ALL ? [500, 1000, 2000] : [1000]) {
  same(`${name} ${arch} ${minCycles}`, await trace(arch, hex, { minCycles, alignmentOffset }), optsOf(arch), 'numbers');
  n2++;
}

// 3. the reference's traces
let n3 = 0, ii = 0;
for (const set of ['sim_fixtures', 'extra_sim_fixtures'].filter((s) => fs.existsSync(new URL(`fixtures/generated/${s}.jsonl.gz`, root)))) {
  const rl = readline.createInterface({ input: fs.createReadStream(new URL(`fixtures/generated/${set}.jsonl.gz`, root)).pipe(zlib.createGunzip()), crlfDelay: Infinity });
  let inSet = 0;
  for await (const line of rl) {
    if (!ALL && inSet >= 10) { rl.close(); break; } // (by default the first 10 of each set)
    if (!line.includes('"json"') || ii++ % every) continue;
    inSet++;
    const c = JSON.parse(line);
    if (!c.json) continue;
    same(`${set} ${c.file} ${c.arch} ${JSON.stringify(c.options)}`, typeof c.json === 'string' ? JSON.parse(c.json) : c.json, optsOf(c.arch.split('_')[0] in configs ? c.arch : 'SKL'));
    n3++;
  }
}

// 4. constructed traces, from a real one (merge and stack-sync uops, the LSD, eliminated moves: HSW)
const base = await trace('HSW', '88c38ac4b4014801d84889c35058ffc875ef', { minCycles: 200 });
// (a second one with predecode events: the LSD's uops have none)
const withIQ = await trace('SKL', '88c38ac4b4014801d84889c35058', { minCycles: 200 }); // (unrolled: from the legacy decoders)
check(base.cycles.some((c) => c.addedToRS?.some((r) => r.dependsOn?.length)) && withIQ.cycles.some((c) => c.addedToIQ?.length), 'constructed: the base traces have dependencies and predecode events');
const copy = (b = base) => structuredClone(b);
const records = (t) => t.cycles.flatMap((cy) => [...['addedToIDQ', 'removedFromIDQ', 'addedToRB', 'removedFromRB', 'addedToRS', 'readyForDispatch', 'executed'].flatMap((k) => cy[k] ?? []),
  ...Object.values(cy.dispatched ?? {}), ...(cy.addedToRS ?? []).flatMap((r) => r.dependsOn ?? [])]);
const edit = (f, b = base) => { const t = copy(b); f(t); return t; };
same('constructed: the base trace', base, optsOf('HSW'), 'numbers');
// large ids that still fit: the laminated, fused and unfused ids of every event moved up by 1,000, rounds by 10^6
same('constructed: large ids that fit', edit((t) => { for (const r of records(t)) { r.lamUopID += 100; if (r.fUopID !== undefined) r.fUopID += 100; if (r.uopID !== undefined) r.uopID += 100; r.rnd += 1e4; } for (const cy of t.cycles) for (const r of [...(cy.addedToIQ ?? []), ...(cy.removedFromIQ ?? [])]) r.rnd += 1e4; }, withIQ), {}, 'numbers');
// keys beyond exact numbers (rnd · instructions · lamUopIDs · fUopIDs · uopIDs > 2^53): the fallback, the same model
same('constructed: ids beyond the numeric keys', edit((t) => { for (const r of records(t)) { r.lamUopID += 2 ** 20; if (r.uopID !== undefined) r.uopID += 2 ** 20; r.rnd += 2 ** 20; } }), {}, 'strings');
same('constructed: one id beyond the numeric keys', edit((t) => { const r = records(t).find((x) => x.uopID !== undefined); r.uopID = Number.MAX_SAFE_INTEGER; }), {}, 'strings');
same('constructed: an id that is not an integer', edit((t) => { records(t)[3].lamUopID = 1.5; }), {}, 'strings');
same('constructed: an id that is a string', edit((t) => { records(t)[5].instrID = '1'; }), {}, 'strings');
same('constructed: a negative round', edit((t) => { records(t)[7].rnd = -1; }), {}, 'strings');
same('constructed: a dispatch without uopID', edit((t) => { const cy = t.cycles.find((c) => c.dispatched && Object.keys(c.dispatched).length); delete Object.values(cy.dispatched)[0].uopID; }), {}, 'strings');
same('constructed: a dependency without fUopID', edit((t) => { const r = t.cycles.flatMap((c) => c.addedToRS ?? []).find((x) => x.dependsOn?.length); delete r.dependsOn[0].fUopID; }), {}, 'strings');
same('constructed: an instance id beyond the instructions', edit((t) => { const cy = t.cycles.find((c) => c.addedToIQ?.length); cy.addedToIQ[0].instr = 999; }, withIQ), {}, 'numbers');
same('constructed: the base trace with predecode events', withIQ, optsOf('SKL'), 'numbers');
same('constructed: duplicated events', edit((t) => { for (const cy of t.cycles) for (const k of ['addedToRS', 'executed', 'removedFromRB']) if (cy[k]) cy[k] = [...cy[k], ...cy[k]]; }), {}, 'numbers');
same('constructed: a cycle that is not an object', edit((t) => { t.cycles.push(null); }), {}, 'strings');
same('constructed: dispatched that is not an object', edit((t) => { t.cycles[5].dispatched = 7; }), {}, 'strings');
same('constructed: no cycles', { parameters: {}, instructions: base.instructions, cycles: [] }, {}, 'numbers');
same('constructed: not a trace', { cycles: [] });

console.log(`${ALL ? 'full corpus' : 'default (WUICA_TRACE_MODEL_ALL=1: the full corpus)'}; compared: ${n1} example traces, ${n2} loop traces, ${n3} fixture traces and the constructed ones; ${paths.numbers} on the numeric path, ${paths.strings} on the string path`);
console.log(`${count} trace model checks, ${failed} failed`);
process.exit(failed ? 1 : 0);
