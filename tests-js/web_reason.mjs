// Tests of the line under the limits (web/js/reason.js): what it explains for each kind of limit, with and without the
// response's details, per element, and a chain shortened to the room there is. Hand-written responses, no analyzer; in
// the page: web_headline_browser.mjs.
// Usage: node tests-js/web_reason.mjs
import { reasonKinds, reasonParts, needsDetails, fitChain, mnemonic } from '../web/js/reason.js';

let failed = 0, count = 0;
function check(cond, what, detail = '') { count++; if (!cond) { failed++; console.log(`FAIL ${what}${detail ? ': ' + detail : ''}`); } }
const j = JSON.stringify;
const row = (label, values, notes = '') => ({ kind: 'instr', label, opcode: '90', notes, values });
const limits = (o) => Object.entries(o).map(([name, tp]) => ({ name, tp }));
const line = (r, opts) => reasonParts(r, opts).map((p) => `${p.label}| ${[p.code, p.text].filter(Boolean).join(' ')}${p.chain ? 'CHAIN' : ''}`).join(' · ');

// ports: the port set from the details; before they are there a "…"; without them the busiest ports
const P = { tp: 6, bottlenecks: ['Ports'], limits: limits({ Issue: 4.5, Ports: 6, Dependencies: 1 }), columns: ['Issued', 'Port 0', 'Port 2', 'Port 3'],
  rows: [row('vmovups ymm2, ymmword ptr [rsi]', [9, 0, 6, 0]), row('vmovups ymmword ptr [rdi], ymm2', [9, 1, 0, 6])] };
const set = (ports, uops, rows) => ({ ports: { ports, uops, tp: uops / ports.length, rows } });
check(j(reasonKinds(P)) === '["Ports"]' && needsDetails(['Ports']) && needsDetails(['stalls']) && !needsDetails(['Dependencies', 'Divider', 'Scheduling', 'Issue']), 'which kinds need the details');
check(line(P, { pending: true }) === 'ports| …', 'ports: waiting', line(P, { pending: true }));
check(line(P, { details: set(['Port 2', 'Port 3'], 12, [6, 6]) }) === 'ports| p23 12 uops / 2 = 6.00', 'ports: the set', line(P, { details: set(['Port 2', 'Port 3'], 12, [6, 6]) }));
check(line(P, { details: set(['Port 2', 'Port 3'], 12, [6, 6]), work: 32 }) === 'ports| p23 12 uops / 2 / 32 elems = 0.19', 'ports: per element', line(P, { details: set(['Port 2', 'Port 3'], 12, [6, 6]), work: 32 }));
check(line(P) === 'ports| p2 p3 the busiest, 6.00' && j(reasonParts(P)[0].rows.map((x) => x.row)) === '[0,1]', 'ports: no details', line(P));
const Z = { tp: 1.5, bottlenecks: ['Ports'], limits: limits({ Ports: 1.5 }), columns: ['Issued', 'FP1', 'FP2'], rows: [row('vpslld ymm4, ymm1, 3', [3, 1.5, 1.5])] };
check(line(Z, { details: set(['FP1', 'FP2'], 3, [3]) }) === 'ports| FP1 FP2 3 uops / 2 = 1.50', 'ports: ZEN3\'s names', line(Z, { details: set(['FP1', 'FP2'], 3, [3]) }));
// Scheduling (round 17): the busiest port, and what an even spread would allow; no details needed
const S = { ...Z, tp: 2, bottlenecks: ['Scheduling'], columns: ['Issued', 'ALU0', 'ALU1'], rows: [row('add rax, 1', [3, 2, 1])] };
check(line(S) === 'ports| ALU0 2.00 uops, the busiest port; evenly spread 1.50' && !needsDetails(reasonKinds(S)), 'Scheduling', line(S));
check(line({ ...S, rows: [row('add rax, 1', [4, 2, 2])] }) === 'ports| ALU0 ALU1 2.00 uops each, the busiest ports; evenly spread 1.50', 'Scheduling: two ports');

// the divider: equal instructions once with their number; also where it is only the nearest limit
const D = { tp: 25, bottlenecks: [], limits: limits({ Ports: 16, Dependencies: 1 }), columns: ['Port 0', 'Div'], rows: [row('div esi', [4, 6]), row('xor edx, edx', [0, 0]), row('div esi', [4, 6]), row('div ecx', [4, 12])] };
check(j(reasonKinds(D)) === '["Divider"]' && line(D) === 'div| div esi ×2 · div ecx 24.00' && reasonParts(D)[0].rows.length === 3, 'the divider', line(D));

check(line({ ...D, tp: 18, bottlenecks: ['Divider'] }) === 'div| div esi ×2 · div ecx', 'two dividers at once: no number (the sum is above the throughput)', line({ ...D, tp: 18, bottlenecks: ['Divider'] }));

// issue and the front end: uops / width where that is the limit
const I = { tp: 3, bottlenecks: ['Issue'], limits: limits({ DSB: 2, Issue: 3 }), columns: ['MITE', 'DSB', 'Issued', 'Port 0'], rows: [row('nop', [0, 12, 12, 0])] };
check(line(I, { config: { issueWidth: 4 } }) === 'issue| 12 uops / 4 = 3.00' && line(I) === 'issue| 12 uops, 3.00', 'issue', line(I, { config: { issueWidth: 4 } }));
const F = { ...I, bottlenecks: ['Decoder'], limits: limits({ Decoder: 3 }), rows: [row('add rax, rbx', [12, 0, 12, 0], 'J')] };
check(line(F) === 'decode| 12 uops, 3.00 · JCC erratum', 'decoders: the JCC erratum', line(F));
check(reasonParts({ ...F, bottlenecks: ['Something new'], limits: [] }).length === 1, 'a name this version does not know: no crash');

// the chain; several limits: the chain last
const edge = (from, to, latency, carried = false, more = {}) => ({ from, to, operand: 'YMM0', latency, carried, ...more });
const C = { tp: 5, bottlenecks: ['Dependencies', 'Ports'], limits: limits({ Ports: 5, Dependencies: 5 }), columns: ['Issued', 'Port 0'],
  rows: [row('vpaddq ymm0, ymm0, ymm1', [1, 5]), row('lock xadd qword ptr [rdi], rax', [1, 0])], criticalPath: { ratio: 5, edges: [edge(0, 1, 1), edge(1, 0, 4, true)] } };
check(j(reasonKinds(C)) === '["Ports","Dependencies"]' && line(C) === 'ports| p0 the busiest, 5.00 · chain| CHAIN' && reasonParts(C)[1].chain.total === ' = 5', 'two limits: the chain last', line(C));
const two = { ...C, bottlenecks: ['Dependencies'], criticalPath: { ratio: 2.5, edges: [edge(0, 1, 1), edge(1, 0, 4, true, { iterations: 2 })] } };
check(reasonParts(two)[0].chain.total === ' = 5 / 2 iterations = 2.50' && reasonParts(C, { work: 4 })[1].chain.total === ' = 5 / 4 elems = 1.25', 'the chain\'s total: over iterations, per element', reasonParts(two)[0].chain.total);
// through memory: the simulation's chain, though the Dependencies limit is smaller
const M = { tp: 6, bottlenecks: [], limits: limits({ Ports: 1, Dependencies: 3 }), columns: ['Issued', 'Port 0'], rows: [row('mov rax, qword ptr [rbp+0x20]', [1, 1]), row('mov qword ptr [rbp+0x20], rax', [1, 0])],
  memoryChains: [{ cycles: 6, steps: [{ row: 0, latency: 4, address: '[rbp+0x20]' }, { row: 1, latency: 2 }] }] };
check(j(reasonKinds(M)) === '["memory"]' && reasonParts(M)[0].label === 'chain' && reasonParts(M)[0].chain.steps.map((s) => s.arrow).join('') === '→↻', 'a chain through memory', j(reasonParts(M)[0]));

// nothing named: the nearest limit if it explains most of the throughput, else the stalls, by the cause most cycles had
const U = { ...P, bottlenecks: [], tp: 24 };
const issue = (slots, cause = '') => ({ issue: { width: 4, cycles: 24, iterations: 1, slots: { issued: 0, frontEnd: 0, rob: 0, rs: 0, other: 0, ...slots }, cause } });
check(j(reasonKinds({ ...U, tp: 8 })) === '["Ports"]' && j(reasonKinds(U)) === '["stalls"]' && line(U, { pending: true }) === 'stalls| …', 'nothing named: the nearest limit, or the stalls');
check(j(reasonKinds({ ...U, tp: 8, failedForwards: [{ row: 0, address: '[rsp]' }] })) === '["stalls"]', 'failed store forwarding: the stalls');
for (const [cause, text] of [['R', 'ROB full'], ['L', 'load buffer full'], ['T', 'store buffer full'], ['V', 'no free vector register'], ['G', 'no free register']]) {
  const t = line(U, { details: issue({ issued: 24, rob: 72 }, `..${cause.repeat(5)}FF`) });
  check(t === `stalls| ${text}, 75% of the issue slots lost`, `stalls: cause ${cause}`, t);
}
check(/scheduler full, 50% /.test(line(U, { details: issue({ issued: 40, rs: 48, frontEnd: 8 }) })) && /front end too slow, 25% /.test(line(U, { details: issue({ issued: 72, frontEnd: 24 }) })) && /did not fit/.test(line(U, { details: issue({ issued: 1, other: 2 }) })), 'stalls: the scheduler, the front end, other');
check(/no issue slot lost/.test(line(U, { details: issue({ issued: 96 }) })) && line(U) === 'stalls| not known' && line({ ...C, bottlenecks: [], tp: 50 }) === 'chain| CHAIN', 'stalls: none lost; no details: the chain, if there is one');

// a chain in the room there is: whole, mnemonics with the latencies, the first and the slowest steps
const step = (label, latency, arrow = '→') => ({ row: 0, label, latency, arrow, iterations: arrow === '↻' ? 1 : 0, operand: 'ymm0' });
const long = { total: ' = 11', steps: [step('vpaddq ymm0, ymm0, ymm1', 1), step('vpsrlq ymm5, ymm0, 0x2f', 1), step('vpxor ymm0, ymm0, ymm5', 1), step('vpmuludq ymm0, ymm8, ymm0', 5), step('vpsllq ymm0, ymm0, 0x20', 1), step('vpaddq ymm0, ymm0, ymm6', 2, '↻')] };
const show = (cols) => { const f = fitChain(long, cols); return f.items.map((x) => (x.gap ? '…' : `${x.text}${x.latency === undefined ? '' : ` ${x.latency}`}${x.slow ? '*' : ''}`)).join(' ') + f.total; };
const width = (cols) => { const f = fitChain(long, cols); return f.items.map((x) => (x.gap ? '… →' : `${x.text}${x.latency === undefined ? '' : ` ${x.latency}`} →`)).join(' ').length + f.total.length; };
check(show(1000) === long.steps.map((s) => s.label).join(' '), 'it fits: the instructions, no total (the Dependencies limit says it)', show(1000));
check(show(90) === 'vpaddq 1 vpsrlq 1 vpxor 1 vpmuludq 5* vpsllq 1 vpaddq 2 = 11', 'mnemonics with latencies and the total', show(90));
check(show(48) === 'vpaddq 1 … vpmuludq 5* … vpaddq 2 = 11' && show(1) === '… vpmuludq 5* … = 11', 'the first and the slowest', `${show(48)} | ${show(1)}`);
for (let c = 30; c < 200; c += 7) check(width(c) <= c, `not wider than ${c}`, `${width(c)} ${show(c)}`);
check(mnemonic('lock xadd [rdi], rax') === 'lock xadd' && mnemonic('rep movsb') === 'rep movsb' && mnemonic('vpaddq ymm0, ymm0, ymm1') === 'vpaddq', 'mnemonics with a prefix');

console.log(`${count} reason checks, ${failed} failed`);
process.exit(failed ? 1 : 0);
