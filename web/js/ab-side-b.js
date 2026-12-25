// Side B of A–B mode: its editor under A's, with a row of its own (input format, syntax, cpu, elements per iteration), its
// messages, and the machine code of what is in it. Its part of the page's state: bMode, bSyntax, bArch, bText.

import { h, messageList } from './render.js';
import { attachHighlight } from './asm-hl.js'; // B's code box in color
import { GROUP_LABEL } from './archs.js';
import { parseHexInput } from './hex-input.js';
import { MAX_CODE_BYTES, tooMuchCode } from './assembler.js';
import { analyzedLines } from './branch-label.js';

// what can be pasted, one line per mode (a Compiler Explorer link in either: godbolt-ui.js)
const PLACEHOLDERS = {
  hex: 'hex bytes · objdump -d · Compiler Explorer link',
  asm: 'assembly · gcc/clang -S · objdump -d · Compiler Explorer link',
};

/** B's elements, not in the page yet: {root, asm, hex, syntax, syntaxWrap, arch, code, messages}. workLabel: its count's field */
function buildSideB(workLabel) {
  const asm = h('input', { type: 'radio', name: 'b-mode', value: 'asm', id: 'b-mode-asm' });
  const hex = h('input', { type: 'radio', name: 'b-mode', value: 'hex', id: 'b-mode-hex' });
  const syntax = h('select', { id: 'b-syntax', title: 'assembly syntax of B' }, h('option', { value: 'intel', text: 'Intel' }), h('option', { value: 'att', text: 'AT&T' }));
  const syntaxWrap = h('label', { class: 'inline' }, h('span', { class: 'vh', text: 'syntax' }), syntax);
  const arch = h('select', { id: 'b-arch', title: 'the cpu of B' });
  const code = h('textarea', { id: 'code-b', rows: 9, spellcheck: 'false', autocomplete: 'off', autocapitalize: 'off', autocorrect: 'off', wrap: 'off', 'aria-describedby': 'b-messages' });
  const messages = h('div', { id: 'b-messages', class: 'messages', 'aria-live': 'polite' });
  const root = h('div', { class: 'ab-b ab-only', role: 'group', 'aria-labelledby': 'ab-b-tag' },
    h('div', { class: 'ab-head ab-b-head' },
      h('span', { class: 'ab-tag', id: 'ab-b-tag', text: 'B' }),
      h('div', { class: 'choice', role: 'radiogroup', 'aria-label': 'input format of B' }, h('label', null, asm, 'asm'), h('label', null, hex, 'hex')),
      syntaxWrap,
      h('label', { class: 'inline' }, 'cpu', arch),
      workLabel),
    code, messages);
  return { root, asm, hex, syntax, syntaxWrap, arch, code, messages };
}

/** B's menu of CPUs: the page's menu (archs.js: one group, by release date) after "as A". api: the page's (ab.js) */
function createCpuMenu(api, select) {
  const { state } = api;
  let count = -1; // the CPUs in the menu now
  const known = (k) => !!k && api.archItems().has(k);
  return {
    known,
    paint() {
      const items = api.archItems();
      if (items.size !== count) {
        count = items.size;
        const same = h('option', { value: '' });
        const group = h('optgroup', { label: GROUP_LABEL }, [...items.values()].map((it) => h('option', { value: it.key, text: it.title })));
        select.replaceChildren(same, ...(items.size ? [group] : []));
      }
      select.options[0].textContent = `as A (${state.arch})`;
      select.disabled = items.size === 0;
      select.value = known(state.bArch) ? state.bArch : '';
    },
  };
}

/** The messages under B's box. They are replaced only when there are new ones (no flicker while live mode re-runs). */
function createMessages(box, code, colors) {
  function selectLine(line) {
    const lines = code.value.split('\n');
    if (line < 1 || line > lines.length) return;
    const start = lines.slice(0, line - 1).reduce((n, l) => n + l.length + 1, 0);
    code.focus();
    code.setSelectionRange(start, start + lines[line - 1].length);
  }
  return {
    /** items: [{line, column, severity, message}] */
    show(items) {
      box.replaceChildren(...messageList(items, selectLine));
      if (items.some((d) => d.severity === 'error')) code.setAttribute('aria-invalid', 'true');
      colors.setDiagnostics(items);
    },
    clear() {
      box.replaceChildren();
      code.removeAttribute('aria-invalid');
      colors.setDiagnostics([]);
    },
  };
}

/**
 * Builds side B into `field` (the page's code field, after A).
 * api: the page's (ab.js); work: the counts (ab-work.js); paint(): every control of A–B mode from the state.
 */
export function createSideB({ api, field, work, paint: paintAll }) {
  const { state } = api;
  const el = buildSideB(work.labelB);
  field.append(el.root);
  const colors = attachHighlight(el.code, { mode: () => state.bMode, syntax: () => state.bSyntax });
  api.watchLinks?.(el.code, 'B', el.messages);
  const messages = createMessages(el.messages, el.code, colors);
  const cpus = createCpuMenu(api, el.arch);
  const buffers = { hex: '', asm: '' }; // B's text of each input mode
  let source = null; // the lines of B's analyzed assembly (its labels for the branch targets: branch-label.js)

  /** the box's text from the state (by the page: not an edit) */
  function putText() {
    if (el.code.value !== state.bText) { el.code.value = state.bText; api.bTextSet?.(); }
    buffers[state.bMode] = state.bText;
  }

  function paint() {
    el.asm.checked = state.bMode === 'asm';
    el.hex.checked = state.bMode === 'hex';
    el.syntax.value = state.bSyntax;
    el.syntaxWrap.hidden = state.bMode !== 'asm';
    putText();
    el.code.placeholder = PLACEHOLDERS[state.bMode];
    el.code.setAttribute('aria-label', `B: ${state.bMode === 'asm' ? 'assembly code' : 'machine code (hex)'}`);
    cpus.paint();
    colors.refresh();
  }

  /** other code for B, with its own count of elements per iteration (1 until given) */
  function setCode({ mode, syntax, text }, { work: count = 1 } = {}) {
    state.bMode = mode === 'asm' ? 'asm' : 'hex';
    if (syntax) state.bSyntax = syntax === 'att' ? 'att' : 'intel';
    state.bText = text;
    putText();
    state.bWork = count;
    work.settle('b');
    messages.clear();
  }

  function setMode(mode) {
    if (mode === state.bMode) return;
    const apply = (c = null) => { // c: B's code converted to `mode` by the page (switchMode), or null: B's own text for it
      buffers[state.bMode] = el.code.value;
      state.bMode = mode;
      state.bText = c ? c.text : buffers[mode];
      if (c?.syntax) state.bSyntax = c.syntax;
      if (c) work.settle('b'); // the same machine code: its count stays right
      messages.clear();
      paintAll();
      if (mode === 'asm') api.ensureAssembler();
      api.changed();
    };
    if (api.switchMode) api.switchMode(mode, buffers[mode], apply); else apply();
  }

  const fail = (message, line = null) => { messages.show([{ line, severity: 'error', message }]); return null; };
  function hexCode(text) {
    const p = parseHexInput(text);
    if (!p.ok) return fail(p.message, p.line ?? null);
    if (p.bytes.length > MAX_CODE_BYTES) return fail(tooMuchCode(p.bytes.length));
    messages.clear();
    return p.bytes;
  }
  async function assembledCode(text, current) {
    if (text.trim() === '') return fail('No code');
    const assembler = await api.ensureAssembler();
    if (!current()) return null;
    if (!assembler) return fail('No assembler: use hex');
    const r = await assembler.assemble(text, state.bSyntax);
    if (!current()) return null;
    source = r.ok ? analyzedLines(text, r) : null;
    const items = [...r.diagnostics];
    if (r.ok && r.bytes.length === 0) items.push({ severity: 'error', message: 'No machine code' });
    if (r.ok && r.bytes.length && assembler.mock) items.push({ severity: 'note', message: 'mock assembler' });
    if (items.length) messages.show(items); else messages.clear();
    return r.ok && r.bytes.length ? r.bytes : null;
  }

  el.asm.addEventListener('change', () => setMode('asm'));
  el.hex.addEventListener('change', () => setMode('hex'));
  el.syntax.addEventListener('change', () => { state.bSyntax = el.syntax.value === 'att' ? 'att' : 'intel'; api.changed(); });
  el.arch.addEventListener('change', () => {
    state.bArch = el.arch.value;
    if (cpus.known(state.bArch)) api.ensureTable(state.bArch).catch(() => {}); // reported when it runs
    api.changed({ rerun: true });
  });
  el.code.addEventListener('input', (e) => { state.bText = buffers[state.bMode] = el.code.value; work.paint(); api.changed({ now: !!api.replaced?.(e) }); });

  return {
    code: el.code, paint, setCode,
    /** the CPU B is analyzed on: its own, or A's */
    arch: () => (cpus.known(state.bArch) ? state.bArch : state.arch),
    /** true when B has a CPU of its own, other than A's */
    hasOtherCpu: () => cpus.known(state.bArch) && state.bArch !== state.arch,
    /** the bytes of B's code, or null (its messages say why; or a newer run came in: current() is false) */
    async machineCode(current) {
      const text = el.code.value;
      source = null;
      return state.bMode === 'hex' ? hexCode(text) : assembledCode(text, current);
    },
    /** the lines of the assembly analyzed last, or null */
    source: () => source,
    hasMessages: () => !!el.messages.firstChild,
    clearMessages: () => messages.clear(),
  };
}
