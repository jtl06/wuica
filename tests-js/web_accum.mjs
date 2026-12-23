// Tests of the "N accumulators" what-if (web/js/accum.js, whatif.js; the MCP tool's copy in packages/wuica/lib/whatif.js):
// the chain's register, the renaming, the refusals (memory, flags, implicit operands); with the analyzer and the
// assembler, a chain of products of 3 cycles each: 3 accumulators are the best on ZEN3 and 4 add nothing, and the dot
// product's vaddss chain; the page's numbers are the MCP tool's. Which chains can be split (the steps of one reduction)
// and which not (hashes, Horner's scheme, CRC, ...), on hand-written loops.
// Usage: node tests-js/web_accum.mjs
import fs from 'node:fs';
import { family, chainRegisters, accumulatorText, bestAccumulators, ACCUMULATORS, writesOnly } from '../web/js/accum.js';
import { experiments, outcome, bestOf } from '../web/js/whatif.js';
import { WasmEngine, makeRequest } from '../web/js/engine.js';
import { WasmAssembler } from '../web/js/assembler.js';
import { withRegions } from '../web/js/asm-regions.js';
import { whatIf } from '../web/js/whatif-core.js';
import { tableBytes } from './tables.mjs'; // the binary tables (the module reads no JSON tables)

let failed = 0, count = 0;
function check(cond, what, detail = '') { count++; if (!cond) { failed++; console.log(`FAIL ${what}${detail ? ': ' + detail : ''}`); } }
const root = new URL('../', import.meta.url);
const j = JSON.stringify;
const hexOf = (b) => [...b].map((x) => x.toString(16).padStart(2, '0')).join('');

const instr = (label, opcode, notes = '') => ({ kind: 'instr', label, opcode, notes, values: [] });
const edge = (from, to, operand, carried = false) => ({ from, to, operand, latency: 3, carried });
// imul rax, [rdi+rdx]; imul rax, [rdi+rdx+8]; add rdx, 16; cmp rdx, rsi; jb
const MUL_HEX = '480faf0417' + '480faf441708' + '4883c210' + '4839f2' + '72ec';
const MUL = {
  tp: 6, mode: 'loop', bottlenecks: ['Dependencies'], limits: [{ name: 'Dependencies', tp: 6 }],
  rows: [instr('imul rax, qword ptr [rdi+rdx*1]', '480FAF0417'), instr('imul rax, qword ptr [rdi+rdx*1+0x8]', '480FAF441708'),
    instr('add rdx, 0x10', '4883C210'), instr('cmp rdx, rsi', '4839F2'), instr('jb 0xffffffffffffffec', '72EC', 'M')],
  criticalPath: { ratio: 6, edges: [edge(0, 1, 'RAX'), edge(1, 0, 'RAX', true)] },
};

// --- without the analyzer ----------------------------------------------------------------------------------------------
{
  check(j(family('EAX')) === j({ kind: 'gpr', base: 'rax', size: 1 }) && family('ymm3').base === 'v3' && family('r9b').base === 'r9' && family('mem') === null, 'register families');
  check(j(chainRegisters(MUL)) === j({ ok: true, bases: ['rax'], names: ['rax'] }), 'the chain: rax');
  check(/memory/.test(chainRegisters({ criticalPath: { edges: [edge(0, 0, 'mem', true)] } }).reason), 'refused: a chain through memory');
  check(/flags/.test(chainRegisters({ criticalPath: { edges: [edge(0, 0, 'flags (C)', true)] } }).reason), 'refused: a chain through the flags');
  check(!chainRegisters({}).ok, 'no chain');
  const a3 = accumulatorText(MUL, MUL_HEX, 3);
  const lines = a3.text.trim().split('\n').map((l) => l.trim());
  check(a3.ok && lines.length === 3 * 3 + 2 && lines[0].startsWith('.byte 0x48') && lines[3] === 'imul r8, qword ptr [rdi+rdx*1]' && lines[4] === 'imul r8, qword ptr [rdi+rdx*1+0x8]'
    && lines[6] === 'imul r9, qword ptr [rdi+rdx*1]' && lines[5] === '.byte 0x48, 0x83, 0xc2, 0x10' && j(a3.renamed) === j([{ from: 'rax', to: ['r8', 'r9'] }]),
  '3 accumulators: copy 1 as it is (bytes), copies 2 and 3 on r8 and r9, the fused cmp/jb once', a3.text);
  check(a3.text.split('\n').filter((l) => /0x48, 0x83, 0xc2/.test(l)).length === 3 && /\.byte 0x48, 0x39, 0xf2\n {2}\.byte 0x72, 0xec\n$/.test(a3.text), 'the pointer add in every copy, the branch with its compare once');
  const div = { ...MUL, rows: [instr('div ecx', 'F7F1'), instr('add eax, edx', '01D0'), instr('dec r8', '49FFC8'), instr('jnz 0x0', '75F7', 'M')], criticalPath: { edges: [edge(1, 0, 'EAX', true), edge(0, 1, 'EAX')] } };
  check(/implicit/.test(accumulatorText(div, 'f7f101d049ffc875f7', 2).reason), 'refused: the chain register is an implicit operand of div');
  const ah = { ...MUL, rows: [instr('add ah, bl', '00DC'), instr('dec r8', '49FFC8'), instr('jnz 0x0', '75F9', 'M')], criticalPath: { edges: [edge(0, 0, 'AH', true)] } };
  check(!accumulatorText(ah, '00dc49ffc875f9', 2).ok, 'refused: ah has no form in r8..');
  // aliases: al is rax; an off-chain use of the chain register in any form refuses; a register used in any form is not free
  const storeAl = { ...MUL, rows: [instr('add eax, ecx', '01C8'), instr('mov byte ptr [rdi], al', '8807'), instr('dec r9', '49FFC9'), instr('jnz 0x0', '75F7', 'M')], criticalPath: { edges: [edge(0, 0, 'EAX', true)] } };
  check(/eax's running value is also read off the chain \(mov byte ptr \[rdi\], al\)/.test(accumulatorText(storeAl, '01c8880749ffc975f7', 2).reason), 'refused: the chain register stored off the chain (as al)', accumulatorText(storeAl, '01c8880749ffc975f7', 2).reason);
  const r8b = { ...MUL, rows: [instr('add eax, ecx', '01C8'), instr('add r8b, 0x1', '4180C001'), instr('dec r9', '49FFC9'), instr('jnz 0x0', '75F7', 'M')], criticalPath: { edges: [edge(0, 0, 'EAX', true)] } };
  check(accumulatorText(r8b, '01c84180c00149ffc975f7', 2).renamed[0].to[0] === 'r10d', 'free registers: r8 (used as r8b) and r9 are not free; eax gets r10d', j(accumulatorText(r8b, '01c84180c00149ffc975f7', 2)));
  // implicit operands: the legacy blendvps reads xmm0, so xmm0 is not free for a copy
  const blend = { ...MUL, rows: [instr('mulps xmm1, xmm2', '0F59CA'), instr('blendvps xmm3, xmm4', '660F3814DC'), instr('dec r9', '49FFC9'), instr('jnz 0x0', '75F3', 'M')], criticalPath: { edges: [edge(0, 0, 'XMM1', true)] } };
  check(accumulatorText(blend, '0f59ca660f3814dc49ffc975f3', 2).renamed?.[0].to[0] === 'xmm5', 'implicit xmm0 (blendvps): not free; xmm1 gets xmm5', j(accumulatorText(blend, '0f59ca660f3814dc49ffc975f3', 2)));
  const blend0 = { ...blend, criticalPath: { edges: [edge(0, 0, 'XMM0', true)] }, rows: [instr('blendvps xmm0, xmm2', '660F3814C2'), ...blend.rows.slice(2)] };
  check(/implicit operand/.test(accumulatorText(blend0, '660f3814c249ffc975f3', 2).reason), 'refused: the chain is xmm0, an implicit operand of blendvps');
  for (const [mn, reg] of [['cdq', 'EDX'], ['mul rcx', 'RDX'], ['rep stosb', 'RCX'], ['cpuid', 'RBX'], ['xgetbv', 'RCX'], ['sha256rnds2 xmm1, xmm2', 'XMM0'], ['vzeroupper', 'YMM3']]) {
    const x = { ...MUL, rows: [instr(mn, '90'), instr('dec r9', '49FFC9'), instr('jnz 0x0', '75F6', 'M')], criticalPath: { edges: [edge(0, 0, reg, true)] } };
    check(/implicit operand/.test(accumulatorText(x, '9049ffc975f6', 2).reason ?? ''), `refused: ${reg.toLowerCase()} is implicit in ${mn}`, j(accumulatorText(x, '9049ffc975f6', 2)));
  }
  // writing the chain's register off the chain (clang loads into it) is sound; reading it is not
  check(writesOnly('vmovss xmm1, dword ptr [rdi+rcx*4]', 'v1') && writesOnly('mov eax, dword ptr [rdi]', 'rax') && writesOnly('vmovaps ymm2, ymm5', 'v2'), 'writesOnly: loads and whole-register moves');
  check(!writesOnly('mov al, byte ptr [rdi]', 'rax') && !writesOnly('movss xmm1, xmm2', 'v1') && !writesOnly('vaddss xmm1, xmm1, xmm2', 'v1') && !writesOnly('mov qword ptr [rdi], rcx', 'rcx') && !writesOnly('lea rax, ptr [rax+0x8]', 'rax'), 'writesOnly: not a partial write, a merge, a read or a store');
  const ptr = { ...MUL, criticalPath: { edges: [edge(2, 2, 'RDX', true)] } };
  check(/induction variable rdx/.test(accumulatorText(ptr, MUL_HEX, 2).reason), 'refused: a chain through the pointer (used in an address) is not an accumulator');
  const notLoop = accumulatorText({ ...MUL, mode: 'unroll' }, MUL_HEX, 2);
  check(!notLoop.ok && /not a loop/.test(notLoop.reason), 'only loops');
  // 15 general registers: 8 accumulators of rax are fine; a loop that uses most of them runs out
  check(accumulatorText(MUL, MUL_HEX, 8).ok, '8 accumulators of rax');
  check(j(bestAccumulators(new Map([[1, 6], [2, 3], [3, 2], [4, 2], [8, 2.01]]))) === j({ n: 3, tp: 2 }) && j(bestAccumulators(new Map([[1, 2], [2, 2.01]]))) === j({ n: 1, tp: 2 }), 'best N: the smallest within 1%');
  const exps = experiments(MUL, MUL_HEX, {});
  check(exps.filter((x) => /^acc/.test(x.id)).map((x) => x.id).join() === ACCUMULATORS.map((n) => `acc${n}`).join() && exps.find((x) => x.id === 'acc2').per === 2 && !exps.find((x) => x.id === 'acc2').hex, 'experiments: the accumulator rows, as text until assembled', exps.map((x) => x.id).join());
  const e2 = experiments({ ...MUL, criticalPath: { edges: [edge(0, 0, 'mem', true)] } }, MUL_HEX, {});
  const accRow = e2.find((x) => x.id === 'acc');
  check(accRow && /memory/.test(outcome({ tp: 6, mode: 'loop' }, accRow, null).error), 'experiments: one row with the reason when it cannot be done');
  check(j(bestOf(6, exps, new Map([['acc2', { tp: 6, mode: 'loop' }], ['acc3', { tp: 6, mode: 'loop' }]]))) === j({ n: 3, tp: 2 }), 'bestOf: per original iteration');
}

// --- with the analyzer and the assembler ----------------------------------------------------------------------------------
const wasm = new URL('target/wasm32-unknown-unknown/release/wuica_wasm.wasm', root);
const asmPath = new URL('assembler/dist/wuica_asm.wasm', root);
if (!fs.existsSync(wasm) || !fs.existsSync(asmPath) || !fs.existsSync(new URL('data/uarch.json', root))) {
  console.log('(analyzer, assembler or data/ missing: only the hand-written cases)');
} else {
  const e = await WasmEngine.create(fs.readFileSync(wasm));
  await e.loadUarch(fs.readFileSync(new URL('data/uarch.json', root)));
  for (const t of ['SKL', 'SKX', 'ZEN3']) await e.loadArch(t, tableBytes(t));
  const A = withRegions(await WasmAssembler.create(fs.readFileSync(asmPath)));
  const assembleHex = async (t) => { const r = await A.assemble(t, 'intel'); return r.ok ? hexOf(r.bytes) : null; };
  // as the page and the MCP tool run them: per original iteration
  const run = async (hex, arch) => {
    const base = await e.analyze(makeRequest(hex, arch));
    const tps = new Map([[1, base.tp]]);
    for (const x of experiments(base, hex, {}).filter((y) => /^acc\d+$/.test(y.id))) {
      const h = await assembleHex(x.text);
      const r = await e.analyze(makeRequest(h, arch));
      check(r.mode === 'loop', `${x.label} on ${arch}: a loop`);
      tps.set(x.per, r.tp / x.per);
    }
    return { base, tps, best: bestAccumulators(tps) };
  };
  const z = await run(MUL_HEX, 'ZEN3');
  check(z.base.tp === 6 && z.tps.get(2) === 3 && z.tps.get(3) === 2 && z.tps.get(4) === 2 && z.best.n === 3, 'products on ZEN3: 6 → 3 → 2 cycles per iteration; 3 accumulators are the best, 4 add nothing', j([...z.tps]));
  // the dot product's eight vaddss into xmm0 (gcc -O3 without -ffast-math): the accumulators cut the chain
  const DOT = `.L22:\n  vmovups ymm1, [rsi+rax]\n  vmulps ymm1, ymm1, [rdi+rax]\n  add rax, 32\n  vshufps xmm3, xmm1, xmm1, 85\n  vaddss xmm0, xmm0, xmm1\n  vaddss xmm0, xmm0, xmm3\n  vunpckhps xmm3, xmm1, xmm1\n  vaddss xmm0, xmm0, xmm3\n  cmp rcx, rax\n  jne .L22\n`;
  const dotHex = await assembleHex(DOT);
  const d = await run(dotHex, 'ZEN3');
  check(d.tps.get(2) < d.base.tp && d.tps.get(4) < d.tps.get(2) && d.best.n > 1, 'dot product on ZEN3: more accumulators, fewer cycles per iteration', j([...d.tps]));
  // the MCP tool's what_if gives the same numbers, with the best N
  const analyze = async (arch, req) => { const r = await e.analyze(makeRequest(req.hex, arch, req.options ?? {})); return { code: 0, arch, ...r }; };
  const w = await whatIf(analyze, 'ZEN3', { hex: MUL_HEX }, ['acc2', 'acc3', 'acc4', 'acc8', 'unroll2'], { assemble: async (t) => { const h = await assembleHex(t); return h ? { code: 0, hex: h } : { code: 2, error: 'x' } } });
  const v = Object.fromEntries(w.variants.map((x) => [x.id, x]));
  check(v.acc2.tp === 3 && v.acc3.tp === 2 && v.acc4.tp === 2 && v.acc3.speedup === 3 && v.unroll2.tp === 6 && w.accumulators.best === 3 && j(v.acc3.renamed) === j([{ from: 'rax', to: ['r8', 'r9'] }]),
    'what_if: acc2..acc8 per original iteration, the best N, the renamed registers; unroll ×2 alone gives nothing', j(w));
  // the prefix sum: the running sum is also stored, so no accumulator rows (a short reason)
  const psumHex = await assembleHex('.L:\n  imul rdx, rdx, 3\n  add rdx, [rdi+rax*8]\n  mov [rsi+rax*8], rdx\n  inc rax\n  cmp rax, rcx\n  jne .L\n');
  const pb = await e.analyze(makeRequest(psumHex, 'SKL'));
  const pe = experiments(pb, psumHex, {});
  check(pe.filter((x) => /^acc/.test(x.id)).length === 1 && /rdx.s running value is also read off the chain/.test(pe.find((x) => x.id === 'acc').error), 'prefix sum: no accumulator rows, the reason', j(pe.map((x) => [x.id, x.error])));
  // three free registers: 2, 3 and 4 accumulators, and 8 with its own reason (not "no loop-carried chain")
  const few = await assembleHex('.L:\n  imul rax, qword ptr [rdi+rdx]\n  add r8, r9\n  add r10, r11\n  add r12, rbx\n  add rbp, rsi\n  add rdx, 8\n  cmp rdx, rcx\n  jb .L\n');
  const fb = await e.analyze(makeRequest(few, 'SKL'));
  const fw = await whatIf(analyze, 'SKL', { hex: few }, ['acc2', 'acc4', 'acc8'], { assemble: async (t) => { const h = await assembleHex(t); return h ? { code: 0, hex: h } : { code: 2, error: 'x' }; } });
  const fv = Object.fromEntries(fw.variants.map((x) => [x.id, x]));
  check(fb.criticalPath && fv.acc2.tp > 0 && fv.acc4.tp > 0 && /7 free registers needed for rax/.test(fv.acc8.error), 'acc8 without enough free registers: its own reason', j(fw.variants));
  check(experiments(fb, few, {}).find((x) => x.id === 'acc8')?.error && experiments(fb, few, {}).find((x) => x.id === 'acc4')?.text, 'the page: acc8 with its reason, acc4 as text');
  // clang's dot product (AT&T, -O3 without -ffast-math): the chain moves through xmm0, xmm1 and xmm2, which also take
  // loads; the copies rename all three: 2 accumulators halve the cycles per element
  const A2 = await WasmAssembler.create(fs.readFileSync(asmPath));
  const dotText = fs.readFileSync(new URL('tests-js/fixtures/cli/dot.hsw.s', root), 'utf8').split('\n').slice(27, 47).join('\n') + '\n';
  const dr = await A2.assemble(dotText, 'att');
  const clangDot = hexOf(dr.bytes);
  const db = await e.analyze(makeRequest(clangDot, 'SKL'));
  const da = accumulatorText(db, clangDot, 2);
  const dv = da.ok ? await e.analyze(makeRequest(await assembleHex(da.text), 'SKL')) : null;
  check(db.tp === 32 && da.ok && da.renamed.length === 3 && dv.tp / 2 === 16, "clang's dot (the chain through xmm0-xmm2, reloaded): 2 accumulators, 32 -> 16 per iteration", j([db.tp, da.reason, da.renamed, dv?.tp]));
  // which chains can be split: the steps of one reduction (any of the operands of a commutative operation, the minuend of
  // a subtraction, the addend of a fused multiply-add), and nothing else reads the running value
  const loop = (...l) => `.L:\n${l.map((x) => `  ${x}\n`).join('')}  dec r15\n  jnz .L\n`;
  const offered = async (text) => { const h = await assembleHex(text); const r = await e.analyze(makeRequest(h, /\{k/.test(text) ? 'SKX' : 'SKL')); return accumulatorText(r, h, 2); };
  for (const l of [['add rax, [rdi]', 'sub rax, rdx'], ['imul rax, [rdi]'], ['imul rax, rax, 31'], ['xor rax, rdx', 'xor rax, [rdi]'], ['and eax, edx'], ['or al, [rdi]'], ['inc rax', 'add rax, rdx'],
    ['addss xmm0, xmm1', 'subss xmm0, xmm2'], ['addss xmm3, xmm0', 'movaps xmm0, xmm3', 'movss xmm3, [rdi]'], ['vaddpd ymm0, ymm1, ymm0'], ['vmulps ymm0, ymm0, ymm1'], ['vminps ymm0, ymm0, ymm1'], ['vpmaxsw xmm0, xmm0, xmm1'],
    ['vpaddd ymm0, ymm1, ymm0', 'vpsubd ymm0, ymm0, ymm2'], ['pxor xmm0, xmm1'], ['vandps ymm0, ymm0, ymm1'], ['vpmulld ymm0, ymm0, ymm1'],
    ['vfmadd231ps ymm0, ymm1, [rdi]', 'vaddps ymm0, ymm0, ymm2'], ['vfnmadd231sd xmm0, xmm1, xmm2'], ['vmovss xmm1, [rdi]', 'vfmadd132ss xmm1, xmm0, [rsi]', 'vmovaps xmm0, xmm1'],
    ['vaddss xmm1, xmm0, [rdi]', 'vaddss xmm0, xmm1, [rdi+4]'], ['vaddss xmm0 {k1}, xmm0, xmm1'], ['test rdx, rdx', 'je 1f', 'imul rax, [rdi]', '1:']]) {
    const a = await offered(loop(...l));
    check(a.ok, `offered: ${l.join('; ')}`, a.reason);
  }
  for (const [why, ...l] of [['mixes xor and imul', 'xor rax, rdx', 'imul rax, rcx'], ['mixes imul and add', 'imul rax, rcx', 'add rax, rdx'], ['goes through crc32', 'crc32 rax, qword ptr [rdi]'], ['goes through (?:rol|shl)', 'rol rax, 5', 'xor rax, rdx'],
    ['goes through (?:shl|mov)|before a step', 'mov rdx, rax', 'shl rdx, 5', 'add rax, rdx'], ['both operands', 'add rax, rax'], ['flags', 'adc rax, rdx', 'imul rcx, rbx'],
    ['a factor of vfmadd213ss', 'vfmadd213ss xmm0, xmm1, dword ptr [rdi]'], ['a factor of vfmadd231ps', 'vfmadd231ps ymm1, ymm0, ymm2', 'vmovaps ymm0, ymm1', 'vmovaps ymm1, ymm3'], ['goes through vfmsub231ps', 'vfmsub231ps ymm0, ymm1, ymm2'],
    ['the subtrahend of vsubps', 'vsubps ymm0, ymm1, ymm0'], ['drops a part', 'vaddps zmm1 {k1}, zmm0, zmm2', 'vaddps zmm0, zmm1, zmm2'], ['goes through vdivps', 'vdivps ymm0, ymm0, ymm1'], ['mixes vaddps and vmulps', 'vaddps ymm0, ymm0, ymm1', 'vmulps ymm0, ymm0, ymm2'], ['mixes vaddps and vmaxps', 'vaddps ymm0, ymm0, ymm1', 'vmaxps ymm0, ymm0, ymm2'],
    ['mixes vaddps and vaddpd', 'vaddps ymm0, ymm0, ymm1', 'vaddpd ymm0, ymm0, ymm2'], ['operand sizes', 'add eax, edx', 'add rax, rcx'], ['goes through paddsw', 'paddsw xmm0, xmm1'], ['goes through vpmuludq', 'vpmuludq ymm0, ymm0, ymm1'], ['goes through aesenc', 'aesenc xmm0, xmm1'],
    ['goes through pshufb', 'pshufb xmm0, xmm1', 'pxor xmm0, xmm2'], ['', 'add rax, rbx', 'add rbx, rax']]) {
    const a = await offered(loop(...l));
    check(!a.ok && (why === '' || new RegExp(why).test(a.reason)), `not offered: ${l.join('; ')}`, a.reason ?? 'offered');
  }
  {
    const h = await assembleHex('.L:\n  dec rcx\n  jnz .L\n'); // nothing but the counter
    check(!accumulatorText(await e.analyze(makeRequest(h, 'SKL')), h, 2).ok, 'not offered: the loop counter alone');
    const c = await assembleHex('.L:\n  vaddps ymm1, ymm2, ymm3\n  sub rcx, 8\n  mov rdx, [rdi]\n  ja .L\n');
    check(/flags of sub rcx/.test(accumulatorText(await e.analyze(makeRequest(c, 'SKL')), c, 2).reason ?? ''), 'not offered: a counter whose flags end the loop', j(accumulatorText(await e.analyze(makeRequest(c, 'SKL')), c, 2)));
    // FNV-1a in the package's what_if: every accumulator variant with the reason, no best number
    const f = await assembleHex(loop('xor rax, rdx', 'imul rax, rcx'));
    const w2 = await whatIf(analyze, 'SKL', { hex: f }, ['acc2', 'acc4', 'nochain'], { assemble: async (t) => ({ code: 0, hex: await assembleHex(t) }) });
    check(w2.variants.filter((x) => /^acc/.test(x.id)).every((x) => x.error === 'the chain cannot be split: it mixes xor and imul' && x.tp === undefined) && w2.accumulators === undefined, 'what_if of FNV-1a: no accumulators, the reason', j(w2.variants));
    // a branch in the body: the copies' instructions have other lengths (r8 for eax), their branches still reach
    const s = await assembleHex('.L:\n  test edx, edx\n  je 1f\n  imul eax, edx\n1:\n  dec rcx\n  jnz .L\n');
    const sb = await e.analyze(makeRequest(s, 'SKL')), x2 = experiments(sb, s, {}).find((x) => x.id === 'acc2');
    const got = x2?.text ? x2.code(await assembleHex(x2.text)).hex : '';
    const want = await assembleHex('.L:\n  test edx, edx\n  je 1f\n  imul eax, edx\n1:\n  test edx, edx\n  je 1f\n  imul r8d, edx\n1:\n  dec rcx\n  jnz .L\n');
    check(got === want, 'a branch inside the loop: right in every copy', `${got} ${want}`);
  }
  const noAsm = await whatIf(analyze, 'ZEN3', { hex: MUL_HEX }, ['acc2']);
  check(/no assembler/.test(noAsm.variants[0].error), 'what_if without an assembler: the accumulator variants say so');
}

console.log(`${count} accumulator checks, ${failed} failed`);
process.exit(failed ? 1 : 0);
