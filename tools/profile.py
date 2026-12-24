#!/usr/bin/env python3
"""Profiles wuica itself on a Linux x86-64 machine (docs/PROFILING.md says which mode answers which question).

    tools/profile.py MODE [--arch ZEN3] [--cpu 4] [--repeat 1] [--out target/profile] ...

  stat              cycles, instructions, IPC, branch and cache misses per loop (perf stat)
  sample            where the time goes: a CPU profile with call stacks (perf record), written for perf, pprof and as a flame graph
  lines [REGEX]     the hottest source lines of wuica, or of its functions and files that match; the library code a line calls counts for the
                    line. After `sample`; with --from misses or --from mispredicts, of that profile
  callers KIND      the lines that allocate, copy or hash the most (KIND: allocation, copies, hashing). After `sample`
  asm REGEX         the machine code of the hottest function that matches, with the profile (after `sample`)
  topdown           what the CPU waits for: front end, speculation, back end, memory (pmu-tools' toplev; Intel only)
  misses            where the loads that miss the L1 cache are (AMD: IBS; Intel: PEBS)
  mispredicts       where the mispredicted branches are
  allocs            where the heap allocations are (valgrind's DHAT; a tenth of the loops)
  counts            instructions per function, the same in every run (valgrind's Callgrind; a tenth of the loops)
  compare OLD       this tree against the batch_tp binary OLD: same predictions? time and instructions, and the profile's difference
  keep NAME         copies the built binary to OUT/NAME, for a later `compare`

The workload is the development half of the third set of real loops (never the held-out half), predicted by examples/batch_tp.rs on
one CPU at the default window. The binary is the release build with symbols and frame pointers, in target/profiling."""
import argparse, bisect, collections, gzip, json, os, re, shutil, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BUILD = os.path.join(ROOT, 'target', 'profiling')
BIN = os.path.join(BUILD, 'release', 'examples', 'batch_tp')
HOME = os.path.expanduser('~')


def tool(name, *places):
    """the path of a profiler: on PATH, or where it is installed without root"""
    p = shutil.which(name) or next((p for p in places if os.path.exists(p)), None)
    return p or sys.exit('%s not found (docs/PROFILING.md, "The tools")' % name)


def run(cmd, **kw):
    return subprocess.run(cmd, check=True, cwd=ROOT, **kw)


def build():
    env = dict(os.environ, CARGO_TARGET_DIR=BUILD, RUSTFLAGS='-C force-frame-pointers=yes', CARGO_PROFILE_RELEASE_DEBUG='1',
               CARGO_PROFILE_RELEASE_STRIP='none')
    run(['cargo', 'build', '--release', '-q', '-p', 'wuica', '--example', 'batch_tp'], env=env)


def workload(a, part=1):
    """the input of batch_tp: every part-th development loop, --repeat times"""
    rows = []
    with gzip.open(os.path.join(ROOT, 'fixtures', 'real_loops3.jsonl.gz'), 'rt') as f:
        for line in f:
            r = json.loads(line)
            if r.get('set') == 'realloops3-dev':
                rows.append('%s %s %d\n' % (r['name'], r['hex'], r.get('alignmentOffset', 0)))
    rows = rows[::part] * a.repeat
    path = os.path.join(a.out, 'loops-%d.txt' % part)
    with open(path, 'w') as f:
        f.writelines(rows)
    return path, len(rows)


def pinned(a, cmd, stdout=subprocess.DEVNULL, **kw):
    return run(['taskset', '-c', str(a.cpu)] + cmd, stdout=stdout, **kw)


def command(a, loops, binary=BIN):
    """batch_tp on the loops; it opens its input itself, because a profiler that repeats a command does not rewind it"""
    return ['sh', '-c', 'exec "$0" data "$1" < "$2"', binary, a.arch, loops]


# ---------------------------------------------------------------------------------------------------- counters
def counters(a, events, loops, binary=BIN, runs=3):
    out = os.path.join(a.out, 'stat.csv')
    pinned(a, ['perf', 'stat', '-x', ';', '-r', str(runs), '-o', out, '-e', ','.join(events), '--'] + command(a, loops, binary))
    res = {}
    for line in open(out):
        f = line.strip().split(';')
        if len(f) > 2 and re.match(r'^[0-9.]+$', f[0]):
            # a hybrid CPU counts per kind of core: the kind that ran has the numbers
            name = re.sub(r'^cpu_\w+/([^/]+)/.*$', r'\1', f[2]).split(':')[0]
            res[name] = max(res.get(name, 0), float(f[0]))
    return res


EVENTS = ['cycles:u', 'instructions:u', 'branches:u', 'branch-misses:u', 'L1-dcache-load-misses:u', 'page-faults', 'task-clock']


def net(a, loops, binary=BIN, runs=3):
    """the counters without the start of the program and the loading of the tables (a run without loops)"""
    base = counters(a, EVENTS, '/dev/null', binary, runs)
    return {k: v - base.get(k, 0) for k, v in counters(a, EVENTS, loops, binary, runs).items()}


def stat(a):
    loops, n = workload(a)
    c = net(a, loops)
    print('%s on %d loops, one CPU, mean of 3 runs, without the loading of the tables:' % (a.arch, n))
    print('  %.3f ms per loop, %.0f k instructions per loop, IPC %.2f' % (c['task-clock'] / n, c['instructions'] / n / 1e3,
                                                                         c['instructions'] / c['cycles']))
    print('  per 1,000 instructions: %.1f branches, %.2f branch misses, %.2f L1 data misses' % tuple(
        1e3 * c.get(k, float('nan')) / c['instructions'] for k in ('branches', 'branch-misses', 'L1-dcache-load-misses')))
    print('  %.0f page faults per loop' % (c['page-faults'] / n))


# ---------------------------------------------------------------------------------------------------- samples
def record(a, event, name, loops, binary=BIN, stacks=True, freq=None):
    data = os.path.join(a.out, name + '.data')
    how = ['-F', str(freq or a.freq)] if freq is not False else []
    pinned(a, ['perf', 'record', '-q', '-e', event, '-o', data] + how + (['--call-graph', 'fp'] if stacks else ['-d']) + ['--']
           + command(a, loops, binary), stderr=subprocess.DEVNULL)
    return data


def strip_generics(name):
    """without <...>, except that a leading <Type as Trait> or <Type> becomes Type"""
    if name.startswith('<'):
        depth = 0
        for i, c in enumerate(name):
            depth += (c == '<') - (c == '>' and name[i - 1] != '-')
            if not depth:
                return strip_generics(name[1:i].split(' as ')[0].lstrip('&*').replace('mut ', '')) + strip_generics(name[i + 1:])
    out, depth = '', 0
    for i, c in enumerate(name):
        depth += c == '<'
        if not depth:
            out += c
        depth -= c == '>' and name[i - 1] != '-' and depth > 0
    return out.replace('::::', '::')


def short(name):
    """a function's name without its generic arguments and hash"""
    name = re.sub(r'\[[0-9a-f]{8,}\]', '', re.sub(r'::h[0-9a-f]{16}$', '', name))
    return re.sub(r'^wuica_core::', '', strip_generics(name)) or '?'


def ours(frame):
    """whether a frame's code is in this repository, not library code (that may be instantiated with wuica's types)"""
    name, file, _ = frame
    return bool(re.search(r'(^|/)crates/wuica', file) or not file and re.match(r'<*(wuica|xed)', name))


def stacks(data):
    """the samples of a perf.data file: {((function, file, line), ...) innermost first: samples}, inlined functions as frames"""
    out = subprocess.run(['perf', 'script', '-i', data, '--inline', '--full-source-path', '-F', 'ip,sym,dso,srcline'], stdout=subprocess.PIPE,
                         stderr=subprocess.DEVNULL, universal_newlines=True, cwd=ROOT).stdout
    res, cur = collections.Counter(), []
    for line in out.split('\n') + ['']:
        m = re.match(r'^\s+([0-9a-f]+) (.*)$', line)
        if m:
            if len(m.group(1)) < 16 or not m.group(1).startswith('ffff'):  # (a skid into the kernel is not the program's)
                w = re.match(r'^(.*) \((/[^()]*|\[[^\]]*\])\)$', m.group(2))  # (an inlined function has no file)
                sym = w.group(1) if w else m.group(2)
                if sym == '[unknown]' and w:
                    sym = '[%s]' % os.path.basename(w.group(2))
                cur.append([sym, '', 0])
        elif line.strip() and cur:
            m = re.match(r'^\s*(.+?):(\d+)', line)
            if m:
                cur[-1][1:] = [m.group(1), int(m.group(2))]
        elif not line.strip() and cur:
            res[tuple(map(tuple, cur))] += 1
            cur = []
    return res


def libc_id():
    out = subprocess.run(['perf', 'buildid-list', '-i', '/usr/lib/x86_64-linux-gnu/libc.so.6'], stdout=subprocess.PIPE,
                         stderr=subprocess.DEVNULL, universal_newlines=True).stdout.split()
    return out[0] if out else 'none'


def libc_symbols():
    """gives perf the C library's local symbols (memcpy's variants), if the libc6-dbg package is unpacked in ~/opt/libc6-dbg"""
    i = libc_id()
    debug = HOME + '/opt/libc6-dbg/usr/lib/debug/.build-id/%s/%s.debug' % (i[:2], i[2:])
    link = HOME + '/.debug/.build-id/%s/%s/debug' % (i[:2], i[2:])
    if os.path.exists(debug) and not os.path.lexists(link):
        os.makedirs(os.path.dirname(link), exist_ok=True)
        os.symlink(debug, link)


def varint(n):
    b = bytearray()
    while True:
        b.append(n & 127 | (128 if n > 127 else 0))
        n >>= 7
        if not n:
            return bytes(b)


def field(tag, v):
    return varint(tag << 3) + varint(v) if isinstance(v, int) else varint(tag << 3 | 2) + varint(len(v)) + v


def write_pprof(samples, path, kind='samples', period=1):
    """a pprof profile (github.com/google/pprof, proto/profile.proto) of `stacks`' samples"""
    strings, funcs, locs, body = {'': 0}, {}, {}, []
    s = lambda x: strings.setdefault(x, len(strings))
    body.append(field(1, field(1, s(kind)) + field(2, s('count'))))
    for st, n in samples.items():
        ids = []
        for fn, file, line in st:
            f = funcs.setdefault((short(fn), file), len(funcs) + 1)
            ids.append(locs.setdefault((f, line), len(locs) + 1))
        body.append(field(2, field(1, b''.join(map(varint, ids))) + field(2, varint(n * period))))
    for (f, line), i in locs.items():
        body.append(field(4, field(1, i) + field(4, field(1, f) + field(2, line))))
    for (name, file), i in funcs.items():
        body.append(field(5, field(1, i) + field(2, s(name)) + field(3, s(name)) + field(4, s(file))))
    body += [field(6, x.encode()) for x in strings]  # (in the order of insertion: their numbers)
    with gzip.open(path, 'wb') as f:
        f.write(b''.join(body))


def table(samples, top, title):
    """per function of wuica: its own time with that of the library code it calls (allocation, copies, iterators), and the time
    with every function it calls; then the library code by itself"""
    own, tot, lib, n = collections.Counter(), collections.Counter(), collections.Counter(), sum(samples.values())
    for st, k in samples.items():
        mine = [short(f[0]) for f in st if ours(f)]
        own[mine[0] if mine else '(outside wuica)'] += k
        for x in set(mine):
            tot[x] += k
        if library(st):
            lib[library(st)] += k
    print('%s (%d samples)\n  %6s %6s' % (title, n, 'self', 'total'))
    for x, k in own.most_common(top):
        print('  %5.1f%% %5.1f%%  %s' % (100 * k / n, 100 * tot[x] / n, x[:110]))
    print('  of it in library code: ' + ', '.join('%s %.1f%%' % (x, 100 * k / n) for x, k in lib.most_common()))


LIBRARY = [('allocation', r'\b(malloc|calloc|realloc|cfree|free|_int_\w+|malloc_consolidate|unlink_chunk)\b|alloc::alloc|__rust_|__rdl_'),
           ('copies and fills', r'mem(cpy|move|set|cmp|bcmp)|ptr::(write|read|copy)'),
           ('hashing', r'hash'), ('formatting', r'\bfmt\b|num::')]


def library(st):
    """the kind of library code that a sample is in, below the innermost function of wuica"""
    text = ' '.join(f[0] for f in st[:next((i for i, f in enumerate(st) if ours(f)), len(st))])
    return next((kind for kind, r in LIBRARY if re.search(r, text)), None)


def flame(samples, path):
    fg = shutil.which('inferno-flamegraph') or HOME + '/.cargo/bin/inferno-flamegraph'
    if os.path.exists(fg):
        text = ''.join('%s %d\n' % (';'.join(short(f[0]).replace(';', ',') for f in reversed(st)), n) for st, n in samples.items())
        with open(path, 'w') as f:
            subprocess.run([fg, '--title', 'wuica'], input=text, stdout=f, universal_newlines=True, check=True)


def sample(a, event='cycles:u', name='cpu', title='Time'):
    loops, _ = workload(a)
    s = stacks(record(a, event, name, loops))
    base = os.path.join(a.out, name)
    write_pprof(s, base + '.pb.gz', name)
    flame(s, base + '.svg')
    table(s, a.top, '%s, %s' % (title, a.arch))
    print('\n  %s.svg      flame graph, for a browser\n  %s.pb.gz    pprof -http=:8080 FILE, or -top, -peek REGEX\n  %s.data     perf report -i FILE'
          % ((os.path.relpath(base, ROOT),) * 3))


def precise(a, what):
    amd = 'AuthenticAMD' in open('/proc/cpuinfo').read()
    hybrid = os.path.exists('/sys/devices/cpu_core')
    if what == 'mispredicts':
        return sample(a, 'cpu_core/branch-misses/u' if hybrid else 'branch-misses:u', 'mispredicts', 'Mispredicted branches')
    if not amd:
        ev = 'mem_load_retired.l1_miss'
        return sample(a, 'cpu_core/%s/pp' % ev if hybrid else ev + ':pp', 'misses', 'Loads that miss L1')
    # IBS samples micro-operations of every kind, so the loads that missed are picked from the raw records
    loops, _ = workload(a)
    data = record(a, 'ibs_op//', 'misses', loops, stacks=False, freq=a.freq)
    out = subprocess.run(['perf', 'script', '-i', data, '-F', 'ip,sym,data_src'], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                         universal_newlines=True, cwd=ROOT).stdout
    own, level, loads = collections.Counter(), collections.Counter(), 0
    for line in out.split('\n'):
        m = re.search(r'\|OP LOAD\|LVL ([^|]*)\|.*\s([0-9a-f]+) (\S.*)$', line)
        if m and not m.group(2).startswith('ffff'):
            loads += 1
            level[m.group(1).strip()] += 1
            if not m.group(1).startswith(('L1', 'N/A')):
                own[short(m.group(3))] += 1
    total = max(1, sum(own.values()))
    print('Loads that miss L1, %s: %d of %d sampled loads (%s)' % (a.arch, sum(own.values()), loads,
                                                                   ', '.join('%s %d' % x for x in level.most_common())))
    for x, k in own.most_common(a.top):
        print('  %5.1f%%  %s' % (100 * k / total, x[:110]))


def source(file, line, cache={}):
    if file not in cache:
        try:
            cache[file] = open(file).read().split('\n')
        except OSError:
            cache[file] = []
    return cache[file][line - 1].strip()[:90] if 0 < line <= len(cache[file]) else ''


def lines(a, kind=None):
    s = stacks(os.path.join(a.out, a.from_profile + '.data'))
    n, res = sum(s.values()), collections.Counter()
    for st, k in s.items():
        i = next((i for i, f in enumerate(st) if ours(f)), None)
        if i is None or kind and library(st) != kind or not kind and a.what and not re.search(a.what, short(st[i][0]) + ' ' + st[i][1]):
            continue
        res[st[i]] += k
    print('%s: %.1f%% of the %d samples, by line of wuica' % (kind or a.what or 'all of wuica', 100 * sum(res.values()) / n, n))
    for (fn, file, line), k in res.most_common(a.top):
        print('  %5.1f%%  %-44s %s' % (100 * k / n, '%s:%d' % (re.sub('^(.*/)?crates/|/src(?=/)', '', file), line), source(os.path.join(ROOT, file), line)))


def callers(a):
    kind = next((k for k, _ in LIBRARY if k.startswith(a.what)), None)
    lines(a, kind or sys.exit('KIND is one of: ' + ', '.join(k for k, _ in LIBRARY)))


def asm(a):
    data = os.path.join(a.out, a.from_profile + '.data')
    report = run(['perf', 'report', '-i', data, '--no-children', '-g', 'none', '--stdio', '-F', 'sym'], stdout=subprocess.PIPE,
                 stderr=subprocess.DEVNULL, universal_newlines=True).stdout
    names = [m.group(1) for m in re.finditer(r'^\s*\[\.\] (.*\S)', report, re.M) if re.search(a.what, m.group(1))]
    if not names:
        sys.exit('no function with samples matches %s (an inlined function is in its caller: see `lines`)' % a.what)
    print('%s%s' % (names[0], ' (also: %s)' % ', '.join(names[1:4]) if names[1:] else ''), flush=True)
    subprocess.run(['perf', 'annotate', '--stdio', '-i', data, names[0]], stderr=subprocess.DEVNULL)  # (`| head` may end it early)


# ---------------------------------------------------------------------------------------------------- pmu-tools, valgrind
def topdown(a):
    loops, _ = workload(a)
    t = tool('toplev.py', HOME + '/opt/pmu-tools/toplev.py')
    hybrid = ['--cputype', 'core'] if os.path.exists('/sys/devices/cpu_core') else []
    pinned(a, [sys.executable, t, '-l2', '--no-desc', '--user', '--single-thread', '--no-multiplex', '-v'] + hybrid + ['--'] + command(a, loops))


def valgrind(a, args, part=10):
    loops, n = workload(a, part)
    vg = tool('valgrind', HOME + '/opt/valgrind/usr/bin/valgrind')
    lib = HOME + '/opt/valgrind/usr/libexec/valgrind'
    env = dict(os.environ, **({'VALGRIND_LIB': lib} if os.path.exists(lib) else {}))
    symbols = HOME + '/opt/libc6-dbg/usr/lib/debug'
    if os.path.exists(symbols):
        args = ['--extra-debuginfo-path=' + symbols] + args
    pinned(a, ['sh', '-c', 'exec "$@" < "$0"', loops, vg, '-q'] + args + [BIN, 'data', a.arch], env=env)
    return n


def allocs(a):
    out = os.path.join(a.out, 'dhat.json')
    n = valgrind(a, ['--tool=dhat', '--num-callers=24', '--dhat-out-file=' + out])
    d = json.load(open(out))
    frame = lambda i: re.sub(r'^0x[0-9A-F]+: ', '', d['ftbl'][i])
    sites = collections.defaultdict(lambda: [0, 0])
    for p in d['pps']:
        fr = [frame(i) for i in p['fs']]
        if any(re.search(r'load_uarch|load_arch|from_json', x) for x in fr):
            continue  # (the tables, once per program)
        f = next((x for x in fr if re.search(r'\bwuica', x)), fr[-1] if fr else '?')
        sites[f][0] += p['tbk']
        sites[f][1] += p['tb']
    blocks, size = sum(v[0] for v in sites.values()), sum(v[1] for v in sites.values())
    print('%s on %d loops: %.0f allocations and %.0f kB per loop, without the loading of the tables' % (a.arch, n, blocks / n, size / n / 1e3))
    print('  %10s %8s  %s' % ('per loop', 'kB', 'the innermost function of wuica'))
    for f, (k, b) in sorted(sites.items(), key=lambda x: -x[1][0])[:a.top]:
        m = re.match(r'(.*) \((.*)\)$', f)
        print('  %10.1f %8.1f  %s  %s' % (k / n, b / n / 1e3, short(m.group(1))[:80] if m else f[:80], m.group(2) if m else ''))


def counts(a):
    out = os.path.join(a.out, 'callgrind.out')
    n = valgrind(a, ['--tool=callgrind', '--callgrind-out-file=' + out])
    ann = tool('callgrind_annotate', HOME + '/opt/valgrind/usr/bin/callgrind_annotate')
    text = run([ann, '--threshold=95', out], stdout=subprocess.PIPE, universal_newlines=True).stdout
    # Callgrind does not find the C library's local symbols (its allocator, memcpy's variants): by address
    local = []
    for debug in subprocess.run(['find', HOME + '/opt/libc6-dbg', '-name', libc_id()[2:] + '.debug'], stdout=subprocess.PIPE,
                                universal_newlines=True).stdout.split():
        nm = subprocess.run(['nm', '-n', debug], stdout=subprocess.PIPE, universal_newlines=True).stdout
        local = [(int(x[0], 16), x[2]) for x in (y.split() for y in nm.split('\n')) if len(x) == 3 and x[1] in 'tTiW']
    at = lambda m: local[bisect.bisect(local, (int(m.group(1), 16), '~')) - 1][1] if local else m.group(0)
    text = re.sub(r'\?\?\?:0x([0-9a-f]+)', at, text)
    print('Instructions, %s on %d loops:' % (a.arch, n))
    shown = 0
    for line in text.split('\n'):
        m = re.match(r'^\s*([\d,]+) \(([ \d.]+)%\)\s+(.*)$', line)
        if m and shown <= a.top:
            shown += 1
            print('  %14s %5s%%  %s' % (m.group(1), m.group(2).strip(), os.path.relpath(m.group(3).split(' [')[0], ROOT) if m.group(3).startswith(ROOT) else m.group(3).split(' [')[0][-120:]))


# ---------------------------------------------------------------------------------------------------- before and after
def compare(a):
    old = os.path.abspath(a.what)
    loops, n = workload(a)
    outs = []
    for b in (old, BIN):
        out = os.path.join(a.out, 'pred-%d.txt' % len(outs))
        with open(out, 'w') as f:
            pinned(a, command(a, loops, b), stdout=f)
        outs.append(open(out).read())
    if outs[0] != outs[1]:
        d = sum(x != y for x, y in zip(*(o.split('\n') for o in outs)))
        print('PREDICTIONS DIFFER on %d of %d loops' % (d, n))
    else:
        print('predictions: the same on all %d loops (examples/golden.rs compares whole responses)' % n)
    c = [net(a, loops, b) for b in (old, BIN, old, BIN)]  # interleaved: a drift of the clock shows
    for k, name in (('cycles', 'cycles'), ('instructions', 'instructions'), ('branch-misses', 'branch misses'), ('page-faults', 'page faults')):
        x, y = (c[0][k] + c[2][k]) / 2, (c[1][k] + c[3][k]) / 2
        spread = max(abs(c[0][k] - c[2][k]) / x, abs(c[1][k] - c[3][k]) / y) * 100
        print('  %-14s %14.0f -> %14.0f per loop  %+6.2f %%  (repeats within %.2f %%)' % (name, x / n, y / n, 100 * (y / x - 1), spread))
    for name, b in (('old', old), ('new', BIN)):
        write_pprof(stacks(record(a, 'cycles:u', name, loops, b)), os.path.join(a.out, name + '.pb.gz'))
    pp = shutil.which('pprof') or HOME + '/.local/bin/pprof'
    if os.path.exists(pp):
        run([pp, '-top', '-nodecount=%d' % a.top, '-diff_base', os.path.join(a.out, 'old.pb.gz'), os.path.join(a.out, 'new.pb.gz')])


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('mode', choices=['stat', 'sample', 'lines', 'callers', 'asm', 'topdown', 'misses', 'mispredicts', 'allocs', 'counts', 'compare', 'keep'])
    p.add_argument('what', nargs='?')
    p.add_argument('--arch', default='ZEN3', help='the CPU that wuica simulates')
    p.add_argument('--cpu', type=int, default=4, help='the CPU of this machine to run on')
    p.add_argument('--repeat', type=int, default=1)
    p.add_argument('--freq', type=int, default=1999)
    p.add_argument('--from', dest='from_profile', default='cpu', help='lines, callers, asm: cpu, misses or mispredicts')
    p.add_argument('--top', type=int, default=25)
    p.add_argument('--out', default=os.path.join(ROOT, 'target', 'profile'))
    a = p.parse_args()
    a.out = os.path.abspath(a.out)
    if a.mode in ('callers', 'asm', 'compare', 'keep') and not a.what:
        p.error(a.mode + ' needs an argument')
    os.makedirs(a.out, exist_ok=True)
    libc_symbols()
    if a.mode not in ('lines', 'callers', 'asm'):
        build()
    if a.mode == 'keep':
        shutil.copy2(BIN, os.path.join(a.out, a.what))
        print(os.path.relpath(os.path.join(a.out, a.what), os.getcwd()))
    elif a.mode in ('misses', 'mispredicts'):
        precise(a, a.mode)
    else:
        {'stat': stat, 'sample': sample, 'lines': lines, 'callers': callers, 'asm': asm, 'topdown': topdown, 'allocs': allocs, 'counts': counts,
         'compare': compare}[a.mode](a)


if __name__ == '__main__':
    main()
