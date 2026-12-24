// Profiles the WebAssembly module as Node runs it (the npm package and the API server; Chrome has the same engine), on the development
// half of the third set of real loops (never the held-out half): time per loop, a table of functions, and a .cpuprofile file for
// Chrome's DevTools (Performance, "Load profile"). Needs ./build-wasm.sh and web/build.sh.
//   node tools/profile-wasm.mjs [ARCH=ZEN3] [EVERY_NTH=1] [WASM=target/wasm32-unknown-unknown/release/wuica_wasm.debug.wasm]
import fs from 'node:fs'; import zlib from 'node:zlib'; import inspector from 'node:inspector/promises';
import { tablePath } from '../tests-js/dist-files.mjs';
const arch = process.argv[2] || 'ZEN3', every = Number(process.argv[3] || 1);
const wasm = process.argv[4] || 'target/wasm32-unknown-unknown/release/wuica_wasm.debug.wasm';
const { instance } = await WebAssembly.instantiate(fs.readFileSync(wasm), {});
const e = instance.exports, enc = new TextEncoder(), dec = new TextDecoder();
function request(fn, ...args) {
  const bufs = args.map(s => { const b = typeof s === 'string' ? enc.encode(s) : s; const p = e.wuica_alloc(b.length); new Uint8Array(e.memory.buffer, p, b.length).set(b); return [p, b.length]; });
  const n = e[fn](...bufs.flat());
  const out = JSON.parse(dec.decode(new Uint8Array(e.memory.buffer, e.wuica_result_ptr(), n)));
  for (const [p, l] of bufs) e.wuica_free(p, l);
  return out;
}
const uarch = fs.readFileSync('data/uarch.json', 'utf8');
request('wuica_load_uarch', uarch);
const table = JSON.parse(uarch).configs?.[arch]?.name ?? arch;
const loaded = request('wuica_load_arch_bin', table, zlib.gunzipSync(fs.readFileSync(tablePath('web/dist', table))));
if (!loaded.ok) throw new Error(JSON.stringify(loaded));
const loops = zlib.gunzipSync(fs.readFileSync('fixtures/real_loops3.jsonl.gz')).toString().trim().split('\n').map(l => JSON.parse(l))
  .filter(r => r.set === 'realloops3-dev').filter((_, i) => i % every === 0)
  .map(r => JSON.stringify({ hex: r.hex, arch, alignmentOffset: r.alignmentOffset ?? 0 }));
const run = () => { let bad = 0; for (const l of loops) if (request('wuica_analyze', l).tp === undefined) bad++; return bad; };
// the first run compiles the module's functions with the optimizing compiler; it is not measured
const bad = run();
if (bad) throw new Error(`${bad} of ${loops.length} loops failed`);
const session = new inspector.Session();
session.connect();
await session.post('Profiler.enable');
await session.post('Profiler.setSamplingInterval', { interval: 500 });
const t0 = performance.now(); run(); const ms = performance.now() - t0;
await session.post('Profiler.start'); run();
const { profile } = await session.post('Profiler.stop');
const out = `target/profile/wasm-${arch}.cpuprofile`;
fs.mkdirSync('target/profile', { recursive: true });
fs.writeFileSync(out, JSON.stringify(profile));
// the path in a mangled Rust name (v0): its identifiers, without the disambiguators and the generic arguments' types
const strip = (name) => {
  if (!name.startsWith('_R')) return name;
  const path = [];
  for (let i = 2; i < name.length;) {
    if (/[1-9]/.test(name[i])) { const m = /^(\d+)_?/.exec(name.slice(i)); i += m[0].length; path.push(name.substr(i, +m[1])); i += +m[1]; }
    else if (name[i] === 's' || name[i] === 'B') { const k = name.indexOf('_', i); if (k < 0) break; i = k + 1; }
    else if (name[i] === 'I' && path.length > 2) break;
    else i++;
  }
  return path.filter((x, k) => x && x !== path[k - 1]).join('::').replace('wuica_core::', '');
};
const self = new Map(); let total = 0;
for (const n of profile.nodes) { const f = strip(n.callFrame.functionName) || '?'; self.set(f, (self.get(f) || 0) + n.hitCount); total += n.hitCount; }
console.log(`${arch}, ${loops.length} loops, Node ${process.version}: ${(ms / loops.length).toFixed(3)} ms per loop (${total} samples)`);
for (const [f, k] of [...self].sort((a, b) => b[1] - a[1]).slice(0, 25)) console.log(`  ${(100 * k / total).toFixed(1).padStart(5)}%  ${f.slice(0, 110)}`);
console.log(`\n  ${out}`);
