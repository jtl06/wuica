// The text of a compiler, as Compiler Explorer shows it, in a form that the assembler reads. C++ names stand there in
// readable form ("dot(float const*, float const*, unsigned long):", "call operator new(unsigned long)",
// "vtable for X+16"), which no assembler accepts, and a constant is often not part of what was copied (".LC1[rip]").
// plainNames(text) writes a plain symbol of the same length for each such name, so every line and column stays where it
// is in the pasted text; originalNames() puts the names back into a message. Used before the loop finder and the
// assembler (loop-find.js preparePaste, asm-regions.js assembleMarked). No DOM (tests-js/web_compiler_names.mjs).
//
// What is rewritten (nothing that the assembler accepts as it is):
//   - a label at the start of a line, and a symbol in an operand, that is a C++ name: it has a parameter list, template
//     arguments, "::", or a prefix as "vtable for". A comma outside brackets, a register or a number as a parameter, or
//     an open bracket: not a name, and the line stays the error it is.
//   - a constant of the compiler (.LC0, .LCPI0_0, .LJTI0_0, .L.str) that the text uses and does not define: a symbol
//     without the .L, which LLVM takes as an external one. (Another undefined .L symbol stays an error.)
//   - GCC's "OFFSET FLAT:x" and "call [QWORD PTR x[rip]]", which LLVM's Intel syntax lacks: as "OFFSET x" and
//     "call QWORD PTR x[rip]"; its "movsx rax, edx" as movsxd.
//   - of MSVC: "name PROC" (a label), ENDP and the data lines (comments), "SHORT", "npad N", 20H, ?mangled@@names and
//     its labels ($LL4@dot); its operands without a register are relative to rip.
// A text with .macro or .irp is left as it is. One pass over each line: the time is linear in the text.

// a line without any of these has nothing to rewrite
const QUICK = /::|[\w>\])]\(|<| for | to |\[(?:abi:|clone |[A-Za-z]+ ptr )|flat:|\bSHORT\b|\$L[A-Z]|@[@\d]|\?|\b(?:npad|PROC|ENDP|D[BWDQ])\b|\b\d[\da-f]*h\b|\bmovsx[ \t]/i;
const MACROS = /^[ \t]*\.(?:macro|irpc?)\b/im;
const LABEL = /[ \t]*[\w.$@]+[ \t]*:(?!:)/y;
const PREFIX = /[ \t]*(?:lock|rep|repe|repz|repne|repnz|bnd|notrack|data16)(?=[ \t])/iy;
const MNEMONIC = /[ \t]*([.\w]+)(?=[ \t]|$)/y;
const BRANCH = /^(?:j[a-z]{1,4}|jmp[lqw]|call[lqw]?|loop[a-z]{0,2}|xbegin)$/i;
// the directives whose operands are symbols
const SYMBOLS = /^\.(?:quad|long|int|[48]byte|globa?l|weak|hidden|protected|local|type|size|set|comm)$/i;
const SIZE = /(?:(?:[a-z]{0,4}word|byte|near|far|offset|ptr|bcst)(?=[ \t])[ \t]*|[c-gs]s:)/iy;
const DOUBLE_BRACKET = /\[[ \t]*[qd]?word[ \t]+ptr[ \t]/iy;
const NUMBER_H = /(?:0[\da-f]+|[1-9][\da-f]{0,4})h\b/iy;
const MSVC_NAME = /\?[\w?@$]+|\$L[A-Z]{1,2}\d+@[\w?@$]+|__(?:real|[xyz]mm|mask)@[\da-f]+|<\w+>\$\d*/iy;
const MSVC_LABEL = /\$(?:L[A-Z]{1,2}|T)\d+(?:@[\w?@$]+)?/iy;
const OFFSET = /offset[ \t]+(?:flat:[ \t]*)?/iy;
// GCC's Intel syntax writes movsxd as movsx
const MOVSXD = /[ \t]+r(?:[abcd]x|[sd]i|[sb]p|\d+)[ \t]*,([ \t]*)(?:e[a-ds]|r\d+d\b|dword[ \t])/iy;
// a line that starts with one of these and ends in ":" is a mistyped instruction, not a name with a return type
const INSTRUCTION = /^(?:mov\w*|add|sub|i?mul|i?div|xor|and|or|cmp|test|lea|push|pop|inc|dec|sh[lr]|sa[lr]|ret|jmp|j[a-z]{1,2}|call)$/i;
const REGISTER = /^(?:[er](?:[abcd]x|[sd]i|[sb]p|ip)|r(?:[89]|1[0-5])[dwb]?|[xyz]mm\d+)$/i;

const SPECIAL = /(?:(?:construction )?vtable|VTT|typeinfo(?: name| fn)?|guard variable|reference temporary(?: #\d+)?|TLS (?:init|wrapper) function|(?:non-)?virtual thunk|covariant return thunk|(?:non-)?transaction clone|template parameter object) (?:for|to) /y;
const OPERATOR = /operator(?: (?:new|delete|co_await)\b(?:\[\])?|\(\)|\[\]|<=>|->\*?|<<=?|>>=?|&&|\|\||\+\+|--|[-+*/%^&|=!<>]=?|~|,|"" ?\w+)/y;
const SUFFIX = /\[(?:abi:|clone |(?:complete|base|deleting|allocating) )[^\]]{1,200}\]|\(\.[a-z][\w.]{0,60}\)/y;
const LAMBDA = /'(?:lambda|unnamed|block-literal)\w{0,20}'/y;
const BRACE = /\{(?:lambda|unnamed|default arg|parm)/y;
const MSVC_LAMBDA = /<(?:lambda|unnamed)/y;
const BACKTICK = /`[^`']{0,400}(?:`[^`']{0,400}'[^`']{0,400}){0,8}'/y;
const ANONYMOUS = '(anonymous namespace)';

// the end of the match of a sticky pattern at i, or 0
function after(re, s, i) {
  re.lastIndex = i;
  return re.test(s) ? re.lastIndex : 0;
}

const isWord = (c) => c !== undefined && /[\w$.~]/.test(c);
function wordEnd(s, i) { while (i < s.length && isWord(s[i])) i++; return i; }

// The name that starts at s[from]: {end (after its last character), cxx: it is a C++ name (see the top)}; null if it
// has an open bracket or something that no name has. A name ends at the first character outside brackets that cannot be
// part of one: ":", ",", "+16", "[rip]", "(%rip)", "@PLT", a comment.
function nameAt(s, from) {
  /** @type {string[]} */
  const open = []; // the closing brackets to come
  let i = after(SPECIAL, s, from), end = i || from, cxx = i > 0;
  let conversion = false, type = false; // after "operator" (and a type), "decltype"
  i ||= from;
  while (i < s.length) {
    const c = s[i], prev = i > from ? s[i - 1] : '', next = s[i + 1] ?? '';
    let k = 0; // the end of a part of the name that starts here
    if (isWord(c)) {
      if (c === 'o' && !isWord(prev)) k = after(OPERATOR, s, i);
      if (!k) {
        k = wordEnd(s, i);
        // (after the parameters: "foo(int) const", not another word)
        if (!open.length && s[i - 2] === ')' && prev === ' ' && !type && !/^(?:const|volatile|noexcept)$/.test(s.slice(i, Math.min(k, i + 9)))) break;
        if (k - i === 8) { conversion ||= s.startsWith('operator', i); type ||= s.startsWith('decltype', i); }
        if (open.length && REGISTER.test(s.slice(i, Math.min(k, i + 8)))) return null;
      }
      i = k;
      if (!open.length) end = i;
      continue;
    }
    if (open.length) {
      const top = open[open.length - 1];
      if (c === '%' || c === '\\' || c === ';' || c === '"') return null;
      if (c === '#' && !(top === '}' && /\d/.test(next))) return null; // ("{lambda()#1}")
      if (c === '(') open.push(')');
      else if (c === '[') open.push(']');
      else if (c === '{') open.push('}');
      else if (c === '<' && (isWord(prev) || prev === ']' || after(MSVC_LAMBDA, s, i))) open.push('>');
      else if (c === '>' && top === '>' && prev !== '-') open.pop();
      else if (c === ')' || c === ']' || c === '}') {
        while (open[open.length - 1] === '>') open.pop(); // (a "<" that was a comparison)
        if (open.pop() !== c) return null;
      }
      i++;
      if (!open.length) end = i;
      continue;
    }
    if (c === ' ') {
      if (i === from || !/[A-Za-z_~({<`'&*[]/.test(next)) break;
      i++;
      continue;
    }
    if (c === '*' || c === '&') { // part of a type, or of "foo() const &"; not "rax*4"
      if (i === from || !(/^[ *&:]?$/.test(next) || (conversion && next === '('))) break;
      i++;
      if (prev !== ' ' || c === '&') end = i;
      continue;
    }
    if (c === ':' && next === ':') k = i + 2;
    else if (c === '(' && s.startsWith(ANONYMOUS, i)) k = i + ANONYMOUS.length;
    else if (c === '[' || (c === '(' && next === '.')) k = after(SUFFIX, s, i);
    else if (c === '`') k = after(BACKTICK, s, i);
    else if (c === "'") k = after(LAMBDA, s, i);
    if (k) {
      cxx = true;
      i = k;
      if (c !== ':') end = i;
      continue;
    }
    // an opening bracket: of the parameters ("(%rip)", "(,%rax,8)" and "(4)" are not), the template arguments, a lambda
    if (c === '(' && i > from && prev !== ' ' && !/^ ?[%,\d]/.test(s.slice(i + 1, i + 3))) open.push(')');
    else if (c === '<' && ((isWord(prev) || prev === ']' || /[<>]/.test(s[i - 2] ?? '')) && !/[<=]/.test(next) || after(MSVC_LAMBDA, s, i) || after(MSVC_LAMBDA, s, i + 1))) open.push('>');
    else if (c === '{' && after(BRACE, s, i)) open.push('}');
    else break;
    cxx = true;
    i++;
  }
  return open.length ? null : { end, cxx };
}

// {text, names}: the text to assemble, line for line and column for column that of `text`, and the names in it: Map of
// each plain symbol -> the name it stands for (null: none).
/** @param {string} text @returns {{text: string, names: Map<string, string> | null}} */
export function plainNames(text) {
  if (!(QUICK.test(text) || text.includes('.L')) || MACROS.test(text)) return { text, names: null };
  const names = new Map(), symbols = new Map(); // symbol -> name, name -> symbol
  /** @type {Set<string> | null} */
  let taken = null; // the plain symbols of the text
  let count = 0;
  // the plain symbol of a name, as long as the name (the name itself if there are more names than symbols that long)
  // (key: what the symbol is for, if a name has several; length: of the symbol, if not the name's)
  const symbol = (name, key = name, length = name.length) => {
    const known = symbols.get(key);
    if (known !== undefined) return known;
    taken ??= new Set(text.match(/[\w.$@]+/g) ?? []);
    const plain = ((name.startsWith('$L') ? '.' : '') + name.slice(name.startsWith('$L') ? 1 : 0).replace(/\W/g, '_')).slice(0, length); // (MSVC's label: a local one)
    let s = plain;
    while (taken.has(s) || names.has(s)) {
      const n = `_${(count++).toString(36)}`;
      if (n.length > length) return name;
      s = plain.slice(0, length - n.length) + n;
    }
    names.set(s, names.get(name) ?? name);
    symbols.set(key, s);
    return s;
  };

  /** @type {[number, number, string][]} */
  let edits = []; // of the line, in order: [from, to, the text there]
  const blank = (from, to) => edits.push([from, to, ' '.repeat(to - from)]);
  const edited = (s) => {
    if (!edits.length) return s;
    const out = [];
    let at = 0;
    for (const [from, to, t] of edits) { out.push(s.slice(at, from), t); at = to; }
    out.push(s.slice(at));
    edits = [];
    return out.join('');
  };

  const msvc = /[ \t]PROC\b/.test(text);
  let procedure = 0; // MSVC: the number of the function (its labels and slots are its own: two can have a $LN5)
  const msvcName = (s, i) => after(MSVC_NAME, s, i) || (msvc ? after(MSVC_LABEL, s, i) : 0);
  const name = (s, from, to) => {
    const n = s.slice(from, to);
    edits.push([from, to, symbol(n, msvc && n[0] === '$' ? `${n} ${procedure}` : n)]);
  };

  // the symbols of the operands from s[p] on; returns where the code of the line ends (a comment, or the end), or -1
  // for operands that cannot be read
  // MSVC's memory operands are relative to rip and do not say so: the name's symbol with [rip], as long as the name
  const relative = (n) => `${symbol(n, `${n} [rip]`, n.length - 5)}[rip]`;
  const operands = (s, p, mnemonic) => {
    const lea = /^lea$/i.test(mnemonic);
    let pointer = false; // after "DWORD PTR"
    while (p < s.length) {
      const c = s[p];
      let k = 0;
      const ptr = pointer;
      pointer = false;
      if (c === '#' || c === ';' || (c === '/' && (s[p + 1] === '/' || s[p + 1] === '*'))) break;
      if (c === '"') {
        k = s.indexOf('"', p + 1) + 1;
        if (!k) return -1;
      } else if (c === '%' || c === '@' || c === '.') k = wordEnd(s, p + 1);
      else if ((k = msvcName(s, p)) && ptr && s[p] === '_' && s[k] !== '[') edits.push([p, k, relative(s.slice(p, k))]);
      else if (k) name(s, p, k);
      else if (/\d/.test(c)) {
        k = after(NUMBER_H, s, p);
        // MASM's hexadecimal: 0ffH as 0xff, 20H as 32
        if (k) edits.push([p, k, (c === '0' ? `0x${s.slice(p + 1, k - 1)}` : String(parseInt(s.slice(p, k - 1), 16))).padEnd(k - p)]);
        else k = wordEnd(s, p);
      } else if (lea && (k = after(OFFSET, s, p))) {
        // MSVC's "lea rcx, OFFSET FLAT:x" is lea rcx, x[rip]
        const n = msvcName(s, k) || nameAt(s, k)?.end || k, x = s.slice(k, n);
        edits.push([p, n, `${/^[\w.]*$/.test(x) ? x : symbol(x)}[rip]`.padEnd(n - p)]);
        k = n;
      } else if ((k = after(SIZE, s, p))) {
        pointer = /ptr[ \t]+$/i.test(s.slice(p, k));
        if (/^flat:/i.test(s.slice(k, k + 5))) { blank(k, k + 5); k += 5; }
      } else if (/[A-Za-z_~({<`']/.test(c)) {
        k = wordEnd(s, p);
        const n = REGISTER.test(s.slice(p, Math.min(k, p + 8))) ? { end: k, cxx: false } : nameAt(s, p);
        if (!n) return -1;
        if (n.cxx && msvc && ptr && s[n.end] !== '[' && n.end - p > 9) edits.push([p, n.end, relative(s.slice(p, n.end))]);
        else if (n.cxx) name(s, p, n.end);
        k = Math.max(n.end, p + 1);
      } else k = p + 1;
      p = k;
    }
    return p;
  };

  let block = false; // in a block comment
  const lines = text.split('\n');
  for (let i = 0; i < lines.length; i++) {
    let s = lines[i];
    if (block) { block = !s.includes('*/'); continue; }
    if (s.includes('/*') && !/#|\/\//.test(s)) block = s.lastIndexOf('/*') > s.lastIndexOf('*/');
    if (!msvc && !QUICK.test(s)) continue;
    if (msvc) {
      const m = /[ \t](PROC|ENDP|D[BWDQ])(?=[ \t]|$)|^[ \t]*ORG[ \t]/.exec(s), comment = s.indexOf(';');
      if (m && (comment < 0 || m.index < comment)) {
        const n = s.slice(0, m.index).trimEnd();
        if (m[1] === 'PROC') procedure++;
        if (m[1] === 'PROC' && n) s = `${/\W/.test(n) ? symbol(n) : n}:${' '.repeat(m.index + 4 - n.length)}${s.slice(m.index + 5)}`;
        else s = `#${s.slice(1)}`;
      }
      s = s.replace(';', '#');
    }
    // a name as the label of the line; then plain labels, prefixes
    let p = 0;
    if (/[A-Za-z_~({<`'?$]/.test(s[0] ?? '')) {
      const k = msvcName(s, 0), n = k ? { end: k, cxx: true } : nameAt(s, 0);
      if (k && /^[ \t]*=/.test(s.slice(k, k + 4))) name(s, 0, k); // (a stack slot: "<v>$ = 16")
      else if (n?.cxx && s[n.end] === ':' && /^\s?$/.test(s[n.end + 1] ?? '') && !INSTRUCTION.test(s.slice(0, 12).split(' ', 1)[0])) {
        name(s, 0, n.end);
        p = n.end + 1;
      }
    }
    for (const re of [LABEL, PREFIX]) for (let k; (k = after(re, s, p));) p = k;
    MNEMONIC.lastIndex = p;
    const m = MNEMONIC.exec(s);
    if (m && (m[1][0] !== '.' || SYMBOLS.test(m[1]))) {
      p = MNEMONIC.lastIndex;
      if (/^npad$/i.test(m[1])) edits.push([p - 4, /^[ \t]{2}/.test(s.slice(p, p + 2)) ? p + 1 : p, '.nops']);
      else {
        if (/^movsx$/i.test(m[1]) && after(MOVSXD, s, p)) {
          MOVSXD.lastIndex = p;
          const x = /** @type {RegExpExecArray} */ (MOVSXD.exec(s)), comma = s.indexOf(',', p);
          if (/^[ \t]{2}/.test(s.slice(p, p + 2))) edits.push([p, p + 1, 'd']);
          else edits.push([p, p, 'd'], ...(x[1] ? [/** @type {[number, number, string]} */ ([comma + 1, comma + 2, ''])] : []));
        }
        while (s[p] === ' ' || s[p] === '\t') p++;
        const branch = BRANCH.test(m[1]) || /^jmp$/i.test(m[1]);
        if (branch && /^SHORT[ \t]/.test(s.slice(p, p + 6))) { blank(p, p + 5); p += 5; }
        const double = branch && after(DOUBLE_BRACKET, s, p) > 0;
        const before = edits.length;
        const stop = s[p] === '=' ? -1 : operands(s, p, m[1]); // (not an assignment, "x = 8")
        if (double && stop >= 0) {
          let last = stop;
          while (/\s/.test(s[last - 1])) last--;
          if (s.slice(last - 2, last) === ']]') { edits.splice(before, 0, [p, p + 1, ' ']); edits.push([last - 1, last, ' ']); }
        }
      }
    }
    lines[i] = edited(s);
  }
  let out = lines.join('\n');
  if (out.includes('.L')) out = constants(out, symbol);
  return { text: out, names: names.size ? names : null };
}

// The compiler's constants that the text uses and does not define, as symbols without the .L.
const CONSTANT = /^\.L(?:C\d+|CPI\d+_\d+|JTI\d+_\d+|\.str(?:\.\d+)*|_2__STRING\.\d+|_2il0floatpacket\.\d+|__const\.[\w.$]+|switch\.table\.[\w.$]+)$/;
function constants(text, symbol) {
  const used = new Set(), defined = new Set();
  for (const l of text.split('\n')) {
    if (!l.includes('.L')) continue;
    const directive = /^[ \t]*\.(?:set|equ|equiv|comm|lcomm|local)\b/.test(l);
    for (const m of l.matchAll(/[\w.$]+/g)) {
      if (!CONSTANT.test(m[0])) continue;
      const at = m.index + m[0].length;
      if (directive || /^[ \t]*[:=]/.test(l.slice(at, at + 8))) defined.add(m[0]);
      else used.add(m[0]);
    }
  }
  for (const n of defined) used.delete(n);
  return used.size ? text.replace(/[\w.$]+/g, (w) => (used.has(w) ? symbol(w) : w)) : text;
}

// A message of the assembler about plainNames' text, with the names of the pasted text.
/** @param {string} message @param {Map<string, string> | null} names @returns {string} */
export function originalNames(message, names) {
  return names ? String(message).replace(/\.?\w+/g, (w) => names.get(w) ?? (w[0] === '.' ? `.${names.get(w.slice(1)) ?? w.slice(1)}` : w)) : message;
}
