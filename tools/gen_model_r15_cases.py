#!/usr/bin/env python3
"""Cases for crates/wuica/tests/model_r15.rs: the parameters of model round 15 (ADL-E, and ADL-P's write-back conflicts):
domainBypassDelayMap with scalarMoveIntDomain, gprVecLatencyOverrides, gmFlagMerge, gmZeroIdiomNoPort, gmDestFalseDep,
movssMergeLatency, wbConflictPorts with wbFmaOnly, wbLatClasses and wbGprOnly, and portAssignment 'leastLoaded'; run by the reference
with the parameters set, each case in a new process.

Usage: gen_model_r15_cases.py UICA_DIR EXTRA_OBJ_DIR OUT_DIR
EXTRA_OBJ_DIR: the object files of fixtures/extra-src/x_r15_*.s (assembled with `as`). Writes OUT_DIR/model_r15.jsonl.gz (CASES:
each parameter switched on alone in a configuration that does not have it, switched off in ADL-E or ADL-P, or given another value;
each must change the result of its block) and OUT_DIR/model_r15_boundary.jsonl.gz (BOUNDARY: small blocks at the edges of each
mechanism, assembled here with `as`: every producer and consumer that the domain map tells apart, the forms of the GPR-vector
latencies, each flag-merging mnemonic with register, memory and fused forms, zero idioms with the same and with different registers,
scalar moves with and without memory, the forms that read their destination, FMA, multi-cycle and 1-cycle results on the ports with
write-back conflicts, multiply-class and flag-writing GPR uops on ADL-P's port 1, and the port assignment of ALU, vector, load and
store uops; then EDGE, edges that only the trace or a carried chain shows, each with its -json output). Some cases run with
-minCycles 3000, the window at which the reference's ADL-E and ADL-P were scored. Otherwise the -json output is kept for the first
case of each variant whose block is small (the traces are most of the files' size)."""
import gzip, json, os, subprocess, sys, tempfile
from multiprocessing import Pool

TOOLS = os.path.dirname(os.path.abspath(__file__))

ADLE_MAP = [['fp', 'int', 'MULP', 2], ['fp', 'int', 'AND', 0], ['fp', 'int', 'OR', 0], ['fp', 'int', 'XOR', 0], ['fp', 'int', '', 3]]
FLAG_MERGE = ['INC', 'DEC', 'ROL', 'ROR', 'BT', 'CLC', 'STC', 'CMC', 'SAHF', 'ADCX', 'ADOX']
ZERO = ['XORPS', 'XORPD', 'VXORPS', 'VXORPD', 'PXOR', 'VPXOR', 'PSUBB', 'PSUBW', 'PSUBD', 'PSUBQ', 'VPSUBB', 'VPSUBW', 'VPSUBD', 'VPSUBQ']
DEST = ['ROUNDPS', 'ROUNDPD', 'VROUNDPS', 'VROUNDPD', 'VPERMQ (YMM, YMM, I8)', 'VPERMPD (YMM, YMM, I8)']
GPRVEC = [['MOVQ (XMM, R64)', 5], ['MOVQ (R64, XMM)', 5], ['MOVD (XMM, R32)', 4], ['MOVD (R32, XMM)', 4], ['PINSRD (XMM, R32, I8)', 6],
          ['PEXTRD (R32, XMM, I8)', 6], ['CVTSI2SS (XMM, R32)', 7], ['VMOVQ (R64, XMM)', 5], ['VMOVQ (XMM, R64)', 5]]
M3000 = {'minCycles': 3000}

CASES = [
   # (variant, base configuration, parameters, file, options)
   ('map', 'ADL-P', {'domainBypassDelayMap': ADLE_MAP}, 'x_r15_domain', [{}, {'simpleFrontEnd': True}]),
   ('map', 'SKL', {'domainBypassDelayMap': [['fp', 'int', '', 2], ['int', 'fp', '', 1]]}, 'x_r15_domain', [{}]),
   ('map', 'ZEN3', {'domainBypassDelayMap': ADLE_MAP}, 'x_r15_domain', [{}]),
   ('adle-nomap', 'ADL-E', {'domainBypassDelayMap': []}, 'x_r15_domain', [{}, M3000]),
   ('adle-map1', 'ADL-E', {'domainBypassDelayMap': [['fp', 'int', '', 1]]}, 'x_r15_domain', [{}]),
   ('adle-noscalar', 'ADL-E', {'scalarMoveIntDomain': False}, 'x_r15_domain', [{}]),
   ('gprvec', 'ADL-P', {'gprVecLatencyOverrides': GPRVEC}, 'x_r15_domain', [{}]),
   ('gprvec', 'ICX', {'gprVecLatencyOverrides': GPRVEC}, 'x_r15_domain', [{}]),
   ('adle-nogprvec', 'ADL-E', {'gprVecLatencyOverrides': []}, 'x_r15_domain', [{}]),
   ('flag', 'ADL-P', {'gmFlagMerge': FLAG_MERGE}, 'x_r15_flags', [{}, {'initPolicy': 'same'}]),
   ('flag', 'SKL', {'gmFlagMerge': ['INC', 'DEC']}, 'x_r15_flags', [{}]),
   ('flag', 'ZEN3', {'gmFlagMerge': FLAG_MERGE}, 'x_r15_flags', [{}]),
   ('adle-noflag', 'ADL-E', {'gmFlagMerge': []}, 'x_r15_flags', [{}, {'noMacroFusion': True}]),
   ('zero', 'ZEN3', {'gmZeroIdiomNoPort': ZERO}, 'asm:zeros', [{}]),
   ('adle-nozero', 'ADL-E', {'gmZeroIdiomNoPort': []}, 'x_r15_vec', [{}]),
   ('dest', 'ADL-P', {'gmDestFalseDep': DEST}, 'x_r15_vec', [{}]),
   ('dest', 'ZEN3', {'gmDestFalseDep': DEST}, 'x_r15_vec', [{}]),
   ('adle-nodest', 'ADL-E', {'gmDestFalseDep': []}, 'x_r15_vec', [{}]),
   ('adlp-nomovss', 'ADL-P', {'movssMergeLatency': 0}, 'asm:movss', [{}]),   # (1 is ADL-P's own since round 17)
   ('movss3', 'SKL', {'movssMergeLatency': 3}, 'x_r15_vec', [{}]),
   ('adle-nomovss', 'ADL-E', {'movssMergeLatency': 0}, 'asm:movss', [{}]),
   ('wb', 'SKL', {'wbConflictPorts': '01'}, 'x_r15_gpr', [{}]),
   # (not on ZEN3: with queueBinding the result cycles of a, c and d are never taken in this block)
   ('wbfma', 'SKL', {'wbConflictPorts': '01', 'wbFmaOnly': True}, 'x_r15_wb', [{}]),
   # (wbConflictPorts '' on ADL-P: 'wbg-off' of the boundary cases; with the first result, round 17, x_r15_gpr has no conflict)
   # (wbGprOnly False on ADL-P: 'wbg-flags' of the boundary cases; with the first result, round 17, 'andxor' does not change)
   ('adle-nowb', 'ADL-E', {'wbConflictPorts': ''}, 'x_r15_wb', [{}]),
   ('adle-nowb', 'ADL-E', {'wbConflictPorts': ''}, 'asm:chainmul', [{}, M3000]),
   ('adle-nofma', 'ADL-E', {'wbFmaOnly': False}, 'asm:muladd', [{}]),
   ('adle-noclasses', 'ADL-E', {'wbLatClasses': False}, 'asm:mulmix', [{}, M3000]),
   ('adle-gpronly', 'ADL-E', {'wbGprOnly': True}, 'asm:chainmul', [{}]),
   ('least', 'SKL', {'portAssignment': 'leastLoaded'}, 'x_r15_gpr', [{}]),
   ('least', 'ADL-P', {'portAssignment': 'leastLoaded'}, 'x_r15_domain', [{}]),
   ('least', 'ICX', {'portAssignment': 'leastLoaded'}, 'x_r15_gpr', [{}]),
   ('adle-noleast', 'ADL-E', {'portAssignment': None}, 'x_r15_wb', [{}]),
]
# blocks of CASES given here (file 'asm:NAME'); the loop branch is added
INLINE = {
   'zeros': ['xorps xmm0, xmm0', 'pxor xmm1, xmm1', 'psubd xmm2, xmm2', 'vpxor xmm3, xmm3, xmm3', 'xorpd xmm4, xmm4', 'psubq xmm5, xmm5',
             'vxorps ymm6, ymm6, ymm6', 'vpsubb ymm7, ymm7, ymm7'] * 2 + ['paddd xmm8, xmm1', 'addps xmm9, xmm0'],
   'movss': ['addps xmm0, xmm2', 'movss xmm0, xmm1', 'mulps xmm0, xmm3', 'movsd xmm0, xmm4'],
   'andxor': ['and rax, rbx', 'xor rdx, rsi', 'or r8, rdi', 'add r9, r10', 'and r11, rbx', 'xor r12, rsi', 'add r13, r14'],
   'chainmul': ['vpaddd ymm0, ymm0, ymm1', 'vpaddd ymm0, ymm0, ymm1', 'vpaddd ymm0, ymm0, ymm1', 'vpaddd ymm0, ymm0, ymm1', 'vmulps ymm2, ymm14, ymm15'],
   'mulmix': ['vmulps ymm%d, ymm14, ymm15' % i for i in range(4)] + ['vandps ymm%d, ymm14, ymm15' % i for i in range(4, 8)]
             + ['vfmadd231ps ymm%d, ymm14, ymm15' % i for i in range(8, 12)],
   'muladd': ['vmulps ymm%d, ymm14, ymm15' % i for i in range(4)] + ['vaddps ymm%d, ymm14, ymm15' % i for i in range(4, 8)]
             + ['vpaddd ymm8, ymm8, ymm9', 'vpaddd ymm8, ymm8, ymm9'],
   'fmamul': ['vfmadd231ps ymm%d, ymm14, ymm15' % i for i in range(4)] + ['vmulps ymm%d, ymm14, ymm15' % i for i in range(4, 8)],
}
KEEP_JSON = {'map', 'adle-nomap', 'flag', 'adle-noflag', 'zero', 'dest', 'movss', 'wb', 'adlp-nowb', 'adle-nowb', 'least', 'gprvec'}

LOOP = ['dec rcx', 'jne l']
# producers and consumers of the domain map on a chain through xmm0 (ymm0)
MAP = [
   ('mulps_pand', ['mulps xmm0, xmm1', 'pand xmm0, xmm2']),                         # MULP: its own delay
   ('mulpd_pshufd', ['mulpd xmm0, xmm1', 'pshufd xmm0, xmm0, 0x1b']),
   ('vmulps_y', ['vmulps ymm0, ymm0, ymm1', 'vpand ymm0, ymm0, ymm2']),
   ('mulss_paddd', ['mulss xmm0, xmm1', 'paddd xmm0, xmm2']),                       # MULSS is not MULP: the default
   ('andps_paddd', ['andps xmm0, xmm1', 'paddd xmm0, xmm2']),                       # AND, OR, XOR: no delay
   ('vandnps', ['vandnps xmm0, xmm0, xmm1', 'vpaddq xmm0, xmm0, xmm2']),            # ANDN starts with AND
   ('orps_por', ['orps xmm0, xmm1', 'por xmm0, xmm2']),
   ('xorpd_psub', ['xorpd xmm0, xmm1', 'psubd xmm0, xmm2']),
   ('addps_paddd', ['addps xmm0, xmm1', 'paddd xmm0, xmm2']),                       # the default entry
   ('paddd_addps', ['paddd xmm0, xmm1', 'addps xmm0, xmm2']),                       # integer to floating point: no entry
   ('xlane', ['vperm2i128 ymm0, ymm0, ymm1, 1', 'vaddps ymm0, ymm0, ymm2', 'vpaddd ymm0, ymm0, ymm3']),
   ('fma_int', ['vfmadd231ps xmm0, xmm1, xmm2', 'vpaddd xmm0, xmm0, xmm3']),
   ('ldop', ['mulps xmm0, xmmword ptr [rdi]', 'paddd xmm0, xmm1']),                 # a load-op producer: its compute uop
   ('load_prod', ['movaps xmm0, xmmword ptr [rdi]', 'paddd xmm0, xmm1', 'addps xmm1, xmm0']),   # a load uop as producer: no delay
   ('store_cons', ['mulps xmm0, xmm1', 'movaps xmmword ptr [rsi], xmm0', 'paddd xmm0, xmmword ptr [rsi]']),   # store data: no delay
   ('movss_int', ['addss xmm0, xmm1', 'movss xmm2, xmm0', 'paddd xmm2, xmm3', 'movss xmm0, xmm2']),   # scalar moves
   ('vmovss', ['vmulss xmm0, xmm0, xmm1', 'vmovss xmm2, xmm2, xmm0', 'vpaddd xmm0, xmm2, xmm3']),
   ('movsd_mem', ['mulsd xmm0, xmm1', 'movsd xmm2, qword ptr [rdi]', 'paddq xmm2, xmm0', 'movsd xmm0, xmm2']),
   ('movq_xx', ['addpd xmm0, xmm1', 'movq xmm2, xmm0', 'paddq xmm0, xmm2']),
   ('shufps', ['mulps xmm0, xmm1', 'shufps xmm0, xmm0, 0x1b', 'addps xmm0, xmm2']),
]
MAP_PARAMS = [('map', 'ADL-E', {}), ('map-off', 'ADL-E', {'domainBypassDelayMap': []}), ('map-3', 'ADL-E', {'domainBypassDelayMap': [['fp', 'int', '', 3]]}),
              ('map-many', 'ADL-E', {'domainBypassDelayMap': [['fp', 'int', 'AND', 5], ['fp', 'int', 'ANDN', 7], ['int', 'fp', '', 1],
                                                              ['xlane', 'fp', '', 2], ['fp', 'xlane', 'MUL', 4], ['fp', 'int', 'V', 9]]}),
              ('map-noscalar', 'ADL-E', {'scalarMoveIntDomain': False}),
              ('map-neg', 'ADL-E', {'domainBypassDelayMap': [['fp', 'int', '', -1]]}),
              ('map', 'ADL-P', {'domainBypassDelayMap': ADLE_MAP}), ('map-scalar', 'ADL-P', {'domainBypassDelayMap': ADLE_MAP, 'scalarMoveIntDomain': True}),
              ('map', 'SKL', {'domainBypassDelayMap': ADLE_MAP + [['int', 'fp', '', 2]]}), ('map', 'ZEN3', {'domainBypassDelayMap': ADLE_MAP})]
# GPR <-> vector crossings
GPRV = [
   ('movq_rt', ['movq rax, xmm0', 'movq xmm0, rax']),
   ('movd_rt', ['movd eax, xmm0', 'add eax, 1', 'movd xmm0, eax']),
   ('vmovq_rt', ['vmovq rax, xmm0', 'vmovq xmm0, rax']),
   ('pinsrq', ['pinsrq xmm0, rax, 1', 'pextrq rax, xmm0, 0']),
   ('vpinsrd', ['vpinsrd xmm0, xmm0, eax, 1', 'vpextrd eax, xmm0, 2']),
   ('cvtsi2ss', ['cvtsi2ss xmm0, eax', 'cvttss2si eax, xmm0']),
   ('vcvtsi2ss', ['vcvtsi2ss xmm0, xmm0, rax', 'vcvttss2si rax, xmm0']),
   ('pmovmskb', ['pmovmskb eax, xmm0', 'movd xmm0, eax']),
   ('movmskps', ['vmovmskps eax, xmm0', 'vmovd xmm0, eax']),
   ('pinsrd_mem', ['pinsrd xmm0, dword ptr [rdi], 1', 'movd eax, xmm0', 'add rdi, rax']),   # the memory form: no override
]
GPRV_PARAMS = [('gprvec', 'ADL-E', {}), ('gprvec-off', 'ADL-E', {'gprVecLatencyOverrides': []}),
               ('gprvec-dup', 'ADL-E', {'gprVecLatencyOverrides': [['MOVQ (R64, XMM)', 2], ['MOVQ (R64, XMM)', 9], ['PINSRQ (XMM, R64, I8)', 0]]}),
               ('gprvec', 'ADL-P', {'gprVecLatencyOverrides': GPRVEC}),
               ('gprvec', 'SKL', {'gprVecLatencyOverrides': [['PINSRQ (XMM, R64, I8)', 4], ['CVTSI2SS (XMM, R32)', 1], ['PINSRD (XMM, M32, I8)', 9]]})]
# flags renamed as one unit
FLAGS = [
   ('inc_chain', ['inc rax', 'inc rax']),
   ('inc_adc', ['inc rax', 'adc rbx, rbx']),                                        # INC passes the old C on
   ('dec_cmovc', ['add rdx, rbx', 'dec rax', 'cmovc rsi, rdx']),
   ('dec_js', ['dec rax', 'js l']),                                                   # macro-fused
   ('rol_adc', ['rol rax, 1', 'adc rbx, 0']),
   ('ror_imm', ['ror rax, 7', 'cmovo rbx, rax']),
   ('ror_cl', ['ror rax, cl', 'adc rbx, rax']),                                     # by CL: the flags are not an input
   ('bt_setc', ['bt rax, rbx', 'setc dl', 'add rax, rdx']),
   ('bt_imm', ['bt rax, 5', 'cmovz rbx, rdx']),
   ('bt_mem', ['bt qword ptr [rdi], rax', 'adc rbx, 1']),
   ('clc_adc', ['clc', 'adc rax, rbx']),
   ('stc_cmc', ['stc', 'cmc', 'adc rax, rbx']),
   ('sahf', ['lahf', 'add al, 1', 'sahf', 'adc rbx, 1']),
   ('adcx_adox', ['adcx rax, rbx', 'adox rdx, rbx', 'adcx rax, rdx']),
   ('inc_mem', ['inc qword ptr [rdi]', 'adc rax, rbx']),
   ('dec_mem32', ['dec dword ptr [rdi+rax*4]', 'cmovs rbx, rdx']),
   ('inc32', ['inc eax', 'cmovz ebx, eax']),
   ('inc8', ['inc al', 'setz bl', 'add al, bl']),
   ('add_inc', ['add rax, rbx', 'inc rdx', 'adc rsi, 0']),                          # a full writer, then a partial one
]
FLAGS_PARAMS = [('flag', 'ADL-E', {}), ('flag-off', 'ADL-E', {'gmFlagMerge': []}), ('flag-inc', 'ADL-E', {'gmFlagMerge': ['INC', 'DEC']}),
                ('flag-bt', 'ADL-E', {'gmFlagMerge': ['BT', 'ROL', 'ADD']}), ('flag', 'ADL-P', {'gmFlagMerge': FLAG_MERGE}),
                ('flag', 'SKL', {'gmFlagMerge': FLAG_MERGE}), ('flag', 'ZEN3', {'gmFlagMerge': FLAG_MERGE})]
# zero idioms without a port, and the other forms of the mnemonics
ZEROS = [
   ('xorps_same', ['xorps xmm0, xmm0', 'addps xmm0, xmm1', 'movaps xmm1, xmm0']),
   ('xorps_diff', ['xorps xmm0, xmm1', 'addps xmm1, xmm0']),
   ('pxor_same', ['pxor xmm0, xmm0', 'paddd xmm1, xmm0']),
   ('vpxor_y', ['vpxor ymm0, ymm0, ymm0', 'vpaddd ymm1, ymm1, ymm0']),
   ('vpxor_mixed', ['vpxor xmm0, xmm1, xmm1', 'vpaddd xmm1, xmm1, xmm0']),
   ('psub_all', ['psubb xmm0, xmm0', 'psubw xmm1, xmm1', 'psubd xmm2, xmm2', 'psubq xmm3, xmm3', 'vpsubq ymm4, ymm4, ymm4', 'por xmm0, xmm1']),
   ('xorpd_many', ['xorpd xmm0, xmm0'] * 6),
   ('vxorps_many', ['vxorps ymm0, ymm0, ymm0', 'vxorps ymm1, ymm1, ymm1', 'vxorpd xmm2, xmm2, xmm2', 'vpsubd ymm3, ymm3, ymm3'] * 2),
   ('xor_gpr', ['xor eax, eax', 'add eax, ebx', 'mov ebx, eax']),                   # not a vector mnemonic
   ('pxor_mem', ['pxor xmm0, xmmword ptr [rdi]', 'paddd xmm0, xmm1']),
]
ZEROS_PARAMS = [('zero', 'ADL-E', {}), ('zero-off', 'ADL-E', {'gmZeroIdiomNoPort': []}), ('zero-ps', 'ADL-E', {'gmZeroIdiomNoPort': ['XORPS', 'XOR']}),
                ('zero', 'ADL-P', {'gmZeroIdiomNoPort': ZERO}), ('zero', 'SKL', {'gmZeroIdiomNoPort': ZERO}),
                ('zero', 'ZEN3', {'gmZeroIdiomNoPort': ZERO})]
# legacy MOVSS/MOVSD between registers merge into the destination
MOVSS = [
   ('movss_chain', ['movss xmm0, xmm1', 'addss xmm1, xmm0']),
   ('movss_dest', ['addps xmm0, xmm2', 'movss xmm0, xmm1']),
   ('movsd_dest', ['mulpd xmm0, xmm2', 'movsd xmm0, xmm1']),
   ('movss_mem', ['movss xmm0, dword ptr [rdi]', 'addss xmm0, xmm1']),
   ('movss_store', ['addss xmm0, xmm1', 'movss dword ptr [rsi], xmm0', 'movss xmm1, dword ptr [rsi]']),
   ('movss_same', ['movss xmm0, xmm0', 'addss xmm0, xmm1']),
   ('vmovss', ['vmovss xmm0, xmm0, xmm1', 'vaddss xmm0, xmm0, xmm2']),
   ('movsd_shuf', ['mulsd xmm0, xmm1', 'movsd xmm2, xmm0', 'shufps xmm2, xmm2, 0', 'paddd xmm1, xmm2']),
   ('movss_two', ['movss xmm0, xmm1', 'movss xmm1, xmm0']),
]
MOVSS_PARAMS = [('movss', 'ADL-E', {}), ('movss-off', 'ADL-E', {'movssMergeLatency': 0}), ('movss-3', 'ADL-E', {'movssMergeLatency': 3}),
                ('movss-neg', 'ADL-E', {'movssMergeLatency': -1}), ('movss-noscalar', 'ADL-E', {'scalarMoveIntDomain': False}),
                ('movss', 'ADL-P', {'movssMergeLatency': 1}), ('movss', 'SKL', {'movssMergeLatency': 2}),
                ('movss-map', 'ADL-P', {'domainBypassDelayMap': ADLE_MAP, 'scalarMoveIntDomain': True})]
# forms that read their destination
DESTS = [
   ('roundps', ['roundps xmm0, xmm1, 1', 'addps xmm1, xmm2']),
   ('roundps_self', ['roundps xmm0, xmm0, 1']),
   ('roundpd_mem', ['roundpd xmm0, xmmword ptr [rdi], 1']),
   ('vroundps_y', ['vroundps ymm0, ymm1, 2']),
   ('vroundpd_x', ['vroundpd xmm0, xmm1, 3', 'vaddpd xmm1, xmm1, xmm0']),
   ('vpermq', ['vpermq ymm0, ymm1, 0x1b']),
   ('vpermq_mem', ['vpermq ymm0, ymmword ptr [rdi], 0x1b']),
   ('vpermpd', ['vpermpd ymm0, ymm1, 0x4e', 'vaddpd ymm1, ymm1, ymm2']),
   ('vpermd', ['vpermd ymm0, ymm2, ymm1']),
   ('zero_round', ['xorps xmm0, xmm0', 'roundps xmm0, xmm1, 1']),
   ('roundss', ['roundss xmm0, xmm1, 1']),
   ('round_two', ['roundps xmm0, xmm1, 1', 'roundps xmm1, xmm0, 1']),
]
DESTS_PARAMS = [('dest', 'ADL-E', {}), ('dest-off', 'ADL-E', {'gmDestFalseDep': []}), ('dest-ps', 'ADL-E', {'gmDestFalseDep': ['ROUNDPS']}),
                ('dest-permq', 'ADL-E', {'gmDestFalseDep': ['VPERMQ (YMM, YMM, I8)', 'VPERMD']}), ('dest', 'ADL-P', {'gmDestFalseDep': DEST}),
                ('dest', 'ZEN3', {'gmDestFalseDep': DEST}), ('dest', 'SKL', {'gmDestFalseDep': ['ROUNDSS', 'ROUNDPS (XMM, XMM, I8)']})]
# results on ADL-E's vector ports with write-back conflicts: blocks at the port bound (independent operations, or chains beside them)
def acc(op, n, first=0):
   """n operations op on accumulators ymm<first>.. (each its own chain), sources ymm14, ymm15"""
   return [op % ('ymm%d' % (first + i)) for i in range(n)]


WB = [
   ('add8_paddd4', acc('vaddps %s, ymm14, ymm15', 8) + acc('vpaddd %s, ymm14, ymm15', 4, 8)),          # independent: 4.00 on the chip
   ('fma8_add4', acc('vfmadd231ps %s, ymm14, ymm15', 8) + acc('vaddps %s, ymm14, ymm15', 4, 8)),
   ('fma6_and6', acc('vfmadd231ps %s, ymm14, ymm15', 6) + acc('vandps %s, ymm14, ymm15', 6, 6)),
   ('mul4_and4_fma4', acc('vmulps %s, ymm14, ymm15', 4) + acc('vandps %s, ymm14, ymm15', 4, 4) + acc('vfmadd231ps %s, ymm14, ymm15', 4, 8)),
   ('chain_mul', ['vpaddd ymm0, ymm0, ymm1', 'vpaddd ymm0, ymm0, ymm1', 'vpaddd ymm0, ymm0, ymm1', 'vpaddd ymm0, ymm0, ymm1',
                  'vmulps ymm2, ymm14, ymm15']),                                     # a 1-cycle chain beside one multi-cycle op
   ('chain_cvt2', ['vpand xmm0, xmm0, xmm1', 'vpand xmm0, xmm0, xmm1', 'vpand xmm0, xmm0, xmm1', 'vcvtdq2ps xmm2, xmm14',
                   'vcvtdq2ps xmm3, xmm14']),
   ('fma_xmm_add', ['vmulps xmm0, xmm0, xmm1', 'vfmadd231ps xmm0, xmm2, xmm3', 'vaddps xmm4, xmm14, xmm15', 'vaddps xmm5, xmm14, xmm15']),
   ('fma_load4', acc('vfmadd231ps %s, ymm14, ymmword ptr [rdi]', 4) + acc('vaddps %s, ymm14, ymm15', 4, 4)),
   ('div_mix', ['vdivps xmm0, xmm14, xmm15'] + acc('vaddps %s, ymm14, ymm15', 4, 1) + acc('vpaddd %s, ymm14, ymm15', 2, 5)),
   ('pmulld_paddd', acc('vpmulld %s, ymm14, ymm15', 2) + acc('vpaddd %s, ymm14, ymm15', 4, 2)),
   ('muladd', INLINE['muladd']),
   ('fmamul', INLINE['fmamul']),
   ('blend_cvt', ['blendvps xmm1, xmm2, xmm0', 'cvtdq2ps xmm3, xmm4', 'blendvps xmm5, xmm6, xmm0', 'cvtdq2ps xmm7, xmm4']),
]
WB_PARAMS = [('wb', 'ADL-E', {}), ('wb-off', 'ADL-E', {'wbConflictPorts': ''}), ('wb-nofma', 'ADL-E', {'wbFmaOnly': False}),
             ('wb-noclasses', 'ADL-E', {'wbLatClasses': False}), ('wb-abc', 'ADL-E', {'wbConflictPorts': 'ABC'}),
             ('wb-gpr', 'ADL-E', {'wbGprOnly': True}), ('wb-plain', 'ADL-E', {'wbFmaOnly': False, 'wbLatClasses': False}),
             ('wb-classes-only', 'ADL-E', {'wbFmaOnly': False, 'wbLatClasses': True}),
             ('wb', 'SKL', {'wbConflictPorts': '01', 'wbFmaOnly': True, 'wbLatClasses': True})]
WB_OPTIONS = [{}, M3000]
# general-purpose register results on ADL-P's port 1: a 1-cycle chain beside K independent 3-cycle uops
def chain(k, ops, n=4):
   regs = ['rax', 'rbx', 'r8', 'r9']
   return [ops[i % len(ops)] % regs[i] for i in range(k)] + ['add rdx, rsi', 'add rdx, rdi', 'xor rdx, r10', 'lea rdx, [rdx+r11]'][:n]


WBG = [
   ('imul1', chain(1, ['imul %s, r12, 3'])),
   ('imul2', chain(2, ['imul %s, r12, 3'])),
   ('imul3', chain(3, ['imul %s, r12, 3'])),
   ('popcnt2', chain(2, ['popcnt %s, r12'])),
   ('pext2', chain(2, ['pext %s, r12, r13'])),
   ('mix3', chain(3, ['imul %s, r12', 'popcnt %s, r12', 'lzcnt %s, r12'])),
   ('imul_mem2', chain(2, ['imul %s, qword ptr [rdi], 7'])),
   ('and_xor', ['and rax, rbx', 'xor rdx, rsi', 'or r8, rdi', 'add r9, r10', 'and r11, rbx', 'xor r12, rsi', 'add r13, r14']),   # flags: latency 2
   ('mul_wide', ['mul r12', 'add rsi, rdi', 'add rsi, r8', 'add rsi, r9']),
   ('cmp_imul', ['imul rax, r12, 3', 'imul rbx, r12, 3', 'cmp rdx, rsi', 'cmp r8, rsi', 'add rdi, 1', 'add rdi, 1', 'add rdi, 1']),
   ('rsp_sync', ['imul rax, r12, 3', 'imul rbx, r12, 3', 'push rdx', 'add rsi, rsp', 'pop rdx', 'add rsi, 1', 'add rsi, 1']),
   ('div64', ['div r12', 'imul rbx, r12, 3', 'add rsi, rdi', 'add rsi, r8']),
   ('saturated', ['imul rax, r12, 3', 'imul rbx, r12, 3', 'imul r8, r12, 3', 'imul r9, r12, 3', 'add rsi, 1', 'add rdi, 1']),
   ('shl_cl', ['shl rax, cl', 'imul rbx, r12, 3', 'add rsi, rdi', 'add rsi, r8', 'add rsi, r9']),
]
WBG_PARAMS = [('wbg', 'ADL-P', {}), ('wbg-off', 'ADL-P', {'wbConflictPorts': ''}), ('wbg-flags', 'ADL-P', {'wbGprOnly': False}),
              ('wbg-15', 'ADL-P', {'wbConflictPorts': '15'}), ('wbg-classes', 'ADL-P', {'wbLatClasses': True}),
              ('wbg-fma', 'ADL-P', {'wbFmaOnly': True, 'wbLatClasses': True}), ('wbg', 'SKL', {'wbConflictPorts': '1', 'wbGprOnly': True}),
              ('wbg', 'ZEN3', {'wbConflictPorts': 'abcd', 'wbGprOnly': True}), ('wbg', 'ADL-E', {'wbConflictPorts': '0156', 'wbGprOnly': True})]
# the port assignment
LEAST = [
   ('alu5', ['add rax, 1', 'add rbx, 1', 'add rdx, 1', 'add rsi, 1', 'add rdi, 1']),
   ('vec4', ['vpaddd xmm0, xmm0, xmm1', 'vpaddd xmm2, xmm2, xmm1', 'vpaddd xmm3, xmm3, xmm1', 'vpshufb xmm4, xmm4, xmm1']),
   ('loads', ['mov rax, qword ptr [rdi]', 'mov rbx, qword ptr [rdi+8]', 'mov rdx, qword ptr [rdi+16]']),
   ('stores', ['mov qword ptr [rsi], rax', 'mov qword ptr [rsi+8], rbx', 'mov qword ptr [rsi+16], rdx']),
   ('mixed', ['imul rax, rbx', 'add rdx, 1', 'shl rsi, 2', 'vaddps xmm0, xmm0, xmm1', 'mov r8, qword ptr [rdi]']),
]
LEAST_PARAMS = [('least', 'ADL-E', {}), ('least-off', 'ADL-E', {'portAssignment': None}), ('least-icl', 'ADL-E', {'portAssignment': 'ICL'}),
                ('least', 'SKL', {'portAssignment': 'leastLoaded'}), ('least', 'ADL-P', {'portAssignment': 'leastLoaded'}),
                ('least', 'ICX', {'portAssignment': 'leastLoaded'})]

# edges of the rules that only the trace or a carried chain shows (each with its -json output when its block is at most 100 bytes)
LD = [['int', 'fp', '', 3], ['fp', 'int', '', 3], ['xlane', 'fp', '', 3], ['fp', 'xlane', '', 3], ['int', 'xlane', '', 3], ['xlane', 'int', '', 3]]
FLAG_X = FLAG_MERGE + ['BTS', 'BTR', 'BTC']
WB06 = {'wbConflictPorts': '06', 'wbGprOnly': True, 'wbFmaOnly': True, 'wbLatClasses': True}
EDGE = [
   # a load uop with a domain as producer (a broadcast is one load uop in SKL, ADL-P and ZEN3; in ADL-E every vector load has an
   # operation after it): no delay, on a chain through the load's address
   ('edge-load', 'SKL', {'domainBypassDelayMap': LD}, 'vpbroadcastd', ['vpbroadcastd xmm0, dword ptr [rdi+rax]', 'addps xmm0, xmm1', 'cvttss2si eax, xmm0']),
   ('edge-load', 'SKL', {'domainBypassDelayMap': LD}, 'vpbroadcastq', ['vpbroadcastq xmm0, qword ptr [rdi+rax]', 'addpd xmm0, xmm1', 'cvttsd2si rax, xmm0']),
   ('edge-load', 'ADL-P', {'domainBypassDelayMap': LD}, 'vpbroadcastd', ['vpbroadcastd xmm0, dword ptr [rdi+rax]', 'addps xmm0, xmm1', 'cvttss2si eax, xmm0']),
   ('edge-load', 'ZEN3', {'domainBypassDelayMap': LD}, 'vpbroadcastd', ['vpbroadcastd xmm0, dword ptr [rdi+rax]', 'addps xmm0, xmm1', 'cvttss2si eax, xmm0']),
   # partial flag writers whose registers reach the new flag group later than in one cycle (the trace shows it)
   ('edge-flag-lat', 'ADL-E', {}, 'bt_cmovs', ['bt rax, rbx', 'cmovs rax, rdx']),
   ('edge-flag-lat', 'ADL-E', {}, 'adox_cmovc', ['adox rax, rbx', 'cmovc rax, rdx']),
   ('edge-flag-lat', 'ADL-E', {}, 'adcx_cmovo', ['adcx rbx, rax', 'cmovo rax, rdx']),
   ('edge-flag-lat', 'ADL-E', {'gmFlagMerge': FLAG_X}, 'bts_imm', ['bts rax, 5', 'cmovs rax, rdx']),
   ('edge-flag-lat', 'ADL-P', {'gmFlagMerge': FLAG_X}, 'bt_cmovs', ['bt rax, rbx', 'cmovs rax, rdx']),
   ('edge-flag-lat', 'ADL-P', {'gmFlagMerge': FLAG_X}, 'bt_mem', ['bt qword ptr [rdi], rax', 'cmovs rax, rdx']),
   # 2-cycle results in the latency classes (with wbFmaOnly, classes 0 and 2 conflict, a class with itself does not)
   ('edge-class2', 'ADL-P', WB06, 'bswap2_add4', ['bswap rax', 'bswap rbx', 'add rsi, 1', 'add rdi, 1', 'add r8, 1', 'add r9, 1']),
   ('edge-class2', 'ADL-P', WB06, 'bextr2_add4', ['bextr rax, r12, r13', 'bextr rbx, r12, r13', 'add rsi, 1', 'add rdi, 1', 'add r8, 1', 'add r9, 1']),
   ('edge-class2', 'ADL-E', {'wbConflictPorts': '0156'}, 'rolcl2_add4', ['rol rax, cl', 'rol rbx, cl', 'add rsi, 1', 'add rdi, 1', 'add r8, 1', 'add r9, 1']),
   ('edge-class2', 'ADL-E', {'wbConflictPorts': '0156'}, 'rolcl_add6', ['rol rax, cl'] + ['add %s, 1' % r for r in ['rsi', 'rdi', 'r8', 'r9', 'r10', 'r11']]),
   # stack-sync uops claim their result cycle
   ('edge-sync', 'ADL-E', {'wbConflictPorts': '0156', 'wbGprOnly': True, 'wbFmaOnly': False, 'wbLatClasses': False}, 'shlx3_sync',
    ['shlx rax, r12, r13', 'shlx rbx, r12, r13', 'shlx r8, r12, r13', 'push rdx', 'add rsi, rsp', 'pop rdx', 'add rdi, rsp']),
   ('edge-sync', 'ADL-P', {'wbConflictPorts': '0156'}, 'imul_sync', ['imul rax, r12, 3', 'push rdx', 'add rsi, rsp', 'pop rdx', 'add rdi, rsp']),
   ('edge-sync', 'ADL-P', {'wbConflictPorts': '1'}, 'imul2_sync', ['imul rax, r12, 3', 'imul rbx, r12, 3', 'push rdx', 'add rsi, rsp',
                                                                    'pop rdx', 'add rdi, rsp']),
]

# (variant, base configuration, parameters, block name, block, options)
BOUNDARY = ([(v, b, s, n, body + LOOP, {}) for n, body in MAP for v, b, s in MAP_PARAMS]
            + [(v, b, s, n, body + LOOP, {}) for n, body in GPRV for v, b, s in GPRV_PARAMS]
            + [(v, b, s, n, body + LOOP, {}) for n, body in FLAGS for v, b, s in FLAGS_PARAMS]
            + [(v, b, s, n, body + LOOP, {}) for n, body in ZEROS for v, b, s in ZEROS_PARAMS]
            + [(v, b, s, n, body + LOOP, {}) for n, body in MOVSS for v, b, s in MOVSS_PARAMS]
            + [(v, b, s, n, body + LOOP, {}) for n, body in DESTS for v, b, s in DESTS_PARAMS]
            + [(v, b, s, n, body + LOOP, o) for n, body in WB for v, b, s in WB_PARAMS for o in WB_OPTIONS]
            + [(v, b, s, n, body + LOOP, o) for n, body in WBG for v, b, s in WBG_PARAMS for o in WB_OPTIONS]
            + [(v, b, s, n, body + LOOP, {}) for n, body in LEAST for v, b, s in LEAST_PARAMS])
JSON_EVERY = 16  # the -json output for every 16th boundary case whose block is at most 60 bytes (and no options)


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
         if 'json' in c and (not keep(c['variant']) or (c['variant'] in seen and not c['variant'].startswith('edge'))):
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
      tasks += [(uicaDir, (v, b, p, f, h, o), len(h) <= 200 and not o) for o in opts]
   n = len(tasks)
   small = 0
   for v, b, p, name, body, o in BOUNDARY:
      h = assemble(body)
      withJson = len(h) <= 120 and not o and small % JSON_EVERY == 0
      small += len(h) <= 120 and not o
      tasks.append((uicaDir, (v, b, p, name, h, o), withJson))
   for v, b, p, name, body in EDGE:
      h = assemble(body + LOOP)
      tasks.append((uicaDir, (v, b, p, name, h, {}), len(h) <= 200))
   with Pool(int(os.environ.get('JOBS', '5')), maxtasksperchild=1) as pool:
      lines = pool.map(run, tasks, chunksize=1)
   write(os.path.join(outDir, 'model_r15.jsonl.gz'), lines[:n], lambda v: v in KEEP_JSON)
   write(os.path.join(outDir, 'model_r15_boundary.jsonl.gz'), lines[n:], lambda v: True)
   print(n, 'cases,', len(lines) - n, 'boundary cases,', sum('"error": ' in l for l in lines), 'input errors')
