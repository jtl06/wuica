#!/usr/bin/env python3
"""Cases for the tests in crates/wuica-core/src/canonical/tests.rs: which store each load reads and whether memory renaming applies,
as the reference's renamer decides it, and the edges of the reference's latency graph. A wrong store often leaves the throughput
unchanged (a renamed load and an independent one can take the same time), so the printed result does not show it.

Usage: gen_address_cases.py UICA_DIR OUT_FILE
The blocks are those of address_blocks.py and N_RANDOM random ones, with canonicalAddresses in ICX, ZEN3, ADL-P, ADL-E and SKL. A line
of OUT_FILE: name, arch, set (parameters), initPolicy, the instruction objects (operands, instrs), reads and graph.
reads: for each round from FIRST_ROUND on, the load uops with an address, in program order: 'I' (the instruction of the load), or
'I<S.D' and flags if it reads a store (S: the instruction of the store, D: how many rounds before the load, r: renamed, f: the
forwarding fails). graph: for each edge, in the order in which they are made, 'source>target:cost/time' (operand numbers)."""
import contextlib, gzip, io, json, os, sys
from multiprocessing import Pool

TOOLS = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, TOOLS)
from address_blocks import BLOCKS, random_block
from gen_model_r16_cases import CPUS, code_of, assemble, LOOP

N_RANDOM = 400
FIRST_ROUND, LAST_ROUND = 8, 13
MIN_ITERATIONS, MIN_CYCLES = 24, 100
POLICIES = ['diff', 'same', 'stack']


def run(task):
   uicaDir, name, hexStr, arch, params, policy = task
   import export_fixtures as ef
   ef.init(uicaDir)
   uiCA, xed = ef.uiCA, ef.xed
   cfg = ef.M[arch]
   for k, v in params.items():
      assert hasattr(cfg, k), k
      setattr(cfg, k, v)
   log, instructions = {}, []

   class LoggingRenamer(uiCA.Renamer):
      def cycle(self, *args):
         uops = super().cycle(*args)
         for u in (u for f in uops for u in f.getUnfusedUops()):
            if u.prop.isLoadUop and (u.prop.memAddr is not None) and (u.prop.instr.uops or isinstance(u, uiCA.StackSyncUop)):
               log.setdefault(u.instrI.rnd, []).append(u)
         return uops

   getInstructions = uiCA.getInstructions
   uiCA.Renamer = LoggingRenamer
   uiCA.getInstructions = lambda *a, **k: instructions.extend(getInstructions(*a, **k)) or instructions
   with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
      uiCA.runSimulation(xed.disasHex(hexStr, chip=cfg.XEDName), cfg, 0, policy, False, False, False, MIN_ITERATIONS, MIN_CYCLES)
   index = {id(instr): i for i, instr in enumerate(instructions)}

   def read(u):
      s, sbe = str(index[id(u.prop.instr)]), u.storeBufferEntry
      if sbe is None:
         return s
      store = sbe.uops[0]
      renamed = u.prop.instr.memRenaming and not u.memRenamingBlocked
      return '%s<%d.%d%s%s' % (s, index[id(store.prop.instr)], u.instrI.rnd - store.instrI.rnd, 'r' * bool(renamed), 'f' * bool(u.forwardFails))

   reads = [' '.join(read(u) for u in log.get(rnd, ())) for rnd in range(FIRST_ROUND, LAST_ROUND + 1)]
   ops = ef.Operands()
   instrs = [ef.instrToDict(instr, i, ops, index) for i, instr in enumerate(instructions)]
   import facile
   edgesInOrder = []
   Edge = facile.LatGraphEdge
   def logged(*a, **k):
      e = Edge(*a, **k)
      edgesInOrder.append(e)
      return e
   facile.LatGraphEdge = logged
   facile.generateLatencyGraph(instructions, cfg, policy)
   graph = ' '.join('%d>%d:%d/%d' % (ops.id(e.source), ops.id(e.target), e.cost, e.time) for e in edgesInOrder)
   return json.dumps({'name': name, 'arch': arch, 'set': params, 'initPolicy': policy, 'operands': ops.list, 'instrs': instrs, 'reads': reads,
                      'graph': graph}, separators=(',', ':'))


if __name__ == '__main__':
   uicaDir, out = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
   named = [(name, code_of(name)) for name, _ in BLOCKS]
   randoms = [('random_%d' % i, assemble([l.strip() for l in random_block(i).split(';')] + LOOP)) for i in range(N_RANDOM)]
   on = {'canonicalAddresses': True}
   tasks = [(uicaDir, n, h, c, {}, 'diff') for n, h in named for c in CPUS]
   tasks += [(uicaDir, n, h, 'SKL', on, 'diff') for n, h in named]
   tasks += [(uicaDir, n, h, CPUS[(i + k) % 4], {}, p) for i, (n, h) in enumerate(named) for k, p in enumerate(POLICIES[1:])]
   tasks += [(uicaDir, n, h, (CPUS + ['SKL'])[i % 5], on, POLICIES[i // 5 % 3]) for i, (n, h) in enumerate(randoms)]
   with Pool(int(os.environ.get('JOBS', '5')), maxtasksperchild=1) as pool:
      lines = pool.map(run, tasks, chunksize=1)
   with gzip.GzipFile(out, 'wb', mtime=0) as g:
      for l in lines:
         g.write((l + '\n').encode())
   print(len(lines), 'cases')
