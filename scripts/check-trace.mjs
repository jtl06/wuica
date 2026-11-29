// The input tracer of scripts/check.mjs: a preload (node --import) that records which files a suite's Node processes read,
// so that the check can skip the suite while none of them changed (see scripts/check-stamps.mjs and docs/PORTING.md,
// "Checks"). check.mjs sets it in NODE_OPTIONS, so child Node processes (node --test runs one per file) load it too, and
// Node loads it in every worker thread.
//
// Each process and thread appends one JSON array per new record to $WUICA_TRACE_DIR/<pid>-<thread>.jsonl, at once (a
// process that is killed loses nothing it recorded). Records ([kind, path, extra]):
//   start     its Node version, executable, arguments, working directory, parent pid
//   file      a file read (fs reads and opens for reading, module loads, the package.json files that decide how a module
//             loads), with its size and modification time at the first read ('absent' if it did not exist)
//   stat      a file or directory whose existence, type or size was looked at (stat, exists, access, realpath, readlink)
//   list      a directory listing (readdir, opendir; 'tree-list' if recursive, or the files `node --test` would find)
//   tree      a directory copied as a whole (fs.cp): every file below it is an input
//   write     a path this process wrote, made or removed ('write-tree': everything below it): not an input
//   exec      a child process (or a program this process replaced itself with, process.execve): the executable, its
//             arguments and working directory, whether it is Node (then it was given this preload) or a shell command, and
//             its pid when known
//   worker    a worker thread that came online (its thread id: its own trace file must exist)
//   untraceable  something the tracer cannot follow (the suite then always runs)
// Node 22.15 and later (module.registerHooks, for the module loads that bypass the public fs functions); on an older Node
// the preload records 'untraceable' and the suite always runs.
import childProcess from 'node:child_process';
import fs from 'node:fs';
import module from 'node:module';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import workerThreads from 'node:worker_threads';

const DIR = process.env.WUICA_TRACE_DIR;
if (DIR) {
  const o = { openSync: fs.openSync, writeSync: fs.writeSync, statSync: fs.statSync, readFileSync: fs.readFileSync };
  const fd = o.openSync(path.join(DIR, `${process.pid}-${workerThreads.threadId}.jsonl`), 'a');
  const put = (r) => { try { o.writeSync(fd, JSON.stringify(r) + '\n'); } catch { /* the folder is gone: the run is over */ } };
  const seen = new Set();
  const once = (kind, p, extra) => { const k = `${kind}\0${p}`; if (seen.has(k)) return; seen.add(k); put(extra === undefined ? [kind, p] : [kind, p, extra]); };
  const toPath = (p) => {
    if (p instanceof URL) return p.protocol === 'file:' ? fileURLToPath(p) : null;
    if (Buffer.isBuffer(p)) p = p.toString();
    if (typeof p !== 'string') return null; // a file descriptor or handle: recorded when it was opened
    if (p.startsWith('file:')) { try { return fileURLToPath(p); } catch { return null; } }
    return path.resolve(p);
  };
  const state = (p) => { const s = o.statSync(p, { throwIfNoEntry: false }); return !s ? 'absent' : s.isDirectory() ? 'dir' : `${s.size}:${s.mtimeMs}`; };
  const rec = {
    file: (x) => { const p = toPath(x); if (p && !seen.has(`file\0${p}`)) once('file', p, state(p)); },
    stat: (x) => { const p = toPath(x); if (p && !seen.has(`stat\0${p}`)) once('stat', p, state(p)); },
    list: (x, opts) => { const p = toPath(x); if (p) once(opts && typeof opts === 'object' && opts.recursive ? 'tree-list' : 'list', p); },
    tree: (x) => { const p = toPath(x); if (p) once('tree', p); },
    write: (x) => { const p = toPath(x); if (p) once('write', p); },
    writeTree: (x) => { const p = toPath(x); if (p) once('write-tree', p); },
  };
  put(['start', process.cwd(), { pid: process.pid, ppid: process.ppid, thread: workerThreads.threadId, node: process.version, execPath: process.execPath, argv: process.argv, execArgv: process.execArgv }]);

  // ---- fs: every public function that takes a path, in its sync, callback and promise forms
  const wrap = (obj, name, before, after) => {
    const orig = obj?.[name];
    if (typeof orig !== 'function' || orig.__traced) return;
    const f = function (...a) {
      try { before?.(a); } catch { /* recording never breaks the call */ }
      const r = orig.apply(this, a);
      if (after) { try { after(a, r); } catch { /* as above */ } }
      return r;
    };
    for (const k of Reflect.ownKeys(orig)) if (!['length', 'name', 'prototype', 'arguments', 'caller'].includes(k)) Object.defineProperty(f, k, Object.getOwnPropertyDescriptor(orig, k));
    f.__traced = true;
    obj[name] = f;
  };
  const writeFlags = (flags) => {
    if (typeof flags === 'number') return (flags & 3) === fs.constants.O_WRONLY || !!(flags & fs.constants.O_TRUNC);
    return typeof flags === 'string' && /^[wa]/.test(flags);
  };
  const newDir = (p) => { const q = toPath(p); return q && !o.statSync(q, { throwIfNoEntry: false }); };
  const P = fs.promises;
  for (const obj of [fs, P]) {
    const sfx = obj === fs ? ['Sync', ''] : [''];
    for (const s of sfx) {
      wrap(obj, `readFile${s}`, (a) => rec.file(a[0]));
      wrap(obj, `open${s}`, (a) => (writeFlags(a[1]) ? rec.write(a[0]) : rec.file(a[0])));
      wrap(obj, `copyFile${s}`, (a) => { rec.file(a[0]); rec.write(a[1]); });
      wrap(obj, `cp${s}`, (a) => { rec.tree(a[0]); rec.writeTree(a[1]); });
      wrap(obj, `readdir${s}`, (a) => rec.list(a[0], a[1]));
      wrap(obj, `opendir${s}`, (a) => rec.list(a[0], a[1]));
      for (const n of ['stat', 'lstat', 'access', 'realpath', 'readlink', 'exists']) wrap(obj, `${n}${s}`, (a) => rec.stat(a[0]));
      for (const n of ['writeFile', 'appendFile', 'truncate', 'utimes', 'lutimes', 'chmod', 'lchmod', 'chown', 'lchown', 'unlink', 'link']) wrap(obj, `${n}${s}`, (a) => rec.write(n === 'link' ? a[1] : a[0]));
      wrap(obj, `symlink${s}`, (a) => rec.write(a[1]));
      wrap(obj, `rename${s}`, (a) => { rec.writeTree(a[0]); rec.writeTree(a[1]); });
      for (const n of ['rm', 'rmdir']) wrap(obj, `${n}${s}`, (a) => rec.writeTree(a[0]));
      wrap(obj, `mkdir${s}`, (a) => { if (newDir(a[0])) rec.writeTree(a[0]); });
      // (a new temporary folder: its name is known only afterwards; the callback form is rare and lives in the OS's
      // temporary folder, which is not an input anyway)
      wrap(obj, `mkdtemp${s}`, null, (a, r) => { if (typeof r === 'string') rec.writeTree(r); });
      for (const n of ['glob']) wrap(obj, `${n}${s}`, () => put(['untraceable', `fs.${n}${s}`]));
    }
  }
  wrap(fs, 'realpathSync', (a) => rec.stat(a[0]));
  if (fs.realpathSync.native && !fs.realpathSync.native.__traced) wrap(fs.realpathSync, 'native', (a) => rec.stat(a[0]));
  if (fs.realpath.native && !fs.realpath.native.__traced) wrap(fs.realpath, 'native', (a) => rec.stat(a[0]));
  wrap(fs, 'createReadStream', (a) => rec.file(a[0]));
  wrap(fs, 'createWriteStream', (a) => rec.write(a[0]));

  // ---- module loads (they read files without the public fs functions) and the package.json files that decide them
  const pkgDirs = new Set();
  const pkgChain = (file) => {
    for (let d = path.dirname(file); !pkgDirs.has(d); d = path.dirname(d)) {
      pkgDirs.add(d);
      rec.file(path.join(d, 'package.json'));
      if (path.dirname(d) === d) break;
    }
  };
  const isBare = (s) => !/^(\.|\/|node:|file:|data:|[a-z]+:)/i.test(s) && !module.isBuiltin(s);
  if (typeof module.registerHooks === 'function') {
    module.registerHooks({
      resolve(specifier, context, next) {
        let r;
        try { r = next(specifier, context); } catch (e) {
          // a module that could not be found: if it appears, the outcome changes
          if (context.parentURL?.startsWith('file:') && !isBare(specifier)) { try { rec.stat(new URL(specifier, context.parentURL)); } catch { /* not a path */ } } else put(['untraceable', `unresolved import '${specifier}'`]);
          throw e;
        }
        // a bare name is looked up in node_modules from the importing file upwards: a package that appears nearer wins
        if (isBare(specifier) && context.parentURL?.startsWith('file:') && r.url?.startsWith('file:')) {
          const name = specifier.startsWith('@') ? specifier.split('/').slice(0, 2).join('/') : specifier.split('/')[0];
          const found = fileURLToPath(r.url);
          for (let d = path.dirname(fileURLToPath(context.parentURL)); ; d = path.dirname(d)) {
            const cand = path.join(d, 'node_modules', name);
            rec.stat(cand);
            if (found.startsWith(cand + path.sep) || path.dirname(d) === d) break;
          }
        }
        return r;
      },
      load(url, context, next) {
        if (url.startsWith('file:')) { const p = fileURLToPath(url); rec.file(p); pkgChain(p); }
        return next(url, context);
      },
    });
  } else {
    put(['untraceable', `no module.registerHooks in Node ${process.version} (needs 22.15 or later)`]);
  }
  // `node --test` finds its files by listing the directory itself, and its own process does not load this preload (only
  // the processes it starts for the test files do, which it marks with NODE_TEST_CONTEXT; with --test-isolation=none the
  // tests run in its process, which then does): the files below the working directory are an input of every test file
  if ((process.env.NODE_TEST_CONTEXT || process.execArgv.includes('--test')) && workerThreads.isMainThread) once('tree-list', process.cwd());

  // ---- child processes: a Node child gets this preload (its environment is completed if the caller replaced it);
  // anything else is recorded for check.mjs to judge
  const options = (a) => {
    // (cmd, [args], [options], [callback]): the options are the first plain object after the command
    for (let i = 1; i < a.length; i++) if (a[i] && typeof a[i] === 'object' && !Array.isArray(a[i])) return i;
    return -1;
  };
  const NODE_OPTIONS = process.env.NODE_OPTIONS ?? '';
  const withTrace = (env) => {
    const e = { ...env };
    if (!String(e.NODE_OPTIONS ?? '').includes(process.env.WUICA_TRACE_PRELOAD)) e.NODE_OPTIONS = `${e.NODE_OPTIONS ? e.NODE_OPTIONS + ' ' : ''}${NODE_OPTIONS}`;
    e.WUICA_TRACE_DIR = DIR;
    e.WUICA_TRACE_PRELOAD = process.env.WUICA_TRACE_PRELOAD;
    return e;
  };
  const which = (cmd, env) => {
    if (cmd.includes('/')) return path.resolve(cmd);
    for (const d of String(env?.PATH ?? process.env.PATH ?? '').split(path.delimiter)) {
      const p = path.join(d || '.', cmd);
      try { if (o.statSync(p).isFile()) return p; } catch { /* next */ }
    }
    return cmd;
  };
  const nodeShebang = (file) => {
    try { const head = o.readFileSync(file, { encoding: 'latin1' }).slice(0, 200); return /^#!.*\bnode\b/.test(head); } catch { return false; }
  };
  const isNode = (exe) => exe === process.execPath || path.basename(exe) === 'node' || nodeShebang(exe);
  // spawn-like (cmd, args?, options?): shell when options.shell; exec-like (command string, options?): always a shell
  const child = (shellAlways) => (a) => {
    const oi = options(a);
    let opts = oi >= 0 ? a[oi] : null;
    const args = Array.isArray(a[1]) ? a[1].map(String) : [];
    const shell = shellAlways || !!opts?.shell;
    const cwd = opts?.cwd ? toPath(opts.cwd) : process.cwd();
    const exe = shell ? null : which(String(a[0]), opts?.env);
    const node = !shell && isNode(exe);
    // the child's environment: the caller's, or ours; it must carry the preload
    const env = withTrace(opts?.env ?? process.env);
    if (!opts) { opts = {}; if (oi < 0) { const at = Array.isArray(a[1]) ? 2 : 1; a.splice(at, 0, opts); } }
    opts.env = env;
    const r = { cwd, node, shell };
    if (shell) r.command = [String(a[0]), ...args].join(' '); else { r.exe = exe; r.args = args; }
    return r;
  };
  const record = (info, pid) => put(['exec', info.exe ?? info.command, { ...info, pid: pid ?? null }]);
  for (const [name, shellAlways, sync] of [['spawn', false, false], ['spawnSync', false, true], ['execFile', false, false], ['execFileSync', false, true], ['exec', true, false], ['execSync', true, true]]) {
    const orig = childProcess[name];
    childProcess[name] = function (...a) {
      let info = null;
      try { info = child(shellAlways)(a); } catch (e) { put(['untraceable', `child_process.${name}: ${e.message}`]); }
      const r = orig.apply(this, a);
      if (info) record(info, sync ? (typeof r === 'object' && r && 'pid' in r ? r.pid : null) : r?.pid);
      return r;
    };
  }
  // process.execve (Node 23.11+) replaces this process with another program, whose reads this preload no longer sees
  // (TypeScript 7's tsc.js runs its native compiler that way): recorded like a child process
  if (typeof process.execve === 'function') {
    const origExecve = process.execve;
    process.execve = function (file, args = [], env = process.env) {
      try {
        const exe = which(String(file), env);
        const node = isNode(exe);
        record({ exe, args: args.slice(1).map(String), cwd: process.cwd(), node, shell: false }, node ? process.pid : null);
        if (node) env = withTrace(env);
      } catch (e) { put(['untraceable', `process.execve: ${e.message}`]); }
      return origExecve.call(this, file, args, env);
    };
  }
  const origFork = childProcess.fork;
  childProcess.fork = function (modulePath, ...rest) {
    const a = [modulePath, ...rest];
    let oi = options(a);
    if (oi < 0) { a.splice(Array.isArray(a[1]) ? 2 : 1, 0, {}); oi = options(a); }
    a[oi].env = withTrace(a[oi].env ?? process.env);
    const r = origFork.apply(this, a);
    record({ exe: process.execPath, args: [String(toPath(modulePath))], cwd: a[oi].cwd ? toPath(a[oi].cwd) : process.cwd(), node: true, shell: false }, r?.pid);
    return r;
  };
  // ---- worker threads: each loads this preload itself; its trace file is checked for
  const OrigWorker = workerThreads.Worker;
  workerThreads.Worker = class extends OrigWorker {
    // (one that is terminated before it runs any code never writes a trace: only a worker that came online must have one)
    constructor(...a) { super(...a); const id = `${process.pid}-${this.threadId}`; this.once('online', () => put(['worker', id])); }
  };
  module.syncBuiltinESMExports();
}
