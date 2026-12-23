// Tests of the bound view's data side (web/js/bound.js): the utilization of each resource, the next limit, and the
// share of each instruction in a resource; on hand-written responses, and (if the analyzer has been built) on the
// built-in examples on every CPU, against values this test derives from the uiCA text report.
// Usage: node tests-js/web_bound.mjs
import fs from 'node:fs';
import { boundModel, blame, topRows, shortPort, defaultResource } from '../web/js/bound.js';
import { insights, limitsOf, memoryChains, memoryChainName, memoryChainText, failedForwardName } from '../web/js/bound-core.js';
import { nearestLimit } from '../web/js/render.js';
import { WasmEngine, makeRequest } from '../web/js/engine.js';
import { EXAMPLES, CLASSIC_EXAMPLES } from '../web/js/examples.js';
import { tableBytes } from './tables.mjs'; // the binary tables (the module reads no JSON tables)

let failed = 0, count = 0;
function check(cond, what, detail = '') { count++; if (!cond) { failed++; console.log(`FAIL ${what}${detail ? ': ' + detail : ''}`); } }
const root = new URL('../', import.meta.url);
const near = (a, b) => Math.abs(a - b) < 1e-9;

const COLS = ['MITE', 'MS', 'DSB', 'LSD', 'Issued', 'Exec.', 'Port 0', 'Port 1', 'Port 2', 'Port 3', 'Port 4', 'Port 5', 'Port 6', 'Port 7'];
const instr = (label, opcode, values, notes = '') => ({ kind: 'instr', label, opcode, notes, values });
// the "chain" example on SKL (values rounded): add rax, 1; add rax, 1; dec r15; jnz
const CHAIN = {
  tp: 2, mode: 'loop', bottlenecks: ['Dependencies'],
  limits: [{ name: 'DSB', tp: 1 }, { name: 'Issue', tp: 0.75 }, { name: 'Ports', tp: 1 }, { name: 'Dependencies', tp: 2 }],
  columns: COLS,
  rows: [
    instr('add rax, 0x1', '4883C001', [0, 0, 1, 0, 1, 1, 0.25, 0.25, 0, 0, 0, 0.25, 0.25, 0]),
    instr('add rax, 0x1', '4883C001', [0, 0, 1, 0, 1, 1, 0.25, 0.25, 0, 0, 0, 0.25, 0.25, 0]),
    instr('dec r15', '49FFCF', [0, 0, 1, 0, 1, 1, 0, 0, 0, 0, 0, 0, 1, 0]),
    instr('jnz 0x0', '75F3', [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 'M'),
  ],
  criticalPath: { ratio: 2, edges: [{ from: 0, to: 1, operand: 'RAX', latency: 1, carried: false }, { from: 1, to: 0, operand: 'RAX', latency: 1, carried: true }] },
};

// --- hand-written ----------------------------------------------------------------------------------------------------
{
  check(shortPort('Port 0') === 'p0' && shortPort('Port A') === 'pA' && shortPort('ALU2') === 'ALU2' && shortPort('Div') === 'div', 'port names');
  const m = boundModel(CHAIN);
  const ids = m.items.map((x) => x.id);
  check(ids.join() === 'DSB,Issue,Ports,Dependencies,col:Port 0,col:Port 1,col:Port 5,col:Port 6', 'items: the limits in order, then the used ports', ids.join());
  check(m.items.find((x) => x.id === 'Dependencies').util === 1 && m.items.find((x) => x.id === 'Issue').util === 0.375, 'utilization = limit / tp');
  check(near(m.items.find((x) => x.id === 'col:Port 6').util, 0.75) && m.items.find((x) => x.id === 'col:Port 6').group === 'ports', 'a port: its uops / tp');
  check(m.binding.join() === 'Dependencies' && defaultResource(m) === 'Dependencies', 'binding: the bottleneck');
  check(m.next.name === 'DSB' && m.next.tp === 1 && m.next.speedup === 2, 'next: the largest limit below the bottleneck (the first of equal ones)', JSON.stringify(m.next));
  check(m.gap === 0 && !ids.includes('other'), 'no gap when a limit explains tp');
  check(m.items.find((x) => x.id === 'DSB').group === 'front' && m.items.find((x) => x.id === 'Issue').group === 'issue' && m.items.find((x) => x.id === 'Dependencies').group === 'deps', 'groups');

  const dep = blame(CHAIN, 'Dependencies');
  check(dep.unit === 'cycles' && dep.total === 2 && [...dep.weights].join() === '1,1,0,0', 'blame: the chain, by the latency of the edges that start at a row', JSON.stringify(dep));
  const top = topRows(dep);
  check(top.length === 2 && top[0].row === 0 && top[0].share === 0.5 && top[1].row === 1, 'top rows: ties in table order', JSON.stringify(top));
  const p6 = blame(CHAIN, 'col:Port 6');
  check([...p6.weights].join() === '0.25,0.25,1,0' && p6.total === 1.5, 'blame: a port column');
  const ports = blame(CHAIN, 'Ports');
  check(ports.ports.join() === 'p6' && [...ports.weights].join() === '0.25,0.25,1,0', 'blame: Ports = the saturated ports', JSON.stringify(ports));
  check([...blame(CHAIN, 'Issue').weights].join() === '1,1,1,0', 'blame: Issue = issued uops');
  check([...blame(CHAIN, 'DSB').weights].join() === '1,1,1,0', 'blame: DSB = uops from the DSB');
  check([...blame(CHAIN, 'Predecoder').weights].join() === '4,4,3,2' && blame(CHAIN, 'Predecoder').unit === 'bytes', 'blame: Predecoder = bytes');
  const dec = blame(CHAIN, 'Decoder');
  check(dec.unit === 'instructions' && [...dec.weights].join() === '1,1,1,0', 'blame: Decoder without MITE uops = instructions, a macro-fused one counts with its partner');
  check(blame(CHAIN, 'LSD') === null && blame(CHAIN, 'other') === null && blame(CHAIN, 'col:Port 9') === null, 'blame: nothing to attribute');

  // the chains through memory (the response's memoryChains: rows of the uop table) with the instructions' text
  check(insights(CHAIN).memoryChains === undefined && memoryChains(CHAIN).length === 0, 'memory chains: none without the field');
  const MEM = { ...CHAIN, tp: 6, bottlenecks: [], rows: [instr('mov rax, qword ptr [rsp+0x8]', '488B442408', []), instr('add rax, 0x1', '4883C001', []), instr('mov qword ptr [rsp+0x8], rax', '4889442408', []), ...CHAIN.rows.slice(2)],
    memoryChains: [{ cycles: 6, steps: [{ row: 0, latency: 4, address: '[rsp+0x8]' }, { row: 1, latency: 1 }, { row: 2, latency: 1 }] }] };
  const mc = insights(MEM).memoryChains;
  check(JSON.stringify(mc) === JSON.stringify([{ cycles: 6, address: '[rsp+0x8]', instructions: [{ index: 0, instr: 'mov rax, qword ptr [rsp+0x8]', latency: 4, address: '[rsp+0x8]' }, { index: 1, instr: 'add rax, 0x1', latency: 1 }, { index: 2, instr: 'mov qword ptr [rsp+0x8], rax', latency: 1 }] }]), 'memory chains: with the instructions', JSON.stringify(mc));
  check(JSON.stringify(memoryChains({ memoryChains: mc })) === JSON.stringify(mc), 'memory chains: a compare row\'s (already with the instructions) as they are');
  check(memoryChainName(mc[0]) === 'memory chain [rsp+0x8] 6.00' && memoryChainText(mc[0]) === '6.00 cycles/iteration through [rsp+0x8]: mov rax, qword ptr [rsp+0x8] (4) -> add rax, 0x1 (1) -> mov qword ptr [rsp+0x8], rax (1)', 'memory chains: name and text', memoryChainText(mc[0]));

  // the loads for which store forwarding fails: only where nothing else is named
  const FF = { ...MEM, tp: 17, memoryChains: undefined, failedForwards: [{ row: 0, address: '[rsp+0x8]' }] };
  const ff = insights(FF).failedForwards;
  check(JSON.stringify(ff) === JSON.stringify([{ index: 0, instr: 'mov rax, qword ptr [rsp+0x8]', address: '[rsp+0x8]' }]), 'failed forwarding: with the instruction', JSON.stringify(ff));
  check(failedForwardName([{ address: '[rdi]' }, ...ff, ...ff]) === 'failed store forwarding [rdi], [rsp+0x8]', 'failed forwarding: name');
  check([{ ...FF, bottlenecks: ['Ports'] }, { ...FF, memoryChains: MEM.memoryChains }, MEM].every((r) => insights(r).failedForwards === undefined), 'failed forwarding: not with a bottleneck or a chain');

  // no limit explains tp: a gap, and the binding one is the largest limit
  const g = boundModel({ ...CHAIN, tp: 2.5, bottlenecks: [] });
  check(near(g.gap, 0.5) && g.items.at(-1).id === 'other' && g.items.at(-1).group === 'other' && near(g.items.at(-1).util, 0.2), 'gap: an "unexplained" item', JSON.stringify(g.items.at(-1)));
  check(g.binding.join() === 'Dependencies' && g.next.speedup === 2.5, 'gap: the binding limit is the largest; speedup relative to tp');
  // a limit above tp (uiCA's bound is pessimistic there)
  const o = boundModel({ ...CHAIN, tp: 1.5, bottlenecks: ['DSB'] });
  check(near(o.items.find((x) => x.id === 'Dependencies').util, 4 / 3) && o.gap === 0, 'a limit above tp: utilization above 1, no gap');
  check(o.binding.join() === 'DSB' && o.next.name === 'Issue' && o.next.speedup === 2, 'next: below the binding one (Dependencies, above it, is not next)', JSON.stringify(o.next));
  check(boundModel({ ...CHAIN, limits: [{ name: 'Dependencies', tp: 2 }] }).next === null, 'a single limit: no next');
  // several bottlenecks
  const two = boundModel({ ...CHAIN, bottlenecks: ['Dependencies', 'Ports'] });
  check(two.binding.join() === 'Dependencies,Ports' && two.next.name === 'DSB', 'several bottlenecks: next below the largest');
  // the headline when uiCA names no bottleneck: "unknown · nearest Ports 1.50" (the package's insights.largest)
  check(nearestLimit({ limits: [{ name: 'Issue', tp: 0.83 }, { name: 'Ports', tp: 1.5 }, { name: 'Dependencies', tp: 1 }] }) === 'Ports 1.50', 'nearest limit: the largest');
  check(nearestLimit({ limits: [{ name: 'Ports', tp: 1 }, { name: 'Dependencies', tp: 1 }] }) === 'Ports, Dependencies 1.00' && nearestLimit({ limits: [] }) === '', 'nearest limit: ties, none');
  const dv = boundModel({ tp: 6, bottlenecks: ['Divider'], limits: [{ name: 'Ports', tp: 2 }], columns: ['Div', 'Port 0'], rows: [{ kind: 'instr', values: [6, 2] }] });
  check(dv.binding.join() === 'col:Div' && dv.next.name === 'Ports', 'the Divider bottleneck: the Div column is the binding resource', JSON.stringify(dv.binding));
  // the divider is among the limits compared here (uiCA's list has none): four div in a loop on SKL, 25.00 with Ports 16.00
  const divs = { tp: 25, bottlenecks: [], limits: [{ name: 'Ports', tp: 16 }, { name: 'Dependencies', tp: 1 }], columns: ['Port 0', 'Div'], rows: [{ kind: 'instr', label: 'div esi', values: [16, 24] }] };
  const dm = boundModel(divs), di = insights(divs);
  check(nearestLimit(divs) === 'Divider 24.00' && dm.binding.join() === 'col:Div' && dm.gap === 1, 'the divider is the nearest limit', JSON.stringify([nearestLimit(divs), dm.binding, dm.gap]));
  check(di.largest.join() === 'Divider' && di.hot.resource === 'Divider' && di.next.limit === 'Ports' && divs.limits.length === 2, 'insights: largest names it; the response\'s limits stay', JSON.stringify(di));
  check(insights({ ...divs, bottlenecks: ['Ports'], limits: [{ name: 'Ports', tp: 25 }] }).next.limit === 'Divider', 'the divider can be the next limit');
  // two dividers at once (ICX, ADL-P: integer and floating point): the column's sum is above the throughput, so no limit
  const both = { tp: 18, bottlenecks: ['Divider'], limits: [{ name: 'Ports', tp: 6 }], columns: ['Port 0', 'Div'], rows: [{ kind: 'instr', label: 'div esi', values: [4, 18] }, { kind: 'instr', label: 'vdivpd ymm0, ymm1, ymm2', values: [2, 16] }] };
  const bm = boundModel(both);
  check(limitsOf(both).map((l) => l.name).join() === 'Ports' && nearestLimit({ ...both, bottlenecks: [] }) === 'Ports 6.00' && bm.binding.join() === 'col:Div' && bm.next.name === 'Ports' && bm.gap === 0,
    'two dividers: their sum is no limit, the bottleneck stays', JSON.stringify([limitsOf(both), bm.binding, bm.next, bm.gap]));
  check(limitsOf(divs).map((l) => l.name).join() === 'Ports,Divider,Dependencies' && nearestLimit({ ...divs, divider: 0 }) === 'Ports 16.00' && nearestLimit({ limits: divs.limits, divider: 24 }) === 'Divider 24.00', 'limitsOf: after Ports; a row without its table says it in `divider`');
  check(boundModel({ error: 'x' }) === null && boundModel({ ...CHAIN, tp: 0 }) === null, 'no model for errors');
  // a divider column
  const div = boundModel({ ...CHAIN, columns: [...COLS, 'Div'], rows: CHAIN.rows.map((x, i) => ({ ...x, values: [...x.values, i === 2 ? 3 : 0] })) });
  check(div.items.at(-1).id === 'col:Div' && div.items.at(-1).name === 'div' && div.items.at(-1).util === 1.5, 'the divider: busy cycles / tp');
  check(blame({ ...CHAIN, columns: [...COLS, 'Div'], rows: CHAIN.rows.map((x, i) => ({ ...x, values: [...x.values, i === 2 ? 3 : 0] })) }, 'Ports').ports.join() === 'p6', 'Ports: the divider is not a port');
}

// --- the URL: whether the view is open --------------------------------------------------------------------------------
{
  const { encodeState, decodeState } = await import('../web/js/url-state.js');
  const f = encodeState({ text: 'x', bound: true });
  check(/(^|&)bound=1(&|$)/.test(f) && decodeState(f).bound === true, 'url: bound=1', f);
  check(!/bound/.test(encodeState({ text: 'x' })) && decodeState(encodeState({ text: 'x' })).bound === false && decodeState('v=1&bound=0&c=eA').bound === false, 'url: closed by default; old links stay closed');
}

// --- the examples on every CPU, against the text report -----------------------------------------------------------------
const wasm = new URL('target/wasm32-unknown-unknown/release/wuica_wasm.wasm', root);
if (!fs.existsSync(wasm) || !fs.existsSync(new URL('data/uarch.json', root))) {
  console.log('(analyzer or data/ missing: only the hand-written cases)');
} else {
  const e = await WasmEngine.create(fs.readFileSync(wasm));
  const uarchBytes = fs.readFileSync(new URL('data/uarch.json', root));
  await e.loadUarch(uarchBytes);
  const uarch = JSON.parse(uarchBytes);
  const archs = Object.keys(uarch.configs).filter((k) => !k.includes('_'));
  for (const t of new Set(archs.map((a) => uarch.configs[a].name))) await e.loadArch(t, tableBytes(t));
  let cases = 0;
  for (const ex of [...EXAMPLES, ...CLASSIC_EXAMPLES]) {
    for (const arch of archs) {
      const r = await e.analyze(makeRequest(ex.hex, arch));
      if (r.error) continue;
      cases++;
      const m = boundModel(r);
      // the text report: "Throughput (in cycles per iteration): X", the limits ("  - Name: X") and the "Total" line of the
      // table, whose fourth cell holds the port (and divider) totals with two decimals
      const tp = Number(/Throughput \(in cycles per iteration\): ([\d.]+)/.exec(r.text)[1]);
      const repLimits = [...r.text.matchAll(/^ {2}- (\w+): ([\d.]+)$/gm)].map((x) => [x[1], Number(x[2])]);
      const totalCells = (r.text.split('\n').find((l) => /│ Total$/.test(l)) ?? '').split('│');
      const portTotals = (totalCells[4] ?? '').trim().split(/\s+/).filter(Boolean).map(Number);
      const ports = m.items.filter((x) => x.id.startsWith('col:'));
      let ok = near(m.tp, tp) && ports.length === portTotals.length
        && Math.abs(ports.reduce((s, x) => s + x.cycles, 0) - portTotals.reduce((s, x) => s + x, 0)) <= 0.0051 * ports.length
        && ports.every((x) => near(x.util, x.cycles / tp));
      const lim = m.items.filter((x) => x.limit);
      ok &&= lim.length === repLimits.length && lim.every((x, i) => x.name === repLimits[i][0] && near(x.util, repLimits[i][1] / tp));
      const max = Math.max(...repLimits.map((l) => l[1]));
      ok &&= tp - max > 0.005 ? near(m.gap, tp - max) : m.gap === 0;
      // every resource with a blame: shares sum to 1
      for (const it of m.items) {
        const b = blame(r, it.id);
        if (b) ok &&= near([...b.weights].reduce((s, x) => s + x, 0) / b.total, 1) && b.weights.length === r.rows.length;
      }
      check(ok, `${ex.id} on ${arch}: utilization from the report`, JSON.stringify({ tp, items: m.items.map((x) => [x.id, x.cycles]), repLimits, portTotals }));
    }
  }
  check(cases > 150, 'examples analyzed', String(cases));
  // a bottleneck without a limit of its own (uiCA's "Scheduling", ex:loadstore on ICL without macro-fusion): no resource
  // binds and there is no next limit (until 0.1.9 the page took the largest limits as binding and showed the limit below
  // them; the package's insights had no next limit)
  {
    const r = { tp: 1.2, bottlenecks: ['Scheduling'], limits: [{ name: 'LSD', tp: 1 }, { name: 'Issue', tp: 1 }, { name: 'Ports', tp: 0.75 }, { name: 'Dependencies', tp: 1 }],
      columns: ['Issued', 'Port 0'], rows: [{ kind: 'instr', label: 'add rax, 1', opcode: '4883c001', values: [1, 0.75] }] };
    const m = boundModel(r), ins = insights(r);
    check(m.binding.length === 0 && m.next === null && defaultResource(m) === null, 'a bottleneck without a limit: nothing binds, no next limit', JSON.stringify([m.binding, m.next]));
    check(JSON.stringify(ins.binding) === '["Scheduling"]' && ins.next === undefined && ins.largest === undefined && ins.hot === undefined && ins.unexplained === 0.2, 'a bottleneck without a limit: the insights say the same', JSON.stringify(ins));
  }
}

console.log(`${count} bound checks, ${failed} failed`);
process.exit(failed ? 1 : 0);
