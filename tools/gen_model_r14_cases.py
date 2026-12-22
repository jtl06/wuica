#!/usr/bin/env python3
"""Cases for crates/wuica/tests/model_r14.rs: the parameters of model round 14 (aesBypassDelay, shaSrcBypassDelay,
regLatencyOverrides, DSBSets with DSBSetWays and DSBSetRetain, and schedulerQueues in ICX), run by the reference with the parameters
set, each case in a new process.

Usage: gen_model_r14_cases.py UICA_DIR EXTRA_OBJ_DIR OUT_DIR
EXTRA_OBJ_DIR: the object files of fixtures/extra-src/x_r14_*.s and x_r12_queue.s (assembled with `as`). Writes
OUT_DIR/model_r14.jsonl.gz (CASES: each parameter switched on alone in a configuration that does not have it, switched off in ICX,
or given another value; each must change the result of its block) and OUT_DIR/model_r14_boundary.jsonl.gz (BOUNDARY: small blocks at
the edges of each mechanism, assembled here with `as`: every producer and consumer that the bypass rules tell apart, latency
overrides of forms with memory, flag and same-register latencies, bodies of a few 64-byte lines with few sets, and ICX's queues
around the size at which issue stops). The -json output is kept for the first case of each variant whose block is small (the traces
are most of the files' size)."""
import gzip, json, os, subprocess, sys, tempfile
from multiprocessing import Pool

TOOLS = os.path.dirname(os.path.abspath(__file__))
SHA_LAT = [['SHA1RNDS4 (XMM, XMM, I8)', 6]]


def nops(n, size):
   """n NOPs of 2, 3, 4, 5, 7 or 8 bytes"""
   b = {2: '0x66, 0x90', 3: '0x0f, 0x1f, 0x00', 4: '0x0f, 0x1f, 0x40, 0x00', 5: '0x0f, 0x1f, 0x44, 0x00, 0x00',
        7: '0x0f, 0x1f, 0x80, 0x00, 0x00, 0x00, 0x00', 8: '0x0f, 0x1f, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00'}[size]
   return ['.rept %d' % n, '.byte ' + b, '.endr']


CASES = [
   # (variant, base configuration, parameters, file, options)
   ('aes', 'SKL', {'aesBypassDelay': 1}, 'x_r14_aes', [{}, {'initPolicy': 'same'}]),
   ('aes2', 'HSW', {'aesBypassDelay': 2}, 'x_r14_aes', [{}]),
   ('aes2', 'ADL-P', {'aesBypassDelay': 2}, 'x_r14_aes_vex', [{}, {'simpleFrontEnd': True}]),   # (1 is ADL-P's own since round 17)
   ('aes', 'ZEN3', {'aesBypassDelay': 1}, 'x_r14_aes_vex', [{}]),
   ('icx-noaes', 'ICX', {'aesBypassDelay': 0}, 'x_r14_aes', [{}]),
   ('icx-noaes', 'ICX', {'aesBypassDelay': 0}, 'x_r14_aes_vex', [{}, {'noMicroFusion': True}]),
   ('icx-aes3', 'ICX', {'aesBypassDelay': 3}, 'x_r14_aes', [{}]),
   ('sha', 'ICL', {'shaSrcBypassDelay': 2}, 'x_r14_sha', [{}]),
   ('sha3', 'ADL-P', {'shaSrcBypassDelay': 3}, 'x_r14_sha', [{}, {'simpleFrontEnd': True}]),
   ('icx-nosha', 'ICX', {'shaSrcBypassDelay': 0}, 'x_r14_sha', [{}]),
   ('lat', 'ICL', {'regLatencyOverrides': SHA_LAT}, 'x_r14_sha', [{}]),
   ('lat', 'ZEN3', {'regLatencyOverrides': [['SHA1RNDS4 (XMM, XMM, I8)', 9]]}, 'x_r14_sha', [{}]),
   ('icx-nolat', 'ICX', {'regLatencyOverrides': []}, 'x_r14_sha', [{}]),
   ('lat-aes', 'SKL', {'regLatencyOverrides': [['AESENC (XMM, XMM)', 7], ['PXOR (XMM, XMM)', 3]]}, 'x_r14_aes', [{}]),
   ('sets', 'SKL', {'DSBSets': 2, 'DSBSetWays': 5, 'DSBSetRetain': 3}, 'asm:lines6', [{}, {'alignmentOffset': 20}]),
   ('sets', 'ICL', {'DSBSets': 3, 'DSBSetWays': 4, 'DSBSetRetain': 3}, 'asm:lines6', [{}, {'alignmentOffset': 50}]),
   ('sets', 'HSW', {'DSBSets': 1, 'DSBSetWays': 6, 'DSBSetRetain': 6}, 'asm:lines6', [{}]),
   # (ADL-P's loop stream detector takes a body of six lines, and the rule is for bodies that run from the uop cache)
   ('sets', 'ADL-P', {'DSBSets': 64, 'DSBSetWays': 6, 'DSBSetRetain': 4}, 'asm:big3', [{}]),
   ('icx-nosets', 'ICX', {'DSBSets': None}, 'asm:big2', [{}]),
   ('icx-nosets', 'ICX', {'DSBSets': None}, 'asm:big3', [{}, {'alignmentOffset': 40}]),
   ('icx-nosets', 'ICX', {'DSBSets': None}, 'asm:big5', [{}]),
   ('icx-retain6', 'ICX', {'DSBSetRetain': 6}, 'asm:big2', [{}]),
   ('icx-sets32', 'ICX', {'DSBSets': 32, 'DSBSetWays': 12}, 'asm:big5', [{}]),
   ('icx-noqueues', 'ICX', {'schedulerQueues': []}, 'x_r12_queue', [{}, {'initPolicy': 'same'}]),
   ('icx-queues60', 'ICX', {'schedulerQueues': [['0156', 60], ['2378', 30], ['49', 20]]}, 'x_r12_queue', [{}]),
]
# blocks of CASES given here (file 'asm:NAME'); the loop branch is added
INLINE = {
   # six 64-byte lines: 3, 2, 3, 6, 4 and 2 entries (4-byte, 7-byte, 4-byte, 2-byte, 3-byte and 8-byte NOPs)
   'lines6': nops(16, 4) + nops(9, 7) + ['nop'] + nops(16, 4) + nops(32, 2) + nops(21, 3) + ['nop'] + nops(7, 8) + ['mov eax, 1'],
   'big2': nops(2100, 2),   # 4.2 KiB of 2-byte NOPs: 6 entries per line, two lines in the first sets
   'big3': nops(1400, 3),   # 4.2 KiB of 3-byte NOPs: 4 entries per line
   'big5': nops(1700, 5),   # 8.5 KiB of 5-byte NOPs: 2 or 3 entries per line, three lines in the first sets
}
KEEP_JSON = {'aes', 'icx-noaes', 'sha', 'icx-nosha', 'lat', 'icx-nolat', 'sets', 'icx-noqueues'}

LOOP = ['dec rcx', 'jne l']
# producers and consumers of the AES rule on a chain through xmm0; the comment says what the rule makes of it
AES = [
   ('aes_aes', ['aesenc xmm0, xmm15', 'aesdec xmm0, xmm15']),                        # between AES rounds: no delay
   ('aes_int', ['aesenc xmm0, xmm15', 'pxor xmm0, xmm14']),                          # both directions
   ('aes_fp', ['aesdeclast xmm0, xmm15', 'addps xmm0, xmm14']),
   ('aes_shuf', ['aesenclast xmm0, xmm15', 'pshufd xmm0, xmm0, 0x1b']),
   ('aes_key', ['aesenc xmm0, xmm1', 'paddd xmm1, xmm14']),                          # the round key from another operation
   ('aes_imc', ['aesimc xmm0, xmm0', 'aesenc xmm0, xmm15']),                         # AESIMC is not a round
   ('aes_kga', ['aeskeygenassist xmm1, xmm0, 1', 'aesenc xmm0, xmm1']),
   ('aes_load', ['aesenc xmm0, xmmword ptr [rdi]', 'pxor xmm0, xmmword ptr [rdi+16]']),   # a load uop as producer: no delay
   ('aes_ldkey', ['movq rax, xmm0', 'and eax, 0xff0', 'movdqa xmm1, xmmword ptr [rdi+rax]', 'aesenc xmm0, xmm1']),   # the key from a load
   ('aes_addr', ['movq rax, xmm0', 'and eax, 0xff0', 'aesenc xmm0, xmmword ptr [rdi+rax]']),   # the address from an instruction without vector operands: no delay
   ('aes_store', ['aesenc xmm0, xmm15', 'movdqa xmmword ptr [rsi], xmm0', 'pxor xmm0, xmmword ptr [rsi]']),   # store data: no delay
   ('aes_gpr', ['aesenc xmm0, xmm15', 'movq rax, xmm0', 'add rax, 1', 'movq xmm0, rax']),  # MOVQ names XMM, ADD does not
   ('aes_pinsr', ['aesenc xmm0, xmm15', 'pextrq rax, xmm0, 1', 'pinsrq xmm0, rax, 0']),
   ('aes_mov', ['aesenc xmm0, xmm15', 'movdqa xmm1, xmm0', 'pxor xmm1, xmm14', 'movdqa xmm0, xmm1']),   # through eliminated moves
   ('aes_cmp', ['aesenc xmm0, xmm15', 'ptest xmm0, xmm14', 'cmovz rax, rbx', 'movq xmm1, rax', 'pxor xmm0, xmm1']),
   ('vaes_x', ['vaesenc xmm0, xmm0, xmm15', 'vpaddq xmm0, xmm0, xmm14']),
   ('vaes_x3', ['vaesenc xmm1, xmm0, xmm15', 'vxorps xmm0, xmm1, xmm14']),
   ('vaes_last', ['vaesenclast xmm0, xmm0, xmm15', 'vaesdeclast xmm0, xmm0, xmm15', 'vpxor xmm0, xmm0, xmm14']),
]
AES_PARAMS = [('aes', 'ICX', {}), ('aes-2', 'ICX', {'aesBypassDelay': 2}), ('aes-neg', 'ICX', {'aesBypassDelay': -1}),
              ('aes', 'SKL', {'aesBypassDelay': 1}), ('aes-zen', 'ZEN3', {'aesBypassDelay': 1})]
# 256- and 512-bit AES rounds (VAES: not in SKL or ZEN3)
VAES = [
   ('vaes_y', ['vaesenc ymm0, ymm0, ymm15', 'vpshufb ymm0, ymm0, ymm14']),
   ('vaes_z', ['vaesenc zmm0, zmm0, zmm15', 'vpxorq zmm0, zmm0, zmm14']),            # only ZMM in the string
   ('vaes_zy', ['vaesdec zmm0, zmm0, zmm15', 'vextracti64x4 ymm1, zmm0, 1', 'vinserti64x4 zmm0, zmm0, ymm1, 0']),
   ('vaes_k', ['vaesenc zmm0, zmm0, zmm15', 'vpcmpeqq k1, zmm0, zmm14', 'vpaddq zmm0 {k1}, zmm0, zmm13']),   # a mask between
]
VAES_PARAMS = [('aes', 'ICX', {}), ('aes-2', 'ICX', {'aesBypassDelay': 2}), ('aes-off', 'ICX', {'aesBypassDelay': 0}),
               ('aes', 'ICL', {'aesBypassDelay': 1})]
# the second source of SHA1RNDS4
SHA = [
   ('sha_dst', ['sha1rnds4 xmm0, xmm15, 0']),                                        # chain through the destination: the latency
   ('sha_src', ['sha1rnds4 xmm1, xmm0, 0', 'movdqa xmm0, xmm1']),                    # the source from an eliminated move of itself
   ('sha_src_add', ['sha1rnds4 xmm1, xmm0, 1', 'paddd xmm0, xmm1']),                 # the source from another operation
   ('sha_dst_add', ['sha1rnds4 xmm0, xmm15, 2', 'paddd xmm0, xmm14']),               # the destination from another operation: no delay
   ('sha_same', ['sha1rnds4 xmm0, xmm0, 3']),                                        # source and destination are one register
   ('sha_two', ['sha1rnds4 xmm1, xmm0, 0', 'sha1rnds4 xmm0, xmm1, 1']),              # the source from SHA1RNDS4: no delay
   ('sha_nexte', ['sha1nexte xmm1, xmm0', 'sha1rnds4 xmm0, xmm1, 2']),
   ('sha_load', ['sha1rnds4 xmm0, xmmword ptr [rdi], 0', 'pxor xmm0, xmm14']),       # a load uop as producer: no delay
   ('sha_ldsrc', ['movq rax, xmm0', 'and eax, 0xff0', 'movdqa xmm1, xmmword ptr [rdi+rax]', 'sha1rnds4 xmm0, xmm1, 0']),   # the source from a load
   ('sha_gpr', ['movq rax, xmm0', 'movq xmm1, rax', 'sha1rnds4 xmm0, xmm1, 1']),
   ('sha_msg', ['sha1msg1 xmm1, xmm0', 'sha1msg2 xmm1, xmm0', 'sha1rnds4 xmm0, xmm1, 0']),
   ('sha256', ['sha256rnds2 xmm1, xmm2', 'paddd xmm0, xmm1', 'sha256msg1 xmm2, xmm0']),   # other SHA instructions: not in the rule
   ('vsha_feed', ['vpaddd xmm1, xmm0, xmm14', 'sha1rnds4 xmm0, xmm1, 3']),
]
SHA_PARAMS = [('sha', 'ICX', {}), ('sha-3', 'ICX', {'shaSrcBypassDelay': 3}), ('sha-neg', 'ICX', {'shaSrcBypassDelay': -1}),
              ('sha-only', 'ICX', {'regLatencyOverrides': []}), ('sha', 'ADL-P', {'shaSrcBypassDelay': 2}),
              ('lat-7', 'ICX', {'regLatencyOverrides': [['SHA1RNDS4 (XMM, XMM, I8)', 7]]}),
              ('lat-dup', 'ICX', {'regLatencyOverrides': [['SHA1RNDS4 (XMM, XMM, I8)', 3], ['SHA1RNDS4 (XMM, XMM, I8)', 8]]}),
              ('lat-mem', 'ICX', {'regLatencyOverrides': [['SHA1RNDS4 (XMM, M128, I8)', 9]]}),
              ('lat-0', 'ICL', {'regLatencyOverrides': [['SHA1RNDS4 (XMM, XMM, I8)', 0]]})]
# latency overrides of other forms: memory and address latencies stay, flag and same-register latencies
LAT = [
   ('imul', ['imul rax, rbx', 'imul rbx, rax']),
   ('imul_same', ['imul rax, rax']),                                                 # the same-register data, if the form has them
   ('xor_same', ['xor rax, rax', 'add rax, rbx', 'mov rbx, rax']),
   ('addm', ['add rax, qword ptr [rdi+rax]']),                                       # register, address and memory latencies
   ('adcm', ['adc rax, qword ptr [rdi]', 'adc rbx, rax']),                           # flags in and out
   ('cmov', ['cmp rax, rbx', 'cmovb rax, rdx', 'add rax, 1']),
   ('shld', ['shld rax, rbx, cl', 'add rbx, rax']),
   ('pxor_same', ['pxor xmm0, xmm0', 'paddd xmm0, xmm1', 'movdqa xmm1, xmm0']),
   ('rmw', ['add qword ptr [rdi], rax', 'add rax, qword ptr [rdi]']),
   ('lea', ['lea rax, [rax+rbx*2+8]', 'lea rbx, [rax+1]']),
   ('div', ['div rbx', 'add rbx, rax']),
]
LAT_PARAMS = [
   ('lat-many', 'SKL', {'regLatencyOverrides': [['IMUL (R64, R64)', 5], ['XOR (R64, R64)', 2], ['ADD (R64, M64)', 4], ['ADC (R64, M64)', 3],
                                               ['ADC (R64, R64)', 3], ['CMOVB (R64, R64)', 4], ['SHLD (R64, R64, CL)', 6],
                                               ['PXOR (XMM, XMM)', 2], ['ADD (M64, R64)', 3], ['LEA_B_IS_D8 (R64)', 4], ['LEA_B_D8 (R64)', 3],
                                               ['DIV (R64)', 50]]}),
   ('lat-many', 'ICX', {'regLatencyOverrides': [['IMUL (R64, R64)', 2], ['ADD (R64, M64)', 0], ['CMOVB (R64, R64)', 3], ['PXOR (XMM, XMM)', 4],
                                               ['LEA_B_IS_D8 (R64)', 1]]}),
   ('lat-many', 'ZEN3', {'regLatencyOverrides': [['IMUL (R64, R64)', 5], ['ADC (R64, R64)', 2], ['SHLD (R64, R64, CL)', 1], ['DIV (R64)', 9]]}),
   ('lat-none', 'ADL-P', {'regLatencyOverrides': [['IMUL (R64, R32)', 5], ['', 9], ['IMUL', 7]]}),   # no string matches
]


def lines(*entries):
   """64-byte lines with the given numbers of uop-cache entries (2: 8-byte NOPs; 3: 4-byte NOPs; 4: 3-byte NOPs and a 1-byte one;
   6: 2-byte NOPs)"""
   out = []
   for e in entries:
      out += {2: nops(8, 8), 3: nops(16, 4), 4: nops(21, 3) + ['nop'], 6: nops(32, 2)}[e]
   return out


SETS = [
   ('l3333', lines(3, 3, 3, 3)),
   ('l33333', lines(3, 3, 3, 3, 3)),
   ('l2346', lines(2, 3, 4, 6)),
   ('l6432', lines(6, 4, 3, 2)),
   ('l424242', lines(4, 2, 4, 2, 4, 2)),
   ('l222222', lines(2, 2, 2, 2, 2, 2)),
   ('l336633', lines(3, 3, 6, 6, 3, 3)),
   ('l44444444', lines(4, 4, 4, 4, 4, 4, 4, 4)),
]


def sets(s, k, r):
   return {'DSBSets': s, 'DSBSetWays': k, 'DSBSetRetain': r}


SETS_PARAMS = ([('sets-%d-%d-%d' % (s, k, r), 'ICX', sets(s, k, r)) for s, k, r in
                [(1, 6, 4), (1, 12, 6), (1, 11, 6), (2, 6, 4), (2, 6, 3), (2, 6, 6), (2, 5, 2), (2, 7, 0), (3, 6, 4), (3, 3, 3), (4, 6, 4),
                 (4, 3, 2), (4, 4, 3), (-2, 6, 4), (2, 6, -1), (2, 6, 100), (2, 0, 0), (5, 2, 1), (64, 6, 4)]]
               + [('sets-skl-2-6-4', 'SKL', sets(2, 6, 4)), ('sets-skl-3-5-3', 'SKL', sets(3, 5, 3)), ('sets-icl-2-6-4', 'ICL', sets(2, 6, 4)),
                  ('sets-hsw-1-8-5', 'HSW', sets(1, 8, 5)), ('sets-adl-2-6-3', 'ADL-P', sets(2, 6, 3)), ('sets-zen3', 'ZEN3', sets(2, 6, 4))])
SETS_OPTIONS = [{}, {'alignmentOffset': 24}]


# two chains of 30 multiplies separated by n fillers that wait for the first (the window probes of the ICX queues)
def window(n, kind):
   regs = ['r8', 'r9', 'r10', 'r11', 'r12']
   f = {'add': 'add %s, rax', 'load': 'mov %s, qword ptr [rdi+rax]', 'store': 'mov qword ptr [rsi+%d], rax'}[kind]
   return (['imul rax, rax'] * 30 + [(f % (i * 8)) if kind == 'store' else (f % regs[i % 5]) for i in range(n)] + ['imul rdx, rdx'] * 30)


QUEUE = ([('add%d' % n, 'queue', 'ICX', {}, window(n, 'add')) for n in (40, 44, 46, 47, 48, 49, 50, 52, 56)]
         + [('load%d' % n, 'queue', 'ICX', {}, window(n, 'load')) for n in (36, 38, 39, 40, 41, 42, 44)]
         + [('store%d' % n, 'queue', 'ICX', {}, window(n, 'store')) for n in (28, 30, 31, 32, 33, 34, 36)]
         + [('add%d' % n, 'queue-%d' % s, 'ICX', {'schedulerQueues': [['0156', s], ['2378', 46], ['49', 38]]}, window(n, 'add'))
            for s in (83, 85) for n in (46, 47, 48, 49, 50)]
         + [('load%d' % n, 'queue-l%d' % s, 'ICX', {'schedulerQueues': [['0156', 84], ['2378', s], ['49', 38]]}, window(n, 'load'))
            for s in (45, 47) for n in (38, 39, 40, 41, 42)])

# (variant, base configuration, parameters, block name, block, options)
BOUNDARY = ([(v, b, s, n, body + LOOP, {}) for n, body in AES for v, b, s in AES_PARAMS]
            + [(v, b, s, n, body + LOOP, {}) for n, body in VAES for v, b, s in VAES_PARAMS]
            + [(v, b, s, n, body + LOOP, {}) for n, body in SHA for v, b, s in SHA_PARAMS]
            + [(v, b, s, n, body + LOOP, {}) for n, body in LAT for v, b, s in LAT_PARAMS]
            + [(v, b, s, n, body + LOOP, o) for n, body in SETS for v, b, s in SETS_PARAMS for o in SETS_OPTIONS]
            + [(v, b, s, n, body + LOOP, {}) for n, v, b, s, body in QUEUE])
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
      h = assemble(INLINE[f[4:]] + LOOP) if f.startswith('asm:') else ef.hexOfFile(os.path.join(objDir, f + '.o'))
      f = f[4:] if f.startswith('asm:') else f
      tasks += [(uicaDir, (v, b, p, f, h, o), len(h) <= 200) for o in opts]
   n = len(tasks)
   small = 0
   for v, b, p, name, body, o in BOUNDARY:
      h = assemble(body)
      withJson = len(h) <= 120 and small % JSON_EVERY == 0
      small += len(h) <= 120
      tasks.append((uicaDir, (v, b, p, name, h, o), withJson))
   with Pool(12, maxtasksperchild=1) as pool:
      lines = pool.map(run, tasks, chunksize=1)
   write(os.path.join(outDir, 'model_r14.jsonl.gz'), lines[:n], lambda v: v in KEEP_JSON)
   write(os.path.join(outDir, 'model_r14_boundary.jsonl.gz'), lines[n:], lambda v: True)
   print(n, 'cases,', len(lines) - n, 'boundary cases,', sum('"error": ' in l for l in lines), 'input errors')
