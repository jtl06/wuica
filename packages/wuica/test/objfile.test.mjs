// Object files as input (lib/objfile.js; fixtures: tests-js/fixtures/obj, made by its build.sh and build-dup.sh): a .o (ELF or Mach-O),
// a Mach-O executable and llvm-objdump -d of the same file give the same loop and throughput per function on SKL, ZEN3
// and ADL-P; -ffunction-sections objects; -funcs and -func; an arm64 object, COFF and -raw on an object say what to do.
import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createWuica } from '../lib/index.js';
import { readObject, resolveFunction, rangeFunctions, objdumpText } from '../lib/objfile.js';
import { tmpDir } from './tmpdir.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const BIN = path.resolve(HERE, '../bin/wuica.js');
const OBJ = path.resolve(HERE, '../../../tests-js/fixtures/obj');
const run = (args, input = '') => {
  const r = spawnSync(process.execPath, [BIN, ...args], { input, encoding: 'utf8', cwd: OBJ });
  return { code: r.status, out: r.stdout, err: r.stderr };
};
const FUNCS = ['dot', 'psum', 'hist', 'sum_mod', 'walk'];

test('a .o, an executable and objdump -d of them: the same loop and throughput per function on 3 CPUs', () => {
  let n = 0;
  for (const [file, listing] of [['kernels.elf.o', 'kernels.elf.objdump.txt'], ['kernels.macho.o', 'kernels.macho.objdump.txt'], ['kernels.macho.exe', 'kernels.macho.exe.objdump.txt']]) {
    for (const f of FUNCS) {
      const pick = (input) => {
        // (objdump's listing names Mach-O's symbols with their "_"; the object input also takes the name without it)
        const name = input.startsWith('kernels.macho') && input.endsWith('.txt') ? `_${f}` : f;
        const j = JSON.parse(run([input, '-func', name, '-arch', 'SKL,ZEN3,ADL-P', '-json']).out);
        return [j.code, j.loop.name, j.loop.function, j.loop.address, j.loop.alignmentOffset, j.results.map((r) => r.tp)];
      };
      const a = pick(file);
      assert.equal(a[0], 0, `${file} ${f}`);
      assert.deepEqual(a, pick(listing), `${file} ${f}`);
      n++;
    }
  }
  assert.equal(n, 15);
});

test('-ffunction-sections: each .text.NAME laid out at a multiple of 64; -funcs lists them; -func by part of a name', () => {
  const f = run(['kernels.fs.o', '-funcs']);
  assert.match(f.out, /^dot +\.text\.dot +0x0 +196$/m);
  assert.match(f.out, /^psum +\.text\.psum +0x100 +\d+$/m);
  assert.equal(run(['kernels.fs.o', '-func', 'dot', '-TPonly']).out, run(['kernels.elf.o', '-func', 'dot', '-TPonly']).out);
  // (sum_mod's default: its largest loop, the unrolled one, in the same function as its first loop; the first, 21.00, was
  // the default before loop-find.js's defaultLoop)
  assert.equal(run(['kernels.fs.o', '-func', 'mod', '-TPonly']).out.trim(), '72.00');
  assert.match(run(['kernels.elf.o', '-func', 'sum']).err, /func: "sum" is part of 2 function names \(psum, sum_mod\): give one of them/);
  assert.match(run(['kernels.elf.o', '-func', 'nope']).err, /func: "nope" is not a function of the file \(functions: dot, psum, hist, sum_mod, walk\)/);
  assert.equal(run(['kernels.macho.o', '-func', 'dot', '-TPonly']).out.trim(), '32.00'); // _dot
  assert.match(run(['kernels.elf.o', '-func', 'dot']).err, /^analyzed: loop 0x30 \(in dot, address 0x30\)/m);
  assert.match(run(['kernels.elf.o', '-loops']).out, /^ +\d+ +0x3a0 +walk /m);
});

test('a loop with a call: a note; a call to another file is not a branch within the function', () => {
  const r = run(['kernels.elf.o', '-func', 'walk']);
  assert.equal(r.code, 0);
  assert.match(r.out, /^Not modelled: calls: the block calls a function \(call 0x[0-9a-f]+\): the call instruction is simulated, the function it calls is not/m);
  assert.match(run(['kernels.elf.o', '-func', 'walk', '-arch', 'SKL,ZEN3']).out, /^SKL .*calls$/m);
});

test('other architectures and formats: what they are and how to get x86-64; -raw on an object; batch with objects', () => {
  const arm = run(['kernels.arm64.o']);
  assert.equal(arm.code, 1);
  assert.match(arm.err, /^wuica: kernels\.arm64\.o: an arm64 Mach-O file: wuica analyzes x86-64 code; compile for x86-64: clang --target=x86_64-linux-gnu -c \(Linux objects\) or clang -arch x86_64 -c \(macOS\)$/m);
  const dir = tmpDir('wuica-obj-');
  const coff = path.join(dir, 'f.obj');
  fs.writeFileSync(coff, Buffer.from([0x64, 0x86, ...new Array(30).fill(0)]));
  assert.match(run([coff]).err, /a COFF object file: not supported yet; disassemble it and pipe the listing \(llvm-objdump -d FILE \| wuica\)/);
  assert.match(run(['-raw', 'kernels.elf.o']).err, /kernels\.elf\.o is an ELF file, not bare machine code: give it without -raw \(wuica kernels\.elf\.o reads ELF and Mach-O object files and executables\)/);
  fs.rmSync(dir, { recursive: true, force: true });
  const b = run(['kernels.elf.o', 'kernels.arm64.o', '../cli/dot.hsw.s', '-TPonly']);
  assert.equal(b.code, 1);
  // (kernels.elf.o: the default stays in dot, the function of the first loop; dot's loop is the larger of its two)
  assert.equal(b.out, 'kernels.elf.o\t32.00\nkernels.arm64.o\terror\n../cli/dot.hsw.s\t32.00\n');
  assert.match(b.err, /^kernels\.arm64\.o: an arm64 Mach-O file/m);
});

test('the library: disassemble() and readObject()', async () => {
  const w = await createWuica();
  const d = w.disassemble(fs.readFileSync(path.join(OBJ, 'kernels.elf.o')), { name: 'kernels.elf.o', func: 'mod' });
  assert.equal(d.code, 0);
  assert.equal(d.func, 'sum_mod');
  assert.deepEqual(d.functions.map((f) => f.name), FUNCS);
  // (with a function, the text is that function's alone; without, every function's)
  assert.deepEqual(d.text.match(/^[0-9a-f]{16} <[^>]+>:$/gm), ['0000000000000230 <sum_mod>:']);
  const all = w.disassemble(fs.readFileSync(path.join(OBJ, 'kernels.elf.o')));
  assert.match(all.text, /^0000000000000000 <dot>:$/m);
  const r = await w.analyze('SKL', { source: all.text, func: 'dot' });
  assert.equal(r.tp, 32);
  assert.equal(w.disassemble(fs.readFileSync(path.join(OBJ, 'kernels.arm64.o'))).code, 1);
  assert.equal(readObject(new Uint8Array([1, 2, 3])).error, 'not an object file');
  assert.deepEqual(resolveFunction([{ name: '_dot' }, { name: '_psum' }], 'dot'), { name: '_dot' });
  await w.close();
});

// Repeated names (fixtures dup.*, made by build-dup.sh from dup_a.c, dup_b.c, dup_main.c: two static functions named
// step, each with a cold part step.cold). Before, the text of such a file defined the label step twice and every
// analysis of it failed in the assembler ("symbol 'step' is already defined"), as on any static glibc executable.
test('repeated names: NAME.0xADDR in -funcs and -loops; -func NAME lists them with their addresses; each one by its name', () => {
  const funcs = run(['dup.elf.exe', '-funcs']);
  assert.equal(funcs.code, 0);
  assert.deepEqual(funcs.out.trim().split('\n').slice(1).map((l) => l.split(/\s+/)[0]),
    ['step.cold.0x401000', 'step.cold.0x401006', 'step.0x401020', 'sum_a', 'step.0x4010a0', 'sum_b', 'fail', '_start']);
  const json = JSON.parse(run(['dup.elf.exe', '-funcs', '-json']).out);
  assert.deepEqual(json.functions.find((f) => f.address === 0x401020), { name: 'step.0x401020', section: '.text', address: 0x401020, size: 70, symbol: 'step' });
  assert.equal(json.functions.find((f) => f.name === 'sum_a').symbol, undefined);
  const amb = run(['dup.elf.exe', '-func', 'step']);
  assert.equal(amb.code, 1);
  assert.match(amb.err, /^wuica: func: "step" names 2 functions of the file, at 0x401020 and 0x4010a0 \(static functions of different source files, or parts of one\): give it with its address, -func step\.0x401020 or -func step\.0x4010a0$/m);
  assert.match(run(['dup.elf.exe', '-func', 'step.cold']).err, /func: "step\.cold" names 2 functions of the file, at 0x401000 and 0x401006/);
  // each step: its own loop, in it (the whole file's text no longer fails to assemble)
  for (const [name, address] of [['step.0x401020', 0x401040], ['step.0x4010a0', 0x4010c0]]) {
    const j = JSON.parse(run(['dup.elf.exe', '-func', name, '-arch', 'SKL', '-json']).out);
    assert.equal(j.code, 0, name);
    assert.equal(j.loop.function, name);
    assert.equal(j.loop.address, address);
    assert.equal(j.tp, 2);
  }
  assert.match(run(['dup.elf.exe', '-func', 'step.0x4010a0', '-loops']).out, /^ +0 +0x4010c0 +step\.0x4010a0 +\S+ +8 +1 +auto$/m);
  const loops = run(['dup.elf.exe', '-loops']);
  assert.equal(loops.code, 0);
  assert.match(loops.out, /^ +\d+ +0x401040 +step\.0x401020 /m);
  assert.equal(run(['dup.elf.exe', '-TPonly']).code, 0);
});

test('repeated names in a relocatable object (ld -r), a shared object and a Mach-O executable; a stripped executable', () => {
  assert.match(run(['dup.elf.o', '-funcs']).out, /^step\.cold\.0x100 +\.text\.unlikely +0x100 +6$/m);
  assert.match(run(['dup.elf.o', '-func', 'step']).err, /func: "step" names 2 functions of the file, at 0x0 and 0x80 .*-func step\.0x0 or -func step\.0x80$/m);
  assert.equal(run(['dup.elf.o', '-func', 'step.0x80', '-TPonly']).out.trim(), '2.00');
  assert.equal(run(['dup.elf.so', '-func', 'step.0x10c0', '-TPonly']).out.trim(), '2.00');
  assert.match(run(['dup.elf.so', '-func', 'step.0x10c0']).err, /^analyzed: loop 0x10e0 \(in step\.0x10c0, address 0x10e0\)/m);
  // Mach-O: the names with their "_"; -func takes them without it too
  assert.match(run(['dup.macho.exe', '-func', 'step']).err, /func: "step" names 2 functions of the file, at 0x100000390 and 0x1000003e0 .*-func _step\.0x100000390 or -func _step\.0x1000003e0$/m);
  assert.equal(run(['dup.macho.exe', '-func', '_step.0x1000003e0', '-TPonly']).out, run(['dup.macho.exe', '-func', 'step.0x1000003e0', '-TPonly']).out);
  assert.match(run(['dup.macho.exe', '-func', 'step.0x1000003e0']).err, /^analyzed: loop 0x1000003f0 \(in _step\.0x1000003e0, address 0x1000003f0\)/m);
  // stripped: no symbols at all, the code section is one function
  assert.match(run(['dup.elf.stripped', '-funcs']).out, /^\.text +\.text +0x401000 +\d+\n$/m);
  assert.match(run(['dup.elf.stripped', '-func', 'sum_a']).err, /func: "sum_a" is not a function of the file \(functions: \.text\)/);
  assert.match(run(['dup.elf.stripped', '-TPonly']).err, /^analyzed: loop 0x401000 \(address 0x401000\)/m);
});

test('-func: the text of that function alone; a function without a loop is analyzed at its own body', () => {
  const d = (file, func) => JSON.parse(run([file, '-func', func, '-arch', 'SKL', '-json']).out);
  // (before, the body of the whole text's first function: _dot at 0x1000002f4, whatever function was named)
  assert.match(run(['kernels.macho.exe', '-func', 'main']).err, /^analyzed: body \(in _main, address 0x1000006e4\)/m);
  assert.equal(d('dup.elf.exe', 'sum_a').loop.address, 0x401074);
  assert.match(run(['dup.elf.exe', '-func', 'sum_a']).err, /^analyzed: body \(in sum_a, address 0x401074\)/m);
  // a function of one instruction (fail: jmp to itself) comes with its neighbor, so that the text reads as objdump's
  assert.match(run(['dup.elf.exe', '-func', 'fail']).err, /^analyzed: loop 0x401110 \(in fail, address 0x401110\)/m);
});

test('the library: disassemble() with a repeated name; a long list of functions is cut', async () => {
  const w = await createWuica();
  const bytes = fs.readFileSync(path.join(OBJ, 'dup.elf.exe'));
  const all = w.disassemble(bytes, { name: 'dup.elf.exe' });
  assert.equal(all.code, 0);
  assert.equal(all.text.match(/^[0-9a-f]{16} <[^>]+>:$/gm).length, 8);
  assert.match(all.text, /^0000000000401020 <step\.0x401020>:$/m);
  const one = w.disassemble(bytes, { func: 'step.0x4010a0' });
  assert.equal(one.func, 'step.0x4010a0');
  assert.deepEqual(one.text.match(/^[0-9a-f]{16} <[^>]+>:$/gm), ['00000000004010a0 <step.0x4010a0>:']);
  assert.equal(one.functions.length, 8);
  assert.equal(w.disassemble(bytes, { func: 'step' }).code, 1);
  const many = Array.from({ length: 30 }, (_, k) => ({ name: `f${k}` }));
  assert.match(resolveFunction(many, 'nope').error, /\(functions: f0, f1, .*, f19, and 10 more: -funcs lists them\)$/);
  await w.close();
});

// -range START:END (fixtures: kernels.*.range.objdump.txt, llvm-objdump -d --start-address --stop-address, build.sh;
// range.elf.* and range.elf.range.objdump.txt, GNU objdump, build-range.sh): the instructions at those addresses as one
// block, from an object file or from objdump text; the same throughput as objdump's listing of the range with -loop whole.
test('-range: an object file, an executable (stripped too), objdump text and objdump --start/--stop-address agree', () => {
  const tps = (args) => {
    const r = run([...args, '-arch', 'SKL,ZEN3,ADL-P', '-TPonly']);
    assert.equal(r.code, 0, `${args.join(' ')}: ${r.err}`);
    return r.out;
  };
  for (const [file, range, listing, text] of [
    ['kernels.elf.o', '0x30:0x9f', 'kernels.elf.range.objdump.txt', 'kernels.elf.objdump.txt'],
    ['kernels.macho.o', '0x30+111', null, 'kernels.macho.objdump.txt'],
    ['kernels.macho.exe', '0x100000320:0x10000038f', 'kernels.macho.exe.range.objdump.txt', 'kernels.macho.exe.objdump.txt'],
    ['range.elf.exe', '0x401030:0x401085', 'range.elf.range.objdump.txt', null],
    ['range.elf.stripped', '401030:401085', 'range.elf.range.objdump.txt', null],
  ]) {
    const want = tps([file, '-range', range]);
    // dot's loop: as -func dot picks it
    assert.equal(want, tps([file.replace('stripped', 'exe'), '-func', 'dot']), file);
    if (listing) assert.equal(tps([listing, '-loop', 'whole']), want, listing);
    if (listing) assert.equal(tps([listing, '-range', range]), want, `${listing} -range`);
    if (text) assert.equal(tps([text, '-range', range]), want, `${text} -range`);
  }
  const j = JSON.parse(run(['kernels.elf.o', '-range', '0x30:0x9f', '-json']).out);
  assert.equal(j.code, 0);
  assert.deepEqual([j.loop.name, j.loop.function, j.loop.instructions, j.loop.address, j.loop.alignmentOffset, j.loop.range],
    ['range 0x30:0x9f', 'dot', 19, 0x30, 48, { start: 0x30, end: 0x9f, branchTo: 0x30 }]);
  assert.match(run(['kernels.elf.o', '-range', '0x30:0x9f']).err, /^analyzed: range 0x30:0x9f \(19 instructions in dot\); it ends with a branch to its start: a loop\nalignment offset 48 \(from the addresses\)$/m);
  assert.match(run(['range.elf.stripped', '-range', '0x401030:0x401085']).err, /^analyzed: range 0x401030:0x401085 \(20 instructions in \.text\); it ends/m);
  assert.match(run(['kernels.elf.objdump.txt', '-range', '0x30:0x9f']).err, /^analyzed: range 0x30:0x9f \(19 instructions in dot, lines 22-40\), AT&T syntax \(detected\); it ends with a branch to its start: a loop$/m);
  // not a loop: no branch at its end; a branch elsewhere; one instruction
  assert.match(run(['kernels.elf.o', '-range', '0x20:0x9d']).err, /^analyzed: range 0x20:0x9d \(22 instructions in dot\); it does not end with a branch: simulated as if repeated back to back$/m);
  assert.match(run(['kernels.elf.o', '-range', '0x9f:0xa4']).err, /^analyzed: range 0x9f:0xa4 \(2 instructions in dot\); it ends with a branch to 0xc3, not to its start: simulated as a loop all the same$/m);
  assert.equal(JSON.parse(run(['kernels.elf.o', '-range', '0x9d:0x9f', '-json']).out).loop.instructions, 1);
  // a range over two functions of a section
  const two = JSON.parse(run(['kernels.elf.o', '-range', '0xc3:0xd9', '-json']).out);
  assert.equal(two.code, 0);
  assert.deepEqual([two.loop.function, two.loop.instructions], ['dot', 4]);
  assert.deepEqual(two.rows.filter((x) => x.kind === 'instr').map((x) => String(x.label).trim().split(' ')[0]), ['ret', 'nop', 'test', 'jz']);
});

test('-range of perf annotate --stdio text: the same loop as its label picks, with the samples', () => {
  const perf = '../profiles/perf-annotate-hot.txt';
  assert.equal(run([perf, '-range', '1400:1435', '-TPonly']).out, run([perf, '-loop', '0x1400', '-TPonly']).out);
  assert.match(run([perf, '-range', '1400:1435']).err, /^analyzed: range 0x1400:0x1435 \(15 instructions in matvec, lines 43-58\), AT&T syntax \(detected\); it ends with a branch to its start: a loop$/m);
  const j = JSON.parse(run([perf, '-range', '1400:1435', '-json']).out);
  assert.ok(j.rows.some((x) => x.kind === 'instr' && x.samples > 0), 'samples per instruction');
});

test('-range with the output modes: -md, -whatif, -per, -TPonly', () => {
  const md = run(['range.elf.stripped', '-range', '0x401030:0x401085', '-md']);
  assert.equal(md.code, 0);
  assert.match(md.out, /^\*\*32\.00 cycles\/iteration\*\* · SKL/m);
  assert.match(md.out, /^```asm\n  401030: c5 fc 10 0c 06 /m);
  const wi = run(['kernels.elf.o', '-range', '0x30:0x9f', '-whatif', '-per', '8', '-TPonly']);
  assert.equal(wi.code, 0);
  assert.match(wi.out, /^32\.00 4\.00\nunroll2 /);
  assert.match(wi.out, /^acc4 \d+\.\d\d \d/m);
});

test('-range: the errors (exit status 1)', () => {
  const err = (args, re) => {
    const r = run(args);
    assert.equal(r.code, 1, args.join(' '));
    assert.match(r.err, re, args.join(' '));
  };
  // instruction boundaries: the nearest ones; decoded from the function's start, or from .eh_frame's (stripped)
  err(['kernels.elf.o', '-range', '0x31:0x9f'], /^wuica: range: no instruction starts at 0x31 \(it is inside the instruction at 0x30, 5 bytes; decoded from 0x0, the start of dot\); the nearest instruction boundaries are 0x30 and 0x35$/m);
  err(['kernels.elf.o', '-range', '0x30:0x9e'], /^wuica: range: the end 0x9e is inside the instruction at 0x9d \(2 bytes; decoded from 0x0, the start of dot\); the nearest instruction boundaries are 0x9d and 0x9f$/m);
  err(['range.elf.stripped', '-range', '0x401181:0x4011a0'], /range: no instruction starts at 0x401181 \(it is inside the instruction at 0x401180, 3 bytes; decoded from 0x401180, a function start the file lists\); the nearest instruction boundaries are 0x401180 and 0x401183$/m);
  err(['kernels.elf.objdump.txt', '-range', '0x31:0x9f'], /^range: no instruction starts at 0x31 \(it is inside the instruction at 0x30, 5 bytes\); the nearest instruction boundaries are 0x30 and 0x35$/m);
  err(['kernels.elf.objdump.txt', '-range', '0x30:0x9e'], /^range: the end 0x9e is inside the instruction at 0x9d \(2 bytes\); the nearest instruction boundaries are 0x9d and 0x9f$/m);
  // outside the code; over two sections; empty; not a range
  err(['kernels.elf.o', '-range', '0x1000:0x1010'], /^wuica: range: 0x1000 is not in the code \(code sections: \.text 0x0 to 0x3cb\)$/m);
  err(['range.elf.exe', '-range', '0x401200:0x402010'], /^wuica: range: 0x401200:0x402010 runs past the end of section \.text \(0x40122b\): a range must lie in one code section$/m);
  err(['kernels.fs.o', '-range', '0x0:0x100'], /^wuica: range: 0x0:0x100 runs past the end of section \.text\.dot \(0xc4\)/m);
  err(['kernels.elf.objdump.txt', '-range', '0x3000:0x3010'], /^range: 0x3000 is not in the code of the text \(0x0 to 0x3cb\)$/m);
  err(['kernels.elf.objdump.txt', '-range', '0x30:0x3010'], /^range: 0x30:0x3010 ends after the code of the text \(its last instruction ends at 0x3cb\)$/m);
  err(['kernels.elf.o', '-range', '0x30:0x30'], /^wuica: -range: 0x30:0x30 is empty \(END must be after START\)$/m);
  err(['kernels.elf.o', '-range', '0x30-0x9f'], /^wuica: -range: "0x30-0x9f" is not START:END or START\+LENGTH \(hex addresses, 0x optional; END excluded; LENGTH in bytes\)$/m);
  // options it does not combine with; several inputs; diff
  for (const o of [['-loop', '0'], ['-func', 'dot'], ['-loops'], ['-funcs'], ['-hex']]) err(['kernels.elf.o', '-range', '0x30:0x9f', ...o], new RegExp(`^wuica: -range and ${o[0]} cannot be combined \\(the range is what is analyzed\\)$`, 'm'));
  err(['-example', 'dot1', '-range', '0x30:0x9f'], /^wuica: -range and -example cannot be combined/m);
  err(['kernels.elf.o', 'kernels.macho.o', '-range', '0x30:0x9f'], /^wuica: -range: one input per run \(not with several inputs\)$/m);
  err(['diff', 'kernels.elf.o', 'kernels.macho.o', '-range', '0x30:0x9f'], /^wuica diff: -range is not available here$/m);
  // no addresses: assembly text, machine code
  err(['../cli/dot.hsw.s', '-range', '0x30:0x9f'], /^range: the text has no addresses \(a range needs objdump -d or perf annotate --stdio output, or an object file\)$/m);
  err(['4801d8', '-range', '0:3'], /^wuica: -range: needs addresses \(an object file, or objdump -d or perf annotate --stdio text\), not machine code \("4801d8" is not a file\)$/m);
  // the same addresses twice in a text (the sections of a relocatable object each start at 0)
  const twice = fs.readFileSync(path.join(OBJ, 'kernels.elf.range.objdump.txt'), 'utf8').repeat(2);
  const r = spawnSync(process.execPath, [BIN, '-', '-range', '0x30:0x9f'], { input: twice, encoding: 'utf8' });
  assert.equal(r.status, 1);
  assert.match(r.stderr, /^range: the text has the addresses of 0x30:0x9f more than once \(every section of a relocatable object starts at 0\): give the object file, or the text of one section$/m);
  // -json: the error as JSON
  const j = JSON.parse(run(['kernels.elf.objdump.txt', '-range', '0x31:0x9f', '-json']).out);
  assert.equal(j.code, 1);
  assert.match(j.error, /^range: no instruction starts at 0x31/);
});

// data between two functions (gap.elf.o, gap.s: first 0x0, 2 bytes of data at 0x7, second 0x9): each function's
// boundaries are decoded from its own start (a decode from first's start takes 0x9..0x10 as an immediate), so a range
// from first into second and one in second are both instruction boundaries, and an error names the start it used
test('-range over data between functions: each function decoded from its start', () => {
  const j = JSON.parse(run(['gap.elf.o', '-range', '0x3:0x10', '-json']).out);
  assert.equal(j.code, 0, j.error);
  assert.deepEqual([j.loop.function, j.loop.instructions, j.loop.range], ['first', 6, { start: 0x3, end: 0x10, branchTo: null }]);
  const tps = (args) => run(['gap.elf.o', ...args, '-arch', 'SKL,ZEN3,ADL-P', '-TPonly']);
  const loop = tps(['-range', '0x10:0x1b']);
  assert.equal(loop.code, 0, loop.err);
  assert.equal(loop.out, tps(['-func', 'second']).out);
  assert.match(loop.err, /^analyzed: range 0x10:0x1b \(4 instructions in second\); it ends with a branch to its start: a loop$/m);
  const err = (range, re) => { const r = run(['gap.elf.o', '-range', range]); assert.equal(r.code, 1, range); assert.match(r.err, re); };
  err('0x3:0xf', /^wuica: range: the end 0xf is inside the instruction at 0xe \(2 bytes; decoded from 0x9, the start of second\); the nearest instruction boundaries are 0xe and 0x10$/m);
  err('0x1:0x10', /^wuica: range: no instruction starts at 0x1 \(it is inside the instruction at 0x0, 3 bytes; decoded from 0x0, the start of first\)/m);
  err('0xa:0x10', /^wuica: range: no instruction starts at 0xa \(it is inside the instruction at 0x9, 5 bytes; decoded from 0x9, the start of second\)/m);
});

// the same with function starts the file lists (a stripped executable: one function for all of .text), with a
// stand-in decoder (b8: 5 bytes, 66: a prefix of the next byte, anything else 1 byte): the start listed at 0x1004 is
// decoded from again, by rangeFunctions and by objdumpText
test('-range: a function start the file lists is decoded from again', () => {
  const decode = (b) => {
    const out = [];
    for (let i = 0; i < b.length;) {
      const n = b[i] === 0xb8 ? 5 : b[i] === 0x66 ? 2 : 1;
      if (i + n > b.length) { i++; continue; }
      out.push({ addr: i, opcode: [...b.subarray(i, i + n)].map((x) => x.toString(16).padStart(2, '0')).join(''), asm: n === 5 ? 'mov eax, 0x0' : 'nop', category: 'NOP' });
      i += n;
    }
    return out;
  };
  const bytes = Uint8Array.from([0x90, 0x90, 0x90, 0xb8, 0x90, 0x66, 0x90, 0x90, 0x90, 0xc3]);
  const obj = { format: 'elf64-x86-64', sections: [{ name: '.text', address: 0x1000, bytes }], functions: [{ name: '.text', section: '.text', address: 0x1000, size: 10, bytes }], starts: [0x1000, 0x1004] };
  const r = rangeFunctions(obj, decode, 0x1001, 0x1007);
  assert.deepEqual(r.functions.map((f) => [f.name, f.from, f.to, f.restarts]), [['.text', 1, 7, [4]]]);
  const addrs = objdumpText({ ...obj, functions: r.functions }, decode).split('\n').filter((l) => /^ +[0-9a-f]+:/.test(l)).map((l) => l.trim().split(':')[0]);
  assert.deepEqual(addrs, ['1001', '1002', '1003', '1004', '1005']);
  assert.match(rangeFunctions(obj, decode, 0x1001, 0x1006).error, /^range: the end 0x1006 is inside the instruction at 0x1005 \(2 bytes; decoded from 0x1004, a function start the file lists\)/);
  assert.ok(rangeFunctions(obj, decode, 0x1004, 0x1009).functions);
});

test('the library: disassemble() and analyze() with a range; readObject\'s function starts', async () => {
  const w = await createWuica();
  const bytes = fs.readFileSync(path.join(OBJ, 'range.elf.stripped'));
  const d = w.disassemble(bytes, { name: 'range.elf.stripped', range: { start: 0x401030, end: 0x401085 } });
  assert.equal(d.code, 0);
  assert.deepEqual(d.range, { start: 0x401030, end: 0x401085 });
  // (llvm-objdump's form: the function's header at its address, then the range)
  assert.deepEqual(d.text.match(/^[0-9a-f]{16} <[^>]+>:$/gm), ['0000000000401000 <.text>:']);
  assert.equal(d.text.match(/^ +[0-9a-f]+: /gm).length, 20);
  const r = await w.analyze('SKL', { source: d.text, range: '0x401030:0x401085' });
  assert.equal(r.code, 0);
  assert.equal(r.tp, 32);
  assert.equal(r.loop.name, 'range 0x401030:0x401085');
  assert.equal(w.disassemble(bytes, { range: '0x401030:0x401085', func: 'dot' }).code, 1);
  assert.match(w.disassemble(bytes, { range: 'nope' }).error, /^range: "nope" is not START:END/);
  // a range of objdump text through compare(); `hex` with a range is a bad request
  const text = fs.readFileSync(path.join(OBJ, 'kernels.elf.objdump.txt'), 'utf8');
  const c = await w.compare({ source: text, range: '0x30:0x9f', archs: ['SKL', 'ZEN3'] });
  assert.deepEqual(c.results.map((x) => x.tp), [32, 32]);
  assert.equal(c.loop.range.branchTo, 0x30);
  // a range on each side of a diff
  const d2 = await w.diff('SKL', { a: { source: text, range: '0x30:0x9f' }, b: { source: text, range: '0xb0:0xc3' } });
  assert.equal(d2.code, 0);
  assert.deepEqual([d2.a.tp, d2.b.tp], [32, 4]);
  const h = await w.analyze('SKL', { hex: '4801d8', range: '0:3' });
  assert.equal(h.code, 1);
  assert.match(h.error, /^range: needs `source` with addresses/);
  assert.equal((await w.analyze('SKL', { source: text, range: '0x30:0x9f', loop: 0 })).code, 1);
  // function starts besides the symbols: .eh_frame (ELF), LC_FUNCTION_STARTS (Mach-O)
  assert.deepEqual(readObject(bytes).starts.slice(0, 3), [0x401000, 0x401130, 0x401160]);
  assert.deepEqual(readObject(fs.readFileSync(path.join(OBJ, 'kernels.macho.exe'))).starts, [0x1000002f0, 0x1000003c0, 0x100000480, 0x100000540, 0x100000690, 0x1000006e0, 0x1000006f0]);
  await w.close();
});
