#!/usr/bin/env python3
"""Checks that the deliberate breaks (tools/r*_breaks/breaks.py) still fit the source: the old text of each one is exactly once in its file.

Usage: check_breaks.py [--build] [SET...]     (SET: r11, r17_final, ...; default: all)
--build: also applies each break in turn, runs `cargo check -p wuica-core --lib` and restores the file (a break that does not compile
makes no test fail, so its redtest.sh would show nothing). Prints the breaks that do not fit; the exit code is 1 if there is one."""
import glob, importlib.util, os, subprocess, sys

TOOLS = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(TOOLS)


def load(d):
   """the dict of a set: name -> (file, old, new, description)"""
   sys.path.insert(0, d)
   sys.modules.pop('breaks', None)
   spec = importlib.util.spec_from_file_location('breaks', os.path.join(d, 'breaks.py'))
   m = importlib.util.module_from_spec(spec)
   spec.loader.exec_module(m)
   sys.path.remove(d)
   return m.BREAKS


def builds(path, source, old, new):
   try:
      with open(path, 'w') as f:
         f.write(source.replace(old, new))
      p = subprocess.run(['cargo', 'check', '-q', '-p', 'wuica-core', '--lib'], cwd=ROOT, capture_output=True, text=True)
   finally:
      with open(path, 'w') as f:
         f.write(source)
   return '' if p.returncode == 0 else next((l for l in p.stderr.splitlines() if l.startswith('error')), 'error')


if __name__ == '__main__':
   sys.dont_write_bytecode = True
   build, sets = '--build' in sys.argv, [a for a in sys.argv[1:] if a != '--build']
   n = bad = 0
   for d in sorted(glob.glob(os.path.join(TOOLS, 'r*_breaks'))):
      name = os.path.basename(d)[:-len('_breaks')]
      if sets and name not in sets:
         continue
      for b, (f, old, new, *_) in load(d).items():
         n += 1
         path = os.path.join(ROOT, f)
         source = open(path).read()
         k = source.count(old)
         error = 'its text is %d times in %s' % (k, f) if k != 1 else 'it changes nothing' if old == new else builds(path, source, old, new) if build else ''
         if error:
            bad += 1
            print('%s %s: %s' % (name, b, error), flush=True)
   print('%d breaks, %d do not fit' % (n, bad))
   sys.exit(bad != 0)
