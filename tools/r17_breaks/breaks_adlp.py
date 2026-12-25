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
 # vecMemBudget: the class
 'B1-latency': (PREP_COSTS, '<= 1 || is_budget_op(instr_str))', '<= 1)', 'only operations with a latency of 1'),
 'B2-all-latencies': (PREP_COSTS, '&& ((if lat == NO_WB { 1 } else { lat }) <= 1 || is_budget_op(instr_str))', '', 'operations with any latency'),
 'B3-width': (PREP_COSTS, '        && has(instr_str, "YMM")\n', '', 'operations of any width'),
 'B4-ports': (PREP_UOPS, 'let only_p015 = mask != 0 && mask & !p015 == 0;', 'let only_p015 = mask != 0;', 'operations on any port'),
 # (that a divide is not in the class cannot be broken: its latency is above 1 anyway)
 'B6-names': (PREP_CLASSES, '"VPTEST",\n', '"VPTESTX",\n', 'VPTEST is not in the list'),
 'B7-no-latency': (PREP_COSTS, '(if lat == NO_WB { 1 } else { lat })', '(if lat == NO_WB { 9 } else { lat })', 'a uop without a latency is not in the class'),
 # the weights and what waits
 'B8-load-waits': (PREP_COSTS, 'cost(w.0, m.0, Some(1))', 'cost(w.0, m.0, None)', '256-bit loads do not wait'),
 'B9-store-waits': (PREP_COSTS, 'cost(w.2, m.1, Some(1))', 'cost(w.2, m.1, None)', '256-bit stores do not wait'),
 'B10-narrow-load': (PREP_COSTS, 'cost(w.1, 0, None)', 'cost(w.0, 0, None)', 'narrow loads cost as much as wide ones'),
 'B11-narrow-store': (PREP_COSTS, 'cost(w.3, 0, None)', 'cost(w.2, 0, None)', 'narrow stores cost as much as wide ones'),
 'B12-weight': (PREP_COSTS, 'cost(100, 0, Some(0))', 'cost(99, 0, Some(0))', 'an operation costs 99'),
 # the accounts
 'B13-cap': (SCHED, '(*b + cycles * cfg.vec_mem_budget).min(cfg.vec_mem_budget_cap)', '*b + cycles * cfg.vec_mem_budget', 'no cap'),
 'B14-zero': (SCHED_DISPATCH, 'budgets[a as usize] > 0)', 'budgets[a as usize] >= 0)', 'an account of 0 is enough'),
 'B15-first': (SCHED_DISPATCH, 'filter(|&u| may(u)).min()', 'filter(|&u| may(u)).max()', 'the youngest uop that does not wait'),
 'B16-block': (SCHED_DISPATCH, 'self.sched.ready_uops(queue).iter().map(|&Reverse(u)| u).filter(|&u| may(u)).min()', 'None', 'the port waits with its oldest uop'),
 'B17-port-order': (SCHED_DISPATCH, 'while j > 0 && key(port_order[j - 1]) > k {', 'while false && j > 0 && key(port_order[j - 1]) > k {', 'the ports go in their usual order'),
 'B18-memory-first': (SCHED_DISPATCH, '(self.prep.p015 >> p & 1, self.sched', '(0, self.sched', 'loads and stores do not go first'),
 'B19-age': (SCHED_DISPATCH, '.peek().map_or(0, |&Reverse(u)| u));', '.peek().map_or(0, |_| 0u32));', 'the ports of a group go in their usual order'),
 'B20-wb': (SCHED_DISPATCH, 'if !in_use.any || s.may_go(in_use, prop) {', 'if true {', 'ports with write-back conflicts have no budget'),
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
