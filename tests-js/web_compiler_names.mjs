// Tests of pasted compiler text (web/js/compiler-names.js: C++ names, undefined constants, GCC's and MSVC's own spellings),
// of the brackets check (web/js/assembler.js, bracketErrors) and of the note for a loop's own branch (loop-find.js), with
// the real assembler. The texts of fixtures/compiler-names/ce.json are Compiler Explorer's, with demangled names and with
// the mangled ones: both must give the same code. Usage: node tests-js/web_compiler_names.mjs
import fs from 'node:fs';
import { WasmAssembler, bracketErrors } from '../web/js/assembler.js';
import { assembleMarked } from '../web/js/asm-regions.js';
import { plainNames, originalNames } from '../web/js/compiler-names.js';
import { preparePaste } from '../web/js/loop-find.js';
import { branchLabels, analyzedLines } from '../web/js/branch-label.js';

let failed = 0, count = 0;
function check(cond, what, detail = '') { count++; if (!cond) { failed++; console.log(`FAIL ${what}${detail ? ': ' + detail : ''}`); } }
const j = JSON.stringify;
const asm = await WasmAssembler.create(fs.readFileSync(new URL('../assembler/dist/wuica_asm.wasm', import.meta.url)));
const paste = (text, syntax = 'intel', loop = 'auto') => assembleMarked((t) => asm.assemble(t, syntax), text, { loop });
const hex = (r) => (r.ok ? Buffer.from(r.bytes).toString('hex') : `ERR ${j(r.diagnostics)}`);
const errors = (r) => (r.ok ? 'ok' : r.diagnostics.filter((d) => d.severity === 'error').map((d) => `${d.line}:${d.column} ${d.message}`).join(' | '));

// ---- whole outputs of compilers ------------------------------------------------------------------------------------------
const ce = JSON.parse(fs.readFileSync(new URL('./fixtures/compiler-names/ce.json', import.meta.url), 'utf8'));
for (const t of ce.texts) {
  const what = `${t.compiler} ${t.options} ${t.syntax}`;
  const p = plainNames(t.text);
  check(p.text.length === t.text.length && p.text.split('\n').every((l, i) => l.length === t.text.split('\n')[i].length), `${what}: every line as long as in the text`);
  const all = await paste(t.text, t.syntax, 'whole'), raw = await paste(t.mangled, t.syntax, 'whole');
  check(all.ok && hex(all) === hex(raw), `${what}: the same code as with mangled names`, errors(all) + errors(raw));
  const loops = preparePaste(t.text).loops, rawLoops = preparePaste(t.mangled).loops;
  check(loops.length >= 5 && j(loops.map((l) => [l.begin, l.end, l.label])) === j(rawLoops.map((l) => [l.begin, l.end, l.label])), `${what}: the same loops`, `${loops.length} ${rawLoops.length}`);
  check(loops.some((l) => l.function === 'dot(float const*, float const*, unsigned long)') && loops.some((l) => l.function === 'double scaled<double, 4>(double const*, long)'), `${what}: the functions by their names`, j(loops.map((l) => l.function)));
  for (let k = 0; k < loops.length; k++) check(hex(await paste(t.text, t.syntax, k)) === hex(await paste(t.mangled, t.syntax, k)), `${what}: loop ${loops[k].label}`);
}

// ---- names ---------------------------------------------------------------------------------------------------------------
// [text, syntax] whose C++ name stands for the symbol S in the second text
const same = [
  ['dot(float const*, float const*, unsigned long):\n ret', 'S:\n ret'],
  ['std::__cxx11::basic_string<char, std::char_traits<char>, std::allocator<char>>::~basic_string() [base object destructor]:\n ret', 'S:\n ret'],
  ['foo(int) [clone .cold]:\n ret', 'S:\n ret'], ['foo(int) (.part.0):\n ret', 'S:\n ret'], ['str[abi:cxx11](int):\n ret', 'S:\n ret'],
  ['(anonymous namespace)::hidden(int):\n ret', 'S:\n ret'], ['main::{lambda(int)#1}::operator()(int) const: # {x\n ret', 'S:\n ret'],
  ["void f<g()::'lambda'(int)>(g()::'lambda'(int)):\n ret", 'S:\n ret'],
  ['operator<<(std::ostream&, X const&):\n ret', 'S:\n ret'], ['X::operator<(X const&) const:\n ret', 'S:\n ret'], ['bool operator<< <char>(int):\n ret', 'S:\n ret'],
  ['X::operator->() const:\n ret', 'S:\n ret'], ['X::operator int*() const:\n ret', 'S:\n ret'], ['operator"" _km(long double):\n ret', 'S:\n ret'],
  ['void* foo<(E)1, ((a)>(b))>(int*, char (&) [4]):\n ret', 'S:\n ret'], ['vtable for X:\n ret', 'S:\n ret'], ['typeinfo name for int*:\n ret', 'S:\n ret'],
  ['call operator new(unsigned long)', 'call S'], ['call operator delete[](void*)@PLT', 'call S'], ['jmp std::vector<int, std::allocator<int>>::~vector() # TAILCALL', 'jmp S'],
  ['call foo(void (*)(int), int (&) [4])', 'call S'], ['call decltype(auto) f<int>(int, ...)', 'call S'], ['.L3: call foo(int)', '.L3: call S'],
  ['mov eax, DWORD PTR foo(int)::table[0+rax*4]', 'mov eax, DWORD PTR S[0+rax*4]'], ['lea rax, [rip + vtable for X+16]', 'lea rax, [rip + S+16]'],
  ['cmp byte ptr [rip + guard variable for f()::x], 0', 'cmp byte ptr [rip + S], 0'], ['mov rax, qword ptr [rip + X::tab@GOTPCREL]', 'mov rax, qword ptr [rip + S@GOTPCREL]'],
  ['lock add DWORD PTR X::count[rip], 1', 'lock add DWORD PTR S[rip], 1'],
  // GCC's spellings
  ['mov QWORD PTR [rdi], OFFSET FLAT:vtable for X+16', 'mov QWORD PTR [rdi], OFFSET S+16'], ['mov edi, OFFSET FLAT:.LC0', 'mov edi, OFFSET S'],
  ['call [QWORD PTR [rax+16]]', 'call QWORD PTR [rax+16]'], ['call [QWORD PTR foo()::f[0+rax*8]]', 'call QWORD PTR S[0+rax*8]'],
  ['movsx rax, edx', 'movsxd rax, edx'], ['movsx   rax, DWORD PTR [rdi+4]', 'movsxd rax, DWORD PTR [rdi+4]'], ['movsx rax, dl', 'movsx rax, dl'],
  // constants that were not pasted
  ['movss xmm0, DWORD PTR .LC1[rip]', 'movss xmm0, DWORD PTR S[rip]'], ['movsd xmm0, qword ptr [rip + .LCPI0_0]', 'movsd xmm0, qword ptr [rip + S]'], ['lea rdi, [rip + .L.str.1]', 'lea rdi, [rip + S]'],
  // MSVC
  ['int f(int) PROC ; f, COMDAT\n ret 0\nint f(int) ENDP ; f', 'S:\n ret 0'], ['$LL4@dot:\n dec ecx\n jne SHORT $LL4@dot', 'S:\n dec ecx\n jne S'],
  ['mov eax, 0ffH\n mov ecx, [rsp+20h]', 'mov eax, 255\n mov ecx, [rsp+32]'], ['npad 3', '.nops 3'], ['mulss xmm0, DWORD PTR __real@40400000', 'mulss xmm0, DWORD PTR S[rip]'],
  ['f PROC\n$LN5:\n dec ecx\n jne $LN5\nf ENDP\ng PROC\n$LN5:\n dec ecx\n jne $LN5\ng ENDP', 'f:\nA:\n dec ecx\n jne A\ng:\nB:\n dec ecx\n jne B'],
  ["x DD 01H DUP (?) ; x\nf PROC\n lea rcx, OFFSET FLAT:const V::`vftable'\n mov eax, DWORD PTR int `virtual int V::f(int)'::`2'::g\nf ENDP", 'f:\n lea rcx, S[rip]\n mov eax, DWORD PTR T[rip]'],
];
for (const [a, b] of same) { const r = await paste(a, 'intel', 'whole'), s = await paste(b, 'intel', 'whole'); check(r.ok && s.ok && hex(r) === hex(s) && (r.bytes.length > 0), `reads ${j(a)}`, `${hex(r)} / ${hex(s)}`); }
const sameAtt = [
  ['call foo(int)', 'call S'], ['movl $foo(int), %edi', 'movl $S, %edi'], ['movq $vtable for X+16, (%rdi)', 'movq $S+16, (%rdi)'], ['leaq vtable for X+16(%rip), %rax', 'leaq S+16(%rip), %rax'],
  ['movl foo(int)::table(,%rax,4), %eax', 'movl S(,%rax,4), %eax'], ['movss .LC0(%rip), %xmm0', 'movss S(%rip), %xmm0'], ['jmp *.LJTI0_0(,%rax,8)', 'jmp *S(,%rax,8)'], ['callq *X::vt(%rip)', 'callq *S(%rip)'],
];
for (const [a, b] of sameAtt) { const r = await paste(a, 'att', 'whole'), s = await paste(b, 'att', 'whole'); check(r.ok && s.ok && hex(r) === hex(s) && r.bytes.length > 0, `AT&T: reads ${j(a)}`, `${hex(r)} / ${hex(s)}`); }

// a defined constant is that one, and two names that differ only in punctuation are two symbols
check(plainNames('.LC0:\n .long 1\n movss xmm0, .LC0[rip]\n movss xmm1, .LC1[rip]').text === '.LC0:\n .long 1\n movss xmm0, .LC0[rip]\n movss xmm1, _LC1[rip]', 'a constant the text defines is left as it is');
{
  const r = await paste('f(int*):\n ret\nf(int&):\n ret\nf_int__:\n ret\n call f(int*)\n call f(int&)\n call f_int__', 'intel', 'whole');
  check(hex(r) === 'c3c3c3e8f8ffffffe8f4ffffffe8f0ffffff', 'names of one spelling apart', hex(r));
}
// the text without anything to rewrite is the same string; a text with macros is left alone
for (const t of ['.L3:\n  movss xmm0, [rdi+rax*4] # a(b)\n  jne .L3\n', '  movl 4(%rdi,%rax,4), %eax\n  movl $FOO<<2, %eax\n', '.macro f a\n call \\a\n.endm\n f "g(int)"\n g(int):\n']) check(plainNames(t).text === t, `unchanged: ${j(t)}`, plainNames(t).text);

// ---- what stays an error, where it is --------------------------------------------------------------------------------------
const mistyped = [
  ['mov (%rax), %rbx:', 'att'], ['add rax, 1:'], ['add rax, [rdi]:'], ['add (rax):'], ['foo bar:'], ['mov foo(x):'], ['foo(int:'], ['foo(int)'], ['foo(int) nop'], ['  foo(int):'],
  ['call foo(rax)'], ['call foo(%rax)', 'att'], ['mov eax, foo(rax)'], ['call foo(4)'], ['call foo(int'], ['call foo(int) bar'], ['jmp foo(int):'], ['mov rax foo::x'], ['mov eax, ::x'], ['mov eax, foo::'],
  ['movsx eax, esi'], ['mov eax, 0fgH'], ['a<b:'], ['addd eax, foo::x[rip]'], ['call [QWORD PTR [rax+16]'],
];
for (const [t, syntax = 'intel'] of mistyped) { const r = await paste(`  nop\n${t}\n`, syntax, 'whole'); check(!r.ok && r.diagnostics.some((d) => d.severity === 'error' && d.line === 2 && d.column > 0), `an error with its place: ${j(t)}`, hex(r)); }
{
  // after a name in the line and in the text above, the column is that of the pasted text, and a message has the name
  const r = await paste('dot(float const*, int):\n  mov eax, DWORD PTR foo(int)::x[rip], rbx, 4\n  addd xmm0, xmm1\nfoo::x: ret\nfoo::x: ret\n', 'intel', 'whole');
  check(errors(r) === "2:3 invalid operand for instruction | 3:3 invalid instruction mnemonic 'addd' | 5:1 symbol 'foo::x' is already defined", 'lines, columns and names are those of the pasted text', errors(r));
  check(errors(await paste('  nop\n  lea rax, .L7[rip]\n')) === '2:12 undefined symbol .L7', 'another undefined .L symbol: an error with its place');
}

// ---- the uop table's branch labels, and the notes ---------------------------------------------------------------------------
{
  const t = 'f(int):\n  call foo(int)\n  je .L9\n  ret\n';
  const rows = [['call 0x5', 'E800000000'], ['jz 0x2', '7400'], ['ret', 'C3']].map(([label, opcode]) => ({ kind: 'instr', label, opcode }));
  check(j(branchLabels(rows, analyzedLines(t, null))) === j(['call foo(int)', 'jz .L9', null]), 'the table shows the call as written', j(branchLabels(rows, analyzedLines(t, null))));
  check(preparePaste('  jmp operator delete(void*, unsigned long)@PLT\n  nop\n').notes[0].message.startsWith('operator delete(void*, unsigned long)@PLT is not defined'), 'a note has the name as written');
  check(preparePaste('  jmp g\n.L3:\n  add rdi, 4\n  jmp g\n  dec rcx\n  jne .L3\n').notes.map((n) => n.line).join() === '4', 'the warning for a jump in the loop, not for the one before it');
  check(!preparePaste('.L3:\n  add rdi, 4\n  dec rcx\n  jne .L3\n  jmp g(int)\n').notes.length, 'no warning for a tail call after the analyzed loop');
  const notes = async (x) => (await paste(x)).diagnostics.map((d) => `${d.line} ${d.message}`).join(' | ');
  check(await notes('  addss xmm0, [rdi]\n  add rdi, 4\n  cmp rdi, rsi\n  jne .L3\n') === '', "a loop's body without its label: no note for its own branch", await notes('  addss xmm0, [rdi]\n  add rdi, 4\n  cmp rdi, rsi\n  jne .L3\n'));
  check(/^2 \.L5 is not in the code: taken as an exit, not taken$/.test(await notes('  addss xmm0, [rdi]\n  je .L5\n  cmp rdi, rsi\n  jne .L3\n')), 'an exit in the middle keeps its note');
  check(/^2 \.L3 is not/.test(await notes('  addss xmm0, [rdi]\n  je .L3\n  cmp rdi, rsi\n  jne .L3\n')), 'an earlier branch to the same label too');
}

// ---- brackets ------------------------------------------------------------------------------------------------------------
for (const [t, want] of [
  ['add rax, [rdi', "1:10 '[' is not closed"], ['movss xmm0, [rdi', "1:13 '[' is not closed"], ['  nop\n  mov dword ptr [rdi+rax*4, eax # ]', "2:17 '[' is not closed"], ['jmp [rax ; x', "1:5 '[' is not closed"],
  ['mov eax, dword ptr foo[rip', "1:23 '[' is not closed"], ['mov eax, [rdi+(4+4]', "1:15 '(' is not closed"], ['mov eax, [rdi+4)]', "1:16 ')' closes nothing"], ['add rax, [rdi]]', '1:15 unknown token in expression'],
]) check(errors(await paste(t, 'intel', 'whole')).startsWith(want), `brackets: ${j(t)}`, errors(await paste(t, 'intel', 'whole')));
for (const t of ['addq (%rdi, %rax', 'addq %rax, 8(%rdi,%rcx,4', 'addq (%rdi)), %rax']) check(/^1:\d+ unexpected token/.test(errors(await paste(t, 'att'))), `brackets, AT&T: ${j(t)}`, errors(await paste(t, 'att')));
for (const t of ["mov al, '['", "mov al, '\\''", 'add rax, [rdi][rax]', 'lea rax, [rdi+8*(2)]', '/* [\n ( */ nop', 'nop # [ (', 'nop // [', '.ascii "[("\n nop', '.if 0\n add rax, [rdi\n.endif\n nop', ' nop\n.end\n add rax, [rdi',
  '.macro f a\n add rax, \\a]\n.endm\n f [rdi', 'xor eax, eax ; load a[i']) check((await paste(t, 'intel', 'whole')).ok, `accepted: ${j(t)}`, errors(await paste(t, 'intel', 'whole')));
check((await paste("movb $'(', %al", 'att')).ok, "accepted, AT&T: '('");
check(bracketErrors(' add rax, [rdi\n'.repeat(5000)).length === 100, 'at most 100 errors');

// ---- long inputs: the time grows with the length, not faster ------------------------------------------------------------------
{
  const N = 400000;
  const units = ['(', '<', '::', '"', '[', '`', "'", '{', 'a(', 'a<', 'a::', 'a b ', 'a * ', 'a(),', '[abi:', 'x[abi:', '`a', "`a`b'", 'operator<', '{lambda#1', 'a:', 'lock ', '?a@', '$LL4@', '.LC1 ', '0f', '/*', '*/', "'lambda'",
    '<lambda', 'offset flat:', '[qword ptr ', ']]', 'a&', 'f(*&),', '(anonymous namespace)', 'a>', 'a<b>', ')', 'a(<<', ' PROC', ';', '[;', '.if ', "'('"];
  const slow = [];
  for (const u of units) {
    for (const t of [u.repeat(N / u.length), `call ${u.repeat(N / u.length)}`, `a PROC\n mov eax, ${u.repeat(N / u.length)}`, `${u.repeat(8)}\n`.repeat(N / (8 * u.length + 1))]) {
      const t0 = performance.now();
      const p = plainNames(t);
      bracketErrors(t);
      originalNames(t, p.names);
      if (p.text.length > 2 * t.length) slow.push([u, 'grows']);
      if (performance.now() - t0 > 3000) slow.push([u, Math.round(performance.now() - t0)]);
    }
  }
  const t0 = performance.now();
  let t = '';
  for (let i = 0; t.length < N; i++) t += `call f(${i.toString(2).padStart(17, '0').replace(/0/g, '&').replace(/1/g, '*')})\n`;
  const names = plainNames(t).names;
  if (performance.now() - t0 > 3000) slow.push(['one spelling', Math.round(performance.now() - t0)]);
  check(names?.size === t.split('\n').length - 1, 'thousands of names of one spelling: each its own symbol', String(names?.size));
  // the whole way of a request: thousands of undefined symbols, of names, of open brackets. These take up to seconds, so a fixed
  // limit would measure the machine: four times the length may take at most eight times as long (linear: 4, quadratic: 16), in the
  // best of three tries. (Both lengths are above 10,000 lines of 'open brackets', where the assembler's time per line doubles once.)
  // The 30 s are only against a step that is slow at every length.
  const request = async (unit, length) => {
    let s = '';
    for (let i = 0; s.length < length; i++) s += unit(i);
    const t1 = performance.now();
    await paste(s, 'intel', 'whole');
    return performance.now() - t1;
  };
  for (const [what, unit] of [['undefined symbols', (i) => ` lea rax, .Lq${i}[rip]\n`], ['names', (i) => ` call f${i}(int*)\n`], ['names in errors', (i) => ` mov f${i}(int*), 1, 2\n`], ['open brackets', () => ' add rax, [rdi\n']]) {
    const tries = [];
    do tries.push([await request(unit, 150000), await request(unit, 600000)].map(Math.round));
    while (tries.length < 3 && tries.at(-1)[1] > 8 * tries.at(-1)[0]);
    const [short, long] = tries.at(-1);
    if (long > 8 * short || long > 30000) { slow.push([what, 'ms at 150,000 and 600,000 characters', tries]); break; } // (the others would take as long)
  }
  check(!slow.length, `long inputs of each kind in linear time`, j(slow));
}

console.log(`${count} compiler name checks, ${failed} failed`);
process.exit(failed ? 1 : 0);
