"""The deliberate breaks of ADL-P's round-17 mechanisms (part of breaks.py): name -> (file, old, new, what it changes)."""
CORE = 'crates/wuica-core/src/'
SCHED = CORE + 'sim/scheduler.rs'
OPERANDS, BLOCK_RULES = CORE + 'instr_builder/instr_operands.rs', CORE + 'instr_builder/block_rules.rs'
FRONT, RENAME = CORE + 'sim/frontend.rs', CORE + 'sim/renamer.rs'
NOT_READ = '&& !self.output_dict.is_empty()\n            && self.output_dict.iter().'
PREP_CLASSES, PREP_COSTS, PREP_UOPS = CORE + 'sim/prep/classes.rs', CORE + 'sim/prep/costs.rs', CORE + 'sim/prep/uop_props.rs'
SCHED_BYPASS, SCHED_DISPATCH = CORE + 'sim/scheduler/bypass.rs', CORE + 'sim/scheduler/dispatch.rs'
BYPASS_TABLE = CORE + 'sim/prep/bypass_table.rs'
BREAKS_ADLP = {
 # zeroLatencyDestNotRead
 'D1-off': (OPERANDS, 'self.config.zero_latency_dest_not_read\n', 'false && self.config.zero_latency_dest_not_read\n', 'the destination is an input'),
 'D2-read': (OPERANDS, "&& !rw(self.dec.d, inp_n).contains('R')\n            && !self.output_dict", '&& !self.output_dict', 'registers that are read are left out too'),
 # (that a missing latency does not count as 0 cannot be broken: no instruction of the tables tells it apart)
 'D4-any': (OPERANDS, NOT_READ + 'all(', NOT_READ + 'any(', 'one latency of 0 is enough'),
 # wbMaxOvertakes
 'O1-off-by-one': (SCHED_DISPATCH, '*n > max\n', '*n >= max\n', 'one cycle fewer'),
 'O2-more': (SCHED_DISPATCH, '*n > max\n', '*n > max + 1\n', 'one cycle more'),
 'O3-keep': (SCHED_DISPATCH, '            s.wb_waits.remove(&u);\n', '            s.wb_waits.clear();\n', 'a dispatched uop resets all counts'),
 # fastAddDelaysAllInputs
 'F1-one-input': (BYPASS_TABLE, '.whole_uop(cfg.fast_add_delays_all_inputs)', '.whole_uop(false)', 'only the input of the add is late'),
 'F2-twice': (SCHED_BYPASS, 'whole_uop = whole_uop.max(Some(row.cycles));', 'whole_uop = whole_uop.max(Some(row.cycles));\n                input += row.cycles;', 'the input of the add is late twice'),
 # foldedShiftPortCycles
 'H1-one-less': (SCHED_DISPATCH, 's.blocked_resources[1 + port] = cfg.folded_shift_port_cycles as f64;', 's.blocked_resources[1 + port] = cfg.folded_shift_port_cycles as f64 - 1.0;', 'one cycle fewer'),
 'H2-all': (SCHED_DISPATCH, 'if cfg.folded_shift_port_cycles != 0 && uop.folded_in != 0 && prop.has(pf::FOLD_SHIFT) && gets_register_later() {', 'if cfg.folded_shift_port_cycles != 0 && prop.has(pf::FOLD_SHIFT) {', 'every shift occupies its port'),
 'H3-condition': (SCHED, '                || cfg.folded_shift_port_cycles != 0\n                || prep.tp_key_blocks_port', '                || prep.tp_key_blocks_port', 'the port is only checked if split loads or 256-bit accesses can block it (ADL-P has split loads)'),
 # unlaminatedStartEntries
 'U1-later': (RENAME, 'n_entries >= cfg.unlaminated_start_entries', 'n_entries > cfg.unlaminated_start_entries', 'one entry later'),
 'U2-laminated': (RENAME, 'cfg.unlaminated_start_entries != 0 && fused_uops.len() > 1 &&', 'cfg.unlaminated_start_entries != 0 &&', 'all entries have the limit'),
 'U3-uops': (RENAME, '            n_entries += 1;\n            self.sched', '            n_entries += fused_uops.len() as i64;\n            self.sched', 'uops are counted, not entries'),
 # activityWindow
 'B1-trigger': (SCHED_DISPATCH, 'cost[i] > limits[i].0)', 'cost[i] > limits[i].0 + 20000)', 'the stop comes later'),
 'B2-length': (SCHED_DISPATCH, '(cost[i] + limits[i].1 / 2) / limits[i].1)', '(cost[i] + limits[i].1 / 2) / limits[i].1 + 1)', 'a stop is one cycle longer'),
 'B3-rounding': (SCHED_DISPATCH, '(cost[i] + limits[i].1 / 2) / limits[i].1', 'cost[i] / limits[i].1', 'the length of a stop is rounded down'),
 'B4-window': (SCHED_DISPATCH, '} else if clock - start >= cfg.activity_window {', '} else if clock - start > cfg.activity_window {', 'a window is one cycle longer'),
 'B5-no-window': (SCHED_DISPATCH, '} else if clock - start >= cfg.activity_window {', '} else if false {', 'the window never starts again without a stop'),
 'B6-cycle': (SCHED_DISPATCH, 'self.window.1[0] += per_cycle;', 'self.window.1[0] += per_cycle / 2;', 'a cycle counts half'),
 'B7-uop': (SCHED_DISPATCH, 'self.sched.window.1[0] += prop.window_cost[0];', 'self.sched.window.1[0] += prop.window_cost[0] + 5;', 'every uop costs more'),
 'B8-issue': (FRONT, ' && !self.sched.is_stopped(clock)', '', 'the renamer goes on during a stop'),
 'B9-dispatch': (SCHED_DISPATCH, '            applicable = 0;\n        }\n\n        let mut gpr_reads_left', '            applicable &= !1;\n        }\n\n        let mut gpr_reads_left', 'only port 0 stops'),
 'B10-license': (PREP_COSTS, 'has(instr_str, "YMM") && instr_str.strip_prefix(', 'false && instr_str.strip_prefix(', 'nothing raises the license'),
 'B11-periods': (CORE + 'sim/mod.rs', 'if end - retired(r)? > 2 * config.activity_window {', 'if r != last_relevant_round {', 'the throughput is not over whole periods'),
 'B12-skipped': (SCHED, 'for c in clock + 1..=clock + n {', 'for c in clock + 1..=clock {', 'the window stands still in the cycles that the simulator skips'),
 # secondTakenBranchPort
 'T1-third': (SCHED, 'if n_taken_branches % 2 == 1 {', 'if n_taken_branches == 1 {', 'only the second branch of a cycle'),
 'T2-usage': (SCHED, 'if usage < self.sched.port_usage[port] {', 'if usage <= self.sched.port_usage[port] {', 'also with equal usage'),
 'T3-always': (SCHED, 'if usage < self.sched.port_usage[port] {', 'if usage >= 0 {', 'always the second port'),
 'T4-cycle': (SCHED, 'if n_taken_branches % 2 == 1 {', 'if n_taken_branches % 2 == 0 {', 'the first branch of a cycle'),
 'T5-fused': (BLOCK_RULES, 'let with_branch_uop = self.instr_with_branch_uop(last);\n            self.instructions[with_branch_uop].is_taken', 'let with_branch_uop = last;\n            self.instructions[with_branch_uop].is_taken', 'a macro-fused branch does not count'),
 # storePairFoldedOffsets
 'P1-old': (SCHED_DISPATCH, 'if self.cfg.store_pair_folded_offsets {', 'if false && self.cfg.store_pair_folded_offsets {', 'the rule without folded offsets'),
 'P2-base': (RENAME, 'if base(a.0) != base(b.0) || base(a.1) != base(b.1) || a.2 != b.2 {', 'if base(a.0) != base(b.0) || a.2 != b.2 {', 'another index does not matter'),
 'P3-scale': (RENAME, 'offset(a.1) * a.2.filter(|&s| s != 0).unwrap_or(1) as i128', 'offset(a.1)', 'the offset of the index is not scaled'),
 'P4-distance': (RENAME, '(eff(a) - eff(b)).abs() < 64', '(eff(a) - eff(b)).abs() <= 64', '64 bytes apart is the same line'),
 'P5-disp': (RENAME, 'a.3.unwrap_or(0) as i128 + offset(a.0)', 'offset(a.0)', 'the displacement does not count'),
 'P6-other-scale': (RENAME, ' || base(a.1) != base(b.1) || a.2 != b.2 {', ' || base(a.1) != base(b.1) {', 'another scale does not matter'),
 # preDecodeBlockSize 32
 'X1-split': (FRONT, '(64, 32, 2)', '(64, 16, 4)', 'the blocks stay at 16 bytes'),
 'X2-crossing': (FRONT, 'has(inf::BRANCH) && self.crosses_predec_block_boundary(last, predec_bs) {', 'has(inf::BRANCH) && self.crosses_predec_block_boundary(last, 16) {', 'a branch ends in the next block if it crosses 16 bytes'),
 'X3-opcode': (FRONT, 'offset_of_nominal_opcode >= block_size {', 'offset_of_nominal_opcode >= 16 {', 'the opcode is behind the block if it is behind 16 bytes'),
 'X4-opcode-offset': (FRONT, 'py_mod(self.inst_addr(inst), block_size) + self.prep', 'py_mod(self.inst_addr(inst), 16) + self.prep', 'the offset in 16 bytes'),
}
