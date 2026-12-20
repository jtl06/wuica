// Tests of finding the loop in pasted assembly (web/js/loop-find.js, through asm-regions.js): a whole function from
// gcc -S, objdump -d output (with and without the bytes, Intel and AT&T, addresses with hex letters), the exits taken as
// not taken (also to a non-local symbol), ';' comments, the alignment offset from the addresses, a function without a
// loop (its body), and that nothing changes for a text that is one loop already (the built-in examples). The fixtures in
// tests-js/fixtures/loop-find are from the 0.1.4 dogfood run (gcc 16.2 -O3 -march=native); those of the default loop
// (loop-find/default) are clang 23 and gcc 16.2 output of the C files there (make-fixtures.sh).
// Usage: node tests-js/web_loop_find.mjs
import fs from 'node:fs';
import { preparePaste, fromObjdump, leadingSemicolons, findLoops, scan, replacesText, detectSyntax, vectorWidth, defaultLoop, LEGACY_AUTO, parseRange, loopName } from '../web/js/loop-find.js';
import { withRegions } from '../web/js/asm-regions.js';
import { WasmAssembler, codeModeError } from '../web/js/assembler.js';
import { EXAMPLES, CLASSIC_EXAMPLES } from '../web/js/examples.js';

let failed = 0, count = 0;
function check(cond, what, detail = '') { count++; if (!cond) { failed++; console.log(`FAIL ${what}${detail ? ': ' + detail : ''}`); } }
const root = new URL('../', import.meta.url);
const fx = (name) => fs.readFileSync(new URL(`tests-js/fixtures/loop-find/${name}`, root), 'utf8');
const hex = (b) => [...(b ?? [])].map((x) => x.toString(16).padStart(2, '0')).join('');
const j = JSON.stringify;

// --- without an assembler ------------------------------------------------------------------------------------------------
{
  const crc = preparePaste(fx('crc_a.s'));
  check(crc.choice === 0 && crc.loops.length === 1 && crc.loops[0].label === '.L3' && crc.choosable, 'gcc -S: the loop .L3', j(crc.loops));
  check(preparePaste(fx('crc_a.s'), { loop: 'whole' }).pick === null, "loop 'whole': no pick");
  check(/not the index of a loop/.test(preparePaste(fx('crc_a.s'), { loop: 3 }).error), 'loop 3 of 1: an error');
  check(/is not the label of a loop/.test(preparePaste('nop', { loop: 'x' }).error) && /is not "auto"/.test(preparePaste('nop', { loop: -1 }).error), 'loop: a bad value');
  const one = preparePaste('.L1:\n  add rax, 1\n  dec rcx\n  jnz .L1\n');
  check(one.choice === null && !one.choosable && one.loops.length === 1, 'one loop and nothing else: no pick, no choice', j(one));
  const pre = preparePaste('  mov ecx, 100\n.L1:\n  add rax, 1\n  dec rcx\n  jnz .L1\n');
  check(pre.choice === 0 && pre.pick.begin === 2 && pre.pick.end === 5, 'code before the loop: the loop is picked', j(pre.pick));
  const nest = findLoops(scan('.L1:\n  mov rcx, 4\n.L2:\n  add rax, 1\n  dec rcx\n  jnz .L2\n  dec rdx\n  jnz .L1\n'));
  check(nest.length === 2 && nest[0].label === '.L2' && nest[0].inner && !nest[1].inner, 'nested loops: the inner one first', j(nest));
  const twice = findLoops(scan('.L:\n  add rdx, 32\n  cmp rdx, rsi\n  jae .L\n  vpcmpeqb ymm0, ymm1, [rdi+rdx]\n  test ecx, ecx\n  je .L\n'));
  check(twice.length === 1 && twice[0].begin === 1 && twice[0].end === 7, 'two branches back to one label (an exit retargeted to the top): one loop, to the last', j(twice));
  const marked = preparePaste('  mov ecx, 9\n# LLVM-MCA-BEGIN\n.L1:\n  dec rcx\n  jnz .L1\n# LLVM-MCA-END\n');
  check(marked.choice === null && !marked.choosable && marked.loops.length === 0, 'region markers win: no pick');
  const numeric = preparePaste('1: add rax, 1\n2: dec rcx\n3: jnz 1b\n');
  check(!numeric.objdump && numeric.loops.length === 1 && numeric.choice === null, 'GNU numeric labels with 1b: assembly, not objdump', j(numeric));
  check(!fromObjdump('1: add rax, 1\n  jnz 1b\n').objdump, 'numeric label + 1b: not objdump');
  check(leadingSemicolons('; note\n  add rax, 1 ; x\n') === '# note\n  add rax, 1 ; x\n', "a ';' at the start of a line is a comment; one after a statement stays");
  const body = preparePaste('f:\n  endbr64\n  push rbp\n  mov rbp, rsp\n  movss DWORD PTR [rbp-20], xmm0\n  mulss xmm0, xmm0\n  pop rbp\n  ret\n');
  check(body.choice === 'body' && body.pick.begin === 5 && body.pick.end === 6 && body.choosable, 'no loop, ends in ret: the body without prologue and epilogue', j(body.pick));
  // a bare snippet that ends in ret is analyzed as typed; a compiler's function (label, directives, prologue) is trimmed
  check(preparePaste('  add rax, 1\n  ret\n').choice === null && !preparePaste('  add rax, 1\n  ret\n').choosable, 'a bare snippet ending in ret: as typed (no trim)');
  check(preparePaste('f:\n  add rax, 1\n  ret\n').choice === 'body' && preparePaste('\t.text\n  add rax, 1\n  ret\n').choice === 'body' && preparePaste('  push rbx\n  add rax, 1\n  pop rbx\n  ret\n').choice === 'body', 'a function label, a directive or a prologue: the body');
  check(preparePaste('.L5:\n  add rax, 1\n  ret\n').choice === null, 'a local label alone is not a function');
  // clang's loop notes: the blocks of one header are one loop at clang's depth; the deepest first (as the CLI's -loops)
  const cli = (n) => fs.readFileSync(new URL(`tests-js/fixtures/cli/${n}`, root), 'utf8');
  const u8 = preparePaste(cli('count_u8.hsw.s'));
  check(u8.loops.map((l) => `${l.label}:${l.depth}`).join() === '.LBB0_12:2,.LBB0_16:2,.LBB0_8:2,.LBB0_4:1' && u8.choice === 0, 'clang count_u8: the inner loops (Depth=2) first, the outer one (its blocks merged) last', j(u8.loops));
  const dm = preparePaste(cli('divmod.hsw.s'));
  check(dm.loops.map((l) => `${l.label}:${l.begin}-${l.end}`).join() === '.LBB0_7:34-55,.LBB0_13:78-152', 'clang divmod: two loops, each with its slow-path blocks merged into it', j(dm.loops));
  check(preparePaste(cli('divmod.hsw.s'), { loop: '.LBB0_13' }).choice === 1 && preparePaste(cli('divmod.hsw.s'), { func: 'sum_mod', loop: 1 }).pick.begin === 78, 'loop by label; func');
  check(detectSyntax(cli('dot.hsw.s')) === 'att' && detectSyntax(cli('dot.hsw.intel.s')) === 'intel' && detectSyntax('nop\n') === null, 'detectSyntax: clang -S AT&T, -masm=intel, nothing to tell');
  // replacing vs editing a text (the page's pick goes back to auto when the text is replaced)
  check(replacesText('.L1:\n add rax, 1\n jnz .L1\n', 'f:\n mov ecx, 2\n ret\n') && !replacesText('.L1:\n add rax, 1\n jnz .L1\n', '.L1:\n add rax, 2\n jnz .L1\n') && !replacesText('abc', 'abc'), 'replacesText: a new text vs an edit');
  check(preparePaste('  add rax, 1\n  imul rax, rbx\n').choice === null, 'straight-line code without ret: as it is');
  const ex = preparePaste('.L1:\n  add rax, [rdi]\n  jae .Lout\n  jae out\n  jmp far\n  dec rcx\n  jnz .L1\n');
  check(j(ex.stubs) === j(['.Lout', 'out']), 'exits: .Lout and out are stubs (not taken)', j(ex.stubs));
  check(ex.notes.length === 3 && ex.notes[2].severity === 'warning' && /far/.test(ex.notes[2].message) && ex.notes[0].line === 3, 'notes for the exits, a warning for an undefined jmp target', j(ex.notes));
  const od = preparePaste(fx('psum.noraw'));
  check(od.objdump && od.loops.length === 1 && od.loops[0].label === '0x10' && od.alignment === 16 && od.address === 0x10, 'objdump (no bytes): the loop at 0x10, alignment 16', j(od));
  const od2 = preparePaste(fx('psum.noraw'), { loop: 'whole' });
  check(od2.alignment === 0 && od2.pick === null, "objdump 'whole': the alignment of the first instruction");
  const hexLetters = preparePaste('  1c:\tjne 10 <psum+0x10>\n  1e:\tret\n');
  check(hexLetters.objdump && /jne \.Lwuica_x10/.test(hexLetters.text) && hexLetters.stubs[0] === '.Lwuica_x10', 'objdump: 1c: (hex letters) and a target outside the text', hexLetters.text);
}

// --- the default loop (defaultLoop, vectorWidth) ---------------------------------------------------------------------------
{
  const D = (name) => fs.readFileSync(new URL(`tests-js/fixtures/loop-find/default/${name}`, root), 'utf8');
  const pick = (t, loop = 'auto') => { const p = preparePaste(t, { loop }); return Number.isInteger(p.choice) ? p.loops[p.choice].label : p.choice; };
  // [file, the default, the loop the default was before (the first of the list), what it shows]
  const cases = [
    ['clang-saxpy.O3.haswell.s', '.LBB0_8', '.LBB0_16', 'clang: the ymm loop, not the scalar remainder first in the text, its 8-way unrolled part or the xmm epilogue'],
    ['clang-saxpy.O3.haswell.objdump.txt', '0x140', '0x40', 'the same code as llvm-objdump -d (AT&T, no bytes): the same loop'],
    ['clang-dot4.O2.skylake.s', '.LBB0_11', '.LBB0_11', '4 accumulators as vfmadd231ps on xmm (2 vector instructions) beat the 19-instruction scalar tail (vmovss, vfmadd231ss)'],
    ['clang-dot_sse.O2.haswell.s', '.LBB0_5', '.LBB0_5', 'SSE intrinsics (xmm) beat the larger scalar cleanup, whose vandps (fabsf) does not count'],
    ['clang-add3.O2.skylake-avx512.s', '.LBB0_5', '.LBB0_5', 'zmm before ymm, ymm before none'],
    ['clang-rec.O2.x86-64.s', '.LBB0_15', '.LBB0_10', 'scalar double code (andpd, xorps x,x, cvtsi2sdl, mulsd) is not vector: the larger integer loop'],
    ['gcc-rec.O2.haswell.s', '.L5', '.L3', 'gcc: the same with vandpd and vcvtsi2sdl'],
    ['gcc-scale_add.O2.haswell.s', '.L14', '.L4', 'gcc: the AVX2 loop, not the scalar peel loop before it'],
    ['gcc-scale_add.O2.haswell.objdump-intel.txt', '0x80', '0x20', 'the same code as llvm-objdump -d -M intel with the bytes: the same loop'],
    ['gcc-parse.O2.haswell.s', '.L6', '.L11', 'no vector code: the larger loop (the digits, not the blanks)'],
    // where the rule misses the main loop (the docs say so)
    ['clang-hist4.O2.skylake.s', '.LBB0_9', '.LBB0_2', 'a miss: the vectorized merge of the 4 sub-histograms (8 iterations) wins over the scalar histogram loop'],
    ['clang-scale_add.O2.haswell.s', '.LBB0_16', '.LBB0_2', 'a miss: clang vectorizes the scalar cleanup (×4: 12 vector instructions) past the intrinsics loop .LBB0_7 (3)'],
  ];
  for (const [file, now, before, what] of cases) {
    const t = D(file);
    const p = preparePaste(t);
    check(pick(t) === now && p.auto === true && pick(t, LEGACY_AUTO) === before && preparePaste(t, { loop: LEGACY_AUTO }).auto === false,
      `default loop: ${file}: ${what}`, `${pick(t)} (the first: ${pick(t, LEGACY_AUTO)})`);
  }
  // remainder loops (isRemainder): a loop that continues another's counter to the same bound after it stopped is not the
  // default. clang's tail of a 2-lane FNV (unrolled ×8: 27 instructions) is the remainder of the 13-instruction main
  // loop, in -S and in objdump; so is fnv_v2's tail of its 4-lane loop (dot4: the scalar tail of the 4-accumulator loop)
  const tails = [['clang-fnv2.O2.haswell.s', '.LBB0_10', '.LBB0_7'], ['clang-fnv2.O2.haswell.objdump.txt', '0x30', '0xb0'], ['clang-dot4.O2.skylake.s', '.LBB0_11', '.LBB0_8']];
  for (const [f, main, tail] of tails) {
    const t = D(f), p = preparePaste(t);
    const L = findLoops(scan(p.objdump ? fromObjdump(leadingSemicolons(t)).text : leadingSemicolons(t)));
    const lab = (l) => (l.label.startsWith('.Lwuica_a') ? `0x${l.label.slice(9)}` : l.label);
    const rel = L.flatMap((b) => b.remainderOf.map((at) => `${lab(L.find((a) => a.begin === at))}>${lab(b)}`));
    check(pick(t) === main && j(rel) === j([`${main}>${tail}`]), `remainder: ${f}: ${tail} continues ${main}, which is the default`, j([pick(t), rel]));
  }
  // not remainders: a search loop then the work from where it stopped (the search has a second exit); a second loop
  // continuing an index the first advances once per 4 elements (3/4 of n is left); the defaults as before
  for (const [f, want] of [['clang-search.O2.haswell.s', '.LBB0_12'], ['clang-pack.O2.haswell.s', '.LBB0_6']]) {
    const t = D(f);
    check(pick(t) === want && findLoops(scan(leadingSemicolons(t))).every((l) => l.remainderOf.length === 0), `remainder: ${f}: no remainder, the default ${want}`, pick(t));
  }
  // a small constant trip count is not used: in this 8x8 transform (its loops kept by a pragma) the two 8-iteration loops
  // are the work and the coefficient copy (a count from the stream) is not; hist4's merge loop has the same facts
  check(pick(D('clang-idct.O2.haswell.s')) === '.LBB0_11', 'default loop: an 8x8 transform of two 8-iteration loops beats the copy loop before it', pick(D('clang-idct.O2.haswell.s')));
  // the list and its indices are as before: -loop N, the page's lp=N, the API's loop
  const sx = preparePaste(D('clang-saxpy.O3.haswell.s'));
  check(j(sx.loops.map((l) => l.label)) === j(['.LBB0_16', '.LBB0_18', '.LBB0_8', '.LBB0_12']) && sx.choice === 2 && pick(D('clang-saxpy.O3.haswell.s'), 0) === '.LBB0_16'
    && preparePaste(D('clang-saxpy.O3.haswell.s'), { loop: 0 }).auto === false && preparePaste(D('clang-saxpy.O3.haswell.s'), { loop: 'whole' }).auto === false,
  'default loop: the order of the list (the indices) is unchanged; an explicit pick is not auto', j(sx.loops));
  // several functions: the default stays in the function of the first loop of the list (sum.c: dot, though count's loop
  // is vectorized; multi.s: sum, not popc's ymm loop; kernels: dot, not sum_mod's larger loop); -func: within that one
  const sum = fs.readFileSync(new URL('tests-js/fixtures/profiles/clang23-sum.s', root), 'utf8');
  const L0 = (begin, width, count, instructions) => ({ begin, inner: true, depth: 1, instructions, vector: { width, count } });
  const fnPick = (t, func) => { const p = preparePaste(t, { func }); return p.loops[p.choice].label; };
  const multi = fs.readFileSync(new URL('tests-js/fixtures/dogfood/multi.s', root), 'utf8');
  const kernels = fs.readFileSync(new URL('tests-js/fixtures/obj/kernels.elf.objdump.txt', root), 'utf8');
  check(pick(sum) === '.LBB0_9' && fnPick(sum, 'count') === '.LBB1_6' && fnPick(sum, 'dot') === '.LBB0_9' && pick(multi) === '.LBB0_9' && fnPick(multi, 'popc') === '.LBB2_8'
    && pick(kernels) === '0x30' && fnPick(kernels, 'sum_mod') === '0x2b5',
  'default loop: in the function of the first loop, never another function\'s; -func ranks within its function', j([pick(sum), pick(multi), pick(kernels)]));
  check(defaultLoop([{ ...L0(1, 0, 0, 5), function: 'a' }, { ...L0(9, 512, 9, 60), function: 'b' }, { ...L0(20, 128, 2, 7), function: 'a' }]) === 2
    && defaultLoop([{ ...L0(1, 0, 0, 5), function: null }, { ...L0(9, 512, 9, 60) }]) === 1, 'default loop: loops in no function are one group');
  const u8 = preparePaste(fs.readFileSync(new URL('tests-js/fixtures/cli/count_u8.hsw.s', root), 'utf8'));
  check(u8.loops[u8.choice].depth === 2 && u8.loops[u8.choice].inner, 'default loop: only the deepest innermost loops (clang notes)', j(u8.loops));
  // clang's notes of a 3-deep nest run over three lines ("Parent Loop BB0_17 Depth=1", "Parent Loop BB0_18 Depth=2",
  // "=>    This Inner Loop Header: Depth=3"): the k loop is 3 deep and the default (not the 2-deep loops clearing C, as
  // when only the first two lines were read); the list keeps the order it had then (listDepth), so an index names
  // the loop it named
  const mm3 = preparePaste(D('clang-mm3.O2.haswell.s'));
  check(j(mm3.loops.map((l) => `${l.label}:${l.depth}`)) === j(['.LBB0_8:2', '.LBB0_11:2', '.LBB0_4:2', '.LBB0_17:1', '.LBB0_28:3', '.LBB0_25:3', '.LBB0_18:2', '.LBB0_2:1'])
    && mm3.choice === 4 && mm3.auto, 'default loop: a 3-deep nest: its depth from the whole note; the list in its old order', j(mm3.loops.map((l) => `${l.label}:${l.depth}`)));
  // the rule on made-up loops: width, then vector instructions, then instructions, then the first; only the first group
  const L = (begin, width, count, instructions, depth = 1, inner = true) => ({ begin, inner, depth, instructions, vector: { width, count } });
  check(defaultLoop([L(1, 256, 2, 5), L(9, 128, 20, 40)]) === 0 && defaultLoop([L(1, 256, 2, 5), L(9, 256, 3, 4)]) === 1 && defaultLoop([L(1, 0, 0, 5), L(9, 0, 0, 6)]) === 1
    && defaultLoop([L(1, 0, 0, 6), L(9, 0, 0, 6)]) === 0 && defaultLoop([L(1, 0, 0, 5, 2), L(9, 512, 9, 60, 1)]) === 0 && defaultLoop([]) === -1,
  'default loop: zmm/ymm/xmm, then vector instructions, then instructions, then the first; never a shallower loop');
  // vectorWidth: [mnemonic, operands, width]
  const W = [
    ['addss', 'xmm0, xmm1', 0], ['vmulsd', 'xmm0, xmm1, xmm2', 0], ['vfmadd231sd', 'xmm0, xmm1, qword ptr [rdi]', 0], ['movss', 'xmm0, dword ptr [rdi]', 0],
    ['movsd', 'xmm0, qword ptr [rdi]', 0], ['cvtsi2sd', 'xmm0, eax', 0], ['cvtsi2sdq', '%rax, %xmm0', 0], ['vcvtsi2sdl', '(%rsi), %xmm15, %xmm6', 0],
    ['cvttsd2siq', '%xmm0, %rax', 0], ['vcvtss2usi', 'eax, xmm1', 0], ['ucomisd', 'xmm0, xmm1', 0], ['cmpsd', 'xmm0, xmm1, 1', 0], ['vmovsd', 'xmm0, xmm1, xmm2', 0],
    ['vbroadcastss', 'ymm0, xmm1', 256], ['vbroadcastss', 'xmm0, dword ptr [rdi]', 128], ['pabsd', 'xmm0, xmm1', 128], ['pminsd', 'xmm0, xmm1', 128],
    ['vpdpbusd', 'zmm0, zmm1, zmm2', 512], ['vpcompressd', 'zmm0 {k1}, zmm1', 512],
    ['movd', 'xmm0, eax', 0], ['vmovq', '%xmm0, %r8', 0], ['pinsrq', 'xmm0, rax, 1', 0], ['vpextrq', '$1, %xmm3, %rax', 0], ['extractps', 'eax, xmm0, 1', 0], ['movlpd', 'xmm0, qword ptr [rdi]', 0],
    ['xorps', 'xmm0, xmm0', 0], ['vxorps', '%xmm0, %xmm0, %xmm0', 0], ['vpxor', 'ymm1, ymm1, ymm1', 0], ['pxor', 'xmm0, xmm1', 128], ['vpxor', '%ymm3, %ymm0, %ymm3', 256],
    ['movaps', 'xmm1, xmm0', 0], ['vmovdqa64', 'zmm1, zmm2', 0], ['vmovdqa64', 'zmm1 {k1}, zmm2', 512], ['movaps', 'xmm0, xmmword ptr [rdi]', 128],
    ['andpd', 'xmm0, xmmword ptr [rip + .LCPI0_0]', 0], ['vandps', '%xmm1, %xmm7, %xmm7', 0], ['vandps', 'ymm0, ymm1, ymm2', 256],
    ['mulps', 'xmm0, xmm1', 128], ['vfmadd231ps', '%xmm4, %xmm2, %xmm0', 128], ['pmovmskb', 'eax, xmm0', 128], ['vpmovzxbq', '(%rdi,%rcx), %ymm3', 256], ['movhps', 'xmm0, qword ptr [rdi]', 128],
    ['vextracti128', '$1, %ymm3, %xmm1', 256], ['vcvtdq2pd', 'ymm0, xmm1', 256], ['vpcmpeqb', 'k1, zmm0, zmmword ptr [rdi]', 512],
    ['add', 'rax, rbx', 0], ['paddb', 'mm0, mm1', 0], ['kmovw', 'k1, eax', 0],
  ];
  const bad = W.filter(([m, o, w]) => vectorWidth(m, o) !== w);
  check(bad.length === 0, 'vectorWidth: packed instructions count with their widest register; scalar float, element moves, zero idioms, copies and xmm FP logic do not', j(bad.map(([m, o]) => [m, o, vectorWidth(m, o)])));
}

// --- with the real assembler ---------------------------------------------------------------------------------------------
const asmPath = new URL('assembler/dist/wuica_asm.wasm', root);
if (!fs.existsSync(asmPath)) {
  console.log('(the assembler is missing: only the plans)');
} else {
  const wa = await WasmAssembler.create(fs.readFileSync(asmPath));
  const A = withRegions(wa);
  const an = (t, loop = 'auto', syntax = 'intel') => A.assemble(t, syntax, { loop });
  const plain = async (t, s = 'intel') => hex((await wa.assemble(t, s)).bytes);

  // gcc -S: the whole function gives the bytes of its loop alone (the hand-trimmed loop of the dogfood run)
  const CRC_LOOP = '.L3:\n\tcrc32\trax, QWORD PTR [rdi+rdx]\n\tcrc32\trax, QWORD PTR [rdi+8+rdx]\n\tadd\trdx, 16\n\tcmp\trdx, rsi\n\tjb\t.L3\n';
  const crc = await an(fx('crc_a.s'));
  check(crc.ok && hex(crc.bytes) === await plain(CRC_LOOP), 'gcc -S crc_a: the loop .L3, as trimmed by hand', hex(crc.bytes));
  check(crc.loop && crc.loop.index === 0 && crc.loop.count === 1 && crc.loop.name === 'loop .L3' && crc.loop.line === 23 && crc.loop.endLine === 28, 'the loop: index, name, lines', j(crc.loop));
  const crcWhole = await an(fx('crc_a.s'), 'whole');
  check(crcWhole.ok && crcWhole.bytes.length > 60 && crcWhole.loop === null && crcWhole.choosable, "loop 'whole': the whole function", hex(crcWhole.bytes));
  check(hex((await an(fx('crc_a.s'), 0)).bytes) === hex(crc.bytes), 'loop 0 is the auto pick');
  const bad = await an(fx('crc_a.s'), 2);
  check(!bad.ok && /not the index of a loop/.test(bad.diagnostics[0].message), 'a loop index out of range: an error', j(bad.diagnostics));

  // the scan loop: its exit (jnb .L53) in the function keeps the compiler's distance; trimmed, .Lout is not taken
  const scanFn = await an(fx('scan_a.s'));
  check(scanFn.ok && hex(scanFn.bytes).startsWith('4883c220') && hex(scanFn.bytes).endsWith('74ea') && scanFn.bytes.length === 22, 'gcc -S scan_a: the loop .L49 (exit and back-branch short)', hex(scanFn.bytes));
  const SCAN = '.L:\n\tadd    rdx,0x20\n\tcmp    rdx,rsi\n\tjae    .Lout\n\tvpcmpeqb ymm0,ymm1,YMMWORD PTR [rdi+rdx*1]\n\tvpmovmskb ecx,ymm0\n\ttest   ecx,ecx\n\tje     .L\n';
  const scan1 = await an(SCAN);
  check(scan1.ok && scan1.bytes.length === 22 && hex(scan1.bytes).includes('730d'), 'jae .Lout (undefined): assembles, short, to the end of the loop', hex(scan1.bytes));
  check(scan1.diagnostics.some((d) => d.severity === 'note' && d.line === 4 && /\.Lout/.test(d.message)), 'jae .Lout: a note', j(scan1.diagnostics));
  check(!(await A.assemble(SCAN, 'intel')).ok, 'without loop finding (the converter): .Lout is still an error');
  // item 3: a non-local undefined target is not a rel32 relocation any more
  const scan2 = await an(SCAN.replace('.Lout', 'out'));
  check(scan2.ok && hex(scan2.bytes) === hex(scan1.bytes), 'jae out (undefined, non-local): the same short exit, not a rel32 relocation', hex(scan2.bytes));
  const jmpOut = await an('.L1:\n  add rax, 1\n  jmp out\n  dec rcx\n  jnz .L1\n');
  check(jmpOut.ok && jmpOut.diagnostics.some((d) => d.severity === 'warning' && d.line === 3 && /out is not defined/.test(d.message)), 'jmp out (undefined): a warning', j(jmpOut.diagnostics));
  const call = await an('.L1:\n  call memcpy\n  dec rcx\n  jnz .L1\n');
  check(call.ok && call.diagnostics.length === 0, 'call memcpy: no warning (a call is a relocation anyway)', j(call.diagnostics));

  // objdump: Intel with bytes, without bytes, AT&T; the loop at 0x10 and its alignment
  const PSUM = '0314878914864 8ffc04839c175f2'.replace(/ /g, '');
  for (const [name, syntax] of [['psum.objdump', 'intel'], ['psum.noraw', 'intel'], ['psum.att', 'att']]) {
    const r = await an(fx(name), 'auto', syntax);
    check(r.ok && hex(r.bytes) === PSUM && r.loop?.address === 0x10 && r.alignment === 16, `objdump ${name}: the loop at 0x10 (jne 10 <psum+0x10>), alignment 16`, j([hex(r.bytes), r.loop, r.diagnostics]));
  }
  // the bytes of an objdump line are used as they are, even where the text has another encoding
  const odBytes = await an('   0:\t48 81 c0 01 00 00 00 \tadd    rax,0x1\n   7:\t48 ff c9             \tdec    rcx\n   a:\t75 f4                \tjne    0 <f>\n');
  check(odBytes.ok && hex(odBytes.bytes) === '4881c0010000004 8ffc975f4'.replace(/ /g, ''), 'objdump with bytes: those bytes (add rax, imm32 stays 7 bytes)', hex(odBytes.bytes));
  // a line the assembler rejects outside the loop, without bytes, is left out
  const pad = await an('  10:\tadd edx, [rdi+rax*4]\n  13:\tinc rax\n  16:\tjne 10 <f+0x10>\n  18:\tdata16 cs nopw 0x0(%rax,%rax,1)\n');
  check(pad.ok && hex(pad.bytes) === '031487 48ffc0 75f8'.replace(/ /g, ''), 'objdump: padding the assembler rejects (after the loop) is left out', j([hex(pad.bytes), pad.diagnostics]));

  // ';' comments
  const semi = await an('; the loop\n.L1:\n  add rax, 1 ; one\n  dec rcx; jnz .L1 ; back\n');
  check(semi.ok && hex(semi.bytes) === await plain('.L1:\n add rax, 1\n dec rcx\n jnz .L1\n'), "';' comments: at the start of a line and after a statement; ';' between statements stays a separator", j(semi.diagnostics));
  const semi2 = await wa.assemble('add rax, 1 ; one', 'intel');
  check(!semi2.ok, "(LLVM alone rejects '; one')");
  // after a statement: what does not assemble is a comment (nothing after ';' makes a valid line an error); a note only if
  // it starts with a mnemonic; what assembles is assembled, with a note unless written as GNU as chains ("dec rcx; jnz")
  const typo = await an('  add rax, 1 ; addd rbx, 2\n');
  check(typo.ok && hex(typo.bytes) === '4883c001' && typo.diagnostics.length === 0, "after ';', a non-mnemonic: a comment, silently", j(typo.diagnostics));
  const prose = await an('  add rax, [rdi] ; a[i], next\n  add rbx, 1 ; rax = sum\n');
  check(prose.ok && prose.bytes.length === 7, "';' comments with brackets, commas and '=' in them", j(prose.diagnostics));
  const mnem = await an('  add rax, 1 ; add the next element\n');
  check(mnem.ok && hex(mnem.bytes) === '4883c001' && mnem.diagnostics.length === 1 && mnem.diagnostics[0].severity === 'note' && /text after ';' taken as a comment/.test(mnem.diagnostics[0].message), "after ';', a mnemonic that does not assemble: a comment, with a note", j(mnem.diagnostics));
  const sep = await an('.L1:\n  add rax, [rdi]\n  add rdi, 8 ; call helper\n  dec rcx\n  jnz .L1\n');
  check(sep.ok && /e8000000/.test(hex(sep.bytes)) && sep.diagnostics.some((d) => d.severity === 'note' && d.line === 3 && d.message === "';' separates statements: 'call helper' was assembled (use # for a comment)"), "after ' ; ', an instruction that assembles: assembled, with a note naming it", j(sep.diagnostics));
  const gas = await an('1:\n  add rax, 1\n  dec rcx; jnz 1b\n');
  check(gas.ok && gas.diagnostics.length === 0 && hex(gas.bytes) === await plain('1:\n add rax, 1\n dec rcx\n jnz 1b\n'), "GNU as chaining ('dec rcx; jnz 1b'): no note", j(gas.diagnostics));
  for (const c of ['loop back', 'not taken', 'add the next element', 'i++', 'sum += a[i]', 'x = y', 'mul by 2', 'in loop', 'or else', 'jne next']) {
    const r = await an(`.L1:\n  add rax, [rdi]\n  add rdi, 8 ; ${c}\n  dec rcx\n  jnz .L1\n`);
    check(r.ok, `after ';', "${c}" never makes the line an error`, j(r.diagnostics));
  }
  const semiPlain = await A.assemble('  add rax, 1 ; one\n', 'intel');
  check(semiPlain.ok && hex(semiPlain.bytes) === '4883c001', "';' comments also without loop finding (the converter)", j(semiPlain.diagnostics));

  // a function without a loop: its body
  const q = await an('Q_rsqrt:\n  push rbp\n  mov rbp, rsp\n  movss DWORD PTR [rbp-20], xmm0\n  mulss xmm0, xmm0\n  pop rbp\n  ret\n');
  check(q.ok && hex(q.bytes) === await plain('movss DWORD PTR [rbp-20], xmm0\n  mulss xmm0, xmm0\n') && q.loop?.name === 'body', 'no loop: the body (no prologue)', j([hex(q.bytes), q.loop]));

  // nothing changes for a text that is one loop (the built-in examples)
  let same = 0;
  for (const exm of [...EXAMPLES, ...CLASSIC_EXAMPLES]) {
    for (const syntax of ['intel', 'att']) {
      const t = exm.text?.[syntax];
      if (t == null) continue;
      const a = await A.assemble(t, syntax), b = await an(t, 'auto', syntax);
      if (hex(a.bytes) === hex(b.bytes) && !b.choosable && b.loop === null) same++;
      else check(false, `example ${exm.id} (${syntax}): the same bytes with loop finding`, j(b.loop));
    }
  }
  check(same > 10, 'the examples: unchanged', String(same));

  // review round 1 ------------------------------------------------------------------------------------------------------
  // objdump whose branch target looks like a GNU numeric label (1b): an address
  const od1b = '0000000000000000 <psum>:\n   0:\t85 f6                \ttest   esi,esi\n   2:\t7e 1f                \tjle    23 <psum+0x23>\n   4:\t31 c0                \txor    eax,eax\n'
    + '  1b:\t03 14 87             \tadd    edx,DWORD PTR [rdi+rax*4]\n  1e:\t48 83 c0 01          \tadd    rax,0x1\n  22:\t48 39 c6             \tcmp    rsi,rax\n  25:\t75 f4                \tjne    1b <psum+0x1b>\n  27:\tc3                   \tret\n';
  const r1 = await an(od1b);
  check(r1.ok && hex(r1.bytes) === '0314874883c0014839c675f4' && r1.loop?.address === 0x1b, 'objdump: jne 1b <psum+0x1b> is the address 0x1b', j([hex(r1.bytes), r1.loop, r1.diagnostics]));
  const noraw1b = od1b.split('\n').slice(1).map((l) => l.replace(/^(\s*[0-9a-f]+:)\t[0-9a-f ]+\t/, '$1\t')).join('\n');
  check(hex((await an(noraw1b)).bytes) === '0314874883c0014839c675f4', 'objdump without bytes and header: the same');
  check((await an('  mov ecx, 5\n10: add rax, 1\n  dec ecx\n  jne 10b\n  ret\n')).loop?.name === 'loop 10b', 'GNU numeric labels (10: … jne 10b) still work');
  // CRLF
  const crlf = await an(fx('psum.objdump').replace(/\n/g, '\r\n'));
  check(crlf.ok && crlf.loop?.address === 0x10 && hex(crlf.bytes) === PSUM, 'objdump with CRLF line ends', j(crlf.loop));
  check((await an('  mov ecx, 5\r\n.L1:\r\n  add rax, 1\r\n  dec ecx\r\n  jnz .L1\r\n')).loop?.name === 'loop .L1' && preparePaste('a\rb').text === 'a\nb', 'CRLF and a lone CR in assembly');
  // a rejected line inside the analyzed code is an error (with its line); only lines outside the pick are dropped
  const badText = '   0:\tadd rax,0x1\n   4:\tfoo rbx\n   7:\tdec rcx\n   a:\tjne 0 <f>\n';
  const badW = await an(badText, 'whole');
  check(!badW.ok && badW.diagnostics[0].line === 2, 'objdump, whole: a line the assembler rejects is an error', j(badW.diagnostics));
  const badN = await an('   0:\tadd rax,0x1\n   4:\tfoo rbx\n   7:\tdec rcx\n   a:\timul rax,rbx\n');
  check(!badN.ok && badN.diagnostics[0].line === 2, 'objdump without a loop: a rejected line is an error', j(badN.diagnostics));
  // .text.startup (gcc's main), -ffunction-sections
  const main = '\t.text\n\t.section\t.text.startup,"ax",@progbits\n\t.globl\tmain\n\t.type\tmain, @function\nmain:\n\txor\teax, eax\n\tmov\tecx, 100\n.L2:\n\tadd\trax, rcx\n\tdec\trcx\n\tjne\t.L2\n\tret\n';
  const rm = await an(main);
  check(rm.ok && hex(rm.bytes) === '4801c848ffc975f8' && rm.choosable, 'main in .text.startup: its loop', j([hex(rm.bytes), rm.diagnostics]));
  check(hex((await an(main, 'whole')).bytes) === '31c0b9640000004801c848ffc975f8c3', 'main in .text.startup, whole: all of it');
  check(hex((await an(main.replace('.text.startup', '.text.main'))).bytes) === '4801c848ffc975f8', '-ffunction-sections (.text.main)');
  // the pick fails: the choice is still offered (whole is reachable)
  const failPick = await an('f:\n  mov ecx, 9\n.L1:\n  addd rax, 1\n  dec rcx\n  jnz .L1\n  ret\n');
  check(!failPick.ok && failPick.choosable && failPick.loops.length === 1, 'a pick that does not assemble: still choosable', j(failPick));
  // a tail call jumping back to an earlier function is not a loop
  const tail = 'impl:\n  lea eax, [rdi+rdi]\n  ret\nwrapper:\n  add edi, 1\n  jmp impl\nsum:\n  xor eax, eax\n.L3:\n  add eax, DWORD PTR [rdi]\n  add rdi, 4\n  cmp rdi, rsi\n  jne .L3\n  ret\n';
  const rt = await an(tail);
  check(rt.loop?.name === 'loop .L3' && rt.loops.length === 1, 'a backward tail call (jmp impl) is not a loop: the loop .L3', j(rt.loops));
  check(findLoops(scan('\t.globl\tg\nf:\n  add rax, 1\ng:\n  dec rcx\n  jnz f\n')).length === 0, 'a span over a .globl function label is not a loop');
  // hex-looking labels (a:, b:) are labels, not objdump; whole means no pick
  const ab = 'a: add rax, 1\nb: dec rcx\n   jnz a\n';
  check(!fromObjdump(ab).objdump && preparePaste(ab).loops.length === 1, 'a: / b: labels: assembly, not objdump');
  const rab = await an(ab);
  check(rab.ok && hex(rab.bytes) === '4883c00148ffc975f7' && rab.diagnostics.length === 0, 'a: / b: with jnz a: the 2-instruction loop', j([hex(rab.bytes), rab.diagnostics]));
  check(!fromObjdump('a: add rax, 1\nb: dec rcx\nc: jnz a\n').objdump, 'a:/b:/c: all prefixed: steps of 1 byte do not fit "add rax, 1": not objdump');
  check(fromObjdump('  40: crc32 rax, qword ptr [rdi]\n  45: add rdi, 8\n  49: dec rcx\n  4c: jne 40\n').objdump, '40: crc32 … (every line addressed, plausible steps): objdump');
  check((await an(fx('crc_a.s'), 'whole')).loop === null && preparePaste(fx('psum.noraw'), { loop: 'whole' }).pick === null, "loop 'whole': never a pick");
}

// --- objdump continuation lines; time linear in the text -------------------------------------------------------------
{
  // objdump -d prints a 15-byte nop on three lines (7 + 7 + 1 bytes): the instruction is its 15 bytes, each once, in
  // order
  const three = ['0000000000000000 <f>:', '   0:\t48 83 c0 01          \tadd    $0x1,%rax',
    '   4:\t66 66 66 66 66 66 2e \tdata16 data16 data16 data16 data16 cs nopw 0x0(%rax,%rax,1)', '   b:\t0f 1f 84 00 00 00 00 ', '  12:\t00 ',
    '  13:\t48 ff c9             \tdec    %rcx', '  16:\t75 e8                \tjne    0 <f>'].join('\n');
  const od = fromObjdump(three);
  const nop = '   .byte 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x2e, 0x0f, 0x1f, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00';
  check(od.bytes.get(3) === nop && !od.bytes.has(4) && !od.bytes.has(5) && od.bytes.get(6) === '  .byte 0x48, 0xff, 0xc9', 'objdump: an instruction on three lines is its bytes once', j([...od.bytes]));
  check(preparePaste(three).text.split('\n')[2] === nop, 'objdump: the three-line instruction is assembled as its 15 bytes');

  // Each kind of text below is 64 KB, the time is linear in the text (milliseconds), so 2 s is a generous bound. (The
  // texts whose cost was in the length of one line, or of a run of lines, are 128 KB or more: at 64 KB that cost was not
  // always seconds.)
  const KB64 = 64 * 1024;
  const fill = (unit, size = KB64) => { let t = '', i = 0; while (t.length < size) t += unit(i++); return t; };
  const fast = (what, f) => { const t0 = performance.now(); f(); const ms = performance.now() - t0; check(ms < 2000, `time linear in the text: ${what}`, `${ms.toFixed(0)} ms`); };
  // the loops and their spans (findLoops)
  fast('one-line loops in a row', () => preparePaste(fill((i) => `.L${i}: jne .L${i}\n`)));
  fast('numeric labels and branches to them', () => preparePaste(fill(() => '1: jne 1b\n')));
  const n = Math.floor(KB64 / 15);
  fast('nested loops over function labels', () => preparePaste(Array.from({ length: n }, (_, i) => `f${i}:\n`).join('') + Array.from({ length: n }, (_, i) => `jmp f${n - 1 - i}\n`).join('')));
  // (each loop is the remainder of every one before it: the list of them is quadratic, so 16 KB)
  fast('loops in a row that continue each other\'s counter', () => preparePaste(fill((i) => `.L${i}:\n  add rax, 1\n  cmp rax, rbx\n  jb .L${i}\n`, 16 * 1024)));
  // objdump: continuation lines, a line with many '<', a long run of white space in a line
  fast('objdump continuation lines', () => preparePaste('0000000000000000 <f>:\n   0:\t90 \tnop\n' + fill((i) => `  ${(i + 1).toString(16)}:\t00\n`)));
  fast("an objdump line with many '<'", () => preparePaste(`0000000000000000 <f>:\n   0:\t90 \tnop\n   1:\t90 \tnop ${'<'.repeat(4 * KB64)}\n`));
  fast('an objdump line with a long run of white space', () => preparePaste(`0000000000000000 <f>:\n   0:\t90 \tnop\n   1:\t90 \tnop${' '.repeat(4 * KB64)}x\n`));
  // operands (vectorWidth, the remainder loops' operandsOf): one line of many commas
  fast('an instruction with many commas', () => preparePaste(`.L1:\n  vaddps xmm0${','.repeat(4 * KB64)}\n  jne .L1\n`));
  // region markers: empty lines and lines of white space
  fast('empty lines', () => preparePaste('\n'.repeat(2 * KB64) + 'nop'));
  fast('lines of white space', () => preparePaste(' \n'.repeat(KB64) + 'nop'));
  // clang's loop notes: many labels on one line before many note lines
  fast('many labels on a line before note lines', () => preparePaste(fill((i) => `a${i}:`, 2 * KB64).slice(0, 2 * KB64) + '\n' + '# Loop\n'.repeat(2 * KB64 / 7)));
  // block comments: an unterminated one, many times (512 KB)
  fast('unterminated block comments', () => { preparePaste('/* '.repeat(8 * KB64 / 3)); codeModeError('/* '.repeat(8 * KB64 / 3)); });
}

// --- an address range of objdump text (the npm CLI's -range) ---------------------------------------------------------
{
  check(j(parseRange('0x30:0x9f')) === j({ start: 0x30, end: 0x9f }) && j(parseRange('30+16')) === j({ start: 0x30, end: 0x40 })
    && j(parseRange('0x30+0x10')) === j({ start: 0x30, end: 0x40 }) && j(parseRange({ start: 1, end: 2 })) === j({ start: 1, end: 2 }), 'parseRange: START:END, START+LENGTH, {start, end}');
  check(/is empty/.test(parseRange('40:30').error) && /is not START:END/.test(parseRange('0x30').error) && /is not START:END/.test(parseRange('g:1').error), 'parseRange: errors');
  const od = '0000000000000000 <f>:\n   0:\t48 01 d8 \tadd rax, rbx\n   3:\t48 ff c9 \tdec rcx\n   6:\t75 f8 \tjne 0 <f>\n   8:\tc3 \tret\n';
  const p = preparePaste(od, { range: '0:8' });
  check(p.choice === 'range' && p.pick.begin === 2 && p.pick.end === 4 && j(p.pick.lines) === '[2,3,4]' && p.alignment === 0 && loopName(p) === 'range 0x0:0x8', 'range: the instructions in it', j(p.pick));
  check(p.range.branchTo === 0 && p.range.function === 'f' && p.text.split('\n')[4] === '', 'range: its last branch; the lines after it blank', j(p.range));
  const one = preparePaste(od, { range: '3+3' });
  check(one.choice === 'range' && j(one.pick.lines) === '[3]' && one.alignment === 3, 'range: one instruction', j(one.pick));
  check(/no instruction starts at 0x1 \(it is inside the instruction at 0x0, 3 bytes\); the nearest instruction boundaries are 0x0 and 0x3/.test(preparePaste(od, { range: '1:8' }).error), 'range: not at an instruction');
  check(/the end 0x7 is inside the instruction at 0x6/.test(preparePaste(od, { range: '0:7' }).error), 'range: an end inside an instruction');
  check(/the text has no addresses/.test(preparePaste('add rax, 1', { range: '0:4' }).error) && /not with loop 0/.test(preparePaste(od, { range: '0:8', loop: 0 }).error)
    && /not with func/.test(preparePaste(od, { range: '0:8', func: 'f' }).error), 'range: no addresses; with a loop or func');
}

console.log(`${count} loop-find checks, ${failed} failed`);
process.exit(failed ? 1 : 0);
