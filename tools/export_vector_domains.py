#!/usr/bin/env python3
"""The reference's vectorDomain() for every instruction string of every instruction table, for the unit test of its port
(`vector_domain` in crates/wuica-core/src/sim/prep/classes.rs).

Usage: export_vector_domains.py UICA_DIR OUT.txt.gz

Writes one line per distinct instruction string, sorted: the domain ('int', 'fp', 'xlane' or '-' for none), a tab, the string.
The repository's file is crates/wuica-core/tests/vector_domain.txt.gz.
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
         d = uiCA.vectorDomain(s) or '-'
         count[d] = count.get(d, 0) + 1
         g.write(('%s\t%s\n' % (d, s)).encode())
   print('%d strings: %s' % (len(strings), ', '.join('%s %d' % kv for kv in sorted(count.items()))))


if __name__ == '__main__':
   main()
