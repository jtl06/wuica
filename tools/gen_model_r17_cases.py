#!/usr/bin/env python3
"""Cases for crates/wuica/tests/model_r17.rs: the parameters of model round 17, run by the reference with the parameters set, each case in
a new process.

Usage: gen_model_r17_cases.py UICA_DIR EXTRA_OBJ_DIR OUT_DIR
EXTRA_OBJ_DIR: the object files of fixtures/extra-src/x_r17_*.s (assembled with `as`). Writes OUT_DIR/model_r17.jsonl.gz (CASES: each
must give another result than with the parameters `against`) and OUT_DIR/model_r17_boundary.jsonl.gz (BOUNDARY: the blocks of each
mechanism with many values of its parameters; a part of them with their -json output).

One section per mechanism, each with its own blocks, CASES and BOUNDARY; a later change of the reference adds a section."""
import gzip, json, os, random, sys
from multiprocessing import Pool

TOOLS = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, TOOLS)
from gen_model_r15_cases import assemble, run

LOOP = ['dec r15', 'jne l']
CODE = {}      # block -> lines
CASES = []     # (variant, base configuration, parameters, parameters that give another result, block or object file x_r17_*, options)
BOUNDARY = []  # (variant, base configuration, parameters, block, options)


def blocks(d):
   for name, body in d.items():
      assert name not in CODE, name
      CODE[name] = [l.strip() for l in body.split(';')] + LOOP


# ---------------------------------------------------------------------------------------------------------------------------
# opCacheSets, opCacheWays, opCacheFillEntries, decodeInstrs, decodeBytes, decodeLongInstrBytes: loops that do not fit in the op cache

CACHE = lambda sets, ways, fill, instrs=4, nBytes=16, long=8: {
   'opCacheSets': sets, 'opCacheWays': ways, 'opCacheFillEntries': fill, 'decodeInstrs': instrs, 'decodeBytes': nBytes, 'decodeLongInstrBytes': long}
NO_CACHE = {'opCacheSets': None}

NOP = {n: '.byte ' + b for n, b in {
   1: '0x90', 2: '0x66, 0x90', 3: '0x0f, 0x1f, 0x00', 4: '0x0f, 0x1f, 0x40, 0x00', 5: '0x0f, 0x1f, 0x44, 0x00, 0x00',
   7: '0x0f, 0x1f, 0x80, 0, 0, 0, 0', 8: '0x0f, 0x1f, 0x84, 0, 0, 0, 0, 0', 9: '0x66, 0x0f, 0x1f, 0x84, 0, 0, 0, 0, 0'}.items()}
REGS = ['rax', 'rbx', 'rcx', 'rdx', 'rsi', 'rdi', 'r8', 'r9', 'r10', 'r11']

blocks({
   'nop1': '; '.join([NOP[1]] * 70),
   'nop4': '; '.join([NOP[4]] * 40),
   'nop9': '; '.join([NOP[9]] * 24),
   'nop_mix': '; '.join(NOP[n] for n in [1, 8, 2, 9, 3, 1, 7, 9, 5, 4, 1, 1, 9, 2] * 3),
   'nop_disp': '; '.join('nop dword ptr [rax+%d]' % (0x1000 + i) for i in range(24)),
   'adds': '; '.join('add %s, 1' % r for r in REGS * 4),
   'chain': '; '.join(['imul rax, rbx', 'add rax, rcx', 'xor rax, rdx'] * 9),
   # fields: immediates and displacements of 32 bits, 64-bit immediates, branches
   'imm32': '; '.join('add %s, 0x12345' % r for r in REGS * 2),
   'disp32': '; '.join('mov eax, [rsi+%d]' % (0x1000 + 4 * i) for i in range(20)),
   'imm_disp': '; '.join('mov dword ptr [rsi+%d], 0x12345' % (0x1000 + 4 * i) for i in range(12)),
   'imm64': '; '.join('movabs %s, 0x123456789abcdef' % r for r in REGS + REGS[:4]),
   'imm_mix': '; '.join(['add rax, 0x12345', 'inc rbx', 'mov ecx, [rsi+0x1234]', 'movabs rdx, 0x123456789abcdef', NOP[7], 'add rdi, 1'] * 3),
   'fused': '; '.join(['cmp rax, 5', 'je 1f', '1: add rbx, 1', 'test rcx, rcx', 'jne 1f', '1: ' + NOP[2]] * 6),
   'fused_imm': '; '.join(['cmp rax, 0x12345', 'je 1f', '1: add rbx, 0x54321', 'cmp dword ptr [rsi+0x1000], 0x777', 'ja 1f', '1: inc rcx'] * 5),
   'jumps': '; '.join(['je 1f', '1: inc rax', 'jc 1f', '1: ' + NOP[3]] * 7),
   # slots: laminated uops, read-modify-write, indexed stores
   'rmw': '; '.join('add dword ptr [rsi+%d], eax' % (4 * i) for i in range(18)),
   'indexed': '; '.join(['mov [rsi+rcx*4], eax', 'mov eax, [rsi+rcx*4]', 'movups [rsi+rcx*8], xmm0', 'mov [rcx*4+0x10], ebx', 'mov dword ptr [rsi+rcx], 5'] * 4),
   'ymm': '; '.join('vaddps ymm%d, ymm%d, ymmword ptr [rsi+%d]' % (i % 8, i % 8, 32 * i) for i in range(16)),
   'two_uops': '; '.join(['xchg rax, rbx', 'bts rcx, rdx', 'vpermilps ymm0, ymm1, ymm2', 'cvtsi2sd xmm3, eax', 'pext rax, rbx, rcx'] * 4),
   # the stack engine and microcode
   'stack': '; '.join(['push rax', 'push rbx', 'mov rcx, [rsp+8]', 'pop rbx', 'pop rax', 'lea rdx, [rsp+4]'] * 5),
   'microcode': '; '.join(['add rbx, 1', 'cpuid', 'add rsi, 1', NOP[4]] * 3),
   'microcode2': '; '.join(['bsf rax, rbx', 'add rcx, 1', 'pcmpistri xmm0, xmm1, 5', 'xadd [rsi], rdx', 'cmpxchg [rdi], rcx', 'rcl r8, 5', NOP[2]] * 3),
   'one_line': '; '.join([NOP[1]] * 30),
})
# loops that do not fit in ZEN3's op cache as it is
blocks({
   'big_nop1': '; '.join([NOP[1]] * 5200),
   'big_imm64': '; '.join('movabs %s, 0x123456789abcdef' % REGS[i % 10] for i in range(2800)),
   'big_mix': '; '.join(['add rax, 1', 'add ecx, 0x12345', NOP[8], 'mov edx, [rsi+0x1234]'] * 1300),
})
SMALL = [b for b in CODE if not b.startswith('big_')]
CASES += [
   ('sets', 'ZEN3', CACHE(1, 8, 127), NO_CACHE, 'nop1', [{}, {'minCycles': 1000}]),
   ('sets', 'ZEN3', CACHE(1, 4, 127), CACHE(2, 4, 127), 'adds', [{}]),
   ('ways', 'ZEN3', CACHE(1, 3, 127), CACHE(1, 5, 127), 'chain', [{}]),
   ('fill', 'ZEN3', CACHE(1, 4, 1), CACHE(1, 4, 127), 'adds', [{}]),
   ('fill', 'ZEN3', CACHE(1, 4, 0), CACHE(1, 4, 1), 'adds', [{}]),
   ('instrs', 'ZEN3', CACHE(1, 2, 127, instrs=2), CACHE(1, 2, 127), 'adds', [{}]),
   ('bytes', 'ZEN3', CACHE(1, 2, 127, nBytes=32), CACHE(1, 2, 127), 'imm_mix', [{}]),
   ('long', 'ZEN3', CACHE(1, 2, 127, nBytes=32, long=15), CACHE(1, 2, 127, nBytes=32), 'nop9', [{}]),
] + [('real', 'ZEN3', {}, NO_CACHE, b, [{}, {'alignmentOffset': 31, 'minCycles': 1000}]) for b in ('big_nop1', 'big_imm64', 'big_mix')]
CACHES = [CACHE(1, 1, 0), CACHE(1, 2, 127), CACHE(2, 1, 1), CACHE(2, 1, 127), CACHE(1, 3, 2), CACHE(1, 4, 3), CACHE(2, 2, 127), CACHE(3, 1, 127),
          CACHE(4, 1, 2), CACHE(1, 2, 127, 1), CACHE(1, 2, 127, 6, 32), CACHE(1, 2, 127, 4, 8, 4), CACHE(1, 3, 127, 3, 24, 15), CACHE(1, 5, 5, 4, 16, 0)]
R = random.Random(17)
BOUNDARY += [('cache-%d' % i, 'ZEN3', p, b, o) for b in SMALL for i, p in enumerate(CACHES) for o in ({}, {'alignmentOffset': R.randrange(1, 64)})]
BOUNDARY += [('cache-random', 'ZEN3', CACHE(R.choice([1, 1, 2, 3, 4, 5]), R.randint(1, 5), R.choice([0, 1, 2, 3, 4, 6, 9, 127]), R.randint(1, 6), R.choice([8, 12, 16, 32]),
                                            R.choice([0, 4, 7, 8, 15])),
              R.choice(SMALL), R.choice([{'alignmentOffset': R.randrange(64)}, {'minIterations': 1, 'minCycles': 0}, {'minIterations': 25, 'minCycles': 100},
                                         {'minCycles': 1000}, {'noMacroFusion': True}, {'noMicroFusion': True}, {'initPolicy': 'same'}]))
             for _ in range(400)]
# the front end creates the first round of a loop in any case; other front ends
BOUNDARY += [('cache-simple', 'ZEN3', CACHE(1, 2, 127), b, {'simpleFrontEnd': True}) for b in ('adds', 'stack', 'fused', 'one_line')]
BOUNDARY += [('cache-other-cpu', c, CACHE(1, 2, 127), b, {}) for c in ('SKL', 'HSW', 'ICX', 'ADL-P', 'ADL-E') for b in ('adds', 'stack', 'fused', 'one_line')]
BOUNDARY += [('cache-entries', 'ZEN3', dict(CACHE(1, 2, 127), **p), b, {}) for b in ('imm_mix', 'microcode2', 'indexed', 'adds')
             for p in ({'opCacheEntryOps': 6}, {'opCacheEntryOps': 4}, {'IDQWidth': 8}, {'IDQWidth': 9}, {'microcodeOps': 0}, {'microcodeOps': 1})]

# ---------------------------------------------------------------------------------------------------------------------------
# storeCommitRule: the cycles per iteration in which the stores leave the store queue

NO_COMMIT = {'storeCommitRule': None}
RULE = lambda block=32, unit=4, window=5, delay=4: {'storeCommitRule': [block, unit, window, delay]}
W = {'b': ('byte', 'al', 1), 'w': ('word', 'ax', 2), 'd': ('dword', 'eax', 4), 'q': ('qword', 'rax', 8), 'x': ('xmmword', 'xmm0', 16), 'y': ('ymmword', 'ymm0', 32), 'z': ('zmmword', 'zmm0', 64)}


def st(spec):
   """'b rdi+1, d rsi' -> a byte store to [rdi+1] and a dword store to [rsi]"""
   r = []
   for s in spec.split(', '):
      w, a = s.split(' ')
      t, reg, n = W[w]
      r.append('%s %s ptr [%s], %s' % ('vmovups' if n > 8 else 'mov', t, a, reg))
   return '; '.join(r)


blocks({
   's_same': st('b rdi, b rdi+1, b rdi+2, b rdi+3'),
   's_two': st('b rdi, b rsi, b rdi+1, b rsi+1'),
   's_two_d': st('d rdi, d rsi, d rdi+4, d rsi+4'),
   's_two_q': st('q rdi, q rsi, q rdi+8, q rsi+8'),
   's_twice': st('b rdi, b rdi+32, b rdi+1, b rdi+33'),
   's_half': st('b rdi, b rdi+16, b rdi+1, b rdi+17'),
   's_apart': st('b rdi, b rdi+32, b rdi+64, b rdi+96, b rdi+128, b rdi+160, b rdi+1'),
   's_near': st('b rdi, b rdi+32, b rdi+64, b rdi+1'),
   's_cross': st('d rdi+30, d rdi+62'),
   's_cross_y': st('y rdi+8, y rdi+40'),
   's_wide': st('y rdi, y rdi, b rdi, b rdi+4, y rdi+32'),
   's_mixed': st('x rdi, x rsi+4, d rdi+16, w rsi+22, q rdi+20, b rsi+24'),
   's_step1': st('b rdi') + '; inc rdi',
   's_step2': st('b rdi, b rsi') + '; inc rdi; add rsi, 2',
   's_step3': st('w rdi, w rsi') + '; add rdi, 3; add rsi, 5',
   's_step4': st('d rdi, d rsi, d rdx') + '; add rdi, 4; add rsi, 4; add rdx, 4',
   's_step6': st('d rdi, w rdi+4') + '; add rdi, 6',
   's_step8': st('q rdi, d rsi') + '; add rdi, 8; add rsi, 4',
   's_step48': st('x rdi, y rdi+16, w rsi') + '; add rdi, 48; add rsi, 1',
   's_step64': st('b rdi, b rdi+33') + '; add rdi, 64',
   's_step1000': st('b rdi, b rsi') + '; add rdi, 1000; sub rsi, 24',
   's_down': st('b rdi, w rsi+1') + '; dec rdi; sub rsi, 2',
   's_index': st('b rdi+rcx, w rsi+rcx*2, d rdx+rcx*4') + '; inc rcx',
   's_index2': st('b rdi+rcx, b rdi+rcx*2, b rdi+rcx*4') + '; inc rcx',
   's_lea': st('b rdi') + '; lea rdi, [rdi+rcx]; ' + st('b rdi, b rdi+1'),
   's_shift': st('b rdi, b rdi+1') + '; shl rdi, 1',
   's_align': st('b rdi+3, w rsi+5, d rdx+1, q r8+7, x r9+9, y r10+15'),
   's_align2': st('d rdi+4, d rdi+28, w rsi+30, w rsi+34, q rdx+20, q rdx+28') + '; add rdi, 8; add rsi, 4; add rdx, 16',
   's_widest_d': st('d rdi+1, d rsi, d rdi+6, d rsi+4'),
   's_widest_q': st('q rdi+3, b rsi, q rdi+17, b rsi+1'),
   's_widest_w': st('w rdi, b rsi, w rdi+3, b rsi+1'),
   's_five': st('b rdi, b rsi, b rdx, b r8, b r9, b rdi+1, b rsi+1, b rdx+1, b r8+1, b r9+1'),
   's_rip': st('b rip+0x11, b rip+0x20, b rip+0x31, b rip+0x12'),
   's_rip_next': st('b rip+0x10, d rdi, b rip+0x9, d rsi, d rdx, d r8, d r9, d r10, d r11'),  # (two bytes next to each other)
   's_zmm': st('z rdi+8, b rsi, b rdi+3, z rdi+96, b rsi+1'),
   's_rip_rdi': st('b rip+0x11, b rdi, b rip+0x31, b rdi+1'),
   's_abs': st('b 0x1000, b 0x1020, b 0x1001, b 0x1021'),
   's_abs_index': st('b rcx*4+0x1000, b rcx*4+0x1020, b rcx*8+0x1001') + '; inc rcx',
   's_zero': 'xor ecx, ecx; ' + st('b rcx, b rcx+32, b rcx+1'),
   's_const': 'mov ecx, 0x7fffffff; ' + st('b rcx, d rcx-2, w rcx+29') + '; mov ecx, 0x101; ' + st('b rcx'),
   's_top': 'movabs rcx, 0x7ffffffffffffffe; ' + st('q rcx, b rcx+32, b rcx-1') + '; movabs rdx, -2; ' + st('q rdx, b rdx+32, b rdx'),
   's_32bit': st('b edi, b edi+32, b edi+1') + '; inc edi',
   's_stack': 'push rax; mov byte ptr [rsp+3], bl; pop rcx; mov byte ptr [rsp-40], bl; push rbx; pop rdx',
   's_push': 'push rax; push rbx; mov byte ptr [rdi], al; add rsp, 16; mov byte ptr [rdi+1], al',
   's_loaded': 'mov rcx, [rsi]; ' + st('b rcx, b rcx+33, b rcx+1'),
   's_loaded_same': 'mov rcx, [rsi]; ' + st('b rcx, b rcx+33') + '; mov rcx, [rsi]; ' + st('b rcx+1'),
   's_in_memory': 'mov rcx, [rsi]; ' + st('b rcx, b rcx+33') + '; inc rcx; mov [rsi], rcx',
   's_chase': 'mov rcx, [rcx]; ' + st('b rcx, b rdi, b rcx+1, b rdi+1'),
   's_rmw': 'add byte ptr [rdi], 1; add byte ptr [rsi], 1; add word ptr [rdi+2], ax; inc dword ptr [rsi+4]',
   's_lock': 'lock add byte ptr [rdi], 1; lock inc byte ptr [rsi]; xchg [rdi+2], ax',
   's_string': 'stosb; ' + st('b rsi, b rdx') + '; stosd',
   's_movs': 'movsb; ' + st('b rdx') + '; movsw',
   's_x87': 'fld1; fstp tbyte ptr [rdi+28]; ' + st('b rsi, b rdi+35'),
   's_odd': 'setc byte ptr [rdi]; pextrb byte ptr [rsi], xmm0, 1; movnti [rdi+4], eax; vextracti128 xmmword ptr [rsi+16], ymm0, 1; fnstcw word ptr [rdi+9]',
   's_mask': 'vmaskmovps ymmword ptr [rdi], ymm0, ymm1; ' + st('b rsi, b rdi+3'),
   's_no_width': 'clflush [rdi]; prefetchw [rsi]; fnsave [rdx]; ' + st('b rdi, b rsi'),
   's_only_no_width': 'fnsave [rdx]',
   's_none': 'add rax, [rsi]; imul rbx, rax',
   's_single': st('b rdi'),
   's_many': st(', '.join('b rdi+%d' % (37 * i % 256) for i in range(24))),
   's_latency': st('b rdi') + '; movzx ecx, byte ptr [rdi]; add ecx, 1; mov byte ptr [rdi], cl; ' + st('b rsi'),
   's_stack_sync': 'push rax; ' + st('b rsp+1, b rdi') + '; pop rbx; ' + st('b rsp-3'),
   's_high8': 'mov ah, [rsi]; mov [rdi], eax; ' + st('b rdi+32, b rdi+1'),
})
STORES = [b for b in CODE if b.startswith('s_')]
CPUS = ['SKL', 'HSW', 'ICX', 'ADL-P', 'ADL-E']
CASES += [('off', 'ZEN3', {}, NO_COMMIT, b, [{}]) for b in ('s_two', 's_near', 's_cross_y', 's_step2', 'x_r17_bytes', 'x_r17_blocks', 'x_r17_loaded')]
CASES += [('on', c, RULE(), NO_COMMIT, 's_two', [{}, {'initPolicy': 'same'}, {'simpleFrontEnd': True}]) for c in CPUS]
CASES += [
   ('block', 'ZEN3', RULE(block=64), RULE(), 's_twice', [{}]),
   ('block', 'ZEN3', RULE(block=16), RULE(), 's_half', [{}]),
   ('unit', 'ZEN3', RULE(unit=1), RULE(), 's_two', [{}]),
   ('unit', 'ZEN3', RULE(unit=8), RULE(), 's_two_d', [{}]),
   ('window', 'ZEN3', RULE(window=2), RULE(), 's_near', [{}]),
   ('window', 'ZEN3', RULE(window=8), RULE(), 's_apart', [{}]),
   ('delay', 'ZEN3', RULE(delay=8), RULE(), 's_two', [{}]),
   # the older rules for narrow stores, which no configuration uses since round 17
   ('line-ports', 'ZEN3', dict(NO_COMMIT, storeLineRestrictedPorts='t'), NO_COMMIT, 's_step2', [{}]),
   ('narrow-penalty', 'ZEN3', dict(NO_COMMIT, narrowStorePenalty=3), NO_COMMIT, 's_two', [{}]),
]
RULES = [{}, RULE(64), RULE(16), RULE(64, 8, 9, 7), RULE(32, 1), RULE(32, 32, 3, 2), RULE(32, 2, 1, 4), RULE(32, 4, 0, 4), RULE(8, 4, 6, 3), RULE(48, 8, 5, 5), RULE(4, 2, 20, 11)]
BOUNDARY += [('commit-%d' % i, 'ZEN3', p, b, {}) for b in STORES for i, p in enumerate(RULES)]
BOUNDARY += [('commit-options', 'ZEN3', {}, b, o) for b in STORES for o in ({'initPolicy': 'same'}, {'initPolicy': 'stack'}, {'alignmentOffset': R.randrange(1, 64)},
                                                                         {'minCycles': 1000})]
BOUNDARY += [('commit-offset', 'ZEN3', {}, b, {'alignmentOffset': o}) for b in ('s_rip', 's_rip_rdi', 's_rip_next') for o in range(0, 64, 3)]
BOUNDARY += [('commit-other-cpu', c, RULE(), b, {}) for c in CPUS for b in STORES[R.randrange(3)::3]]
BOUNDARY += [('commit-zmm', c, p, 's_zmm', {}) for c in ('SKX', 'ICX') for p in RULES[1:]]
# (the rules for loads whose forwarding fails need canonicalAddresses)
BOUNDARY += [('commit-old-addresses', c, dict(RULE(), canonicalAddresses=False, loadValueNumbering=False, storeForwardFailCommit=None, storeForwardHiddenStores=False,
                                             storeWriteBuffer=None), b, {})
             for c in ('ZEN3', 'ICX') for b in ('s_step2', 's_loaded_same', 's_in_memory', 's_stack', 's_lea')]
BOUNDARY += [('commit-old-rules', 'ZEN3', dict(p, storeLineRestrictedPorts='t', narrowStorePenalty=3), b, {}) for b in STORES for p in (NO_COMMIT, RULE())]

# ---------------------------------------------------------------------------------------------------------------------------
# ZEN3's tables: latencies of POPCNT, LZCNT and TZCNT (no dependency on the destination) and of conversions (3 cycles from the old value)

blocks({
   't_count': 'popcnt eax, ebx; lzcnt eax, ecx; tzcnt rax, rdx; popcnt rax, [rsi]; lzcnt eax, [rsi]; tzcnt rax, [rsi]',
   't_count_chain': 'popcnt rax, rax; lzcnt rbx, rax; tzcnt ecx, ebx; add rax, rcx',
   't_si2sd': 'cvtsi2sd xmm0, eax; cvtsi2sd xmm0, rbx',
   't_si2ss': 'cvtsi2ss xmm0, eax; cvtsi2ss xmm0, rbx',
   't_si2sd_m': 'cvtsi2sd xmm0, dword ptr [rsi]; cvtsi2ss xmm0, qword ptr [rsi]',
   't_vsi2sd': 'vcvtsi2sd xmm0, xmm0, eax; vcvtsi2ss xmm1, xmm0, rbx; vcvtsi2sd xmm0, xmm1, dword ptr [rsi]; vcvtsi2ss xmm0, xmm0, qword ptr [rsi]',
   't_vsd2ss': 'vcvtsd2ss xmm0, xmm0, qword ptr [rsi]; vcvtss2sd xmm0, xmm0, dword ptr [rsi]; vcvtsd2ss xmm0, xmm0, xmm0',
})
BOUNDARY += [('tables', 'ZEN3', {}, b, o) for b in CODE if b.startswith('t_') for o in ({}, {'simpleFrontEnd': True})]

# microcoded instructions hold up the decoders (`microcodeOps`), which shows only without `microcodeDispatch` and `microcodeAlone`
BOUNDARY += [('cache-microcode', 'ZEN3', dict(CACHE(1, 2, 127), microcodeDispatch=[], microcodeAlone=False), b, o) for b in ('microcode', 'microcode2')
             for o in ({}, {'alignmentOffset': 5})]

# opCacheEntryFields, opCacheLinesAhead, linesPerGroup, branchesPerGroup: the 64-byte lines of the code (round 18)
LINES = lambda fields=4, ahead=8, lines=2, branches=2: {'opCacheEntryFields': fields, 'opCacheLinesAhead': ahead, 'linesPerGroup': lines, 'branchesPerGroup': branches}
blocks({
   'l_long': '; '.join([NOP[9]] * 12),
   'l_cross': '; '.join(['movabs rax, 0x123456789abcdef', 'add rbx, rcx', NOP[8], 'vpaddd ymm0, ymm1, ymmword ptr [rsi+0x1000]'] * 5),
   'l_tiny': 'add rax, rbx',
   'l_uops': '; '.join(['add r9, r10', 'mov r11, r12', 'add r9, r10', 'mov r11, r12', 'shld rax, rbx, cl', 'shld rax, rbx, cl', 'rcr rax, 3']),
   'l_branches': '; '.join(['jc 1f', '1: inc rax', 'jc 1f', '1: jc 1f', '1: inc rbx'] * 3),
   'l_pairs': '; '.join(['cmp rax, rbx', 'je 1f', '1: test rcx, rcx', 'je 1f', '1: ' + NOP[2]] * 3),
})
CASES += [('lines', 'ZEN3', {}, p, b, [o]) for p, b, o in (
   (LINES(ahead=0), 'l_long', {'alignmentOffset': 40}), (LINES(lines=0), 'imm_mix', {'alignmentOffset': 40}), (LINES(lines=0), 'imm64', {}), (LINES(branches=0), 'l_branches', {}), (LINES(branches=0), 'jumps', {}),
   (LINES(fields=2), 'imm_mix', {}), (LINES(fields=2), 'fused_imm', {}))]
LINE_VALUES = [{}, LINES(ahead=0, lines=0, branches=0), LINES(ahead=1), LINES(ahead=2), LINES(lines=1), LINES(lines=3), LINES(lines=0), LINES(branches=1), LINES(branches=3), LINES(branches=0), LINES(fields=0), LINES(fields=3), LINES(fields=7)]
BOUNDARY += [('lines-%d' % i, 'ZEN3', p, b, {'alignmentOffset': R.randrange(64)}) for b in SMALL + ['l_long', 'l_cross', 'l_tiny', 'l_branches', 'l_pairs'] for i, p in enumerate(LINE_VALUES)]
BOUNDARY += [('lines-tiny', 'ZEN3', p, 'l_tiny', {'alignmentOffset': o}) for o in range(56, 64) for p in ({}, LINES(ahead=1), LINES(lines=1))]
# (an instruction of more than two macro-ops takes two slots, which shows only without `microcodeDispatch` and `microcodeAlone`)
BOUNDARY += [('lines-uops', 'ZEN3', dict(microcodeDispatch=[], microcodeAlone=False), 'l_uops', {'alignmentOffset': o}) for o in (0, 50)]
BOUNDARY += [('lines-other-cpu', c, LINES(), b, {}) for c in ('SKL', 'ICX', 'ADL-P', 'ADL-E') for b in ('l_long', 'l_branches')]
BOUNDARY += [('lines-options', 'ZEN3', {}, b, o) for b in ('l_long', 'l_cross', 'l_branches', 'l_pairs') for o in ({'simpleFrontEnd': True}, {'noMacroFusion': True}, {'noMicroFusion': True}, {'minCycles': 1000})]

JSON_EVERY = 41      # the -json output for every 41st boundary case whose block is at most 80 bytes
JSON_BYTES = 80


def write(path, lines):
   with gzip.GzipFile(path, 'wb', mtime=0) as g:
      for l in lines:
         g.write((l + '\n').encode())


if __name__ == '__main__':
   uicaDir, objDir, outDir = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]), os.path.abspath(sys.argv[3])
   import export_fixtures as ef
   ef.init(uicaDir)  # (for hexOfFile; this process simulates nothing, the cases run in new processes)
   code = {name: assemble([l.replace('1: ', '1:\n') for l in lines]) for name, lines in CODE.items()}
   tasks, against, seen = [], [], set()
   for v, b, p, a, f, opts in CASES:
      h = ef.hexOfFile(os.path.join(objDir, f + '.o')) if f.startswith('x_r17_') else code[f]
      for o in opts:
         tasks.append((uicaDir, (v, b, p, f, h, o), len(h) <= 400 and not o and v not in seen))
         against.append(a)
         seen.add(v)
   n = len(tasks)
   small = 0
   for v, b, p, name, o in BOUNDARY:
      h = code[name]
      isSmall = len(h) <= 2 * JSON_BYTES
      tasks.append((uicaDir, (v, b, p, name, h, o), isSmall and small % JSON_EVERY == 0))
      small += isSmall
   with Pool(int(os.environ.get('JOBS', '5')), maxtasksperchild=1) as pool:
      lines = pool.map(run, tasks, chunksize=1)
   # 'against' goes behind the variant
   first = [json.dumps({**{'variant': None, 'against': a}, **json.loads(l)}) for a, l in zip(against, lines[:n])]
   write(os.path.join(outDir, 'model_r17.jsonl.gz'), first)
   write(os.path.join(outDir, 'model_r17_boundary.jsonl.gz'), lines[n:])
   print(n, 'cases,', len(lines) - n, 'boundary cases,', sum('"error": ' in l for l in lines), 'errors')
