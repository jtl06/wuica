// What a loop advances per iteration, and B's work against A's (web/js/steps.js): the hint of A–B, wuica diff and MCP,
// the `elems` offer of single mode. Labels as the analyzer prints them.
//   node tests-js/web_steps.mjs [web/dist]
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const DIST = path.resolve(process.argv[2] ?? 'web/dist');
const { loopSteps, inductionSteps, indexElements, compareSteps, ratioText, MAX_ELEMENTS } = await import(pathToFileURL(path.join(DIST, 'js/steps.js')).href);
const { LIMITS } = await import(pathToFileURL(path.join(DIST, 'js/url-state.js')).href);
let failed = 0;
function check(ok, what, info = '') {
  if (!ok) failed++;
  console.log(`${ok ? 'ok  ' : 'FAIL'}  ${what}${ok ? '' : `  ${info}`}`);
}
const j = JSON.stringify;
const same = (a, b, what) => check(j(a) === j(b), what, `${j(a)} instead of ${j(b)}`);
// a loop of these instructions (each "text" or ["text", bytes of machine code, the byte repeated])
const loop = (...ls) => ({ mode: 'loop', rows: ls.map((l) => (Array.isArray(l) ? { kind: 'instr', label: l[0], opcode: (l[2] ?? '00').repeat(l[1]) } : { kind: 'instr', label: l })) });
const steps = (...ls) => inductionSteps(loop(...ls));
const rel = (a, b) => { const x = compareSteps(loop(...a), loop(...b)); return x.known === 'differ' ? [x.ratio, x.per, `${x.a.register} ${x.a.step}`, `${x.b.register} ${x.b.step}`] : x.known; };

// ---- the steps of one loop
same(steps('add rax, qword ptr [rdi+rcx*8]', 'add rcx, 0x4', 'cmp rcx, rdx'), ['rcx += 4 per iteration (index; ×8 bytes in [rdi+rcx*8])'], 'a scaled index');
same(steps('vaddps ymm0, ymm0, ymmword ptr [r13+0x20]', 'add r13, 0x40'), ['r13 += 64 per iteration (bytes; the base of [r13+0x20])'], 'a base');
same(steps('movups xmm0, xmmword ptr [rdi]', 'sub rdi, 0xffffffffffffff80'), ['rdi += 128 per iteration (bytes; the base of [rdi])'], 'sub of −128, printed as 64 bits: += 128');
same(steps('movups xmm0, xmmword ptr [rdi]', 'add rdi, 0xfffffffffffffff0'), ['rdi -= 16 per iteration (bytes; the base of [rdi])'], 'add of a negative number: -=');
same(steps('mov eax, dword ptr [rdi]', 'lea rdi, [rdi+0x20]'), ['rdi += 32 per iteration (bytes; the base of [rdi])'], 'lea r, [r+n] is a step');
same(steps('mov al, byte ptr [rdi+rcx*1]', 'add rcx, 0x8', 'mov ecx, dword ptr [rsi]'), [], 'a register that is also loaded (its 32-bit name) does not advance by a constant');
same(steps('nop word ptr [rax+rax*1]', 'inc rax', 'cmp rax, rdx'), ['rax += 1 per iteration (register step)'], 'padding is no address');
same(loopSteps({ mode: 'unroll', rows: [] }), [], 'none for a block without a branch');

// ---- the elements of a scaled index
same(indexElements(loop('movss xmm0, dword ptr [rdi+rcx*4]', 'add rcx, 0x4')), 4, 'elems: [rdi+rcx*4], add rcx, 4: 4');
same(indexElements(loop('movss xmm0, dword ptr [rdi]', 'add rdi, 0x4')), null, 'elems: byte steps give none');
same(indexElements(loop('movss xmm0, dword ptr [rdi+rcx*4]', 'inc rcx')), null, 'elems: a step of 1 gives none');
same(indexElements(loop('mov eax, dword ptr [rdi+rcx*4]', 'mov dword ptr [rsi+rdx*4], eax', 'add rcx, 0x4', 'add rdx, 0x8')), null, 'elems: two indices with other steps give none');
// (at 0: 5 bytes, 0x2 past the branch's own address is inside the 13 bytes)
same(indexElements(loop(['mov eax, dword ptr [rdi+rcx*4]', 3], ['jz 0x4', 2], ['inc eax', 2], ['add rcx, 0x4', 4], ['jnz 0xfffffffffffffff5', 2])), null, 'elems: a branch inside the loop gives none');

// ---- B's work against A's
const A = ['movss xmm0, dword ptr [rdi+rax*1]', 'add rax, 0x4', 'cmp rax, rdx'], B = ['vmovups ymm0, ymmword ptr [rdi+rax*1]', 'vmovups ymm1, ymmword ptr [rdi+rax*1+0x20]', 'add rax, 0x40', 'cmp rax, rdx'];
same(rel(A, B), [16, [1, 16], 'rax 4', 'rax 64'], 'work: rax += 4 against rax += 64: ×16, elems 1 and 16');
same(rel(B, A), [1 / 16, [16, 1], 'rax 64', 'rax 4'], 'work: the other way round: ×1/16');
same(rel(['mov eax, dword ptr [rdi+rcx*4]', 'add rcx, 0x8'], ['mov eax, dword ptr [rdi+rcx*4]', 'add rcx, 0x20']), [4, [8, 32], 'rcx 8', 'rcx 32'], 'work: a scaled index: its own elements');
same(rel(['mov eax, dword ptr [rdi+rcx*4]', 'inc rcx'], ['movups xmm0, xmmword ptr [rdi+rcx*1]', 'add rcx, 0x10']), [4, [1, 4], 'rcx 1', 'rcx 16'], 'work: an index of dwords against one of bytes: by bytes');
same(rel(['mov eax, dword ptr [rdi]', 'add rdi, 0x20'], ['mov eax, dword ptr [rdi]', 'add rdi, 0x30']), [1.5, [2, 3], 'rdi 32', 'rdi 48'], 'work: 32 against 48: ×1.5, elems 2 and 3');
same(rel(['mov eax, dword ptr [rdi]', 'sub rdi, 0xffffffffffffffc0'], ['mov eax, dword ptr [rdi]', 'sub rdi, 0xffffffffffffff80']), [2, [1, 2], 'rdi 64', 'rdi 128'], 'work: sub of negative numbers');
same(rel(A, [...A, 'nop']), 'same', 'work: the same step is the same work');
same(rel(A, ['movss xmm0, dword ptr [rdi+rcx*1]', 'add rcx, 0x4', 'cmp rcx, rdx']), 'same', 'work: the same distance of another register is the same work');
same(rel(A, ['movups xmm0, xmmword ptr [rdi+rcx*1]', 'add rcx, 0x40', 'cmp rcx, rdx']), [16, [1, 16], 'rax 4', 'rcx 64'], 'work: other registers, every address 16 times as far');
same(rel(['mov ebx, dword ptr [rdi+rax*4]', 'inc rax'], ['vmovups ymm0, ymmword ptr [rdi+rcx*4]', 'add rcx, 0x20']), [32, [1, 32], 'rax 1', 'rcx 32'], 'work: other registers, a scaled index');
same(rel(['mov ebx, [rdi]', 'mov [rsi], ebx', 'add rdi, 0x4', 'add rsi, 0x4'], ['mov ebx, [r8]', 'mov [r9], ebx', 'add r8, 0x40', 'add r9, 0x4']), null, 'silent: other registers, their factors disagree');
same(rel(['mov eax, [rdi]', 'mov [rsi], eax', 'add rdi, 0x4', 'add rsi, 0x4'], ['mov eax, [rdi]', 'mov [rsi], eax', 'add rdi, 0x40', 'add rsi, 0x4']), null, 'silent: the common registers disagree');
same(rel(['mov eax, [rdi]', 'add rdi, 0x4'], ['mov eax, [rdi]', 'add rdi, 0xfffffffffffffffc']), null, 'silent: other directions');
same(rel(['imul rax, rbx', 'sub rcx, 0x1', 'cmp rcx, rdx'], ['imul rax, rbx', 'sub rcx, 0x4', 'cmp rcx, rdx']), null, 'silent: a counter no address uses');
same(rel(['mov rdi, qword ptr [rdi]', 'test rdi, rdi', 'jnz 0x0'], ['mov rdi, qword ptr [rdi]', 'mov rdi, qword ptr [rdi]', 'mov rdi, qword ptr [rdi]', 'test rdi, rdi', 'jnz 0x0']), null, 'silent: no steps, and B is much longer');
same(rel(['mov rdi, qword ptr [rdi]', 'test rdi, rdi', 'jnz 0x0'], ['mov rdi, qword ptr [rdi+0x8]', 'test rdi, rdi', 'jnz 0x0']), 'same', 'no steps, about the same length: taken as the same work');
{ const x = [['mov eax, dword ptr [rdi]', 2], ['jz 0x4', 2], ['inc eax', 2], ['add rdi, 0x4', 4], ['jnz 0xfffffffffffffff6', 2]], y = x.map(([t, n]) => [t.replace('rdi, 0x4', 'rdi, 0x10'), n, '11']);
  same(rel(x, y), null, 'silent: a branch inside a loop'); }
same(rel(['mov eax, dword ptr [rdi]', 'add rdi, 0x1'], ['mov eax, dword ptr [rdi]', 'add rdi, 0x20001'])[1], null, 'no elems beyond the field\'s range');
same(compareSteps({ mode: 'unroll', rows: [] }, loop(...A)).known, null, 'silent: a block without a branch');
same([16, 1.5, 1 / 4, 1 / 1.5].map(ratioText), ['×16', '×1.5', '×1/4', '×1/1.5'], 'ratioText');
same(MAX_ELEMENTS, LIMITS.aWork[1], 'the range of the elems field');

console.log(failed ? `${failed} check(s) failed` : 'all checks passed');
process.exit(failed ? 1 : 0);
