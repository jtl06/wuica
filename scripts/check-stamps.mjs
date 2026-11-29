// Records of passes for scripts/check.mjs: a suite is skipped ("up to date") while every input of its last pass is
// unchanged (see docs/PORTING.md, "Checks").
//
// - A Node suite's inputs are traced (scripts/check-trace.mjs): the files its processes read (a module load too), the
//   directories they listed, the files whose existence they checked (a file that appears is a change), the directories
//   they copied whole; not what they wrote themselves, and nothing outside the repository. A child that is not Node is
//   judged by execs(): Chrome stands for its version, a known executable for its declared inputs (and every argument that
//   is a path in the repository), a shell command for the paths it names if it runs only Node and plain utilities;
//   anything else (or anything the tracer reports it cannot follow) leaves the suite without a record: it always runs.
// - A Rust suite's inputs are declared by check.mjs: its test executable and the files its tests open.
// - A record (target/check/manifests/<suite>.json) holds a key over the settings (mode, arguments, environment, the
//   runner's own files, the Node version) and each input's hash. It is written only after a pass, and only if no input
//   changed while the suite ran (sizes and modification times as first read, and no change time after the start).
import { spawnSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const TRACER = path.join(path.dirname(new URL(import.meta.url).pathname), 'check-trace.mjs');
const sha = (x) => crypto.createHash('sha256').update(x).digest('hex');
const SKIP_NAMES = new Set(['.DS_Store']); // Finder's files: never read by a suite on purpose
const LIST_SKIP = new Set(['node_modules', '.git', '.DS_Store']); // (what `node --test` does not look into)
// utilities a traced shell command may run besides Node: they read only their arguments (paths: inputs) and stdin
const SHELL_SAFE = new Set(['echo', 'printf', 'head', 'tail', 'cat', 'wc', 'true', 'false', 'test', '[', 'sort', 'tr', 'cut', 'grep', 'sed', 'exit']);

/** the environment that makes a Node suite traced into `dir` */
export function traceEnv(dir) {
  const url = pathToFileURL(TRACER).href;
  return { WUICA_TRACE_DIR: dir, WUICA_TRACE_PRELOAD: url, NODE_OPTIONS: `${process.env.NODE_OPTIONS ? process.env.NODE_OPTIONS + ' ' : ''}--import=${url}` };
}

export class Stamps {
  /** root: the repository; out: target/check; base: strings every key includes (mode, runner files, Node) */
  constructor({ root, out, chrome }) {
    this.root = root;
    this.dir = path.join(out, 'manifests');
    this.cacheFile = path.join(out, 'hash-cache.json');
    this.exclude = [out + path.sep];
    this.chrome = chrome;
    this.cache = new Map();
    try { this.cache = new Map(Object.entries(JSON.parse(fs.readFileSync(this.cacheFile, 'utf8')))); } catch { /* none yet */ }
    this.versions = new Map();
  }
  saveCache() {
    try { fs.writeFileSync(this.cacheFile, JSON.stringify(Object.fromEntries(this.cache))); } catch { /* only a cache */ }
  }
  rel(p) { return path.relative(this.root, p); }
  abs(r) { return path.join(this.root, r); }
  inRepo(p) { return (p === this.root || p.startsWith(this.root + path.sep)) && !this.exclude.some((e) => p.startsWith(e)); }

  // ---- hashes of the current state of an input; `ct` collects the latest change time seen (ms)
  #stat(p) { try { return fs.statSync(p, { bigint: true }); } catch { return null; } }
  #content(p, st, ct) {
    ct.max = Math.max(ct.max, Number(st.ctimeNs / 1000000n));
    const key = `${st.size}:${st.mtimeNs}:${st.ctimeNs}:${st.ino}:${st.dev}`;
    const c = this.cache.get(p);
    if (c && c.k === key) return c.h;
    const h = sha(fs.readFileSync(p));
    this.cache.set(p, { k: key, h });
    return h;
  }
  #listing(p, skip) {
    const ents = fs.readdirSync(p, { withFileTypes: true }).filter((e) => !skip(path.join(p, e.name), e.name));
    return ents.map((e) => `${e.name}${e.isDirectory() ? '/' : e.isSymbolicLink() ? '@' : ''}`).sort();
  }
  hash([kind, r], ct = { max: 0 }, written = () => false) {
    const p = this.abs(r);
    const st = this.#stat(p);
    if (kind === 'chrome') return `chrome ${this.version(p)}`;
    if (kind === 'exe') return st ? `${st.size}:${st.mtimeNs}` : 'absent';
    if (!st) return 'absent';
    ct.max = Math.max(ct.max, Number(st.ctimeNs / 1000000n));
    if (kind === 'stat') return st.isDirectory() ? 'dir' : st.isFile() ? `file ${st.size}` : 'other';
    if (kind === 'file') return st.isDirectory() ? `dir ${sha(this.#listing(p, written).join('\n'))}` : this.#content(p, st, ct);
    if (kind === 'list') return st.isDirectory() ? sha(this.#listing(p, written).join('\n')) : 'not a directory';
    if (kind === 'tree' || kind === 'tree-list') {
      const h = crypto.createHash('sha256');
      const walk = (d, prefix) => {
        const s = this.#stat(d);
        if (!s) { h.update(`${prefix}\0absent\0`); return; }
        if (!s.isDirectory()) { h.update(`${prefix}\0${kind === 'tree' ? this.#content(d, s, ct) : 'file'}\0`); return; }
        ct.max = Math.max(ct.max, Number(s.ctimeNs / 1000000n));
        for (const name of fs.readdirSync(d).sort()) {
          const q = path.join(d, name);
          if (SKIP_NAMES.has(name) || written(q, name) || (kind === 'tree-list' && LIST_SKIP.has(name)) || !this.inRepo(q)) continue;
          walk(q, `${prefix}/${name}`);
        }
      };
      walk(p, '.');
      return h.digest('hex');
    }
    throw new Error(`check-stamps: unknown input kind ${kind}`);
  }
  version(exe) {
    if (!this.versions.has(exe)) {
      const st = this.#stat(exe);
      const key = st ? `version:${st.size}:${st.mtimeNs}` : null;
      const c = key && this.cache.get(exe);
      let v = c?.k === key ? c.h : null;
      if (!v) {
        const r = spawnSync(exe, ['--version'], { encoding: 'utf8', timeout: 30000 });
        v = r.status === 0 ? r.stdout.trim() : `unknown (${r.error?.message ?? `exit ${r.status}`})`;
        if (key && r.status === 0) this.cache.set(exe, { k: key, h: v });
      }
      this.versions.set(exe, v);
    }
    return this.versions.get(exe);
  }

  // ---- the records
  file(name) { return path.join(this.dir, `${name.replace(/[^\w.+-]+/g, '_')}.json`); }
  /** { fresh, reason } for a suite with these settings */
  fresh(name, key) {
    let m;
    try { m = JSON.parse(fs.readFileSync(this.file(name), 'utf8')); } catch { return { fresh: false, reason: 'no record of a pass' }; }
    if (m.key !== key) {
      const was = m.settings ?? {};
      const diff = Object.keys({ ...was, ...this.lastSettings }).filter((k) => JSON.stringify(was[k]) !== JSON.stringify(this.lastSettings?.[k]));
      return { fresh: false, reason: `settings changed since the last pass${diff.length ? ` (${diff.join(', ')})` : ''}` };
    }
    const changed = [];
    for (const [kind, r, h] of m.inputs) {
      let now;
      try { now = this.hash([kind, r]); } catch (e) { now = `error ${e.message}`; }
      if (now !== h) { changed.push(r || '.'); if (changed.length >= 3) break; }
    }
    if (changed.length) return { fresh: false, reason: `changed since the last pass: ${changed.join(', ')}${changed.length >= 3 ? ', ...' : ''}` };
    return { fresh: true, reason: `inputs unchanged since the pass of ${m.passed} (${m.inputs.length} inputs)`, manifest: m };
  }
  /** the key over a suite's settings (kept in this.lastSettings for fresh()'s message) */
  key(settings) { this.lastSettings = settings; return sha(JSON.stringify(settings)); }

  /** the inputs of a traced run: { inputs: [[kind, rel, readState]], untraceable: [reasons], written(p) } */
  collect(traceDir, execs) {
    const records = [];
    const files = new Set();
    for (const f of fs.readdirSync(traceDir)) {
      if (!f.endsWith('.jsonl')) continue;
      files.add(f.slice(0, -6));
      for (const line of fs.readFileSync(path.join(traceDir, f), 'utf8').split('\n')) {
        if (!line) continue;
        try { records.push(JSON.parse(line)); } catch { /* a line cut off by a kill: the rest of the file counts */ }
      }
    }
    const untraceable = [];
    if (!files.size) untraceable.push('no trace (the preload did not run)');
    const writes = new Set(), writeTrees = [];
    const seen = new Map(); // `${kind}\0${abs}` -> first read state
    const extra = [];
    for (const [kind, p, x] of records) {
      if (kind === 'write') writes.add(p);
      else if (kind === 'write-tree') writeTrees.push(p + path.sep), writes.add(p);
      else if (kind === 'untraceable') untraceable.push(p);
      else if (kind === 'worker') { if (!files.has(p)) untraceable.push(`a worker thread without a trace (${p})`); }
      else if (kind === 'start') { if (x.execPath) extra.push(['exe', x.execPath]); }
      else if (kind === 'exec') {
        if (x.node) { if (x.pid && !files.has(`${x.pid}-0`)) untraceable.push(`a Node child without a trace: ${x.exe} ${(x.args ?? []).join(' ').slice(0, 80)}`); continue; }
        const j = execs(x);
        if (j.untraceable) untraceable.push(j.untraceable);
        for (const i of j.inputs ?? []) extra.push(i);
      } else if (!seen.has(`${kind}\0${p}`)) seen.set(`${kind}\0${p}`, x);
    }
    const written = (p) => writes.has(p) || writeTrees.some((w) => p.startsWith(w));
    const out = new Map();
    const add = (kind, p, state) => {
      if (!this.inRepo(p) || written(p)) return;
      const r = this.rel(p);
      if (kind === 'stat' && out.has(`file\0${r}`)) return;
      if (kind === 'file') out.delete(`stat\0${r}`);
      if (!out.has(`${kind}\0${r}`)) out.set(`${kind}\0${r}`, [kind, r, state]);
    };
    for (const [k, state] of seen) { const [kind, p] = k.split('\0'); if (kind !== 'stat' || !out.has(`file\0${this.rel(p)}`)) add(kind, p, state); }
    for (const [kind, p] of extra) {
      if (kind === 'chrome' || kind === 'exe') { out.set(`${kind}\0${p}`, [kind, p.startsWith(this.root + path.sep) ? this.rel(p) : path.relative(this.root, p)]); continue; }
      add(kind, p);
    }
    return { inputs: [...out.values()], untraceable: [...new Set(untraceable)], written: (p) => written(p) };
  }

  /** judges a shell command: the paths it names are inputs; a command other than Node and SHELL_SAFE is untraceable */
  shell(command, cwd, known) {
    const words = [];
    let cur = '', q = null, cmdStart = true, any = false;
    const push = () => { if (any) words.push({ w: cur, cmd: cmdStart }); if (any) cmdStart = false; cur = ''; any = false; };
    for (let i = 0; i < command.length; i++) {
      const ch = command[i];
      if (q) { if (ch === q) q = null; else if (ch === '\\' && q === '"') cur += command[++i]; else cur += ch; continue; }
      if (ch === '"' || ch === "'") { q = ch; any = true; continue; }
      if (ch === '\\') { cur += command[++i] ?? ''; any = true; continue; }
      if (/\s/.test(ch)) { push(); continue; }
      // a redirection (>, >>, 2>&1, <): its target is a path, not a command
      if (ch === '<' || ch === '>') { push(); while ('<>&'.includes(command[i + 1] ?? '') && command[i + 1]) i++; if (command[i] === '&') while (/[\d-]/.test(command[i + 1] ?? '')) i++; cmdStart = false; continue; }
      if ('|;&()`'.includes(ch)) { push(); cmdStart = true; continue; }
      if (ch === '$' && command[i + 1] === '(') { push(); cmdStart = true; i++; continue; }
      cur += ch; any = true;
    }
    push();
    const inputs = [];
    for (const { w, cmd } of words) {
      if (cmd && !/^[A-Za-z_]\w*=/.test(w)) {
        const exe = w.includes('/') ? path.resolve(cwd, w) : w;
        if (exe === process.execPath || path.basename(exe) === 'node' || SHELL_SAFE.has(w)) continue;
        const k = known(exe);
        if (!k) return { untraceable: `a shell command runs ${w}: ${command.slice(0, 100)}` };
        inputs.push(...k);
      }
      const p = path.resolve(cwd, w);
      if (w && this.inRepo(p) && fs.existsSync(p)) inputs.push([fs.statSync(p).isDirectory() ? 'tree' : 'file', p]);
    }
    return { inputs };
  }

  /** writes the record of a pass, unless something was untraceable or an input changed during the run */
  save(name, key, settings, collected, start, seconds) {
    if (collected.untraceable.length) return { saved: false, reason: `not traceable: ${collected.untraceable.slice(0, 3).join('; ')}` };
    const ct = { max: 0 };
    const inputs = [];
    for (const [kind, r, state] of collected.inputs) {
      const h = this.hash([kind, r], ct, collected.written);
      if (state !== undefined && (kind === 'file' || kind === 'stat')) {
        const p = this.abs(r);
        const s = fs.statSync(p, { throwIfNoEntry: false });
        const now = !s ? 'absent' : s.isDirectory() ? 'dir' : `${s.size}:${s.mtimeMs}`;
        if (now !== state && !(kind === 'stat' && state !== 'absent' && now !== 'absent')) return { saved: false, reason: `${r} changed while the suite ran` };
      }
      inputs.push([kind, r, h]);
    }
    if (ct.max > start) return { saved: false, reason: 'an input changed while the suite ran' };
    fs.mkdirSync(this.dir, { recursive: true });
    inputs.sort((a, b) => (a[1] < b[1] ? -1 : a[1] > b[1] ? 1 : a[0] < b[0] ? -1 : 1));
    fs.writeFileSync(this.file(name), JSON.stringify({ name, key, settings, passed: new Date().toISOString(), seconds, inputs }, null, 0).replace(/\],\[/g, '],\n['));
    return { saved: true, reason: `${inputs.length} inputs recorded` };
  }
}
