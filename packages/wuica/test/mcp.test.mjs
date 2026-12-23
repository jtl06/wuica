import test, { after, before } from 'node:test';
import assert from 'node:assert/strict';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';

const DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const HEX = '4801d84801c349ffcf75f5';
const ASM = 'top:\n  add rax, rbx\n  add rbx, rax\n  dec r15\n  jnz top\n';

let client;
before(async () => {
  client = new Client({ name: 'wuica-test', version: '0.0.0' });
  await client.connect(new StdioClientTransport({ command: process.execPath, args: [path.join(DIR, 'bin/wuica.js'), 'mcp'], stderr: 'pipe' }));
});
after(async () => { await client?.close(); });

const call = async (name, args) => {
  const r = await client.callTool({ name, arguments: args });
  let json = null;
  try { json = JSON.parse(r.content[0].text); } catch { /* text */ }
  return { ...r, json };
};

test('initialize: server info and instructions', () => {
  assert.equal(client.getServerVersion().name, 'wuica');
  assert.match(client.getInstructions(), /cycles per iteration/);
});

test('tools/list', async () => {
  const { tools } = await client.listTools();
  assert.deepEqual(tools.map((t) => t.name).sort(), ['analyze', 'assemble', 'compare_archs', 'diff_blocks', 'list_archs', 'list_loops', 'what_if']);
  const analyze = tools.find((t) => t.name === 'analyze');
  assert.match(analyze.description, /cycles per iteration/);
  assert.match(analyze.description, /L1/);
  assert.match(analyze.description, /prototype/);
  assert.ok(analyze.inputSchema.properties.options.properties.minIterations);
  for (const k of ['source', 'hex', 'arch', 'syntax', 'options', 'format']) assert.ok(analyze.inputSchema.properties[k], k);
});

test('analyze (source, SKL)', async () => {
  const r = await call('analyze', { source: ASM, arch: 'SKL' });
  assert.equal(r.isError, undefined);
  assert.equal(r.json.code, 0);
  assert.equal(r.json.tp, 2);
  assert.equal(r.json.arch, 'SKL');
  assert.equal(r.json.name, 'Skylake');
  assert.equal(r.json.year, 2015);
  assert.equal(r.json.mode, 'loop');
  assert.deepEqual(r.json.bottlenecks, ['Dependencies']);
  assert.ok(r.json.limits.some((l) => l.name === 'Dependencies' && l.tp === 2));
  assert.equal(r.json.hex, HEX);
  assert.equal(r.json.instructions.length, 4);
  assert.equal(r.json.instructions[0].instr, 'add rax, rbx');
  assert.equal(r.json.instructions[0].bytes, '4801d8');
  assert.ok(r.json.instructions[0].ports['Port 0'] > 0);
  assert.equal(r.json.instructions[3].notes, 'M');
  assert.match(r.content[1].text, /^Throughput \(in cycles per iteration\): 2\.00/);
});

test('analyze, compare_archs, diff_blocks: the chain through memory (store to load) that sets tp', async () => {
  const MEM = 'top:\n  mov rax, [rsp+8]\n  add rax, 1\n  mov [rsp+8], rax\n  dec rcx\n  jnz top\n';
  const r = await call('analyze', { source: MEM, arch: 'SKL', format: 'json' });
  assert.equal(r.json.tp, 6);
  const [c] = r.json.insights.memoryChains;
  assert.equal(c.cycles, 6);
  assert.equal(c.address, '[rsp+0x8]');
  assert.deepEqual(c.instructions.map((x) => [r.json.instructions[x.index].instr, x.latency]), [['mov rax, qword ptr [rsp+0x8]', 4], ['add rax, 0x1', 1], ['mov qword ptr [rsp+0x8], rax', 1]]);
  const cmp = await call('compare_archs', { source: MEM, archs: ['ZEN3', 'SKL'] });
  assert.deepEqual(cmp.json.results.map((x) => [x.arch, x.memoryChains?.[0].address]), [['ZEN3', undefined], ['SKL', '[rsp+0x8]']]);
  const d = await call('diff_blocks', { arch: 'SKL', a: { source: MEM }, b: { source: ASM } });
  assert.equal(d.json.a.memoryChains[0].cycles, 6);
  assert.equal(d.json.b.memoryChains, undefined);
});

test('what_if: every variant against analyses of the library', async () => {
  const { createWuica } = await import('../lib/index.js');
  const w = await createWuica({ threads: 1 });
  const r = await call('what_if', { source: ASM, arch: 'SKL' });
  assert.equal(r.isError, undefined);
  assert.equal(r.json.code, 0);
  assert.equal(r.json.tp, 2);
  assert.deepEqual(r.json.variants.map((v) => v.id), ['unroll2', 'unroll4', 'unroll8', 'acc2', 'acc3', 'acc4', 'acc8', 'simpleFrontEnd', 'noMacroFusion', 'noMicroFusion', 'nochain']);
  // rax += rbx; rbx += rax (Fibonacci) is no sum of independent values: no accumulators, and why
  for (const v of r.json.variants.filter((x) => /^acc/.test(x.id))) assert.match(v.error, /^the chain cannot be split: /);
  assert.equal(r.json.accumulators, undefined);
  // N accumulators: the chain's xmm0 and xmm1 renamed in each copy: per original iteration below the base
  const sum = await call('what_if', { source: 'top:\n  vaddss xmm1, xmm0, [rdi]\n  vaddss xmm0, xmm1, [rdi+4]\n  add rdi, 8\n  dec r15\n  jnz top\n', arch: 'SKL' });
  const acc2 = sum.json.variants.find((x) => x.id === 'acc2');
  assert.deepEqual(acc2.renamed.map((x) => x.from).sort(), ['xmm0', 'xmm1']);
  assert.ok(acc2.tp < sum.json.tp && acc2.speedup > 1, JSON.stringify(acc2));
  assert.ok(Number.isInteger(sum.json.accumulators.best) && sum.json.accumulators.best > 1, JSON.stringify(sum.json.accumulators));
  // the body (the two adds) n times, then dec r15; jnz once
  const body = '4801d84801c3', tail = '49ffcf75f5';
  for (const n of [2, 4, 8]) {
    const a = await w.analyze('SKL', { hex: body.repeat(n) + tail });
    const v = r.json.variants.find((x) => x.id === `unroll${n}`);
    assert.equal(v.tp, Math.round((a.tp / n) * 100) / 100, `unroll${n}`);
    assert.equal(v.speedup, Math.round((2 / (a.tp / n)) * 100) / 100);
  }
  const s = await w.analyze('SKL', { hex: HEX, options: { simpleFrontEnd: true } });
  assert.equal(r.json.variants.find((x) => x.id === 'simpleFrontEnd').tp, s.tp);
  const nochain = r.json.variants.find((x) => x.id === 'nochain');
  assert.equal(nochain.estimate, true);
  assert.ok(nochain.tp < 2 && nochain.delta < 0);
  // a subset; a block that is not a loop; an unknown variant
  const sub = await call('what_if', { hex: HEX, variants: ['nochain', 'unroll2'] });
  assert.deepEqual(sub.json.variants.map((v) => v.id), ['unroll2', 'nochain']);
  const flat = await call('what_if', { hex: '4801d8', variants: ['unroll2', 'noMacroFusion'] });
  assert.equal(flat.json.variants[0].error, 'not a loop');
  assert.equal(flat.json.variants[0].label, 'unroll ×2'); // error rows have a label too
  assert.equal(typeof flat.json.variants[1].tp, 'number');
  // hex with 0x prefixes and commas, as the library accepts it: the same variants
  const pre = await call('what_if', { hex: HEX.match(/../g).map((b) => '0x' + b).join(','), arch: 'SKL' });
  assert.deepEqual(pre.json, r.json);
    const bad = await call('what_if', { hex: HEX, variants: ['unroll3'] });
  assert.equal(bad.isError, true);
  await w.close();
});

test('analyze with details: allowed ports, latencies, front end; port set and issue slots', async () => {
  const r = await call('analyze', { hex: '48030649ffcf75f9', format: 'json', details: true });
  assert.equal(r.json.code, 0);
  const add = r.json.instructions[0];
  assert.equal(add.allowedPorts, '1*p0156+1*p23');
  assert.ok(add.latencies.includes('RAX->RAX:1') && add.latencies.includes('[RSI]->RAX:6'), JSON.stringify(add.latencies));
  assert.deepEqual(add.frontEnd, { length: 3, offset: 0 });
  assert.deepEqual(r.json.insights.portSet, { ports: ['Port 6'], uops: 1, cycles: 1, instructions: [{ index: 1, instr: 'dec r15', uops: 1 }] });
  assert.equal(r.json.insights.issueSlots.width, 4);
  const plain = await call('analyze', { hex: '48030649ffcf75f9', format: 'json' });
  assert.equal(plain.json.instructions[0].allowedPorts, undefined);
  assert.equal(plain.json.insights.portSet, undefined);
  assert.deepEqual({ ...plain.json, instructions: null, insights: null }, { ...r.json, instructions: null, insights: null });
});

test('analyze formats and options', async () => {
  const t = await call('analyze', { hex: HEX, format: 'text' });
  assert.equal(t.content.length, 1);
  assert.match(t.content[0].text, /^Throughput/);
  const o = await call('analyze', { hex: HEX, format: 'json', options: { noMacroFusion: true } });
  assert.equal(o.json.instructions[3].notes, undefined);
  const r = await call('analyze', { hex: HEX, arch: 'zen3', format: 'json' });
  assert.equal(r.json.arch, 'ZEN3');
  assert.equal(r.json.prototype, true);
  assert.equal(r.content.length, 1);
  assert.ok('ALU0' in r.json.instructions[0].ports);
});

test('analyze: a whole function with loop (auto, whole), and ; comments', async () => {
  const fn = 'f:\n  mov ecx, 100\n.L1:\n  add rax, rbx ; sum\n  dec rcx\n  jnz .L1\n  ret\n';
  const r = await call('analyze', { source: fn, format: 'json' });
  assert.equal(r.json.code, 0);
  assert.equal(r.json.loop.name, 'loop .L1');
  assert.equal(r.json.instructions.length, 3);
  const w = await call('analyze', { source: fn, loop: 'whole', format: 'json' });
  assert.equal(w.json.loop, undefined);
  assert.equal((await call('analyze', { source: fn, loop: 'inner' })).isError, true);
  const { tools } = await client.listTools();
  for (const t of ['analyze', 'what_if', 'compare_archs']) assert.ok(tools.find((x) => x.name === t).inputSchema.properties.loop, t);
});

test('analyze: an address range of objdump text (range)', async () => {
  const od = '0000000000000000 <f>:\n   0:\tb9 64 00 00 00 \tmov ecx, 0x64\n   5:\t48 01 d8 \tadd rax, rbx\n   8:\t48 ff c9 \tdec rcx\n   b:\t75 f8 \tjne 5 <f+0x5>\n   d:\tc3 \tret\n';
  const r = await call('analyze', { source: od, range: '5:d', format: 'json' });
  assert.equal(r.json.code, 0);
  assert.deepEqual([r.json.loop.name, r.json.loop.range, r.json.instructions.length], ['range 0x5:0xd', { start: 5, end: 13, branchTo: 5 }, 3]);
  const bad = await call('analyze', { source: od, range: '6:d' });
  assert.equal(bad.isError, true);
  assert.match(bad.json.error, /^range: no instruction starts at 0x6/);
  const d = await call('diff_blocks', { a: { source: od, range: '5:d' }, b: { source: od, range: '0:d' } });
  assert.equal(d.json.code, 0);
  const { tools } = await client.listTools();
  for (const t of ['analyze', 'what_if', 'compare_archs']) assert.ok(tools.find((x) => x.name === t).inputSchema.properties.range, t);
  assert.ok(tools.find((x) => x.name === 'diff_blocks').inputSchema.properties.a.properties.range);
});

test('analyze errors are tool errors', async () => {
  const r = await call('analyze', { source: 'frobnicate rax', arch: 'SKL' });
  assert.equal(r.isError, true);
  assert.equal(r.json.code, 2);
  assert.match(r.json.error, /invalid instruction mnemonic/);
  assert.deepEqual(r.json.stderr[0].tag, { line: 1, column: 1, severity: 'error', text: "invalid instruction mnemonic 'frobnicate'" });
  const u = await call('analyze', { hex: HEX, arch: 'K8' });
  assert.equal(u.isError, true);
  assert.equal(u.json.code, 1);
  assert.match(u.json.error, /unknown microarchitecture/);
  const v = await call('analyze', { hex: HEX, options: { minIterations: 'many' } });
  assert.equal(v.isError, true);
  const x = await call('analyze', { hex: HEX, options: { minIteration: 5 } });
  assert.equal(x.isError, true);
  const y = await call('analyze', { hex: HEX, minIterations: 50 }); // not silently dropped
  assert.equal(y.isError, true);
  assert.match(y.content[0].text, /minIterations/);
});

test('compare_archs', async () => {
  const all = await call('compare_archs', { hex: HEX });
  assert.equal(all.json.results.length, 16);
  assert.equal(all.json.code, 0);
  assert.ok(all.json.results.every((r) => r.tp === (r.arch === 'ADL-E' ? 2.03 : 2) && r.code === 0));
  const some = await call('compare_archs', { source: ASM, archs: ['SKL', 'ADL-P'] });
  assert.deepEqual(some.json.results.map((r) => [r.arch, r.prototype]), [['SKL', false], ['ADL-P', true]]);
  assert.equal(some.json.hex, HEX);
});

test('list_archs', async () => {
  const r = await call('list_archs', {});
  assert.equal(r.json.length, 16);
  assert.deepEqual(r.json.find((a) => a.id === 'ICX'), { id: 'ICX', name: 'Ice Lake server', year: 2021, prototype: true });
  const f = await call('list_archs', { fields: ['id', 'xedChip'] });
  assert.deepEqual(f.json[0], { id: 'SNB', xedChip: 'SANDYBRIDGE' });
});

test('assemble', async () => {
  const r = await call('assemble', { source: 'addq %rbx, %rax', syntax: 'att' });
  assert.deepEqual(r.json, { code: 0, hex: '4801d8', length: 3, stderr: [] });
  const e = await call('assemble', { source: 'nop\nmov rax,' });
  assert.equal(e.isError, true);
  assert.equal(e.json.code, 2);
  assert.equal(e.json.stderr[0].tag.line, 2);
});
