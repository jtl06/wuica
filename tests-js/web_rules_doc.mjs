// docs/RULES.md lists every parameter whose value in ZEN3, ADL-P, ICX or ADL-E occurs in none of uiCA's original Intel
// configurations (data/uarch.json), and names no parameter that is gone. Only the column "Parameters" of its tables counts:
// the text may name parameters of the past.
// Usage: node tests-js/web_rules_doc.mjs
import fs from 'node:fs';

const MODELS = ['ZEN3', 'ADL-P', 'ICX', 'ADL-E'];
const ORIGINALS = ['SNB', 'IVB', 'HSW', 'BDW', 'SKL', 'SKX', 'KBL', 'CFL', 'CLX', 'ICL', 'TGL', 'RKL'];
const root = new URL('../', import.meta.url);
const { configs } = JSON.parse(fs.readFileSync(new URL('data/uarch.json', root)));

const value = (cpu, key) => JSON.stringify(configs[cpu][key] ?? null);
const keys = new Set(Object.values(configs).flatMap((c) => Object.keys(c)));
const isNew = (key) => MODELS.some((m) => ORIGINALS.every((o) => value(o, key) !== value(m, key)));

const named = new Set();
let column = null; // of the table that the line is in: the index of "Parameters", -1 without one
for (const line of fs.readFileSync(new URL('docs/RULES.md', root), 'utf8').split('\n')) {
  if (!line.startsWith('|')) { column = null; continue; }
  const cells = line.split('|').slice(1, -1).map((c) => c.trim());
  if (column === null) column = cells.indexOf('Parameters');
  else for (const [, name] of (cells[column] ?? '').matchAll(/`(\w+)`/g)) named.add(name);
}

const wanted = [...keys].filter(isNew);
const missing = wanted.filter((k) => !named.has(k)), gone = [...named].filter((k) => !keys.has(k));
if (missing.length) console.log(`FAIL not in docs/RULES.md (add a row, or the name to its rule): ${missing.join(', ')}`);
if (gone.length) console.log(`FAIL in docs/RULES.md, but not a parameter any more: ${gone.join(', ')}`);
if (!wanted.length || !named.size) console.log('FAIL found no parameters');
const failed = missing.length + gone.length + (wanted.length && named.size ? 0 : 1);
console.log(`${wanted.length + named.size} parameter checks, ${failed} failed`);
process.exit(failed ? 1 : 0);
