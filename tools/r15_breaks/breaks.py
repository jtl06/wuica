"""The deliberate breaks of the round-15 mechanisms: name -> (file, old, new, what it changes)."""
SCHED = 'crates/wuica-core/src/sim/scheduler.rs'
KNOWN_INSTR = 'crates/wuica-core/src/instr_builder/known_instr.rs'
OPERANDS = 'crates/wuica-core/src/instr_builder/instr_operands.rs'
UOP_PROPS = 'crates/wuica-core/src/instr_builder/uop_properties.rs'
PREP_CLASSES = 'crates/wuica-core/src/sim/prep/classes.rs'
PREP_INSTR = 'crates/wuica-core/src/sim/prep/instr_info.rs'
PREP_UOPS = 'crates/wuica-core/src/sim/prep/uop_props.rs'
SCHED_BYPASS = 'crates/wuica-core/src/sim/scheduler/bypass.rs'
SCHED_DISPATCH = 'crates/wuica-core/src/sim/scheduler/dispatch.rs'
BREAKS = {
 'E1-map-last-match': (PREP_INSTR, '.domain_bypass_delay_map\n            .iter()\n            .find(',
                       '.domain_bypass_delay_map\n            .iter()\n            .rev()\n            .find(',
                       'the last matching entry of the domain map applies, not the first'),
 'E2-map-load': (SCHED_BYPASS, 'if !self.prod.has(pf::LOAD) && dp != 0 && dc != 0 && dp != dc { self.prod_instr.map_delay', 'if dp != 0 && dc != 0 && dp != dc { self.prod_instr.map_delay', 'a load uop as producer gets the map delay'),
 'E4-map-prefix-v': (PREP_INSTR, 'let pm = s.split(\' \').next().unwrap_or("");\n    let pm = pm.strip_prefix(\'V\').unwrap_or(pm);',
                     "let pm = s.split(' ').next().unwrap_or(\"\");", 'the prefix is matched with the leading V of a VEX mnemonic'),
 'E6-scalar-legacy': (PREP_CLASSES, "    let m = instr_str.split(' ').next().unwrap_or(\"\");\n    let m = m.strip_prefix('V').unwrap_or(m);\n    matches!(m.split('_')",
                      "    let m = instr_str.split(' ').next().unwrap_or(\"\");\n    matches!(m.split('_')", 'VMOVSS/VMOVSD are not scalar moves'),
 'E7-gprvec-all-pairs': (KNOWN_INSTR, 'e.out.starts_with("REG") && gpr(&e.inp) != gpr(&e.out)', 'e.out.starts_with("REG")',
                         'the GPR-vector value replaces every register-to-register latency of the form'),
 'E8-gprvec-first-wins': (KNOWN_INSTR, 'config.gpr_vec_latency_overrides.iter().rev().find(', 'config.gpr_vec_latency_overrides.iter().find(',
                          'the first entry of a string counts'),
 'E9-zero-any-regs': (KNOWN_INSTR, 'any(|m| m == self.first_word) && self.is_zero_idiom()', 'any(|m| m == self.first_word)',
                      'the forms with different registers take no port either'),
 'E10-movss-order': (OPERANDS, '            rest.extend(last);\n', '            rest.splice(0..0, last);\n', 'the merged destination stays first among the inputs'),
 'E11-movss-same': (KNOWN_INSTR, '        if config.movss_merge_latency == 0\n            || self.dec.same_reg\n', '        if config.movss_merge_latency == 0\n',
                    'MOVSS of a register to itself merges too'),
 'E12-dest-lat-1': (OPERANDS, '.filter(|&&(_, o, _)| o == dest_op).map(|&(_, _, l)| l).max().unwrap_or(1);', '.filter(|&&(_, o, _)| o == dest_op).map(|_| 1).max().unwrap_or(1);',
                    'the destination is read with latency 1, not the instruction\'s'),
 'E13-dest-twice': (OPERANDS, 'if self.ops.input_regs.iter().any(|&op| canonical_reg(reg_of(self.operands, op)) == canon) {', 'if false {',
                    'the destination is added again when it is already an input'),
 'E14-flag-reglat-1': (OPERANDS, 'self.named.input_regs.iter().map(|&(n, _)| self.table_latency(n, flags, None)).max().unwrap_or(1);',
                       'self.named.input_regs.iter().map(|_| 1).max().unwrap_or(1);', 'the new flag outputs get latency 1 from the registers'),
 'E15-flag-new-in-lat': (OPERANDS, 'set_latency(&mut self.ops.latencies, in_op, out_op, 0)', 'set_latency(&mut self.ops.latencies, in_op, out_op, 1)',
                         'the old flags are an input of the register outputs too'),
 'E16-flag-no-split': (UOP_PROPS, 'self.is_register_form(2) && ', 'self.is_register_form(99) && ', 'two-uop INC/DEC forms are not split'),
 'E17-wb-gpr-flags': (PREP_UOPS, '.filter(|&&(o, _)| matches!(list.operands.get(o as usize), Some(Operand::Reg { reg, .. }) if is_gp_reg(&canonical_reg_cow(reg))))\n        .map(',
                      '.filter(|&&(o, _)| !matches!(list.operands.get(o as usize), Some(Operand::Mem { .. })))\n        .map(',
                      'with wbGprOnly, flags and vector results count too'),
 'E18-wb-classes-ignored': (SCHED_DISPATCH, '(if cfg.wb_fma_only { m & !(1u8 << cls) } else { m }) == 0', 'm == 0', 'results of the same class conflict too'),
 'E19-wb-stale': (SCHED_DISPATCH, 'let m = if entry.0 == cycle { entry.1 } else { 0 };', 'let m = entry.1;', 'a claim of an earlier cycle at the same place counts'),
 'E20-wb-no-claim': (SCHED_DISPATCH, '*entry = (cycle, m | 1u8 << cls);', 'let _ = &entry;', 'a dispatched uop does not take its result cycle'),
 'E21-wb-class2': (SCHED_DISPATCH, 'cls == 0 && lat > 1 {', 'cls == 0 && lat > 2 {', 'class 2 starts at 3 cycles'),
 'E22-wb-newest': (SCHED, 'sorted.sort_unstable();\n', 'sorted.sort_unstable();\n        sorted.reverse();\n', 'the newest conflict-free uop goes first'),
 'E23-wb-stack-sync': (PREP_UOPS, '            wb_lat: 1,\n            wb_gpr_lat: 1,\n', '            wb_lat: NO_WB,\n            wb_gpr_lat: NO_WB,\n',
                       'stack-sync uops take no result cycle'),
 'E24-least-loaded': (SCHED, 'let assignment = if cfg.is_amd || cfg.port_assignment.as_deref() == Some("leastLoaded") {',
                      'let assignment = if cfg.is_amd {', "portAssignment 'leastLoaded' is ignored"),
}

if __name__ == '__main__':
    import sys, os
    name, root = sys.argv[1], sys.argv[2]
    f, old, new, _ = BREAKS[name]
    p = os.path.join(root, f)
    s = open(p).read()
    assert s.count(old) == 1, (name, s.count(old))
    open(p, 'w').write(s.replace(old, new))
