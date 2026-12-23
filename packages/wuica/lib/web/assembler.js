// Adapter for the assembler module (wuica_asm.wasm: LLVM's x86 assembler, built in assembler/). The rest of the
// page only uses: WasmAssembler.create(bytes), assemble(text, syntax) and the result shape below. The page runs small
// sources on its own thread and large ones in a worker (assembler-rpc.js).
//
// The interface is the one of assembler/README.md ("Interface", "Rules"): exports memory, _initialize, malloc,
// free, wuica_assemble, wuica_fatal_message; no imports (the import object is {});
//   int wuica_assemble(const char *text /* UTF-8, NUL-terminated */, int syntax /* 0 Intel, 1 AT&T */,
//                      unsigned char *out, unsigned out_cap, char *err, unsigned err_cap)
//   returns  the number of .text bytes, or -1 (diagnostics in err), -2 (out too small: "N bytes needed"),
//            -3 (bad arguments / internal error); err holds llvm-mc style diagnostics, or warnings on success.
// _initialize() once per instance; views of the memory after each call; a trap (out of memory) makes the instance
// unusable: it is dropped and the next call instantiates the compiled module again.
// GNU as's {load}/{store} hints, which LLVM rejects, are removed at the start of a line, as the README suggests
// (they only pick between two encodings of the same length).
//
// assemble() resolves to
//   { ok: true,  bytes: Uint8Array, diagnostics: [...] }   diagnostics: warnings, if any
//   { ok: false, diagnostics: [{ line, column, severity, message }] }   line/column are 1-based or null
// No DOM and no fetch in here.

export const SYNTAX = Object.freeze({ intel: 0, att: 1 });
const ERR_CAP = 16384;
const OUT_CAP = 1 << 16;
// At most this much machine code (as in the npm package), assembled or given as hex: a block this large is already
// more than the analyzer can simulate in its memory.
export const MAX_CODE_BYTES = 1 << 20;
export const tooMuchCode = (bytes) => `Too much machine code: ${bytes.toLocaleString('en-US')} bytes (at most ${MAX_CODE_BYTES.toLocaleString('en-US')})`;

// llvm-mc's diagnostics: "<input>:LINE:COL: error: MESSAGE", followed by the source line and a caret line.
export function parseDiagnostics(text) {
  const out = [];
  for (const l of String(text ?? '').split('\n')) {
    const m = /^[^:\n]*:(\d+):(\d+): (error|warning|note): (.*)$/.exec(l);
    if (m) out.push({ line: Number(m[1]), column: Number(m[2]), severity: m[3], message: m[4].trim() });
  }
  const rest = String(text ?? '').trim();
  if (out.length === 0 && rest !== '') out.push({ line: null, column: null, severity: 'error', message: rest.split('\n')[0] });
  return out;
}

// The text as the module gets it, the one preparation for the page and the npm package (lib/wasm.js): no byte order
// mark at the start (not code: LLVM would reject it), a NUL character as a space (the module reads a C string, which
// ends at the first NUL: clang -g -S writes NULs into the comments of its .debug_str bytes, and the text after one,
// with the labels it defines, would be lost), stripHints, and no line table (withoutLineTable). Lines and columns stay
// where they are.
export function prepareSource(text) {
  return withoutLineTable(stripHints(String(text).replace(/^\uFEFF/, '').replace(/\0/g, ' ')));
}

// The line table's directives, a `.loc` and a numbered `.file` on a line of their own (after labels), blanked (the columns stay): the
// bytes of the code do not depend on them (asm-regions.js reads the lines from them before), while LLVM 22 rejects some
// of gcc's: DWARF 5 (gcc 11 and later -g) with ".file 0" gives "unassigned file number in '.loc'", a "view N" operand
// "unknown sub-directive". A view's symbol (.LVU3), which the debug sections can use, is defined as 0 after the text.
const LINE_TABLE = /^([ \t]*(?:[\w.$@]+:[ \t]*)*)(\.loc[ \t][^\n;#]*|\.file[ \t]+\d+[ \t](?:"(?:[^"\\\n]|\\.)*"|[^\n;#"])*)/gm;
export function withoutLineTable(text) {
  const views = new Set();
  const out = text.replace(LINE_TABLE, (_, lead, d) => {
    const v = /\bview[ \t]+([A-Za-z_.$][\w.$]*)/.exec(d);
    if (d.startsWith('.loc') && v) views.add(v[1]);
    return lead + ' '.repeat(d.length);
  });
  return views.size ? `${out}\n${[...views].map((n) => `.set ${n}, 0`).join('\n')}\n` : out;
}

// Removes GNU as's {load} / {store} pseudo-prefixes at the start of a line (LLVM 22 says "unknown prefix"), and reads
// directives of newer compilers that the bundled LLVM 22 does not know: clang 23's `.prefalign LOG2, END, FILL` (a
// function's preferred alignment) as `.p2align LOG2`, the alignment clang 22 wrote there (after labels, in any case, up to
// a ';' or '#': what follows stays). Lines stay where they are.
export function stripHints(text) {
  return text.replace(/^([ \t]*)\{(?:load|store)\}[ \t]*/gm, '$1')
    .replace(/^([ \t]*(?:[\w.$@]+:[ \t]*)*)\.prefalign[ \t]+(\d+)[^\n#;]*/gim, '$1.p2align $2');
}

// LLVM (like GNU as) reads ';' as a separator between statements, not as a comment, so "add rax, 1 ; note" fails with
// "invalid instruction mnemonic 'note'". Such an error (right after a ';') gets a hint. diagnostics: changed in place.
export function semicolonHint(diagnostics, text) {
  const lines = String(text).split('\n');
  for (const d of diagnostics) {
    if (d.severity !== 'error' || !d.line || !d.column || !/^(invalid instruction mnemonic|unexpected token at start of statement)/.test(d.message)) continue;
    if (/;\s*$/.test((lines[d.line - 1] ?? '').slice(0, d.column - 1))) d.message += " (';' separates instructions; comments start with '#')";
  }
  return diagnostics;
}

// The analyzer only models 64-bit code: a source that switches the assembler to 16- or 32-bit mode (.code16,
// .code16gcc, .code32; LLVM accepts them in lower case only) would be analyzed as 64-bit code without a word.
// Returns {line, column, message} for the first such directive (outside comments), or null.
export function codeModeError(text) {
  // block comments, lines kept (an unterminated one is matched to the end and kept: the search does not start again at
  // each '/*' after it)
  const plain = String(text).replace(/\/\*[\s\S]*?(\*\/|$)/g, (c, end) => (end ? c.replace(/[^\n]/g, ' ') : c));
  const lines = plain.split('\n');
  for (let i = 0; i < lines.length; i++) {
    const code = lines[i].replace(/(#|\/\/).*$/, '');
    let at = 0;
    for (const stmt of code.split(';')) {
      const m = /^(\s*(?:[\w.$@]+:\s*)*)(\.code(?:16gcc|16|32))(?=\s|$)/.exec(stmt);
      if (m) return { line: i + 1, column: at + m[1].length + 1, message: `${m[2]}: only 64-bit code can be analyzed` };
      at += stmt.length + 1;
    }
  }
  return null;
}

// LLVM's Intel syntax accepts operands whose brackets do not match and reads something else: "add rax, [rdi" as the
// address 0. The errors of a text that it accepted: [{line, column, severity, message}] for the brackets that are not
// closed, or closed without being open. Not in strings, character constants, comments and directives, in code between
// .if and .endif (which may not be assembled) and after .end; the first 100; not in a text with macros (their arguments are any text).
export function bracketErrors(text) {
  const out = [];
  if (!/[([\])]/.test(text) || /^[ \t]*\.(?:macro|irpc?)\b/im.test(text)) return out;
  const CLOSE = { '(': ')', '[': ']' };
  let block = false, skipped = 0; // in a block comment; the .if around the line
  const lines = text.split('\n');
  for (let n = 0; n < lines.length; n++) {
    const s = lines[n];
    if (!block && !/[([\])]|\/\*|\.(?:if|end)/i.test(s)) continue;
    const at = (i, message) => { if (!skipped) out.push({ line: n + 1, column: i + 1, severity: 'error', message }); };
    /** @type {any[]} */
    let open = []; // the open brackets of the statement: [character, index]
    let start = 0; // of the statement
    const end = (i) => {
      const d = /^\s*(?:[\w.$@]+:\s*)*\.(if|endif|end\b)?/i.exec(s.slice(start, i));
      if (!d && open.length) at(open[0][1], `'${open[0][0]}' is not closed`);
      const name = d?.[1]?.toLowerCase();
      if (name === 'if') skipped++; else if (name === 'endif' && skipped) skipped--;
      open = [];
      start = i + 1;
      return name === 'end' && !skipped;
    };
    let i = 0;
    for (; i < s.length; i++) {
      const c = s[i];
      if (block) { if (c === '*' && s[i + 1] === '/') { block = false; i++; } continue; }
      if (c === '#' || (c === '/' && s[i + 1] === '/')) break;
      if (c === '/' && s[i + 1] === '*') { block = true; i++; }
      else if (c === '"') { for (i++; i < s.length && s[i] !== '"'; i++) if (s[i] === '\\') i++; }
      else if (c === "'") { const k = s[i + 1] === '\\' ? i + 3 : i + 2; if (s[k] === "'") i = k; }
      else if (c === ';') { if (end(i)) return out; }
      else if (c === '[' || c === '(') open.push([c, i]);
      else if (c === ']' || c === ')') {
        const o = /** @type {any} */ (open.pop());
        if (o && CLOSE[o[0]] === c) continue;
        if (!/^\s*(?:[\w.$@]+:\s*)*\./.test(s.slice(start, start + 200))) {
          if (open.some((x) => CLOSE[x[0]] === c)) at(o[1], `'${o[0]}' is not closed`); else at(i, `'${c}' closes nothing`);
        }
        open = [];
        while (i + 1 < s.length && !/[;#]/.test(s[i + 1])) i++; // (one error per statement)
      }
    }
    if (end(i) || out.length >= 100) break;
  }
  return out.slice(0, 100);
}

// True if the bytes are a WebAssembly module. A static host may answer a missing file with an HTML page and
// status 200, so the status of the response is not enough.
export function isWasm(bytes) {
  return bytes?.length >= 8 && bytes[0] === 0 && bytes[1] === 0x61 && bytes[2] === 0x73 && bytes[3] === 0x6d;
}

export class WasmAssembler {
  /** @type {any} */
  #module; // a WebAssembly.Module, or a function that makes the exports (create())
  /** @type {any} */
  #x = null; // the instance's exports

  // source: the bytes of wuica_asm.wasm, a WebAssembly.Module, or (tests) a function that returns a fresh object with
  // the exports.
  static async create(source) {
    const a = new WasmAssembler();
    if (typeof source === 'function' || source instanceof WebAssembly.Module) {
      a.#module = source;
    } else {
      if (!isWasm(source)) throw new Error('wuica_asm.wasm is not a WebAssembly module');
      a.#module = await WebAssembly.compile(source);
    }
    await a.#instantiate();
    return a;
  }

  // The size of the instance's memory (it only grows: the most it has used); 0 if there is no instance.
  get memoryBytes() { return this.#x?.memory.buffer.byteLength ?? 0; }

  // Drops the instance (and its memory); the next call makes a new one.
  reset() { this.#x = null; }

  async #instantiate() {
    let x;
    if (typeof this.#module === 'function') {
      x = this.#module();
    } else {
      // The module is specified to have no imports. If a build has some after all (WASI), give it functions that
      // fail with ENOSYS instead of refusing to load.
      const imports = {};
      for (const i of WebAssembly.Module.imports(this.#module)) {
        if (i.kind !== 'function') throw new Error(`wuica_asm.wasm: unsupported import ${i.module}.${i.name}`);
        (imports[i.module] ??= {})[i.name] = () => 52;
      }
      x = (await WebAssembly.instantiate(/** @type {WebAssembly.Module} */ (this.#module), imports)).exports;
    }
    for (const name of ['memory', 'malloc', 'free', 'wuica_assemble']) {
      if (!x[name]) throw new Error(`wuica_asm.wasm: export "${name}" is missing`);
    }
    x._initialize?.(); // static constructors; once per instance, before anything else
    this.#x = x;
  }

  #cstr(ptr) {
    const mem = new Uint8Array(this.#x.memory.buffer);
    let end = mem.indexOf(0, ptr);
    if (end < 0) end = mem.length;
    return new TextDecoder().decode(mem.subarray(ptr, end));
  }

  #run(source, syntax, outCap) {
    const x = this.#x;
    const textPtr = x.malloc(source.length);
    const outPtr = x.malloc(outCap);
    const errPtr = x.malloc(ERR_CAP);
    try {
      if (!textPtr || !outPtr || !errPtr) throw new Error('the assembler is out of memory');
      new Uint8Array(x.memory.buffer).set(source, textPtr); // a view made after the last malloc
      const status = x.wuica_assemble(textPtr, syntax, outPtr, outCap, errPtr, ERR_CAP);
      // Views after the call: the memory can have grown.
      const message = this.#cstr(errPtr);
      const bytes = status >= 0 ? new Uint8Array(x.memory.buffer).slice(outPtr, outPtr + status) : null;
      return { status, bytes, message };
    } finally {
      if (textPtr) x.free(textPtr);
      if (outPtr) x.free(outPtr);
      if (errPtr) x.free(errPtr);
    }
  }

  // text: assembly source; syntax: 'intel' | 'att'.
  async assemble(text, syntax = 'intel') {
    if (!(syntax in SYNTAX)) throw new TypeError(`unknown syntax: ${syntax}`);
    if (!this.#x) await this.#instantiate();
    // (a byte order mark at the start is not code: LLVM would reject it)
    const plain = prepareSource(text);
    const mode = codeModeError(plain);
    if (mode) return { ok: false, diagnostics: [{ severity: 'error', ...mode }] };
    const source = new TextEncoder().encode(plain + '\0');
    let r;
    try {
      r = this.#run(source, SYNTAX[syntax], OUT_CAP);
      if (r.status === -2) {
        const need = Number(/(\d+) bytes needed/.exec(r.message)?.[1]);
        if (need > MAX_CODE_BYTES) {
          return { ok: false, diagnostics: [{ line: null, column: null, severity: 'error', message: tooMuchCode(need) }] };
        }
        if (need > OUT_CAP) r = this.#run(source, SYNTAX[syntax], need);
      }
    } catch (e) {
      // A trap (LLVM's fatal error handler). The instance is unusable afterwards: drop it, the next call makes a new one.
      let fatal = '';
      try { const p = this.#x.wuica_fatal_message?.(); if (p) fatal = this.#cstr(p); } catch { /* ignore */ }
      this.#x = null;
      const message = fatal || (e instanceof Error ? e.message : String(e));
      return { ok: false, diagnostics: [{ line: null, column: null, severity: 'error', message: `the assembler failed: ${message}` }] };
    }
    const diagnostics = parseDiagnostics(r.message);
    if (r.status >= 0) {
      const brackets = bracketErrors(plain);
      return brackets.length ? { ok: false, diagnostics: [...diagnostics, ...brackets] } : { ok: true, bytes: r.bytes, diagnostics };
    }
    semicolonHint(diagnostics, plain);
    if (!diagnostics.some((d) => d.severity === 'error')) {
      diagnostics.push({ line: null, column: null, severity: 'error', message: `the assembler failed (code ${r.status})` });
    }
    return { ok: false, diagnostics };
  }
}
