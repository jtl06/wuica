#!/usr/bin/env python3
"""Cases for crates/wuica/tests/model_r17.rs: ADL-P's parameters of model round 17 (and ADL-E's one), run by the reference with the
parameters set, each case in a new process.

Usage: gen_model_r17_adlp_cases.py UICA_DIR OUT_DIR
Writes OUT_DIR/model_r17_adlp.jsonl.gz (CASES: each must give another result than with the parameters `against`) and
OUT_DIR/model_r17_adlp_boundary.jsonl.gz (BOUNDARY: the blocks of each mechanism with many values of its parameters; a part of them
with their -json output). One section per mechanism, each with its own blocks, CASES and BOUNDARY, like gen_model_r17_cases.py (ZEN3)."""
import gzip, json, os, random, re, sys
from multiprocessing import Pool

TOOLS = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, TOOLS)
from gen_model_r15_cases import assemble, run

LOOP = ['dec r15', 'jne l']
CODE = {}      # block -> lines
CASES = []     # (variant, base configuration, parameters, parameters that give another result, block, options)
BOUNDARY = []  # (variant, base configuration, parameters, block, options)
R = random.Random(1717)
NOP = 'nop'
M1000 = {'minCycles': 1000}


def blocks(d, loop=LOOP):
   """the blocks of a dict name -> 'line; line; ...'; loop: the lines at the end"""
   for name, body in d.items():
      assert name not in CODE, name
      CODE[name] = [l.strip() for l in body.split(';') if l.strip()] + loop
   return list(d)


def times(n, *lines):
   return '; '.join(list(lines) * n)


# ---------------------------------------------------------------------------------------------------------------------------
# zeroLatencyDestNotRead: a register that an instruction only writes, but whose latencies in the tables are all 0, is not an input

COUNTS = ['popcnt', 'lzcnt', 'tzcnt']
d = {}
for m in COUNTS:
   d['d_%s_64r' % m] = 'add r8, r9; add r8, r10; %s r8, r14' % m
   d['d_%s_32r' % m] = 'add r8, r9; add r8, r10; %s r8d, r14d' % m
   d['d_%s_16r' % m] = 'add r8, r9; add r8, r10; %s r8w, r14w' % m
   d['d_%s_64m' % m] = 'add r8, r9; add r8, r10; %s r8, qword ptr [rdi]' % m
   d['d_%s_32m' % m] = 'add r8, r9; add r8, r10; %s r8d, dword ptr [rdi+4]' % m
   d['d_%s_16m' % m] = 'add r8, r9; add r8, r10; %s r8w, word ptr [rdi]' % m
   d['d_%s_own' % m] = '%s r8, r8; add r8, r9' % m                        # the source is the destination: it is read
   d['d_%s_addr' % m] = 'add r8, r9; %s r8, qword ptr [r8]' % m           # the address is read
   d['d_%s_flags' % m] = '%s r8, r14; cmovc rax, r8; adc rbx, rax' % m
d.update({
   'd_bsf': 'add r8, r9; add r8, r10; bsf r8, r14',
   'd_bsr': 'add r8, r9; add r8, r10; bsr r8, r14',
   'd_blsr': 'add r8, r9; blsr r8, r8; andn r8, r8, r9; pext r8, r8, r10',
   'd_movzx': 'add r8, r9; movzx r8d, r9b; add r9, r8',
   'd_movzx_same': 'movzx r8d, r8b; add r8, r9',
   'd_mov8': 'add r8, r9; mov r8b, r9b; add r9, r8',
   'd_mov8_mem': 'add r8, r9; mov r8b, [rdi]; add r9, r8',
   'd_zero': 'xor r8d, r8d; add r8, r9; sub r9, r9; add r9, r8',
   'd_same_reg_vec': 'vpxor xmm0, xmm0, xmm0; vpaddd xmm0, xmm0, xmm1; vpcmpeqd xmm1, xmm1, xmm1; vpaddd xmm1, xmm1, xmm0',
   'd_vmov': 'vaddps ymm0, ymm0, ymm1; vmovaps ymm1, ymm0; vmovdqu xmm0, xmm1; movaps xmm2, xmm0; addps xmm0, xmm2',
   'd_round': 'addps xmm0, xmm1; roundps xmm0, xmm2, 1; sqrtss xmm0, xmm3; cvtsi2sd xmm0, eax',
   'd_stos': 'stosd; add rdi, 4; stosq; push rax; pop rbx',
   'd_three': 'popcnt r8, r14; lzcnt r9, r8; tzcnt r10, r9; popcnt r8, r10; add r14, r8',
   'd_many': 'popcnt r8, r14; add r8, r9; add r10, r11; add r8, r10; add rax, r8',
   'd_xchg': 'xchg r8, r9; popcnt r8, r14; xadd r8, r10; cmpxchg r9, r8',
})
DEST = blocks(d)
OFF = {'zeroLatencyDestNotRead': False}
ON = {'zeroLatencyDestNotRead': True}
CASES += [('dest', c, {}, OFF, b, [{}]) for c in ('ADL-P', 'ADL-E') for b in ('d_popcnt_64r', 'd_popcnt_32m', 'd_lzcnt_64r', 'd_tzcnt_64m', 'd_tzcnt_32r', 'd_many')]
CASES += [('dest-on', c, ON, OFF, b, [{}]) for c in ('ICX',) for b in ('d_popcnt_64r', 'd_tzcnt_32m')]   # (the stock models have an older rule for this)
BOUNDARY += [('dest', c, p, b, {}) for c in ('ADL-P', 'ADL-E') for p in ({}, OFF) for b in DEST]
BOUNDARY += [('dest-on', c, ON, b, {}) for c in ('ZEN3', 'ICX', 'SKL') for b in DEST]
BOUNDARY += [('dest-simple', 'ADL-P', {}, b, {'simpleFrontEnd': True}) for b in DEST[::3]]

# ---------------------------------------------------------------------------------------------------------------------------
# wbMaxOvertakes: in how many cycles a ready uop is overtaken at a write-back conflict

LEAS = ['lea rbx, [r13+r14]', 'lea rdx, [r13+r14]', 'lea rsi, [r13+r14]', 'lea rdi, [r13+r14]', 'lea rbp, [r13+r14]', 'lea r12, [r13+r14]']
d = {}
for k in (1, 2, 3, 4):
   for n in (2, 4, 6, 8, 11):
      ops = ['popcnt %s, r14' % r for r in ['r8', 'r9', 'r10', 'r11'][:k]] + [LEAS[i % 6] for i in range(n)]
      R.shuffle(ops)
      d['o_%d_%d' % (k, n)] = '; '.join(ops)
d.update({
   'o_imul': times(3, 'imul r8, r14, 3', 'add rax, 1', 'xor rbx, rdx', 'sub rdx, 5'),
   'o_imul_chain': 'imul r8, r8; imul r9, r9; imul r10, r10; add rax, rbx; add rbx, rax; add rdx, rax',
   'o_crc': times(2, 'crc32 r8, r9', 'popcnt r10, r14', 'and rax, rdx', 'or rbx, rsi'),
   'o_shld': times(2, 'shld r8, r9, 3', 'pdep r10, r11, r14', 'mov rax, 5', 'add rbx, rax', 'lea rdx, [rbx+rax*2]'),
   'o_flags': times(2, 'popcnt r8, r14', 'cmp rax, rbx', 'test rdx, rsi', 'bt rdi, 3', 'setc al'),
   'o_vec': times(2, 'vmulps ymm0, ymm1, ymm2', 'vpaddd ymm3, ymm4, ymm5', 'popcnt r8, r14', 'vaddps ymm6, ymm4, ymm5', 'add rax, 1'),
   'o_fma': times(2, 'vfmadd231ps xmm0, xmm8, xmm9', 'vfmadd231ps xmm1, xmm8, xmm9', 'vpaddd xmm2, xmm8, xmm9', 'vandps xmm3, xmm8, xmm9', 'vaddps xmm4, xmm8, xmm9'),
   'o_load': times(2, 'popcnt r8, [rsi]', 'add rax, [rsi+8]', 'imul rbx, [rsi+16]', 'xor rdx, rax'),
   'o_store': times(2, 'popcnt r8, r14', 'mov [rsi], r8', 'add rax, r8', 'mov [rsi+8], rax', 'inc rbx'),
   'o_long': '; '.join(['popcnt r8, r14', 'popcnt r9, r14', 'popcnt r10, r14'] * 6 + LEAS * 6),
})
OVER = blocks(d)
W = lambda n: {'wbMaxOvertakes': n}
CASES += [('overtake', 'ADL-P', {}, W(None), b, [{}, M1000]) for b in ('o_3_8', 'o_3_11')]
CASES += [('overtake', 'ADL-P', W(2), {}, 'o_2_8', [{}])]
BOUNDARY += [('overtake', 'ADL-P', W(n), b, {}) for n in (None, 0, 1, 2, 3, 5, 48) for b in OVER]
BOUNDARY += [('overtake', 'ADL-P', {}, b, o) for b in OVER for o in (M1000, {'initPolicy': 'same'})]
BOUNDARY += [('overtake-all', 'ADL-P', dict(W(n), wbGprOnly=False, wbConflictPorts=p), b, {}) for n, p in ((1, '1'), (3, '015'), (2, '0156A')) for b in OVER]
BOUNDARY += [('overtake', 'ADL-E', W(n), b, {}) for n in (0, 1, 4) for b in OVER]
BOUNDARY += [('overtake', 'SKL', dict(W(n), wbConflictPorts='1', wbGprOnly=g), b, {}) for n, g in ((1, True), (4, False)) for b in OVER[::2]]

# ---------------------------------------------------------------------------------------------------------------------------
# aesBypassDelay (from round 14, now also in ADL-P)

VEC = {'pxor': 'vpxor xmm0, xmm0, xmm14', 'paddd': 'vpaddd xmm0, xmm0, xmm14', 'addps': 'vaddps xmm0, xmm0, xmm14', 'shufps': 'vshufps xmm0, xmm0, xmm14, 1',
       'mulps': 'vmulps xmm0, xmm0, xmm14', 'andps': 'vandps xmm0, xmm0, xmm14', 'mov': 'vmovaps xmm1, xmm0; vpor xmm0, xmm1, xmm14',
       'load': 'vpxor xmm0, xmm0, xmmword ptr [rdi]', 'store': 'vmovups xmmword ptr [rdi], xmm0; vpxor xmm0, xmm14, xmmword ptr [rdi]',
       'gpr': 'vmovq rax, xmm0; add rax, rbx; vmovq xmm0, rax'}
AES = ['vaesenc xmm0, xmm0, xmm13', 'vaesdec xmm0, xmm0, xmm13', 'vaesenclast xmm0, xmm0, xmm13', 'aesdeclast xmm0, xmm13', 'aesenc xmm0, xmmword ptr [rsi]']
d = {'a_%d_%s' % (i, k): times(2, a, v) for i, a in enumerate(AES) for k, v in VEC.items() if i < 2 or k in ('pxor', 'addps', 'load', 'store')}
d.update({
   'a_only': times(4, AES[0]),
   'a_key': times(3, 'vaesenc xmm1, xmm14, xmm0', 'vpxor xmm0, xmm15, xmm1'),
   'a_imc': 'aesimc xmm0, xmm0; aesenc xmm0, xmm1; aeskeygenassist xmm0, xmm0, 1; pxor xmm0, xmm1',
   'a_clmul': 'vaesenc xmm0, xmm0, xmm1; vpclmulqdq xmm0, xmm0, xmm1, 1; vpxor xmm0, xmm0, xmm2',
   'a_ymm': 'vaesenc ymm0, ymm0, ymm1; vpxor ymm0, ymm0, ymm2; vaesenclast ymm0, ymm0, ymm3; vaddps ymm0, ymm0, ymm1',
})
AESB = blocks(d)
A = lambda n: {'aesBypassDelay': n}
CASES += [('aes', 'ADL-P', {}, A(0), b, [{}]) for b in ('a_0_pxor', 'a_0_addps', 'a_1_shufps', 'a_2_pxor', 'a_key')]
BOUNDARY += [('aes', 'ADL-P', p, b, {}) for p in ({}, A(0), A(3)) for b in AESB] + [('aes', 'ADL-E', A(1), b, {}) for b in AESB[::2]]

# ---------------------------------------------------------------------------------------------------------------------------
# fastAddDelaysAllInputs: all inputs of the consumer of a fast FP add are late

ADDS = {'addps': 'vaddps xmm1, xmm13, xmm14', 'subsd': 'vsubsd xmm1, xmm13, xmm14', 'addpd_y': 'vaddpd ymm1, ymm13, ymm14', 'subss_l': 'subss xmm1, xmm14',
        'addsubps': 'vaddsubps xmm1, xmm13, xmm14', 'maxps': 'vmaxps xmm1, xmm13, xmm14', 'add_mem': 'vaddps xmm1, xmm13, xmmword ptr [rdi]'}
CONS = {'mulps': 'vmulps xmm0, xmm0, xmm1', 'fma': 'vfmadd231ps xmm0, xmm13, xmm1', 'fma213': 'vfmadd213ps xmm0, xmm1, xmm14', 'unpck': 'vunpcklps xmm0, xmm0, xmm1',
        'addps': 'vaddps xmm0, xmm0, xmm1', 'paddd': 'vpaddd xmm0, xmm0, xmm1', 'blendv': 'vblendvps xmm0, xmm0, xmm13, xmm1', 'mul_mem': 'vmulps xmm0, xmm0, xmmword ptr [rsi]; vpor xmm0, xmm0, xmm1',
        'store': 'vmovups xmmword ptr [rsi], xmm1; vmulps xmm0, xmm0, xmm14', 'cmp': 'vucomiss xmm0, xmm1; setc al; vpinsrb xmm0, xmm0, eax, 1',
        'mov': 'vmovaps xmm2, xmm1; vmulps xmm0, xmm0, xmm2', 'cvt': 'vcvtsd2si rax, xmm1; vcvtsi2sd xmm0, xmm0, rax', 'div': 'vdivps xmm0, xmm0, xmm1'}
d = {'f_%s_%s' % (a, c): '; '.join([ADDS[a], CONS[c], CONS[c]]) for a in ADDS for c in CONS if a in ('addps', 'subsd') or c in ('mulps', 'unpck', 'addps')}
d.update({
   'f_far': '; '.join(['vaddps xmm1, xmm13, xmm14'] + ['vmulps xmm0, xmm0, xmm1'] * 12),
   'f_before': times(4, 'vmulps xmm0, xmm0, xmm1') + '; vaddps xmm1, xmm1, xmm14',
   'f_address': 'vaddsd xmm1, xmm1, xmm14; vmovq rax, xmm1; vmulsd xmm0, xmm0, qword ptr [rdi+rax*8]',
   'f_two': 'vaddps xmm1, xmm13, xmm14; vsubps xmm2, xmm13, xmm14; vmulps xmm0, xmm1, xmm2; vfmadd231ps xmm0, xmm1, xmm2',
   'f_chain': 'vaddps xmm0, xmm0, xmm1; vaddps xmm0, xmm0, xmm1; vmulps xmm0, xmm0, xmm1; vsubps xmm0, xmm0, xmm1',
   'f_flags': 'vaddsd xmm0, xmm0, xmm1; vucomisd xmm0, xmm2; cmova rax, rbx; vcvtsi2sd xmm1, xmm1, rax',
   'f_high': 'vaddps ymm1, ymm13, ymm14; vextractf128 xmm2, ymm1, 1; vaddps xmm0, xmm1, xmm2; vhaddps xmm0, xmm0, xmm0',
})
FAST = blocks(d)
F = lambda a, n=1: {'fastAddDelaysAllInputs': a, 'fastAddBypassDelay': n}
CASES += [('fastadd', 'ADL-P', {}, F(False), b, [{}, M1000]) for b in ('f_addps_mulps', 'f_subsd_fma', 'f_far', 'f_addps_unpck')]
CASES += [('fastadd', 'SKL', F(True, 2), F(False, 2), 'f_far', [{}])]
BOUNDARY += [('fastadd', c, p, b, {}) for c, p in (('ADL-P', {}), ('ADL-P', F(False)), ('ADL-P', F(True, 3)), ('ADL-P', F(True, 0)), ('ADL-E', F(True, 2)), ('SKL', F(True)))
             for b in FAST]

# ---------------------------------------------------------------------------------------------------------------------------
# foldedShiftPortCycles: a shift of a value that the renamer computed occupies its port

SETS = {'lea': 'lea %s, [r13+5]', 'add': 'add %s, 5', 'sub': 'sub %s, 7', 'inc': 'inc %s', 'mov': 'mov %s, r13', 'lea3': 'lea %s, [r13+r14]', 'imm': 'mov %s, 77'}
SHIFTS = {'shr': 'shr %s, 3', 'shl1': 'shl %s, 1', 'sar': 'sar %s, 5', 'rol': 'rol %s, 7', 'ror1': 'ror %s, 1', 'shlx': 'shlx %s, %s, r14', 'rorx': 'rorx %s, %s, 9', 'shlcl': 'shl %s, cl',
          'shld': 'shld %s, r14, 3', 'imul': 'imul %s, %s, 3', 'and': 'and %s, 15'}
SH = ['r8', 'r9', 'r10', 'r11', 'r12', 'rdx']
d = {}
for s in SETS:
   for t in SHIFTS:
      if s in ('lea', 'add') or t in ('shr', 'shlx'):
         k = 1 + len(d) % 4
         d['h_%s_%s_%d' % (s, t, k)] = '; '.join('%s; %s' % (SETS[s] % r, SHIFTS[t].replace('%s', r)) for r in SH[:k])
d.update({'h_k%d' % k: '; '.join('lea %s, [r13+5]; shr %s, 3' % (r, r) for r in SH[:k]) for k in range(1, 7)})
d.update({
   'h_32': 'add r8d, 5; shr r8d, 3; add r9d, 1; shl r9, 2',
   'h_count': 'add r14, 1; shlx r8, r9, r14; shrx r10, r14, r9',
   'h_mem': 'add rsi, 8; shr dword ptr [rsi], 3; shrx r8, qword ptr [rsi], r14; add r14, 1',
   'h_twice': 'add r8, 5; shr r8, 3; shr r8, 3; sar r9, 1; add r9, 1',
   'h_round': 'mov rdx, qword ptr [rdi]; add rdx, 63; shr rdx, 6',
   'h_ports': 'add r8, 1; shl r8, 2; ' + times(3, 'cmp rax, rbx', 'sete al', 'adc rdx, rsi'),
   'h_simd': 'add r8, 1; vmovq xmm0, r8; vpslld xmm0, xmm0, 3; vpsrlq ymm1, ymm1, 5',
})
SHIFT = blocks(d)
H = lambda n: {'foldedShiftPortCycles': n}
CASES += [('shift', 'ADL-P', {}, H(0), b, [{}]) for b in ('h_k2', 'h_k3', 'h_k6', 'h_round')]
CASES += [('shift', 'ADL-P', H(4), {}, 'h_k2', [{}])]
BOUNDARY += [('shift', 'ADL-P', p, b, {}) for p in ({}, H(0), H(1), H(3), dict(H(2), foldedShiftDelay=0), dict(H(5), splitLoadCycles=0)) for b in SHIFT]
BOUNDARY += [('shift', c, dict(H(3), renameImmediateFolding=True, foldedShiftDelay=1), b, {}) for c in ('ICX', 'SKL') for b in SHIFT[::3]]

# ---------------------------------------------------------------------------------------------------------------------------
# unlaminatedStartEntries: where an unlaminated uop can be in an issue group

UNL = ['cmp byte ptr [rdi+r13], 1', 'vpaddb xmm2, xmm13, xmmword ptr [rdi+r13]', 'vaddps ymm3, ymm13, ymmword ptr [rdi+r13*4]', 'mov [rsi+r13], al',
       'add dword ptr [rsi+r13*4], 5', 'cmp dword ptr [rdi], 5', 'add rax, [rdi+r13]', 'vpinsrb xmm4, xmm4, byte ptr [rdi+r13], 1']
d = {'u_%d_%d' % (i, n): '; '.join([UNL[i]] + [NOP] * n) for i in (0, 1) for n in range(0, 12)}
d.update({'u_%d_4' % i: '; '.join([UNL[i]] + [NOP] * 4) for i in range(2, len(UNL))})
for k in range(24):
   ops = [R.choice(UNL) for _ in range(R.randint(1, 4))] + [R.choice([NOP, NOP, NOP, 'add rbx, 1', 'mov rcx, rdx', 'mov rdx, [rsi+8]']) for _ in range(R.randint(2, 12))]
   R.shuffle(ops)
   d['u_random_%d' % k] = '; '.join(ops)
d.update({
   'u_merge': 'mov ah, 5; cmp byte ptr [rdi+r13], 1; add rax, 1; nop; vpaddb xmm2, xmm13, xmmword ptr [rdi+r13]; nop; nop',
   'u_serial': 'nop; nop; nop; cmp byte ptr [rdi+r13], 1; lfence; nop; nop; nop; cmp byte ptr [rdi+r13], 1',
   'u_stack': 'push rax; mov rbx, [rsp+r13]; pop rcx; cmp byte ptr [rsp+r13], 1; nop; nop',
   'u_fused_branch': 'nop; nop; cmp byte ptr [rdi+r13], 1; je l; nop; cmp qword ptr [rdi+r13], rax; je l; nop; nop; nop',
   'u_microcode': 'nop; nop; nop; nop; xadd [rsi+r13], rax; nop; nop; nop; cmpxchg [rsi+r13], rbx',
})
UNLAM = blocks(d)
U = lambda n: {'unlaminatedStartEntries': n}
CASES += [('unlaminated', 'ADL-P', {}, U(0), b, [{}, M1000]) for b in ('u_0_5', 'u_1_5', 'u_0_10', 'u_random_2')]
CASES += [('unlaminated', 'ADL-P', U(1), {}, 'u_0_5', [{}]), ('unlaminated', 'ICX', U(2), {}, 'u_0_5', [{}])]
BOUNDARY += [('unlaminated', 'ADL-P', p, b, {}) for p in ({}, U(0), U(1), U(2), U(4), U(5)) for b in UNLAM]
BOUNDARY += [('unlaminated', c, U(n), b, {}) for c, n in (('ICX', 3), ('SKL', 2), ('HSW', 1), ('ADL-E', 2)) for b in UNLAM[::2]]
BOUNDARY += [('unlaminated-options', 'ADL-P', {}, b, o) for b in UNLAM[::3] for o in ({'simpleFrontEnd': True}, {'noMicroFusion': True}, {'noMacroFusion': True}, {'alignmentOffset': 17})]

# ---------------------------------------------------------------------------------------------------------------------------
# activityWindow, activityRates, activityTrigger, activityWeights, activityPerCycle: the power limiter

# operations (0: the destination) of all kinds: with and without the raised license, not only on ports 0, 1 and 5, without a register, with a divider
OPS = {
   'paddd': 'vpaddd {0}, ymm13, ymm14', 'andps': 'vandps {0}, ymm13, ymm14', 'pshufb': 'vpshufb {0}, ymm13, ymm14', 'shufps': 'vshufps {0}, ymm13, ymm14, 1',
   'psllw': 'vpsllw {0}, ymm13, 3', 'pabsd': 'vpabsd {0}, ymm13', 'pshufd': 'vpshufd {0}, ymm13, 3', 'pshufhw': 'vpshufhw {0}, ymm13, 3', 'pshuflw': 'vpshuflw {0}, ymm13, 3',
   'permilps': 'vpermilps {0}, ymm13, 3', 'permilpd': 'vpermilpd {0}, ymm13, ymm14', 'movshdup': 'vmovshdup {0}, ymm13', 'movsldup': 'vmovsldup {0}, ymm13',
   'movddup': 'vmovddup {0}, ymm13', 'ptest': 'vptest ymm13, ymm14', 'testps': 'vtestps ymm13, ymm14', 'pmovmskb': 'vpmovmskb eax, ymm13', 'movmskpd': 'vmovmskpd eax, ymm13',
   'perm2i128': 'vperm2i128 {0}, ymm13, ymm14, 1', 'mulps': 'vmulps {0}, ymm13, ymm14', 'addps': 'vaddps {0}, ymm13, ymm14', 'divps': 'vdivps {0}, ymm13, ymm14',
   'paddd_x': 'vpaddd {1}, xmm13, xmm14', 'extract': 'vextracti128 {1}, ymm13, 1', 'broadcast': 'vpbroadcastd {0}, xmm13', 'cvt': 'vcvtdq2ps {0}, ymm13',
   'packed_min': 'vpminsd {0}, ymm13, ymm14', 'blendv': 'vpblendvb {0}, ymm13, ymm14, ymm12', 'zero': 'vpxor {0}, {0}, {0}', 'movdqa': 'vmovdqa {0}, ymm13',
   'pmaskmov': 'vpmaskmovd {0}, ymm13, ymmword ptr [rdi]'}
MEM = {'y': 'vmovdqu {0}, ymmword ptr [rdi+%d]', 'x': 'vmovdqu {1}, xmmword ptr [rdi+%d]', 'q': 'mov rax, qword ptr [rdi+%d]', 'Y': 'vmovdqu ymmword ptr [rsi+%d], ymm15',
       'X': 'vmovdqu xmmword ptr [rsi+%d], xmm15', 'Q': 'mov qword ptr [rsi+%d], rbx'}


def mix(ops, mem):
   """the operations and the memory accesses (letters of MEM), spread evenly"""
   lines = [((i + 0.5) / len(ops), OPS[o].format('ymm%d' % (i % 8), 'xmm%d' % (i % 8))) for i, o in enumerate(ops)]
   lines += [((i + 0.4) / len(mem), (MEM[m] % (32 * i)).format('ymm%d' % (8 + i % 3), 'xmm%d' % (8 + i % 3))) for i, m in enumerate(mem)]
   return '; '.join(l for _, l in sorted(lines))


d = {'b_%s' % o: mix([o] * 9, 'yyyyyy') for o in OPS}
d.update({'b_n%d_%s' % (n, m): mix(['paddd'] * n, m) for n, m in [(12, 'yyyyyyyy'), (12, 'YYYYYYYY'), (0, 'yYyyYyyYyyYyy'), (12, 'xxxxxxxx'), (12, 'qqqqqqqqqqqq'), (12, 'XXXXXX'), (9, 'QQQQQQ'),
                                                                 (6, 'yyyyyyyyyyyy'), (8, 'yyYyyY'), (8, 'yxqYXQ'), (3, 'yyyyyyyyyYYYY'), (15, 'yY'), (0, 'YYYYYY'), (0, 'yyyyyyyy')]})
d.update({'b_loadop_%s' % o: '; '.join('v%s ymm%d, ymm13, ymmword ptr [rdi+%d]' % (o, i, 32 * i) for i in range(8)) for o in ('paddb', 'mulps', 'pand')})
d.update({
   'b_loadop1': '; '.join('vpabsb ymm%d, ymmword ptr [rdi+%d]' % (i, 32 * i) for i in range(6)),
   'b_loadop_imm': '; '.join('vpshufd ymm%d, ymmword ptr [rdi+%d], 1' % (i, 32 * i) for i in range(6)),
   'b_chain': 'vpaddd ymm0, ymm0, ymmword ptr [rdi]; vpxor ymm0, ymm0, ymmword ptr [rdi+32]; vmovdqu ymmword ptr [rsi], ymm0; vpaddd ymm1, ymm1, ymm0; vpshufb ymm1, ymm1, ymm13',
   'b_scalar': times(3, 'add rax, rbx', 'popcnt r8, r14', 'imul r9, r14', 'cmp rdx, rcx') + '; ' + mix(['paddd'] * 6, 'yyyy'),
   'b_popcnt': times(6, 'popcnt r8, r14', 'vpaddd ymm0, ymm13, ymm14', 'vpand ymm1, ymm13, ymm14', 'vmovdqu ymm2, ymmword ptr [rdi]'),
   'b_div': times(3, 'vdivps ymm0, ymm13, ymm14', 'vpaddd ymm1, ymm13, ymm14', 'vpsllw ymm2, ymm13, 3', 'vmovdqu ymm3, ymmword ptr [rdi]', 'vmulps ymm4, ymm13, ymm14'),
   'b_div_int': 'div ecx; ' + mix(['paddd'] * 9, 'yyyYYY'),
   'b_copy': '; '.join('vmovdqu ymm%d, ymmword ptr [rdi+rax+%d]; vmovdqu ymmword ptr [rsi+rax+%d], ymm%d' % (i, 32 * i, 32 * i, i) for i in range(4)) + '; add rax, 128',
   'b_unaligned': '; '.join('vpaddd ymm%d, ymm13, ymmword ptr [rdi+%d]' % (i, 32 * i + 7) for i in range(6)) + '; add rdi, 192',
   'b_rmw': mix(['paddd'] * 8, 'yyyy') + '; add dword ptr [rsi], 1; add qword ptr [rsi+8], rax',
   'b_push': 'push rax; pop rbx; ' + mix(['paddd'] * 8, 'yyyy'),
   'b_merge': 'mov ah, 5; add rax, 1; ' + mix(['paddd'] * 8, 'yyyy'),
   'b_gather': 'vpgatherdd ymm0, dword ptr [rdi+ymm1*4], ymm2; ' + mix(['paddd'] * 8, 'yyyy'),
   'b_memset': '; '.join('vmovdqu ymmword ptr [rdi+%d], ymm0' % (32 * i) for i in range(4)) + '; add rdi, 128',
   'b_big': mix(['paddd', 'pshufb', 'mulps', 'pabsd', 'paddd', 'andps'] * 8, 'yyYyxqyyYQ' * 4),
})
for k in range(24):
   d['b_random_%d' % k] = mix([R.choice(list(OPS)[:19] if R.random() < 0.7 else list(OPS)) for _ in range(R.randint(2, 16))], ''.join(R.choice('yyyyxqYYXQ') for _ in range(R.randint(1, 12))))
LIMITER = blocks(d)
A = lambda window=72, rates=(1000, 1053, 1338), trigger=1155, weights=((256, 173, 173), (159, 159, 159), (209, 117, 33)), cycle=327: {
   'activityWindow': window, 'activityRates': list(rates), 'activityTrigger': trigger, 'activityWeights': [list(w) for w in weights], 'activityPerCycle': cycle}
OFF = {'activityWindow': 0}
CASES += [('limiter', 'ADL-P', {}, OFF, b, [{}, M1000]) for b in ('b_n12_yyyyyyyy', 'b_n12_YYYYYYYY', 'b_n0_yYyyYyyYyyYyy', 'b_loadop_paddb', 'b_pabsd', 'b_loadop_imm', 'b_n12_xxxxxxxx', 'b_random_0', 'b_copy')]
CASES += [('limiter-values', 'ADL-P', p, {}, b, [{}]) for p, b in (
   (A(window=36), 'b_n12_yyyyyyyy'), (A(rates=(1200, 1053, 1338)), 'b_n12_yyyyyyyy'), (A(rates=(1000, 1053, 1100)), 'b_random_16'), (A(trigger=1000), 'b_n12_yyyyyyyy'), (A(trigger=1500), 'b_n12_yyyyyyyy'), (A(cycle=500), 'b_n12_yyyyyyyy'),
   (A(weights=((400, 173, 173), (159, 159, 159), (209, 117, 33))), 'b_n12_yyyyyyyy'), (A(weights=((256, 400, 173), (159, 159, 159), (209, 117, 33))), 'b_n12_xxxxxxxx'), (A(weights=((256, 173, 400), (159, 159, 159), (209, 117, 33))), 'b_n12_qqqqqqqqqqqq'),
   (A(weights=((256, 173, 173), (300, 159, 159), (209, 117, 33))), 'b_n12_YYYYYYYY'), (A(weights=((256, 173, 173), (159, 400, 159), (209, 117, 33))), 'b_n12_XXXXXX'), (A(weights=((256, 173, 173), (159, 159, 400), (209, 117, 33))), 'b_n9_QQQQQQ'),
   (A(weights=((256, 173, 173), (159, 159, 159), (300, 117, 33))), 'b_n12_yyyyyyyy'), (A(weights=((256, 173, 173), (159, 159, 159), (209, 117, 150))), 'b_scalar'))]
BOUNDARY += [('limiter', 'ADL-P', p, b, {}) for p in ({}, OFF, A(window=20), A(window=200, trigger=1050), A(rates=(600, 700, 800), trigger=1010), A(weights=((300, 100, 50), (250, 120, 60), (180, 90, 45)), cycle=200)) for b in LIMITER]
BOUNDARY += [('limiter', c, A(), b, {}) for c in ('ICX', 'SKL', 'HSW') for b in LIMITER[::3]]
# (an instruction that the P-core does not have blocks a resource for thousands of cycles: the simulator skips them, the window goes on)
SKIPPED = blocks({'b_blocked_%d' % n: 'vpternlogd ymm1, ymm2, ymm3, 5; ' + '; '.join('vfmadd231ps ymm%d, ymm14, ymmword ptr [rsi+%d]' % (i % 12, 32 * (i % 8)) for i in range(n)) for n in (120, 130, 145, 170)})
BOUNDARY += [('limiter-skipped', 'ADL-P', A(rates=(r, r, r), trigger=1000), b, {}) for r in (300, 335) for b in SKIPPED]
BOUNDARY += [('limiter-wb', 'ADL-P', dict(wbGprOnly=False, wbConflictPorts='015', wbMaxOvertakes=n), b, {}) for n in (None, 2) for b in LIMITER[::3]]
BOUNDARY += [('limiter-options', 'ADL-P', {}, b, o) for b in LIMITER[::3] for o in (M1000, {'simpleFrontEnd': True}, {'initPolicy': 'same'})]

# ---------------------------------------------------------------------------------------------------------------------------
# secondTakenBranchPort, and nine copies of a small loop in the loop buffer

ENDS = {'cmp': ['add rax, 1', 'cmp rax, rcx', 'jne l'], 'dec': ['dec rcx', 'jnz l'], 'test': ['test rcx, rcx', 'jne l'], 'jmp': ['jmp l'], 'mem': ['add rax, 1', 'cmp rax, [rsi]', 'jb l'],
        'bt': ['bt rax, 1', 'jc l'], 'none': ['add rax, 1'], 'cmp_imm_mem': ['cmp byte ptr [rdi], 1', 'jne l'], 'loop': ['loop l'], 'mov': ['cmp rax, rcx', 'mov rbx, rdx', 'jne l']}
TAKEN = []
for e, lines in ENDS.items():
   for n in range(0, 9 if e in ('cmp', 'dec') else 3):
      TAKEN += blocks({'t_%s_%d' % (e, n): times(n, NOP)}, lines)
for i, x in enumerate(['cmp byte ptr [rdi], 1', 'vpaddd xmm0, xmm13, xmm14', 'vmulps xmm0, xmm13, xmm14; vpsrld xmm1, xmm13, 3', 'shl rbx, 1', 'shl rbx, 1; shr rdx, 3', 'mov [rdi], rbx', 'vdivss xmm0, xmm1, xmm2',
                       'cmp rbx, rdx; sete bl', 'je l; nop', 'cmp rbx, 5; je l', 'add rbx, 1; add rdx, 1; add rsi, 1; add rdi, 1', 'vptest xmm1, xmm2; popcnt r8, r14', 'xor ebx, ebx; mov rdx, rbx',
                       'inc rbx; dec rdx', 'kmovq rbx, k1' if False else 'movd xmm0, ebx']):
   TAKEN += blocks({'t_body_%d_%s' % (i, e): x for e in ('dec',)}, ENDS['dec']) + blocks({'t_body_%d_cmp' % i: x}, ENDS['cmp'])
S = lambda p: {'secondTakenBranchPort': p}
LSD = lambda n, m=8: {'LSDUnrolling': {i: n for i in range(1, m + 1)}}      # (integer keys, as in the reference; strings in the file)
CASES += [('second', 'ADL-P', {}, S(None), b, [{}, M1000]) for b in ('t_cmp_1', 't_dec_1', 't_body_0_cmp', 't_dec_3')]
CASES += [('second-unroll', 'ADL-P', {}, LSD(6), b, [{}]) for b in ('t_cmp_1', 't_cmp_imm_mem_1')]
BOUNDARY += [('second', 'ADL-P', p, b, {}) for p in ({}, S(None), S('5'), S('6'), dict(S('1'), **LSD(4)), dict(S('0'), takenBranchPort=None)) for b in TAKEN]
BOUNDARY += [('second-options', 'ADL-P', {}, b, o) for b in TAKEN for o in (M1000, {'noMacroFusion': True}, {'simpleFrontEnd': True}, {'alignmentOffset': 60})]
BOUNDARY += [('second', c, dict(S(p), takenBranchPort='6'), b, {}) for c, p in (('ICX', '0'), ('SKL', '5')) for b in TAKEN[::2]]

# ---------------------------------------------------------------------------------------------------------------------------
# storePairFoldedOffsets: which stores at the heads of ports 4 and 9 write to one line

d = {}
for s in (1, 2, 4, 8):
   for step in (1, 8, -4):
      for n in (1, 2, 3):
         d['p_x%d_%s_%d' % (s, str(step).replace('-', 'm'), n)] = '; '.join(['mov [rsi+rax*%d+%d], r9' % (s, 8 * i) for i in range(n)] + ['add rax, %d' % step])
for step in (8, 16, 21, 22, 31, 32, 33, 63, 64, 65, -32, -64):
   d['p_base_%s' % str(step).replace('-', 'm')] = 'vmovups ymmword ptr [rdi], ymm0; add rdi, %d' % step
   d['p_disp_%s' % str(step).replace('-', 'm')] = 'mov [rdi], eax; mov [rdi%+d], ebx; mov [rdi%+d], ecx' % (step, 2 * step)
d.update({
   'p_copy': 'vmovups ymm0, ymmword ptr [rdi+rax]; vmovups ymmword ptr [rsi+rax], ymm0; add rax, 32',
   'p_two_bases': 'mov [rdi+rax], r8d; mov [rsi+rax], r9d; add rax, 4',
   'p_index_disp': 'mov [rax*8+0x1000], r9; add rax, 1',
   'p_index_only': 'mov [rax*4], r9d; mov [rax*4+60], r9d; mov [rax*4+64], r9d; add rax, 1',
   'p_index_scale': 'mov [rsi+rax*4], r9d; mov [rsi+rax*8], r9d; add rax, 1',
   'p_index_and_none': 'mov [rsi+rax], r9d; mov [rsi], r9d; add rax, 1',
   'p_both': 'mov [rsi+rax*8], r9; add rax, 2; add rsi, 8',
   'p_cancel': 'mov [rsi+rax*8], r9; add rax, 1; sub rsi, 8',
   'p_lea': 'mov [rsi], r9; lea rsi, [rsi+8]',
   'p_lea2': 'mov [rsi], r9; lea rsi, [rsi+r10]',
   'p_mov': 'mov rdi, rsi; mov [rdi], r9; add rdi, 8; mov [rdi], r9; mov [rsi+16], r9',
   'p_imul': 'mov [rsi+rax], r9; imul rax, rax, 3',
   'p_inc': 'mov [rsi+rax], r9b; inc rax; mov [rsi+rax], r9b; dec rdx; mov [rsi+rdx], r9b',
   'p_swap': 'mov [rsi+rax], r9; mov [rax+rsi+8], r9; add rax, 16',
   'p_push': 'push rax; push rbx; mov [rsp+8], rcx; add rsp, 16',
   'p_push_mem': 'push qword ptr [rdi]; pop rax; mov [rsp-8], rbx',
   'p_abs': 'mov dword ptr [0x1000], 5; mov dword ptr [0x103c], 5; mov dword ptr [0x1040], 5',
   'p_rip': 'mov [rip+0x100], eax; mov [rip+0x100], eax; mov [rip+0x200], eax',
   'p_rmw': 'add dword ptr [rsi+rax*4], 1; add dword ptr [rdi+rax*4], 1; add rax, 1',
   'p_big_step': 'mov [rsi+rax*8], r9; add rax, 0x7fffffff',
   'p_big_disp': 'mov [rsi+0x7fffffff], r9; mov [rsi-0x7fffff80], r9; add rsi, 0x7fffffff',
   'p_32bit': 'mov [rsi+rax], r9d; add eax, 4',
   'p_movs': 'movsb; movsb; stosd',
   'p_setcc': 'setc [rsi]; setz [rsi+rax]; inc rsi; inc rax',
   'p_far_then_near': 'mov [rsi], r9; mov [rsi+128], r9; mov [rsi+8], r9; mov [rsi+136], r9; add rsi, 16',
})
PAIRS = blocks(d)
P = lambda b: {'storePairFoldedOffsets': b}
CASES += [('pairs', 'ADL-P', {}, P(False), b, [{}]) for b in ('p_x8_1_3', 'p_base_32', 'p_copy', 'p_x1_8_1')]
BOUNDARY += [('pairs', 'ADL-P', p, b, {}) for p in ({}, P(False), dict(P(True), renameImmediateFolding=False)) for b in PAIRS]
BOUNDARY += [('pairs', 'ICX', P(True), b, {}) for b in PAIRS] + [('pairs-options', 'ADL-P', {}, b, o) for b in PAIRS for o in ({'initPolicy': 'same'}, {'initPolicy': 'stack'}, M1000)]

# ---------------------------------------------------------------------------------------------------------------------------
# preDecodeBlockSize 32, preDecodeWidth, IQWidth, and DSBSets in ADL-P: loops that do not fit in the uop cache

NOPS = {n: '.byte ' + b for n, b in {
   1: '0x90', 2: '0x66, 0x90', 3: '0x0f, 0x1f, 0x00', 4: '0x0f, 0x1f, 0x40, 0x00', 5: '0x0f, 0x1f, 0x44, 0x00, 0x00', 6: '0x66, 0x0f, 0x1f, 0x44, 0x00, 0x00',
   7: '0x0f, 0x1f, 0x80, 0, 0, 0, 0', 8: '0x0f, 0x1f, 0x84, 0, 0, 0, 0, 0', 9: '0x66, 0x0f, 0x1f, 0x84, 0, 0, 0, 0, 0'}.items()}
ANY = ['add rax, rbx', 'add rax, 0x12345', 'mov ax, 0x1234', 'add cx, 0x777', 'cmp dx, 0x1234', 'mov rdx, [rsi+0x1000]', 'mov [rdi+rcx*8], rbx', 'vpaddd ymm0, ymm1, ymm2', 'imul rbx, rdx, 0x1111',
       'movabs r8, 0x123456789abcdef', 'lea r9, [r10+r11*4+5]', 'inc r12', 'je l', 'test rax, rax', 'xadd rax, rbx', 'bsf r13, r14', 'vpermilps ymm3, ymm4, ymm5', 'add dword ptr [rsi+4], 7'] + list(NOPS.values())
d = {'x_nop%d' % n: times(130 // n + 1, NOPS[n]) for n in NOPS}
d.update({
   'x_lcp': times(8, 'mov ax, 0x1234', 'add rbx, 1'),
   'x_lcp_fused': times(6, 'cmp ax, 0x1234', 'je l'),
   'x_branches': times(12, 'je l', NOPS[3]),
   'x_fused': times(9, 'cmp rax, 5', 'je l', 'test rcx, rcx', 'jne l', NOPS[2]),
   'x_dense': times(90, NOPS[1]),
   'x_microcode': times(3, 'cpuid', 'add rax, 1', NOPS[5], 'rdtsc'),
   'x_small': times(3, NOPS[7]),
   'x_line': times(7, NOPS[9]),
})
for k in range(24):
   d['x_random_%d' % k] = '; '.join(R.choice(ANY) for _ in range(R.randint(20, 90)))
FETCH = blocks(d)
UNROLLED = blocks({'n_%s' % b[2:]: '; '.join(CODE[b][:-2]) for b in FETCH}, [])   # without the loop branch: always decoded
BIG = blocks({'big_nop3': times(4096, NOPS[3]), 'big_nop8': times(1500, NOPS[8]), 'big_mix': times(420, 'add rax, rbx', 'mov rdx, [rsi+0x1000]', NOPS[3], 'vpaddd ymm0, ymm1, ymm2', 'add ax, 0x1234')})
# (without the loop buffer, which would take the small loops)
D = lambda sets, retain, bs=32, width=8, iq=70, lsd=False: {'LSDEnabled': lsd, 'DSBSets': sets, 'DSBSetRetain': retain, 'preDecodeBlockSize': bs, 'preDecodeWidth': width, 'IQWidth': iq}
NONE = D(1, 0)   # (one set: a block of more than 6 entries is decoded)
CASES += [('fetch', 'ADL-P', {}, D(None, 0, lsd=True), 'big_nop3', [{}]), ('fetch', 'ADL-P', {}, D(64, 1, 16, 5, 25, True), 'big_nop3', [{}]),
          ('fetch', 'ADL-P', {}, D(None, 0, lsd=True), 'big_mix', [M1000]),
          ('fetch', 'ADL-P', NONE, D(1, 0, 16), 'x_nop4', [{}, {'alignmentOffset': 13}]), ('fetch', 'ADL-P', NONE, D(1, 0, 32, 5), 'x_nop4', [{}]),
          ('fetch', 'ADL-P', {}, {'preDecodeBlockSize': 16}, 'n_nop4', [{}]), ('fetch', 'SKL', {'preDecodeBlockSize': 32}, {}, 'n_nop3', [{}])]
BOUNDARY += [('fetch', 'ADL-P', NONE, b, {'alignmentOffset': o}) for b in FETCH for o in (0, R.randrange(1, 32), R.randrange(32, 64))]
BOUNDARY += [('fetch', 'ADL-P', {}, b, {'alignmentOffset': o}) for b in UNROLLED for o in (0, R.randrange(1, 64))]
BOUNDARY += [('fetch-offsets', 'ADL-P', NONE, b, {'alignmentOffset': o}) for b in ('x_line', 'x_branches', 'x_lcp') for o in range(1, 64, 4)]
BOUNDARY += [('fetch', 'ADL-P', p, b, {'alignmentOffset': R.randrange(64)}) for p in (D(2, 1), D(1, 4, 32, 6, 35), D(1, 1, 32, 5, 25), D(3, 0, 16, 8, 70)) for b in FETCH]
BOUNDARY += [('fetch', c, {'preDecodeBlockSize': 32, 'preDecodeWidth': w}, b, {'alignmentOffset': R.randrange(64)}) for c, w in (('SKL', 5), ('HSW', 6), ('ICX', 8), ('ICL', 5), ('ADL-E', 8))
             for b in UNROLLED[::2] + FETCH[1::4]]
BOUNDARY += [('fetch-big', 'ADL-P', {}, b, {'alignmentOffset': 32}) for b in BIG]

# ---------------------------------------------------------------------------------------------------------------------------
# all rules together: random blocks for the configuration as it is

POOL = sorted({l for ls in CODE.values() if len(ls) < 100 for l in ls if not re.search(r'\bl$|\.byte|cpuid|rdtsc|lfence|kmov', l)})
RANDOM = blocks({'r_%d' % k: '; '.join(R.choice(POOL) for _ in range(R.choice([3, 5, 8, 13, 21, 40]))) for k in range(220)})
BOUNDARY += [('random', 'ADL-P', {}, b, R.choice([{}, {}, M1000, {'alignmentOffset': R.randrange(64)}, {'initPolicy': 'same'}, {'noMacroFusion': True}])) for b in RANDOM]
BOUNDARY += [('random', 'ADL-E', {}, b, {}) for b in RANDOM[::4]]

JSON_EVERY = 41      # the -json output for every 41st boundary case whose block is at most 80 bytes
JSON_BYTES = 80


def write(path, lines):
   with gzip.GzipFile(path, 'wb', mtime=0) as g:
      for l in lines:
         g.write((l + '\n').encode())


if __name__ == '__main__':
   uicaDir, outDir = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
   code = {name: assemble(lines) for name, lines in CODE.items()}
   tasks, against, seen = [], [], set()
   for v, b, p, a, f, opts in CASES:
      for o in opts:
         tasks.append((uicaDir, (v, b, p, f, code[f], o), len(code[f]) <= 400 and not o and v not in seen))
         against.append(a)
         seen.add(v)
   n = len(tasks)
   small = 0
   for v, b, p, name, o in BOUNDARY:
      isSmall = len(code[name]) <= 2 * JSON_BYTES
      tasks.append((uicaDir, (v, b, p, name, code[name], o), isSmall and small % JSON_EVERY == 0))
      small += isSmall
   with Pool(int(os.environ.get('JOBS', '5')), maxtasksperchild=1) as pool:
      lines = pool.map(run, tasks, chunksize=1)
   # 'against' goes behind the variant
   first = [json.dumps({**{'variant': None, 'against': a}, **json.loads(l)}) for a, l in zip(against, lines[:n])]
   write(os.path.join(outDir, 'model_r17_adlp.jsonl.gz'), first)
   write(os.path.join(outDir, 'model_r17_adlp_boundary.jsonl.gz'), lines[n:])
   print(n, 'cases,', len(lines) - n, 'boundary cases,', sum('"error": ' in l for l in lines), 'errors')
