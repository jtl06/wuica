// The release script without production (scripts/release.sh, release-vm.sh, release-tools.mjs; docs/PORTING.md, "Releases"):
// - both shell scripts parse (bash -n); release.sh rejects bad arguments before it does anything (no run directory);
// - release-vm.sh --print shows the VM's commands in their order (unpack, owner, modes, the test on port 18787; the switch
//   keeps the old install as /opt/wuica.old-EPOCH and deletes nothing) and rejects bad arguments;
// - the bundle check (verify-bundle) passes a well-formed synthetic bundle and fails each fault it is meant to catch: a
//   ._* or .DS_Store entry, macOS extended attributes in pax headers, server/node_modules/wuica not a link to
//   ../../packages/wuica, a link out of the bundle, the wrong version, a missing dependency, a table too few, a damaged
//   dist file, an extra file, a path out of the bundle;
// - the readers of what gh and the cf CLI print (CI green for this commit; signed in, printing only the verdict, not the
//   account; the Worker version that serves the site) and of the record of a gate (--gate-log: the commit, the result,
//   every suite run, and the analyzer the gate tested).
// What it does not test: the real bundle (scripts/release.sh --dry-run builds, checks and starts it), and none of the
// changing steps (the deploy, the VM's install and switch), which only a release runs.
// Usage: node tests-js/web_release.mjs
import { spawnSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';
import { readTar, verifyBundle, gateRecord } from '../scripts/release-tools.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
let failed = 0, count = 0;
function check(cond, what, detail = '') { count++; if (!cond) { failed++; console.log(`FAIL ${what}${detail ? ': ' + detail : ''}`); } }
const sh = (args, opts = {}) => spawnSync('bash', args, { cwd: ROOT, encoding: 'utf8', ...opts });
const sha = (b) => crypto.createHash('sha256').update(b).digest('hex');

// ---- the shell scripts ----------------------------------------------------------------------------------------------
for (const f of ['scripts/release.sh', 'scripts/release-vm.sh']) {
  const r = sh(['-n', f]);
  check(r.status === 0, `bash -n ${f}`, r.stderr);
}
const release = (args) => sh(['scripts/release.sh', ...args]);
{
  const r = release(['--help']);
  check(r.status === 0 && /--dry-run/.test(r.stdout) && /--site-only/.test(r.stdout) && /--gate-log/.test(r.stdout) && /npm publish/.test(r.stdout), 'release.sh --help: the options and what it leaves to the person', r.stdout.slice(0, 200));
  check(!/^set -uo/m.test(r.stdout), 'release.sh --help: only the header');
}
const before = fs.existsSync(path.join(ROOT, 'target/release')) ? fs.readdirSync(path.join(ROOT, 'target/release')).join(',') : null;
for (const [args, what] of [
  [[], 'no VERSION'], [['1.2'], 'not MAJOR.MINOR.PATCH'], [['v1.2.3'], 'a leading v'], [['1.2.3', '--bogus'], 'an unknown option'],
  [['1.2.3', '4.5.6'], 'two versions'], [['1.2.3', '--site-only', '--api-only'], '--site-only with --api-only'],
  [['1.2.3', '--root', '/'], '--root without --dry-run'], [['1.2.3', '--gate-log'], '--gate-log without a file'],
  [['1.2.3', '--gate-log', 'target/x/check.log', '--dry-run'], '--gate-log of a file that is not a gate.log'],
  [['1.2.3', '--api-only', '--keep-previous'], '--keep-previous without the site'],
  [['1.2.3', '--dry-run', '--root', '/nonexistent-dir'], '--root of a missing directory'],
  [['1.2.3', '--dry-run', '--root', os.tmpdir()], '--root of a directory that is no checkout'],
]) {
  const r = release(args);
  check(r.status === 2 && /usage|release:/.test(r.stderr), `release.sh ${args.join(' ')}: refused (${what}), exit 2`, `exit ${r.status}: ${r.stderr.slice(0, 160)}`);
}
const after = fs.existsSync(path.join(ROOT, 'target/release')) ? fs.readdirSync(path.join(ROOT, 'target/release')).join(',') : null;
check(before === after, 'release.sh: a refused argument list makes no run directory', `${before} -> ${after}`);

// release-vm.sh --print: the commands, in order
const vm = (args) => sh(['scripts/release-vm.sh', ...args]);
const SUM = 'a'.repeat(64);
{
  const r = vm(['--print', 'install', '/tmp/wuica-api-1.2.3.tgz', SUM, '1.2.3']);
  const out = r.stdout;
  const order = [`${SUM}  /tmp/wuica-api-1.2.3.tgz' | sha256sum -c -`, 'sudo mkdir /opt/wuica.new', 'sudo tar -xzf /tmp/wuica-api-1.2.3.tgz -C /opt/wuica.new',
    'sudo chown -R root:root /opt/wuica.new', 'sudo chmod -R a+rX /opt/wuica.new',
    'sudo -u wuica env WUICA_HOST=127.0.0.1 WUICA_PORT=18787 WUICA_WORKERS=1 /usr/bin/node /opt/wuica.new/server/bin/wuica-server.js &',
    'curl -fsS http://127.0.0.1:18787/healthz', 'curl -fsS http://127.0.0.1:18787/api/version', 'http://127.0.0.1:18787/api/analyze/SKL', 'sudo kill'];
  const at = order.map((s) => out.indexOf(s));
  check(r.status === 0 && at.every((x, i) => x >= 0 && (i === 0 || x > at[i - 1])), 'release-vm.sh --print install: the steps in order', out);
  check(!/8787\/|systemctl|\bmv\b|rm -rf/.test(out.replace(/18787\//g, '')), 'release-vm.sh --print install: production untouched (no mv, no restart, no port 8787, no rm)', out);
}
{
  const r = vm(['--print', 'switch', '1.2.3', '1796783759']);
  const out = r.stdout;
  const order = ['sudo mv /opt/wuica /opt/wuica.old-1796783759', 'sudo mv /opt/wuica.new /opt/wuica', 'sudo systemctl restart wuica-api', 'curl -fsS http://127.0.0.1:8787/healthz', 'curl -fsS http://127.0.0.1:8787/api/version'];
  const at = order.map((s) => out.indexOf(s));
  check(r.status === 0 && at.every((x, i) => x >= 0 && (i === 0 || x > at[i - 1])), 'release-vm.sh --print switch: the steps in order', out);
  check(!/rm |daemon-reload|wuica-api\.service|cloudflared/.test(out), 'release-vm.sh --print switch: deletes nothing, leaves the unit and the tunnel alone', out);
}
for (const [args, what] of [
  [['--print', 'install', '/tmp/x.tgz', 'abc', '1.2.3'], 'a bad sha256'], [['--print', 'install', '/opt/x.tgz', SUM, '1.2.3'], 'a bundle outside /tmp'],
  [['--print', 'install', '/tmp/x.tgz', SUM, '1.2'], 'a bad version'], [['--print', 'switch', '1.2.3', 'now'], 'a bad epoch'],
  [['--print', 'switch', '1.2.3'], 'no epoch'], [['--print', 'check'], 'check with --print'], [['--print', 'rollback'], 'an unknown command'], [[], 'no command'],
]) {
  const r = vm(args);
  check(r.status === 2, `release-vm.sh ${args.join(' ')}: refused (${what}), exit 2`, `exit ${r.status}: ${r.stdout}${r.stderr}`);
}

// ---- the bundle check -------------------------------------------------------------------------------------------------
// a tar writer for the synthetic bundles: ustar entries, optionally a pax header before an entry
function tarHeader(name, { type = '0', size = 0, linkname = '', mode = 0o644 } = {}) {
  const h = Buffer.alloc(512);
  h.write(name.slice(0, 100), 0); h.write(mode.toString(8).padStart(7, '0') + '\0', 100); h.write('0000000\0', 108); h.write('0000000\0', 116);
  h.write(size.toString(8).padStart(11, '0') + '\0', 124); h.write('00000000000\0', 136); h.write(type, 156); h.write(linkname, 157);
  h.write('ustar\0', 257); h.write('00', 263);
  h.fill(0x20, 148, 156); let s = 0; for (const b of h) s += b; h.write(s.toString(8).padStart(6, '0') + '\0 ', 148);
  return h;
}
const pad = (b) => Buffer.concat([b, Buffer.alloc((512 - (b.length % 512)) % 512)]);
function paxRecords(obj) {
  return Buffer.from(Object.entries(obj).map(([k, v]) => {
    const body = ` ${k}=${v}\n`; let n = body.length + 1; while (String(n).length + body.length !== n) n++; return `${n}${body}`;
  }).join(''));
}
function makeTar(entries) {
  const parts = [];
  for (const e of entries) {
    if (e.pax) { const d = paxRecords(e.pax); parts.push(tarHeader(`PaxHeader/${e.name}`.slice(0, 99), { type: 'x', size: d.length }), pad(d)); }
    if (e.type === 'dir') parts.push(tarHeader(e.name.replace(/\/?$/, '/'), { type: '5', mode: 0o755 }));
    else if (e.type === 'symlink') parts.push(tarHeader(e.name, { type: '2', linkname: e.linkname, mode: 0o755 }));
    else if (e.type === 'hardlink') parts.push(tarHeader(e.name, { type: '1', linkname: e.linkname }));
    else { const d = Buffer.isBuffer(e.data) ? e.data : Buffer.from(e.data ?? ''); parts.push(tarHeader(e.name, { size: d.length }), pad(d)); }
  }
  parts.push(Buffer.alloc(1024));
  return zlib.gzipSync(Buffer.concat(parts));
}
const V = '1.2.3', TABLES = ['A', 'B', 'C'];
function goodBundle() {
  const files = { 'wuica_wasm.wasm': Buffer.from('\0asm fake analyzer'), 'data/uarch.json': Buffer.from('{"fake":1}') };
  for (const t of TABLES) files[`data/arch/${t}.bin`] = Buffer.from(`WUICATBL table ${t}`);
  const manifest = { files: Object.fromEntries(Object.entries(files).map(([n, b]) => [n, { size: b.length, sha256: sha(b) }])) };
  const lock = { name: 'wuica-server', version: V, lockfileVersion: 3, packages: {
    '': { name: 'wuica-server', version: V, dependencies: { wuica: 'file:../packages/wuica', zod: '4.6.7' } },
    '../packages/wuica': { name: 'wuica-cli', version: V },
    'node_modules/wuica': { resolved: '../packages/wuica', link: true },
    'node_modules/zod': { version: '4.6.7' },
    'node_modules/zod/node_modules/inner': { version: '1.0.0' },
  } };
  const e = [
    { name: 'packages', type: 'dir' }, { name: 'packages/wuica', type: 'dir' },
    { name: 'packages/wuica/package.json', data: JSON.stringify({ name: 'wuica-cli', version: V }) },
    { name: 'packages/wuica/package-lock.json', data: JSON.stringify({ name: 'wuica-cli', version: V, packages: { '': { version: V } } }) },
    { name: 'packages/wuica/lib', type: 'dir' }, { name: 'packages/wuica/lib/index.js', data: 'export {};' },
    { name: 'packages/wuica/bin/wuica.js', data: '#!/usr/bin/env node' },
    { name: 'packages/wuica/dist', type: 'dir' }, { name: 'packages/wuica/dist/manifest.json', data: JSON.stringify(manifest) },
    ...Object.entries(files).map(([n, b]) => ({ name: `packages/wuica/dist/${n}.br`, data: zlib.brotliCompressSync(b) })),
    { name: 'packages/wuica/index.d.ts', data: 'export {};' }, { name: 'packages/wuica/LICENSE', data: 'AGPL' },
    { name: 'packages/wuica/licenses/LICENSE-XED.txt', data: 'Apache' }, { name: 'packages/wuica/README.md', data: '# wuica' },
    { name: 'server', type: 'dir' },
    { name: 'server/package.json', data: JSON.stringify({ name: 'wuica-server', version: V, dependencies: { wuica: 'file:../packages/wuica', zod: '4.6.7' } }) },
    { name: 'server/package-lock.json', data: JSON.stringify(lock) },
    { name: 'server/lib/app.js', data: 'export {};' }, { name: 'server/bin/wuica-server.js', data: '#!/usr/bin/env node' },
    { name: 'server/deploy/wuica-api.service', data: '[Unit]' },
    { name: 'server/node_modules/wuica', type: 'symlink', linkname: '../../packages/wuica' },
    { name: 'server/node_modules/zod/package.json', data: JSON.stringify({ name: 'zod', version: '4.6.7' }) },
    { name: 'server/node_modules/zod/node_modules/inner/package.json', data: JSON.stringify({ name: 'inner', version: '1.0.0' }) },
    { name: 'server/node_modules/.bin/zod', type: 'symlink', linkname: '../zod/package.json' },
  ];
  return { entries: e, manifest };
}
const verify = (entries, opts = {}) => verifyBundle(makeTar(entries), { version: V, tables: TABLES.length, ...opts });
{
  const { entries, manifest } = goodBundle();
  const r = verify(entries);
  check(r.problems.length === 0, 'verify-bundle: a well-formed bundle passes', r.problems.join('; '));
  check(readTar(zlib.gunzipSync(makeTar(entries))).find((x) => x.name === 'server/node_modules/wuica')?.linkname === '../../packages/wuica', 'readTar: a symbolic link and its target');
  const site = { engine: { 'wuica_wasm.wasm': { sha256: manifest.files['wuica_wasm.wasm'].sha256 }, 'data/uarch.json': { sha256: manifest.files['data/uarch.json'].sha256 } }, tables: TABLES };
  check(verify(entries, { siteManifest: site, wasm: Buffer.from('\0asm fake analyzer') }).problems.length === 0, 'verify-bundle: the same analyzer, configurations and tables as the site build');
  const other = { ...site, engine: { ...site.engine, 'wuica_wasm.wasm': { sha256: 'f'.repeat(64) } } };
  check(verify(entries, { siteManifest: other }).problems.some((p) => /analyzer differs/.test(p)), 'verify-bundle: another analyzer than the site build\'s fails');
  check(verify(entries, { siteManifest: { ...site, tables: ['A', 'B'] } }).problems.some((p) => /tables differ/.test(p)), 'verify-bundle: other tables than the site build\'s fail');
  check(verify(entries, { wasm: Buffer.from('another module') }).problems.some((p) => /not the one built/.test(p)), 'verify-bundle: an analyzer other than the tree\'s fails');
  // a pax header with a long path is fine (bsdtar writes one for names over 100 bytes)
  const long = `server/node_modules/zod/${'x'.repeat(120)}.js`;
  const withPax = [...entries, { name: long.slice(0, 99), data: 'x', pax: { path: long } }];
  check(verify(withPax).problems.length === 0 && readTar(zlib.gunzipSync(makeTar(withPax))).some((x) => x.name === long), 'verify-bundle: a pax header with a long path is read and accepted', verify(withPax).problems.join('; '));
}
const faults = [
  ['an AppleDouble ._ file', (e) => [...e, { name: 'server/lib/._app.js', data: 'x' }], /AppleDouble/],
  ['a .DS_Store file', (e) => [...e, { name: 'packages/wuica/lib/.DS_Store', data: 'x' }], /\.DS_Store/],
  ['macOS extended attributes (pax LIBARCHIVE.xattr)', (e) => e.map((x) => (x.name === 'server/lib/app.js' ? { ...x, pax: { 'LIBARCHIVE.xattr.com.apple.provenance': 'AQ' } } : x)), /extended header records LIBARCHIVE/],
  ['SCHILY.xattr records', (e) => e.map((x) => (x.name === 'server/lib/app.js' ? { ...x, pax: { 'SCHILY.xattr.user.x': '1' } } : x)), /extended header records SCHILY/],
  ['node_modules/wuica a directory, not a link', (e) => e.map((x) => (x.name === 'server/node_modules/wuica' ? { name: 'server/node_modules/wuica/package.json', data: '{}' } : x)), /must be a symbolic link/],
  ['node_modules/wuica a link elsewhere', (e) => e.map((x) => (x.name === 'server/node_modules/wuica' ? { ...x, linkname: '../packages/wuica' } : x)), /must be a symbolic link to \.\.\/\.\.\/packages\/wuica/],
  ['a link out of the bundle', (e) => [...e, { name: 'server/node_modules/evil', type: 'symlink', linkname: '../../../etc/passwd' }], /out of the bundle/],
  ['an absolute link', (e) => [...e, { name: 'server/node_modules/evil', type: 'symlink', linkname: '/etc/passwd' }], /out of the bundle/],
  ['a link outside node_modules', (e) => [...e, { name: 'server/lib/l', type: 'symlink', linkname: 'app.js' }], /outside server\/node_modules/],
  ['the wrong version (package)', (e) => e.map((x) => (x.name === 'packages/wuica/package.json' ? { ...x, data: JSON.stringify({ version: '1.2.2' }) } : x)), /packages\/wuica\/package\.json: version 1\.2\.2/],
  ['the wrong version (server)', (e) => e.map((x) => (x.name === 'server/package.json' ? { ...x, data: JSON.stringify({ version: '1.2.4', dependencies: { wuica: 'x', zod: 'x' } }) } : x)), /server\/package\.json: version 1\.2\.4/],
  ['a dependency missing (npm ci not run)', (e) => e.filter((x) => !x.name.startsWith('server/node_modules/zod/')), /node_modules\/zod: version \(missing\)/],
  ['a nested dependency of another version', (e) => e.map((x) => (x.name.endsWith('inner/package.json') ? { ...x, data: JSON.stringify({ version: '0.9.0' }) } : x)), /inner: version 0\.9\.0/],
  ['a table too few', (e) => e.filter((x) => x.name !== 'packages/wuica/dist/data/arch/C.bin.br'), /data\/arch\/C\.bin\.br: missing/],
  ['a damaged dist file', (e) => e.map((x) => (x.name === 'packages/wuica/dist/data/arch/B.bin.br' ? { ...x, data: zlib.brotliCompressSync(Buffer.from('other bytes')) } : x)), /B\.bin\.br: not the file/],
  ['a dist file not brotli', (e) => e.map((x) => (x.name === 'packages/wuica/dist/data/uarch.json.br' ? { ...x, data: 'plain' } : x)), /not brotli/],
  ['a dist file not in the manifest', (e) => [...e, { name: 'packages/wuica/dist/old.wasm.br', data: 'x' }], /not listed in dist\/manifest\.json/],
  ['the package\'s node_modules', (e) => [...e, { name: 'packages/wuica/node_modules/typescript/package.json', data: '{}' }], /packages\/wuica\/node_modules: not part of the bundle/],
  ['the server\'s tests', (e) => [...e, { name: 'server/test/a.test.mjs', data: '' }], /server\/test: not part of the bundle/],
  ['server/deploy missing', (e) => e.filter((x) => !x.name.startsWith('server/deploy')), /server\/deploy: missing/],
  ['a path out of the bundle', (e) => [...e, { name: '../evil', data: 'x' }], /not a relative path inside the bundle/],
  ['an entry at the top', (e) => [...e, { name: 'README.md', data: 'x' }], /outside packages\/wuica\/ and server\//],
  ['a hard link', (e) => [...e, { name: 'server/lib/hard.js', type: 'hardlink', linkname: 'server/lib/app.js' }], /an entry of type '1'/],
];
for (const [what, mutate, want] of faults) {
  const r = verify(mutate(goodBundle().entries));
  check(r.problems.some((p) => want.test(p)), `verify-bundle: ${what} fails`, r.problems.join('; ') || 'passed');
}
{
  const r = verifyBundle(makeTar(goodBundle().entries), { version: V, tables: 16 });
  check(r.problems.some((p) => /3 tables, expected 16/.test(p)), 'verify-bundle: the number of tables is checked', r.problems.join('; '));
  check(verifyBundle(Buffer.from('not a tarball'), { version: V }).problems.length === 1, 'verify-bundle: not a gzipped tar fails');
}

// ---- the helpers that read what gh and the cf CLI print ----------------------------------------------------------------
{
  const tool = (args, input) => spawnSync('node', ['scripts/release-tools.mjs', ...args], { cwd: ROOT, input, encoding: 'utf8' });
  const C = 'e'.repeat(40);
  const run = (headSha, status, conclusion) => ({ headSha, status, conclusion, url: 'https://example.invalid/run' });
  check(tool(['ci-green', C], JSON.stringify([run(C, 'completed', 'success')])).status === 0, 'ci-green: a completed, successful run of the commit');
  check(tool(['ci-green', C], JSON.stringify([run(C, 'in_progress', '')])).status === 1, 'ci-green: a run in progress is not green');
  check(tool(['ci-green', C], JSON.stringify([run(C, 'completed', 'failure')])).status === 1, 'ci-green: a failed run is not green');
  check(tool(['ci-green', C], JSON.stringify([run('f'.repeat(40), 'completed', 'success')])).status === 1, 'ci-green: a run of another commit does not count');
  check(tool(['ci-green', C], JSON.stringify([])).status === 1 && tool(['ci-green', C], 'not json').status === 1, 'ci-green: no run, or not JSON, is not green');
  const who = (obj) => tool(['cf-signed-in'], typeof obj === 'string' ? obj : JSON.stringify(obj));
  const yes = who({ authenticated: true, authSource: 'OAuth', tokenValid: true, email: 'someone@example.invalid', accounts: [{ name: 'Acct', id: '0123456789abcdef0123456789abcdef' }] });
  check(yes.status === 0 && yes.stdout === 'signed in\n' && yes.stderr === '', 'cf-signed-in: signed in, and only the verdict is printed (no email, no account)', yes.stdout + yes.stderr);
  check(who({ authenticated: true, tokenValid: null }).status === 0, 'cf-signed-in: a token not verifiable (OAuth) counts as signed in');
  const no = who({ authenticated: false, error: 'Not logged in', profile: { name: 'default' } });
  check(no.status === 1 && no.stdout === 'not signed in\n', 'cf-signed-in: not logged in', no.stdout);
  check(who({ authenticated: true, tokenValid: false }).status === 1, 'cf-signed-in: an invalid token');
  check(who('').status === 1 && who('Error: something').status === 1, 'cf-signed-in: no output, or not JSON');
  const dep = (versions) => JSON.stringify({ deployments: [{ id: 'd', author_email: 'someone@example.invalid', created_on: '2026-12-09T02:30:15Z', versions }, { versions: [{ version_id: '11111111-2222-3333-4444-555555555555', percentage: 100 }] }] });
  const one = tool(['cf-live-version-id'], dep([{ version_id: '607fba42-449c-4ef4-8b27-c572f27de587', percentage: 100 }]));
  check(one.status === 0 && one.stdout === '607fba42-449c-4ef4-8b27-c572f27de587 2026-12-09T02:30:15Z\n', 'cf-live-version-id: the version of the latest deployment, and its date only', one.stdout);
  check(tool(['cf-live-version-id'], dep([{ version_id: '607fba42-449c-4ef4-8b27-c572f27de587', percentage: 50 }, { version_id: '11111111-2222-3333-4444-555555555555', percentage: 50 }])).status === 1, 'cf-live-version-id: a split deployment is refused');
  check(tool(['cf-live-version-id'], '').status === 1, 'cf-live-version-id: no output');
}

// ---- the record of a gate (--gate-log)---------------------------------------------------------------------------------
{
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'wuica-release-'));
  const C = 'c'.repeat(40), W = '9'.repeat(64);
  const write = (status, commit, first, results) => {
    fs.writeFileSync(path.join(dir, 'gate.status'), `${status}\n`); fs.writeFileSync(path.join(dir, 'gate.commit'), `${commit}\n`);
    fs.writeFileSync(path.join(dir, 'gate.log'), `${first}\n...\n`); fs.writeFileSync(path.join(dir, 'gate.results.json'), JSON.stringify(results));
    fs.writeFileSync(path.join(dir, 'gate.wasm.sha256'), `${W}\n`);
  };
  const GOOD = '$ env CI=true WUICA_TEST_SCROLLBARS=15 /x/scripts/check.sh full --no-skip';
  const res = (suites, extra = {}) => ({ mode: 'full', ok: true, suites, ...extra });
  write(0, C, GOOD, res([{ name: 'a', status: 'pass' }, { name: 'b', status: 'pass' }]));
  check(gateRecord(dir, C, W).length === 0, 'gate record: a passed gate on the commit is accepted', gateRecord(dir, C, W).join('; '));
  check(gateRecord(dir, 'd'.repeat(40), W).length > 0, 'gate record: another commit is refused');
  check(gateRecord(dir, C, '8'.repeat(64)).length > 0, 'gate record: another analyzer in the tree than the gate tested is refused');
  check(gateRecord(dir, C, null).length > 0, 'gate record: no analyzer in the tree is refused');
  fs.rmSync(path.join(dir, 'gate.wasm.sha256'));
  check(gateRecord(dir, C, W).length > 0, 'gate record: a record without the analyzer\'s sha256 is refused');
  write(1, C, GOOD, res([{ name: 'a', status: 'pass' }]));
  check(gateRecord(dir, C, W).length > 0, 'gate record: a failed gate is refused');
  write(0, C, '$ env CI=true WUICA_TEST_SCROLLBARS=15 /x/scripts/check.sh full', res([{ name: 'a', status: 'pass' }]));
  check(gateRecord(dir, C, W).length > 0, 'gate record: a gate without --no-skip is refused');
  write(0, C, GOOD, res([{ name: 'a', status: 'pass', upToDate: true }]));
  check(gateRecord(dir, C, W).length > 0, 'gate record: a suite not run (up to date) is refused');
  write(0, C, GOOD, res([{ name: 'a', status: 'skip' }]));
  check(gateRecord(dir, C, W).length > 0, 'gate record: a skipped suite is refused');
  write(0, C, GOOD, res([{ name: 'a', status: 'pass' }], { mode: 'quick' }));
  check(gateRecord(dir, C, W).length > 0, 'gate record: a quick check is refused');
  fs.rmSync(dir, { recursive: true, force: true });
}

console.log(`${count} release checks, ${failed} failed`);
process.exit(failed ? 1 : 0);
