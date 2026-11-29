// The remote MCP endpoint through the SDK's client over Streamable HTTP: the same tools and results as the package's
// stdio server (the hand-written JSON-RPC loop of wuica-mcp, on the same tool table), spawned here.
import test, { after, before } from 'node:test';
import assert from 'node:assert/strict';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StreamableHTTPClientTransport } from '@modelcontextprotocol/sdk/client/streamableHttp.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';
import fs from 'node:fs';
import path from 'node:path';
import { start, post, get, HEX, ASM, ROOT } from './helpers.mjs';

// a whole function (gcc -S): its loop is analyzed (`loop`)
const FN = fs.readFileSync(path.join(ROOT, 'tests-js/fixtures/loop-find/crc_a.s'), 'utf8');

let s, remote, local;
before(async () => {
  s = await start();
  remote = new Client({ name: 'wuica-server-test', version: '0' });
  await remote.connect(new StreamableHTTPClientTransport(new URL(s.base + '/mcp')));
  // the package's stdio MCP server, for the expected results
  local = new Client({ name: 'local', version: '0' });
  await local.connect(new StdioClientTransport({ command: process.execPath, args: [path.join(ROOT, 'packages/wuica/bin/wuica-mcp.js')] }));
});
after(async () => { await remote.close(); await local.close(); await s.close(); });

test('initialize: server info and instructions', () => {
  assert.equal(remote.getServerVersion().name, 'wuica');
  assert.match(remote.getInstructions(), /throughput of x86-64 basic blocks/);
  assert.deepEqual(remote.getServerVersion(), local.getServerVersion());
});

test('tools/list: the tools of the stdio server, same schemas', async () => {
  const r = await remote.listTools();
  assert.deepEqual(r.tools.map((t) => t.name).sort(), ['analyze', 'assemble', 'compare_archs', 'diff_blocks', 'list_archs', 'list_loops', 'what_if']);
  assert.deepEqual(r, JSON.parse(JSON.stringify(await local.listTools()))); // the in-memory transport keeps `_meta: undefined`
});

const calls = [
  ['list_archs', {}],
  ['list_archs', { fields: ['id', 'xedChip'] }],
  ['analyze', { arch: 'SKL', hex: HEX }],
  ['analyze', { arch: 'ZEN3', source: ASM, format: 'json' }],
  ['analyze', { arch: 'ADL-P', source: 'addq %rbx, %rax', syntax: 'att', format: 'text', options: { noMacroFusion: true } }],
  ['analyze', { arch: 'K8', hex: HEX }],
  ['analyze', { source: 'frobnicate rax' }],
  ['what_if', { arch: 'SKL', hex: HEX }],
  ['what_if', { source: ASM, variants: ['unroll2', 'nochain'] }],
  ['what_if', { hex: HEX, variants: ['unroll3'] }],
  ['compare_archs', { hex: HEX }],
  ['compare_archs', { source: ASM, archs: ['SKL', 'ICL', 'ZEN3'] }],
  ['analyze', { arch: 'ZEN3', source: FN, format: 'json' }],
  ['analyze', { arch: 'ZEN3', source: FN, loop: 'whole', format: 'json' }],
  ['analyze', { arch: 'ZEN3', source: FN.replace(/\n/g, '\r\n'), format: 'json' }],
  ['what_if', { arch: 'ZEN3', source: FN, variants: ['unroll2'] }],
  ['compare_archs', { source: FN, loop: 0, archs: ['SKL', 'ZEN3'] }],
  ['assemble', { source: 'vaddps zmm0, zmm1, zmm2' }],
  ['assemble', { source: 'mov rax, [' }],
];

test('list_loops and analyze: the default loop (auto) of a vectorized function is its vector loop, remote as local', async () => {
  const fn = fs.readFileSync(path.join(ROOT, 'tests-js/fixtures/loop-find/default/clang-saxpy.O3.haswell.s'), 'utf8');
  const ls = await remote.callTool({ name: 'list_loops', arguments: { source: fn } });
  assert.deepEqual(ls, await local.callTool({ name: 'list_loops', arguments: { source: fn } }));
  const { loops } = JSON.parse(ls.content[0].text);
  assert.deepEqual(loops.map((l) => [l.label, l.auto]), [['.LBB0_16', false], ['.LBB0_18', false], ['.LBB0_8', true], ['.LBB0_12', false]]);
  const a = await remote.callTool({ name: 'analyze', arguments: { arch: 'SKL', source: fn, format: 'json' } });
  assert.equal(JSON.parse(a.content[0].text).loop.name, 'loop .LBB0_8');
});

test('list_loops: subject to the source limit, and answered by the worker pool, as the other tools', async () => {
  // over 64 KB (and under the 256 KB body limit): refused as analyze refuses it
  const big = FN + '\n'.repeat(64 * 1024);
  const r = await remote.callTool({ name: 'list_loops', arguments: { source: big } });
  assert.equal(r.isError, true);
  const refused = JSON.parse(r.content[0].text);
  assert.equal(refused.code, 1);
  assert.match(refused.error, /^`source` is larger than 64 KB, the limit of this server$/);
  assert.deepEqual(refused, JSON.parse((await remote.callTool({ name: 'analyze', arguments: { source: big } })).content[0].text));
  // within it: one job of the pool, the stdio server's result
  const jobs = s.app.pool.stats.jobs;
  const ok = await remote.callTool({ name: 'list_loops', arguments: { source: FN } });
  assert.equal(s.app.pool.stats.jobs - jobs, 1);
  assert.deepEqual(ok, await local.callTool({ name: 'list_loops', arguments: { source: FN } }));
  // an error of the library (func names no label) as the stdio server gives it
  const bad = { source: FN, func: 'nope' };
  assert.deepEqual(await remote.callTool({ name: 'list_loops', arguments: bad }), await local.callTool({ name: 'list_loops', arguments: bad }));
});

for (const [name, args] of calls) {
  test(`tools/call ${name} ${JSON.stringify(args).slice(0, 60)}: same result as the stdio server`, async () => {
    const r = await remote.callTool({ name, arguments: args });
    assert.deepEqual(r, await local.callTool({ name, arguments: args }));
    if (name === 'analyze' && args.arch === 'K8') assert.equal(r.isError, true);
    if (args.source?.replace(/\r/g, '') === FN) assert.equal(JSON.parse(r.content[0].text).code, 0);
    if (name === 'analyze' && args.source?.replace(/\r/g, '') === FN) assert.equal(JSON.parse(r.content[0].text).loop?.name, args.loop === 'whole' ? undefined : 'loop .L3');
    if (name === 'analyze' && args.arch === 'SKL') {
      const summary = JSON.parse(r.content[0].text);
      assert.equal(summary.code, 0);
      assert.equal(typeof summary.tp, 'number');
      assert.match(r.content[1].text, /^Throughput \(in cycles per iteration\)/);
    }
  });
}

test('invalid arguments are rejected by the tool schema', async () => {
  const r = await remote.callTool({ name: 'analyze', arguments: { hex: HEX, bogus: 1 } });
  assert.equal(r.isError, true);
});

test('batches: more than 16 messages are refused', async () => {
  const msg = (id) => ({ jsonrpc: '2.0', id, method: 'tools/call', params: { name: 'analyze', arguments: { hex: HEX } } });
  const r = await post(s.base, '/mcp', Array.from({ length: 17 }, (_, i) => msg(i)), { Accept: 'application/json, text/event-stream' });
  assert.equal(r.status, 400);
  assert.match(r.json.error.message, /at most 16/);
});

test('invalid JSON is a JSON-RPC parse error (-32700)', async () => {
  const r = await post(s.base, '/mcp', '{"jsonrpc": "2.0", "id": 1, "method": ', { Accept: 'application/json, text/event-stream' });
  assert.equal(r.status, 400);
  assert.equal(r.json.jsonrpc, '2.0');
  assert.equal(r.json.id, null);
  assert.equal(r.json.error.code, -32700);
});

test('stateless transport: GET and DELETE are 405; no session id; CORS', async () => {
  assert.equal((await get(s.base, '/mcp', { Accept: 'text/event-stream' })).status, 405);
  assert.equal((await fetch(s.base + '/mcp', { method: 'DELETE' })).status, 405);
  const r = await post(s.base, '/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/list' }, { Accept: 'application/json, text/event-stream', Origin: 'https://example.org' });
  assert.equal(r.status, 200);
  assert.equal(r.headers.get('mcp-session-id'), null);
  assert.equal(r.headers.get('access-control-allow-origin'), '*');
  assert.equal(r.json.result.tools.length, 7);
  const pre = await fetch(s.base + '/mcp', { method: 'OPTIONS', headers: { Origin: 'https://example.org', 'Access-Control-Request-Method': 'POST' } });
  assert.equal(pre.status, 204);
  assert.match(pre.headers.get('access-control-allow-headers'), /Mcp-Protocol-Version/);
});

test('what_if: an unrolled variant over the server\'s limits is that variant\'s error, with its label', async () => {
  // hex of at most 40 characters: the block (22) and ×2 (34) pass, ×4 (58) and ×8 do not
  const small = await start({ maxSourceBytes: 40 });
  const c = new Client({ name: 'wuica-server-test', version: '0' });
  try {
    await c.connect(new StreamableHTTPClientTransport(new URL(small.base + '/mcp')));
    const r = await c.callTool({ name: 'what_if', arguments: { hex: HEX } });
    const j = JSON.parse(r.content[0].text);
    assert.equal(r.isError, undefined);
    assert.equal(typeof j.variants.find((v) => v.id === 'unroll2').tp, 'number');
    for (const n of [4, 8]) {
      const v = j.variants.find((x) => x.id === `unroll${n}`);
      assert.equal(v.label, `unroll ×${n}`);
      assert.match(v.error, new RegExp(`^the block unrolled ×${n} \\(\\d+ hex characters\\) could not be analyzed: `), v.error);
    }
    assert.ok(j.variants.every((v) => typeof v.label === 'string'));
  } finally {
    await c.close();
    await small.close();
  }
});
