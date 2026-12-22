"""The deliberate breaks of the later round-17 changes: name -> (file, old, new, what it changes)."""
CORE = 'crates/wuica-core/src/'
SCHED, BUILD, PREP = CORE + 'sim/scheduler.rs', CORE + 'instr_builder.rs', CORE + 'sim/prep.rs'
BREAKS = {
 # extraUops 'imul'
 'I1-eliminated': (BUILD, '!i.may_be_eliminated && !i.macro_fused_with_prev_instr', '!i.macro_fused_with_prev_instr', 'eliminated moves count'),
 'I2-fused': (BUILD, '!i.may_be_eliminated && !i.macro_fused_with_prev_instr', '!i.may_be_eliminated', 'the branch of a fused pair counts'),
 'I3-q': (BUILD, 'within(pc, "abcdq")', 'within(pc, "abcd")', 'the branch unit on port q does not count'),
 'I4-own': (BUILD, '            - n_alu1;', '            - 0 * n_alu1;', 'the extra uops count'),
 'I5-equal': (BUILD, 'if slots <= 4 * on_alu1 {', 'if slots < 4 * on_alu1 {', 'at the edge the slots stay'),
 'I6-above': (BUILD, 'if slots <= 4 * on_alu1 {', 'if slots <= 4 * on_alu1 + 1 {', 'one uop above the edge the slots go'),
 'I7-all-b': (BUILD, 'let on_alu1: i64 = port_data.iter().flatten().filter(|(pc, _)| pc == "b").map(|(_, n)| n).sum();', 'let on_alu1 = n_alu1;', 'only the instructions with extra uops load ALU1'),
 'I8-one': (BUILD, '                    *n -= 1;', '                    *n = 0;', 'all uops on any ALU go'),
 'I9-never': (BUILD, 'if slots <= 4 * on_alu1 {', 'if false {', 'the slots always stay'),
 # extraUops 'mul' and 'move'
 'M1-inputs': (BUILD, 'if instr.extra_uops == Some(ExtraUops::Mul) { Vec::new() }', 'if false { Vec::new() }', 'the extra uops of a multiply wait for its inputs'),
 'M2-imul-inputs': (BUILD, 'if instr.extra_uops == Some(ExtraUops::Mul) { Vec::new() }', 'if instr.extra_uops.is_some() { Vec::new() }', 'the other extra uops do not wait'),
 'M3-count': (BUILD, 'moves.take(n_muls)', 'moves.take(n_muls.min(1))', 'only one move loses its uops'),
 'M4-all': (BUILD, 'moves.take(n_muls)', 'moves.take(n_muls + 1)', 'one move more loses its uops'),
 'M5-last': (BUILD, 'moves.take(n_muls)', 'moves.rev().take(n_muls)', 'the last moves lose their uops'),
 'M6-vector': (BUILD, 'dict.retain(|(pc, _)| !within(pc, "abcd"));', 'dict.clear();', 'the move loses its vector uops too'),
 'M7-never': (BUILD, 'moves.take(n_muls)', 'moves.take(0 * n_muls)', 'no move loses its uops'),
 # gprReadPorts
 'R1-order': (SCHED, 'if cfg.gpr_read_ports != 0 {\n            dispatch_order', 'if false {\n            dispatch_order', 'the ports are served in their own order'),
 'R2-loads': (SCHED, 'cfg.load_ports.contains(c) as u8', '0 * cfg.load_ports.contains(c) as u8', 'loads and ALUs have the same priority'),
 'R3-stores': (SCHED, '                    2\n                } else {', '                    3\n                } else {', 'store data and store addresses have the same priority'),
 'R4-less': (SCHED, 'if n > gpr_reads_left {', 'if n >= gpr_reads_left {', 'one register less is read'),
 'R5-charge': (SCHED, 'gpr_reads_left -= n;', 'gpr_reads_left -= n.min(1);', 'a uop takes at most one read'),
 'R6-stop': (SCHED, 'if n > gpr_reads_left {\n                    continue;', 'if n > gpr_reads_left {\n                    break;', 'a uop that does not fit holds up the ports behind it'),
 'R7-same': (SCHED, '|| (0..i).any(|j| self.ren_lists[ren + j] == r && is_gpr(j))', '', 'one register is read twice'),
 'R8-bypass': (SCHED, '(is_alu && ready >= clock)', '(false && is_alu && ready >= clock)', 'no bypass'),
 'R9-bypass-all': (SCHED, '(is_alu && ready >= clock)', '(ready >= clock)', 'loads and stores take values from the bypass too'),
 'R10-bypass-late': (SCHED, '(is_alu && ready >= clock)', '(is_alu && ready > clock)', 'a value of this cycle is read from the register file'),
 'R11-zero': (SCHED, '(ready < 0 && !is_store_data)', '(false && !is_store_data)', 'zero idioms are read from the register file'),
 'R12-zero-data': (SCHED, '(ready < 0 && !is_store_data)', '(ready < 0)', 'a stored zero needs no read'),
 'R13-gpr': (SCHED, 'self.prep.keys.info[self.prep.in_key_list[start + i].key as usize].is_gpr;', 'self.prep.in_key_list[start + i].key != 0;', 'vector registers and flags count'),
 # gprReadPorts and vecMemBudget together
 'G1-order': (SCHED, 'if use_budget { port_order[i] }', 'if use_budget && cfg.gpr_read_ports == 0 { port_order[i] }', 'the ports keep the order of the register reads'),
 'G2-no-waiter': (PREP, ' || (config.vec_mem_budget != 0 && config.gpr_read_ports != 0)', '', "without a uop that waits for an account, the budget's order is left out"),
 'G3-kind': (SCHED, 'port_order[j] = i as u8;', 'port_order[j] = self.sched.dispatch_order[i];', 'the kinds of the ports are mixed up'),
 'G4-chosen': (SCHED, 'let n = self.n_gpr_reads(u, clock);', 'let n = if use_budget && !may_dispatch(&self.prep, &self.uops, &budgets, u) { 0 } else { self.n_gpr_reads(u, clock) };', 'a uop that waits for its account is not counted'),
 'G5-goes': (SCHED, 'let n = self.n_gpr_reads(u, clock);', 'let u = if use_budget { queue.iter().map(|&Reverse(x)| x).filter(|&x| may_dispatch(&self.prep, &self.uops, &budgets, x)).min().unwrap_or(u) } else { u };\n                let n = self.n_gpr_reads(u, clock);', 'the uop that goes counts, not the oldest'),
 # zeroLatencyDestNotRead (the parameter of ADL-P and ADL-E, with the forms that only ICX has)
 'U1-read': (BUILD, "            && !rw(d, inp_n).contains('R')\n            && !outs", '            && !outs', 'operands that are read too'),
 'U2-mask': (BUILD, "            && !merges_under_mask(&entry.string)\n", '', 'forms that merge under a mask too'),
 'U3-blend': (BUILD, '!mnemonic.is_empty() && !blend &&', '!mnemonic.is_empty() &&', 'the mask blends merge'),
 'U4-pblend': (BUILD, ' || mnemonic.starts_with("VPBLENDM")', '', 'the integer mask blends merge'),
 'U5-off': (BUILD, 'if config.zero_latency_dest_not_read\n', 'if false && config.zero_latency_dest_not_read\n', 'the parameter does nothing'),
}

if __name__ == '__main__':
    import sys, os
    name, root = sys.argv[1], sys.argv[2]
    f, old, new, _ = BREAKS[name]
    p = os.path.join(root, f)
    s = open(p).read()
    assert s.count(old) == 1, (name, s.count(old))
    open(p, 'w').write(s.replace(old, new))
