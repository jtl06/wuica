#!/usr/bin/env python3
"""Cases for crates/wuica/tests/model_r12.rs: the parameters of model round 12 (complexAddressLoadDelay, schedulerQueues in ZEN3,
sharedThroughputKeys), run by the reference with the parameters set, each case in a new process.

Usage: gen_model_r12_cases.py UICA_DIR EXTRA_OBJ_DIR OUT_DIR
EXTRA_OBJ_DIR: the object files of fixtures/extra-src/x_r12_*.s (assembled with `as`). Writes OUT_DIR/model_r12.jsonl.gz (CASES:
each parameter switched on alone in a configuration that does not have it, switched off in ZEN3, or given another value; each must
change the result of its block) and OUT_DIR/model_r12_boundary.jsonl.gz (BOUNDARY: small blocks at the edges of each mechanism,
assembled here with `as`; every address form that the rule distinguishes, queues around the size at which issue stops, prefixes
that match part of a family, keys that share a name with another resource). The -json output is kept for the first case of each
variant whose block is small (the traces are most of the files' size)."""
import gzip, json, os, subprocess, sys, tempfile
from multiprocessing import Pool

TOOLS = os.path.dirname(os.path.abspath(__file__))
ZEN3_KEYS = [['lanecross', ['VEXTRACTI128 ', 'VEXTRACTF128 ', 'VINSERTI128 ', 'VINSERTF128 ', 'VPERM2I128 ', 'VPERM2F128 ', 'VPERMQ (YMM',
                            'VPERMPD (YMM', 'VPERMD (YMM', 'VPERMPS (YMM', 'VPBROADCASTB (YMM', 'VPBROADCASTW (YMM', 'VPBROADCASTD (YMM',
                            'VPBROADCASTQ (YMM', 'VBROADCASTSS (YMM', 'VBROADCASTSD (YMM', 'VBROADCASTI128 ', 'VBROADCASTF128 ',
                            'VPMOVZXBW (YMM', 'VPMOVZXBD (YMM', 'VPMOVZXBQ (YMM', 'VPMOVZXWD (YMM', 'VPMOVZXWQ (YMM', 'VPMOVZXDQ (YMM',
                            'VPMOVSXBW (YMM', 'VPMOVSXBD (YMM', 'VPMOVSXBQ (YMM', 'VPMOVSXWD (YMM', 'VPMOVSXWQ (YMM', 'VPMOVSXDQ (YMM']]]


def queues(n):
   return [['ag', n], ['bh', n], ['ci', n], ['dq', n]]


CASES = [
   # (variant, base configuration, parameters, file, options)
   ('addr', 'SKL', {'complexAddressLoadDelay': 1}, 'x_r12_addr', [{}]),
   ('addr', 'ICX', {'complexAddressLoadDelay': 1}, 'x_r12_addr', [{}]),
   ('addr', 'ADL-P', {'complexAddressLoadDelay': 1}, 'x_r12_addr', [{}, {'simpleFrontEnd': True}]),
   ('addr2', 'HSW', {'complexAddressLoadDelay': 2}, 'x_r12_addr', [{}]),
   ('zen3-noaddr', 'ZEN3', {'complexAddressLoadDelay': 0}, 'x_r12_addr', [{}, {'initPolicy': 'same'}]),
   ('zen3-addr2', 'ZEN3', {'complexAddressLoadDelay': 2}, 'x_r12_addr', [{}]),
   ('zen3-noqueues', 'ZEN3', {'schedulerQueues': [], 'queueBinding': []}, 'x_r12_queue', [{}]),
   ('zen3-noqueues', 'ZEN3', {'schedulerQueues': [], 'queueBinding': []}, 'x_r12_addr', [{}]),
   ('zen3-queues20', 'ZEN3', {'queueBinding': [], 'schedulerQueues': queues(20)}, 'x_r12_queue', [{}]),
   ('zen3-queues5', 'ZEN3', {'queueBinding': [], 'schedulerQueues': [['a', 20], ['b', 20], ['c', 20], ['d', 20], ['ghiq', 40]]}, 'x_r12_queue', [{}]),
   ('queues4', 'SKL', {'schedulerQueues': [['06', 16], ['15', 16], ['23', 12], ['47', 8]]}, 'x_r12_queue', [{}]),
   ('zen3-nokeys', 'ZEN3', {'sharedThroughputKeys': []}, 'x_r12_lanecross', [{}]),
   ('zen3-nokeys', 'ZEN3', {'sharedThroughputKeys': []}, 'x_r12_lanecross_mem', [{}]),
   # (in the Intel tables, only a few instructions have a TP of their own, e.g. dividers and locked instructions; ZEN3's key changes
   # nothing there, see the boundary cases 'lane-zen3keys')
   ('keys', 'SKL', {'sharedThroughputKeys': [['intdiv', ['DIV ', 'IDIV ']]]}, 'x_div', [{}]),
   ('keys', 'HSW', {'sharedThroughputKeys': [['div', ['DIV ', 'IDIV ']], ['fpdiv', ['VDIVPS ', 'DIVSD ']]]}, 'x_div', [{}]),
   ('keys', 'ADL-P', {'sharedThroughputKeys': [['fpdiv', ['VDIVPD ', 'VSQRTPD ']]]}, 'asm:fpdiv', [{}, {'noMacroFusion': True}]),
   ('zen3-keys-partial', 'ZEN3', {'sharedThroughputKeys': [['lanecross', ['VPERMQ (YMM, YMM', 'VEXTRACTI128 (XMM']]]}, 'x_r12_lanecross', [{}]),
   ('zen3-keys-two', 'ZEN3', {'sharedThroughputKeys': [['ext', ['VEXTRACTI128 ', 'VINSERTI128 ']], ['perm', ['VPERMQ ', 'VPERM2I128 ']]]},
    'x_r12_lanecross', [{}]),
   ('zen3-keys-other', 'ZEN3', {'sharedThroughputKeys': [['shuf', ['VPSHUFB ', 'VPERMPD ', 'VPMOVSXWD ']]]}, 'x_r12_lanecross_mem', [{}]),
]
# blocks of CASES given here (file 'asm:NAME')
INLINE = {'fpdiv': ['vdivpd ymm0, ymm1, ymm2', 'vsqrtpd ymm3, ymm4', 'vdivpd ymm5, ymm1, ymm2', 'vsqrtpd ymm6, ymm4', 'dec rcx', 'jne l']}
KEEP_JSON = {'addr', 'zen3-noaddr', 'zen3-noqueues', 'zen3-nokeys', 'keys', 'zen3-keys-partial'}

LOOP = ['dec rcx', 'jne l']
# address forms on a chain through rax (each block: the form, then the loop); the comment says what the rule makes of it
ADDR = [
   ('i1', ['mov rax, qword ptr [rdi+rax]']),                       # base + index: no delay
   ('i2', ['mov rax, qword ptr [rdi+rax*2]']),                     # scale 2
   ('i8', ['mov rax, qword ptr [rdi+rax*8]']),
   ('i1d', ['mov rax, qword ptr [rdi+rax*1+8]']),                  # base + index + displacement
   ('i1dneg', ['mov rax, qword ptr [rdi+rax-8]']),
   ('i1d32', ['movzx eax, byte ptr [rdi+rax+0x80]']),
   ('i1d0', ['.byte 0x48, 0x8b, 0x44, 0x07, 0x00']),               # mov rax, [rdi+rax*1+0x0]: a displacement of 0 is none
   ('bp_i1', ['mov rax, qword ptr [rbp+rax]']),                    # (encoded with a displacement of 0)
   ('r13_i1', ['mov rax, qword ptr [r13+rax]']),
   ('r12_i1d', ['mov rax, qword ptr [r12+rax+8]']),
   ('sp_i1d', ['mov rax, qword ptr [rsp+rax+8]']),
   ('nob_i1d', ['mov rax, qword ptr [rax*1+0x10]']),               # index without base, scale 1: no delay
   ('nob_i2d', ['mov rax, qword ptr [rax*2+0x10]']),               # index without base, scale 2
   ('nob_i8', ['mov rax, qword ptr [rax*8]']),
   ('riz2', ['.byte 0x48, 0x8b, 0x44, 0x67, 0x08', 'add rax, rdi']), # mov rax, [rdi+riz*2+8]: no index (scale 2 in the SIB byte)
   ('b', ['mov rax, qword ptr [rax]']),
   ('bd', ['mov rax, qword ptr [rax+8]']),
   ('rip', ['mov rdx, qword ptr [rip+0x100]', 'add rax, rdx']),
   ('a32_i2', ['mov eax, dword ptr [edi+eax*2]']),
   ('movsx_i1d', ['movsx rax, word ptr [rdi+rax+2]']),
   ('lop_i4', ['add rax, qword ptr [rdi+rax*4]']),
   ('lop_i1', ['add rax, qword ptr [rdi+rax]']),
   ('vec_i1d', ['vmovq xmm0, qword ptr [rdi+rax+8]', 'vmovq rax, xmm0']),
   ('vec_i1', ['vmovq xmm0, qword ptr [rdi+rax]', 'vmovq rax, xmm0']),
   ('vlop_i2', ['vpaddd ymm0, ymm0, ymmword ptr [rdi+rax*2]', 'vmovq rax, xmm0']),
   ('rmw_i2', ['add qword ptr [rdi+rax*2], rax', 'mov rax, qword ptr [rdi+rax*2]']),
   ('store_i8', ['mov qword ptr [rsi+rax*8], rdx', 'add rax, rdx']),   # a store: no load uop
   ('lea_i8d', ['lea rax, [rdi+rax*8+8]']),                        # no load
   ('cmpjcc_i4d', ['mov rax, qword ptr [rdi+rax+8]', 'cmp qword ptr [rdi+rax*4+4], rdx', 'jne l']),
   ('pop_push', ['pop rax', 'push rax', 'mov rax, qword ptr [rsp+rax*2]']),
   ('gather', ['vpgatherdd ymm0, [rdi+ymm1*4], ymm2', 'vmovd eax, xmm0', 'vpbroadcastd ymm1, xmm0']),
   ('prefetch', ['prefetcht0 [rdi+rax*8]', 'mov rax, qword ptr [rdi+rax]']),
]
ADDR_PARAMS = [('addr', 'ZEN3', {}), ('addr-2', 'ZEN3', {'complexAddressLoadDelay': 2}), ('addr-neg', 'ZEN3', {'complexAddressLoadDelay': -1}),
               ('addr', 'SKL', {'complexAddressLoadDelay': 1}), ('addr-3', 'ADL-P', {'complexAddressLoadDelay': 3})]

# the window of x_r12_queue.s with N fillers of a kind
def window(n, kind):
   regs = ['r8', 'r9', 'r10', 'r11', 'r12']
   f = {'imul': 'imul %s, rbx, 3', 'rorx': 'rorx %s, rbx, 5', 'lea': 'lea %s, [rbx+1]'}[kind]
   return (['vmulsd xmm0, xmm0, xmm15'] * 20 + ['vmovq rbx, xmm0', 'and rbx, r13'] + [f % regs[i % 5] for i in range(n)]
           + ['vmulsd xmm1, xmm1, xmm15'] * 20)
QUEUE = ([('imul%d' % n, 'queue', 'ZEN3', {}, window(n, 'imul')) for n in (20, 22, 23, 24, 25, 26, 28)]
         + [('imul%d' % n, 'queue-%d' % s, 'ZEN3', {'schedulerQueues': queues(s)}, window(n, 'imul')) for s in (24, 25, 27) for n in (22, 23, 24, 25)]
         + [('rorx%d' % n, 'queue', 'ZEN3', {}, window(n, 'rorx')) for n in (40, 44, 46, 48)]
         + [('lea%d' % n, 'queue', 'ZEN3', {}, window(n, 'lea')) for n in (80, 84, 88)]
         + [('imul%d' % n, 'queue-4', 'SKL', {'schedulerQueues': [['06', 16], ['15', 16], ['23', 12], ['47', 8]]}, window(n, 'imul'))
            for n in (10, 11, 12, 13)])

def two(a, b):
   return [a % 0, a % 1, b % 2, b % 3]
LANE = [
   ('ext_ins', two('vextracti128 xmm%d, ymm13, 1', 'vinserti128 ymm%d, ymm13, xmm14, 1')),
   ('zxy_zxx', two('vpmovzxbw ymm%d, xmm13', 'vpmovzxbw xmm%d, xmm13')),              # the xmm form is not in the key
   ('pq_pqm', two('vpermq ymm%d, ymm13, 0xd8', 'vpermq ymm%d, ymmword ptr [rdi], 0xd8')),
   ('pd_ext', two('vpermd ymm%d, ymm14, ymm13', 'vextracti128 xmm%d, ymm13, 1')),     # vpermd has no TP of its own
   ('bc_ssx', two('vbroadcastss ymm%d, xmm13', 'vbroadcastss xmm%d, xmm13')),
   ('bcm_ins', two('vpbroadcastb ymm%d, byte ptr [rdi]', 'vinserti128 ymm%d, ymm13, xmm14, 1')),
   ('extm_ins', two('vextracti128 xmmword ptr [rsi+%d*16], ymm13, 1', 'vinserti128 ymm%d, ymm13, xmm14, 1')),
   ('p2f_p2i', two('vperm2f128 ymm%d, ymm13, ymm14, 0x31', 'vperm2i128 ymm%d, ymm13, ymm14, 0x31')),
   ('sxdq_pq', two('vpmovsxdq ymm%d, xmmword ptr [rdi+16]', 'vpermq ymm%d, ymm13, 0xd8')),
   ('add_shuf', two('vpaddw ymm%d, ymm13, ymm14', 'vpshufb ymm%d, ymm13, ymm14')),
   ('div_ext', ['div r8', 'div r9', 'vextracti128 xmm0, ymm13, 1', 'vextracti128 xmm1, ymm13, 1', 'vextracti128 xmm2, ymm13, 1']),
   ('ld_ext', ['mov rdx, qword ptr [rdi]', 'mov rdx, qword ptr [rdi+8]', 'vpermq ymm0, ymm13, 0xd8', 'vextracti128 xmm1, ymm13, 1']),
   ('unknown_ext', ['.byte 0x0f, 0x0b', 'vextracti128 xmm0, ymm13, 1']),          # ud2 (no data) beside a member
]
LANE_PARAMS = [
   ('lane', 'ZEN3', {}),
   ('lane-partial', 'ZEN3', {'sharedThroughputKeys': [['lanecross', ['VPERMQ (YMM, YMM', 'VPMOVZXBW (YMM, XMM', 'VEXTRACTI128 (XMM']]]}),
   ('lane-whole', 'ZEN3', {'sharedThroughputKeys': [['k', ['VPERMQ (YMM, YMM, I8)', 'VEXTRACTI128 (XMM, YMM, I8)', 'VINSERTI128 (YMM, YMM, XMM, I8)']]]}),
   ('lane-last', 'ZEN3', {'sharedThroughputKeys': [['a', ['VEXTRACTI128 ']], ['b', ['VEXTRACTI128 ', 'VINSERTI128 ', 'VPERMQ ']]]}),
   ('lane-instrstr', 'SKL', {'sharedThroughputKeys': [['VPADDW (YMM, YMM, YMM)', ['VPSHUFB ']]]}),
   ('lane-all', 'SKL', {'sharedThroughputKeys': [['all', ['']]]}),
   # (keys named after another resource: they block it with the TP of their instructions, which in SKL only DIV of these has)
   ('lane-div', 'SKL', {'sharedThroughputKeys': [['div', ['DIV ', 'VEXTRACTI128 ', 'VPERMQ ']]]}),
   ('lane-port', 'SKL', {'sharedThroughputKeys': [['port0', ['DIV ']], ['port5', ['VEXTRACTI128 ']], ['port2', ['VPERMQ (YMM, M256']]]}),
   ('lane-div', 'ZEN3', {'sharedThroughputKeys': [['div', ['VEXTRACTI128 ', 'VPERMQ ', 'VPMOVZXBW ']]]}),
   ('lane-port', 'ZEN3', {'sharedThroughputKeys': [['portk', ['VEXTRACTI128 ', 'VPERMQ (YMM, YMM']], ['portl', ['VINSERTI128 ']]]}),
   ('lane-zen3keys', 'ICX', {'sharedThroughputKeys': ZEN3_KEYS}),
]
# (variant, base configuration, parameters, block name, block)
BOUNDARY = ([(v, b, s, n, body + ([] if body[-1].startswith('j') else LOOP)) for n, body in ADDR for v, b, s in ADDR_PARAMS]
            + [(v, b, s, n, body + LOOP) for n, v, b, s, body in QUEUE]
            + [(v, b, s, n, body + LOOP) for n, body in LANE for v, b, s in LANE_PARAMS])
JSON_EVERY = 8  # the -json output for every 8th boundary case whose block is at most 60 bytes


def py(v):
   if isinstance(v, list):
      return tuple(py(x) for x in v)
   return v


def assemble(lines):
   with tempfile.TemporaryDirectory() as t:
      with open(t + '/a.s', 'w') as f:
         f.write('.intel_syntax noprefix\nl:\n' + '\n'.join(lines) + '\n')
      subprocess.run(['as', t + '/a.s', '-o', t + '/a.o'], check=True)
      return subprocess.run(['objcopy', '-O', 'binary', '-j', '.text', t + '/a.o', '/dev/stdout'], stdout=subprocess.PIPE,
                            check=True).stdout.hex()


def run(args):
   uicaDir, (variant, base, params, f, hexStr, options), withJson = args
   sys.path.insert(0, TOOLS)
   import export_fixtures as ef
   ef.init(uicaDir)
   c = ef.M[base]
   for k, v in params.items():
      assert hasattr(c, k), k
      setattr(c, k, py(v))
   try:
      r = ef.simCase(hexStr, base, options, withJson=withJson)
   except BaseException as e:
      r = {'error': type(e).__name__ + ': ' + str(e)[:200]}
   return json.dumps(dict({'variant': variant, 'base': base, 'set': params, 'file': f, 'options': options, 'hex': hexStr}, **r))


def write(path, lines, keep):
   seen = set()
   with gzip.GzipFile(path, 'wb', mtime=0) as g:
      for l in lines:
         c = json.loads(l)
         if 'json' in c and (not keep(c['variant']) or c['variant'] in seen):
            del c['json']
            l = json.dumps(c)
         elif 'json' in c:
            seen.add(c['variant'])
         g.write((l + '\n').encode())


if __name__ == '__main__':
   uicaDir, objDir, outDir = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]), os.path.abspath(sys.argv[3])
   sys.path.insert(0, TOOLS)
   import export_fixtures as ef
   ef.init(uicaDir)  # (for hexOfFile; this process simulates nothing, the cases run in new processes)
   tasks = []
   for v, b, p, f, opts in CASES:
      h = assemble(INLINE[f[4:]]) if f.startswith('asm:') else ef.hexOfFile(os.path.join(objDir, f + '.o'))
      f = f[4:] if f.startswith('asm:') else f
      tasks += [(uicaDir, (v, b, p, f, h, o), len(h) <= 200) for o in opts]
   n = len(tasks)
   small = 0
   for v, b, p, name, body in BOUNDARY:
      h = assemble(body)
      withJson = len(h) <= 120 and small % JSON_EVERY == 0
      small += len(h) <= 120
      tasks.append((uicaDir, (v, b, p, name, h, {}), withJson))
   with Pool(12, maxtasksperchild=1) as pool:
      lines = pool.map(run, tasks, chunksize=1)
   write(os.path.join(outDir, 'model_r12.jsonl.gz'), lines[:n], lambda v: v in KEEP_JSON)
   write(os.path.join(outDir, 'model_r12_boundary.jsonl.gz'), lines[n:], lambda v: True)
   print(n, 'cases,', len(lines) - n, 'boundary cases,', sum('"error": ' in l for l in lines), 'input errors')
