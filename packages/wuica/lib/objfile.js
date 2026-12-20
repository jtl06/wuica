// Object files as input (wuica foo.o): the container is read here (no dependency): ELF (relocatable objects,
// executables, shared objects) and Mach-O (objects and executables; a universal file's x86-64 slice), x86-64 only. The
// instructions come from the analyzer's own decoder (wuica_decode), and the result is the text llvm-objdump -d prints for
// the code sections (addresses, bytes, a mnemonic, branch targets as "0x1b <dot+0x1b>"), so that the objdump path of
// loop-find.js picks the loop: a .o and `objdump -d` of it give the same pick and the same throughput.

const ELF_X86_64 = 62, ELF_AARCH64 = 183, ELF_386 = 3;
const MACHO_X86_64 = 0x01000007, MACHO_ARM64 = 0x0100000c, MACHO_I386 = 7;
const td = new TextDecoder();

// What a file is, from its first bytes: {kind: 'elf' | 'macho' | 'fat' | 'coff' | 'pe' | 'archive', ...} or null.
export function objectKind(b) {
  const at = (i, ...xs) => xs.every((x, k) => b[i + k] === x);
  if (at(0, 0x7f, 0x45, 0x4c, 0x46)) return { kind: 'elf' };
  if (at(0, 0xcf, 0xfa, 0xed, 0xfe)) return { kind: 'macho' };
  if (at(0, 0xce, 0xfa, 0xed, 0xfe) || at(0, 0xfe, 0xed, 0xfa, 0xcf) || at(0, 0xfe, 0xed, 0xfa, 0xce)) return { kind: 'macho32' };
  if (at(0, 0xca, 0xfe, 0xba, 0xbe)) return { kind: 'fat' };
  if (at(0, 0x21, 0x3c, 0x61, 0x72, 0x63, 0x68, 0x3e, 0x0a)) return { kind: 'archive' };
  if (at(0, 0x4d, 0x5a)) return { kind: 'pe' };
  if (at(0, 0x64, 0x86) && b.length >= 20) return { kind: 'coff' };
  return null;
}

const ARCH_HELP = 'compile for x86-64: clang --target=x86_64-linux-gnu -c (Linux objects) or clang -arch x86_64 -c (macOS)';

// The code of an object file: {format, functions: [{name, section, address, size, bytes[, symbol]}], sections: [{name,
// address, bytes}] (the code sections, with their addresses as the functions have them), starts: [addresses] (function
// starts the file lists apart from its symbols, which a stripped executable keeps: ELF's .eh_frame, Mach-O's
// LC_FUNCTION_STARTS; for a range's decoding)} or {error}.
// Names are unique (uniqueNames): a function whose symbol name occurs more than once has its address in its name, and
// `symbol` is the name in the file.
/** @returns {any} */
export function readObject(bytes) {
  const b = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  const k = objectKind(b);
  if (!k) return { error: 'not an object file' };
  try {
    const r = readContainer(b, k);
    if (r.functions) uniqueNames(r.functions);
    return r;
  } catch (e) {
    return { error: `a damaged or truncated object file (${e.message})` };
  }
}

// A static executable (or a relocatable object made by ld -r) has local symbols with the same name: static functions of
// different translation units, their .cold parts, glibc's helpers. In llvm-objdump -d's text each function's header
// ("0000000000401000 <step>:") becomes a label, and a label defined twice fails to assemble. So every function whose
// name occurs more than once is named NAME.0xADDR (its address; a plain label as loop-find.js reads one), all of them:
// none is the NAME of a -func, which says that NAME is ambiguous (resolveFunction). A file without repeated names keeps
// its names: its text is llvm-objdump's, as before.
function uniqueNames(functions) {
  const count = new Map();
  for (const f of functions) count.set(f.name, (count.get(f.name) ?? 0) + 1);
  const taken = new Set(functions.map((f) => f.name));
  for (const f of functions) {
    if (count.get(f.name) === 1) continue;
    let name = `${f.name}.0x${f.address.toString(16)}`;
    for (let k = 2; taken.has(name); k++) name = `${f.name}.0x${f.address.toString(16)}.${k}`; // (a symbol of that name too)
    taken.add(name);
    f.symbol = f.name;
    f.name = name;
  }
}

function readContainer(b, k) {
  if (k.kind === 'elf') return readElf(b);
  if (k.kind === 'macho') return readMachO(b);
  if (k.kind === 'fat') return readFat(b);
  if (k.kind === 'macho32') return { error: `a 32-bit Mach-O file: wuica analyzes x86-64 code; ${ARCH_HELP}` };
  if (k.kind === 'archive') return { error: 'an archive (.a): extract an object from it (ar x lib.a foo.o) and give that' };
  return { error: `${k.kind === 'pe' ? 'a PE (Windows) executable' : 'a COFF object file'}: not supported yet; disassemble it and pipe the listing (llvm-objdump -d FILE | wuica)` };
}

function view(b) { return new DataView(b.buffer, b.byteOffset, b.byteLength); }
const u64 = (dv, o) => Number(dv.getBigUint64(o, true));
const cstr = (b, o) => { let e = o; while (e < b.length && b[e] !== 0) e++; return td.decode(b.subarray(o, e)); };

function readElf(b) {
  if (b[4] !== 2) return { error: `a 32-bit ELF file: wuica analyzes x86-64 code; ${ARCH_HELP}` };
  if (b[5] !== 1) return { error: 'a big-endian ELF file: wuica analyzes x86-64 code' };
  const dv = view(b);
  const type = dv.getUint16(16, true), machine = dv.getUint16(18, true);
  if (machine !== ELF_X86_64) {
    const what = machine === ELF_AARCH64 ? 'an AArch64 (arm64)' : machine === ELF_386 ? 'a 32-bit x86' : `a (machine ${machine})`;
    return { error: `${what} ELF file: wuica analyzes x86-64 code; ${ARCH_HELP}` };
  }
  const shoff = u64(dv, 0x28), shentsize = dv.getUint16(0x3a, true), shnum = dv.getUint16(0x3c, true), shstrndx = dv.getUint16(0x3e, true);
  const sh = [];
  for (let i = 0; i < shnum; i++) {
    const o = shoff + i * shentsize;
    sh.push({ nameOff: dv.getUint32(o, true), type: dv.getUint32(o + 4, true), flags: u64(dv, o + 8), addr: u64(dv, o + 16), offset: u64(dv, o + 24), size: u64(dv, o + 32), link: dv.getUint32(o + 40, true), entsize: u64(dv, o + 56) });
  }
  const strtab = sh[shstrndx];
  for (const s of sh) s.name = strtab ? cstr(b, strtab.offset + s.nameOff) : '';
  const relocatable = type === 1;
  // a relocatable object's code sections all start at 0 (-ffunction-sections: one per function): they are laid out one
  // after another at multiples of 64, so that an address modulo 64 (the alignment of a loop) is the one in its section
  // code sections: allocated and executable, with bytes in the file
  const code = sh.map((s, i) => ({ ...s, index: i })).filter((s) => (s.flags & 0x6) === 0x6 && s.type !== 8 && s.size > 0);
  if (!code.length) return { error: 'no code sections (.text) in the file' };
  // the symbols: .symtab, else .dynsym (a stripped executable)
  const symtab = sh.find((s) => s.type === 2) ?? sh.find((s) => s.type === 11);
  const syms = [];
  if (symtab) {
    const names = sh[symtab.link];
    for (let o = symtab.offset; o + 24 <= symtab.offset + symtab.size; o += 24) {
      const info = b[o + 4], shndx = dv.getUint16(o + 6, true), type = info & 0xf;
      const name = cstr(b, names.offset + dv.getUint32(o, true));
      if (!name || (type !== 2 && type !== 0) || shndx === 0 || shndx >= 0xff00) continue;
      syms.push({ name, shndx, value: u64(dv, o + 8), size: u64(dv, o + 16), func: type === 2 });
    }
  }
  const functions = [], sections = [];
  let next = 0;
  for (const s of code) {
    const base = relocatable ? 0 : s.addr;
    const at = relocatable ? next : s.addr;
    next = Math.ceil((next + s.size) / 64) * 64;
    sections.push({ name: s.name, address: at, bytes: b.subarray(s.offset, s.offset + s.size) });
    let list = syms.filter((x) => x.shndx === s.index && !x.name.startsWith('.L'));
    // functions if the file says which (STT_FUNC), else every label in it (hand-written code)
    if (list.some((x) => x.func)) list = list.filter((x) => x.func);
    functions.push(...ranges(list.map((x) => ({ name: x.name, start: x.value - base, size: x.size })), s.size, s.name).map((f) => ({
      ...f, section: s.name, address: at + f.start, bytes: b.subarray(s.offset + f.start, s.offset + f.start + f.size),
    })));
  }
  return { format: `elf64-x86-64${relocatable ? '' : type === 2 ? ' (executable)' : ' (shared object)'}`, functions, sections, starts: relocatable ? [] : ehFrameStarts(b, dv, sh) };
}

// The start addresses of .eh_frame's FDEs (each a function's, or a part's: gcc's .cold code), sorted: what a stripped
// executable still says about where its functions start. [] without .eh_frame; an FDE whose address is encoded in an
// unusual way is left out.
function ehFrameStarts(b, dv, sh) {
  try {
    return frameStarts(b, dv, sh);
  } catch {
    return []; // (a damaged .eh_frame: only a range's decoding starts further back)
  }
}
function frameStarts(b, dv, sh) {
  const e = sh.find((s) => s.name === '.eh_frame' && s.size > 0 && s.type !== 8);
  if (!e) return [];
  const end = Math.min(b.length, e.offset + e.size);
  const leb = (p) => { let x; do x = b[p.at++]; while (x & 0x80 && p.at < end); }; // (skipped: ULEB128 or SLEB128)
  const size = (enc) => ({ 0x0: 8, 0x2: 2, 0x3: 4, 0x4: 8, 0xa: 2, 0xb: 4, 0xc: 8 })[enc & 0x0f];
  const encs = new Map(); // a CIE's offset -> the encoding of its FDEs' addresses ('R')
  const out = [];
  for (let o = e.offset; o + 4 <= end;) {
    let len = dv.getUint32(o, true), hl = 4;
    if (len === 0) break;
    if (len === 0xffffffff) { len = u64(dv, o + 4); hl = 12; }
    const body = o + hl, next = body + len, idSize = hl === 4 ? 4 : 8;
    if (next > end) break;
    const id = idSize === 4 ? dv.getUint32(body, true) : u64(dv, body);
    if (id === 0) { // a CIE: version, augmentation, alignments, return register, augmentation data
      const p = { at: body + idSize };
      const version = b[p.at++];
      let aug = '';
      while (p.at < next && b[p.at] !== 0) aug += String.fromCharCode(b[p.at++]);
      p.at++;
      if (aug.includes('eh')) p.at += 8;
      leb(p); leb(p);
      if (version === 1) p.at++; else leb(p);
      let enc = 0;
      if (aug[0] === 'z') {
        leb(p);
        for (const c of aug.slice(1)) {
          if (c === 'R') enc = b[p.at++];
          else if (c === 'L') p.at++;
          else if (c === 'P') { const pe = b[p.at++]; p.at += size(pe) ?? 8; } else if (c !== 'S' && c !== 'B') break;
        }
      }
      encs.set(o, enc);
    } else { // an FDE: its CIE is `id` bytes before the id field
      const enc = encs.get(body - id), at = body + idSize;
      const sz = enc === undefined ? null : size(enc);
      if (sz && at + sz <= next && ((enc & 0x70) === 0 || (enc & 0x70) === 0x10)) {
        const signed = (enc & 0x08) !== 0;
        const v = sz === 2 ? (signed ? dv.getInt16(at, true) : dv.getUint16(at, true)) : sz === 4 ? (signed ? dv.getInt32(at, true) : dv.getUint32(at, true)) : Number(dv.getBigInt64(at, true));
        const a = (enc & 0x70) === 0x10 ? e.addr + (at - e.offset) + v : v; // pcrel: from the field's address
        if (a > 0) out.push(a);
      }
    }
    o = next;
  }
  return out.sort((x, y) => x - y);
}

// Function ranges in a section of `size` bytes: each symbol to its size, or to the next symbol (or the end); code before
// the first symbol (or a section without symbols) as one function named after the section.
function ranges(list, size, section) {
  const sorted = [...list].filter((x) => x.start >= 0 && x.start < size).sort((a, c) => a.start - c.start || a.name.localeCompare(c.name));
  const out = [];
  const seen = new Set();
  if (!sorted.length || sorted[0].start > 0) out.push({ name: section, start: 0, size: sorted.length ? sorted[0].start : size });
  sorted.forEach((x, k) => {
    if (seen.has(x.start)) return; // aliases: the first name
    seen.add(x.start);
    const next = sorted.slice(k + 1).find((y) => y.start > x.start)?.start ?? size;
    out.push({ name: x.name, start: x.start, size: x.size > 0 ? Math.min(x.size, size - x.start) : next - x.start });
  });
  return out.filter((f) => f.size > 0);
}

function readFat(b) {
  const dv = new DataView(b.buffer, b.byteOffset, b.byteLength); // big-endian header
  const n = dv.getUint32(4, false);
  const archs = [];
  for (let i = 0; i < n; i++) {
    const o = 8 + i * 20;
    const cpu = dv.getUint32(o, false), offset = dv.getUint32(o + 8, false), size = dv.getUint32(o + 12, false);
    archs.push({ cpu, offset, size });
  }
  const x = archs.find((a) => a.cpu === MACHO_X86_64);
  if (!x) return { error: `a universal Mach-O file without x86-64 code (${archs.map((a) => cpuName(a.cpu)).join(', ')}): wuica analyzes x86-64 code; ${ARCH_HELP}` };
  return readMachO(b.subarray(x.offset, x.offset + x.size));
}

const cpuName = (c) => (c === MACHO_ARM64 ? 'arm64' : c === MACHO_X86_64 ? 'x86_64' : c === MACHO_I386 ? 'i386' : `cpu ${c}`);

function readMachO(b) {
  const dv = view(b);
  const cpu = dv.getUint32(4, true), filetype = dv.getUint32(12, true), ncmds = dv.getUint32(16, true);
  if (cpu !== MACHO_X86_64) return { error: `${cpu === MACHO_ARM64 ? 'an arm64' : `a ${cpuName(cpu)}`} Mach-O file: wuica analyzes x86-64 code; ${ARCH_HELP}` };
  const sects = [];
  /** @type {{symoff: number, nsyms: number, stroff: number} | null} */
  let symtab = null;
  let textAddr = 0;
  /** @type {{off: number, size: number} | null} */
  let fstarts = null;
  let o = 32;
  for (let i = 0; i < ncmds; i++) {
    const cmd = dv.getUint32(o, true), size = dv.getUint32(o + 4, true);
    if (cmd === 0x19) { // LC_SEGMENT_64
      if (cstr(b.subarray(0, o + 24), o + 8) === '__TEXT') textAddr = u64(dv, o + 24);
      const nsects = dv.getUint32(o + 64, true);
      for (let k = 0; k < nsects; k++) {
        const s = o + 72 + k * 80;
        sects.push({ name: cstr(b.subarray(0, s + 16), s), segment: cstr(b.subarray(0, s + 32), s + 16), addr: u64(dv, s + 32), size: u64(dv, s + 40), offset: dv.getUint32(s + 48, true), flags: dv.getUint32(s + 64, true) });
      }
    } else if (cmd === 0x2) { // LC_SYMTAB
      symtab = { symoff: dv.getUint32(o + 8, true), nsyms: dv.getUint32(o + 12, true), stroff: dv.getUint32(o + 16, true) };
    } else if (cmd === 0x26) { // LC_FUNCTION_STARTS
      fstarts = { off: dv.getUint32(o + 8, true), size: dv.getUint32(o + 12, true) };
    }
    o += size;
  }
  // code: sections with instructions (S_ATTR_PURE_INSTRUCTIONS or S_ATTR_SOME_INSTRUCTIONS), with bytes in the file
  const code = sects.map((s, i) => ({ ...s, index: i + 1 })).filter((s) => (s.flags & 0x80000400) !== 0 && (s.flags & 0xff) !== 1 && s.size > 0);
  if (!code.length) return { error: 'no code sections (__text) in the file' };
  const syms = [];
  if (symtab) {
    for (let k = 0; k < symtab.nsyms; k++) {
      const e = symtab.symoff + k * 16;
      const type = b[e + 4], sect = b[e + 5];
      if (type & 0xe0 || (type & 0x0e) !== 0x0e) continue; // debugging entries; not defined in a section
      const name = cstr(b, symtab.stroff + dv.getUint32(e, true));
      // the assembler's local labels (ltmp0, l_..., L...) are not functions
      if (!name || /^(?:ltmp\d+|l_|L)/.test(name)) continue;
      syms.push({ name, sect, value: u64(dv, e + 8) });
    }
  }
  const functions = [], sections = [];
  for (const s of code) {
    const list = syms.filter((x) => x.sect === s.index).map((x) => ({ name: x.name, start: x.value - s.addr, size: 0 }));
    const label = `${s.segment},${s.name}`;
    sections.push({ name: label, address: s.addr, bytes: b.subarray(s.offset, s.offset + s.size) });
    functions.push(...ranges(list, s.size, label).map((f) => ({ ...f, section: label, address: s.addr + f.start, bytes: b.subarray(s.offset + f.start, s.offset + f.start + f.size) })));
  }
  // LC_FUNCTION_STARTS: ULEB128 deltas from the __TEXT segment's address, ended by a 0
  const starts = [];
  if (fstarts && fstarts.off + fstarts.size <= b.length) {
    let a = textAddr, v = 0, shift = 0;
    for (let p = fstarts.off; p < Math.min(b.length, fstarts.off + fstarts.size); p++) {
      v += (b[p] & 0x7f) * 2 ** shift;
      shift += 7;
      if (b[p] & 0x80) continue;
      if (v === 0) break;
      a += v;
      starts.push(a);
      v = 0; shift = 0;
    }
  }
  return { format: `mach-o x86-64${filetype === 1 ? '' : ' (executable)'}`, functions, sections, starts };
}

// llvm-objdump -d's text of the functions: decode(bytes) -> [{addr, opcode, asm, category}] from the analyzer's decoder
// (addr relative to the bytes; a branch's target in `asm` relative to its own address, as XED prints it). A function
// with `from` and `to` (offsets in its bytes): only the instructions from..to, under its header (as llvm-objdump
// --start-address --stop-address prints them).
export function objdumpText(obj, decode, name = 'input') {
  const lines = [`${name}:\tfile format ${obj.format}`, ''];
  let section = null;
  for (const f of obj.functions) {
    if (f.section !== section) { lines.push(`Disassembly of section ${f.section}:`, ''); section = f.section; }
    lines.push(`${f.address.toString(16).padStart(16, '0')} <${f.name}>:`);
    const from = f.from ?? 0, to = f.to ?? f.bytes.length;
    // (decoded from `from` and again from each of f.restarts: offsets of function starts in from..to)
    const cuts = [from, ...(f.restarts ?? []), to];
    const instrs = cuts.slice(1).flatMap((z, k) => decode(f.bytes.subarray(cuts[k], z)).map((i) => ({ ...i, addr: i.addr + cuts[k] })));
    let pos = from;
    const bytesOf = (a, z) => [...f.bytes.subarray(a, z)].map((x) => x.toString(16).padStart(2, '0')).join(' ');
    const line = (at, len, text) => lines.push(`${(f.address + at).toString(16).padStart(8)}: ${bytesOf(at, at + len).padEnd(29)}\t${text}`);
    for (const i of instrs) {
      for (; pos < i.addr; pos++) line(pos, 1, '<unknown>'); // bytes the decoder could not read
      const len = i.opcode.length / 2;
      let text = i.asm.trim().replace(/\s+/g, ' ');
      const m = /^(\S+) (0x[0-9a-f]+)$/i.exec(text);
      if (m && /^(?:COND_BR|UNCOND_BR|CALL)$/.test(i.category)) {
        const t = f.address + i.addr + Number(BigInt.asIntN(64, BigInt(m[2])));
        const inside = t >= f.address && t < f.address + f.bytes.length;
        text = `${m[1]}\t0x${t.toString(16)}${inside ? ` <${f.name}${t > f.address ? `+0x${(t - f.address).toString(16)}` : ''}>` : ''}`;
      }
      line(i.addr, len, text);
      pos = i.addr + len;
    }
    for (; pos < to; pos++) line(pos, 1, '<unknown>');
    lines.push('');
  }
  return lines.join('\n');
}

// The function a -func name means among an object's functions: exact, else without Mach-O's leading underscore, else a
// unique part of a name. {name} or {error} (the candidates when ambiguous, the functions when none matches). A name the
// file gives to several functions (uniqueNames: NAME.0xADDR) is ambiguous: the error lists them with their addresses.
export function resolveFunction(functions, func) {
  const names = [...new Set(functions.map((f) => f.name))];
  if (names.includes(func)) return { name: func };
  for (const symbol of [func, `_${func}`]) {
    const same = functions.filter((f) => f.symbol === symbol);
    if (!same.length) continue;
    const shown = same.slice(0, 10).map((f) => `0x${f.address.toString(16)}`);
    const at = `${shown.slice(0, -1).join(', ')}${same.length > 2 ? ',' : ''} and ${shown[shown.length - 1]}${same.length > 10 ? ` (and ${same.length - 10} more: -funcs lists them)` : ''}`;
    return { error: `func: ${JSON.stringify(func)} names ${same.length} functions of the file, at ${at} (static functions of different source files, or parts of one): give it with its address, -func ${same[0].name}${same.length === 2 ? ` or -func ${same[1].name}` : ''}` };
  }
  const under = names.filter((n) => n === `_${func}`);
  if (under.length === 1) return { name: under[0] };
  const part = names.filter((n) => n.includes(func));
  if (part.length === 1) return { name: part[0] };
  // (a static executable has thousands of functions: a long list is left to -funcs)
  const list = (xs) => (xs.length <= 20 ? xs.join(', ') : `${xs.slice(0, 20).join(', ')}, and ${xs.length - 20} more: -funcs lists them`);
  if (part.length > 1) return { error: `func: ${JSON.stringify(func)} is part of ${part.length} function names (${list(part)}): give one of them` };
  return { error: `func: ${JSON.stringify(func)} is not a function of the file (functions: ${list(names) || 'none'})` };
}

// The code at addresses start..end (end excluded) as functions for objdumpText (each with `from` and `to`): the
// functions of one code section that the range overlaps, each from its symbol to the next one (padding included, as
// llvm-objdump shows it; `restarts`: the offsets of the function starts inside the part). {functions} or {error}. start
// and end must be instruction boundaries: the code is decoded from the last function start at or before start, and again
// from each function start up to end (only that far: a large executable is not decoded as a whole); an end inside an
// instruction is an error too.
export function rangeFunctions(obj, decode, start, end) {
  const hex = (a) => `0x${a.toString(16)}`;
  const name = `${hex(start)}:${hex(end)}`;
  const s = obj.sections.find((x) => start >= x.address && start < x.address + x.bytes.length);
  if (!s) {
    const list = obj.sections.slice(0, 6).map((x) => `${x.name} ${hex(x.address)} to ${hex(x.address + x.bytes.length)}`);
    return { error: `range: ${hex(start)} is not in the code (code sections: ${list.join(', ')}${obj.sections.length > 6 ? `, and ${obj.sections.length - 6} more` : ''})` };
  }
  const sEnd = s.address + s.bytes.length;
  if (end > sEnd) return { error: `range: ${name} runs past the end of section ${s.name} (${hex(sEnd)}): a range must lie in one code section` };
  // the section's functions in address order, each to the next one's start (or the section's end)
  const fs = obj.functions.filter((f) => f.section === s.name && f.address >= s.address && f.address < sEnd).sort((a, c) => a.address - c.address);
  // the known function starts (symbols, and those the file lists: a stripped executable has one function for all of
  // .text) and what each is; the decode restarts at each, so data or padding before a function does not hide its
  // instruction boundaries
  const known = new Map();
  for (const a of obj.starts ?? []) if (a >= s.address && a < sEnd) known.set(a, 'a function start the file lists');
  for (const f of fs) if (!known.has(f.address) || !known.get(f.address).startsWith('the start of')) known.set(f.address, `the start of ${f.name}`);
  let from = [...known.keys()].reduce((m, a) => (a <= start && a > m ? a : m), -1);
  if (from < 0) { from = s.address; known.set(from, `the start of ${s.name}`); }
  // instruction boundaries from `from` to a little past end (the instruction end may be inside of), one piece per known
  // start; an undecodable byte is one (objdumpText prints it as <unknown>)
  const stop = Math.min(sEnd, end + 15);
  const restarts = [...known.keys()].filter((a) => a >= from && a < stop).sort((a, c) => a - c);
  const bounds = new Set(), instrs = [];
  restarts.forEach((p, k) => {
    const q = k + 1 < restarts.length ? restarts[k + 1] : stop;
    let pos = 0;
    for (const i of decode(s.bytes.subarray(p - s.address, q - s.address))) {
      for (; pos < i.addr; pos++) bounds.add(p + pos);
      bounds.add(p + i.addr);
      pos = i.addr + i.opcode.length / 2;
      instrs.push([p + i.addr, i.opcode.length / 2]);
    }
    for (; p + pos < q; pos++) bounds.add(p + pos);
    bounds.add(q);
  });
  const sorted = [...bounds].sort((a, c) => a - c);
  const near = (a) => `${hex(sorted.filter((x) => x < a).pop() ?? from)} and ${hex(sorted.find((x) => x > a) ?? stop)}`;
  // (the start the boundaries at a were decoded from)
  const decodedFrom = (a) => { const p = restarts.filter((x) => x <= a).pop() ?? from; return `decoded from ${hex(p)}, ${known.get(p)}`; };
  const within = (a) => instrs.find(([x, n]) => x < a && a < x + n);
  const c = within(start);
  if (!bounds.has(start)) return { error: `range: no instruction starts at ${hex(start)} (${c ? `it is inside the instruction at ${hex(c[0])}, ${c[1]} bytes; ` : ''}${decodedFrom(start)}); the nearest instruction boundaries are ${near(start)}` };
  const e = within(end);
  if (!bounds.has(end) && end !== sEnd) return { error: `range: the end ${hex(end)} is inside ${e ? `the instruction at ${hex(e[0])} (${e[1]} bytes; ${decodedFrom(end)})` : `an instruction (${decodedFrom(end)})`}; the nearest instruction boundaries are ${near(end)}` };
  // the pieces: the code before the section's first function (if the range starts there), then each function's part;
  // each with the known starts inside its part, where objdumpText restarts its decode
  const pieces = [];
  const piece = (fname, address, limit) => {
    const a = Math.max(start, address), z = Math.min(end, limit);
    if (a < z) {
      const at = restarts.filter((p) => p > a && p < z).map((p) => p - address);
      pieces.push({ name: fname, section: s.name, address, bytes: s.bytes.subarray(address - s.address, limit - s.address), from: a - address, to: z - address, ...(at.length ? { restarts: at } : {}) });
    }
  };
  if (!fs.length || start < fs[0].address) piece(s.name, s.address, fs.length ? fs[0].address : sEnd);
  for (let k = 0; k < fs.length && fs[k].address < end; k++) {
    if (k > 0 && fs[k - 1].address === fs[k].address) continue; // (aliases: the first name)
    let j = k + 1;
    while (j < fs.length && fs[j].address === fs[k].address) j++;
    const limit = j < fs.length ? fs[j].address : sEnd;
    if (limit > start) piece(fs[k].name, fs[k].address, limit);
  }
  return { functions: pieces };
}
