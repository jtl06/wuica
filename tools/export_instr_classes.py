#!/usr/bin/env python3
"""The reference's isAES(), isVecOp() and isScalarVecMove() and its test for an FMA uop (wbFmaOnly) for every instruction string of every
instruction table, for the unit test of their port (`is_aes`, `is_vec_op`, `is_scalar_vec_move` and `is_fma` in
crates/wuica-core/src/sim/prep/classes.rs; see aesBypassDelay, scalarMoveIntDomain and wbFmaOnly).

Usage: export_instr_classes.py UICA_DIR OUT.txt.gz

Writes one line per distinct instruction string, sorted: 'a' if isAES, 'v' if isVecOp, 's' if isScalarVecMove, 'f' if an FMA uop (in
this order; '-' for none), a tab, the string. The repository's file is crates/wuica-core/tests/instr_classes.txt.gz.
"""
import glob, gzip, importlib, os, sys


def main():
   uicaDir, out = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
   sys.path.insert(0, uicaDir)
   os.chdir(uicaDir)
   import uiCA
   strings = set()
   for f in sorted(glob.glob(os.path.join(uicaDir, 'instrData', '*_data.py'))):
      m = importlib.import_module('instrData.' + os.path.basename(f)[:-len('.py')])
      for recs in m.instrData.values():
         strings.update(r['string'] for r in recs)
   count = {}
   with gzip.GzipFile(out, 'wb', mtime=0) as g:
      for s in sorted(strings):
         c = (('a' if uiCA.isAES(s) else '') + ('v' if uiCA.isVecOp(s) else '') + ('s' if uiCA.isScalarVecMove(s) else '')
              + ('f' if s.upper().startswith(('VFM', 'VFNM')) else '') or '-')
         count[c] = count.get(c, 0) + 1
         g.write(('%s\t%s\n' % (c, s)).encode())
   print('%d strings: %s' % (len(strings), ', '.join('%s %d' % kv for kv in sorted(count.items()))))


if __name__ == '__main__':
   main()
