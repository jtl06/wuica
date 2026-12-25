#!/usr/bin/env python3
"""Cases for crates/wuica/tests/model_r17.rs: the second and the third wave of model round 17 and the decided rules (ZEN3, ADL-P, ICX), run by
the reference, each case in a new process.

Usage: gen_model_r17_final_cases.py UICA_DIR OUT_DIR     (environment: JOBS, ALARM)
       gen_model_r17_final_cases.py --list OUT_DIR       the cases without results (needs only `as`)
       gen_model_r17_final_cases.py --sample N UICA_DIR OUT_DIR
          every Nth case; a parameter that this version of the reference does not have is reported and left at its value
Writes OUT_DIR/model_r17_final.jsonl.gz (CASES: each must give another result than with the parameters `against`) and
OUT_DIR/model_r17_final_boundary.jsonl.gz (BOUNDARY: the blocks of every rule on the CPUs that have it, with values next to those of the
configuration, with other options, and on the other CPUs).

The cases use the configurations as they are: `set` is empty in CASES, and `against` switches one rule off (or gives it another value). Only
wuica runs with `against`, so the reference does not need a switch. Rules without a parameter (section "without a parameter") only have
boundary cases."""
import json, os, random, signal, sys
from multiprocessing import Pool

TOOLS = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, TOOLS)
from gen_model_r15_cases import assemble, py
from gen_model_r17_cases import write

LOOP = 'dec r15; jne l'
CODE = {}      # block -> lines
CASES = []     # (variant, base configuration, parameters, parameters that give another result, block, options)
BOUNDARY = []  # (variant, base configuration, parameters, block, options)
R = random.Random(1723)
OPTIONS = [{'alignmentOffset': 7}, {'alignmentOffset': 40}, {'simpleFrontEnd': True}, {'noMicroFusion': True}, {'noMacroFusion': True},
           {'initPolicy': 'same'}, {'initPolicy': 'stack'}, {'minCycles': 1000}]
CPUS = ('ZEN3', 'ADL-P', 'ICX')


def rule(variant, cpus, off, bodies, first=(), near=(), end=LOOP, options=2):
   """The blocks of a rule (name -> 'line; line'; a body that is a pair (text, end) has an end of its own).
   off: the parameters that switch it off, one dict, or one per CPU; first: the blocks of CASES: 'block' or 'CPU:block';
   near: parameters for the boundary cases (one dict per case, or 'CPU': [dicts])"""
   cpus = cpus.split()
   for name, body in bodies.items():
      body, e = body if isinstance(body, tuple) else (body, end)
      name = variant + '_' + name
      assert name not in CODE, name
      CODE[name] = [l.strip() for l in (body + ('; ' + e if e else '')).split(';')]
   for f in first:
      cpu, _, f = f.rpartition(':')
      for c in [cpu] if cpu else cpus:
         CASES.append((variant, c, {}, off[c] if c in off else off, variant + '_' + f, {}))
   for nth, name in enumerate(bodies):
      for c in cpus:
         values = list(near.get(c, ()) if isinstance(near, dict) else near)
         # at most 4 of the values per block, the next ones for the next block
         for p in [{}, *(values if len(values) <= 4 else [values[(4 * nth + i) % len(values)] for i in range(4)])]:
            BOUNDARY.append((variant, c, p, variant + '_' + name, {}))
         for o in R.sample(OPTIONS, options):
            BOUNDARY.append((variant + '-options', c, {}, variant + '_' + name, o))


def seq(n, f):
   """n lines"""
   return '; '.join(f(i) for i in range(n))


DEST = ['rbx', 'rbp', 'r12', 'r13', 'rax', 'rdx', 'r8', 'r9']
alu = lambda n: seq(n, lambda i: 'lea %s, [r14+%d]' % (DEST[i % 8], i + 1))
load = lambda n, d=0: seq(n, lambda i: 'mov %s, [rsi+%d]' % (DEST[i % 8], 8 * i + d))
store = lambda n, d=0: seq(n, lambda i: 'mov [rdi+%d], %s' % (8 * i + d, DEST[i % 8]))
yop = lambda n, k=0: seq(n, lambda i: 'vpaddd ymm%d, ymm14, ymm15' % ((i + k) % 12))
join = lambda *x: '; '.join(i for i in x if i)
each = lambda name, *values: [{name: v} for v in values]
both = lambda a, b: {**a, **b}

# ---------------------------------------------------------------------------------------------------------------------------
# ZEN3: the dispatch group

rule('memops', 'ZEN3', {'memOpsPerGroup': 0}, {
   **{'%s_%d_%d' % (n, k, a): join(f(k), alu(a)) for n, f in (('load', load), ('store', store)) for k, a in ((3, 2), (4, 2), (4, 8), (5, 0), (7, 4))},
   'mixed': join(load(2), store(2), alu(2)), 'mixed2': 'mov [rdi], rax; mov rbx, [rsi]; mov [rdi+8], rbx; mov rcx, [rsi+8]; mov rdx, [rsi+16]; lea r8, [r9+1]',
   'pops': 'pop rbx; pop rbp; pop r12; pop r13; sub rsp, 32', 'rmw': 'add [rdi], rax; add [rdi+8], rbx; mov rcx, [rsi]; mov rdx, [rsi+8]; mov r8, [rsi+16]',
   'late': join(alu(3), load(3), alu(2), load(1)), 'vector': 'vmovdqu [rsi+64], ymm3; mov rdx, [rsi+rdi*8]; pop rbx; lea r9, [rax+rbx*4+8]; movsxd rax, ebx; pop rbx',
   'push_mem': 'push [rsi]; push [rsi+8]; mov rax, [rsi+16]; add rsp, 16', 'micro': 'cmpxchg [rdi], rbx; mov rcx, [rsi]; mov rdx, [rsi+8]; xchg r8, r9',
   'lea_nop': 'nop dword ptr [rax]; nop dword ptr [rax]; prefetcht0 [rsi]; prefetcht0 [rsi+64]; mov rax, [rsi]; mov rbx, [rsi+8]; mov rcx, [rsi+16]',
}, ['load_4_2', 'mixed', 'mixed2', 'vector', 'rmw'], each('memOpsPerGroup', 1, 2, 4))

rule('agu', 'ZEN3', {'aguGroupPort': ''}, {
   'pops': 'pop rbx; pop rbx; pop rbx; pop rbx', 'loads2': load(2), 'loads5': load(5), 'chain': 'mov rax, [rax]; mov rbx, [rsi]; mov rcx, [rsi+8]; mov rdx, [rdx]',
   'stores': join(store(2), load(3)), 'vector': 'vmovdqu ymm1, [rsi]; vmovdqu ymm2, [rsi+32]; mov rax, [rdi]; vmovdqu [rdi+64], ymm3; mov rbx, [rdi+8]',
   'load_ops': 'add rax, [rsi]; imul rbx, [rsi+8]; add rcx, [rsi+16]; add rdx, [rsi+24]; vaddps ymm1, ymm2, [rsi+32]', 'one': 'mov rax, [rsi]; imul rbx, rbx',
   'slow': 'imul rax, rax; mov rbx, [rsi+rax]; mov rcx, [rsi]; mov rdx, [rsi+8]; mov rbp, [rsi+rax*8]; mov r8, [rsi+16]',
}, ['pops', 'loads5', 'load_ops'], each('aguGroupPort', 'g', 'h'))

rule('twoslot', 'ZEN3', {'twoSlotIndexedMem': False}, {
   'rmw_moves': 'add [rdi], rax; add rdi, 8; mov rbx, rcx; mov rdx, rcx; mov r8, rcx', 'inc_moves': 'inc qword ptr [rdi]; add rdi, 8; mov rbx, rcx; mov rdx, rcx; mov r8, rcx',
   **{n: join(*[l] * k, alu(a)) for n, l, k, a in [
      ('cmp', 'cmp rax, [rsi+rcx]', 3, 3), ('add', 'add rax, [rsi+rcx*8]', 1, 7), ('mov64', 'mov rax, [rsi+rcx*8]', 3, 3), ('mov32', 'mov eax, [rsi+rcx*4]', 3, 3),
      ('mov16', 'mov ax, [rsi+rcx*2]', 2, 4), ('mov8', 'mov al, [rsi+rcx]', 2, 4), ('movzx', 'movzx eax, byte ptr [rsi+rcx]', 3, 3), ('movsx', 'movsx eax, byte ptr [rsi+rcx]', 2, 4),
      ('movsxd', 'movsxd rax, dword ptr [rsi+rcx*4]', 2, 4), ('store', 'mov [rdi+rcx*8], rax', 1, 5), ('store_imm', 'mov dword ptr [rdi+rcx*8], 5', 2, 4), ('index_only', 'cmp rax, [rcx*8+64]', 2, 4),
      ('base_only', 'cmp rax, [rsi]', 2, 4), ('rmw_base', 'add [rdi], rax', 1, 5), ('rmw_index', 'add [rdi+rcx], rax', 1, 5), ('inc', 'inc dword ptr [rdi]', 1, 5), ('cmov_base', 'cmovc rax, [rsi]', 2, 4),
      ('cmov_index', 'cmovc rax, [rsi+rcx]', 2, 4), ('setc', 'setc [rdi+rcx]', 2, 4), ('prefetch', 'prefetcht0 [rsi+rcx]', 2, 4), ('nopl', 'nop dword ptr [rax+rax]', 3, 3), ('imul', 'imul rax, [rsi+rcx*8]', 1, 5),
      ('vector', 'vpaddd ymm0, ymm1, [rsi+rcx]', 2, 4), ('vstore', 'vmovdqu [rdi+rcx], ymm1', 1, 5), ('movd', 'movd xmm1, dword ptr [rsi+rcx]', 2, 4), ('popcnt', 'popcnt rax, [rsi+rcx]', 2, 4),
      ('movbe', 'movbe rax, [rsi+rcx]', 2, 4), ('push', 'push [rsi+rcx]', 1, 5), ('test', 'test [rsi+rcx], al', 2, 4), ('cmp_imm', 'cmp dword ptr [rsi+rcx], 5', 2, 4), ('shlx', 'shlx rax, [rsi+rcx], rbx', 2, 4)]},
   'fused': (join(alu(4), 'cmp rax, [rsi+rcx]'), 'jne l'), 'last_slot': join(alu(5), 'cmp rax, [rsi+rcx]', alu(5), 'add [rdi], rbx'),
}, ['cmp', 'add', 'mov16', 'mov8', 'movbe', 'rmw_moves', 'inc_moves', 'cmov_base', 'imul', 'last_slot'], options=1)

rule('loadqueue', 'ZEN3', {'loadQueueSize': 0}, {
   'pops3': 'pop rbx; pop rbx; pop rbx', 'pops7': join(*['pop rbx'] * 7), 'latency': join('imul rax, rax; imul rax, rax; imul rax, rax; mov rbx, [rsi+rax]', load(6)),
   'chain': 'mov rax, [rax]; ' + load(5), 'chain2': 'mov rax, [rax]; mov rax, [rax]; mov rax, [rax]; ' + load(8), 'scaled': 'mov rax, [rax+rcx*8]; ' + load(5, 64),
   'vector': 'vsqrtpd ymm0, ymm0; vpaddd ymm1, ymm2, [rsi]; vpaddd ymm3, ymm2, [rsi+32]; mov rax, [rsi+64]; vmovdqu ymm4, [rsi+96]; movzx ebx, byte ptr [rsi]',
   'stores': 'mov rax, [rax]; mov rbx, [rsi]; mov [rdi], rbx; mov [rdi+8], rbx; mov rcx, [rsi+8]; mov rdx, [rsi+16]', 'micro': 'mov rax, [rax]; mov rbx, [rsi]; bsf rcx, rbx; mov rdx, [rsi+8]; mov rbp, [rsi+16]; mov r8, [rsi+24]',
   'fused': (join('mov rax, [rax]', load(4), 'cmp rbx, [rsi+64]'), 'jne l'), 'fence': join(load(4), 'lfence', load(5)), 'fence2': join(load(1), 'lfence', load(5)), 'split': 'mov rax, [rax]; mov rbx, [rsi+60]; mov rcx, [rsi+124]; mov rdx, [rsi]; mov rbp, [rsi+8]',
}, ['chain2'], [{'loadQueueSize': 43}, {'loadQueueSize': 45}, {'loadQueueSize': 16}, {'loadQueueHold': 0}, {'loadQueueHold': 8}, {'loadQueueHold': 11}, {'loadQueueSize': 8}])
# (a merge uop is a group of its own; ZEN3, the only CPU with this parameter, has none, SKL has)
rule('loadqueue_merge', 'SKL', {}, {'high8_first': join('mov ah, [rsi+64]; mov rbx, rax', load(5)), 'high8_reg': join('add rcx, rdx; mov ah, bl; mov rcx, rax', seq(3, lambda i: 'mov r%d, [rsi+%d]' % (8 + i, 8 * i))), 'high8': join(load(3), 'mov ah, [rsi+64]; mov rbx, rax', load(5)), 'high8_ops': join(load(4), 'add bh, [rsi+64]; mov rcx, rbx; mov rdx, [rsi+72]; mov r8, [rsi+80]')}, (), [{'loadQueueSize': n, 'loadQueueHold': 9} for n in (6, 7, 8, 12)])

# ---------------------------------------------------------------------------------------------------------------------------
# ZEN3: microcode

MICRO = {'shld': 'shld rax, rbx, 5', 'shrd_cl': 'shrd rax, rbx, cl', 'shld_mem': 'shld [rdi], rbx, 5', 'bsf': 'bsf r8, r9', 'bsf16': 'bsf r8w, r9w', 'bsf_mem': 'bsf r8, [rsi]', 'bsr': 'bsr r8, r9',
         'bsr32m': 'bsr r8d, [rsi]', 'cmpxchg': 'cmpxchg r8, r9', 'cmpxchg8': 'cmpxchg r8b, r9b', 'cmpxchg_mem': 'cmpxchg [rdi], r9', 'bts_mem': 'bts [rdi], r9', 'bts_imm': 'bts qword ptr [rdi], 3', 'btr32': 'btr [rdi], r9d',
         'dppd': 'dppd xmm1, xmm2, 0x31', 'dpps': 'vdpps ymm1, ymm2, ymm3, 0x71', 'dpps_mem': 'dpps xmm1, [rsi], 0x71', 'rcl': 'rcl rax, cl', 'rcr_imm': 'rcr rax, 5', 'xadd': 'xadd [rdi], rax', 'phadd': 'vphaddd ymm1, ymm2, ymm3',
         'haddps': 'haddps xmm1, xmm2', 'gather': 'vpgatherdd ymm1, [rsi+ymm2*4], ymm3', 'maskmov': 'vpmaskmovd [rdi], ymm1, ymm2', 'cqo_idiv': 'cqo; idiv r10', 'sha': 'sha256msg2 xmm1, xmm2', 'pcmpistri': 'pcmpistri xmm1, xmm2, 5'}
rule('micro', 'ZEN3', {'microcodeDispatch': []}, {
   **{n: join(l, 'add r10, r11') for n, l in MICRO.items()}, **{n + '_mid': join(alu(3), MICRO[n], alu(4)) for n in ('shld', 'bsf', 'bsr', 'bts_mem', 'dppd', 'rcl', 'phadd', 'cmpxchg')},
   **{'%s_%s' % (a, b): join(MICRO[a], MICRO[b]) for a, b in (('shld', 'shld'), ('shld', 'bsr'), ('bsf', 'bsr'), ('shld', 'rcl'), ('rcl', 'shld'), ('bsf', 'phadd'), ('dppd', 'shld_mem'), ('bsr', 'haddps'))},
   'branch': 'shld rax, rbx, 5; test r8, r8; je 1f; 1: bsr r9, r10; ' + alu(2), 'apart': join(MICRO['shld'], 'popcnt r8, r9', MICRO['shld'], alu(2), MICRO['bsf'], alu(6)),
   'long': join(alu(36), MICRO['shld_mem'], MICRO['bts_mem'], MICRO['bsf_mem'], alu(40)),
}, ['shrd_cl', 'bsr', 'shld_mem', 'bts_mem', 'dppd', 'dpps', 'bsf_bsr'], [{'microcodeOps': 1}, {'microcodeWidth': 6}, {'microcodeAlone': False},
                                                                                          {'opCacheSets': 1}, {'microcodeDispatch': [[['SHLD (R', 'RCL ('], 2, 3], [['BSR ('], 1, 0]]}], options=1)
rule('alone', 'ZEN3', {'microcodeAlone': False}, {
   **{n: join(MICRO[n], alu(5)) for n in ('rcl', 'rcr_imm', 'phadd', 'haddps', 'xadd', 'gather', 'cmpxchg_mem', 'sha', 'shld', 'bsf_mem')}, **{n + '_2': join(MICRO[n], MICRO[n], 'add r10, r11') for n in ('rcl', 'phadd', 'haddps', 'shld', 'shrd_cl')},
   'shld_popcnt': 'shld rax, rbx, 5; popcnt rax, rbx; shld rax, rbx, 5', 'two_ops': 'vinserti128 ymm1, ymm2, [rsi], 1; xchg r8, r9; mul r11; ' + alu(2), 'three': 'mulx r8, r9, [rsi]; push [rsi]; pop [rdi]; ' + alu(3),
}, ['phadd_2', 'haddps_2'], [{'microcodeOps': 1}, {'microcodeOps': 3}, {'microcodeWidth': 2}, {'opCacheSets': 1}])

rule('covers', 'ZEN3', {'aluSlotMicrocodeCovers': False}, {
   'mulx_bsr': 'mulx r8, r9, r10; mulx r8, r9, r10; bsr rax, rbx; ' + seq(7, lambda i: 'add %s, 1' % ['r11', 'r12', 'r13', 'r14', 'rbp', 'rsi', 'rdi'][i]),
   **{'%s_%d_%s_%d' % (m[:4].strip(), n, u, a): join(*[m] * n, MICRO[u], alu(a)) for m, n, u, a in [
      ('mulx r8, r9, r10', 1, 'bsf', 7), ('mulx r8, r9, r10', 2, 'bsf', 8), ('mulx r8, r9, r10', 3, 'bsr', 8), ('mul r11', 2, 'bsr', 9), ('movq r8, xmm1', 2, 'bsf', 8), ('movq r8, xmm1', 4, 'bsr', 8), ('mulx r8, r9, r10', 2, 'shld', 8),
      ('mulx r8, r9, r10', 2, 'bts_mem', 8), ('movq r8, xmm1', 3, 'dppd', 8), ('mulx r8, r9, r10', 2, 'rcl', 8)]},
   'both': 'mulx r8, r9, r10; movq rax, xmm1; bsf rcx, rdx; movmskps ebx, xmm2; ' + alu(9), 'move_first': 'movq rax, xmm1; mulx r8, r9, r10; bsr rcx, rdx; mulx r11, r12, r10; ' + alu(9),
}, ['mulx_bsr'], each('microcodeDispatch', [[['BSR ', 'BSF '], 1, 0]], [[['BSR ', 'BSF '], 2, 0]], [[['RCL '], 3, 0]]))

DIV = 'mov rax, [rsi]; div r11; mov [rdi], rax'
rule('carried', 'ZEN3', {'divCarriedRemainder': []}, {
   'alone32': 'div r11d', 'alone64': 'div r11', 'alone16': 'div r11w', 'alone8': 'div r11b', 'idiv': 'idiv r11', 'words': DIV, 'words2': join(DIV, 'mov rax, [rsi+8]; div r11; mov [rdi+8], rax'),
   'words32': 'mov eax, [rsi]; div r11d; mov [rdi], eax', 'zeroed': 'xor edx, edx; mov rax, [rsi]; div r11', 'first_zeroed': 'xor edx, edx; mov rax, [rsi]; div r11; mov rax, [rsi+8]; div r11; mov [rdi], rax',
   'copied': 'mov rax, [rsi]; div r11; mov r9, rdx; mov rax, [rsi+8]; mov rdx, r9; div r11', 'copied32': 'mov eax, [rsi]; div r11d; mov r9d, edx; mov eax, [rsi+8]; mov edx, r9d; div r11d',
   'exchanged': 'mov rax, [rsi]; div r11; xchg rdx, r9; mov rax, [rsi+8]; mov rdx, r9; div r11', 'changed': 'mov rax, [rsi]; div r11; add rdx, 1', 'quotient': 'div r11; mov rdx, rax',
   'mem64': 'mov rax, [rsi]; div qword ptr [rdi]', 'mem32': 'mov eax, [rsi]; div dword ptr [rdi]', 'sizes': 'mov rax, [rsi]; div r11; mov eax, [rsi+8]; div r11d', 'stored': 'div r11; mov [rdi], rdx; mov rax, [rsi]; mov rdx, [rdi]',
   'with_alu': join('mov rax, [rsi]; div r11; mov [rdi], rax', alu(2), 'imul r9, r10'), 'two_chains': 'mov rax, [rsi]; div r11; mov r9, rdx; mov rdx, r8; mov rax, [rsi+8]; div r11; mov r8, rdx; mov rdx, r9', 'cqo': 'cqo; div r11',
}, ['alone32', 'alone64', 'words', 'words2', 'words32', 'copied', 'copied32', 'mem64', 'first_zeroed'], each('divCarriedRemainder', [[['DIV (R64'], 8, 12]], [[['DIV (R64', 'DIV (M64', 'DIV (R32'], 9, 40]]))

# ---------------------------------------------------------------------------------------------------------------------------
# ZEN3: queues, registers, results

SHUF = lambda n, d=1: seq(n, lambda i: 'vpshufb xmm%d, xmm12, xmm13' % (d + i))
rule('fpqueue', 'ZEN3', {'fpSchedulers': []}, {
   'chain3': 'vpshufb xmm2, xmm0, xmm3; vpaddd xmm0, xmm1, xmm2; vpshufb xmm2, xmm0, xmm3', 'sqrt': join('vsqrtpd ymm0, ymm0', yop(9)), 'sqrt_dep': 'vsqrtpd ymm0, ymm0; ' + seq(8, lambda i: 'vaddps ymm%d, ymm0, ymm15' % (i + 1)),
   'sqrt_dep_odd': 'vsqrtpd ymm0, ymm0; add rax, 1; ' + seq(7, lambda i: 'vaddps ymm%d, ymm0, ymm15' % (i + 1)), 'mul_add': seq(6, lambda i: 'vmulps ymm%d, ymm%d, ymm15; vaddps ymm%d, ymm%d, ymm15' % (i, i, i, i)),
   'shuffles': 'mulps xmm0, xmm0; ' + SHUF(6), 'ports': 'vdivps ymm0, ymm0, ymm1; vpmulld ymm2, ymm0, ymm3; vpermq ymm4, ymm0, 0x1b; vpsllvd ymm5, ymm0, ymm3; vandps ymm6, ymm0, ymm3; vaddpd ymm7, ymm0, ymm3; vpsadbw ymm8, ymm0, ymm3',
   'extra_slots': 'vsqrtps ymm0, ymm0; add [rdi], rax; vaddps ymm1, ymm0, ymm2; cmp rax, [rsi+rcx]; vaddps ymm3, ymm0, ymm2; vmulps ymm4, ymm0, ymm2; vpaddd ymm5, ymm0, ymm2', 'stores': 'vdivpd ymm0, ymm0, ymm1; vmovupd [rdi], ymm0; ' + yop(4, 1) + '; vmovupd [rdi+32], ymm2',
   'aes': seq(4, lambda i: 'aesenc xmm%d, xmm15' % i), 'fma': seq(5, lambda i: 'vfmadd231ps ymm%d, ymm12, [rsi+%d]' % (i, 32 * i)), 'cmp': 'vsqrtsd xmm0, xmm0, xmm0; vcomisd xmm0, xmm1; seta al; vpmovmskb ebx, ymm2; vptest ymm3, ymm4; ' + yop(5, 5),
   'elim': 'vsqrtpd ymm0, ymm0; vmovdqa ymm1, ymm0; vpxor ymm2, ymm2, ymm2; ' + seq(6, lambda i: 'vaddps ymm%d, ymm1, ymm2' % (i + 3)),
}, ['chain3', 'shuffles'], each('fpSchedulers', [['kmo', 31], ['lnp', 32]], [['kmo', 32], ['lnp', 16]], [['kmo', 8], ['lnp', 8]]))
rule('gprvec', 'ZEN3', {'gprToVecNoFpEntry': False}, {
   'sha': join(*['sha1rnds4 xmm6, [rdi], 1'] * 2, *['vfmadd231ps ymm4, ymm5, ymm6'] * 2, *['vinserti128 ymm0, ymm1, xmm2, 1'] * 3, *['movd xmm2, eax'] * 2), 'movq': seq(3, lambda i: 'movq xmm%d, rax' % i),
   'waits': 'vsqrtpd ymm0, ymm0; ' + seq(8, lambda i: 'vmovq xmm%d, rax; vpaddd xmm%d, xmm%d, xmm0' % (i + 1, i + 1, i + 1)), 'pinsr': 'vmovq xmm0, rax; vpinsrq xmm1, xmm0, rbx, 1; vmovd xmm2, ecx; vpinsrd xmm3, xmm2, edx, 1; vpinsrw xmm4, xmm3, esi, 2; vpinsrb xmm5, xmm4, edi, 3',
   'cvt': 'vcvtsi2sd xmm1, xmm2, rax; vcvtsi2ss xmm3, xmm2, ebx; vaddsd xmm4, xmm1, xmm3', 'mem': 'vmovq xmm1, [rsi]; vpinsrd xmm2, xmm1, [rsi+8], 1; vcvtsi2sd xmm3, xmm2, qword ptr [rsi+16]; vmovd xmm4, eax',
}, ['sha'], [{'gprToVecOnePerCycle': False}, {'queueBinding': [], 'gprToVecNoFpEntry': True}])
rule('gprvec1', 'ZEN3', {'gprToVecOnePerCycle': False}, {
   'cmov': 'movd xmm2, eax; movd xmm2, eax; cmovb rax, rbx; cmovb rax, rbx', 'pair': 'movq xmm1, rax; movq xmm2, rbx; ' + alu(4), 'three': 'movq xmm1, rax; movq xmm2, rbx; vpinsrq xmm3, xmm1, rcx, 1; ' + alu(6),
   'cvt': 'vcvtsi2sd xmm1, xmm3, rax; movd xmm2, eax; ' + alu(6), 'back': 'movq xmm1, rax; movq rbx, xmm1; movd xmm2, ecx; ' + alu(4), 'apart': join('movd xmm1, eax', alu(5), 'movd xmm2, eax', alu(4)), 'shift': 'movd xmm1, eax; movd xmm2, ebx; shl r8, 3; shr r9, 5; ror r10, 7; ' + alu(2),
}, ['cmov', 'three', 'cvt', 'shift'])
rule('regmap', 'ZEN3', {'vecRegMap': False}, {
   'load': 'movdqu xmm0, [rsi]', 'sqrt_ops': join('vsqrtpd ymm0, ymm0; vsqrtpd ymm0, ymm0', yop(10, 1)), 'sqrt_loads': 'vsqrtpd ymm0, ymm0; vsqrtpd ymm0, ymm0; ' + seq(10, lambda i: 'vmovdqu ymm%d, [rsi+%d]' % (i + 1, 32 * i)),
   'moves': 'vsqrtpd ymm0, ymm0; vsqrtpd ymm0, ymm0; ' + seq(5, lambda i: 'vpaddd ymm%d, ymm14, ymm15; vmovdqa ymm%d, ymm%d' % (i + 1, i + 7, i + 1)), 'zeros': 'vsqrtpd ymm0, ymm0; vsqrtpd ymm0, ymm0; ' + seq(5, lambda i: 'vpaddd ymm%d, ymm14, ymm15; vpxor xmm%d, xmm%d, xmm%d' % (i + 1, i + 1, i + 1, i + 1)),
   'two_ops': 'vsqrtpd ymm0, ymm0; vsqrtpd ymm0, ymm0; ' + seq(5, lambda i: 'vphaddd xmm%d, xmm14, xmm15; vinserti128 ymm%d, ymm14, [rsi], 1' % (i + 1, i + 6)), 'no_result': 'vsqrtpd ymm0, ymm0; vsqrtpd ymm0, ymm0; vptest ymm1, ymm2; vpmovmskb eax, ymm3; vmovdqu [rdi], ymm4; ' + yop(6, 5),
   'exchange': 'vsqrtpd ymm0, ymm0; vsqrtpd ymm0, ymm0; vmovdqa ymm1, ymm2; vmovdqa ymm2, ymm3; vmovdqa ymm3, ymm1; ' + yop(6, 4), 'self': 'vsqrtpd ymm0, ymm0; vsqrtpd ymm0, ymm0; vmovdqa ymm1, ymm1; vpcmpeqd ymm2, ymm2, ymm2; ' + yop(8, 3),
   'same_reg': 'vsqrtpd ymm0, ymm0; vsqrtpd ymm0, ymm0; ' + join(*['vpaddd ymm1, ymm14, ymm15'] * 10), 'gather': 'vsqrtpd ymm0, ymm0; vpcmpeqd ymm3, ymm3, ymm3; vpgatherdd ymm1, [rsi+ymm2*4], ymm3; ' + yop(4, 5), 'legacy': 'sqrtpd xmm0, xmm0; sqrtpd xmm0, xmm0; ' + seq(8, lambda i: 'paddd xmm%d, xmm14' % (i + 1)),
}, ['two_ops'], [{'vecRegFileSize': n} for n in (60, 100, 155, 157)] + [{'vecRegFreeDelay': n} for n in (0, 5, 7)])
rule('sameregs', 'ZEN3', {'gmZeroIdiomNoPort': []}, {
   **{n: join(l, 'vpaddd ymm1, ymm1, ymm4; vpaddd ymm5, ymm5, ymm4; vpaddd ymm6, ymm6, ymm4') for n, l in {
      'other_dest': 'vpxor ymm1, ymm2, ymm2', 'same': 'vpxor ymm1, ymm1, ymm1', 'dest_first': 'vpxor ymm1, ymm1, ymm2', 'andn': 'vpandn ymm1, ymm3, ymm3', 'sub': 'vpsubq xmm1, xmm3, xmm3', 'gt': 'vpcmpgtd ymm1, ymm3, ymm3', 'eq': 'vpcmpeqd ymm1, ymm3, ymm3',
      'mem': 'vpxor ymm1, ymm1, [rsi]', 'legacy': 'pxor xmm1, xmm1', 'legacy_gt': 'pcmpgtq xmm1, xmm1', 'xorps': 'vxorps ymm1, ymm3, ymm3', 'subs': 'vpsubsb ymm1, ymm3, ymm3', 'por': 'vpor ymm1, ymm3, ymm3', 'different': 'vpxor ymm1, ymm2, ymm3'}.items()},
}, ['other_dest', 'andn', 'sub', 'gt', 'xorps'])  # (not without vecRegMap: wuica then has the idioms of the models before it, which the reference no longer has)
rule('queues', 'ZEN3', {'queueBinding': []}, {
   'cmp_add': 'cmp rax, [rsi+rdi]; add rdi, 1', 'alu4': alu(4), 'alu5': alu(5), 'alu7': alu(7), 'shifts': 'shl rax, 3; shr rbx, 5; ror rcx, 7; lea rdx, [rax+rbx]; add r8, r9', 'chains': 'imul rax, rax; add rax, rbx; imul rcx, rcx; add rcx, rbx; add r8, rcx; add r9, rax',
   'slow': join('imul rax, rax; imul rax, rax; imul rax, rax', seq(7, lambda i: 'lea %s, [rax+%d]' % (DEST[i % 4], i))), 'stores': join(store(2), alu(4)), 'load_ops': 'add rax, [rsi]; add rbx, [rsi+8]; sub rcx, [rsi+16]; xor rdx, rdx; add r8, r9', 'muls': 'imul rax, rbx; imul rcx, rbx; imul rdx, rbx; popcnt r8, r9',
   'branches': 'test rax, rax; je 1f; 1: add rbx, 1; test rcx, rcx; jne 2f; 2: add rdx, 1', 'cmovs': 'cmovc rax, rbx; cmovnc rcx, rbx; setc dl; adc r8, r9; sbb r10, r9', 'wide': join('mov rax, [rax]', alu(8), store(1), 'shl r10, 3; add r11, r10'),
   'full': join('mov rax, [rax]; mov rax, [rax]; mov rax, [rax]', seq(9, lambda i: 'add %s, rax' % DEST[i % 4])), 'moves': 'movq rax, xmm1; pextrd ebx, xmm2, 1; movmskps ecx, xmm3; ' + alu(4), 'none': 'nop; mov rax, rbx; xor ecx, ecx; vpaddd ymm1, ymm2, ymm3',
}, ['cmp_add', 'chains', 'full'], [{'queueBinding': v} for v in ([1, 3, 24], [2, 3, 24], [4, 3, 24], [3, 0, 24], [3, 2, 24], [3, 5, 24], [3, 3, 23], [3, 3, 6])])
rule('result', 'ZEN3', {'wbFirstResult': False}, {
   'shl_mul': 'shl eax, 5; mul qword ptr [rbp+rcx*8]', 'mulx': 'mulx r8, r9, r10; shl rax, 3; shr rbx, 5; popcnt rcx, rdx', 'imul_shifts': 'imul rax, rbx; shl rcx, 3; shr rdx, 5; ror r8, 7', 'imul_wide': 'imul r11; shl rcx, 3; shr r8, 5', 'mul_dep': 'mul r11; shl rax, 1; shr rdx, 1',
   'mix': 'imul rax, rbx; bzhi rcx, r8, r9; tzcnt rdx, r8; pdep r10, r11, r12; rorx r13, r14, 7', 'flags': 'imul rax, rbx; test rcx, rcx; seto dl; shl r8, 1; bt r9, 3',
}, ['mul_dep'], [{'wbConflictPorts': ''}, {'wbConflictPorts': 'bc'}, {'wbConflictPorts': 'abcd'}] + each('wbMaxOvertakes', None, 0, 3, 5))
rule('nosync', 'ZEN3', {'noStackSyncUops': False}, {
   'push_mov': 'push r12; mov r9, rsp; pop r12; mov r8, rsp', 'push_load': 'push rax; mov rbx, [rsp+8]; pop rcx; add rbx, 1; lea rdx, [rsp+16]', 'call': 'call 1f; 1: add rsp, 8', 'leave': 'push rbp; mov rbp, rsp; pop rax; push rbx; mov rsp, rbp; pop rbp', 'sub': 'push rax; push rbx; add rsp, 16',
}, ['push_mov', 'call', 'sub'])
rule('fusedports', 'ZEN3', {'fusedALUBranchPorts': None}, {
   'sub': (alu(3), 'sub r15, 1; jne l'), 'and': join(alu(2), 'and rax, rbx; je 1f; 1: add rcx, 1'), 'add_mem': 'add rax, [rsi]; jo 1f; 1: inc rbx; js 2f; 2: ' + alu(3), 'cmp': 'cmp rax, rbx; je 1f; 1: test rcx, rcx; js 2f; 2: ' + alu(4), 'xor': 'xor rax, rbx; je 1f; 1: or rcx, rdx; je 2f; 2: ' + alu(3),
}, ['add_mem', 'xor'], each('fusedALUBranchPorts', 'ad', 'abcdq', 'd'))

# ---------------------------------------------------------------------------------------------------------------------------
# ZEN3: stores and the loads that read them

rule('commit', 'ZEN3', {'storeCommitBlocksLoads': False}, {
   'xor': 'xor [rcx+rax*8], rdx',
   **{'%s_%d_%d' % (n, k, s): join(load(k), *['mov [rdi+rcx+%d], %s' % (i * s, r) for i in range(1 + (k == 4))], 'add rcx, %d' % (s * (1 + (k == 4)))) for n, r, s in (('byte', 'al', 1), ('dword', 'eax', 4), ('qword', 'rax', 8)) for k in (0, 2, 4, 6)},
   'copied_pointer': 'mov [rdi], al; mov [r8+1], bl; mov [r8+128], cl; add rdi, [rsi]; mov r8, rdi; mov rdx, [rsi+8]; mov r9, [rsi+16]; add rsi, 8', 'two_tables': 'mov rax, [rsi]; mov [rdi+rax], bl; mov rcx, [rsi+8]; mov [r10+rcx], bl; mov rdx, [rsi+16]; add rsi, 24', 'two_streams': 'mov [rdi+rcx], al; mov [r10+rcx], bl; mov rdx, [rsi]; mov r8, [rsi+8]; mov r9, [rsi+16]; add rcx, 1', 'back': 'mov [rdi+rcx], ax; mov rdx, [rsi]; mov r8, [rsi+8]; mov r9, [rsi+16]; sub rcx, 2', 'gaps': 'mov [rdi], rax; mov [rdi+16], rbx; mov rdx, [rsi]; mov r8, [rsi+8]; add rdi, 32',
   'wide': 'vmovdqu [rdi], ymm0; vmovdqu ymm1, [rsi]; vmovdqu ymm2, [rsi+32]; vmovdqu ymm3, [rsi+64]; add rdi, 32; add rsi, 96', 'half': 'vmovdqu [rdi], xmm0; vmovdqu ymm1, [rsi]; vmovdqu ymm2, [rsi+32]; vmovdqu ymm3, [rsi+64]; add rdi, 16', 'partial_then_full': 'mov [rdi], al; mov [rdi+32], rax; mov [rdi+40], rax; mov rdx, [rsi]; mov r8, [rsi+8]; add rdi, 64',
}, ['two_streams'], [{'storeCommitRule': v} for v in ([32, 4, 5, 3], [32, 8, 5, 4], [64, 4, 5, 4], [32, 4, 4, 4])])

APPEND = {
   'byte': 'movzx eax, byte ptr [rsi]; or rax, rdx; mov [rsi], rax; add rsi, [rdi+0xa00]', 'dword': 'mov eax, [rsi]; or rax, rdx; mov [rsi], rax; add rsi, [rdi]', 'qword': 'mov rax, [rsi]; or rax, rdx; mov [rsi], rax; add rsi, [rdi]',
   'load_reg': 'movzx eax, byte ptr [rsi]; or rax, rdx; mov [rsi], rax; mov ecx, [rdi]; add rsi, rcx; add rdi, 4', 'shifted': 'movzx eax, byte ptr [rsi]; mov rcx, [rdi]; shlx rdx, rdx, rcx; or rax, rdx; mov [rsi], rax; shr rcx, 3; add rsi, rcx; add rdi, 8',
   'narrow_store': 'mov rax, [rsi]; or rax, rdx; mov [rsi], eax; add rsi, [rdi]', 'not_merged': 'movzx eax, byte ptr [rsi]; add r8, rax; mov [rsi], rdx; add rsi, [rdi]', 'constant': 'movzx eax, byte ptr [rsi]; or rax, rdx; mov [rsi], rax; add rsi, 5',
   'between': 'movzx r12d, byte ptr [rsi]; or r12, r13; mov [rsi], r13; mov [rsi], r12; mov r10, [rdi]; add rsi, r10', 'beside': 'movzx eax, byte ptr [rsi]; or rax, rdx; mov [rsi], rax; mov [rsi+8], rbx; add rsi, [rdi]',
   'beside_first': 'movzx eax, byte ptr [rsi]; or rax, rdx; mov [rsi+8], rbx; mov [rsi], rax; add rsi, [rdi]', 'other_stream': 'movzx eax, byte ptr [rsi]; or rax, rdx; mov [rsi], rax; mov [r9], rbx; add r9, 8; add rsi, [rdi]',
   'twice': 'mov [rsi], r14; movzx r12d, byte ptr [rsi]; add r15, r12; mov [rsi], r15; movzx r10d, byte ptr [rdi]; add rsi, r10; movzx r12d, byte ptr [rsi]; add r15, r12; mov [rsi], r15; movzx r10d, byte ptr [rdi]; add rsi, r10',
   'again': 'movzx r12d, byte ptr [rsi]; or r12, r13; mov [rsi], r12; mov [rsi], r12; mov r10, [rdi]; add rsi, r10', 'record': 'movzx eax, byte ptr [rsi]; mov [rsi], rax; add rsi, rax', 'multiplied': 'movzx eax, byte ptr [rsi]; or rax, rdx; mov [rsi], rax; imul rsi, rcx',
   'steps': 'movzx eax, byte ptr [rsi+rcx*8]; or rax, rdx; mov [rsi+rcx*8], rax; add rcx, [rdi]',
   'offset': 'movzx eax, byte ptr [rsi+4]; or rax, rdx; mov [rsi+4], rax; add rsi, [rdi]', 'indexed': 'movzx eax, byte ptr [rsi+rcx]; or rax, rdx; mov [rsi+rcx], rax; add rcx, [rdi]', 'xmm': 'movd xmm0, dword ptr [rsi]; por xmm0, xmm1; movdqu [rsi], xmm0; add rsi, [rdi]',
   'lea': 'movzx eax, byte ptr [rsi]; or rax, rdx; mov [rsi], rax; mov ecx, [rdi]; lea rsi, [rsi+rcx]', 'late_load': 'movzx eax, byte ptr [rsi]; or rax, rdx; mov [rsi], rax; add rsi, [rdi]; mov rbx, [rsi]', 'rmw': 'or qword ptr [rsi], rdx; add rsi, [rdi]'}
rule('append', 'ZEN3 ADL-P', {'storeForwardAppend': False}, APPEND, ['byte', 'load_reg', 'dword', 'between', 'lea', 'offset'], {'ZEN3': [{'storeWriteBuffer': None}], 'ADL-P': [{'storeForwardFailCommit': None}]}, options=1)

NARROW = {
   'xor': 'xor [rcx+rax*8], rdx', 'byte_qword': 'mov [rsi], al; mov rbx, [rsi]', 'byte_qword_dep': 'mov [rsi], al; mov rax, [rsi]; imul rax, rax', 'dwords_qword': 'mov [rsi], eax; mov [rsi+4], ebx; mov rcx, [rsi]', 'dwords_dep': 'mov [rsi], eax; mov [rsi+4], ebx; mov rax, [rsi]',
   'qwords_xmm': 'mov [rsi], rax; mov [rsi+8], rbx; movdqu xmm0, [rsi]; movq rax, xmm0', 'xmms_ymm': 'vmovdqu [rsi], xmm0; vmovdqu [rsi+16], xmm1; vmovdqu ymm0, [rsi]', 'two_loads': 'mov [rsi], al; mov rbx, [rsi]; mov rcx, [rsi]; imul rax, rbx',
   'five_loads': 'mov [rsi], al; mov rbx, [rsi]; mov rcx, [rsi]; mov rdx, [rsi]; mov r8, [rsi]; mov r9, [rsi]; imul rax, r9', 'middle': 'mov [rsi+3], al; mov rax, [rsi]', 'other_store': 'mov [rsi], al; mov [rdi], rbx; mov [rdi+64], rbx; mov rax, [rsi]',
   'late': join('mov [rsi], al', *['imul r8, r8'] * 8, 'mov rax, [rsi]'), 'later': join('mov [rsi], al', *['imul r8, r8'] * 14, 'mov rax, [rsi]; add r8, rax'), 'overlap': 'mov [rsi], rax; mov rbx, [rsi+4]; add rax, rbx', 'moving': 'mov [rsi], al; mov rax, [rsi]; add rsi, 8', 'moving_back': 'mov [rsi], eax; mov rax, [rsi-4]; add rsi, 4',
   'moving_ahead': 'mov [rsi+16], eax; mov rax, [rsi]; add rsi, 8', 'line': 'mov [rsi+60], eax; mov [rsi+64], ebx; mov rax, [rsi+60]', 'vector_dep': 'mov [rsi], eax; mov [rsi+4], ebx; movq xmm0, qword ptr [rsi]; movd eax, xmm0', 'rmw_wide': 'add byte ptr [rsi], 1; add qword ptr [rsi], 1',
   'many_stores': join('mov [rsi], al', *['mov [rdi+%d], rbx' % (64 * i) for i in range(6)], 'mov rax, [rsi]'), 'fill': 'mov [rsi], ax; mov [rsi+2], bx; mov [rsi+4], cx; mov [rsi+6], dx; mov rax, [rsi]', 'xmm_byte': 'mov [rsi+1], al; movdqu xmm0, [rsi]; pextrb eax, xmm0, 1'}
# (the load is dispatched later and later; the address stays the same)
LATE = {'ramp_%d' % k: join('mov [rsi], al', *['add rsi, rcx; sub rsi, rcx'] * k, 'mov rax, [rsi]') for k in range(1, 13)}
NARROW.update({'word_byte': 'mov [rsi], bx; mov [rsi], cl; movzx ecx, word ptr [rsi]', 'qword_byte': 'mov [rsi], rax; mov [rsi], cl; mov rax, [rsi]', 'qword_byte2': 'mov [rsi], rax; mov [rsi], cl; mov rdx, [rsi]; imul rcx, rdx', **LATE})
WB = [32, 4, 5, 17, 7, 2, 7, 5]
rule('buffer', 'ZEN3', {'storeWriteBuffer': None}, NARROW, ['byte_qword_dep', 'dwords_dep', 'two_loads', 'five_loads', 'other_store', 'moving_back', 'many_stores'],
     [{'storeWriteBuffer': WB[:i] + [v] + WB[i + 1:]} for i, v in ((0, 64), (1, 8), (2, 2), (3, 16), (4, 6), (5, 0), (6, 8), (7, 0), (7, 6))], options=1)
rule('wide', 'ZEN3', {'wideStoreForwardDelay': 0}, {
   'mixed': 'vmovdqu [rsi+64], ymm3; vmovdqu [rsi+64], ymm3; vpmovmskb eax, ymm0; movsd qword ptr [rsi+rdi*8], xmm7; vfmadd231pd ymm7, ymm5, [rsi+rdi*8]; vandps ymm1, ymm2, ymm3', 'ymm': 'vmovdqu [rsi], ymm0; vmovdqu ymm0, [rsi]; vpaddd ymm0, ymm0, ymm1', 'xmm': 'vmovdqu [rsi], ymm0; vmovdqu xmm0, [rsi]',
   'upper': 'vmovdqu [rsi], ymm0; vmovdqu xmm1, [rsi+16]; vinserti128 ymm0, ymm0, xmm1, 1', 'gpr': 'vmovdqu [rsi], ymm0; mov rax, [rsi]; vmovq xmm0, rax', 'narrow': 'vmovdqu [rsi], xmm0; vmovdqu xmm0, [rsi]', 'load_op': 'vmovdqu [rsi], ymm0; vpaddd ymm0, ymm1, [rsi]',
}, ['xmm', 'upper', 'gpr'], each('wideStoreForwardDelay', 2, 3) + [{'vectorStoreForwardDelay': [2, 4]}])
rule('storedata', 'ZEN3', {'storeDataFinish': None}, {
   'push_mem': 'push qword ptr [rdi]', 'store_chain': 'imul rax, rax; mov [rsi], rax; mov rax, [rsi]', 'full': join('mov rax, [rax]; mov [rsi], rax', alu(8)), 'regs': 'vsqrtpd ymm0, ymm0; vmovupd [rsi], ymm0; ' + yop(9, 1), 'fail': 'mov [rsi], al; mov rax, [rsi]', 'rmw': 'add [rsi], rax; add rax, [rsi]',
}, ['fail'], each('storeDataFinish', 2, 3))

# ---------------------------------------------------------------------------------------------------------------------------
# flags of idioms (three CPUs)

rule('idiom', 'ZEN3 ADL-P ICX', {'idiomWritesFlags': False}, {
   'xor_adc': 'imul r8, r9; xor edx, edx; adc r9, 0', 'sub_adc': 'imul r8, r9; sub edx, edx; adc r9, 0', 'two': 'imul r10, r11; cmp r10, r13; xor r8d, r8d; adc r11, 0', 'three': 'imul r9, r10; add r9, 1; xor r8d, r8d; adc r11, 0; imul r10, r11', 'cmp': 'imul r8, r9; cmp rdx, rdx; adc r9, 0',
   'clc': 'imul r8, r9; clc; adc r9, 0', 'stc': 'imul r8, r9; stc; adc r9, 0', 'sbb': 'imul r8, r9; sbb edx, edx; adc r9, 0', 'pxor': 'imul r8, r9; pxor xmm0, xmm0; adc r9, 0', 'mov': 'imul r8, r9; mov rdx, rbx; adc r9, 0', 'xor8': 'imul r8, r9; xor dl, dl; adc r9, 0', 'xor16': 'imul r8, r9; xor dx, dx; adc r9, 0',
   'test': 'imul r8, r9; test edx, edx; adc r9, 0', 'nop': 'imul r8, r9; nop; adc r9, 0', 'cmov': 'imul r8, r9; xor edx, edx; cmovz r9, r8', 'adox': 'imul r8, r9; xor edx, edx; adox r9, r8; adcx r9, r8',
}, ['xor_adc', 'sub_adc', 'two', 'three', 'ZEN3:cmp', 'ADL-P:clc'])

# ---------------------------------------------------------------------------------------------------------------------------
# ADL-P and ICX: ports, registers and buffers

PORTS = {
   'setb': 'setb al', 'setb2': 'setb al; setc bl; adc rcx, 0', 'alus': alu(3), 'alus7': alu(7), 'shifts': 'shl rax, 3; add rbx, rcx; shr rdx, 5; add r8, r9; add r10, r11', 'vector': 'vpaddd xmm1, xmm2, xmm3; vpand xmm4, xmm5, xmm6; vpshufb xmm7, xmm8, xmm9; add rax, rbx',
   'moves': 'mov rax, rbx; add rcx, rdx; mov r8, rcx; add r9, r10; vmovdqa ymm1, ymm2; vpaddd ymm3, ymm4, ymm5', 'zeros': 'xor eax, eax; add rcx, rdx; vpxor xmm1, xmm1, xmm1; vpaddd ymm3, ymm4, ymm5; sub ebx, ebx; add r8, r9', 'nops': 'nop; add rcx, rdx; nop; add r8, r9; nop; add r10, r11',
   'folded': 'add rax, 1; imul rbx, rax; add rcx, 1; lea rdx, [rcx+rbx]; inc r8; shl r9, 3', 'and_move': 'vpand xmm1, xmm4, xmm7; vmovapd xmm8, xmm6; vpaddd xmm4, xmm4, xmm15; vpmaxub xmm8, xmm9, xmm1', 'stores': 'add rax, rbx; mov [rdi], rax; add rcx, rdx; mov [rdi+8], rcx; imul r8, r9',
   'long': 'xchg rax, rbx; add edx, [r8+r13*4]; xor eax, eax; add edx, [r8+r13*4]; neg rbx; vinserti128 ymm0, ymm1, xmm2, 1; movq rax, xmm0; xchg rax, rbx; mov rax, [rsi]; pshufhw xmm4, xmm0, 0xb1; add edx, [r8+r13*4]; vcmpltps ymm1, ymm2, ymm3',
   'fma': 'vfmadd231ps ymm0, ymm1, ymm2; vaddps ymm3, ymm4, ymm5; vmulps ymm6, ymm7, ymm8; vpermq ymm9, ymm10, 5; add rax, rbx', 'branches': 'test rax, rax; je 1f; 1: add rbx, rcx; add rdx, r8; add r9, r10', 'xchg': 'xchg r8, r9; add rax, rbx; xchg r10, r11; add rcx, rdx'}
rule('rank', 'ADL-P ICX', {'portRankWindow': 0}, PORTS, ['ADL-P:setb', 'ADL-P:long', 'ADL-P:vector', 'and_move'], each('portRankWindow', 1, 3, 4) + each('portRankEliminated', False))
CASES += [('rank-eliminated', c, {}, {'portRankEliminated': False}, 'rank_' + b, {}) for c, b in (('ADL-P', 'and_move'), ('ADL-P', 'long'), ('ICX', 'zeros'))]

SLOW = join(*['imul rcx, rcx'] * 6)
xl = lambda n, op='vpaddd xmm%d, xmm2, [rsi+rdi*8]': seq(n, lambda i: op % (i % 2))
BUFFERS = {
   'indexed_30': join(SLOW, SLOW, xl(30)), 'indexed_50': join(SLOW, SLOW, xl(50)), 'fused_50': join(SLOW, SLOW, xl(50, 'vpaddd xmm%d, xmm2, [rsi]')), 'tests_40': join(SLOW, SLOW, SLOW, *['vptest xmm2, [rsi]; vptest xmm3, [rsi+16]'] * 20), 'ucomi_40': join(SLOW, SLOW, SLOW, *['vucomiss xmm2, [rsi]; vucomiss xmm3, [rsi+4]'] * 20), 'ymm_30': join(SLOW, SLOW, xl(30, 'vpaddd ymm%d, ymm2, [rsi+rdi*8]')), 'moves_50': join(SLOW, xl(50, 'vmovdqu xmm%d, [rsi+rdi*8]')),
   'mulld_30': join(SLOW, SLOW, seq(30, lambda i: 'vpmulld xmm%d, xmm2, xmm3' % (i % 2))), 'hadd_30': join(SLOW, SLOW, seq(30, lambda i: 'vphaddd xmm%d, xmm2, xmm3' % (i % 2))), 'blendv_40': join(SLOW, SLOW, seq(40, lambda i: 'vpblendvb ymm%d, ymm2, ymm3, ymm4' % (i % 2))),
   'masks_40': join(SLOW, SLOW, SLOW, seq(40, lambda i: 'vpcmpeqb k%d, ymm2, ymm3' % (1 + i % 2))), 'flags_30': join(SLOW, SLOW, seq(30, lambda i: 'vptest xmm2, xmm3; vpaddd xmm%d, xmm2, xmm3' % (i % 2))), 'gpr_30': join(SLOW, SLOW, seq(30, lambda i: 'vcvtsi2sd xmm%d, xmm2, rax; vpextrd eax, xmm3, 1' % (i % 2))), 'insert_30': join(SLOW, SLOW, seq(30, lambda i: 'vpinsrd xmm%d, xmm2, [rsi], 1' % (i % 2))),
   'loads_40': join(SLOW, SLOW, load(40)), 'loads_70': join(SLOW, SLOW, load(70)), 'loads_150': join(*['vsqrtpd ymm0, ymm0'] * 5, *[load(8)] * 18, load(6)), 'stores_30': join(SLOW, SLOW, store(30)), 'stores_45': join(SLOW, SLOW, store(45)), 'pops_40': join(SLOW, SLOW, *['pop rbx'] * 40), 'pushes_40': join(SLOW, SLOW, *['push rbx'] * 40), 'rmw_25': join(SLOW, SLOW, seq(25, lambda i: 'add [rdi+%d], rax' % (8 * i))),
   'load_store': join(SLOW, SLOW, seq(20, lambda i: 'mov rax, [rsi+%d]; mov [rdi+%d], rax' % (8 * i, 8 * i))), 'long_load': 'mov rcx, [rcx]; mov rcx, [rcx]; mov rcx, [rcx]; ' + load(37),
   'mixed': 'tzcnt rbx, rax; vpmulld xmm1, xmm0, xmm1; sqrtsd xmm4, xmm1; movdqu [rsi], xmm1; vpmulld xmm1, xmm0, xmm1; lea r9, [rax+rbx*4+8]; movups xmm6, [rsi+8]; vpblendvb ymm0, ymm1, ymm2, ymm3; mov [rsi+rdi*4], edx; vpblendvb ymm0, ymm1, ymm2, ymm3'}
ADL, ICX = {'loadBufferSize': 192, 'storeBufferSize': 112, 'vecRegFileSize': 292}, {'loadBufferSize': 128, 'storeBufferSize': 72, 'vecRegFileSize': 192}
rule('split', 'ADL-P ICX', {'splitLoadAllocatesReg': False}, {k: BUFFERS[k] for k in ('indexed_30', 'indexed_50', 'fused_50', 'tests_40', 'ucomi_40', 'ymm_30', 'moves_50', 'insert_30')}, ['ADL-P:indexed_30', 'ADL-P:ymm_30', 'ICX:indexed_50'], {c: [{'vecRegFileSize': n}, {'vecRegFileSize': 80}, {'vecRegFileSize': 80, 'splitLoadAllocatesReg': False}] for c, n in (('ADL-P', 291), ('ICX', 193))}, options=1)
rule('internal', 'ADL-P ICX', {'internalUopAllocatesReg': False}, {k: BUFFERS[k] for k in ('mulld_30', 'hadd_30', 'blendv_40', 'masks_40', 'flags_30', 'gpr_30', 'mixed')}, ['ICX:hadd_30'], [{'vecRegFileSize': 80}, {'vecRegFileSize': 80, 'internalUopAllocatesReg': False}], options=1)
rule('loadbuffer', 'ADL-P ICX', {'loadBufferSize': None}, {k: BUFFERS[k] for k in ('loads_40', 'loads_70', 'loads_150', 'pops_40', 'rmw_25', 'load_store', 'long_load')}, ['ADL-P:loads_70', 'ADL-P:long_load'], {c: each('loadBufferSize', 30, 61, v['loadBufferSize'] - 1, v['loadBufferSize'] + 1) for c, v in (('ADL-P', ADL), ('ICX', ICX))}, options=1)
rule('storebuffer', 'ADL-P ICX', {'storeBufferSize': None}, {k: BUFFERS[k] for k in ('stores_30', 'stores_45', 'pushes_40')}, [], {c: each('storeBufferSize', 20, v['storeBufferSize'] - 1, v['storeBufferSize'] + 1) for c, v in (('ADL-P', ADL), ('ICX', ICX))}, options=1)

RESULTS = {
   'ucomiss': 'ucomiss xmm0, xmm6; nop', 'mulx2': 'add rdi, 1; add rdi, 1; mulx r12, r13, r14; mulx r12, r13, r14', 'movmsk': 'movmskps eax, xmm1', 'mul': 'mul r11; add rbx, rcx; add r8, r9; add r10, rbx', 'imul_cmp': 'imul rax, rbx; cmp rcx, rdx; cmp r8, r9; test r10, r11; add rsi, rdi',
   'imul_lea': 'imul rax, rbx; lea rcx, [rdx+r8]; add r9, r10; sub r11, r12; xor r13, r14', 'popcnt_test': 'popcnt rax, rbx; test rcx, rcx; test rdx, rdx; sub r8, r9', 'imul_vec': 'imul rax, rbx; vpaddd xmm1, xmm2, xmm3; vptest xmm4, xmm5; pmovmskb ecx, xmm6', 'cmp_mem': 'imul rax, rbx; cmp rcx, [rsi]; cmp rdx, [rsi+8]; add r8, r9',
   'jumps': 'imul rax, rbx; test rcx, rcx; je 1f; 1: add rdx, r8; test r9, r9; js 2f; 2: add r10, r11', 'store': 'imul rax, rbx; mov [rdi], rax; add [rdi+8], rcx; add rdx, r8', 'chain': 'imul rax, rax; add rax, rbx; imul rcx, rcx; add rcx, rbx; add r8, rcx'}
rule('writeback', 'ICX', {'wbFlags': False}, RESULTS, ['popcnt_test', 'imul_cmp', 'store'], [{'wbFirstResult': False}, {'wbNoLoopBranch': False}, {'wbConflictPorts': '1'}, {'wbMaxOvertakes': 3}, {'wbMaxOvertakes': None}])
CASES += [('writeback-first', 'ICX', {}, {'wbFirstResult': False}, 'divider_imuls', {}), ('writeback-branch', 'ICX', {}, {'wbNoLoopBranch': False}, 'writeback_movmsk', {}), ('writeback-ports', 'ICX', {}, {'wbConflictPorts': ''}, 'writeback_mul', {})]
rule('writeback1', 'ADL-P', {'wbFirstResult': False}, {k: RESULTS[k] for k in ('mulx2', 'mul', 'imul_lea', 'popcnt_test', 'chain')}, [], [{'wbConflictPorts': '015'}, {'wbMaxOvertakes': 1}])

# ---------------------------------------------------------------------------------------------------------------------------
# ADL-P and ICX: division, multiplies, carries, microcode

rule('divider', 'ADL-P', {'intDividerPort': ''}, {
   'idiv_div': 'idiv r10; bsr r8, r9; divsd xmm3, xmm1; divsd xmm3, xmm1', 'div64': 'xor edx, edx; mov rax, rbx; div r10; imul rcx, rcx', 'div32': 'xor edx, edx; mov eax, ebx; div r10d; imul rcx, r11; popcnt r8, r9', 'div16': 'xor edx, edx; mov eax, ebx; div r10w; imul rcx, r11', 'div8': 'movzx eax, bl; div r10b; imul rcx, r11',
   'two': 'xor edx, edx; mov eax, ebx; div r10d; mov r8d, eax; xor edx, edx; mov eax, ecx; div r10d; imul r8, r9', 'mem': 'xor edx, edx; div dword ptr [rsi]; imul rcx, r11; lzcnt r8, r9', 'imuls': join('xor edx, edx; mov eax, ebx; div r10d', *['imul rcx, r11'] * 6), 'fp': 'cdq; idiv r10d; divss xmm1, xmm2; vsqrtps ymm3, ymm3; imul rcx, r11',
}, ['idiv_div', 'imuls'], each('intDividerPortCycles', 1, 3, 6))  # (not another intDividerPort: the tables have the divider uop on port 1)
rule('dividersize', 'ICX', {'intDividerPortCyclesBySize': []}, {
   'mulld': 'vpmulld xmm1, xmm0, xmm1; idiv r10; vpmulld xmm1, xmm0, xmm1', **{'%s_%s' % (n, k): join(l, u) for n, l in (('64', 'xor edx, edx; div r10'), ('32', 'xor edx, edx; div r10d'), ('16', 'xor edx, edx; div r10w'), ('8', 'movzx eax, bl; div r10b'), ('m64', 'xor edx, edx; div qword ptr [rsi]')) for k, u in (('imul', 'imul rcx, r11; imul r8, r11; popcnt r9, r11'), ('vector', yop(5)))},
}, ['mulld'], each('intDividerPortCyclesBySize', [1, 1, 1], [0, 1, 2], [0, 0, 4], [3, 0, 0]))
rule('mulhigh', 'ICX', {'mulHighSecondUop': False}, {
   'mulx_shld': 'mulx r12, r13, r14; shld rax, rbx, 5; add rbx, 5; mulx r12, r13, r14; add rbx, 5; add rbx, 5', 'high_chain': 'mulx rdx, rax, rbx', 'low_chain': 'mulx rax, rdx, rbx', 'mul_high': 'mul rbx; mov rax, rdx', 'mul_low': 'mul rbx', 'mul32': 'mul ebx; mov eax, edx', 'imul': 'imul rbx; add rax, rdx', 'mem': 'mulx r8, r9, [rsi]; add rdx, r8',
   'carry': 'mulx r8, r9, [rsi]; adc r9, r10; mov [rdi], r9; mov r10, r8; adc rax, 0; vpermq ymm1, ymm2, 5', 'shuffles': 'mulx r8, r9, r10; vpshufb xmm1, xmm2, xmm3; vpshufb xmm4, xmm5, xmm6; imul rax, rbx', 'mul16': 'mul bx; add ax, dx', 'mulx32': 'mulx r8d, r9d, r10d; add edx, r8d',
}, ['mulx_shld', 'carry'])
rule('carry', 'ICX', {'adcMemLateCarry': False}, {
   'sbb2': 'add edi, edx; sar rdi, 2; sbb [rsi+rdi*8+8], r8; sbb [rsi+rdi*8+8], r8', 'adc': 'adc [rsi], rax', 'adc_chain': 'adc [rsi], rax; adc [rsi+8], rbx; adc [rsi+16], rcx', 'adc_imm': 'adc qword ptr [rsi], 1', 'adc32': 'adc [rsi], eax; adc [rsi+4], ebx', 'adc8': 'adc [rsi], al', 'adc_high': 'adc [rsi], ah; setc ah', 'sbb_high': 'adc bl, bl; sbb [rsi], bh; setc bh', 'late': 'imul rax, rax; adc [rsi], rax; setc bl', 'late_carry': 'imul rax, rax; adc [rsi], rbx',
   'load': 'adc rax, [rsi]; sbb rbx, [rsi+8]', 'moving': 'mov rax, [rdi]; adc [rsi], rax; lea rdi, [rdi+8]; lea rsi, [rsi+8]', 'indexed': 'mov rax, [rdi+rcx*8]; sbb [rsi+rcx*8], rax; lea rcx, [rcx+1]',
}, ['sbb2', 'adc_chain', 'late'])
rule('odd', 'ICX', {'microcodeAfterOddCycles': False}, {
   'test': 'test r15, r15; vpconflictd ymm1, ymm12', **{'alu_%d' % n: join(alu(n), 'vpconflictd ymm1, ymm12') for n in (0, 1, 3, 4, 5, 8, 9, 14)}, **{'split_%d' % n: join(alu(n), 'vpconflictd ymm1, ymm12', alu(9 - n)) for n in (2, 4, 7)}, 'two': join('vpconflictd ymm1, ymm12; vpconflictd xmm2, xmm3', alu(3)), 'cpu': join('sha256msg1 xmm1, xmm2', alu(2), 'rcl rax, cl', alu(3)),
}, ['test', 'alu_4', 'alu_5'])
SHA = {'msg1': 'sha256msg1 xmm2, xmm13', 'msg1_mem': 'sha256msg1 xmm2, [rsi]', 'msg2': 'sha256msg2 xmm2, xmm13', 'msg2_mem': 'sha256msg2 xmm2, [rsi]', 'sha1msg2_mem': 'sha1msg2 xmm2, [rsi]', 'sha1msg2': 'sha1msg2 xmm2, xmm3', 'keygen': 'aeskeygenassist xmm1, xmm2, 1', 'vkeygen_mem': 'vaeskeygenassist xmm1, [rsi], 1'}
rule('extracycles', 'ADL-P ICX', {'microcodeExtraCycles': []}, {
   **SHA, **{n + '_alu': join(alu(3), SHA[n], alu(6)) for n in ('msg1', 'msg2_mem', 'keygen')}, 'follows': 'sha256msg1 xmm2, xmm3; sha256msg2 xmm4, xmm5; aeskeygenassist xmm1, xmm6, 1', 'twice': 'aeskeygenassist xmm1, xmm2, 1; pxor xmm3, xmm1; aeskeygenassist xmm4, xmm3, 2', 'decoded': join('aeskeygenassist xmm1, xmm2, 1', *['nop word ptr [rax+rax+0x1000]'] * 4, 'mov ax, 0x1234'),
   **{n + '_unrolled': (join(SHA[n], alu(5)), '') for n in ('keygen', 'msg1', 'msg2_mem')},
}, ['ICX:msg1', 'ICX:msg1_mem', 'ICX:msg2_mem', 'keygen', 'vkeygen_mem', 'ADL-P:follows'], {'ADL-P': [{'microcodeExtraCycles': [['AESKEYGENASSIST', 7, 6]]}], 'ICX': [{'microcodeExtraCycles': [['SHA256MSG1 (XMM, XMM', 1, 0]]}]})
rule('branchcycle', 'ADL-P', {'dsbTakenBranchEndsCycle': False}, {
   'sha': 'rol eax, 7; sha256msg1 xmm2, xmm13; rol eax, 7', **{'alu_%d' % n: join(alu(n), SHA['msg1']) for n in (1, 2, 5, 7, 12)}, 'jump': join(SHA['msg1'], alu(2), 'jmp 1f; 1:', alu(3)), 'no_micro': alu(9), 'jumps': join(*['add rax, rbx; jmp 1f; 1: add rcx, rdx'] * 50), 'first': join(SHA['msg1'], alu(4)), 'rcl': join('rcl rax, cl', alu(4)), 'jump2': join(alu(2), 'test rax, rax; je 1f; nop; 1: rcl rbx, cl', alu(2)),
}, ['sha', 'alu_1'], [{'LSDEnabled': False}])
rule('shakey', 'ADL-P ICX', {'sharedThroughputKeys': []}, {'both': 'sha256rnds2 xmm1, xmm2; sha1rnds4 xmm3, xmm4, 1', 'both2': 'sha256rnds2 xmm1, xmm2; sha256rnds2 xmm5, xmm6; sha1rnds4 xmm3, xmm4, 1; sha1rnds4 xmm7, xmm8, 2', 'one': 'sha1rnds4 xmm3, xmm4, 1', 'mem': 'sha256rnds2 xmm1, [rsi]; sha1rnds4 xmm3, [rsi+16], 1', 'other': 'sha256rnds2 xmm1, xmm2; sha1msg1 xmm3, xmm4; sha1nexte xmm5, xmm6'}, ['both2'])

# ---------------------------------------------------------------------------------------------------------------------------
# ADL-P: front end and renamer

rule('lsd', 'ADL-P', {'lsdStackAndHigh8': False}, {
   'push': 'shl rdx, 3; push rbx', 'pop': 'pop rax; pop rbx; sub rsp, 16', 'high8': 'mov ah, bl; add rcx, 1', 'high8_read': 'movzx eax, bh; add rcx, 1', 'high8_rmw': 'add ah, 1; add rcx, rax', 'call': 'call 1f; 1: pop rax', 'long': join(*['push rax; pop rbx'] * 5, alu(4)), 'micro': 'push rax; rcl rbx, cl; pop rcx', 'explicit': 'sub rsp, 8; mov [rsp], rax; add rsp, 8',
}, ['push', 'high8_rmw'])
rule('unlaminated', 'ADL-P', {'unlaminatedPerCycle': 0}, {
   'cmp3': 'not rax; cmp rax, [rsi+rdi]; cmp rax, [rsi+rdi]; cmp rax, [rsi+rdi]', **{'n%d_%d' % (n, a): join(*['add rax, [rsi+rdi*8]'] * n, alu(a)) for n, a in ((2, 3), (3, 2), (4, 4), (5, 0))}, 'stores': 'mov [rdi+rcx*8], rax; mov [rdi+rcx*8+8], rbx; vmovdqu [rdi+rcx*8+16], xmm1', 'rmw': 'add [rdi+rcx], rax; add [rdi+rcx+8], rbx; add r8, 1',
   'vector': seq(4, lambda i: 'vpaddd ymm%d, ymm5, [rsi+rcx+%d]' % (i, 32 * i)), 'mixed': 'add rax, [rsi+rcx]; add rbx, [rsi]; add rdx, [rsi+rcx+8]; add r8, [rsi+16]; sub r9, [rsi+rcx+16]',
}, ['cmp3', 'vector'], each('unlaminatedPerCycle', 1, 3))
rule('fusedcompare', 'ADL-P', {'fusedCompareNotUnlaminated': False}, {
   'nops5': (join(*['nop'] * 5, 'cmp rax, [rsi+rdi*8]'), 'jne l'), 'nops4': (join(*['nop'] * 4, 'cmp rax, [rsi+rdi*8]'), 'jne l'), 'test': (join(*['nop'] * 5, 'test [rsi+rdi*8], rax'), 'jne l'), 'not_fused': join(*['nop'] * 4, 'cmp rax, [rsi+rdi*8]; nop; je 1f; 1: nop'), 'add': (join(*['nop'] * 5, 'add rax, [rsi+rdi*8]'), 'jne l'),
   'base': (join(*['nop'] * 5, 'cmp rax, [rsi]'), 'jne l'), 'imm': (join(*['nop'] * 5, 'cmp dword ptr [rsi+rdi*8], 5'), 'jne l'), 'three': 'cmp rax, [rsi+rdi]; je 1f; 1: cmp rbx, [rsi+rdi+8]; je 2f; 2: cmp rcx, [rsi+rdi+16]; je 3f; 3: nop', 'after_store': ('add [rdi+rcx], rax; cmp rbx, [rsi+rcx]', 'jne l'),
}, ['nops5', 'three'])
rule('low4', 'ADL-P', {'movzxLow4NotEliminated': False}, {
   **{'%s_%s' % (a, b): 'movzx %s, %s; movzx %s, %s; movzx %s, %s; movzx %s, %s' % ((a, bb, b, ab) * 2) for a, ab, b, bb in (('r12d', 'r12b', 'esi', 'sil'), ('eax', 'al', 'ebx', 'bl'), ('edi', 'dil', 'ebp', 'bpl'), ('r8d', 'r8b', 'r9d', 'r9b'), ('r13d', 'r13b', 'r14d', 'r14b'), ('eax', 'al', 'r13d', 'r13b'))},
   'high': 'movzx eax, bh; movzx ebx, ah', 'word': 'movzx eax, bx; movzx ebx, ax', 'same': 'movzx r12d, r12b; movzx eax, al', 'spl': 'movzx eax, spl; imul rax, rax', 'dword': 'mov r12d, esi; mov esi, r12d; mov r12d, esi; mov esi, r12d',
}, ['r12d_esi', 'edi_ebp', 'r13d_r14d'])
rule('foldedmove', 'ADL-P', {'foldedNarrowMoveExecutes': False}, {
   'mov32': 'add rax, 1; mov ebx, eax; add rbx, 1; mov eax, ebx; add rax, 1; mov ebx, eax; add rbx, 1; mov eax, ebx', 'mov64': 'add rax, 1; mov rbx, rax; add rbx, 1; mov rax, rbx', 'movzx': 'add rax, 1; movzx ebx, al; add rbx, 1; movzx eax, bl', 'inc': 'inc rax; mov ebx, eax; dec rbx; mov eax, ebx', 'add32': 'add eax, 1; mov ebx, eax; add ebx, 1; mov eax, ebx',
   'lea': 'lea rax, [rbx+8]; mov ebx, eax', 'moved': 'add rax, 1; mov rcx, rax; mov ebx, ecx; add rbx, rcx; mov rax, rbx', 'zero': 'add rax, 0; mov ebx, eax; mov rax, rbx', 'computed': 'add rax, rcx; mov ebx, eax; mov rax, rbx', 'large': 'add rax, 1025; mov ebx, eax; mov rax, rbx',
}, ['mov32', 'movzx', 'inc'])
imm = lambda op: {'%s_%s' % (op[:3], n): join(*[op % v] * 6) for n, v in (('1', '1'), ('1023', '1023'), ('1024', '1024'), ('m1024', '-1024'), ('m1025', '-1025'), ('0', '0'))}
rule('immediate', 'ADL-P', {'renamerImmediateLimit': 0}, {
   **imm('mov rax, %s'), **imm('add rax, %s'), **imm('sub rax, %s'), **imm('lea rax, [rax+%s]'), 'mov32': join(*['mov eax, 5'] * 6), 'mov32_large': join(*['mov eax, 5000'] * 6), 'add32': join(*['add eax, 5'] * 6), 'movabs': join(*['movabs rax, 0x123456789a'] * 3), 'lea_index': join(*['lea rax, [rax+rbx+5]'] * 6), 'lea_large': 'lea rax, [rbx+4096]; imul rax, rax; lea rbx, [rax-1024]',
   'sum': 'add rax, 1000; add rax, 1000; add rax, 1000; mov rbx, [rsi+rax]', 'cmp': join(*['cmp rax, 5'] * 6), 'and': 'and rax, 5; or rbx, 5; mov r8w, 5; mov r9b, 5; mov dword ptr [rsi], 5',
}, ['mov_1', 'mov_1023', 'mov_m1024', 'add_1023', 'add_m1024', 'sub_1023', 'lea_1024', 'lea_m1025', 'sum'], each('renamerImmediateLimit', 1023, 1025, 2048), options=1)
rule('foldeddelay', 'ADL-P', {'foldedDelayInstrs': []}, {n: join('add rax, 1', l) for n, l in {
   'bswap': 'bswap rax', 'bswap32': 'bswap eax', 'bt': 'bt rax, 3; adc rax, 0', 'bts': 'bts rax, 3', 'bzhi': 'bzhi rax, rax, rbx', 'bzhi_index': 'add rbx, 1; bzhi rax, rcx, rbx', 'bextr': 'bextr rax, rax, rbx', 'cqo': 'cqo; add rax, rdx', 'cdq': 'cdq; add rax, rdx', 'movbe': 'movbe [rsi], rax; movbe rax, [rsi]', 'movbe_address': 'movbe rbx, [rsi+rax]; add rax, rbx',
   'movd': 'movd xmm1, eax; movd eax, xmm1', 'movq': 'vmovq xmm1, rax; vmovq rax, xmm1', 'pinsr': 'pinsrq xmm1, rax, 1; movq rax, xmm1', 'cvt': 'cvtsi2sd xmm1, rax; cvttsd2si rax, xmm1', 'shl': 'shl rax, 3', 'lea': 'lea rax, [rax+rbx*2]', 'popcnt': 'popcnt rax, rax', 'andn': 'andn rax, rax, rbx', 'cqo_moved': 'mov rbx, rax; mov rax, rbx; cqo; add rax, rdx'}.items()},
   ['bswap', 'bzhi', 'bextr', 'cqo', 'movbe', 'movd', 'movq', 'pinsr', 'cvt'], each('foldedShiftDelay', 1, 3))
rule('foldedflags', 'ADL-P', {'foldedFlagDelay': 0}, {
   'adc': 'imul r8, r9; add r10, 1; adc r9, 0', 'chain': 'imul r8, r8; add r8, 1; adc r8, 0', 'sub': 'imul r8, r9; sub r10, 1; adc r9, 0', 'inc': 'imul r8, r9; inc r10; adc r9, 0', 'inc_zero': 'imul r8, r9; inc r10; setz al; add r9, rax', 'dec_jump': 'imul r8, r9; add r8, 1; je 1f; 1: add r9, r8', 'lea': 'imul r8, r9; lea r10, [r10+1]; adc r9, 0',
   'self': 'imul r8, r9; add r9, 1; adc r9, 0', 'large': 'imul r8, r9; add r10, 5000; adc r9, 0', 'two': 'add rax, 1; adc rbx, 0; add rax, 1; adc rbx, 0', 'cmov': 'imul r8, r9; add r8, 5; cmovs r9, r8',
}, ['adc', 'sub'], each('foldedFlagDelay', 2))
rule('foldedstore', 'ADL-P', {'foldedStoreDataDelay': 0}, {
   'dword': 'add rax, 1; mov [rsi], eax; movsxd rax, dword ptr [rsi]; imul rax, rax', 'qword': 'add rax, 1; mov [rsi], rax; add rax, [rsi]', 'push': 'add rax, 1; push rax; pop rbx; add rax, rbx', 'indexed': 'add rax, 1; mov [rsi+rcx], rax; movsx rax, word ptr [rsi+rcx]', 'address': 'add rsi, 1; mov [rsi], rax; movzx eax, word ptr [rsi]', 'computed': 'add rax, rbx; mov [rsi], eax; movsxd rax, dword ptr [rsi]',
   'both': 'add rax, 1; mov [rsi], ax; movzx eax, word ptr [rsi]; add rax, 1; mov [rsi+8], al; movsx eax, byte ptr [rsi+8]',
}, ['dword', 'indexed'], each('foldedStoreDataDelay', 2))
RENAMED = {
   'folded32': 'add rax, 1; mov [rsi], rax; mov eax, [rsi]', 'folded64': 'add rax, 1; mov [rsi], rax; mov rax, [rsi]', 'folded_op': 'add rax, 1; mov [rsi], rax; mov rax, rbx; add rax, [rsi]', 'folded_pop': 'add rax, 1; push rax; pop rax', 'folded_movbe': 'add rax, 1; mov [rsi], rax; movbe rax, [rsi]', 'folded_dword': 'add eax, 1; mov [rsi], eax; mov eax, [rsi]',
   'computed': 'imul rax, rax; mov [rsi], rax; mov eax, [rsi]', 'vector': 'movq qword ptr [rsi], xmm0; mov rax, [rsi]; movq xmm0, rax', 'vector32': 'movd dword ptr [rsi], xmm0; mov eax, [rsi]; movd xmm0, eax', 'extracted': 'pextrq [rsi], xmm0, 1; mov rax, [rsi]; pinsrq xmm0, rax, 1', 'vector_vector': 'movq qword ptr [rsi], xmm0; movq xmm0, qword ptr [rsi]', 'gpr_vector': 'mov [rsi], rax; movq xmm0, qword ptr [rsi]; movq rax, xmm0',
   **{'x_' + n: 'mov [rsi], rax; ' + l for n, l in {'movsx': 'movsx rax, byte ptr [rsi]', 'movsxd': 'movsxd rax, dword ptr [rsi]', 'movzx': 'movzx eax, byte ptr [rsi]', 'add': 'add rax, [rsi]', 'adc': 'adc rax, [rsi]', 'cmov': 'cmovc rax, [rsi]', 'andn': 'andn rax, rbx, [rsi]', 'shlx': 'shlx rax, [rsi], rbx', 'mulx': 'mov rdx, rbx; mulx rax, rcx, [rsi]', 'imul': 'imul rax, [rsi]', 'cmp': 'cmp rbx, [rsi]; setc al', 'popcnt': 'popcnt rax, [rsi]', 'lea': 'mov rax, [rsi]; lea rax, [rax+rbx]', 'word': 'mov ax, [rsi]', 'dword': 'mov eax, [rsi]', 'rorx': 'rorx rax, [rsi], 7'}.items()},
   'indexed': 'mov [rsi+rcx*8], rax; mov rax, [rsi+rcx*8]; add rax, rbx', 'indexed_load': 'mov [rsi], rax; mov rax, [rsi+rcx]', 'indexed_load2': 'lea rdi, [rsi+rcx]; mov [rdi], rax; mov rax, [rsi+rcx]; add rax, rbx', 'indexed_store2': 'lea rdi, [rsi+rcx]; mov [rsi+rcx], rax; mov rax, [rdi]; add rax, rbx', 'indexed_rmw': 'add [rsi+rcx*8], rax', 'rmw': 'add [rsi], rax; mov rax, [rsi]', 'rip': 'mov [rip+0x100], r11; mov rbx, [rip+0xf9]; add r11, rbx', 'absolute': 'mov ds:[0x1000], rax; mov rax, ds:[0x1000]'}
rule('renamed', 'ADL-P', {'memRenamingFoldedOnlyMov': False}, RENAMED, ['folded32', 'folded_op'], [{'memRenamingAddressForms': 'all'}, {'memRenamingAddressForms': 'baseDisp'}, {'memRenamingRulesForAll': False}, {'memRenamingExcluded': []}, {'storeForwardEarly': False}], options=1)
CASES += [('renamed-vector', 'ADL-P', {}, {'memRenamingNotFromVector': False}, 'renamed_' + b, {}) for b in ('vector', 'vector32', 'extracted')]
CASES += [('renamed-forms', 'ADL-P', {}, {'memRenamingAddressForms': 'all'}, 'renamed_' + b, {}) for b in ('indexed',)]
CASES += [('renamed-excluded', 'ADL-P', {}, {'memRenamingExcluded': []}, 'renamed_' + b, {}) for b in ('x_movsx', 'x_adc', 'x_cmov', 'x_andn', 'x_shlx', 'x_mulx', 'x_rorx')]
rule('merge', 'ADL-P', {'movssMergeLatency': 0}, {'movss': 'movss xmm0, xmm1', 'movss_chain': 'mulss xmm0, xmm2; movss xmm0, xmm1', 'movsd': 'mulsd xmm0, xmm2; movsd xmm0, xmm1', 'vex': 'vmulsd xmm0, xmm0, xmm2; vmovsd xmm0, xmm0, xmm1', 'load': 'mulss xmm0, xmm2; movss xmm0, [rsi]', 'same': 'mulss xmm0, xmm2; movss xmm0, xmm0', 'movaps': 'mulss xmm0, xmm2; movaps xmm0, xmm1'}, ['movss_chain', 'movsd'], each('movssMergeLatency', 2))

# ---------------------------------------------------------------------------------------------------------------------------
# ADL-P and ICX: stores that do not forward, forwarding, banks

FAILS = {**NARROW,
   'cmpxchg_xmm': 'cmpxchg [rsi], rbx; movdqu xmm0, [rsi]; movdqu [rsi], xmm1', 'three_xmm': 'movdqu xmm0, [rsi]; mov [rsi+1], al; movdqu xmm0, [rsi]; movdqu xmm0, [rsi]', 'setb_xmm': 'setb al; movdqu xmm0, [rsi]; setb al; mov [rsi], rax', 'partial8': 'mov [rsi], eax; mov rax, [rsi]', 'partial8_dep': 'mov [rsi], eax; mov rax, [rsi]; imul rax, rax', 'partial2': 'mov [rsi], al; movzx eax, word ptr [rsi]',
   'partial_signed': 'mov [rsi], al; movsx eax, word ptr [rsi]', 'partial_xmm4': 'mov [rsi], eax; movdqu xmm0, [rsi]; movd eax, xmm0', 'partial_xmm2': 'mov [rsi], ax; movdqu xmm0, [rsi]; movd eax, xmm0', 'partial_ymm': 'mov [rsi], rax; vmovdqu ymm0, [rsi]; vmovq rax, xmm0', 'partial_older': 'mov [rsi+4], ebx; mov [rsi], eax; mov rax, [rsi]', 'partial_end': 'mov [rsi+4], eax; mov rax, [rsi]',
   'partial_op': 'mov [rsi], eax; add rax, [rsi]', 'partial_xmm_op': 'movd [rsi], xmm0; paddd xmm0, [rsi]', 'hidden': 'mov [rsi], rax; mov [rsi], dl; mov eax, [rsi+4]', 'hidden_dep': 'mov [rsi], rax; mov byte ptr [rsi], cl; mov rax, [rsi+4]', 'hidden_two': 'mov [rsi], rax; mov [rsi], dl; mov [rsi], cx; mov eax, [rsi+4]', 'hidden_wide': 'movups [rsi], xmm0; mov [rsi], eax; movq xmm0, qword ptr [rsi+8]',
   'cross': 'movups [rsi], xmm0; mov rax, [rsi+4]; movq xmm0, rax', 'cross_dword': 'movups [rsi], xmm0; mov eax, [rsi+6]; movd xmm0, eax', 'cross_none': 'movups [rsi], xmm0; mov eax, [rsi+4]; movd xmm0, eax', 'cross_half': 'vmovups [rsi], ymm0; vmovups xmm0, [rsi+8]', 'cross_aligned': 'vmovups [rsi], ymm0; vmovups xmm0, [rsi+16]', 'cross_qword': 'mov [rsi], rax; mov eax, [rsi+2]',
   'fence': 'mov [rsi], al; sfence; mov rax, [rsi]', 'fence_before': 'mov [rdi], rbx; sfence; mov [rsi], al; mov rax, [rsi]', 'fence_line': 'mov rcx, [rcx]; mov [rsi+8], rbx; sfence; mov [rsi], al; mov rax, [rsi]; add rcx, rax', 'waiting': join('mov rcx, [rcx]; mov [rsi], al; mov [rdi], rbx; mov [rdi+8], rbx; mov [rdi+128], rbx; mov rax, [rsi]'), 'pairs': 'mov [rdi], rbx; mov [rdi+8], rbx; mov [rdi+16], rbx; mov [rsi], al; mov rax, [rsi]', 'pairs_moving': 'mov [rdi], rbx; mov [rdi+rcx*8], rbx; add rcx, 1; mov [rsi], al; mov rax, [rsi]'}
COMMIT = {'ADL-P': [7, 14, 7], 'ICX': [7, 16, 7]}
near = {c: [{'storeForwardFailCommit': v[:i] + [v[i] + d] + v[i + 1:]} for i in range(3) for d in (-1, 1)] + [{'storeForwardFailDelay': 14}] for c, v in COMMIT.items()}
near['ADL-P'] += [{'firstStoreWrittenAlone': False}, {'storeForwardFailLoads': 1}, {'storeForwardFailLoads': None}, {'storeForwardPartialDelay': None}, {'storeForwardWideCross': False}, {'storePairFoldedOffsets': False}]
# (not storeForwardHiddenStores False: the reference then finds a hidden store whatever its age, wuica finds none; both CPUs have the rule)
rule('failcommit', 'ADL-P ICX', {'storeForwardFailCommit': None}, FAILS, ['dwords_dep', 'five_loads', 'other_store', 'moving_back', 'ICX:byte_qword_dep', 'many_stores'], near, options=1)
CASES += [('fail-' + v, c, {}, off, 'failcommit_' + b, {}) for v, c, off, bs in (
   ('alone', 'ADL-P', {'firstStoreWrittenAlone': False}, ['dwords_dep', 'line', 'fill']), ('loads', 'ADL-P', {'storeForwardFailLoads': None}, ['three_xmm']),
   ('partial', 'ADL-P', {'storeForwardPartialDelay': None}, ['setb_xmm', 'partial8', 'partial8_dep', 'partial2', 'partial_xmm4', 'partial_op', 'partial_xmm_op']), ('cross', 'ADL-P', {'storeForwardWideCross': False}, ['cross', 'cross_dword', 'cross_half']),
   ('hidden', 'ADL-P', {'storeForwardHiddenStores': False}, ['hidden', 'hidden_dep', 'hidden_two']), ('hidden', 'ICX', {'storeForwardHiddenStores': False}, ['hidden', 'hidden_dep', 'hidden_two'])) for b in bs]
rule('early', 'ADL-P', {'storeForwardEarly': False}, {
   'cmp3': 'add [rsi+rdi], rax; cmp rax, [rsi+rdi]; cmp rax, [rsi+rdi]; cmp rax, [rsi+rdi]', 'indexed': 'mov [rsi+rcx], rax; mov rax, [rsi+rcx]', 'movsx': 'mov [rsi], rax; movsxd rax, dword ptr [rsi]', 'rmw': 'add [rsi], rax', 'vector_gpr': 'movq qword ptr [rsi], xmm0; mov rax, [rsi]; movq xmm0, rax', 'gpr_vector': 'mov [rsi], rax; movq xmm0, qword ptr [rsi]; movq rax, xmm0', 'vector': 'movaps [rsi], xmm0; movaps xmm0, [rsi]',
   'vector_op': 'movaps [rsi], xmm0; paddd xmm0, [rsi]', 'ymm': 'vmovaps [rsi], ymm0; vmovaps ymm0, [rsi]', 'ymm_op': 'vmovaps [rsi], ymm0; vpaddd ymm0, ymm1, [rsi]', 'gpr_vector_op': 'mov [rsi], rax; paddd xmm0, [rsi-8]; pinsrq xmm1, [rsi], 1; movq rax, xmm1',
}, ['indexed'], options=1)
bank = lambda *a: seq(len(a), lambda i: 'mov %s, [rsi+%d]' % (DEST[i % 8], a[i]))
rule('banks', 'ADL-P', {'loadBanks': 0}, {
   'pops': 'pop rbx; pop rbx; movups xmm6, [rsi+8]', 'same3': bank(0, 64, 128), 'same4': bank(0, 64, 128, 192), 'two_and_two': bank(0, 64, 4, 68), 'apart': bank(0, 8, 16), 'wrong_line': bank(0, 1024, 2048, 32), 'dwords': seq(4, lambda i: 'mov eax, [rsi+%d]' % (4 * i)), 'overlap': bank(0, 4, 8), 'ymm': seq(3, lambda i: 'vmovdqu ymm%d, [rsi+%d]' % (i, 64 * i)), 'ymm_half': 'vmovdqu ymm0, [rsi]; mov rax, [rsi+64]; mov rbx, [rsi+72]',
   'other_base': 'mov rax, [rsi]; mov rbx, [rdi]; mov rcx, [r8]', 'other_base2': 'mov rax, [rsi]; mov rbx, [rdi]; mov rcx, [r8]; mov rdx, [rsi+64]; mov rbp, [rdi+64]; mov r9, [r8+64]', 'moving': bank(0, 64, 128) + '; add rsi, 8', 'moving_line': bank(0, 64, 128) + '; add rsi, 64', 'moving_lea': bank(0, 64, 128) + '; lea rsi, [rsi+64]', 'chain': 'mov rax, [rax]; mov rbx, [rsi]; mov rcx, [rsi+64]; mov rdx, [rsi+128]', 'indexed': 'mov rax, [rsi+rcx*8]; mov rbx, [rsi+rcx*8+64]; mov rdx, [rsi+rcx*8+128]; add rcx, 1',
   'pops8': join(*['pop rax; pop rbx'] * 4, 'sub rsp, 64'), 'pop_loads': join('pop rax', *['mov r8, [rsp-8]'] * 5, 'sub rsp, 8'), 'push_pop': 'push rax; mov rbx, [rsp]; mov rcx, [rsp+64]; mov rdx, [rsp+128]; pop r8', 'gather': 'vmovdqa xmm2, xmm15; vpgatherdd xmm0, [rdi+xmm1], xmm2; mov rax, [rdi+128]; mov rdx, [rdi+128]', 'call': 'call 1f; 1: mov rbx, [rsp+64]; mov rcx, [rsp+128]; pop rax', 'rmw': 'add [rsi], rax; add rbx, [rsi+64]; add rcx, [rsi+128]', 'prefetch': 'prefetcht0 [rsi]; mov rax, [rsi+64]; mov rbx, [rsi+128]',
   'vector_op': 'vpaddd ymm0, ymm1, [rsi]; vpaddd ymm2, ymm3, [rsi+64]; mov rax, [rsi+128]; mov rbx, [rsi+136]',
}, ['pops', 'pops8', 'push_pop'], each('loadBanks', 2), options=1)

# ---------------------------------------------------------------------------------------------------------------------------
# vector units: bypasses and accounts

UNITS = {
   'aes_mul': 'aesenc xmm0, xmm1; mulsd xmm0, xmm1', 'mul_and': 'vmulps ymm0, ymm0, ymm1; vandps ymm0, ymm0, ymm2', 'and_mul': 'vpand ymm0, ymm0, ymm1; vmulps ymm0, ymm0, ymm2', 'mulld_add': 'vpmulld ymm0, ymm0, ymm1; vpaddd ymm0, ymm0, ymm2', 'fma_blend': 'vfmadd213ps ymm0, ymm1, ymm2; vblendps ymm0, ymm0, ymm3, 5', 'round': 'vandps ymm0, ymm0, ymm1; vroundps ymm0, ymm0, 1', 'add_and': 'vaddps ymm0, ymm0, ymm1; vandps ymm0, ymm0, ymm2',
   'shuffle': 'vmulps ymm0, ymm0, ymm1; vshufps ymm0, ymm0, ymm0, 5; vpaddd ymm0, ymm0, ymm2', 'load': 'vmulps ymm0, ymm0, [rsi]; vpaddd ymm0, ymm0, [rsi+32]', 'int_chain': 'vpaddd ymm0, ymm0, ymm1; vpslld ymm0, ymm0, 3; vpsadbw ymm0, ymm0, ymm2', 'fp_chain': 'vmulps ymm0, ymm0, ymm1; vaddps ymm0, ymm0, ymm2; vmaxps ymm0, ymm0, ymm3', 'cvt': 'vcvtdq2ps ymm0, ymm0; vpand ymm0, ymm0, ymm1; vcvttps2dq ymm0, ymm0',
   'div': 'vdivps ymm0, ymm0, ymm1; vpaddd ymm0, ymm0, ymm2', 'old_dest': 'vpaddd ymm0, ymm0, ymm1; vfmadd231ps ymm0, ymm2, ymm3', 'scalar': 'mulsd xmm0, xmm1; pshufd xmm0, xmm0, 5; cvtsd2ss xmm0, xmm0', 'gpr': 'vmovmskps eax, ymm0; vmovd xmm0, eax; vmulps ymm0, ymm0, ymm1', 'two_inputs': 'vmulps ymm0, ymm0, ymm1; vpaddd ymm2, ymm2, ymm3; vpand ymm0, ymm0, ymm2', 'clmul': 'pclmulqdq xmm0, xmm1, 1; pxor xmm0, xmm2; mulps xmm0, xmm3',
   'psad': 'vpsadbw ymm0, ymm0, ymm1; vpaddq ymm0, ymm0, ymm2; vpermq ymm0, ymm0, 5', 'cmp': 'vcmpltps ymm0, ymm0, ymm1; vandps ymm0, ymm0, ymm2; vmulps ymm0, ymm0, ymm3', 'pinsr': 'pinsrd xmm0, eax, 1; mulps xmm0, xmm1; pextrd eax, xmm0, 1', 'aes2': 'aesenc xmm0, xmm1; aesenclast xmm0, xmm1; pxor xmm0, xmm2; paddd xmm0, xmm3', 'gather': 'vpcmpeqd ymm3, ymm3, ymm3; vgatherdps ymm0, [rsi+ymm0*4], ymm3; vmulps ymm0, ymm0, ymm1'}
rule('cluster', 'ADL-P', {'clusterBypassDelay': 0}, UNITS, ['aes_mul', 'mul_and', 'and_mul', 'mulld_add', 'fma_blend', 'round', 'cvt', 'clmul'], each('clusterBypassDelay', 2), options=1)
rule('bypass', 'ICX', {'vecBypassCosts': None}, UNITS, ['aes_mul', 'mul_and', 'and_mul', 'mulld_add', 'old_dest', 'cvt', 'psad', 'round'], [{'zeroLiveInOperands': []}, {'vecBypassCosts': [[1] * 6] * 7}, {'vecBypassCosts': [[i for i in range(6)]] * 7}, {'vecBypassCosts': [[i] * 6 for i in range(7)]}], options=1)
rule('zerolive', 'ICX', {'zeroLiveInOperands': []}, {
   'punpcklwd': 'punpcklwd xmm2, xmm1', 'punpckhbw': 'punpckhbw xmm2, xmm1; paddd xmm3, xmm2', 'psadbw': 'psadbw xmm2, xmm1; paddq xmm3, xmm2', 'written': 'paddb xmm1, xmm4; punpcklwd xmm2, xmm1', 'vex': 'vpunpckldq ymm2, ymm2, ymm1; vpsadbw ymm3, ymm3, ymm1', 'other': 'punpcklqdq xmm2, xmm1; packuswb xmm3, xmm1', 'mem': 'punpcklbw xmm2, [rsi]; pmaddwd xmm2, xmm4',
}, ['punpcklwd'])
yl = lambda n, w='ymm': seq(n, lambda i: 'vmovups %s%d, [rsi+%d]' % (w, i, i * 32))
ys = lambda n, w='ymm': seq(n, lambda i: 'vmovups [rdi+%d], %s%d' % (i * 32, w, i))
ACCOUNTS = {
   'loads_store': 'vaddsd xmm6, xmm2, [rsi+8]; vaddsd xmm6, xmm2, [rsi+8]; movlps [rdi+r9*8], xmm3', 'copy': join(yl(4), ys(4)), 'copy_xmm': join(yl(6, 'xmm'), ys(6, 'xmm')), 'fma_copy': 'vmovups ymm0, [rsi]; vfmadd213ps ymm0, ymm1, [rdi]; vmovups [rdi], ymm0; vmovups ymm2, [rsi+32]; vfmadd213ps ymm2, ymm1, [rdi+32]; vmovups [rdi+32], ymm2; add rsi, 64; add rdi, 64',
   'scalar': join(load(4), store(3), alu(4)), 'bytes': 'mov al, [rsi]; mov [rdi], al; mov bl, [rsi+1]; mov [rdi+1], bl; add rsi, 2; add rdi, 2', 'xmm_ops': join(yl(2, 'xmm'), 'vmulps xmm3, xmm0, xmm1; vaddps xmm4, xmm3, xmm1; vpaddd xmm5, xmm0, xmm1; vpmulld xmm6, xmm0, xmm1', ys(2, 'xmm')), 'ymm_ops': join(yl(2), 'vmulps ymm3, ymm0, ymm1; vaddps ymm4, ymm3, ymm1; vpaddd ymm5, ymm0, ymm1; vdivps ymm6, ymm0, ymm1', ys(2)),
   'no_store': join(yl(3), 'vfmadd231ps ymm3, ymm0, ymm1; vfmadd231ps ymm4, ymm0, ymm2'), 'fma_only': seq(8, lambda i: 'vfmadd231ps ymm%d, ymm14, ymm15' % i), 'fma_loads': seq(8, lambda i: 'vfmadd231ps ymm%d, ymm15, [rsi+%d]' % (i, 32 * i)), 'late_div': 'vdivps ymm0, ymm0, ymm1; ' + join(yl(3), ys(2)), 'stores': store(6),
   'scalar_ops': 'andn r9, r14, [rdi+16]; vucomiss xmm0, [rdx]; vorpd xmm0, xmm13, [rdi]; dec byte ptr [rax+0x6f]; mov eax, [rsp+r13+16]; vucomiss xmm0, [rdx]; add r15, r11; unpckhps xmm0, xmm2; vorpd xmm0, xmm13, [rdi]', 'mixed': join(yop(4), yl(2), ys(1), 'vpaddd xmm5, xmm6, [rsi]; mov rax, [rsi]; mov [rdi+64], eax'), 'rmw': 'add [rdi], rax; vmulps xmm1, xmm1, [rsi]; vaddps xmm2, xmm2, [rsi+16]; vpaddd xmm3, xmm3, [rsi+32]'}
WIDE = {'broadcast': join(seq(6, lambda i: 'vbroadcastss ymm%d, dword ptr [rsi+%d]' % (i, 4 * i)), ys(3)), 'broadcast_x': join(seq(8, lambda i: 'vpbroadcastd xmm%d, dword ptr [rsi+%d]' % (i, 4 * i)), ys(4)), 'zmm': 'vmovdqa [rsi+32], ymm1; vmovdqu16 zmm5, [rdi+rax*2+64]', 'zmm_copy': 'vmovups zmm0, [rsi]; vmovups [rdi], zmm0; vmovups zmm1, [rsi+64]; vmovups [rdi+64], zmm1', 'zmm_fma': seq(4, lambda i: 'vfmadd231ps zmm%d, zmm14, [rsi+%d]' % (i, 64 * i)) + '; vmovups [rdi], zmm0', 'zmm_small': 'vpaddd zmm0, zmm1, zmm2; ' + join(load(4), store(2)), 'zmm_masked': 'vmovups zmm0{k1}, [rsi]; vmovups [rdi]{k2}, zmm0; vpaddd zmm1, zmm0, [rsi+64]'}
rule('limiter', 'ADL-P', {'activityWindow': 0}, ACCOUNTS, ['copy', 'mixed'], [{'activityWindow': 40}, {'activityRates': [900, 900, 900]}, {'activityTrigger': 1050}, {'activityPerCycle': 450}, {'activityWeights': [[300, 200, 100], [200, 100, 50], [250, 100, 50]]}], options=1)
rule('accounts', 'ICX', {'activityWindow': 0}, {**ACCOUNTS, **WIDE}, ['zmm', 'copy', 'zmm_copy', 'zmm_fma', 'zmm_small'], [{'activityWindow': 50}, {'activityRates': [700, 700, 700]}, {'activityTrigger': 1100}, {'accessWeights': [[300, 200, 229, 314, 870, 50], [305, 341, 413, 550, 832, 0]]}, {'accessWeights': [[200, 200, 400, 314, 870, 0], [305, 341, 413, 550, 700, 200]]}, {'activityUnits': 0}, {'activityUnits': 3000}, {'activityUnits': 4000, 'activityTrigger': 900}], options=1)
BOUNDARY += [('accounts-both', 'ICX', {'activityUnits': 2000, 'activityRates': [500, 500, 500]}, 'accounts_' + b, {}) for b in [*ACCOUNTS, *WIDE]]
# (both limits are exceeded in one cycle, the second one by more: the later end counts)
BOUNDARY += [('accounts-later-end', 'ICX', {'activityUnits': u, 'activityRates': [r] * 3}, 'accounts_' + b, {}) for b, u, r in (('scalar', 1488, 300), ('bytes', 1992, 400))]
CASES += [('accounts-units', 'ICX', {}, {'activityUnits': 0}, 'accounts_' + b, {}) for b in ('loads_store',)]
rule('zmmports', 'ICX', {'zmmPortsKeepOrder': False}, {
   'cvt': ('vcvtss2sd xmm3, xmm14, xmm3; vpaddd zmm5, zmm13, zmm14', 'dec r15; jne l'), 'cvtsi': 'vcvtsi2sd xmm3, xmm14, rax; vpaddd zmm5, zmm13, zmm14; vaddsd xmm3, xmm3, xmm3', 'cvtsi_ymm': 'vcvtsi2sd xmm3, xmm14, rax; vpaddd ymm5, ymm13, ymm14', 'hadd': 'vhaddps ymm1, ymm2, ymm3; vpaddd zmm5, zmm13, zmm14', 'ps2pd': 'vcvtps2pd ymm1, xmm2; vpaddd zmm5, zmm13, zmm14; vcvtpd2ps xmm3, ymm4',
}, ['cvt'])
rule('retire', 'ICX', {'retireDelay': 0}, {
   'pop': 'pop rbx', 'pops3': 'pop rbx; pop rcx; pop rdx', 'long': join('mov rcx, [rcx]; mov rcx, [rcx]; mov rcx, [rcx]', alu(60)), 'long2': join(SLOW, SLOW, SLOW, alu(70)), 'fence': 'mov rax, [rsi]; lfence; add rax, rbx', 'cpuid': 'imul rax, rax; lfence; imul rbx, rbx; ' + alu(3), 'regs': join(SLOW, SLOW, yop(60)), 'short': alu(3), 'serial_store': 'mov [rdi], rax; mfence; mov rbx, [rsi]',
}, ['long', 'regs'], each('retireDelay', 1, 6, 8, 20))

# ---------------------------------------------------------------------------------------------------------------------------
# rules without a parameter: only boundary cases (the breaks of tools/r17_final_breaks say which rule each block is for)

rule('without', 'ZEN3 ADL-P ICX', {}, {
   'xchg': 'xchg rax, rbx; imul rax, rax', 'xchg_two': 'imul rax, rax; xchg rax, rbx; imul rcx, rcx; xchg rbx, rcx', 'xchg32': 'imul eax, eax; xchg eax, ebx; add rbx, 1', 'xchg8': 'imul rax, rax; xchg al, bl', 'xchg_folded': 'add rax, 1; xchg rax, rbx; shl rbx, 3', 'xchg_same': 'xchg rax, rax; imul rax, rax', 'xchg_same2': 'xchg rbx, rbx; imul rbx, rbx', 'xchg_same32': 'xchg ebx, ebx; imul ebx, ebx', 'xchg_store': 'xchg rax, rbx; mov [rsi], rax; mov rbx, [rsi]',
   'sync_slots': 'push rax; mov rbx, [rsp+8]; add rcx, 1; add rdx, 1; pop r8; mov r9, [rsp]', 'sync_index': 'push rax; add rbx, [rsp+rcx*8]; pop r8; add rdx, [rsp+rcx]', 'sync_cmp': 'pop rax; cmp rbx, [rsp+rcx]; push rax; add rdx, 1',
   'shift_address': 'add rax, 1; shl qword ptr [rsi+rax], 3', 'shift_address_load': 'add rax, 1; shlx rbx, [rsi+rax], rcx; and rbx, 7; add rax, rbx', 'shift_count': 'add rcx, 1; shl rax, cl', 'shift_both': 'add rax, 1; rorx rax, rax, 7', 'shift_store': 'add rax, 1; shl qword ptr [rsi], 3; add rax, [rsi]',
   'call_ret': 'call 1f; jmp 2f; 1: ret; 2: add rax, 1', 'call_load': 'call 1f; 1: mov rbx, [rsp]; add rsp, 8; add rax, rbx', 'call_part': 'call 1f; 1: mov rbx, [rsp+1]; add rsp, 8', 'push16': 'push r14w; mov rbx, [rsp+2]; add rsp, 2', 'push16_load': 'push ax; mov ax, [rsp]; add rsp, 2', 'pop16': 'pop ax; mov [rsp-2], ax; sub rsp, 2', 'push_part': 'push rax; mov eax, [rsp+4]; add rsp, 8', 'push_load': 'push rax; mov rax, [rsp]; add rsp, 8',
   'pop_store': 'mov [rsp], rax; pop rax; sub rsp, 8', 'push_mem': 'push qword ptr [rsi]; pop qword ptr [rsi]', 'rip': 'mov [rip+0x100], r11; mov rbx, [rip+0xf9]; add r11, rbx', 'rip_part': 'mov [rip+0x100], r11d; mov rbx, [rip+0xf9]; add r11, rbx', 'rip_other': 'mov [rip+0x100], r11; mov rbx, [rip+0x100]; add r11, rbx',
   'rip_zero': 'mov [rip+0], r11; mov rbx, [rip+0]; add r11, rbx',
   'popcnt_rule': 'mov [rsi], eax; popcnt eax, [rsi]', 'popcnt16': 'mov [rsi], ax; popcnt ax, [rsi]', 'popcnt64': 'mov [rsi], rax; popcnt rax, [rsi]', 'popcnt_wide': 'mov [rsi], ax; popcnt eax, [rsi]', 'lzcnt16': 'mov [rsi], ax; lzcnt ax, [rsi]',
   'gpr_reads': 'mov [rsi+rbx], rax; mov [rdi+rcx], rdx; add r8, r9; add r10, r11; lea r12, [r13+r14*2]', 'gpr_reads2': 'imul rax, rbx; add rcx, rax; mov [rdi+r12], rax; lea r9, [rax+rcx]; mov [rdi+rax], rcx; add r10, r11; add r13, r14', 'gather_address': 'vpcmpeqd ymm3, ymm3, ymm3; vpgatherdd ymm1, [rsi+ymm2*4], ymm3; vpaddd ymm2, ymm2, ymm1', 'kmov': 'movd xmm1, eax; vpbroadcastd ymm2, xmm1; pmovmskb eax, xmm1',
   'queue_vector': 'vpaddd ymm1, ymm1, [rsi]; vpaddd ymm2, ymm2, [rsi+32]; add rax, [rsi+64]; vsqrtpd ymm3, ymm3; mov [rdi], rax', 'folded_vector': 'add rax, 1; vpaddd xmm1, xmm1, [rsi+rax]; vmovq rbx, xmm1; add rax, rbx',
}, near={'ZEN3': [{'noStackSyncUops': False}], 'ICX': [{'gprReadPorts': 6}, {'gprReadPorts': 7}], 'ADL-P': [{'gprReadPorts': 7}]})

# the rules that the comparison of the joined reference with wuica repaired on one side or on both
rule('joined', 'ZEN3 ADL-P ICX', {}, {
   'hidden_part': 'mov [rsi], rax; mov [rsi], cl; mov rax, [rsi+4]', 'hidden_all': 'mov [rsi], rax; mov [rsi], cl; mov eax, [rsi+4]; add rax, rdx', 'hidden_two': 'mov [rsi], rax; mov [rsi], cl; mov [rsi], dl; mov rax, [rsi+4]',
   'hidden_xmm': 'movdqu [rsi], xmm1; mov [rsi], rbx; movq xmm1, qword ptr [rsi+8]; paddd xmm1, xmm2', 'hidden_cmpxchg': 'movdqu [rsi], xmm1; cmpxchg [rsi], rbx; movups xmm6, [rsi+8]', 'hidden_ymm': 'vmovdqu [rsi], ymm1; movdqu [rsi], xmm2; vmovdqu ymm6, [rsi+16]',
   'rsp_moved': 'pop bx; pop rdx; push r9; nop', 'rsp_inside': 'pop bx; mov eax, [rsp]; pop dx; pop dx; pop dx; push rax', 'rsp_store': 'mov [rsp], rax; pop bx; mov rax, [rsp]; add rsp, -2',
   'loop': ('add rax, 1; imul rbx, rax; adc rdx, r8', 'loop l'), 'loop_alone': ('lea rax, [rax+rbx*2+1]; mulx r8, r9, rax; add r10, r8', 'loop l'), 'popcnt_lines': 'popcnt rax, [rsi]; add rbx, rax; add rsi, 12', 'popcnt_lines2': 'popcnt eax, [rsi]; popcnt ecx, [rsi+5]; add rsi, 11',
   'idiv16_mem': 'cqo; idiv word ptr [rsi+r8*2+0xe8]; cqo; xor r8d, r8d', 'div16_mem': 'xor edx, edx; div word ptr [rsi]; add r8, r9; add r10, r11; xor eax, eax', 'serial': 'imul rax, rbx; cpuid; add rax, 1', 'serial_slow': 'rdseed eax; cpuid',
   'two_addresses': 'lea rsp, [rsp+rcx]; push qword ptr [rip+0x100]; and ecx, 7; lea rdi, [rdi+rbx]; push bx', 'two_addresses_movs': 'lea rsp, [rsp+rcx]; mov rcx, [rsp]; push word ptr [rdi+16]; movsw; mov [r9+8], dx',
   'no_width': 'mov [rdi], al; pop rcx; movsb; mov [rsp+8], ebx', 'no_width_stos': 'stosb; mov [rdi], ax; mov ecx, [rdi]; lea rdi, [rdi+rcx]',
   'sync_wb': ('cmpxchg r8, r9; pop rax; add rsi, 8; cmp rsi, [rsp+8]', 'jne l'), 'sync_wb_imul': ('imul r8, r9; push rax; imul r10, r9; cmp rsi, [rsp+8]', 'jne l'),
   'hidden_behind': 'mov [rbx+0x26], eax; vmovdqu [rbx+0x11], ymm14; mov [rbx+0x11], eax; mov [rbx+0x11], rax; add r9d, [rbx+0x29]',
   'sync_shift': 'mov r12, [rsp+8]; push 5; shr rsp, 3; lea rsp, [rsp-8]; add r12, 1', 'sync_bswap': 'pop rax; add rsp, 8; push rbx; bswap rsp; add rax, 8',
   'no_width_inside': ('rep movsb; sub rsp, 8; mov rax, [rsp+2]; mov [r15+0x2b0], ax', None), 'no_width_load': 'mov rsi, rdi; sub rdi, 1; add [rsi-1], rax; rep stosq; movzx eax, byte ptr [rbx+4]; lodsq',
   'no_width_banks': ('mov al, [rdi]; rep stosb', None), 'no_width_bank2': 'mov al, [rdi]; stosb; add rbx, rax; sub rdi, 1', 'xsave_blocked': ('xsave [rdi]; vmaskmovdqu xmm0, xmm1; vmaskmovpd [rdi], ymm0, ymm0', None),
   'movbe_folded': 'lea rax, [rdx-1]; movbe [rsi], rax; xor edx, edx; nop; xor rdx, [rsi]', 'movbe_div': ('div qword ptr [rsi]; lea rax, [rdx-1]; movbe [rsi], rax', None),
   'sync_fast_add': ('push 1; vaddps ymm3, ymm0, [rsp+0x40]; xchg rsp, rsp', None), 'sync_fast_add2': 'add rsp, [rdi+0x130]; push 4; vaddps ymm3, ymm0, [rsp+0x40]',
   'odd_two_entries': 'movabs r9, 0x77665544332211; movzx eax, bl; nop; sha1msg2 xmm0, xmm1; rcl byte ptr [rbx], 1', 'odd_two_entries2': 'movabs r9, 0x77665544332211; movzx eax, bl; mov rax, [rsi]; sha256msg1 xmm0, xmm1; rcl byte ptr [rbx], 1',
   'odd_one_entry': 'mov r9d, 0x1234; movzx eax, bl; nop; sha1msg2 xmm0, xmm1; rcl byte ptr [rbx], 1',
   'xchg_address': 'mov [rsi], cl; xchg rsi, rsi; mov eax, [rsi]; mov [rsi-8], rdx; mov ecx, [rsi-2]', 'xchg_two': 'mov [rsi], cl; xchg rsi, rdi; mov [rdi+4], eax; mov rdx, [rdi]; add rdi, 1',
   'mmx_moves': 'movq mm1, rax; movq mm2, rbx; movd mm3, ecx; pinsrw mm4, edx, 1; movq xmm1, r8', 'mmx_regs': 'sqrtpd xmm0, xmm0; ' + seq(24, lambda i: 'paddd mm%d, mm%d' % (i % 8, (i + 1) % 8)),
}, near={'ZEN3': [{'vecRegFileSize': 40}]})
# (both comparisons of addresses find the same store, with other distances)
rule('same_store', 'ADL-E', {}, {
   'push_between': 'mov [rsp+r8*8+64], rax; push dx; add [rsp+r8*8+66], ecx; mov eax, [rsp+r8*8+66]; add rsp, 2', 'push_rmw': 'mov [rsp+r8*8+64], rax; push dx; add [rsp+r8*8+66], ecx; add rsp, 2; add rax, rcx',
})
rule('scatter', 'ICX', {}, {n: 'kxnorw k1, k1, k1; ' + s + '; ' + seq(k, lambda i: 'vmovdqu64 zmm%d, [rdi+%d]' % (i % 8 + 16, 64 * i)) for k in (8, 14) for n, s in (
   ('dd_%d' % k, 'vpscatterdd [rsi+zmm1*4]{k1}, zmm2'), ('dq_%d' % k, 'vpscatterdq [rsi+ymm1*4]{k1}, zmm2'), ('qps_%d' % k, 'vscatterqps [rsi+ymm1*4]{k1}, xmm2'))}, near=[{'activityRates': [900, 900, 900]}])

# parameters for which a rule matters in a block (the breaks that no other case shows)
BOUNDARY += [('loadqueue', 'ZEN3', {'loadQueueSize': n}, 'loadqueue_' + b, {}) for b in ('fence', 'fence2') for n in (7, 8, 10)]
BOUNDARY += [('buffer', 'ZEN3', {'storeWriteBuffer': [32, 4, 5, 17, 7, 2, 12, 5]}, 'buffer_ramp_%d' % k, {}) for k in range(1, 13)]
BOUNDARY += [('split', c, {'vecRegFileSize': 40}, 'split_' + b, {}) for c in ('ADL-P', 'ICX') for b in ('tests_40', 'ucomi_40')]
BOUNDARY += [('internal', 'ICX', {'vecRegFileSize': 40}, 'internal_masks_40', {})]

# more cases with blocks of other rules
CASES += [(v, c, {}, off, b, {}) for v, c, off, bs in (
   ('loadqueue', 'ZEN3', {'loadQueueSize': 0}, ['banks_indexed', 'memops_pops']), ('loadqueue-hold', 'ZEN3', {'loadQueueHold': 0}, ['banks_indexed', 'loadqueue_chain2']), ('agu', 'ZEN3', {'aguGroupPort': ''}, ['queues_cmp_add', 'append_beside']),
   ('regmap', 'ZEN3', {'vecRegMap': False}, ['sameregs_mem', 'gprvec_mem', 'gprvec_sha']), ('regmap-size', 'ZEN3', {'vecRegFileSize': None}, ['gprvec_sha', 'gprvec_mem']), ('regmap-delay', 'ZEN3', {'vecRegFreeDelay': 0}, ['gprvec_sha', 'gprvec_mem']),
   ('fpqueue', 'ZEN3', {'fpSchedulers': []}, ['internal_gpr_30', 'micro_maskmov']), ('gprvec', 'ZEN3', {'gprToVecNoFpEntry': False}, ['internal_gpr_30', 'gprvec_cvt']), ('covers', 'ZEN3', {'aluSlotMicrocodeCovers': False}, ['covers_move_first', 'covers_movq_2_bsf_8']),
   ('result', 'ZEN3', {'wbFirstResult': False}, ['covers_mul_2_bsr_9', 'covers_mulx_1_bsf_7']), ('result-ports', 'ZEN3', {'wbConflictPorts': ''}, ['micro_shrd_cl', 'micro_shld_mid']), ('result-overtakes', 'ZEN3', {'wbMaxOvertakes': None}, ['covers_mulx_3_bsr_8']),
   ('storedata', 'ZEN3', {'storeDataFinish': None}, ['buffer_dwords_dep', 'buffer_line']), ('nosync', 'ZEN3', {'noStackSyncUops': False}, ['without_push_load']), ('commit', 'ZEN3', {'storeCommitRule': None}, ['commit_two_streams', 'commit_two_tables']),
   ('storebuffer', 'ADL-P', {'storeBufferSize': None}, ['loadbuffer_rmw_25', 'loadbuffer_load_store']), ('storebuffer', 'ICX', {'storeBufferSize': None}, ['loadbuffer_rmw_25', 'failcommit_pairs']), ('loadbuffer', 'ICX', {'loadBufferSize': None}, ['split_fused_50', 'loadbuffer_loads_150']),
   ('internal', 'ADL-P', {'internalUopAllocatesReg': False}, ['regmap_two_ops']), ('internal', 'ICX', {'internalUopAllocatesReg': False}, ['regmap_two_ops']), ('split', 'ICX', {'splitLoadAllocatesReg': False}, ['regmap_two_ops', 'gprvec_sha']),
   ('rank-eliminated', 'ADL-P', {'portRankEliminated': False}, ['queues_load_ops', 'without_xchg_folded']), ('rank-eliminated', 'ICX', {'portRankEliminated': False}, ['rank_and_move', 'low4_eax_ebx']),
   ('writeback1', 'ADL-P', {'wbFirstResult': False}, ['covers_move_first', 'result_mulx']), ('mulhigh', 'ICX', {'mulHighSecondUop': False}, ['writeback_mulx2']), ('foldedstore', 'ADL-P', {'foldedStoreDataDelay': 0}, ['renamed_folded32']),
   ('early', 'ADL-P', {'storeForwardEarly': False}, ['foldedstore_address', 'failcommit_hidden', 'without_push_part']), ('zerolive', 'ICX', {'zeroLiveInOperands': []}, ['bypass_int_chain']), ('regs-vector', 'ICX', {'vecRegFileSize': None}, ['fpqueue_cmp', 'split_indexed_50'])) for b in bs]

# ---------------------------------------------------------------------------------------------------------------------------
# the blocks of each rule on the other CPUs, and a part of the cases at 1,000 cycles

HAS = {}
for v, c, p, b, o in BOUNDARY:
   HAS.setdefault(b, set()).add(c)
AVX512 = [b for b, lines in CODE.items() if any('zmm' in l or '{k' in l or 'q k' in l or 'b k' in l for l in lines)]
BOUNDARY += [('other-cpu', c, {}, b, {}) for b in CODE if b not in AVX512 for c in CPUS if c not in HAS[b] and len(CODE[b]) < 40]
BOUNDARY += [('other-cpu', 'ADL-E', {}, b, {}) for b in [b for b in CODE if b not in AVX512][::5]]
# (from here on, cases that would move the random picks above)
# MMX registers take entries of the vector register file
rule('regmap_mmx', 'ZEN3', {'vecRegMap': False}, {
   'ops': 'sqrtpd xmm0, xmm0; sqrtpd xmm0, xmm0; ' + seq(10, lambda i: 'paddd mm%d, mm7' % (i % 7)),
   'moves': 'sqrtpd xmm0, xmm0; sqrtpd xmm0, xmm0; ' + seq(5, lambda i: 'movq mm%d, mm7; movd mm%d, eax' % (i, i + 1)),
}, near=[{'vecRegFileSize': 60}, {'vecRegFileSize': 100}, {'vecRegFreeDelay': 0}])
# the time of the repeated load, when the store is written early
BOUNDARY += [('failcommit', 'ICX', {'storeForwardFailCommit': [7, n, 7]}, 'failcommit_ramp_%d' % k, {}) for k, n in ((3, 12), (4, 9), (5, 12), (6, 15), (6, 12))]
BOUNDARY += [(v + '-1000', c, p, b, {'minCycles': 1000}) for v, c, p, b, o in [x for x in BOUNDARY if not x[4] and not x[2] and x[0] != 'other-cpu'][::4]]

JSON_EVERY = 61      # the -json output for every 61st boundary case whose block is at most 60 bytes
JSON_BYTES = 60


def run(args):
   uicaDir, (variant, base, params, f, hexStr, options), withJson, strict = args
   import export_fixtures as ef
   ef.init(uicaDir)
   c = ef.M[base]
   missing = [k for k in params if not hasattr(c, k)]
   assert not (strict and missing), missing
   for k, v in params.items():
      if k not in missing:
         setattr(c, k, py(v))
   signal.alarm(int(os.environ.get('ALARM', '300')))  # (ends the generator: a case that does not end is not a case)
   try:
      r = ef.simCase(hexStr, base, options, withJson=withJson)
   except BaseException as e:
      r = {'error': type(e).__name__ + ': ' + str(e)[:200]}
   if missing:
      r['missing'] = missing
   return json.dumps(dict({'variant': variant, 'base': base, 'set': params, 'file': f, 'options': options, 'hex': hexStr}, **r))


def tasks(uicaDir, strict=True):
   """the cases and the boundary cases, with their code"""
   code = {name: assemble([l.replace('1: ', '1:\n').replace('2: ', '2:\n').replace('3: ', '3:\n') for l in lines]) for name, lines in CODE.items()}
   seen, first, second, small = set(), [], [], 0
   for v, b, p, a, f, o in CASES:
      first.append((uicaDir, (v, b, p, f, code[f], o), v not in seen and len(code[f]) <= 2 * JSON_BYTES, strict))
      seen.add(v)
   for v, b, p, f, o in BOUNDARY:
      isSmall = len(code[f]) <= 2 * JSON_BYTES
      second.append((uicaDir, (v, b, p, f, code[f], o), isSmall and small % JSON_EVERY == 0, strict))
      small += isSmall
   return first, second


def withoutResult(args):
   variant, base, params, f, hexStr, options = args[1]
   return json.dumps({'variant': variant, 'base': base, 'set': params, 'file': f, 'options': options, 'hex': hexStr})


if __name__ == '__main__':
   args, every, listed = sys.argv[1:], 1, False
   if args[0] == '--sample':
      every, args = int(args[1]), args[2:]
   elif args[0] == '--list':
      listed, args = True, ['', args[1]]
   uicaDir, outDir = os.path.abspath(args[0]), os.path.abspath(args[1])
   first, second = tasks(uicaDir, strict=every == 1)
   against = [c[3] for c in CASES][::every]
   first, second = first[::every], second[::every]
   if listed:
      lines = [withoutResult(t) for t in first + second]
   else:
      with Pool(int(os.environ.get('JOBS', '5')), maxtasksperchild=1) as pool:
         lines = pool.map(run, first + second, chunksize=1)
   n = len(first)
   # 'against' goes behind the variant
   write(os.path.join(outDir, 'model_r17_final.jsonl.gz'),
         [json.dumps({**{'variant': None, 'against': a}, **json.loads(l)}) for a, l in zip(against, lines[:n])])
   write(os.path.join(outDir, 'model_r17_final_boundary.jsonl.gz'), lines[n:])
   print(n, 'cases,', len(lines) - n, 'boundary cases,', sum('"error": ' in l for l in lines), 'errors,', sum('"missing": ' in l for l in lines), 'with parameters that the reference does not have')
