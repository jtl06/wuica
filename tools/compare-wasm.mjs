// Compares builds of the WebAssembly module on the development half of the third set of real loops (never the held-out half):
// whether every response is the same, and the time. The layout of the module's memory makes the same module up to 10 % faster or
// slower from one process to the next, so each build runs in several processes; one process of every build runs at the same time.
// Every loop is analyzed once: a repeated loop finds the allocator's free lists in the order it needs, which no user's loop does.
// Needs web/build.sh.
//   node tools/compare-wasm.mjs [--arch ZEN3] [--processes 8] BEFORE.wasm AFTER.wasm [AFTER2.wasm ...]
import fs from 'node:fs'; import zlib from 'node:zlib'; import path from 'node:path'; import { fork } from 'node:child_process'; import { createHash } from 'node:crypto';
import { tablePath } from '../tests-js/dist-files.mjs';
const args = process.argv.slice(2), option = (name, value) => { const i = args.indexOf(`--${name}`); return i < 0 ? value : args.splice(i, 2)[1]; };
const arch = option('arch', 'ZEN3'), processes = Number(option('processes', 8));

/** one process: every third loop while V8 compiles, then the time of the others */
async function measure(file) {
  const uarch = fs.readFileSync('data/uarch.json', 'utf8'), table = JSON.parse(uarch).configs[arch].name;
  const e = (await WebAssembly.instantiate(fs.readFileSync(file), {})).instance.exports;
  const enc = new TextEncoder();
  const call = (fn, ...values) => {
    const bufs = values.map(s => { const b = typeof s === 'string' ? enc.encode(s) : s; const p = e.wuica_alloc(b.length); new Uint8Array(e.memory.buffer, p, b.length).set(b); return [p, b.length]; });
    const n = e[fn](...bufs.flat());
    for (const [p, l] of bufs) e.wuica_free(p, l);
    return new Uint8Array(e.memory.buffer, e.wuica_result_ptr(), n);
  };
  call('wuica_load_uarch', uarch);
  const loaded = new TextDecoder().decode(call('wuica_load_arch_bin', table, zlib.gunzipSync(fs.readFileSync(tablePath('web/dist', table)))));
  if (!JSON.parse(loaded).ok) throw new Error(`${file}: ${loaded}`);
  const loops = zlib.gunzipSync(fs.readFileSync('fixtures/real_loops3.jsonl.gz')).toString().trim().split('\n').map(l => JSON.parse(l))
    .filter(r => r.set === 'realloops3-dev').map(r => JSON.stringify({ hex: r.hex, arch, alignmentOffset: r.alignmentOffset ?? 0 }));
  const hashes = [], times = [0, 0], counts = [0, 0];
  for (const warm of [true, false]) {
    loops.forEach((l, i) => {
      if ((i % 3 === 0) !== warm) return;
      const t = performance.now(), r = call('wuica_analyze', l);
      times[+warm] += performance.now() - t; counts[+warm]++;
      hashes[i] = createHash('sha1').update(r).digest('base64');
    });
  }
  return { ms: times[0] / counts[0], warmup: times[1] / counts[1], hashes, memory: e.memory.buffer.byteLength / 1e6 };
}

if (process.send) {
  process.send(await measure(args[0]));
  process.disconnect();
} else {
  if (args.length < 2) { console.error('usage: node tools/compare-wasm.mjs [--arch A] [--processes N] BEFORE.wasm AFTER.wasm ...'); process.exit(2); }
  const child = (file) => new Promise((resolve, reject) => {
    const c = fork(process.argv[1], ['--arch', arch, file]);
    c.on('message', resolve); c.on('exit', (code) => code && reject(new Error(`${file}: exit code ${code}`)));
  });
  const runs = args.map(() => []);
  for (let i = 0; i < processes; i++) (await Promise.all(args.map(child))).forEach((r, k) => runs[k].push(r));
  const sorted = (k, f) => runs[k].map(f).sort((x, y) => x - y), median = (v) => (v[(v.length - 1) >> 1] + v[v.length >> 1]) / 2;
  console.log(`${arch}, ${processes} processes per build; ms per loop: median (fastest to slowest process)`);
  args.forEach((file, k) => {
    const different = runs[0][0].hashes.filter((h, i) => h !== runs[k][0].hashes[i]).length;
    if (different) process.exitCode = 1;
    const show = (f) => { const v = sorted(k, f), base = median(sorted(0, f)); return `${median(v).toFixed(3)} (${v[0].toFixed(3)} to ${v.at(-1).toFixed(3)}) ${k ? `${(100 * (median(v) / base - 1)).toFixed(1)} %`.padStart(7) : '       '}`; };
    console.log(`  ${path.basename(file).padEnd(22)} ${show(r => r.ms)}   while V8 compiles ${show(r => r.warmup)}   ${runs[k][0].memory.toFixed(0)} MB   ${different ? `RESPONSES DIFFER on ${different} loops` : 'same responses'}`);
  });
}
