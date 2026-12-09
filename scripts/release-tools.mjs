#!/usr/bin/env node
// The Node parts of scripts/release.sh: the check of the API bundle (the tarball the API server is updated from) and small
// helpers that read JSON (gh, the cf CLI, the live site and API, check.sh's results). Nothing here changes anything: it reads
// files, standard input and the live site and API (GET only).
//
//   node scripts/release-tools.mjs verify-bundle TGZ --version V [--tables N] [--site-manifest FILE] [--wasm FILE]
//   node scripts/release-tools.mjs ci-green SHA                 (stdin: gh run list --json status,conclusion,headSha,url)
//   node scripts/release-tools.mjs cf-signed-in                 (stdin: cf auth whoami --json; prints only the verdict)
//   node scripts/release-tools.mjs cf-live-version-id           (stdin: cf workers deployments list --worker wuica)
//   node scripts/release-tools.mjs site-version URL             (the live page's VERSION, from js/app.js)
//   node scripts/release-tools.mjs site-build URL               (the live build id, from manifest.json)
//   node scripts/release-tools.mjs api-version URL              (prints "wuica server" from /api/version)
//   node scripts/release-tools.mjs wait-site URL BUILD SECONDS  (until manifest.json's version is BUILD)
//   node scripts/release-tools.mjs wait-api URL VERSION SECONDS (until /healthz is ok and /api/version reports VERSION twice)
//   node scripts/release-tools.mjs dist-legacy DIST LEGACY_JSON (the build lists the legacy files of the live build)
//   node scripts/release-tools.mjs tree-hash DIR                (sha256 over the names and contents of every file in DIR)
//   node scripts/release-tools.mjs gate-record DIR SHA WASM     (DIR holds a passed gate of scripts/release.sh on commit SHA,
//                                                                with the analyzer WASM as it is now)
//   node scripts/release-tools.mjs free-port                    (a free TCP port on 127.0.0.1)
//   node scripts/release-tools.mjs asset-tables MANIFEST        (the number of tables data/arch/*.json the asset lists)
//
// The exit status is 0 when the check holds (or the value was printed), 1 when it does not, 2 on a usage error.
import crypto from 'node:crypto';
import fs from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';

const sha = (b) => crypto.createHash('sha256').update(b).digest('hex');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---- a reader for (gzipped) tar archives: ustar, pax ('x', 'g') and GNU long names ('L', 'K') ---------------------------
// [{name, type: 'file'|'dir'|'symlink'|'hardlink'|'other', typeflag, linkname, size, data, pax: {key: value}}]
// pax holds the extended header records that applied to the entry (and the global ones), so a caller can see attributes
// that a plain listing does not show (macOS tar's LIBARCHIVE.xattr.* and SCHILY.* records).
export function readTar(buf) {
  const entries = [];
  const str = (b) => { const i = b.indexOf(0); return (i < 0 ? b : b.subarray(0, i)).toString('utf8'); };
  const num = (b) => {
    if (b[0] & 0x80) { let n = 0; for (let i = 1; i < b.length; i++) n = n * 256 + b[i]; return n; } // base-256
    const s = str(b).trim(); return s ? parseInt(s, 8) : 0;
  };
  const parsePax = (data) => {
    const out = {}; let i = 0;
    while (i < data.length) {
      const sp = data.indexOf(0x20, i); if (sp < 0) break;
      const len = parseInt(data.subarray(i, sp).toString('utf8'), 10); if (!(len > 0)) break;
      const rec = data.subarray(sp + 1, i + len - 1).toString('utf8'); const eq = rec.indexOf('=');
      if (eq > 0) out[rec.slice(0, eq)] = rec.slice(eq + 1);
      i += len;
    }
    return out;
  };
  let off = 0, global = {}, next = {}, longName = null, longLink = null;
  while (off + 512 <= buf.length) {
    const h = buf.subarray(off, off + 512);
    if (h.every((b) => b === 0)) break;
    const size = num(h.subarray(124, 136));
    const typeflag = String.fromCharCode(h[156] || 0x30);
    const magic = str(h.subarray(257, 263));
    const prefix = magic.startsWith('ustar') ? str(h.subarray(345, 500)) : '';
    let name = str(h.subarray(0, 100)); if (prefix) name = `${prefix}/${name}`;
    let linkname = str(h.subarray(157, 257));
    const data = buf.subarray(off + 512, off + 512 + size);
    off += 512 + Math.ceil(size / 512) * 512;
    if (typeflag === 'x') { Object.assign(next, parsePax(data)); continue; }
    if (typeflag === 'g') { Object.assign(global, parsePax(data)); continue; }
    if (typeflag === 'L') { longName = str(data); continue; }
    if (typeflag === 'K') { longLink = str(data); continue; }
    const pax = { ...global, ...next };
    if (longName !== null) name = longName;
    if (longLink !== null) linkname = longLink;
    if (pax.path !== undefined) name = pax.path;
    if (pax.linkpath !== undefined) linkname = pax.linkpath;
    const type = typeflag === '0' || typeflag === '7' ? 'file' : typeflag === '5' ? 'dir' : typeflag === '2' ? 'symlink' : typeflag === '1' ? 'hardlink' : 'other';
    entries.push({ name, type, typeflag, linkname, size: type === 'file' ? Number(pax.size ?? size) : 0, data: type === 'file' ? data : null, pax });
    next = {}; longName = null; longLink = null;
  }
  return entries;
}

// ---- the API bundle ------------------------------------------------------------------------------------------------
// What the bundle must hold (server/deploy/README.md; scripts/release.sh stages it): the npm package's files and the server's,
// with the server's production dependencies installed and the package linked as server/node_modules/wuica ->
// ../../packages/wuica (the lock file's file: dependency).
export const PACKAGE_ITEMS = ['package.json', 'package-lock.json', 'lib', 'bin', 'dist', 'index.d.ts', 'LICENSE', 'licenses', 'README.md'];
export const SERVER_ITEMS = ['package.json', 'package-lock.json', 'lib', 'bin', 'deploy', 'node_modules'];
// pax records a plain archive may have (long names, large or precise values); anything else (extended attributes, ACLs,
// file flags: LIBARCHIVE.xattr.*, SCHILY.xattr.*, SCHILY.acl.*, SCHILY.fflags) is macOS metadata that GNU tar on the VM
// warns about and that does not belong on the server
const PAX_OK = new Set(['path', 'linkpath', 'size', 'uid', 'gid', 'uname', 'gname', 'mtime', 'atime', 'ctime', 'charset', 'comment', 'hdrcharset']);

// {problems: [text], notes: [text], checks: n}
export function verifyBundle(tgz, { version, tables = null, siteManifest = null, wasm = null } = {}) {
  const problems = [], notes = [];
  let checks = 0;
  const check = (cond, what) => { checks++; if (!cond) problems.push(what); return cond; };
  let entries;
  try { entries = readTar(zlib.gunzipSync(tgz)); } catch (e) { return { problems: [`not a gzipped tar archive: ${e.message}`], notes, checks: 1 }; }
  const norm = (n) => n.replace(/^\.\//, '').replace(/\/+$/, '');
  const byName = new Map();
  for (const e of entries) {
    const n = norm(e.name);
    check(!byName.has(n), `${n}: in the archive twice`);
    byName.set(n, e);
  }
  const names = [...byName.keys()];
  // where things are
  for (const n of names) {
    const e = byName.get(n);
    check(n !== '' && !n.startsWith('/') && !n.split('/').includes('..'), `${e.name}: not a relative path inside the bundle`);
    check(n === 'packages' || n === 'packages/wuica' || n.startsWith('packages/wuica/') || n === 'server' || n.startsWith('server/'), `${n}: outside packages/wuica/ and server/`);
    const base = path.posix.basename(n);
    check(!base.startsWith('._'), `${n}: an AppleDouble file (._*: macOS tar without COPYFILE_DISABLE=1)`);
    check(base !== '.DS_Store', `${n}: a .DS_Store file`);
    const extra = Object.keys(e.pax).filter((k) => !PAX_OK.has(k));
    check(!extra.length, `${n}: extended header records ${extra.join(', ')} (macOS metadata: pack with --no-xattrs --no-mac-metadata)`);
    check(e.type !== 'hardlink' && e.type !== 'other', `${n}: an entry of type '${e.typeflag}' (only files, directories and symbolic links)`);
    if (e.type === 'symlink') {
      const target = path.posix.normalize(path.posix.join(path.posix.dirname(n), e.linkname));
      check(!e.linkname.startsWith('/') && (target.startsWith('packages/wuica') || target.startsWith('server/')), `${n}: a symbolic link out of the bundle (-> ${e.linkname})`);
      check(n === 'server/node_modules/wuica' || n.startsWith('server/node_modules/'), `${n}: a symbolic link outside server/node_modules`);
    }
  }
  const top = (dir) => new Set(names.filter((n) => n.startsWith(`${dir}/`)).map((n) => n.slice(dir.length + 1).split('/')[0]));
  const items = [['packages/wuica', PACKAGE_ITEMS], ['server', SERVER_ITEMS]];
  for (const [dir, want] of items) {
    const have = top(dir);
    for (const w of want) check(have.has(w), `${dir}/${w}: missing`);
    for (const h of have) check(want.includes(h), `${dir}/${h}: not part of the bundle (it holds ${want.join(', ')})`);
  }
  for (const d of ['packages/wuica/lib', 'packages/wuica/bin', 'packages/wuica/dist', 'packages/wuica/licenses', 'server/lib', 'server/bin', 'server/deploy']) {
    check(names.some((n) => n.startsWith(`${d}/`) && byName.get(n).type === 'file'), `${d}/: no files in it`);
  }
  const link = byName.get('server/node_modules/wuica');
  check(link?.type === 'symlink' && link.linkname === '../../packages/wuica', `server/node_modules/wuica: must be a symbolic link to ../../packages/wuica (is ${link ? `${link.type}${link.linkname ? ` -> ${link.linkname}` : ''}` : 'missing'})`);
  const json = (n) => { const e = byName.get(n); if (e?.type !== 'file') return null; try { return JSON.parse(e.data.toString('utf8')); } catch { return null; } };
  // the version
  const pkg = json('packages/wuica/package.json'), srv = json('server/package.json'), lock = json('server/package-lock.json'), pkgLock = json('packages/wuica/package-lock.json');
  check(pkg?.version === version, `packages/wuica/package.json: version ${pkg?.version}, expected ${version}`);
  check(pkgLock?.version === version, `packages/wuica/package-lock.json: version ${pkgLock?.version}, expected ${version}`);
  check(srv?.version === version, `server/package.json: version ${srv?.version}, expected ${version}`);
  check(lock?.version === version, `server/package-lock.json: version ${lock?.version}, expected ${version}`);
  check(lock?.packages?.['../packages/wuica']?.version === version, `server/package-lock.json (../packages/wuica): version ${lock?.packages?.['../packages/wuica']?.version}, expected ${version}`);
  // the server's production dependencies, as its lock file has them (npm ci --omit=dev)
  if (lock?.packages) {
    let deps = 0;
    for (const [key, p] of Object.entries(lock.packages)) {
      if (!key.startsWith('node_modules/') || p.dev || p.optional || p.devOptional) continue;
      if (p.link) {
        const e = byName.get(`server/${key}`);
        check(e?.type === 'symlink', `server/${key}: the lock file's link (-> ${p.resolved}) is missing`);
        continue;
      }
      deps++;
      const got = json(`server/${key}/package.json`);
      check(got?.version === p.version, `server/${key}: version ${got?.version ?? '(missing)'}, the lock file has ${p.version}`);
    }
    for (const d of Object.keys(srv?.dependencies ?? {})) check(!!lock.packages[`node_modules/${d}`], `server/package-lock.json: no node_modules/${d}`);
    notes.push(`server: ${deps} installed packages, as in server/package-lock.json`);
  }
  // the package's dist: every file of its manifest, brotli, the size and sha256 the manifest gives
  const man = json('packages/wuica/dist/manifest.json');
  if (check(!!man?.files, 'packages/wuica/dist/manifest.json: missing or without files')) {
    const listed = new Set(['manifest.json']);
    for (const [name, want] of Object.entries(man.files)) {
      const n = `packages/wuica/dist/${name}.br`; listed.add(`${name}.br`);
      const e = byName.get(n);
      if (!check(e?.type === 'file', `${n}: missing`)) continue;
      let raw = null;
      try { raw = zlib.brotliDecompressSync(e.data); } catch (err) { check(false, `${n}: not brotli (${err.message})`); continue; }
      check(raw.length === want.size && sha(raw) === want.sha256, `${n}: not the file dist/manifest.json describes (size or sha256)`);
    }
    for (const n of names.filter((x) => x.startsWith('packages/wuica/dist/') && byName.get(x).type === 'file')) {
      check(listed.has(n.slice('packages/wuica/dist/'.length)), `${n}: not listed in dist/manifest.json`);
    }
    const tableNames = Object.keys(man.files).filter((n) => /^data\/arch\/[^/]+\.bin$/.test(n)).map((n) => n.slice('data/arch/'.length, -'.bin'.length)).sort();
    if (tables !== null) check(tableNames.length === tables, `packages/wuica/dist: ${tableNames.length} tables, expected ${tables}`);
    else check(tableNames.length > 0, 'packages/wuica/dist: no tables');
    check(!!man.files['wuica_wasm.wasm'] && !!man.files['data/uarch.json'], 'packages/wuica/dist/manifest.json: no wuica_wasm.wasm or data/uarch.json');
    notes.push(`packages/wuica/dist: ${Object.keys(man.files).length} files, ${tableNames.length} tables (${tableNames.join(' ')})`);
    // the same analyzer, configurations and tables as the site's build
    if (siteManifest) {
      const site = siteManifest;
      check(site.engine?.['wuica_wasm.wasm']?.sha256 === man.files['wuica_wasm.wasm']?.sha256, 'the analyzer differs from the site build\'s (web/dist/manifest.json engine wuica_wasm.wasm)');
      check(site.engine?.['data/uarch.json']?.sha256 === man.files['data/uarch.json']?.sha256, 'data/uarch.json differs from the site build\'s');
      check(JSON.stringify([...(site.tables ?? [])].sort()) === JSON.stringify(tableNames), `the tables differ from the site build's (${(site.tables ?? []).join(' ')})`);
    }
    if (wasm) check(sha(wasm) === man.files['wuica_wasm.wasm']?.sha256, 'the analyzer is not the one built in this tree (target/wasm32-unknown-unknown/release/wuica_wasm.wasm)');
  }
  const files = entries.filter((e) => e.type === 'file').length;
  notes.unshift(`${entries.length} entries, ${files} files, ${entries.filter((e) => e.type === 'symlink').length} symbolic links`);
  return { problems, notes, checks };
}

// ---- helpers for the shell script -------------------------------------------------------------------------------------
const stdin = () => fs.readFileSync(0, 'utf8');
const fetchT = (url, init = {}, ms = 20000) => fetch(url, { cache: 'no-store', ...init, signal: AbortSignal.timeout(ms) });
async function getText(url) { const r = await fetchT(url); if (!r.ok) throw new Error(`GET ${url}: HTTP ${r.status}`); return r.text(); }
async function getJson(url) { return JSON.parse(await getText(url)); }

export function treeHash(dir) {
  const walk = (d) => fs.readdirSync(path.join(dir, d), { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(path.posix.join(d, e.name)) : [path.posix.join(d, e.name)]));
  const files = walk('').sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
  return sha(files.map((f) => `${sha(fs.readFileSync(path.join(dir, f)))}  ${f}\n`).join(''));
}

// a gate that scripts/release.sh ran: DIR/gate.status 0, DIR/gate.commit SHA, DIR/gate.log starting with the gate's command,
// DIR/gate.results.json (check.sh's results.json, copied right after the gate) with mode full and every suite passed, and
// DIR/gate.wasm.sha256 the sha256 of the analyzer the gate built and tested, which must be the analyzer in the tree now
// (the site and the package only copy it: a build of another commit in between would otherwise ship untested)
export function gateRecord(dir, commit, wasmSha256) {
  const read = (f) => { try { return fs.readFileSync(path.join(dir, f), 'utf8'); } catch { return null; } };
  const problems = [];
  if (read('gate.status')?.trim() !== '0') problems.push(`${dir}/gate.status is not 0`);
  if (read('gate.commit')?.trim() !== commit) problems.push(`${dir}/gate.commit is not ${commit}`);
  const w = read('gate.wasm.sha256')?.trim();
  if (!w || w !== wasmSha256) problems.push(`${dir}/gate.wasm.sha256 is ${w || 'missing'}: the analyzer in the tree (${wasmSha256 ?? 'missing'}) is not the one the gate tested`);
  const first = read('gate.log')?.split('\n')[0] ?? '';
  if (!/^\$ env CI=true WUICA_TEST_SCROLLBARS=15 \S*scripts\/check\.sh full --no-skip$/.test(first)) problems.push(`${dir}/gate.log is not the log of the gate (first line: ${first || '(none)'})`);
  let r = null;
  try { r = JSON.parse(read('gate.results.json') ?? ''); } catch { problems.push(`${dir}/gate.results.json is missing or not JSON`); }
  if (r) {
    if (r.mode !== 'full' || r.ok !== true) problems.push(`${dir}/gate.results.json: mode ${r.mode}, ok ${r.ok}`);
    const bad = (r.suites ?? []).filter((s) => s.status !== 'pass' || s.upToDate);
    if (!(r.suites ?? []).length || bad.length) problems.push(`${dir}/gate.results.json: ${bad.length} suites not run and passed (${bad.map((s) => s.name).slice(0, 5).join(', ')})`);
  }
  return problems;
}

async function main(argv) {
  const [cmd, ...args] = argv;
  const opt = (name) => { const i = args.indexOf(name); return i >= 0 ? args[i + 1] : null; };
  const usage = (m) => { console.error(`release-tools: ${m}`); process.exit(2); };
  switch (cmd) {
    case 'verify-bundle': {
      const file = args[0], version = opt('--version');
      if (!file || !version) usage('verify-bundle TGZ --version V [--tables N] [--site-manifest FILE] [--wasm FILE]');
      const site = opt('--site-manifest'), wasm = opt('--wasm'), tables = opt('--tables');
      const r = verifyBundle(fs.readFileSync(file), {
        version, tables: tables === null ? null : Number(tables),
        siteManifest: site ? JSON.parse(fs.readFileSync(site, 'utf8')) : null, wasm: wasm ? fs.readFileSync(wasm) : null,
      });
      for (const n of r.notes) console.log(`  ${n}`);
      for (const p of r.problems) console.log(`FAIL  ${p}`);
      console.log(`${r.checks} bundle checks, ${r.problems.length} failed`);
      return r.problems.length ? 1 : 0;
    }
    case 'ci-green': {
      const commit = args[0]; if (!commit) usage('ci-green SHA');
      let runs; try { runs = JSON.parse(stdin()); } catch (e) { console.log(`gh's output is not JSON: ${e.message}`); return 1; }
      const mine = runs.filter((r) => r.headSha === commit);
      const ok = mine.find((r) => r.status === 'completed' && r.conclusion === 'success');
      if (ok) { console.log(`CI passed for ${commit.slice(0, 12)}: ${ok.url ?? ''}`); return 0; }
      console.log(mine.length ? `no successful CI run for ${commit.slice(0, 12)} (${mine.map((r) => `${r.status}/${r.conclusion || '-'}`).join(', ')})` : `no CI run for ${commit.slice(0, 12)}`);
      return 1;
    }
    case 'cf-signed-in': {
      // only the verdict: the output names the account (email, account ids)
      let j = null; try { j = JSON.parse(stdin()); } catch { /* not signed in, or not JSON */ }
      const ok = j?.authenticated === true && j?.tokenValid !== false;
      console.log(ok ? 'signed in' : 'not signed in');
      return ok ? 0 : 1;
    }
    case 'cf-live-version-id': {
      // the Worker version that serves all traffic now (the first deployment, at 100 %); prints only its id and date
      let j = null; try { j = JSON.parse(stdin()); } catch { /* */ }
      const d = j?.deployments?.[0];
      const v = d?.versions?.length === 1 && d.versions[0].percentage === 100 ? d.versions[0].version_id : null;
      if (!v || !/^[0-9a-f-]{36}$/.test(v)) { console.error('no deployment with one version at 100 %'); return 1; }
      console.log(`${v} ${d.created_on ?? ''}`.trim());
      return 0;
    }
    case 'site-version': {
      const site = (args[0] ?? '').replace(/\/$/, ''); if (!site) usage('site-version URL');
      const m = /^const VERSION = '([^']+)';/m.exec(await getText(`${site}/js/app.js`));
      if (!m) { console.error(`${site}/js/app.js: no VERSION`); return 1; }
      console.log(m[1]); return 0;
    }
    case 'site-build': {
      const site = (args[0] ?? '').replace(/\/$/, ''); if (!site) usage('site-build URL');
      const m = await getJson(`${site}/manifest.json`);
      if (!/^[0-9a-f]{12}$/.test(m.version ?? '')) { console.error(`${site}/manifest.json: no build id`); return 1; }
      console.log(m.version); return 0;
    }
    case 'api-version': {
      const api = (args[0] ?? '').replace(/\/$/, ''); if (!api) usage('api-version URL');
      const v = await getJson(`${api}/api/version`);
      console.log(`${v.wuica} ${v.server}`); return 0;
    }
    case 'wait-site': {
      const [url, build, secs] = args; if (!url || !build) usage('wait-site URL BUILD SECONDS');
      const site = url.replace(/\/$/, ''), end = Date.now() + Number(secs ?? 120) * 1000;
      let last = '';
      for (;;) {
        try { last = (await getJson(`${site}/manifest.json`)).version; } catch (e) { last = e.message; }
        if (last === build) { console.log(`${site}: build ${build}`); return 0; }
        if (Date.now() > end) { console.log(`${site}: build ${last}, expected ${build}`); return 1; }
        await sleep(5000);
      }
    }
    case 'wait-api': {
      const [url, version, secs] = args; if (!url || !version) usage('wait-api URL VERSION SECONDS');
      const api = url.replace(/\/$/, ''), end = Date.now() + Number(secs ?? 60) * 1000;
      let last = '', good = 0;
      for (;;) {
        try {
          const h = await getJson(`${api}/healthz`), v = await getJson(`${api}/api/version`);
          last = `healthz ${JSON.stringify(h)}, wuica ${v.wuica}, server ${v.server}`;
          good = h.ok === true && v.wuica === version && v.server === version ? good + 1 : 0;
        } catch (e) { last = e.message; good = 0; }
        // twice in a row: a request can reach the old process while the restart is under way
        if (good >= 2) { console.log(`${api}: ${last}`); return 0; }
        if (Date.now() > end) { console.log(`${api}: ${last}; expected ${version}`); return 1; }
        await sleep(good ? 1000 : 3000);
      }
    }
    case 'dist-legacy': {
      const [dist, legacyJson] = args; if (!dist || !legacyJson) usage('dist-legacy DIST LEGACY_JSON');
      const m = JSON.parse(fs.readFileSync(path.join(dist, 'manifest.json'), 'utf8'));
      const l = JSON.parse(fs.readFileSync(legacyJson, 'utf8'));
      const n = Object.keys(m.legacy ?? {}).length, want = Object.keys(l.files ?? {}).length;
      const ok = n > 0 && n === want && m.legacyOf === String(l.version ?? '');
      console.log(`web/dist: build ${m.version}, ${n} legacy files of build ${m.legacyOf ?? '-'} (fetched: ${want} of build ${l.version})`);
      return ok ? 0 : 1;
    }
    case 'tree-hash': { if (!args[0]) usage('tree-hash DIR'); console.log(treeHash(args[0])); return 0; }
    case 'gate-record': {
      const [dir, commit, wasm] = args; if (!dir || !commit || !wasm) usage('gate-record DIR SHA WASM');
      let w = null; try { w = sha(fs.readFileSync(wasm)); } catch { /* missing: refused below */ }
      const p = gateRecord(dir, commit, w);
      for (const x of p) console.log(x);
      return p.length ? 1 : 0;
    }
    case 'free-port': {
      const port = await new Promise((ok, fail) => { const s = net.createServer(); s.on('error', fail); s.listen(0, '127.0.0.1', () => { const p = s.address().port; s.close(() => ok(p)); }); });
      console.log(port); return 0;
    }
    case 'asset-tables': {
      if (!args[0]) usage('asset-tables MANIFEST');
      const n = fs.readFileSync(args[0], 'utf8').split('\n').filter((l) => /\s\*?data\/arch\/[^/]+\.json$/.test(l)).length;
      console.log(n); return n > 0 ? 0 : 1;
    }
    default: usage(`unknown command ${cmd ?? '(none)'}`);
  }
  return 2;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).then((code) => process.exit(code), (e) => { console.error(`release-tools: ${e.message}`); process.exit(1); });
}
