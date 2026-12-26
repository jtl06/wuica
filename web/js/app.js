// The page: wires the controls to the engine (the analyzer in a worker, engine-rpc.js; with ?mock=1 the mock,
// engine-mock.js), the hex parser, the assembler adapter, the URL state and the result view.

import { WasmEngine, makeRequest } from './engine.js';
import { WorkerEngine } from './engine-rpc.js';
import { parseHexInput, toHex, hexToBytes } from './hex-input.js';
import { archGroups, archTitle, DEFAULT_ARCH, ARCH_INFO, PROTOTYPE, accuracyNote } from './archs.js';
import { DEFAULT_STATE, LIMITS, encodeState, decodeState, clampInt } from './url-state.js';
import { EXAMPLES, CLASSIC_EXAMPLES, SHOWCASE_EXAMPLES, MOCK_EXAMPLES } from './examples.js';
import { fetchBytes, fetchManifest, PATHS, formatSize, whenIdle, gunzip, engineFiles, checkBytes, EngineFileError } from './loader.js';
import { WasmAssembler, isWasm, MAX_CODE_BYTES, tooMuchCode } from './assembler.js';
import { WorkerAssembler, PageAssembler } from './assembler-rpc.js'; // large sources in a worker of its own
import { renderResult, renderEmpty, renderFailure, copyText, h, row, messageList } from './render.js';
import { latestWins, summarize } from './compare.js';
import { createComparePanels } from './compare-view.js';
import { createTracePanel, createABTracePanel } from './trace.js';
import { createTraceLink } from './trace-link.js'; // the uop table <-> the trace; the wait column
import { createAB } from './ab.js';                 // A–B comparison
import { createCeImport } from './godbolt-ui.js';   // import from Compiler Explorer
import { createInsight } from './insight-view.js';
import { createPool, poolSize, tableCap } from './pool.js';  // workers for the views with many analyses
import { createConverter } from './asm-text.js';  // hex <-> asm
import { createViews } from './views.js';         // the opt-in views below the result
import { createABSlots } from './ab-slots.js';     // A–B: the issue slots of both sides
import { createCmpSlots } from './cmp-slots.js';   // the issue slots per CPU in the CPU table (bound view open)
import { withRegions } from './asm-regions.js';     // marked regions and .loc lines of pasted assembly
import { createShipped } from './asm-shipped.js';    // the examples' machine code: their results before the assembler loads
import { createCopy, setCopy } from './copy-view.js';
import { report, cpuTable, compare } from './markdown.js';          // copying a view, or the whole result, as text
import { createRegionChip, createLoopChip } from './region-chip.js';
import { replacesText, detectSyntax } from './loop-find.js';
import { cannotRun, noData } from './caveats.js';     // code a CPU cannot run
import { createKeys } from './keys.js';           // keyboard shortcuts, the ? overlay
import { createABCpus } from './ab-cpus.js';       // A–B on every checked CPU
import { branchLabels, analyzedLines, analyzedText } from './branch-label.js'; // branch targets as labels in the uop table
import { attachHighlight } from './asm-hl.js';     // the code box in colour

const $ = (id) => document.getElementById(id);
// the page's controls by their kind (index.html has them)
const input = (id) => /** @type {HTMLInputElement} */ ($(id));
const select = (id) => /** @type {HTMLSelectElement} */ ($(id));
const button = (id) => /** @type {HTMLButtonElement} */ ($(id));
const query = new URLSearchParams(location.search);
const MOCK = query.get('mock') === '1';       // ?mock=1: do not load the analyzer, use the mock (for work on the page)
const NO_SW = query.get('nosw') === '1';      // ?nosw=1: do not register the service worker
// ?pool=N: N workers for the compare panels and the cost column (0: none, they share the main analyzer's worker)
const POOL_SIZE = query.has('pool') ? Math.max(0, Math.min(16, Number.parseInt(query.get('pool'), 10) || 0)) : poolSize();
// the build of this page's own HTML and code (build.sh stamps it into index.html; '' when not built): what the page is,
// whichever worker answers its later requests (manifest.json among them)
const PAGE_BUILD = /^[0-9a-f]{12}$/.test(document.querySelector('meta[name="wuica-build"]')?.getAttribute('content') ?? '')
  ? document.querySelector('meta[name="wuica-build"]').getAttribute('content') : '';
const VERSION = '0.4.0';                  // the page's version (footer); bump it with packages/wuica and server (tests-js/web_version.mjs)

const el = {
  notice: $('notice'), code: /** @type {HTMLTextAreaElement} */ ($('code')), codeHint: $('code-hint'), messages: $('input-messages'),
  modeAsm: input('mode-asm'), modeHex: input('mode-hex'), syntax: select('syntax'), syntaxWrap: $('syntax-wrap'),
  examples: select('examples'), cpus: $('cpus'), cpuGrid: $('cpu-grid'), cpuAll: button('cpu-all'), cpuClear: button('cpu-clear'), traceSlot: $('trace-slot'),
  advanced: /** @type {HTMLDetailsElement} */ ($('advanced')), advancedSummary: $('advanced-summary'),
  align: input('opt-align'), sfe: input('opt-sfe'), nmi: input('opt-nmi'), nma: input('opt-nma'), iter: input('opt-iter'), cycles: input('opt-cycles'),
  reset: button('opt-reset'), run: button('run'), copy: button('copy-link'), live: input('live'),
  status: $('status'), statusWrap: $('status-wrap'), statusBar: $('status-bar'),
  results: $('results'), body: $('result-body'), buildId: $('build-id'), updateNote: $('update-note'), reload: $('reload'),
  toolbar: document.querySelector('#input .toolbar'),
};

// (state: below; read when the layer draws)
const codeColors = attachHighlight(el.code, { mode: () => state.mode, syntax: () => state.syntax });

const HINTS = { hex: 'hex or objdump -d', asm: '' };
// what can be pasted, one line per mode (a Compiler Explorer link in either: godbolt-ui.js)
const PLACEHOLDERS = {
  hex: 'hex bytes · objdump -d · Compiler Explorer link',
  asm: 'assembly · gcc/clang -S · objdump -d · Compiler Explorer link',
};

// ---- state ---------------------------------------------------------------------------------------------------

/** @type {import('./url-state.js').PageState} */
const state = { ...DEFAULT_STATE };
const buffers = { hex: '', asm: '' }; // the text of each input mode; the text area shows buffers[state.mode]
const ui = { hideEmpty: true, reportOpen: false, listingOpen: { asm: null, hex: null } }; // listing: per input mode; null: closed

let manifest = { version: 'dev', files: {}, tables: [], assembler: null };
// this build's engine files by plain name -> {path, size, sha256} (loader.js engineFiles): only from its own manifest
/** @type {((name: string) => ({path: string, size: number, sha256: string | null} | null)) | null} */
let engineFile = null;
let engineGone = null; // the EngineFileError once this build's files are gone from the site: final for this page
let startFailed = false; // the page could not start (the update path may still reload it)
let uarch = null;
let archItems = new Map(); // key -> {key, title, table, chip, experimental}
let checked = [];          // the checked CPUs, in menu order; state.arch (the focused one, with the details) is one of them
let engine = null;
let wasmModule = null;  // the compiled analyzer, shared by every worker
let uarchBytes = null;
let pool = null;        // the worker pool (pool.js): made when a view with many analyses first needs it
let ready = false;
let warmedUp = false; // the analyzer's worker ran its warm-up block (once, after the first result: engine-rpc.js)
let runSeq = 0;
let busy = false;
let lastView = null;
let lastRunKey = '';
let lastFragment = null;
const tables = new Map(); // table name -> promise of "loaded into the engine"
const tableData = new Map(); // table name -> promise of its bytes (the main engine and the pool's workers share them)
let assemblerPromise = null;
let assemblerLoaded = false; // the assembler is there (or known missing): no more answers from the examples' machine code
let assemblerMissing = false; // true: this build has no assembler (final); a failed load of an existing one is not
let assemblerError = '';
let assembling = null;  // AbortController of the assembly of the current run: a newer run or an edit stops it
let prefetchStarted = false;
let inflight = { id: 0, key: '' }; // the analysis that is running (busy)
let cancelledKey = '';              // the input of a run the user cancelled: live mode does not start it again
let touched = false;                // the input was changed before the analyzer was ready

// Live mode: analyze while typing (LIVE_DELAY after the last change; at once after an option change). At most
// one live run at a time; requests that come in meanwhile give one more run, with the latest input.
const LIVE_KEY = 'wuica-live';
const LIVE_DELAY = 200;
const LONG_RUN_MS = 1000; // a running analysis older than this is stopped by new input instead of waited for
let liveOn = true;
try { liveOn = localStorage.getItem(LIVE_KEY) !== 'off'; } catch { /* storage unavailable: on */ }
const liveRunner = latestWins(() => run({ auto: true }));

// The compare views (compare-view.js): the table of the checked CPUs (several checked) and the alignment sweep. They
// get every successful result of single mode; in A–B mode they are hidden (ab.css), keep their state, and wait for
// the next single-mode result.
const cmpSlots = createCmpSlots({ engine: () => engine, pool: () => getPool(), enabled: () => state.bound });
const panels = createComparePanels({
  decorateCpus: (table, input) => cmpSlots.decorate(table, input),
  els: {
    cpus: $('cmp-cpus'), cpusInfo: $('cmp-cpus-info'), cpusBody: $('cmp-cpus-body'),
    sweep: $('cmp-sweep'), sweepInfo: $('cmp-sweep-info'), sweepBody: $('cmp-sweep-body'),
  },
  engine: () => engine,
  pool: () => getPool(),
  checked: () => checked.map((k) => archItems.get(k)).filter(Boolean),
  multi: () => checked.length > 1 && !state.ab,
  tableLoaded: (key) => !!engine?.hasArch(archItems.get(key)?.table),
  ensureTable: (key) => ensureTable(key),
  onArch: (key) => focusArch(key),
  onAlign: (offset) => { alignBy = 'manual'; setAlign(offset); }, // (a click of the sweep: the user's offset)
  work: () => (state.ab ? 1 : state.aWork),
  onToggle: () => {
    const o = panels.open();
    if (o.sweep === state.cmpSweep) return;
    state.cmpSweep = o.sweep;
    syncUrl(true);
  },
  wantResult: () => { if (ready && !lastView && !ab?.active() && el.code.value.trim() !== '') run(); },
});
// A–B: A and B on every checked CPU (a table above the comparison, several CPUs checked)
const abCpus = createABCpus({
  engine: () => engine,
  pool: () => getPool(),
  checked: () => checked.map((k) => archItems.get(k)).filter(Boolean),
  tableLoaded: (key) => !!engine?.hasArch(archItems.get(key)?.table),
  ensureTable: (key) => ensureTable(key),
  // a row: both sides on that CPU (B's own cpu, if it had one, back to "as A")
  onArch: (key) => {
    const own = !!state.bArch;
    if (own) { state.bArch = ''; ab?.paint(); }
    if (own && key === state.arch) changed({ rerun: true }); else focusArch(key);
  },
});
// A–B: the side the page's views (bound, try, bytes, deps, mca, sweep, source) show; picked in the tab row (workspace.js)
let abSide = state.abSide === 'b' ? 'b' : 'a'; // (state.abSide: in the URL)
// The critical chain and the cost column on the result (insight-view.js).
const insight = createInsight({
  engine: () => engine,
  pool: () => getPool(),
  details: () => views?.details ?? null, // (shared with the bound view: one more analysis per result at most)
  config: (arch) => uarch?.configs?.[arch] ?? null,
  work: () => state.aWork,
  onToggle: () => { const o = insight.open(); state.cost = o.cost; state.costNop = o.cost && o.nop; syncUrl(true); },
});
let pastedSource = null; // the .loc lines of pasted assembly (asm-regions.js), bound to its bytes
const regionChip = createRegionChip(el.messages, (line) => selectLine(line));
// what of pasted assembly is analyzed (loop-find.js): the loop chip sets state.loop
// (in A's row of controls, after the options: the editor keeps its height)
// (single: else next to the single / A–B switch; at last under the editor, as before)
const loopChip = createLoopChip(el.advanced, (v) => { if (state.loop === v) return; state.loop = v; ab?.markWork('a'); changed({ rerun: true }); }, 'loop-chip',
  () => [...(document.body.classList.contains('ab-on') ? [] : [document.querySelector('.ab-switch')].filter(Boolean)), el.messages]);
// Where the alignment offset came from: 'auto' (the analyzed code's address, objdump input: set again for each pick, and
// back to the default for a text without addresses), 'manual' (by hand, a link, an import: kept until the text is
// replaced), or null (the default).
let alignBy = null;
// Side B of A–B: its own pick (state.bLoop, in the link) and its loop chip (made with the A–B view)
let bLoopChip = null;
// what each side's assembly analyzed last ("loop .LBB0_8", "body", null: all of it): A–B says when A and B analyze
// other loops of the same text (ab.js)
const picks = { a: null, b: null };
// (a text that replaces the box's text: loop-find.js, replacesText)
let textA = '', textB = '';
let syntaxChosen = false; // the user picked the syntax (not the page from a pasted text)
function newTextA() { state.loop = 'auto'; if (alignBy === 'manual') alignBy = null; textA = el.code.value; }
function newTextB() { state.bLoop = 'auto'; textB = /** @type {HTMLTextAreaElement | null} */ (document.getElementById('code-b'))?.value ?? ''; }
const views = createViews({ engine: () => engine, pool: () => getPool(), setAlign: (o) => { alignBy = 'manual'; setAlign(o); },
  work: (v) => (v?.side === 'b' ? state.bWork : state.aWork), // elements per iteration of the shown result (its side in A–B)
  assemble: async (text) => { const a = await ensureAssembler(); return a ? a.assemble(text, 'intel') : null; }, cpus: () => checked, onToggle: (open) => { Object.assign(state, open); syncUrl(true); if ('bound' in open) cmpSlots.decorate(); }, getSel: () => state.sel, getSource: () => (ceSource && (!pastedSource || ceSource.hex === lastView?.hex) ? ceSource : pastedSource),
  // llvm-mca (mca.js): its module only if the build has it, downloaded on first use; the bytes as Intel assembly
  mca: {
    available: () => !!manifest.mca && !MOCK,
    module: () => (mcaModule ??= download('llvm-mca', PATHS.mca).then((b) => WebAssembly.compile(b)).catch((e) => { mcaModule = null; throw e; })),
    toAsm: (hex) => converter.fromBytes(hexToBytes(hex)),
    spawn: () => new Worker(new URL('./mca-worker.js', import.meta.url)),
  } });
let mcaModule = null;
// The trace (trace.js), below both panes; linked to the uop table (trace-link.js). Its open state and the selected row
// are in the URL.
const traceOpened = (open) => { if (state.trace === open) return; state.trace = open; syncUrl(true); };
// the trace's model made in the analyzer's worker (engine-rpc.js), or null on the page's own thread (trace.js does it)
const traceModel = (request, opts) => (engine?.traceModel ? engine.traceModel(request, opts) : Promise.resolve(null));
const tracePanel = createTracePanel({
  analyze: (request) => engine.analyze(request), config: (v) => uarch?.configs?.[v.archKey], traceModel,
  onToggle: traceOpened,
  onHoverGroup: (g) => traceLink.fromTraceHover(g),
  onPickGroup: (g) => traceLink.fromTracePick(g),
  onTrace: () => traceLink.refresh(),
});
const traceLink = createTraceLink({
  panel: tracePanel,
  getSel: () => state.sel,
  setSel: (row) => { if (state.sel === row) return; state.sel = row; syncUrl(true); },
  onWaits: (on) => { state.waits = on; syncUrl(true); },
});
// A–B: the traces of both sides on one time axis
const abTracePanel = createABTracePanel({ analyze: (request) => engine.analyze(request), config: (side) => uarch?.configs?.[side.archKey], traceModel, onToggle: traceOpened });
let ab = null; // the A–B comparison (ab.js); in A–B mode lastView is {ab: view} (the A–B traces, no compare panels)
let ce = null; // the Compiler Explorer import (godbolt-ui.js)

// ---- status line and progress ----------------------------------------------------------------------------------

const downloads = new Map(); // label -> {got, total}
let idleStatus = 'starting…';
let idleError = false; // the idle text is an error: shown (an idle status line is hidden otherwise)
let flashTimer = 0;

function paintStatus() {
  if (flashTimer) return;
  el.statusWrap.classList.remove('error', 'idle');
  if (downloads.size) {
    let got = 0, total = 0;
    for (const d of downloads.values()) { got += d.got; total += Math.max(d.total, d.got); }
    const names = [...downloads.keys()].join(', ');
    el.status.textContent = `loading ${names} · ${formatSize(got)}${total > got ? ' / ' + formatSize(total) : ''}`;
    el.statusBar.style.width = total ? `${Math.min(100, (100 * got) / total).toFixed(1)}%` : '0';
  } else {
    el.status.textContent = idleStatus;
    el.status.title = idleStatus;
    el.statusBar.style.width = '0';
    el.statusWrap.classList.add(idleError ? 'error' : 'idle'); // (hidden while idle: the result says the same)
  }
}
// (once this build's files are gone, the line keeps saying so)
function setIdle(text, { error = false } = {}) { if (engineGone && !error) return; idleStatus = text; idleError = error; paintStatus(); }
// Copying as text (copy-view.js): the tab row's control and the key c copy the shown tab; "copy all" the whole result
createCopy({ copyText, flash: (t, o) => flash(t, o), current: () => /** @type {HTMLElement | null} */ (document.querySelector('#result-body .view-tab[aria-selected="true"]'))?.dataset.tab ?? null,
  stale: () => !!lastView && (runKey() !== lastRunKey || !!inputErrorNote) });

// key: the input a result's text is for (runKey): it goes as soon as the input differs (changed), so the line (and its
// aria-live region) never tells the result of code that is no longer there
let flashKey = null;
function flash(text, { error = false, ms = 2500, key = null } = {}) {
  clearTimeout(flashTimer);
  flashKey = key;
  el.statusWrap.classList.remove('idle');
  el.status.textContent = text;
  el.status.title = text; // (the line is cut with … when long: style.css)
  el.statusWrap.classList.toggle('error', error);
  flashTimer = setTimeout(() => { flashTimer = 0; flashKey = null; paintStatus(); }, ms);
}
function endStaleFlash() {
  if (!flashTimer || flashKey === null || flashKey === runKey()) return;
  clearTimeout(flashTimer);
  flashTimer = 0; flashKey = null;
  paintStatus();
}
async function download(label, path, size = manifest.files[path] ?? 0) {
  const d = { got: 0, total: size };
  downloads.set(label, d);
  paintStatus();
  try {
    return await fetchBytes(path, { size, onProgress: (got) => { d.got = got; paintStatus(); } });
  } finally {
    downloads.delete(label);
    paintStatus();
  }
}

// An engine file of this build (name: its plain name, PATHS), checked: its path from this build's manifest, its size and
// sha256 as the manifest has them. A file the site no longer has (404: a later deploy or a rollback) or one that is not
// this build's is an EngineFileError, never used; a network failure (offline) is an ordinary error, tried again on the
// next use.
async function downloadEngine(label, name) {
  if (engineGone) throw engineGone;
  const file = engineFile?.(name);
  if (!file) throw engineFailed(new EngineFileError('foreign', label));
  let bytes;
  try {
    bytes = await download(label, file.path, file.size);
  } catch (e) {
    if (e?.status === 404 || e?.status === 410) throw engineFailed(new EngineFileError('gone', label));
    throw e;
  }
  if (!(await checkBytes(bytes, file))) {
    forgetCached(file.path); // (the service worker would answer it again)
    throw engineFailed(new EngineFileError('mismatch', label));
  }
  return bytes;
}
// A file of this build is gone, or the manifest is another build's: the page is out of date, for good. It says so in
// the status line (the result area: whoever asked for the file) and checks for the new version once, which then
// reloads the page when that loses nothing (updated()). A file that is not this build's: said, not final.
function engineFailed(e) {
  if (e.kind === 'mismatch') { flash(e.message, { error: true, ms: 8000 }); return e; }
  if (engineGone) return e;
  engineGone = e;
  setIdle('out of date: reload for the current version', { error: true });
  // the new deploy's worker takes the page over (controllerchange -> updated()); without a worker, updated() asks the site
  if (swUsable() && navigator.serviceWorker.controller) navigator.serviceWorker.getRegistration().then((r) => r?.update()).catch(() => {}).finally(() => updated());
  else updated();
  return e;
}
async function forgetCached(path) {
  try {
    const url = new URL(path, location.href).href;
    for (const name of await caches.keys()) if (name.startsWith('wuica-')) await (await caches.open(name)).delete(url);
  } catch { /* no Cache Storage */ }
}

// ---- controls <-> state ---------------------------------------------------------------------------------------

function options() {
  return {
    alignmentOffset: state.alignmentOffset, initPolicy: state.initPolicy, simpleFrontEnd: state.simpleFrontEnd,
    noMicroFusion: state.noMicroFusion, noMacroFusion: state.noMacroFusion,
    minIterations: state.minIterations, minCycles: state.minCycles,
  };
}

function writeControls() {
  el.modeAsm.checked = state.mode === 'asm';
  el.modeHex.checked = state.mode === 'hex';
  el.syntax.value = state.syntax;
  el.syntaxWrap.hidden = state.mode !== 'asm';
  el.code.value = buffers[state.mode];
  textA = el.code.value; // (the text before the next edit: a format switch is not other code)
  el.code.placeholder = PLACEHOLDERS[state.mode];
  el.code.setAttribute('aria-label', state.mode === 'asm' ? 'Assembly code' : 'Machine code (hex)');
  el.codeHint.textContent = HINTS[state.mode];
  el.codeHint.hidden = !HINTS[state.mode];
  codeColors.refresh();
  paintCpus();
  el.align.value = String(state.alignmentOffset);
  for (const r of initRadios()) r.checked = r.value === state.initPolicy;
  el.sfe.checked = state.simpleFrontEnd;
  el.nmi.checked = state.noMicroFusion;
  el.nma.checked = state.noMacroFusion;
  el.iter.value = String(state.minIterations);
  el.cycles.value = String(state.minCycles);
  panels.setOpen({ sweep: state.cmpSweep });
  insight.setOpen({ cost: state.cost, nop: state.costNop });
  tracePanel.setOpen(state.trace);
  abTracePanel.setOpen(state.trace);
  traceLink.setOpen({ waits: state.waits });
  views.setOpen(state);
  paintDerived();
  ab?.paint();
}

function paintDerived() {
  const changed = ['alignmentOffset', 'initPolicy', 'simpleFrontEnd', 'noMicroFusion', 'noMacroFusion', 'minIterations', 'minCycles']
    .filter((k) => state[k] !== DEFAULT_STATE[k]).length;
  el.advancedSummary.textContent = changed ? ` · ${changed} changed` : '';
  el.advancedSummary.parentElement.title = changed ? `analysis options: ${changed} changed` : 'analysis options';
  paintCpus();
  el.run.disabled = !ready || (state.mode === 'asm' && assemblerMissing);
  paintStale();
}

// The input of a run. input: the parts a run captured at its start ({mode, syntax, text, arch, ab}); the loop and the
// options are always the current ones (the assembly can set the loop back to auto and the alignment offset).
function runInput() {
  return { mode: state.mode, syntax: state.syntax, text: el.code.value, arch: state.arch, ab: `${ab?.key() ?? ''}|${state.ab ? state.bLoop : ''}` };
}
function runKey(input = runInput()) {
  return JSON.stringify([input.mode, input.mode === 'asm' ? input.syntax : '', input.text, input.mode === 'asm' ? state.loop : '', input.arch, options(), input.ab]);
}
// The input does not assemble (or parse): the result shown is for an older input. Dimmed (paintStale), and said.
let inputErrorNote = null;
function inputError(on) {
  on = on && !!lastView;
  if (!on) { inputErrorNote?.remove(); inputErrorNote = null; return; }
  el.body.classList.add('stale-now'); // (an error is not typing: dimmed at once)
  if (!inputErrorNote?.isConnected) {
    inputErrorNote = h('p', { class: 'input-stale', id: 'input-stale', role: 'status', text: 'stale: the input has an error' });
    el.body.before(inputErrorNote);
  }
  paintStale();
}
// drawn: an A–B result was just drawn; if its input changed while it ran (e.g. B edited while A and B ran), it dims at
// once (style.css: otherwise only after a pause in typing, as single mode's result does)
function paintStale({ drawn = false } = {}) {
  const stale = !!lastView && runKey() !== lastRunKey;
  el.body.classList.toggle('stale', stale);
  if (drawn || !stale) el.body.classList.toggle('stale-now', stale);
  const shownResponse = lastView?.ab ? abView()?.response : lastView?.response;
  panels.setStale(stale || !(shownResponse && !('error' in shownResponse)));
}

function collectState() {
  return { ...state, cpus: cpusField(), text: el.code.value };
}

let syncTimer = 0;
function syncUrl(now = false) {
  clearTimeout(syncTimer);
  const go = () => {
    const frag = encodeState(collectState());
    lastFragment = frag;
    try {
      history.replaceState(null, '', location.pathname + location.search + (frag ? '#' + frag : ''));
    } catch { /* some browsers limit the rate or the length; the link button still works */ }
  };
  if (now) go(); else syncTimer = setTimeout(go, 400);
}

// now: the code was replaced (pasted, imported, an example, swapped): an out-of-date result dims at once, not after a
// pause in typing (in A–B mode a new A next to an old B would otherwise look current for a moment)
function changed({ rerun = false, now = false } = {}) {
  keepFocusChecked();
  paintDerived();
  endStaleFlash();
  if (now && el.body.classList.contains('stale')) el.body.classList.add('stale-now');
  syncUrl();
  if (!ready) touched = true;
  if (liveOn && ready) liveSchedule(rerun ? 0 : LIVE_DELAY);
  else if (rerun && lastView && ready) scheduleRun();
}
function liveSchedule(ms) {
  // an assembly is out of date now: stop it (a large one takes seconds; a small one is done before the next edit)
  if (assembling) stopAssembly();
  // an analysis that takes long is out of date now: stop it rather than wait for it
  else if (busy && engine?.capabilities.cancel && performance.now() - busySince > LONG_RUN_MS) { runSeq++; engine.cancel(); setBusy(false); }
  liveRunner.schedule(ms);
}
function setLive(on) {
  liveOn = on;
  el.live.checked = on;
  el.results.classList.toggle('live', on); // style.css: the result dims later while typing
  try { localStorage.setItem(LIVE_KEY, on ? 'on' : 'off'); } catch { /* not remembered */ }
  if (on && ready && el.code.value.trim() !== '') liveRunner.schedule(0); else liveRunner.cancel();
}
// ---- the checked CPUs ---------------------------------------------------------------------------------------------
// Several can be checked (a table compares them); one of them, state.arch, is focused: it has the detailed result, the
// sweep, the trace and side A of an A–B comparison. A CPU that is checked (one click) becomes the focused one; a row of
// the table moves the focus too. Unchecking the focused CPU moves the focus to the checked CPU that was focused most
// recently (or the first checked one). "All" and "clear" keep the focus. At least one CPU stays checked.

const inMenuOrder = (keys) => [...archItems.keys()].filter((k) => keys.includes(k));
// the CPUs that were focused, most recent first (recorded where the boxes are painted: every change of state.arch
// passes there, also those made elsewhere, e.g. the A–B swap or a link)
let focusHistory = [];
function noteFocus() {
  if (focusHistory[0] === state.arch) return;
  focusHistory = [state.arch, ...focusHistory.filter((k) => k !== state.arch)].slice(0, 64);
}
// the checked CPUs for the URL: '' (only the focused one), 'all', or a list
function cpusField() {
  if (!archItems.size) return state.cpus; // not read yet: as the link had it
  if (checked.length <= 1 && (checked[0] ?? state.arch) === state.arch) return '';
  if (checked.length === archItems.size) return 'all';
  return checked.join(',');
}
// the checked CPUs from state.cpus (a link) once the menu is known; unknown keys are dropped
function readCpus() {
  if (!archItems.size) return;
  if (!archItems.has(state.arch)) state.arch = archItems.has(DEFAULT_ARCH) ? DEFAULT_ARCH : archItems.keys().next().value;
  const want = state.cpus === 'all' ? [...archItems.keys()] : String(state.cpus || '').split(',');
  checked = inMenuOrder([...want, state.arch]);
  state.cpus = cpusField();
}
function setChecked(keys) {
  checked = inMenuOrder(keys);
  state.cpus = cpusField();
  paintCpus();
  panels.refreshCpus();
  if (lastView?.ab) updateABCpus(lastView.ab, { auto: true });
  views.refreshCpus(); // the try tab's best number of accumulators per checked CPU
}
// the focused CPU changed elsewhere (A–B swap, an example of the mock): it is checked too
function keepFocusChecked() {
  if (!archItems.size || checked.includes(state.arch) || !archItems.has(state.arch)) return;
  setChecked(checked.length <= 1 ? [state.arch] : [...checked, state.arch]);
}
// focus a CPU (a row of the table, an example); an unchecked one is checked (instead of the only one checked)
function focusArch(key, { rerun = true } = {}) {
  if (!archItems.has(key)) return;
  if (!checked.includes(key)) setChecked(checked.length <= 1 ? [key] : [...checked, key]);
  if (key === state.arch) return;
  state.arch = key;
  ab?.paint();
  ensureTable(key).catch(tableFailed);
  changed({ rerun });
}
const cpuBoxes = () => [.../** @type {NodeListOf<HTMLInputElement>} */ (el.cpuGrid.querySelectorAll('input[type=checkbox]'))];
const initRadios = () => /** @type {NodeListOf<HTMLInputElement>} */ (document.querySelectorAll('input[name="init"]'));
function paintCpus() {
  if (archItems.has(state.arch)) noteFocus();
  for (const b of cpuBoxes()) {
    b.checked = checked.includes(b.value);
    const focus = b.value === state.arch;
    b.parentElement.classList.toggle('focus', focus);
    if (focus) b.setAttribute('aria-describedby', 'l-cpus-focus'); else b.removeAttribute('aria-describedby');
  }
  el.cpus.classList.toggle('multi', checked.length > 1 || state.ab);
  el.cpus.dataset.focus = state.arch;
  el.cpus.dataset.checked = checked.join(',');
  el.cpuClear.disabled = checked.length <= 1;
  el.cpuAll.disabled = archItems.size > 0 && checked.length === archItems.size;
}
// the boxes changed (one click, or a test that sets several and sends one change event)
function cpusChanged(e) {
  const now = cpuBoxes().filter((b) => b.checked).map((b) => b.value);
  if (!now.length) { if (e?.target) e.target.checked = true; return; } // the last one stays checked
  const added = now.filter((k) => !checked.includes(k));
  // one CPU checked (a click): it gets the focus; the focused one unchecked: the most recently focused of the rest.
  // (Several at once, which only a script does: the focus stays if it can.)
  const focus = added.length === 1 ? added[0] : now.includes(state.arch) ? state.arch : focusHistory.find((k) => now.includes(k)) ?? now[0];
  setChecked(now);
  if (focus !== state.arch) {
    state.arch = focus;
    ab?.paint(); // side A's caption, B's "same as A"
    ensureTable(focus).catch(tableFailed);
    changed({ rerun: true });
  } else {
    paintDerived();
    syncUrl(true);
  }
}
// The model settings next to the headline while they are not at their default (render.js settingButtons), each with a click
// that sets it back: the alignment offset (a sweep's click, the field, a link; back to the offset of the code's addresses,
// if it has them, and none for that offset itself), and the options that are on (as unticking their box)
function settingTags() {
  const out = [];
  if (state.alignmentOffset !== DEFAULT_STATE.alignmentOffset && alignBy !== 'auto') {
    const at = state.alignmentOffset;
    out.push({ id: 'alignmentOffset', text: `offset ${at}`, title: `the code at alignment offset ${at} (not 0)`, label: `alignment offset ${at}: set back to 0`,
      reset: () => { alignBy = null; setAlign(DEFAULT_STATE.alignmentOffset); } });
  }
  for (const [id, box, text, title] of /** @type {[string, HTMLInputElement, string, string][]} */ ([
    ['simpleFrontEnd', el.sfe, 'simple front end', 'a front end limited only by the issue width (not the detailed one)'],
    ['noMicroFusion', el.nmi, 'no micro-fusion', 'load and operation not fused (not as the CPU does)'],
    ['noMacroFusion', el.nma, 'no macro-fusion', 'compare and branch not fused (not as the CPU does)']])) {
    if (state[id]) out.push({ id, text, title, label: `${text}: turn off`, reset: () => { if (box.checked) box.click(); } });
  }
  return out;
}
function setAlign(offset) {
  const v = clampInt(offset, LIMITS.alignmentOffset, DEFAULT_STATE.alignmentOffset);
  if (v === state.alignmentOffset) return;
  state.alignmentOffset = v;
  el.align.value = String(v);
  changed({ rerun: true });
}
let rerunTimer = 0;
function scheduleRun() {
  clearTimeout(rerunTimer);
  rerunTimer = setTimeout(run, 120);
}

// ---- messages next to the input ---------------------------------------------------------------------------------

function clearMessages() {
  regionChip.sync(state.mode === 'asm' ? el.code.value : null); // kept only for the text it was shown for
  loopChip.sync(state.mode === 'asm' ? el.code.value : null);
  el.messages.replaceChildren();
  delete el.messages.dataset.key;
  el.code.removeAttribute('aria-invalid');
  codeColors.setDiagnostics([]);
}

function selectLine(line) {
  const text = el.code.value;
  let start = 0;
  for (let i = 1; i < line; i++) {
    const nl = text.indexOf('\n', start);
    if (nl < 0) return;
    start = nl + 1;
  }
  let end = text.indexOf('\n', start);
  if (end < 0) end = text.length;
  el.code.focus();
  el.code.setSelectionRange(start, end);
}

// items: [{line, column, severity, message}]; severity 'error' | 'warning' | 'note'
function showMessages(items) {
  const key = JSON.stringify(items);
  if (el.messages.dataset.key === key && el.messages.firstChild) return; // the same: keep them (and their focus)
  el.messages.replaceChildren(...messageList(items, selectLine));
  el.messages.dataset.key = key;
  if (items.some((d) => d.severity === 'error')) el.code.setAttribute('aria-invalid', 'true'); else el.code.removeAttribute('aria-invalid');
  codeColors.setDiagnostics(items);
}

function showAssemblerMissing() {
  const b = h('button', { type: 'button', class: 'plain', text: 'use hex' });
  b.addEventListener('click', () => setMode('hex'));
  const why = assemblerMissing ? 'No assembler in this build'
    : `Assembler could not be loaded (${assemblerError || 'unknown error'}); Analyze retries`;
  el.messages.replaceChildren(h('ul', null, h('li', null, `${why} · `, b)));
  delete el.messages.dataset.key;
}

// ---- input modes -------------------------------------------------------------------------------------------------

function setMode(mode, converted = null) { // converted: the code in the new format (switchMode), or null: its own text
  if (mode === state.mode) return;
  buffers[state.mode] = el.code.value;
  state.mode = mode;
  if (converted) { buffers[mode] = converted.text; if (converted.syntax) state.syntax = converted.syntax; }
  clearMessages();
  writeControls();
  regionChip.sync(state.mode === 'asm' ? el.code.value : null); // back to the marked text (asm -> hex -> asm)
  loopChip.sync(state.mode === 'asm' ? el.code.value : null);
  if (mode === 'asm') {
    ensureAssembler().then((a) => { if (!a && state.mode === 'asm') showAssemblerMissing(); paintDerived(); });
  }
  changed();
}

function ensureAssembler() {
  assemblerPromise ??= (async () => withRegions(await (async () => {
    try { return await loadAssembler(); } finally { assemblerLoaded = !!assemblerPromise || assemblerMissing; }
  })()))();
  return assemblerPromise;
}
// (the module, or null; a failure to load an existing one is not final: assemblerPromise is cleared to try again)
async function loadAssembler() {
  return await (async () => {
    if (manifest.assembler !== false) { // false: build.sh found no module, so do not even ask for it
      try {
        const bytes = await download('assembler', PATHS.assembler);
        if (isWasm(bytes)) {
          // small sources on this thread, large ones in a worker (started when the first one comes): assembler-rpc.js
          const module = await WebAssembly.compile(bytes);
          return new PageAssembler(await WasmAssembler.create(module), () => WorkerAssembler.create(module, spawnAsmWorker));
        }
        assemblerError = 'wuica_asm.wasm is not a WebAssembly module';
      } catch (e) {
        assemblerError = e?.message ?? String(e); // not there, offline, or not usable
      }
    }
    if (MOCK) {
      const { MockAssembler } = await import('./assembler-mock.js');
      return new MockAssembler();
    }
    if (manifest.assembler) { // the build has it: a failure to load it can be temporary (offline), so try again next time
      assemblerPromise = null;
      return null;
    }
    assemblerMissing = true;
    return null;
  })();
}

// The first visit does not wait for the assembler (wuica_asm.wasm, about 940 kB as served): a built-in example's text
// is answered with its machine code (asm-shipped.js; the same result as assembling it), and the assembler is fetched
// in the background once the first result is shown, or at once when the visit starts with other code in the link, or
// when an editor is first focused, edited or pasted into. Code that is not an example waits for it (the status shows
// its download).
const shipped = createShipped([...EXAMPLES, ...CLASSIC_EXAMPLES, ...SHOWCASE_EXAMPLES]);
async function shippedCode(text, syntax, loop) {
  if (assemblerLoaded || MOCK) return null;
  return shipped(text, syntax, loop);
}
function assemblerSoon() { if (!assemblerPromise && !assemblerLoaded && (state.mode === 'asm' || ab?.active())) ensureAssembler(); }

// The assembler for side B of a run: its jobs stop with the run (as side A's in machineCode()).
async function assemblerForRun() {
  const signal = assembling?.signal;
  const a = await ensureAssembler();
  if (!a) return a;
  const assemble = async (text, syntax) => {
    let r = await a.assemble(text, syntax, { signal, loop: state.bLoop });
    // a loop picked for another text: the first one again
    if (!r.ok && state.bLoop !== 'auto' && r.diagnostics.some((d) => /^loop: /.test(d.message))) { state.bLoop = 'auto'; r = await a.assemble(text, syntax, { signal, loop: state.bLoop }); }
    bLoopChip?.show(r.choosable ? r : null, text);
    picks.b = r.ok ? r.loop?.name ?? null : null;
    if (!textB) textB = text; // (B's text from a link or a swap, before any input in its box)
    return r;
  };
  return { mock: a.mock, assemble };
}

async function loadExample(ex) {
  if (ex.asm && ex.text.intel == null) { try { ex.text.intel = await ex.asm(); } catch { /* offline and not cached: hex */ } }
  settleMode({ replacing: true }); // the example replaces the code
  if (ex.hexOnly && state.mode !== 'hex') setMode('hex'); // machine code only
  if (ex.asm) { // Intel assembly only (else machine code): opens in asm mode
    if (ex.text.intel == null) { if (state.mode !== 'hex') setMode('hex'); }
    else {
      if (state.mode !== 'asm') setMode('asm');
      if (state.syntax !== 'intel') { state.syntax = 'intel'; writeControls(); }
    }
  }
  const key = state.mode === 'asm' ? state.syntax : 'hex';
  el.code.value = buffers[state.mode] = ex.text[key];
  ab?.replacedA(); // other code: its elements per iteration start again
  newTextA();
  // the mock has the reference's result for this microarchitecture
  if (engine?.capabilities.mock && archItems.has(ex.arch) && state.arch !== ex.arch) focusArch(ex.arch, { rerun: false });
  clearMessages();
  changed({ now: true });
  run();
}

const ALL_EXAMPLES = [...EXAMPLES, ...CLASSIC_EXAMPLES, ...SHOWCASE_EXAMPLES, ...MOCK_EXAMPLES];
function fillExamples() {
  const group = (label, list) => h('optgroup', { label }, list.map((e) => h('option', { value: e.id, text: e.title })));
  el.examples.replaceChildren(h('option', { value: '', text: 'examples…' }), group('basics', EXAMPLES), group('classic loops', CLASSIC_EXAMPLES),
    group('showcase', SHOWCASE_EXAMPLES), ...(engine?.capabilities.mock ? [group('mock', MOCK_EXAMPLES)] : []));
}
// the code of an example in the current input format
const exampleCode = (ex) => ({ mode: state.mode, syntax: state.syntax, text: ex.text[state.mode === 'asm' ? state.syntax : 'hex'] });

// ---- microarchitectures and their tables ---------------------------------------------------------------------------

// The CPU boxes: short keys in order of release; the full name and year in the tooltip and the accessible name;
// prototypes marked.
function fillArchs() {
  archItems = new Map();
  const cells = [];
  for (const g of archGroups(uarch)) {
    for (const it of g.items) {
      archItems.set(it.key, it);
      const info = ARCH_INFO[it.key];
      const name = info ? `${info.name}${info.year ? ` (${info.year})` : ''}` : it.key;
      const box = h('input', { type: 'checkbox', value: it.key, 'aria-label': it.title });
      cells.push(h('label', { class: 'cpu' + (it.experimental ? ' proto' : ''), title: `${name}${it.experimental ? ` · ${PROTOTYPE} model: less validated${accuracyNote(it.key) ? ` · ${accuracyNote(it.key)}` : ''}` : ''}` },
        box, it.key, it.experimental ? h('span', { class: 'proto-mark', 'aria-hidden': 'true', text: 'p' }) : null));
    }
  }
  if (archItems.size === 0) throw new Error('uarch.json has no configurations');
  el.cpuGrid.replaceChildren(...cells, h('span', { id: 'l-cpus-focus', class: 'vh', text: 'details shown' }));
  readCpus();
  paintCpus();
}

// The bytes of a table, downloaded once (they are kept: the engines load them again after a restart). The site ships
// them gzip-compressed (the service worker caches them so); decompressed here, once.
function tableBytes(name) {
  let p = tableData.get(name);
  if (!p) {
    p = downloadEngine(`${name} table`, PATHS.table(name)).then(gunzip);
    tableData.set(name, p);
    p.catch(() => tableData.delete(name)); // a later attempt may succeed (e.g. back online)
  }
  return p;
}

// (a table loaded ahead of its use that failed: said in the status line; the status line already says why an engine
// file was refused, engineFailed)
function tableFailed(e) { if (!(e instanceof EngineFileError)) flash(`table not loaded: ${e?.message ?? e}`, { error: true, ms: 6000 }); }

// Loads the table of a microarchitecture into the main engine.
function ensureTable(archKey) {
  const name = archItems.get(archKey).table;
  let p = tables.get(name);
  if (!p) {
    p = (async () => { await engine.loadArch(name, await tableBytes(name)); })();
    tables.set(name, p);
    p.catch(() => tables.delete(name));
  }
  return p;
}

const spawnWorker = () => new Worker(new URL('./engine-worker.js', import.meta.url), { type: 'module' });

// WebAssembly memory never shrinks: after a huge block (20,000 `div rcx`: 2.6 GB) the analyzer's worker would keep it
// until the page is reloaded. After a run, a worker with more than this is replaced by a new one with only the tables
// of the CPUs shown (WorkerEngine.recycle), as the API server does; once nothing else waits on it (the views below the
// result also use it). The pool does the same for its workers (pool.js).
const ENGINE_MEMORY_LIMIT = 512 * 2 ** 20;
let memoryTimer = 0;
function checkMemory(delay = 0) {
  if (!(engine instanceof WorkerEngine)) return;
  clearTimeout(memoryTimer);
  memoryTimer = setTimeout(async () => {
    let bytes = 0;
    try { bytes = await engine.memory(); } catch { return; }
    if (bytes <= ENGINE_MEMORY_LIMIT) return;
    if (busy || assembling || engine.pending > 0) { checkMemory(500); return; } // later, when nothing waits on it
    const shown = lastView?.ab ? [lastView.ab.a?.archKey, lastView.ab.b?.archKey] : [lastView?.archKey];
    const keep = [...new Set([state.arch, ...shown].map((k) => archItems.get(k)?.table).filter(Boolean))];
    engine.recycle(keep);
    for (const name of [...tables.keys()]) if (!keep.includes(name)) tables.delete(name); // loaded again when needed
    engine.memory().catch(() => {}); // the new worker starts now, not with the next run
  }, delay);
}
const spawnAsmWorker = () => new Worker(new URL('./assembler-worker.js', import.meta.url), { type: 'module' });

// The worker pool, or null: none in mock mode, with ?pool=0, or when the analyzer runs on the page's thread. Making it
// starts no worker yet; the pool starts them when jobs come in.
function getPool() {
  if (pool || !ready || POOL_SIZE === 0 || !wasmModule || !(engine instanceof WorkerEngine)) return pool;
  pool = createPool({
    size: POOL_SIZE,
    maxTables: tableCap(new Set([...archItems.values()].map((i) => i.table)).size, POOL_SIZE),
    tableOf: (arch) => archItems.get(arch)?.table ?? arch,
    tableBytes,
    async spawn() {
      const e = await WorkerEngine.create(wasmModule, spawnWorker);
      await e.loadUarch(uarchBytes);
      return e;
    },
  });
  /** @type {any} */ (window).__wuicaPool = pool; // for the tests (tests-js/web_pool_browser.mjs)
  return pool;
}

// ---- analysis ------------------------------------------------------------------------------------------------------

function nextFrame() { // lets the busy state paint before the (synchronous) analysis blocks the thread
  return new Promise((resolve) => {
    const t = setTimeout(resolve, 100); // a hidden tab gets no animation frames
    requestAnimationFrame(() => { clearTimeout(t); setTimeout(resolve, 0); });
  });
}

// The trace panel (trace.js) goes below the result, full width.
function showTrace(panel) {
  el.traceSlot.hidden = !panel;
  if (!panel) { el.traceSlot.replaceChildren(); return; }
  if (el.traceSlot.querySelector('.field')?.firstChild !== panel) el.traceSlot.replaceChildren(...row('trace', panel).childNodes);
}

function draw() {
  paintSideEmpty(false);
  ab?.offer(lastView?.ab ? null : lastView?.response, lastView?.snap?.state?.text);
  if (!lastView) { showTrace(null); setCopy('all', null); setCopy('diff', null); return; }
  if (lastView.ab) {
    ab.draw(lastView.ab);
    copyAB(lastView.ab, lastView.snap);
    abTracePanel.setOpen(state.trace);
    showTrace(abTracePanel.update(lastView.ab));
    // the page's views show one side (abSide; the other if it has no result)
    const sv = abView();
    const root = sv && ab.sideRoot(sv.side);
    if (root) views.decorate(root, sv);
    paintSideEmpty(!root);
    paintStale({ drawn: true });
    return;
  }
  tracePanel.setOpen(state.trace); // (opened or closed in A–B mode meanwhile)
  const trace = lastView.response && !lastView.response.error && Array.isArray(lastView.response.rows) ? tracePanel.update(lastView) : null;
  const onUi = (k, v) => { ui[k] = v; if (k === 'hideEmpty') draw(); };
  renderResult(el.body, { ...lastView, config: uarch?.configs?.[lastView.archKey], ui, onUi, work: state.aWork, workFlag: !!ab?.flagged?.('a') && state.aWork !== 1, settingTags: settingTags() });
  showTrace(trace);
  copySingle(lastView);
  insight.decorate(el.body, lastView);
  traceLink.decorate(el.body, lastView, { onUi });
  views.decorate(el.body, lastView);
  paintStale();
}

// p, or null as soon as signal aborts
function untilAborted(p, signal) {
  if (!signal) return p;
  if (signal.aborted) return Promise.resolve(null);
  return Promise.race([p, new Promise((resolve) => signal.addEventListener('abort', () => resolve(null), { once: true }))]);
}
async function machineCode(id) {
  const text = el.code.value;
  pastedSource = null; regionChip.show(null); loopChip.show(null); srcA = null; picks.a = null;
  if (state.mode === 'hex') {
    const p = parseHexInput(text);
    if (!p.ok) {
      showMessages([{ line: p.line ?? null, column: null, severity: 'error', message: p.message }]);
      return null;
    }
    if (p.bytes.length > MAX_CODE_BYTES) { // as for assembly: more than the analyzer can simulate in its memory
      showMessages([{ line: null, column: null, severity: 'error', message: tooMuchCode(p.bytes.length) }]);
      return null;
    }
    clearMessages();
    return p.bytes;
  }
  if (text.trim() === '') {
    showMessages([{ line: null, column: null, severity: 'error', message: 'No code' }]);
    return null;
  }
  let r = await shippedCode(text, state.syntax, state.loop);
  if (id !== runSeq) return null;
  let mock = false;
  if (!r) {
    // (the wait for the assembler's download ends with the run's assembly: an edit stops it, liveSchedule)
    const signal = assembling?.signal ?? null;
    const assembler = await untilAborted(ensureAssembler(), signal);
    if (id !== runSeq || signal?.aborted) return null;
    if (!assembler) { showAssemblerMissing(); paintDerived(); return null; }
    mock = !!assembler.mock;
    try {
      r = await assembler.assemble(text, state.syntax, { signal: assembling?.signal, loop: state.loop });
      // a loop picked for another text that has fewer loops: the first one again
      if (!r.ok && state.loop !== 'auto' && id === runSeq && r.diagnostics.some((d) => /^loop: /.test(d.message))) {
        state.loop = 'auto';
        r = await assembler.assemble(text, state.syntax, { signal: assembling?.signal, loop: state.loop });
      }
      // a few lines that do not show their syntax ("inc rax": detectSyntax), after a paste in AT&T: as Intel, if that
      // assembles (AT&T text shows its %registers). Not where the user chose the syntax.
      if (!r.ok && state.syntax === 'att' && !syntaxChosen && !state.ab && id === runSeq && text.length < 2000 && !/[%$]/.test(text)) {
        const intel = await assembler.assemble(text, 'intel', { signal: assembling?.signal, loop: state.loop });
        if (intel.ok && id === runSeq) {
          state.syntax = el.syntax.value = 'intel';
          r = { ...intel, diagnostics: [...intel.diagnostics, { line: null, column: null, severity: 'note', message: 'read as Intel syntax' }] };
        }
      }
    } catch (e) {
      if (e?.name === 'CancelledError') return null; // replaced by a newer run, an edit, or Cancel
      throw e;
    }
    if (id !== runSeq) return null;
  }
  // the alignment offset from the analyzed code's address (objdump), for each pick; none for a text without addresses
  // (not one left from the last text); an offset set by hand, in a link or by an import stays
  if (r.ok && alignBy !== 'manual') {
    const want = Number.isInteger(r.alignment) ? r.alignment : alignBy === 'auto' ? DEFAULT_STATE.alignmentOffset : null;
    if (want !== null) {
      alignBy = Number.isInteger(r.alignment) ? 'auto' : null;
      if (state.alignmentOffset !== want) { state.alignmentOffset = want; el.align.value = want; paintDerived(); }
    }
  }
  // what it assembled to is the result's objdump listing
  const items = [...r.diagnostics];
  if (r.ok && r.bytes.length === 0) items.push({ line: null, column: null, severity: 'error', message: 'No machine code' });
  if (r.ok && r.bytes.length && mock) items.push({ line: null, column: null, severity: 'note', message: 'mock assembler' });
  if (items.length) showMessages(items); else clearMessages();
  picks.a = r.ok ? r.loop?.name ?? null : null;
  if (r.ok && r.bytes.length) { regionChip.show(r.region ?? null, text); loopChip.show(r, text); pastedSource = r.source ? { ...r.source, hex: toHex(r.bytes) } : null; srcA = analyzedLines(text, r); }
  else if (r.choosable) loopChip.show(r, text); // the pick does not assemble: "whole" (or another loop) stays reachable
  return r.ok && r.bytes.length ? r.bytes : null;
}

let busySince = 0;
let busyPaint = 0;
function setBusy(on, { defer = false } = {}) {
  busy = on;
  if (on) busySince = performance.now();
  clearTimeout(busyPaint);
  if (on && defer) busyPaint = setTimeout(() => paintBusy(true), 150);
  else paintBusy(on);
}
function paintBusy(on) {
  if (on) el.results.setAttribute('aria-busy', 'true'); else el.results.removeAttribute('aria-busy');
  // While an analysis runs, the button stops it (if the engine can be stopped).
  el.run.textContent = on ? (engine.capabilities.cancel ? 'Cancel' : 'Analyzing…') : 'Analyze';
  el.run.classList.toggle('busy', on);
}

// Stops the assembly of the current run (it ends without a result; the assembler's worker is replaced if it was busy).
function stopAssembly() {
  const c = assembling;
  assembling = null;
  c?.abort();
}

function cancelRun() {
  if (!busy) return;
  cancelledKey = inflight.key;
  runSeq++; // whatever the stopped run still does is ignored
  if (assembling) stopAssembly(); else engine.cancel?.();
  setBusy(false);
  flash('cancelled');
}

// auto: a live run (liveRunner). It is skipped if its input is the one shown, running or cancelled; it keeps the
// messages until it has new ones, and it does not stop a running analysis unless that one takes long.
async function run({ auto = false } = {}) {
  clearTimeout(rerunTimer);
  if (!auto) { liveRunner.cancel(); cancelledKey = ''; settleMode(); }
  if (!ready || el.run.disabled) return;
  if (ce?.linkBox()) return; // a box that holds only a Compiler Explorer link is imported (analyze()), never analyzed
  const input = runInput();
  const inputB = ab?.active() ? ab.getB() : null; // (B's code as this run reads it: the result's copy, snapshotOf)
  let key = runKey(input);
  const messages = !!el.messages.firstChild || !!ab?.hasMessages();
  if (auto && ((busy && key === inflight.key) || key === cancelledKey || (lastView && key === lastRunKey && !messages))) return;
  // a newer request replaces the one that is running (an assembly is always stopped: its input is out of date)
  if (assembling) stopAssembly();
  else if (busy && (!auto || performance.now() - busySince > LONG_RUN_MS)) engine.cancel?.();
  const id = ++runSeq;
  if (!auto) clearMessages();
  const ctrl = new AbortController();
  assembling = ctrl;
  // (the assembly can set a side's loop back to auto, a link's pick that its text does not have: the key of the input
  // the run assembled, with those, as for single mode below)
  const abKey = ab?.active() ? ab.key() : '';
  const rekey = () => runKey({ ...input, ab: `${abKey}|${state.ab ? state.bLoop : ''}` });
  if (ab?.active()) { await runCompare(id, key, { auto, ctrl, snap: () => snapshotOf(input, inputB), rekey }); return; } // awaited: live mode runs one comparison at a time
  const archKey = state.arch;
  let opts = options();
  const item = archItems.get(archKey);
  let bytes;
  inflight = { id, key };
  if (state.mode === 'asm') setBusy(true, { defer: true }); // a long assembly can be cancelled
  try {
    bytes = await machineCode(id);
  } catch (e) {
    if (id === runSeq) showMessages([{ line: null, column: null, severity: 'error', message: `The assembler failed: ${e?.message ?? e}` }]);
    bytes = null;
  } finally {
    if (assembling === ctrl) assembling = null;
  }
  if (!bytes || id !== runSeq) {
    if (inflight.id === id) inflight = { id: 0, key: '' };
    if (id === runSeq && busy) setBusy(false);
    // (only for an error shown: not for a cancelled assembly or a missing assembler)
    if (id === runSeq && el.code.getAttribute('aria-invalid') === 'true') inputError(true);
    return;
  }
  inputError(false);
  if (input.syntax === 'att' && !syntaxChosen) input.syntax = state.syntax; // (read as Intel: machineCode)
  // the assembly can set the alignment offset (from the text's addresses) and the loop (back to auto): the key of the
  // input this run assembled, with those
  if (runKey(input) !== key) { key = runKey(input); opts = options(); syncUrl(); }
  const hex = toHex(bytes);

  setBusy(true, { defer: auto });
  inflight = { id, key };
  try {
    await ensureTable(archKey);
    if (!auto || !engine.capabilities.cancel) await nextFrame();
    if (id !== runSeq) return;
    const t0 = performance.now();
    const request = makeRequest(hex, archKey, opts);
    const response = await engine.analyze(request);
    const elapsedMs = performance.now() - t0;
    if (id !== runSeq) return;
    // the status line tells the result of a run that was asked for, and of one for another CPU than the result shown
    // (a CPU was checked or picked: the status line must not keep the old CPU's time)
    const prevArch = lastView?.archKey;
    const tell = !auto || (prevArch !== undefined && prevArch !== archKey);
    lastView = {
      // the source lines of the picked code, for the caveats that name a line (caveats.js)
      response: response && !response.error && srcA?.lines && !response.loop ? { ...response, loop: { lines: srcA.lines } } : response, request, elapsedMs, hex, byteCount: bytes.length, inputMode: state.mode,
      archKey, archTitle: archTitle(archKey, item.experimental), experimental: item.experimental,
      shown: response && !response.error && Array.isArray(response.rows) ? branchLabels(response.rows, srcA) : null,
      // code this CPU cannot run (caveats.js): its number is not a result
      invalid: cannotRun(response, { arch: archKey, code: analyzedText(srcA) }),
      noData: noData(response, { arch: archKey }), // (instructions without data: a note, caveats.js)
    };
    lastView.snap = snapshotOf(input, null);
    lastRunKey = key;
    draw();
    if (response && !response.error) {
      // the time is shown here (not in the result): how fast the analyzer is
      // with several CPUs checked, their number: the table has the others (the time is this CPU's)
      const n = checked.length > 1 && !state.ab ? ` · ${checked.length} CPUs` : '';
      if (tell) flash(`${lastView.noData > 0 ? '≥ ' : ''}${Number(response.tp).toFixed(2)} cycles/iteration · ${archKey}${lastView.invalid ? ` (not a result: ${lastView.invalid.reason})` : ''}${n}${response.mock ? ' (mock data)' : ` · ${elapsedMs < 10 ? elapsedMs.toFixed(1) : Math.round(elapsedMs)} ms`}`, { ms: 6000, key });
      panels.update({ hex, arch: archKey, options: opts, elapsedMs, response, code: analyzedText(srcA) }, { auto });
      if (!warmedUp && engine.warmUp) { warmedUp = true; setTimeout(() => engine.warmUp(archKey), 0); }
    } else if (tell) {
      flash('analysis failed', { error: true });
    }
    syncUrl(true);
    prefetchTables();
    checkMemory();
  } catch (e) {
    if (id !== runSeq) return;
    lastView = null;
    showTrace(null);
    renderFailure(el.body, e instanceof EngineFileError ? e.message : `Analysis failed: ${e?.message ?? e}`);
  } finally {
    if (inflight.id === id) inflight = { id: 0, key: '' };
    if (id === runSeq) {
      setBusy(false);
      el.results.dataset.run = String(id); // the number of the run that is shown (tests wait for it)
    }
  }
}

// Analyze (button, Ctrl/⌘+Enter): a box that holds only a Compiler Explorer link is imported (the user's own
// action; nothing else on the page contacts godbolt.org), otherwise the input is analyzed.
function analyze() {
  const link = ready ? ce?.linkBox() : null;
  if (link) ce.start(link); else run();
}

// A–B mode: both sides, one after the other (ab.js gets the machine code and draws the comparison). auto: as in run().
async function runCompare(id, key, { auto = false, ctrl = null, snap = () => null, rekey = null } = {}) {
  const current = () => id === runSeq;
  const opts = options();
  let input;
  inflight = { id, key };
  picks.b = null; // (set again by B's assembly: hex has none)
  if (state.mode === 'asm' || state.bMode === 'asm') setBusy(true, { defer: true }); // a long assembly can be cancelled
  try {
    input = await ab.inputs(id, current);
  } catch (e) {
    if (current() && e?.name !== 'CancelledError') showMessages([{ line: null, column: null, severity: 'error', message: `The assembler failed: ${e?.message ?? e}` }]);
    input = null;
  } finally {
    if (assembling === ctrl) assembling = null;
  }
  // a side whose input has an error: the comparison shown is for an older input (dimmed, said)
  const invalid = () => el.code.getAttribute('aria-invalid') === 'true' || ab.textareaB.getAttribute('aria-invalid') === 'true';
  if (!input || !current()) {
    if (inflight.id === id) inflight = { id: 0, key: '' };
    if (current() && busy) setBusy(false);
    if (current() && invalid()) inputError(true);
    return;
  }
  inputError(false); // (a side with an error is drawn as such)
  if (rekey && rekey() !== key) { key = rekey(); syncUrl(); } // (a loop set back to auto by the assembly)
  setBusy(true, { defer: auto });
  inflight = { id, key };
  try {
    await Promise.all([...new Set([input.a?.arch, input.b?.arch].filter(Boolean))].map(ensureTable));
    if (!auto || !engine.capabilities.cancel) await nextFrame();
    if (!current()) return;
    const view = await ab.analyze(input, (hex, arch) => engine.analyze(makeRequest(hex, arch, opts)), current);
    if (!view || !current()) return;
    for (const s of [view.a, view.b]) if (s) s.request = makeRequest(s.hex, s.archKey, opts); // for the traces
    lastView = { ab: view, snap: snap() };
    lastRunKey = key;
    draw();
    updateABCpus(view, { auto });
    sweepSide({ auto });
    // (no summary in the status: the two lines on top say it)
    syncUrl(true);
    prefetchTables();
    checkMemory();
  } catch (e) {
    if (!current()) return;
    lastView = null;
    showTrace(null);
    renderFailure(el.body, e instanceof EngineFileError ? e.message : `Comparison failed: ${e?.message ?? e}`);
  } finally {
    if (inflight.id === id) inflight = { id: 0, key: '' };
    if (current()) {
      setBusy(false);
      el.results.dataset.run = String(id);
    }
  }
}

// an edit of a code box that replaces its code rather than types in it (a paste, a drop, a cut)
const replaced = (e) => /^(insertFromPaste|insertFromDrop|insertReplacementText|deleteByCut|historyUndo|historyRedo)/.test(e?.inputType ?? '');
// A–B: the side the views show (the other one if it has no result)
const okSide = (s) => !!s?.response && !s.response.error && Array.isArray(s.response.rows);
function abView() {
  const v = lastView?.ab;
  if (!v) return null;
  return okSide(v[abSide]) ? v[abSide] : null; // (never the other side's: its views say there is none)
}
// A–B, the side the views show has no result: one line instead of the views (style.css hides them while one is picked)
let sideEmpty = null;
function paintSideEmpty(empty) {
  el.results.classList.toggle('side-empty', empty);
  if (!empty) return;
  sideEmpty ??= h('p', { id: 'ab-side-empty', class: 'hint ab-side-empty', role: 'status' });
  if (!sideEmpty.isConnected) el.results.append(sideEmpty);
  sideEmpty.textContent = `${abSide.toUpperCase()}: no result`;
}
// B has a cpu of its own: the headline compares two CPUs, so no row of the table per CPU is its (none is marked)
const bOwnCpu = () => !!state.bArch && state.bArch !== state.arch && archItems.has(state.bArch);
// the table of A and B per checked CPU (ab-cpus.js); the results of the comparison itself are reused
const summaryOf = (r) => ({ ...summarize(r), bottlenecks: r.bottlenecks ?? [] }); // (compare.js: with the unsupported rows, for cannotRun)
// Copying the whole result as text (copy-view.js; the text: markdown.js): single, the result (report) with the table of
// the checked CPUs; A–B, the comparison (compare, with A and B per checked CPU), then each side's result. "diff": the
// comparison of A–B's first tab.
// A copy is of the result on screen: the code and the link as they were when it was analyzed (snapshotOf, kept with the
// result), never the editor's text since; the elements per iteration as the result shows them.
const linkOf = (s) => { const f = encodeState(s); return location.origin + location.pathname + (f ? '#' + f : ''); };
function snapshotOf(input, inputB) {
  const a = { mode: input.mode, syntax: input.syntax, text: input.text };
  const s = { ...collectState(), mode: a.mode, syntax: a.syntax, text: a.text, arch: input.arch };
  if (inputB) Object.assign(s, { bMode: inputB.mode, bSyntax: inputB.syntax, bText: inputB.text });
  return { a, b: inputB ? { ...inputB } : null, state: s };
}
// the link of the result shown, with the elements per iteration it shows
const linkNow = (snap) => linkOf(snap ? { ...snap.state, aWork: state.aWork, bWork: state.bWork } : collectState());
const sideMeta = (s, work) => ({ arch: s.archKey, archTitle: s.archTitle, per: work, config: uarch?.configs?.[s.archKey] ?? null, shown: s.shown ?? null, invalid: s.invalid ?? null, noData: s.noData ?? 0 });
const codeOf = (c) => (c ? { code: String(c.text ?? '').replace(/\s+$/, ''), lang: c.mode === 'hex' ? '' : 'asm' } : {});
function copySingle(v) {
  setCopy('diff', null);
  const r = v.response;
  if (!r) { setCopy('all', null); return; }
  const work = state.aWork, snap = v.snap ?? null;
  setCopy('all', { what: 'the whole result', md: () => {
    const all = report(r, { ...sideMeta(v, work), ...codeOf(snap?.a), link: linkNow(snap) });
    const cpus = panels.cpuResults();
    if (!cpus) return all;
    // the table of the checked CPUs after the headline and limits
    const k = all.indexOf('\n\n');
    return k < 0 ? `${all}\n${cpuTable(cpus, { per: work })}` : `${all.slice(0, k + 2)}${cpuTable(cpus, { per: work })}\n${all.slice(k + 2)}`;
  } });
}
function copyAB(view, snap = null) {
  const meta = { workA: view.workA, workB: view.workB, archA: view.a?.archKey, archB: view.b?.archKey, shownA: view.a?.shown ?? null, shownB: view.b?.shown ?? null,
    invalidA: view.a?.invalid ?? null, invalidB: view.b?.invalid ?? null };
  setCopy('diff', view.cmp?.okA && view.cmp?.okB ? { what: 'the A–B comparison', md: () => compare(view.a.response, view.b.response, { ...meta, cpus: abCpus.rows() }) } : null);
  setCopy('cpus', null); // (A–B: the table of A and B per CPU is copied with the diff)
  setCopy('all', { what: 'the whole A–B result', md: () => [
    compare(view.a?.response, view.b?.response, { ...meta, cpus: abCpus.rows() }),
    report(view.a?.response, { title: 'A', ...(view.a ? sideMeta(view.a, view.workA) : {}), ...codeOf(snap?.a) }),
    report(view.b?.response, { title: 'B', ...(view.b ? sideMeta(view.b, view.workB) : {}), ...codeOf(snap?.b) }),
    `[open in wuica](${linkNow(snap)})\n`,
  ].join('\n') });
}

function updateABCpus(view, { auto = false } = {}) {
  const seed = new Map();
  for (const s of [view.a, view.b]) if (okSide(s)) seed.set(`${s.side}:${s.archKey}`, summaryOf(s.response));
  abCpus.update({ a: view.a?.hex ?? null, b: view.b?.hex ?? null, options: options(), workA: view.workA, workB: view.workB, focus: bOwnCpu() ? null : state.arch, seed,
    codeA: view.a?.code ?? null, codeB: view.b?.code ?? null, other: !!view.work }, { auto });
}
// the sweep (compare-view.js) of the side the views show
function sweepSide({ auto = true } = {}) {
  const sv = abView();
  if (sv) panels.update({ hex: sv.hex, arch: sv.archKey, options: options(), elapsedMs: sv.elapsedMs, response: sv.response, code: sv.code ?? null }, { auto });
}
// the lines of side A's analyzed assembly (branch-label.js: its labels for the branch targets), or null (machine code)
let srcA = null;

document.addEventListener('wuica:ab-side', (e) => {
  const s = /** @type {CustomEvent} */ (e).detail === 'b' ? 'b' : 'a';
  if (s === abSide) return;
  abSide = state.abSide = s;
  document.body.dataset.abSide = s;
  syncUrl(true);
  if (lastView?.ab) { draw(); sweepSide({ auto: false }); }
});
document.body.dataset.abSide = abSide;

// Puts code into the page's editor (side A), e.g. from Compiler Explorer or a swap.
function importCode({ mode, syntax, text }, { run: andRun = true } = {}) {
  if (mode === 'asm' || mode === 'hex') setMode(mode);
  if (syntax === 'intel' || syntax === 'att') state.syntax = syntax;
  el.code.value = buffers[state.mode] = text;
  newTextA();
  clearMessages();
  writeControls();
  changed({ now: true });
  return andRun && ready ? run() : null;
}

// ---- hex <-> asm (asm-text.js): machine code that comes in (an import) becomes assembly of exactly those bytes, and
// a click on asm / hex converts the code, unless the box's text for that format already is the same machine code.
let decoderPromise = null;
const converter = createConverter({
  // the decoder in an instance of its own on this thread (the analyzer's worker can be busy, or be stopped)
  decoder: () => (decoderPromise ??= wasmModule ? WasmEngine.create(wasmModule).catch(() => { decoderPromise = null; return null; })
    : Promise.resolve(engine instanceof WasmEngine ? engine : null)),
  assembler: () => ensureAssembler(),
});
// The shown result stays current through a change of the text that keeps the machine code (the conversion checked it).
function keepResult(apply) {
  const current = !!lastView && lastRunKey === runKey();
  apply();
  if (current) { lastRunKey = runKey(); paintStale(); }
}
const switching = { A: 0, B: 0 };
let switchingFrom = null; // side A: the box's text when asm / hex was clicked, while that conversion runs
// A click on asm / hex (side A) whose conversion is still running, when an action needs the format now (Analyze, an
// example): the clicked format is taken at once, without the conversion. Text put into the box after the click is in
// the clicked format; otherwise (or when the action replaces the code) the format's own text is used.
function settleMode({ replacing = false } = {}) {
  const clicked = el.modeAsm.checked ? 'asm' : 'hex';
  if (clicked === state.mode) return;
  switching.A++;
  el.code.readOnly = false;
  const text = el.code.value;
  setMode(clicked, !replacing && switchingFrom !== null && text !== switchingFrom ? { text } : null);
  switchingFrom = null;
}
// side A or B, the new format, the box's text for it, apply(converted | null): the switch
// A built-in example's text in the other format, from the example itself (no assembler needed: the first visit does not
// wait for it): {text, syntax} or null. Not where the example's machine code is not what its text assembles to.
function exampleIn(code, mode) {
  const key = code.mode === 'asm' ? code.syntax : 'hex';
  const ex = ALL_EXAMPLES.find((e) => e.text?.[key] === code.text);
  if (!ex) return null;
  if (mode === 'hex') return typeof ex.text.hex === 'string' ? { text: ex.text.hex } : null;
  const syntax = code.mode === 'asm' ? code.syntax : state.syntax;
  return typeof ex.text[syntax] === 'string' ? { text: ex.text[syntax], syntax } : null;
}

async function switchMode(side, mode, other, apply) {
  const box = side === 'B' ? /** @type {HTMLTextAreaElement} */ ($('code-b')) : el.code;
  const radio = side === 'B' ? input('b-mode-asm') : el.modeAsm;
  const get = () => (side === 'B' ? ab.getB() : { mode: state.mode, syntax: state.syntax, text: el.code.value });
  const before = get();
  const seq = ++switching[side];
  box.readOnly = false;
  if (!ready || before.text.trim() === '' || ce?.isLink(before.text)) { apply(null); return; }
  box.readOnly = true;
  if (side === 'A') switchingFrom = before.text;
  let c = null;
  try { c = exampleIn(before, mode) ?? await converter.convert(before, mode, other); } catch { c = null; } finally { if (seq === switching[side]) box.readOnly = false; }
  const now = get();
  if (seq !== switching[side] || now.mode !== before.mode || radio.checked !== (mode === 'asm')) return; // clicked again, settled, or an import
  if (side === 'A') switchingFrom = null;
  // The box was read-only, so new text came from the page (an example, a set value) after the click: it is in the
  // clicked format, which wins
  if (now.text !== before.text) { apply({ text: now.text }); return; }
  if (c) keepResult(() => apply(c.same ? null : c)); else apply(null); // the result is kept only for the same machine code
  if (c) ab?.settleCode(side === 'B' ? 'b' : 'a'); // (and the elements per iteration stay right for it)
}
// After an import of machine code, and its analysis: the box gets the assembly, if the box still has the import.
// The source lines of the last Compiler Explorer import into A (srcmap.js), bound to the bytes of its first analysis.
let ceSource = null;
async function ceSourceOf(source, analysis) {
  if (ceSource) { ceSource = null; views.refreshSource(); } // undo, or another import
  if (!source || !analysis) return;
  await analysis;
  if (!lastView?.hex || lastRunKey !== runKey()) return; // another run or an edit meanwhile
  ceSource = { ...source, hex: lastView.hex };
  views.refreshSource();
}

async function importAsAsm(side, text, analysis) {
  const box = () => (side === 'B' ? ab.getB() : { mode: state.mode, text: el.code.value });
  const unchanged = () => box().mode === 'hex' && box().text === text;
  const p = parseHexInput(text);
  if (!p.ok) return;
  await analysis;
  const c = ready && unchanged() ? await converter.fromBytes(p.bytes).catch(() => null) : null;
  if (!c || !unchanged()) return; // undo, an edit or another import meanwhile
  keepResult(() => { if (side === 'B') { ab.setB(c); writeControls(); changed(); } else importCode(c, { run: false }); });
}

function setupFeatures() {
  ce = createCeImport({
    sides: () => (state.ab ? ['A', 'B'] : ['A']),
    getCode: (side) => (side === 'B' ? ab.getB() : { mode: state.mode, syntax: state.syntax, text: el.code.value }),
    importInto(side, code, { alignment = null, undo = false, source = null } = {}) {
      let analysis = null;
      if (side === 'B') { ab.setB(code); newTextB(); writeControls(); if (ready && !undo) analysis = run(); } else { analysis = importCode(code, { run: !undo }); ab?.replacedA(); }
      if (alignment !== null) { state.alignmentOffset = alignment; el.align.value = alignment; alignBy = 'manual'; }
      if (side === 'A') ceSourceOf(source, analysis);
      if (!undo && code.mode === 'hex') importAsAsm(side, code.text, analysis);
    },
  });
  const abSlots = createABSlots({ engine: () => engine, options });
  ab = createAB({
    replaced,
    drawn: (body, view) => abSlots.decorate(body, view),
    cpusBox: abCpus.box,
    config: (arch) => uarch?.configs?.[arch] ?? null,
    // the counts changed: the shown result weighed again (A–B: the comparison; single: A's elements per iteration)
    redraw: () => { if (lastView?.ab) { draw(); updateABCpus(lastView.ab, { auto: true }); } else if (lastView && !state.ab) { draw(); panels.redrawCpus(); } },
    srcA: () => srcA,
    state, el: { code: el.code, body: el.body, toolbar: el.toolbar }, archItems: () => archItems, archTitle, ensureAssembler: assemblerForRun, ensureTable,
    machineCodeA: machineCode, changed, writeControls, settingTags,
    picks: () => picks,
    bTextSet() { textB = state.bText; }, // B's text set by the page (a format switch, a link, an import): not other code
    // A → B: B analyzes what A does (its loop too); swap: the picks change sides. B's text is B's own now (an edit is
    // an edit, not a new text that starts with its first loop)
    copiedA() { state.bLoop = state.loop; textB = state.bText; bLoopChip?.sync(null); },
    swapped({ loopA, loopB }) { state.loop = loopB; state.bLoop = loopA; textB = state.bText; textA = el.code.value; },
    getA: () => ({ mode: state.mode, syntax: state.syntax, text: el.code.value }),
    setA: importCode,
    // A–B with the default example (or nothing) in A: the demo pair, one dot-product accumulator vs four
    demo() {
      const a = el.code.value.trim();
      if (a !== '' && !Object.values(EXAMPLES[0].text).some((t) => t.trim() === a)) return null;
      const [d1, d4] = ['dot1', 'dot4'].map((id) => CLASSIC_EXAMPLES.find((e) => e.id === id));
      return { a: exampleCode(d1), b: exampleCode(d4) };
    },
    toggled() { // single <-> A–B
      lastView = null;
      abCpus.clear();
      showTrace(null);
      paintCpus();
      panels.refreshCpus();
      changed();
      if (ready && !el.run.disabled && el.code.value.trim() !== '') run();
      else renderEmpty(el.body);
    },
    watchLinks: (textarea, side, messages) => ce.watch(textarea, side, messages),
    switchMode: (mode, other, apply) => switchMode('B', mode, other, apply),
  });
  ce.watch(el.code, 'A', el.messages);
  // side B's loop chip, and its pick back to the first loop when B's text is replaced
  const bCode = /** @type {HTMLTextAreaElement | null} */ (document.getElementById('code-b'));
  if (bCode) {
    bLoopChip = createLoopChip(document.getElementById('b-arch').closest('label'), (v) => { if (state.bLoop === v) return; state.bLoop = v; ab.markWork('b'); changed({ rerun: true }); }, 'loop-chip-b', () => [document.getElementById('b-messages')]); // (in B's row, else under its editor)
    textB = bCode.value;
    bCode.addEventListener('input', () => {
      if (textB.trim() === '' || replacesText(textB, bCode.value)) ab.replacedB({ remember: true }); // (as for A)
      if (replacesText(textB, bCode.value)) newTextB(); else textB = bCode.value;
      if (ce.isLink(bCode.value.trim())) ab.clearMessages(); // (as for A)
      bLoopChip.sync(state.bMode === 'asm' ? bCode.value : null);
    });
  }
}

// ---- offline: service worker and background caching ------------------------------------------------------------------

const swUsable = () => 'serviceWorker' in navigator && !NO_SW && manifest.version !== 'dev';
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function registerServiceWorker() {
  if (!swUsable()) return;
  const hadController = !!navigator.serviceWorker.controller;
  for (const type of ['keydown', 'input', 'change']) document.addEventListener(type, () => { lastInput = performance.now(); }, { capture: true, passive: true });
  // another worker took the page: a new deploy, or (a first visit, a page loaded past its worker) this build's own:
  // updated() tells them apart by the build the new worker answers with. (Only for pages that started controlled, a
  // first visit's page never noticed a later deploy.)
  navigator.serviceWorker.addEventListener('controllerchange', () => { updated(); });
  // A new deploy's worker that took over while this page started (another tab's update check, a slow start) answered
  // its manifest, and no controllerchange comes any more; or the page itself came from before a deploy (a cache, a
  // first visit across it): the manifest is not this page's build
  if (PAGE_BUILD && manifest.version !== PAGE_BUILD) updated();
  try {
    await navigator.serviceWorker.register('sw.js');
  } catch { /* the page works without it, just not offline */ }
}

// A new deploy: its service worker takes over at once (skipWaiting and clients.claim in sw.js), but this page is still
// the old build, served from the old cache. It reloads itself, when that loses nothing: once the analyzer is ready and
// idle (no analysis running, nothing on the pool) and nothing was typed for UPDATE_QUIET_MS, after writing the state
// into the URL fragment. At most once per build (sessionStorage), so a reload that comes back to the old build cannot
// loop. If that cannot be ensured (no session storage, the fragment could not be written, already reloaded for this
// build), the note in the footer stays: reload by hand.
const UPDATE_KEY = 'wuica-update-reload';
const UPDATE_QUIET_MS = 1200;
let lastInput = 0;     // performance.now() of the last keystroke or change
let updating = false;

async function updated() {
  if (updating) return;
  updating = true;
  let next = null; // the new build's version: its worker answers from its own cache
  try { next = (await (await fetch('manifest.json', { cache: 'no-store' })).json())?.version ?? null; } catch { /* unknown */ }
  if (next === (PAGE_BUILD || manifest.version)) { updating = false; return; } // the same build again
  el.updateNote.hidden = false;
  const mark = typeof next === 'string' ? next : `after ${PAGE_BUILD || manifest.version}`;
  try { if (sessionStorage.getItem(UPDATE_KEY) === mark) return; } catch { return; }
  // (a page that could not start loses nothing either)
  while ((!ready && !startFailed) || busy || pool?.busy || performance.now() - lastInput < UPDATE_QUIET_MS) await sleep(250);
  syncUrl(true);
  if (location.hash.replace(/^#/, '') !== lastFragment) return; // the address does not hold the state
  // and the state comes back from it as it is: a link carries at most 200,000 characters of text (url-state.js), so a
  // longer text would be lost by the reload: the note stays instead
  const want = collectState(), back = lastFragment ? decodeState(lastFragment) : { ...DEFAULT_STATE };
  if (!back || back.text !== want.text || (want.ab && back.bText !== want.bText)) return;
  try {
    sessionStorage.setItem(UPDATE_KEY, mark);
    if (sessionStorage.getItem(UPDATE_KEY) !== mark) return;
  } catch { return; }
  location.reload();
}

// After the first result: fetch the remaining instruction tables when the browser is idle, so that switching the
// microarchitecture is instant and the page works offline. This only fills the caches; a table is loaded into
// the analyzer when its microarchitecture is selected.
async function prefetchTables() {
  if (prefetchStarted) return;
  prefetchStarted = true;
  if (/** @type {any} */ (navigator).connection?.saveData) { setIdle('ready'); return; }
  let controlled = false;
  if (swUsable()) {
    await Promise.race([navigator.serviceWorker.ready.catch(() => null), sleep(8000)]);
    if (!navigator.serviceWorker.controller) {
      await Promise.race([new Promise((r) => navigator.serviceWorker.addEventListener('controllerchange', r, { once: true })), sleep(3000)]);
    }
    controlled = !!navigator.serviceWorker.controller;
  }
  // the tables (this build's: their paths from its manifest), and the assembler if the build has one (so that assembly
  // mode also works offline)
  const urls = [...new Set([...archItems.values()].map((i) => i.table))].map((t) => engineFile?.(PATHS.table(t))?.path).filter((u) => !!u);
  if (manifest.assembler && controlled) urls.push(PATHS.assembler);
  let done = 0;
  for (const url of urls) {
    await new Promise(whenIdle);
    if (engineGone) break;
    try {
      const cached = controlled && 'caches' in window && await caches.match(url, { ignoreSearch: true });
      if (!cached) {
        const res = await fetch(url);
        if ((res.status === 404 || res.status === 410) && url !== PATHS.assembler) engineFailed(new EngineFileError('gone', 'tables'));
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        await res.arrayBuffer();
      }
      done++;
    } catch {
      break; // offline or a failing host: stop quietly
    }
    setIdle(`ready · caching ${done}/${urls.length}`);
  }
  setIdle(done === urls.length && controlled ? 'ready · works offline' : 'ready');
}

// ---- start -------------------------------------------------------------------------------------------------------------

function restore(fragment) {
  const s = decodeState(fragment);
  if (!s) return false;
  Object.assign(state, s);
  abSide = state.abSide === 'b' ? 'b' : 'a'; document.body.dataset.abSide = abSide; // (the side the views show)
  // an alignment offset in the link is kept (not replaced by one from the text's addresses)
  if (s.alignmentOffset !== DEFAULT_STATE.alignmentOffset) alignBy = 'manual';
  textA = s.text;
  buffers.hex = buffers.asm = '';
  buffers[state.mode] = s.text;
  delete state.text;
  return true;
}

function showNotice(...paragraphs) {
  el.notice.replaceChildren(...paragraphs.map((t) => h('p', { text: t })));
  el.notice.hidden = false;
}

function bind() {
  el.modeAsm.addEventListener('change', () => switchMode('A', 'asm', buffers.asm, (c) => setMode('asm', c)));
  el.modeHex.addEventListener('change', () => switchMode('A', 'hex', buffers.hex, (c) => setMode('hex', c)));
  el.syntax.addEventListener('change', () => {
    syntaxChosen = true; // the user's choice: a pasted text no longer switches it
    const old = state.syntax;
    state.syntax = el.syntax.value === 'att' ? 'att' : 'intel';
    // an untouched example follows the syntax
    const ex = ALL_EXAMPLES.find((e) => e.text[old] === el.code.value);
    if (ex && state.mode === 'asm') { el.code.value = buffers.asm = ex.text[state.syntax]; textA = el.code.value; } // (the same example: not other code)
    changed();
  });
  el.examples.addEventListener('change', () => {
    const ex = ALL_EXAMPLES.find((e) => e.id === el.examples.value);
    el.examples.value = '';
    if (ex) loadExample(ex);
  });
  el.code.addEventListener('input', (e) => {
    buffers[state.mode] = el.code.value;
    // other code in place of the old (a paste or typing over most of it, either format): its elements per iteration start
    // again at 1 (an edit keeps them, marked: ab.js)
    if (textA.trim() === '' || replacesText(textA, el.code.value)) ab?.replacedA({ remember: true }); // (an undo: its count again)
    if (state.mode === 'asm' && (textA.trim() === '' || replacesText(textA, el.code.value))) {
      newTextA();
      // a pasted text in the other syntax (clang -S, objdump: AT&T) switches the select, unless the user chose it
      const syn = detectSyntax(el.code.value);
      if (syn && syn !== state.syntax && !syntaxChosen) { state.syntax = syn; el.syntax.value = syn; }
    } else textA = el.code.value;
    // a Compiler Explorer link in place of the code: the messages of the code it replaced go (godbolt-ui.js says what
    // the import does)
    if (ce?.isLink(el.code.value.trim())) { clearMessages(); inputError(false); }
    changed({ now: replaced(e) });
  });
  el.align.addEventListener('change', () => { alignBy = 'manual'; });
  el.cpuGrid.addEventListener('change', cpusChanged);
  el.cpuAll.addEventListener('click', () => { setChecked([...archItems.keys()]); paintDerived(); syncUrl(true); });
  el.cpuClear.addEventListener('click', () => { setChecked([state.arch]); paintDerived(); syncUrl(true); });
  // phones: only the checked CPUs show (style.css); "more" shows them all
  $('cpu-more')?.addEventListener('click', (e) => {
    const open = el.cpus.classList.toggle('open');
    const b = /** @type {HTMLElement} */ (e.currentTarget);
    b.textContent = open ? 'less' : 'more';
    b.setAttribute('aria-expanded', String(open));
  });
  // the options popover: Escape or a click elsewhere closes it
  el.advanced.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && el.advanced.open) { el.advanced.open = false; el.advanced.querySelector('summary').focus(); }
  });
  // (a popover only: on phones the options are in the flow, and closing them would move what is being tapped)
  const popBody = el.advanced.querySelector('.pop-body');
  document.addEventListener('pointerdown', (e) => {
    if (el.advanced.open && !el.advanced.contains(/** @type {Node} */ (e.target)) && getComputedStyle(popBody).position === 'absolute') el.advanced.open = false;
  });
  const int = (input, name) => input.addEventListener('change', () => {
    state[name] = clampInt(input.value, LIMITS[name], DEFAULT_STATE[name]);
    input.value = state[name];
    changed({ rerun: true });
  });
  int(el.align, 'alignmentOffset');
  int(el.iter, 'minIterations');
  int(el.cycles, 'minCycles');
  for (const r of initRadios()) {
    r.addEventListener('change', () => { if (r.checked) { state.initPolicy = /** @type {typeof state.initPolicy} */ (r.value); changed({ rerun: true }); } });
  }
  const flag = (input, name) => input.addEventListener('change', () => { state[name] = input.checked; changed({ rerun: true }); });
  flag(el.sfe, 'simpleFrontEnd');
  flag(el.nmi, 'noMicroFusion');
  flag(el.nma, 'noMacroFusion');
  el.reset.addEventListener('click', () => {
    for (const k of ['alignmentOffset', 'initPolicy', 'simpleFrontEnd', 'noMicroFusion', 'noMacroFusion', 'minIterations', 'minCycles']) state[k] = DEFAULT_STATE[k];
    writeControls();
    changed({ rerun: true });
  });
  el.run.addEventListener('click', () => (busy && el.run.classList.contains('busy') ? cancelRun() : analyze()));
  el.live.addEventListener('change', () => setLive(el.live.checked));
  document.addEventListener('keydown', (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') { e.preventDefault(); if (!busy) analyze(); }
  });
  el.copy.addEventListener('click', copyLink);
  el.reload.addEventListener('click', () => location.reload());
  window.addEventListener('hashchange', (e) => {
    // (the address the navigation went to, not location.hash: an analysis that finished between the navigation and this
    // event has written the old state there with syncUrl, which would make the new link look like our own update)
    const frag = new URL(e.newURL).hash.replace(/^#/, '');
    if (frag === lastFragment) return; // our own update
    if (!frag.startsWith('v=')) { syncUrl(true); return; } // an in-page anchor: keep the state in the address bar

    if (restore(frag)) {
      lastFragment = frag;
      readCpus();
      panels.refreshCpus();
      clearMessages();
      writeControls();
      ab?.settleCode('a'); ab?.settleCode('b'); // (the link's counts are for its code)
      if (state.mode === 'asm') ensureAssembler().then(() => paintDerived());
      if (el.code.value.trim() !== '') run();
    }
  });
}

async function copyLink() {
  syncUrl(true);
  const ok = await copyText(location.href);
  el.copy.textContent = ok ? 'Copied' : 'Copy link';
  flash(ok ? 'link copied' : 'copy failed: use the address bar', { error: !ok });
  if (ok) setTimeout(() => { el.copy.textContent = 'Copy link'; }, 1500);
}

async function start() {
  const hadState = restore(location.hash);
  if (hadState) {
    lastFragment = location.hash.replace(/^#/, '');
  } else {
    buffers.hex = EXAMPLES[0].text.hex;
    buffers.asm = EXAMPLES[0].text.intel;
  }
  $('app-version').textContent = VERSION;
  el.live.checked = liveOn;
  el.results.classList.toggle('live', liveOn);
  writeControls();
  fillExamples();
  bind();
  createKeys({ button: $('keys-btn') });
  setupFeatures();

  manifest = await fetchManifest();
  el.buildId.textContent = PAGE_BUILD || manifest.version;
  engineFile = engineFiles(manifest, PAGE_BUILD);
  registerServiceWorker();
  // other code in the link: the assembler loads while the analyzer does (the first result needs both); a built-in
  // example's needs only the analyzer, and the assembler follows it (assemblerSoon, below)
  const own = state.mode === 'asm' && !(await shippedCode(el.code.value, state.syntax, state.loop));
  if (state.mode === 'asm' && (own || ab?.active())) ensureAssembler();
  for (const box of [el.code, $('code-b')].filter(Boolean)) for (const ev of ['focus', 'input', 'paste']) box.addEventListener(ev, assemblerSoon);
  whenShown(assemblerSoon);

  try {
    // a manifest of another build (the update path takes over) or none (offline, without the service worker)
    if (!engineFile) throw manifest.version === 'dev' ? new Error('the list of files (manifest.json) could not be loaded') : engineFailed(new EngineFileError('foreign', 'manifest'));
    // the module, the worker (its scripts) and, once the CPUs are known, the table load at the same time
    const module = MOCK ? null : (async () => {
      let bytes;
      try { bytes = await downloadEngine('analyzer', PATHS.wasm); } catch (e) { throw e instanceof EngineFileError ? e : new Error(`the analyzer could not be loaded (${e?.message ?? e})`); }
      if (!isWasm(bytes)) throw new Error('the analyzer could not be loaded (wuica_wasm.wasm is not a WebAssembly module)');
      return WebAssembly.compile(bytes);
    })();
    module?.catch(() => {}); // reported below
    const started = module && WorkerEngine.create(module, spawnWorker).catch(() => null);
    uarchBytes = await downloadEngine('configurations', PATHS.uarch);
    uarch = JSON.parse(new TextDecoder().decode(uarchBytes));
    fillArchs();
    writeControls();

    if (MOCK) {
      const { MockEngine } = await import('./engine-mock.js');
      engine = new MockEngine();
      showNotice('Mock mode: recorded results, no analyzer.');
      fillExamples();
    } else {
      tableBytes(archItems.get(state.arch).table).catch(() => {}); // (ensureTable reports it)
      wasmModule = await module;
      engine = await started ?? await WasmEngine.create(wasmModule); // no module workers here: run it on the page's own thread
      if (!engine.capabilities.analyze) throw new Error('this build of the analyzer has no simulator (wuica_analyze is missing)');
    }
    await engine.loadUarch(uarchBytes);
    await ensureTable(state.arch);
  } catch (e) {
    startFailed = true;
    if (e instanceof EngineFileError) { renderFailure(el.body, e.message); setIdle(e.kind === 'mismatch' ? 'not ready' : 'out of date: reload for the current version', { error: true }); return; }
    setIdle('not ready', { error: true });
    renderFailure(el.body, `Could not start: ${e?.message ?? e}. Reload to retry.`);
    return;
  }

  ready = true;
  setIdle('ready');
  if (state.mode === 'asm' && assemblerPromise) {
    engine.warmUpFirst?.(state.arch);
    const a = await ensureAssembler();
    if (!a) showAssemblerMissing();
  }
  paintDerived();
  if (hadState && el.code.value.trim() !== '' && !el.run.disabled) run();
  else if (liveOn && touched && el.code.value.trim() !== '' && !el.run.disabled) run({ auto: true });
  else {
    renderEmpty(el.body);
    if (!hadState && !touched) autoFirst(); // a fresh visit: the default example
  }
}

// cb, once the first result is on the page (then the assembler loads without delaying it)
// (it marks the moment as 'wuica-first-result' in the performance timeline: tests-js/web_host_browser.mjs)
function whenShown(cb) {
  if (el.results.dataset.run) { cb(); return; }
  const o = new MutationObserver(() => { if (el.results.dataset.run) { o.disconnect(); performance.mark?.('wuica-first-result'); requestAnimationFrame(() => setTimeout(cb, 0)); } });
  o.observe(el.results, { attributes: true, attributeFilter: ['data-run'] });
}

// A fresh visit (no state in the link, nothing typed): the default example is analyzed once, after the next frame
// (the analysis runs in the worker; a key press meanwhile goes first, and live mode or Analyze replace this run). The
// address stays without a fragment while nothing was changed.
function autoFirst() {
  const go = async () => {
    if (lastView || busy || touched || el.code.value.trim() === '' || el.run.disabled) return;
    const pristine = encodeState(collectState());
    await run({ auto: true });
    if (encodeState(collectState()) !== pristine || location.hash.replace(/^#/, '') !== lastFragment) return;
    clearTimeout(syncTimer);
    lastFragment = '';
    try { history.replaceState(null, '', location.pathname + location.search); } catch { /* kept */ }
  };
  requestAnimationFrame(() => setTimeout(go, 0));
}

start();
