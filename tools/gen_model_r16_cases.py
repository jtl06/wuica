#!/usr/bin/env python3
"""Cases for crates/wuica/tests/model_r16.rs: the parameters of model round 16: canonicalAddresses and
memRenamingLatestStore; run by the reference with the parameters set, each case in a new process.

Usage: gen_model_r16_cases.py UICA_DIR EXTRA_OBJ_DIR OUT_DIR
EXTRA_OBJ_DIR: the object files of fixtures/extra-src/x_r16_*.s (assembled with `as`). Writes OUT_DIR/model_r16.jsonl.gz (CASES:
each parameter switched on alone in a configuration that does not have it, or switched off or given another value in one that does;
each must change the result of its block; ICX has no memory renaming, so its other parameters change nothing) and OUT_DIR/model_r16_boundary.jsonl.gz (the blocks of address_blocks.py: in the four
configurations that use the parameters with each initPolicy, in SKL with canonicalAddresses, and with each parameter changed; a part
of them with their -json output). The store that each load reads is compared by crates/wuica-core (gen_address_cases.py)."""
import gzip, json, os, subprocess, sys
from multiprocessing import Pool

TOOLS = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, TOOLS)
from address_blocks import BLOCKS
from gen_model_r15_cases import assemble, run

CODE = dict(BLOCKS)
CPUS = ['ICX', 'ZEN3', 'ADL-P', 'ADL-E']
ON, OFF = {'canonicalAddresses': True}, {'canonicalAddresses': False}
LATEST, NOT_LATEST = {'memRenamingLatestStore': True}, {'memRenamingLatestStore': False}

CASES = ([
   # (variant, base configuration, parameters, block (address_blocks.py, or an object file x_r16_*), options)
   ('on', 'SKL', ON, 'step1', [{}, {'simpleFrontEnd': True}]),
   ('on', 'SKL', ON, 'x_r16_ptr', [{}]),
   ('on', 'SKL', ON, 'x_r16_stack', [{}]),
   ('on', 'HSW', ON, 'spng_sub2', [{}]),
   ('on', 'ICL', ON, 'lea_index', [{}, {'initPolicy': 'same'}, {'initPolicy': 'stack'}]),
   ('on', 'TGL', ON, 'step_lea', [{}]),
] + [('off', c, OFF, b, [{}, {'minCycles': 3000}] if b == 'spng_sub2' else [{}]) for c in CPUS for b in ('spng_sub2', 'step2', 'x_r16_ptr')]
  + [('off', c, OFF, 'x_r16_stack', [{}]) for c in ('ICX', 'ADL-P', 'ADL-E')]
  + [
   ('latest', 'ZEN3', NOT_LATEST, 'step2', [{}]),
   ('latest', 'ADL-P', NOT_LATEST, 'step2', [{}]),
   ('latest', 'ADL-E', NOT_LATEST, 'step2', [{}]),
])
# parameters without canonicalAddresses, or without storeForwardOverlap. The rules of round 17 for loads
# whose forwarding fails need all three (canonicalAddresses, storeForwardOverlap, memRenamingWidths), so they are off, too
OLD_FAILS = {'storeForwardFailCommit': None, 'storeForwardPartialDelay': None, 'storeWriteBuffer': None}
VARIANTS = [
   ('all-old', 'ADL-P', dict(OFF, **OLD_FAILS)),
   ('all-old', 'ZEN3', dict(OFF, **OLD_FAILS)),
   ('all-old-only', 'ADL-E', dict(OFF, **OLD_FAILS, storeForwardOverlap=False)),
   ('no-overlap', 'ADL-P', dict(OLD_FAILS, storeForwardOverlap=False)),
   ('no-overlap', 'ZEN3', dict(OLD_FAILS, storeForwardOverlap=False)),
   ('no-lvn', 'ICX', {'loadValueNumbering': False}),
   ('lvn', 'ADL-E', {'loadValueNumbering': True}),
   ('no-widths', 'ADL-P', dict(OLD_FAILS, memRenamingWidths=None)),
   ('widths', 'ADL-E', {'memRenamingWidths': [32, 64]}),
   ('latest', 'ICX', LATEST),
   ('on', 'SKL', ON),
]
POLICIES = [{}, {'initPolicy': 'same'}, {'initPolicy': 'stack'}]
LOOP = ['dec r15', 'jne l']
# (variant, base configuration, parameters, block name, options)
BOUNDARY = ([('cpu', c, {}, b, o) for b, _ in BLOCKS for c in CPUS for o in POLICIES]
            + [(v, c, s, b, {}) for b, _ in BLOCKS for v, c, s in VARIANTS])
JSON_EVERY = 151  # the -json output for every 151st boundary case whose block is at most 40 bytes (and no options)


def code_of(name):
   lines = [l.strip() for l in CODE[name].split(';')]
   if 'call 1f' in lines:
      lines = ' ; '.join(lines).replace('1: ', '1:\n').split(' ; ')
   return assemble(lines + LOOP)


def write(path, lines):
   with gzip.GzipFile(path, 'wb', mtime=0) as g:
      for l in lines:
         g.write((l + '\n').encode())


if __name__ == '__main__':
   uicaDir, objDir, outDir = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]), os.path.abspath(sys.argv[3])
   import export_fixtures as ef
   ef.init(uicaDir)  # (for hexOfFile; this process simulates nothing, the cases run in new processes)
   code = {name: code_of(name) for name in CODE}
   tasks, seen = [], set()
   for v, b, p, f, opts in CASES:
      h = ef.hexOfFile(os.path.join(objDir, f + '.o')) if f.startswith('x_r16_') else code[f]
      for o in opts:
         tasks.append((uicaDir, (v, b, p, f, h, o), len(h) <= 120 and not o and v not in seen))
         seen.add(v)
   n = len(tasks)
   small = 0
   for v, b, p, name, o in BOUNDARY:
      h = code[name]
      tasks.append((uicaDir, (v, b, p, name, h, o), len(h) <= 80 and not o and small % JSON_EVERY == 0))
      small += len(h) <= 80 and not o
   with Pool(int(os.environ.get('JOBS', '5')), maxtasksperchild=1) as pool:
      lines = pool.map(run, tasks, chunksize=1)
   write(os.path.join(outDir, 'model_r16.jsonl.gz'), lines[:n])
   write(os.path.join(outDir, 'model_r16_boundary.jsonl.gz'), lines[n:])
   print(n, 'cases,', len(lines) - n, 'boundary cases,', sum('"error": ' in l for l in lines), 'input errors')
