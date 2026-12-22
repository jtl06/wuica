#!/usr/bin/env python3
"""Cases for crates/wuica/tests/model_r17_rest.rs: the later ZEN3 changes of model round 17 (uops that only occupy ports) and the ICX
changes (loops from the uop cache, ADC and SBB to memory, `gprReadPorts`, `zeroLatencyDestNotRead`), and `gprReadPorts` with ADL-P's `vecMemBudget`, each case in a new process.

Usage: gen_model_r17_rest_cases.py UICA_DIR OUT_DIR
Writes OUT_DIR/model_r17_rest.jsonl.gz (CASES: each must give another result than with the parameters `against`, or without that
value of `extraUops` in the table) and
OUT_DIR/model_r17_rest_boundary.jsonl.gz (BOUNDARY). The files are apart from those of gen_model_r17_cases.py because they only depend on the
data of ZEN3 and ICX and on parameters that no configuration sets."""
import json, os, random, signal, sys
from multiprocessing import Pool

TOOLS = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, TOOLS)
from gen_model_r15_cases import assemble, py
from gen_model_r17_cases import NOP, write

LOOP = 'dec r15; jne l'
CODE = {}      # block -> lines
CASES = []     # (variant, base configuration, parameters, parameters that give another result, block, options)
BOUNDARY = []  # (variant, base configuration, parameters, block, options)
R = random.Random(172)


def blocks(d, end=LOOP):
   for name, body in d.items():
      assert name not in CODE, name
      CODE[name] = [l.strip() for l in (body + ('; ' + end if end else '')).split(';')]


def interleave(a, b):
   """spreads the instructions b evenly between the instructions a"""
   r, k = [], 0
   for i, x in enumerate(a):
      r.append(x)
      n = (i + 1) * len(b) // len(a)
      r += b[k:n]
      k = n
   return '; '.join(r) if a else '; '.join(b)


DEST = ['rbx', 'rbp', 'r12', 'r13']
ALU = lambda k: ['lea %s, [r14+%d]' % (DEST[i % 4], i + 1) for i in range(k)]
SHIFT = lambda k: ['shlx %s, r14, r15' % DEST[i % 4] for i in range(k)]
CMOV = lambda k: ['cmovc %s, r14' % DEST[i % 4] for i in range(k)]
OPTIONS = [{'alignmentOffset': 7}, {'simpleFrontEnd': True}, {'noMicroFusion': True}, {'noMacroFusion': True}, {'initPolicy': 'same'}, {'minCycles': 1000}]


def z(prefix, options=()):
   return [(prefix[:-1], 'ZEN3', {}, b, o) for b in CODE if b.startswith(prefix) for o in ({}, *options)]


# ---------------------------------------------------------------------------------------------------------------------------
# ZEN3, extraUops 'mul' and 'move': widening multiplies use five ALU slots; the moves from vector registers next to them lose their own

MUL = {'mul': 'mov rax, r14; mul r11', 'mulx': 'mulx r9, r10, r14', 'imul1': 'mov rax, r14; imul r11', 'mul32': 'mov eax, r14d; mul r11d'}
blocks({'m_%s_%d_%s%d' % (m, n, f, k): interleave([MUL[m]] * n, fill(k)) for m, n, f, fill, k in
        [('mul', n, 'alu', ALU, k) for n in (1, 2, 3, 4) for k in (0, 1, 3, 5, 8, 11, 14)] +
        [('mulx', n, 'alu', ALU, k) for n in (1, 2, 3) for k in (0, 4, 9)] + [('mul', n, 'shift', SHIFT, k) for n in (1, 2) for k in (2, 5, 8)] +
        [('mulx', n, 'cmov', CMOV, k) for n in (1, 2) for k in (3, 8)] + [('imul1', 1, 'alu', ALU, 6), ('mul32', 2, 'alu', ALU, 7)]})
blocks({
   'm_chain_low': 'mul r11; add rax, 1; lea rbx, [r14+1]; lea rbp, [r14+2]',
   'm_chain_high': 'mov rax, rdx; mul r11; lea rbx, [r14+1]; lea rbp, [r14+2]',
   'm_both': 'mov rax, r8; mul r11; xor rax, rdx; mov r8, rax; ' + '; '.join(ALU(5)),
   'm_same': 'mul rax; imul rax',
   'm_mulx_same': 'mulx rax, rax, rax; mulx rdx, rdx, rdx',
   'm_mem': 'mov rax, r14; mul qword ptr [rsi]; mulx r9, r10, [rsi+8]; imul dword ptr [rsi+16]; ' + '; '.join(ALU(4)),
   'm_index': 'mov rax, r14; mul qword ptr [rsi+rcx*8]; ' + '; '.join(ALU(4)),
   'm_index2': 'mulx r9, r10, [rsi+rcx*8+8]; mul dword ptr [rsi+rcx]; imul qword ptr [rcx*4+0x100]',
   'm_index_stored': 'mov [rsi+rcx*8], r8; mulx r8, r10, [rsi+rcx*8]',
   'm_mem_chain': 'mov rsi, [rsi]; mulx r9, r10, [rsi]; mov [rsi+8], r9; mov rsi, r10',
   'm_rip': 'mul qword ptr [rip+0x100]; mulx ebx, ecx, [rip+0x200]',
   'm_narrow': 'mul r11w; mul r11b; imul r11w; imul r11b; mul ah; mul word ptr [rsi]; mul byte ptr [rsi]',
   'm_div': 'mov rax, r14; mul r11; div r11; lea rbx, [r14+1]',
   'm_flags': 'mov rax, r14; mul r11; seto bl; adc r9, r10; mulx r9, r10, r9; jc 1f; 1: ' + '; '.join(ALU(3)),
   'm_stack': 'push rax; mul r11; pop rdx; mul qword ptr [rsp-8]',
   'm_push': 'mov rax, r14; mul r11; push rdx; push rax; add rsp, 16',
   'm_adcx': 'mulx r9, r8, r10; adcx r8, rbx; adox r9, rbp; mulx r10, r11, r10; adcx r10, r8; adox r11, r9',
   'm_many': '; '.join(['mulx r%d, r%d, r14' % (8 + i % 4, 9 + i % 5) for i in range(24)]),
   'v_only': 'movq rax, xmm1; movd ebx, xmm2; ' + '; '.join(ALU(5)),
   'v_1_1': 'movq rax, xmm1; mul r11; ' + '; '.join(ALU(6)),
   'v_1_2': 'movq rax, xmm1; mul r11; mulx r9, r10, r14; ' + '; '.join(ALU(6)),
   'v_2_1': 'movq rax, xmm1; mul r11; movq rbx, xmm2; ' + '; '.join(ALU(6)),
   'v_3_1': 'movq rbx, xmm1; vmovq r9, xmm2; mulx r9, r10, r14; movd ebp, xmm2; ' + '; '.join(ALU(4)),
   'v_3_2': 'movd ebx, mm1; pextrq r9, xmm2, 1; mulx r9, r10, r14; cvttsd2si ebp, xmm2; mulx r12, r13, r14; ' + '; '.join(ALU(4)),
   'v_4_4': 'movq rdx, xmm1; ' * 4 + 'mulx r9, r10, r14; ' * 4 + '; '.join(ALU(3)),
   'v_4_3': 'movq rdx, xmm1; mulx r9, r10, r14; ' * 3 + 'movq rdx, xmm1; ' + '; '.join(ALU(3)),
   'v_mask': 'movmskps ebx, xmm1; pmovmskb r9d, xmm2; vmovmskpd ebp, ymm3; movq r8, xmm1; mulx r9, r10, r14; ' + '; '.join(ALU(3)),
   'v_store': 'pextrq [rsi], xmm1, 1; movq [rsi+8], xmm1; vpextrw ebx, xmm1, 3; mulx r9, r10, r14',
   'v_convert': 'cvtsd2si rbx, xmm1; cvtss2si ebp, [rsi]; vcvttss2si r9, xmm2; mulx r9, r10, r14; mulx r9, r10, r14',
   'v_flags': 'ptest xmm1, xmm2; comisd xmm1, xmm3; movq rbx, xmm1; mulx r9, r10, r14; jc 1f; 1: nop',
   'v_to_vector': 'movq xmm1, rbx; movd rbx, xmm1; pinsrq xmm2, rbx, 1; mul rbx',
   'v_imul': 'movq rax, xmm1; imul rax, r14; ' + '; '.join(ALU(5)),
   'v_narrow_mul': 'movq rax, xmm1; mul r11w; ' + '; '.join(ALU(5)),
   'v_mul_imul': 'movq rax, xmm1; mul r11; imul r9, r10; pdep r8, r9, r14; movq rbx, xmm2; ' + '; '.join(ALU(9)),
   'v_mul_imul_few': 'movq rax, xmm1; mul r11; imul r9, r10; pdep r8, r9, r14; movq rbx, xmm2',
})
BOUNDARY += z('m_', [{'minCycles': 1000}]) + z('v_', OPTIONS)
BOUNDARY += [('m-options', 'ZEN3', {}, b, o) for b in CODE if b.startswith('m_') and b[-1].isalpha() for o in OPTIONS[:5]]

# ---------------------------------------------------------------------------------------------------------------------------
# ZEN3, extraUops 'imul': the second slot is lost if the integer ALUs and branch units have more than four times the uops of ALU1

IMUL = {'imul': 'imul r8, r14', 'pdep': 'pdep r8, r14, r11', 'pext': 'pext r8, r14, r11', 'crc32': 'crc32 r8, r14', 'imul_i': 'imul r8, r14, 77'}
# (3 n + k + 1 slots: the edges are at k = 3 n - 2, 3 n - 1, 3 n)
blocks({'i_%s_%d_%d' % (m, n, k): interleave([IMUL[m]] * n, ALU(k)) for m, n, k in
        [('imul', n, k) for n in (1, 2, 3, 4) for k in range(3 * n - 3, 3 * n + 3)] + [(m, 2, k) for m in ('pdep', 'pext', 'crc32', 'imul_i') for k in (4, 5, 6)]})
blocks({'i_kind_%s_%d' % (name, k): interleave(['imul r8, r14'] * 2, [x] * k) for name, x in {
   'shift': 'shlx rbx, r14, r11', 'load': 'mov rbx, [rsi]', 'loadop': 'add rbx, [rsi]', 'rmw': 'add [rsi], rbx', 'store': 'mov [rsi], rbx', 'elim': 'mov rbx, r14',
   'elim32': 'mov ebx, r14d', 'samereg': 'mov ebx, ebx', 'movzx': 'movzx ebx, r14b', 'zero': 'xor ebx, ebx', 'nop': 'nop', 'fused': 'cmp rbx, r14; je 1f; 1:',
   'jcc': 'jc 1f; 1:', 'jmp': 'jmp 1f; 1:', 'cmov': 'cmovc rbx, r14', 'cmov2': 'cmova rbx, r14', 'vec': 'paddd xmm1, xmm2', 'movq': 'movq rbx, xmm1', 'narrow': 'movsx ebx, byte ptr [rsi]',
   'bsf': 'bsf rbx, r14', 'mul': 'mulx r9, r10, r14', 'mul8': 'mul bl', 'push': 'push rbx; pop rbx', 'lahf': 'lahf', 'xchg': 'xchg rbx, rbp'}.items() for k in (1, 3, 5, 6, 7)})
blocks({
   'i_chain': 'imul rax, r14; ' + '; '.join(ALU(4)),
   'i_chain2': 'imul rax, r14; add rax, 1; imul rax, r14; ' + '; '.join(ALU(7)),
   'i_same': 'imul rax, rax; pdep rbx, rbx, rbx; ' + '; '.join(ALU(6)),
   'i_mem': 'imul rax, [rsi]; imul ebx, [rsi+8], 5; imul cx, [rsi+16], 0x1234; pext r9, r10, [rsi]; crc32 r8, qword ptr [rsi]; ' + '; '.join(ALU(12)),
   'i_mem_few': 'imul rax, [rsi]; imul ebx, [rsi+8], 5; imul cx, [rsi+16], 0x1234; pext r9, r10, [rsi]; crc32 r8, qword ptr [rsi]; ' + '; '.join(ALU(3)),
   'i_index': 'imul rax, [rsi+rcx*8]; pdep r9, r10, [rsi+rcx*8]; crc32 r8d, byte ptr [rsi+rcx]; ' + '; '.join(ALU(8)),
   'i_16': 'imul ax, r14w; imul bx, r14w, 5; imul bp, r14w, 0x1234; ' + '; '.join(ALU(5)),
   'i_16_many': 'imul ax, r14w; imul bx, r14w, 5; imul bp, r14w, 0x1234; ' + '; '.join(ALU(8)),
   'i_one_operand': 'imul r11w; imul r11b; imul ah; imul byte ptr [rsi]; imul word ptr [rsi]; ' + '; '.join(ALU(4)),
   'i_one_operand_many': 'imul r11w; imul r11b; imul ah; imul byte ptr [rsi]; imul word ptr [rsi]; ' + '; '.join(ALU(15)),
   'i_crc': 'crc32 eax, bl; crc32 ebx, ch; crc32 ecx, r14w; crc32 r9d, r14d; crc32 r10, r14b; ' + '; '.join(ALU(14)),
   'i_crc_few': 'crc32 eax, bl; crc32 ebx, ch; crc32 ecx, r14w; crc32 r9d, r14d; crc32 r10, r14b; ' + '; '.join(ALU(13)),
   'i_crc_chain': 'crc32 rax, qword ptr [rsi]; add rsi, 8; ' + '; '.join(ALU(2)),
   'i_flags': 'imul rax, r14; cmovo rbx, r14; seto bpl; adc r9, r10; sbb r9, r8; ' + '; '.join(ALU(2)),
   'i_scratch': 'imul rax, r14, 5; imul rbx, r14, 9; bsr r9, r14; tzcnt r10, r14; popcnt r8, r14; ' + '; '.join(ALU(4)),
})
blocks({'i_alone': 'imul rax, r14', 'i_no_branch': 'imul rax, r14; ' + '; '.join(ALU(4)), 'i_no_branch3': 'imul rax, r14; ' + '; '.join(ALU(3)),
        'm_alone': 'mul r14', 'v_alone': 'movq rax, xmm1; mulx r9, r10, r14'}, end='')
BOUNDARY += z('i_') + [('alone', 'ZEN3', {}, b, o) for b in ('m_alone', 'v_alone') for o in ({}, *OPTIONS)] + [('i-options', 'ZEN3', {}, b, o) for b in CODE if b.startswith('i_') and (b[-1].isalpha() or b.endswith('_5')) for o in OPTIONS]
# without macro-fusion the branch counts by itself (offset: DEC at the end of a line does not fuse)
BOUNDARY += [('i-unfused', 'ZEN3', p, 'i_imul_%d_%d' % (n, k), o) for n in (1, 2, 3) for k in range(3 * n - 3, 3 * n + 2)
             for p, o in (({}, {'noMacroFusion': True}), ({'branchPorts': 'ad'}, {}), ({'fusedALUBranchPorts': None}, {}), ({'takenBranchPort': 'q'}, {}))]
BOUNDARY += [('extra-parameters', 'ZEN3', p, b, {}) for b in ('v_mul_imul', 'v_3_2', 'i_mem', 'm_mem', 'm_push', 'i_kind_store_5', 'i_kind_fused_3')
             for p in ({'storeLineRestrictedPorts': 't', 'storeCommitRule': None}, {'loadLineSlots': None}, {'loadLineSlots': 1}, {'narrowStorePenalty': 3, 'splitLoadCycles': 2},
                       {'schedulerQueues': []}, {'memoryRenaming': None}, {'renameImmediateFolding': True}, {'opCacheSets': 1, 'opCacheWays': 2})]

# (against the table without these extra uops: 'extraUops' in `against` is not a parameter)
CASES += [('extra-uops', 'ZEN3', {}, {'extraUops': x}, b, {}) for x, l in {
   'mul': ('m_adcx', 'm_index2', 'm_mulx_same', 'm_rip', 'v_1_1', 'v_1_2', 'v_4_3'), 'move': ('v_1_1', 'v_2_1', 'v_3_2', 'v_4_4', 'v_mask', 'v_mul_imul'),
   'imul': ('i_imul_i_2_5', 'i_pdep_2_4', 'i_pext_2_5', 'i_mem', 'i_crc', 'i_index', 'i_16')}.items() for b in l]

# ---------------------------------------------------------------------------------------------------------------------------
# ZEN3's tables: TZCNT on any ALU; loads that extend the sign or write a narrow register take an ALU slot

LOADS = {'sx8_16': 'movsx bx, byte ptr [rsi]', 'sx8_32': 'movsx ebx, byte ptr [rsi]', 'sx8_64': 'movsx rbx, byte ptr [rsi]', 'sx16_32': 'movsx ebx, word ptr [rsi]',
         'sx16_64': 'movsx rbx, word ptr [rsi]', 'sxd': 'movsxd rbx, dword ptr [rsi]', 'mov8': 'mov bl, [rsi]', 'mov8h': 'mov bh, [rsi]', 'mov8r': 'mov r9b, [rsi]', 'mov16': 'mov bx, [rsi]',
         'zx8_16': 'movzx bx, byte ptr [rsi]', 'zx8_32': 'movzx ebx, byte ptr [rsi]', 'zx16_64': 'movzx rbx, word ptr [rsi]', 'mov32': 'mov ebx, [rsi]',
         'index': 'movsx rbx, byte ptr [rsi+rcx]', 'rip': 'mov bl, [rip+0x100]', 'abs': 'movsx ebx, word ptr [0x1000]', 'movbe': 'movbe bx, [rsi]', 'pop16': 'pop bx; push bx'}
blocks({'n_%s_%d_%d' % (l, n, k): interleave([LOADS[l]] * n, ALU(k)) for l in LOADS for n, k in ((1, 3), (3, 0), (4, 2), (4, 7))})
blocks({
   'n_chain': 'movsx rsi, word ptr [rsi]; ' + '; '.join(ALU(3)), 'n_chain8': 'mov al, [rsi+rax]; ' + '; '.join(ALU(3)), 'n_stored': 'mov [rsi], eax; movsx eax, byte ptr [rsi]; mov bl, [rsi]; movsx rcx, dword ptr [rsi]',
   'n_text': 'movzx eax, byte ptr [rsi]; movsx ecx, byte ptr [rsi+1]; add eax, ecx; mov [rdi], al; inc rsi; inc rdi',
   'n_tz_shift': interleave(['tzcnt r8, r14'] * 4, SHIFT(14)), 'n_tz_shift2': interleave(['tzcnt r8, r14'] * 2, SHIFT(8)), 'n_tz_alu': interleave(['tzcnt r8, r14'] * 4, ALU(8)),
   'n_tz_32': 'tzcnt eax, r14d; tzcnt ecx, [rsi]; tzcnt rdx, [rsi+rcx*8]; ' + '; '.join(SHIFT(5)), 'n_tz_16': 'tzcnt ax, r14w; tzcnt cx, [rsi]; ' + '; '.join(SHIFT(5)),
   'n_tz_chain': 'tzcnt rax, rax; tzcnt rax, rax; blsr rax, rax', 'n_tz_loop': 'tzcnt rax, rbx; blsr rbx, rbx; mov rcx, [rsi+rax*8]; mov [rdi], ecx; add rdi, 4',
})
# (2 or 4 TZCNT with shifts on two ports, or with other instructions on any ALU, at both sides of the limits)
blocks({'n_tz_%s_%s%d_%d' % (t, f, n, k): interleave([i] * n, fill(k)) for t, i, f, fill, ks in (
   ('r64', 'tzcnt r8, r14', 'shift', SHIFT, (3, 6, 10)), ('r64', 'tzcnt r8, r14', 'alu', ALU, (3, 5, 11)), ('r32', 'tzcnt r8d, r14d', 'shift', SHIFT, (5, 7)),
   ('r16', 'tzcnt r8w, r14w', 'shift', SHIFT, (5, 7)), ('m64', 'tzcnt r8, [rsi]', 'shift', SHIFT, (5, 7)), ('m32', 'tzcnt r8d, [rsi+4]', 'alu', ALU, (3, 7)),
   ('index', 'tzcnt r8, [rsi+rcx*8]', 'shift', SHIFT, (5, 7)), ('m16', 'tzcnt r8w, [rsi]', 'cmov', CMOV, (3, 5)), ('rip', 'tzcnt r8, [rip+0x100]', 'alu', ALU, (5,))) for n in (2, 4) for k in ks})
BOUNDARY += z('n_') + [('n-options', 'ZEN3', {}, b, o) for b in CODE if b.startswith('n_') and (b[-1].isalpha() or b.endswith('_7')) for o in R.sample(OPTIONS, 2)]

# ---------------------------------------------------------------------------------------------------------------------------
# ICX, LSDUnrolling: loops that are delivered from the uop cache or the loop buffer

OLD_UNROLLING = {'LSDUnrolling': {**{str(n): 6 for n in range(1, 7)}, '7': 4, '8': 4, **{str(n): 3 for n in range(9, 13)}, **{str(n): 2 for n in range(13, 31)}}}
blocks({'l_nop3_%d' % n: '; '.join([NOP[3]] * n) for n in range(1, 76)})
blocks({'l_nop1_%d' % n: '; '.join([NOP[1]] * n) for n in (4, 5, 7, 10, 11, 14, 15, 16, 30, 47, 69, 70, 71)})
blocks({'l_nop7_%d' % n: '; '.join([NOP[7]] * n) for n in (5, 7, 10, 11, 15, 23, 40, 69, 70)})
MIX = ['mov r8, [rsi+rcx]', 'mov [rdi], r9', 'add rax, 1', 'nop', 'vpaddd ymm1, ymm2, ymm3', 'lea rbx, [rsi+rcx*2]', 'imul r9, r14', 'add r10, [rsi]', 'mov r11, r12', 'test rax, rbx; je 1f; 1:']
blocks({'l_mix_%d' % n: '; '.join(MIX[i % 10] for i in range(n)) for n in (3, 4, 5, 6, 7, 8, 9, 10, 12, 14, 15, 18, 22, 30, 38, 45, 55)})
BOUNDARY += [('unrolling', 'ICX', {}, b, {}) for b in CODE if b.startswith('l_')]
BOUNDARY += [('unrolling-options', 'ICX', {}, b, o) for b in CODE if b.startswith('l_') and not b.startswith('l_nop3') for o in ({'alignmentOffset': R.randrange(1, 64)}, {'minCycles': 1000})]
BOUNDARY += [('unrolling-old', c, OLD_UNROLLING, b, {}) for c in ('ICX', 'ICL') for b in R.sample([b for b in CODE if b.startswith('l_')], 12)]
CASES += [('unrolling', 'ICX', {}, OLD_UNROLLING, 'l_nop3_%d' % n, {}) for n in (5, 7, 10, 11, 15, 17, 30, 31, 50, 68)] + [
          ('unrolling', 'ICX', {}, OLD_UNROLLING, 'l_mix_%d' % n, {}) for n in (15, 22)]

# ---------------------------------------------------------------------------------------------------------------------------
# ICX's table: ADC and SBB to memory, 6 cycles from the carry flag

W = {8: ('byte', 'al'), 16: ('word', 'ax'), 32: ('dword', 'eax'), 64: ('qword', 'rax')}
SRC = lambda w: {'r': W[w][1], '0': '0', 'i8': '5', 'i': '0x1234' if w == 16 else '0x12345'}
blocks({'c_%s%d_%s_%d' % (op, w, s, n): '; '.join('%s %s ptr [rsi+%d], %s' % (op, W[w][0], w // 8 * i, SRC(w)[s]) for i in range(n)) + '; lea rsi, [rsi+64]'
        for op in ('adc', 'sbb') for w in W for s in ('r', '0', 'i8', 'i') if not (w == 8 and s == 'i') for n in (1, 3)})
blocks({
   'c_same': 'adc [rsi], rax', 'c_same_sbb': 'sbb [rsi], rax', 'c_same_imm': 'adc dword ptr [rsi], 5; sbb byte ptr [rsi+8], 5', 'c_high8': 'adc [rsi], ah; sbb [rsi+1], bh',
   'c_lock': 'lock adc [rsi], rax; lock sbb dword ptr [rsi+8], 5', 'c_reg': 'adc rax, [rsi]; sbb rbx, [rsi+8]; adc [rsi+16], rcx', 'c_index': 'adc [rsi+rcx*8], rax; sbb [rsi+rcx*8+8], ebx',
   'c_flag': 'bt ebx, 0; adc dword ptr [rsi], ebx; setc bl; movzx ebx, bl', 'c_bignum': 'mov rax, [rdi]; adc [rsi], rax; mov rax, [rdi+8]; adc [rsi+8], rax; mov rax, [rdi+16]; sbb [rsi+16], rax; lea rsi, [rsi+24]',
})
BOUNDARY += [('carry', c, {}, b, {}) for b in CODE if b.startswith('c_') for c in ('ICX',) + (('RKL',) if b[-1].isalpha() else ())]

# ---------------------------------------------------------------------------------------------------------------------------
# gprReadPorts (off in every configuration): at most this many general-purpose registers are read in a cycle

READS = lambda n: {'gprReadPorts': n}
ld = lambda n, i='+r12': '; '.join('mov r%d, [rsi%s+%d]' % (8 + k % 2, i, 8 * k) for k in range(n))
st = lambda n, i='+r12': '; '.join('mov [rdi%s+%d], r%d' % (i, 8 * k, 8 + k % 2) for k in range(n))
blocks({
   'r_copy22': ld(2) + '; ' + st(2), 'r_copy22_base': ld(2, '') + '; ' + st(2, ''), 'r_copy33': ld(3) + '; ' + st(3), 'r_copy44': ld(4) + '; ' + st(4), 'r_copy31': ld(3) + '; ' + st(1),
   'r_copy22_zero': 'xor r12d, r12d; ' + ld(2) + '; ' + st(2), 'r_copy22_move': ld(2) + '; ' + st(2) + '; add r12, 16', 'r_store_zero': 'xor r8d, r8d; xor r9d, r9d; ' + st(4),
   'r_store_const': '; '.join('mov dword ptr [rdi+r12+%d], 5' % (4 * k) for k in range(4)), 'r_same': '; '.join('mov [rdi+rdi+%d], rdi' % (8 * k) for k in range(4)) + '; lea rax, [rsi+rsi]',
   'r_adds': '; '.join('add %s, r14' % r for r in ('rax', 'rbx', 'rcx', 'rdx', 'r8', 'r9', 'r10', 'r11')), 'r_adds2': '; '.join('add rax, r14; add rbx, rax; add rcx, rbx'.split('; ') * 3),
   'r_adc': 'adc rax, rbx; adc rcx, rdx; sbb r8, r9; cmovc r10, r11; adcx r12, r13; ' + st(1), 'r_lea3': '; '.join('lea %s, [rsi+rdi+5]' % r for r in ('rax', 'rbx', 'rcx', 'rdx', 'r8')) + '; ' + st(2),
   'r_alu_store': 'cmp rax, rbx; cmp rcx, rdx; cmp r8, r9; ' + st(2), 'r_alu_load': 'add r8, r10; add r9, r11; and rax, rbx; ' + ld(4),
   'r_elim': 'mov r12, rcx; mov r13, r12; ' + 'mov rax, [r12+r13]; mov [rcx+r12], r13; mov [rcx+r13+8], r12; add rbx, rcx', 'r_elim32': 'mov ecx, r14d; mov edx, ecx; add rcx, rdx; mov [rcx+rdx], rcx; mov [rdx+rcx+8], rdx',
   'r_div': 'div r14; idiv rbx; ' + st(2) + '; ' + ld(2), 'r_div_ready': 'xor edx, edx; mov rax, r14; div rbx; mov r10, rax; add r8, r9; adc rcx, r11; ' + ld(2) + '; ' + st(1),
   'r_mul': 'imul rax, r14; mulx r9, r10, rbx; imul rcx, r11; ' + st(2) + '; ' + ld(1), 'r_shld': 'shld rax, rbx, cl; shrd r8, r9, 5; shlx r10, r11, r12; ' + st(2), 'r_rmw': 'add [rsi+r12], rax; add [rsi+r12+8], rbx; inc dword ptr [rdi+r12]; xor [rdi+r12+8], cl',
   'r_cmpxchg': 'cmpxchg [rsi+r12], rbx; xadd [rdi+r12], rcx; ' + ld(1), 'r_bigcmp': 'cmpxchg16b [rsi+r12]; add r8, r9; ' + st(1), 'r_stack': 'push rax; push rbx; mov rcx, [rsp+r12]; pop rbx; pop rax; lea rdx, [rsp+r12]; mov [rsp+r12+64], rcx',
   'r_call': 'push r12; mov [rsp+r12-64], rsp; pop r13; mov rsp, rbp; add rbx, rsp', 'r_vec': 'vmovups ymm1, [rsi+r12]; vmovups [rdi+r12], ymm1; vmovups ymm2, [rsi+r12+32]; vmovups [rdi+r12+32], ymm2; vmovq xmm3, rax; vpaddd ymm4, ymm4, [rsi+r12]',
   'r_gather': 'vpcmpeqd ymm3, ymm3, ymm3; vpgatherdd ymm1, [rsi+ymm2*4], ymm3; ' + ld(2) + '; ' + st(1), 'r_forward': 'mov [rsi+r12], r8; mov r9, [rsi+r12]; mov [rsi+r12+8], r9; mov eax, [rsi+r12+9]; add r8, r9',
   'r_forward_fail': 'mov [rsi+r12], r8b; mov r9, [rsi+r12]; mov [rdi+r12], r9b; mov r8, [rdi+r12]; mov [rdi+r12+64], r10; mov [rdi+r12+72], r11', 'r_byte': 'movzx eax, byte ptr [rsi+r12]; mov [rdi+r12], al; movzx ecx, byte ptr [rsi+r12+1]; mov [rdi+r12+1], cl; mov ah, bl; add cl, ah',
   'r_string': 'movsb; lodsd; stosq; ' + st(1), 'r_chase': 'mov rsi, [rsi]; mov rdi, [rdi+r12]; ' + ld(1) + '; ' + st(1), 'r_flags_only': 'jc 1f; 1: setc al; cmc; adc rbx, 0; ' + st(2), 'r_vecs': 'paddd xmm1, xmm2; paddd xmm3, xmm4; mulps xmm5, xmm6; ' + ld(2) + '; ' + st(2),
   'r_scale': '; '.join('mov %s, [rsi+%s*4]' % (a, b) for a, b in (('eax', 'rbx'), ('ecx', 'rdx'), ('r8d', 'r9'))) + '; ' + st(2), 'r_lat': 'imul rax, rbx; add rcx, rax; mov [rdi+r12], rax; lea r9, [rax+rcx]; mov [rdi+rax], rcx',
   'r_64': '; '.join('mov r%d, [rsi+r12+%d]; mov [rdi+r13+%d], r%d' % (8 + k % 3, 8 * k, 8 * k, 8 + k % 3) for k in range(12)),
})
READ_BLOCKS = [b for b in CODE if b.startswith('r_')]
CASES += [('reads', 'ICX', READS(8), READS(0), b, {}) for b in ('r_copy22', 'r_copy33', 'r_copy44', 'r_alu_store', 'r_lea3', 'r_byte', 'r_64')]
CASES += [('reads', c, READS(5), READS(0), b, {}) for c in ('SKL', 'HSW', 'ICL', 'ADL-P', 'ADL-E', 'ZEN3') for b in ('r_copy33', 'r_64')]
CASES += [('reads', 'ICX', READS(n), READS(n + 1), 'r_64', {}) for n in (4, 5, 6, 7, 8, 9)]
# (a uop with more reads than the limit would never be dispatched)
BOUNDARY += [('reads-%d' % n, 'ICX', READS(n), b, {}) for b in READ_BLOCKS for n in (5, 6, 7, 8, 9, 10)]
BOUNDARY += [('reads-options', 'ICX', READS(8), b, o) for b in READ_BLOCKS for o in R.sample(OPTIONS, 3)]
BOUNDARY += [('reads-other-cpu', c, READS(n), b, {}) for c, n in (('SNB', 6), ('IVB', 5), ('HSW', 7), ('SKL', 6), ('SKX', 7), ('ICL', 8), ('ADL-P', 8), ('ADL-E', 7), ('ZEN3', 7))
             for b in READ_BLOCKS if not (c in ('SNB', 'IVB') and b in ('r_adc', 'r_mul', 'r_shld', 'r_gather'))]
BOUNDARY += [('reads-writeback', c, {'gprReadPorts': 6, 'wbConflictPorts': p, 'wbGprOnly': g}, b, {}) for c, p in (('ICX', '1'), ('ADL-P', '1'), ('ZEN3', 'b'), ('SKL', '015')) for g in (False, True)
             for b in ('r_mul', 'r_lat', 'r_alu_store', 'r_shld', 'r_copy33', 'r_adds2')]

# ---------------------------------------------------------------------------------------------------------------------------
# zeroLatencyDestNotRead (on in ADL-P and ADL-E, off in ICX): an operand that is only written is not an input, except where the form merges under a mask

UNREAD = {'zeroLatencyDestNotRead': True}
AFTER = {'x': '; '.join(['vmulps xmm0, xmm0, xmm7'] * 3), 'y': '; '.join(['vmulps ymm0, ymm0, ymm7'] * 3), 'z': '; '.join(['vmulps zmm0, zmm0, zmm7'] * 3), 'g': '; '.join(['imul rax, r14'] * 2), 'k': 'kmovd eax, k2; add eax, 1; kmovd k2, eax'}
blocks({'u_%s' % n: b + '; ' + AFTER[a] for n, b, a in [
   ('blendmps', 'vblendmps zmm0{k1}, zmm1, zmm2', 'z'), ('blendmps_z', 'vblendmps zmm0{k1}{z}, zmm1, zmm2', 'z'), ('blendmpd_y', 'vblendmpd ymm0{k1}, ymm1, [rsi]', 'y'), ('blendmps_none', 'vblendmps xmm0, xmm1, xmm2', 'x'),
   ('pblendmd', 'vpblendmd xmm0{k1}, xmm1, xmm2', 'x'), ('pblendmq', 'vpblendmq zmm0{k1}, zmm1, qword ptr [rsi]{1to8}', 'z'), ('pblendmb', 'vpblendmb zmm0{k1}, zmm1, zmm2', 'z'), ('pblendmw', 'vpblendmw ymm0{k1}{z}, ymm1, ymm2', 'y'),
   ('pblendw', 'vpblendw xmm0, xmm1, xmm2, 5', 'x'), ('blendvps', 'vblendvps ymm0, ymm1, ymm2, ymm3', 'y'), ('legacy_blendv', 'pblendvb xmm1, xmm2, xmm0; movaps xmm0, xmm1', 'x'),
   ('add_merge', 'vaddps zmm0{k1}, zmm1, zmm2', 'z'), ('add_zero', 'vaddps zmm0{k1}{z}, zmm1, zmm2', 'z'), ('add_none', 'vaddps zmm0, zmm1, zmm2', 'z'), ('mov_merge', 'vmovdqu32 zmm0{k1}, zmm1', 'z'), ('mov_zero', 'vmovdqu32 zmm0{k1}{z}, zmm1', 'z'),
   ('mov_mem', 'vmovups ymm0{k1}, [rsi]', 'y'), ('cvt_merge', 'vcvtpd2ps ymm0{k1}, zmmword ptr [rsi]', 'y'), ('cvt_zero', 'vcvtpd2ps ymm0{k1}{z}, zmmword ptr [rsi]', 'y'), ('cvt_reg', 'vcvtpd2ps ymm0{k1}, zmm1', 'y'), ('compress', 'vpcompressd zmm0{k1}, zmm1', 'z'),
   ('expand', 'vpexpandd zmm0{k1}{z}, zmm1', 'z'), ('scalar', 'vmovss xmm0{k1}, xmm1, xmm2', 'x'), ('scalar_load', 'vmovsd xmm0{k1}{z}, [rsi]', 'x'), ('sd', 'vcvtsi2sd xmm0, xmm1, rax', 'x'), ('legacy_sd', 'cvtsi2sd xmm0, rax', 'x'), ('sqrtss', 'sqrtss xmm0, xmm1', 'x'),
   ('movss', 'movss xmm0, xmm1', 'x'), ('movlps', 'movlps xmm0, [rsi]', 'x'), ('gather', 'vpgatherdd ymm0{k1}, [rsi+ymm2*4]', 'y'), ('permt2', 'vpermt2d zmm0, zmm1, zmm2', 'z'), ('ternlog', 'vpternlogd zmm0, zmm1, zmm2, 0xff', 'z'),
   ('popcnt', 'popcnt rax, rbx', 'g'), ('popcnt32', 'popcnt eax, [rsi]', 'g'), ('popcnt16', 'popcnt ax, bx', 'g'), ('lzcnt', 'lzcnt rax, rbx', 'g'), ('tzcnt', 'tzcnt eax, ebx', 'g'), ('tzcnt_mem', 'tzcnt rax, [rsi+rcx*8]', 'g'), ('popcnt_same', 'popcnt rax, rax', 'g'),
   ('bsf', 'bsf rax, rbx', 'g'), ('bsr32', 'bsr eax, ebx', 'g'), ('cmov', 'cmovc rax, rbx', 'g'), ('setc', 'setc al', 'g'), ('mov8', 'mov al, bl', 'g'), ('mov16', 'mov ax, [rsi]', 'g'), ('mov32', 'mov eax, ebx', 'g'), ('lea', 'lea rax, [rbx+rcx]', 'g'),
   ('andn', 'andn rax, rbx, rcx', 'g'), ('pdep', 'pdep rax, rbx, rcx', 'g'), ('mulx', 'mulx rax, rbx, rcx', 'g'), ('cmp_mask', 'vpcmpeqd k2{k1}, zmm1, zmm2', 'k'), ('cmp_mask_none', 'vpcmpeqd k2, zmm1, zmm2', 'k'), ('kshift', 'kshiftld k2, k3, 5', 'k'),
   ('fpclass', 'vfpclassps k2{k1}, zmm1, 5', 'k'), ('zero', 'xor eax, eax', 'g'), ('zero_v', 'vpxor xmm0, xmm0, xmm0', 'x'), ('movq', 'movq rax, xmm1', 'g'), ('pinsr', 'pinsrd xmm0, eax, 1', 'x'), ('insert', 'vinserti128 ymm0, ymm1, xmm2, 1', 'y')]})
UNREAD_BLOCKS = [b for b in CODE if b.startswith('u_')]
CASES += [('unread', 'ICX', UNREAD, {'zeroLatencyDestNotRead': False}, 'u_' + b, {}) for b in ('blendmps', 'blendmpd_y', 'pblendmb', 'pblendmd', 'pblendmq', 'popcnt', 'popcnt32', 'lzcnt', 'tzcnt', 'tzcnt_mem')]
CASES += [('unread', c, UNREAD, {'zeroLatencyDestNotRead': False}, 'u_popcnt', {}) for c in ('ADL-P',)]
BOUNDARY += [('unread', c, UNREAD, b, {}) for b in UNREAD_BLOCKS for c in ('ICX', 'ADL-P')]
VEX = [b for b in UNREAD_BLOCKS if not any('{' in l or 'zmm' in l or 'k2' in l or 'vblendmps' in l or l.startswith(('kmov', 'vpcompress', 'vpexpand')) for l in CODE[b])]
BOUNDARY += [('unread-other-cpu', c, UNREAD, b, {}) for b in VEX for c in ('SKL', 'ADL-E', 'ZEN3')]
BOUNDARY += [('unread-options', 'ICX', UNREAD, b, o) for b in UNREAD_BLOCKS[::3] for o in R.sample(OPTIONS, 2)]
BOUNDARY += [('unread-reads', 'ICX', {**UNREAD, **READS(8)}, b, {}) for b in UNREAD_BLOCKS[1::3] + READ_BLOCKS[::2]]

# ---------------------------------------------------------------------------------------------------------------------------
# gprReadPorts and vecMemBudget (ADL-P) together: the ports in the order of the budget, also without a 256-bit operation or access

yo = lambda n, k=0: '; '.join('vpaddd ymm%d, ymm%d, ymm13' % ((i + k) % 12, (i + k) % 12) for i in range(n))
yl = lambda n, i='+r12': '; '.join('vmovdqu ymm%d, [rsi%s+%d]' % (k % 12, i, 32 * k) for k in range(n))
ys = lambda n, i='+r12': '; '.join('vmovdqu [rdi%s+%d], ymm%d' % (i, 32 * k, k % 12) for k in range(n))
al = lambda n: '; '.join('add %s, r14' % r for r in ['rax', 'rbx', 'rcx', 'rdx', 'rbp', 'r10', 'r11'][:n])
blocks({
   'g_ops_loads': yo(6) + '; ' + ld(3) + '; ' + st(2), 'g_ops_yloads': yo(6) + '; ' + yl(6), 'g_ops_ystores': yo(9) + '; ' + yl(3) + '; ' + ys(3), 'g_ops_alu': yo(9) + '; ' + al(5) + '; ' + ld(3),
   'g_ymem': yl(6) + '; ' + ys(3) + '; ' + al(4), 'g_scalar': ld(4) + '; ' + al(6) + '; ' + st(2), 'g_scalar_stores': al(5) + '; ' + st(4), 'g_xmm': '; '.join('vpaddd xmm%d, xmm%d, [rsi+r12+%d]' % (i, i, 16 * i) for i in range(8)) + '; ' + al(4),
   'g_popcnt': 'popcnt r8, r14; popcnt r9, r10; lzcnt rax, rbx; ' + yo(4) + '; ' + ld(2) + '; ' + al(3), 'g_masks': 'vpcmpeqb ymm1, ymm2, [rsi+r12]; vpmovmskb eax, ymm1; vptest ymm2, ymm3; adc rbx, rax; ' + yo(4, 4) + '; ' + st(2),
   'g_rmw': 'add [rsi+r12], rax; add [rsi+r12+8], rbx; ' + yo(6) + '; ' + yl(2), 'g_alu_only': '; '.join([al(7)] * 3), 'g_mixed': '; '.join('%s; %s; %s; %s' % (yo(2, 2 * k), yl(1), al(2 + k % 3), st(1)) for k in range(6)),
   'g_div': 'vdivps ymm12, ymm12, ymm13; ' + yo(5) + '; ' + ld(3) + '; ' + al(2), 'g_wide_loadop': '; '.join('vpaddd ymm%d, ymm%d, [rsi+r12+%d]' % (i, i, 32 * i) for i in range(9)) + '; ' + al(5) + '; ' + st(1),
})
BOTH = [b for b in CODE if b.startswith('g_')]
BUDGET = lambda b: {'vecMemBudget': b, 'vecMemBudgetCap': 500, 'vecMemWeights': [100, 50, 65, 40], 'memBudgetWeights': [100, 120]}
CASES += [('both', 'ADL-P', READS(6), READS(0), b, {}) for b in ('g_ops_loads', 'g_ops_alu', 'g_scalar', 'g_ymem')]
CASES += [('both', 'ADL-P', READS(6), {**READS(6), 'vecMemBudget': 0}, b, {}) for b in ('g_ops_loads', 'g_ops_yloads', 'g_scalar', 'g_scalar_stores')]
BOUNDARY += [('both-%d' % n, 'ADL-P', READS(n), b, {}) for b in BOTH for n in (4, 5, 6, 7, 8, 10)]
BOUNDARY += [('both-reads', 'ADL-P', READS(n), b, {}) for b in READ_BLOCKS for n in (5, 6, 7)]
BOUNDARY += [('both-options', 'ADL-P', READS(6), b, o) for b in BOTH for o in R.sample(OPTIONS, 3)]
BOUNDARY += [('both-writeback', 'ADL-P', {**READS(6), 'wbConflictPorts': p, 'wbMaxOvertakes': n}, b, {}) for b in BOTH for p, n in (('', None), ('1', 0), ('015', 3), ('015', None))]
BOUNDARY += [('both-budget', c, {**READS(6), **BUDGET(n)}, b, {}) for b in BOTH for c, n in (('ADL-P', 150), ('ADL-P', 600), ('ICX', 327), ('ADL-E', 327), ('SKL', 250))]

# each rule at 1,000 cycles too
BOUNDARY += [(v + '-1000', c, p, b, {'minCycles': 1000}) for v, c, p, b, o in BOUNDARY
             if not o and v in ('i', 'n', 'unrolling', 'carry', 'reads-6', 'reads-8', 'unread', 'unread-reads', 'extra-parameters', 'i-unfused', 'both-6')]

JSON_EVERY = 53      # the -json output for every 53rd boundary case whose block is at most 90 bytes
JSON_BYTES = 90


def run(args):
   uicaDir, (variant, base, params, f, hexStr, options), withJson = args
   import export_fixtures as ef
   ef.init(uicaDir)
   c = ef.M[base]
   for k, v in params.items():
      assert hasattr(c, k), k
      setattr(c, k, {int(n): m for n, m in v.items()} if k == 'LSDUnrolling' else py(v))
   signal.alarm(int(os.environ.get('ALARM', '300')))  # (ends the generator: a case that does not end is not a case)
   try:
      r = ef.simCase(hexStr, base, options, withJson=withJson)
   except BaseException as e:
      r = {'error': type(e).__name__ + ': ' + str(e)[:200]}
   return json.dumps(dict({'variant': variant, 'base': base, 'set': params, 'file': f, 'options': options, 'hex': hexStr}, **r))


def tasks(uicaDir):
   """the cases and the boundary cases, with their code"""
   code = {name: assemble([l.replace('1: ', '1:\n') for l in lines]) for name, lines in CODE.items()}
   seen, first, second, small = set(), [], [], 0
   for v, b, p, a, f, o in CASES:
      first.append((uicaDir, (v, b, p, f, code[f], o), v not in seen))
      seen.add(v)
   for v, b, p, f, o in BOUNDARY:
      isSmall = len(code[f]) <= 2 * JSON_BYTES
      second.append((uicaDir, (v, b, p, f, code[f], o), isSmall and small % JSON_EVERY == 0))
      small += isSmall
   return first, second


if __name__ == '__main__':
   uicaDir, outDir = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
   first, second = tasks(uicaDir)
   with Pool(int(os.environ.get('JOBS', '5')), maxtasksperchild=1) as pool:
      lines = pool.map(run, first + second, chunksize=1)
   n = len(first)
   # 'against' goes behind the variant
   write(os.path.join(outDir, 'model_r17_rest.jsonl.gz'),
         [json.dumps({**{'variant': None, 'against': c[3]}, **json.loads(l)}) for c, l in zip(CASES, lines[:n])])
   write(os.path.join(outDir, 'model_r17_rest_boundary.jsonl.gz'), lines[n:])
   print(n, 'cases,', len(lines) - n, 'boundary cases,', sum('"error": ' in l for l in lines), 'errors')
