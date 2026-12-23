#!/usr/bin/env python3
"""Exports the instruction tables and microarchitecture configurations of a uiCA installation as JSON, for wuica.

Usage: export_data.py [--with CHANGE,...] UICA_DIR OUT_DIR

Writes OUT_DIR/arch/<NAME>.json for each instruction table (instrData/<NAME>_data.py) and OUT_DIR/uarch.json with the
configurations (microArchConfigs.py) and port lists (instrData/uArchInfo.py).

The tables are derived from uops.info's instructions.xml. uops.info states no license for its data: do not redistribute the
output without the authors' permission.

Conversions (JSON has no tuples, sets or non-string keys):
- the keys of the latency dicts ('lat', 'lat_SR'), which are tuples like ('REG1', 'REG0') or ('MEM0', 'REG0', 'addr'), are joined with ','
- sets ('flagsR', 'flagsW', 'macroFusible') become sorted lists (they are only used for membership tests)
- tuples become lists; integer dict keys (LSDUnrolling) become strings
- dicts keep their order (it matters, e.g., for 'ports')
Integers and floats are kept apart (8 vs. 8.0), as the Python code computes with them as they are.

--with: changes of ICX's table that the reference does not have (measured on a Xeon Gold 6314U in model round 17, not adopted; without the
option the tables are the reference's):
- icx-indexed-rmw: read-modify-write forms whose ports with an index have more store-data uops than the base form (62 forms: INC, DEC, NOT, shifts
  and rotates by an immediate, BTC, BTR, BTS) use the ports of the base form
- icx-gathers: gathers with ICL's entries and the measured throughput. ICX's data come from RKL, which was measured with the microcode that
  mitigates Gather Data Sampling; a machine with the mitigation is much slower than these numbers
"""
import argparse, glob, importlib, json, os, re, sys


def conv(x):
   if isinstance(x, dict):
      return {(','.join(k) if isinstance(k, tuple) else str(k)): conv(v) for k, v in x.items()}
   if isinstance(x, (set, frozenset)):
      return sorted(conv(v) for v in x)
   if isinstance(x, (list, tuple)):
      return [conv(v) for v in x]
   return x


def entries(m):
   return [(iform, d) for iform, l in m.instrData.items() for d in l]


def indexedRmw(icx, icl):
   for _, d in entries(icx):
      p = icx.perfData[d['perfData']]
      if 'ports_I' in p and p['ports_I'].get('49', 0) > p['ports'].get('49', 0):
         icx.perfData.append({k: v for k, v in p.items() if k != 'ports_I'})
         d['perfData'] = len(icx.perfData) - 1
         yield d['string']


# cycles per gather, by the width of the destination, or of the index if it has more elements than the destination (64-bit index, 32-bit elements)
GATHER_TP = {'32': {'XMM': 3.0, 'YMM': 5.0, 'ZMM': 14.2}, '64': {'XMM': 2.0, 'YMM': 3.0, 'ZMM': 7.1}}


def gathers(icx, icl):
   key = lambda m, iform, d: (iform, d['string'], sorted(m.attrData[d['attr']].items()))
   for iform, d in entries(icx):
      r = re.match(r'VP?GATHER(D|Q)(D|Q|PS|PD) \((.MM), .*VSIB_(.MM)', d['string'])
      if not r:
         continue
      other = [e for e in icl.instrData[iform] if key(icl, iform, e) == key(icx, iform, d)]
      assert len(other) == 1, d['string']
      index, elements, dest, vsib = r.groups()
      narrow = elements in ('D', 'PS')
      tp = GATHER_TP['32' if narrow and index == 'D' else '64'][vsib if narrow else dest]
      icx.perfData.append({**icl.perfData[other[0]['perfData']], 'TP_MS': tp})
      d['perfData'] = len(icx.perfData) - 1
      yield d['string']


# parameters that the reference does not have, off in every configuration (docs/DESIGN.md)
WUICA_ONLY = {'twoSlotFusedMem': False, 'twoSlotOpCache': False, 'unsplitPairs': False, 'dispatchBranches': 0}

CHANGES = {'icx-indexed-rmw': indexedRmw, 'icx-gathers': gathers}


def main():
   parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
   parser.add_argument('--with', dest='changes', default='', help='changes of the ICX table, separated by commas: ' + ', '.join(CHANGES))
   parser.add_argument('uicaDir')
   parser.add_argument('outDir')
   args = parser.parse_args()
   uicaDir, outDir = os.path.abspath(args.uicaDir), os.path.abspath(args.outDir)
   sys.path.insert(0, uicaDir)
   os.chdir(uicaDir)
   os.makedirs(os.path.join(outDir, 'arch'), exist_ok=True)

   from microArchConfigs import MicroArchConfigs
   import instrData.uArchInfo as uArchInfo

   for change in filter(None, args.changes.split(',')):
      changed = list(CHANGES[change](*(importlib.import_module('instrData.%s_data' % n) for n in ('ICX', 'ICL'))))
      print('%s: %d entries' % (change, len(changed)))

   for f in sorted(glob.glob(os.path.join(uicaDir, 'instrData', '*_data.py'))):
      name = os.path.basename(f)[:-len('_data.py')]
      m = importlib.import_module('instrData.' + name + '_data')
      data = {'instrData': conv(m.instrData), 'attrData': conv(m.attrData), 'perfData': conv(m.perfData)}
      p = os.path.join(outDir, 'arch', name + '.json')
      with open(p, 'w') as out:
         json.dump(data, out, separators=(',', ':'))
      print('%-8s %6d iforms, %5d perf entries, %7.2f MB' % (name, len(m.instrData), len(m.perfData), os.path.getsize(p) / 1e6))

   configs = {}
   for key, c in MicroArchConfigs.items():
      d = conv(vars(c))
      assert not (WUICA_ONLY.keys() & d.keys())
      d.update(WUICA_ONLY)
      for n in dir(type(c)):  # properties, e.g. rmwForwardDelay
         if isinstance(getattr(type(c), n), property):
            d[n] = conv(getattr(c, n))
      configs[key] = d
   with open(os.path.join(outDir, 'uarch.json'), 'w') as out:
      json.dump({'allPorts': conv(uArchInfo.allPorts), 'ALUPorts': conv(uArchInfo.ALUPorts), 'configs': configs}, out, indent=1)
   print('%d configurations: %s' % (len(configs), ' '.join(configs)))


if __name__ == '__main__':
   main()
