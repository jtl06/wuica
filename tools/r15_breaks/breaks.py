"""The deliberate breaks of the round-15 mechanisms: name -> (file, old, new, what it changes)."""
SCHED = 'crates/wuica-core/src/sim/scheduler.rs'
PREP = 'crates/wuica-core/src/sim/prep.rs'
BUILDER = 'crates/wuica-core/src/instr_builder.rs'
BREAKS = {
 'E1-map-last-match': (PREP, '.domain_bypass_delay_map\n                            .iter()\n                            .find(',
                       '.domain_bypass_delay_map\n                            .iter()\n                            .rev()\n                            .find(',
                       'the last matching entry of the domain map applies, not the first'),
 'E2-map-load': (SCHED, 'if !prod.has(pf::LOAD) && pi.map_domain != 0', 'if pi.map_domain != 0', 'a load uop as producer gets the map delay'),
 'E4-map-prefix-v': (PREP, "let pm = s.split(' ').next().unwrap_or(\"\");\n                    let pm = pm.strip_prefix('V').unwrap_or(pm);",
                     "let pm = s.split(' ').next().unwrap_or(\"\");", 'the prefix is matched with the leading V of a VEX mnemonic'),
 'E6-scalar-legacy': (PREP, "    let m = instr_str.split(' ').next().unwrap_or(\"\");\n    let m = m.strip_prefix('V').unwrap_or(m);\n    matches!(m.split('_')",
                      "    let m = instr_str.split(' ').next().unwrap_or(\"\");\n    matches!(m.split('_')", 'VMOVSS/VMOVSD are not scalar moves'),
 'E7-gprvec-all-pairs': (BUILDER, 'e.out.starts_with("REG") && gpr(&e.inp) != gpr(&e.out)', 'e.out.starts_with("REG")',
                         'the GPR-vector value replaces every register-to-register latency of the form'),
 'E8-gprvec-first-wins': (BUILDER, 'config.gpr_vec_latency_overrides.iter().rev().find(', 'config.gpr_vec_latency_overrides.iter().find(',
                          'the first entry of a string counts'),
 'E9-zero-any-regs': (BUILDER, 'if same_reg && config.gm_zero_idiom_no_port', 'if config.gm_zero_idiom_no_port',
                      'the forms with different registers take no port either'),
 'E10-movss-order': (BUILDER, '        rest.extend(last);\n', '        rest.splice(0..0, last);\n', 'the merged destination stays first among the inputs'),
 'E11-movss-same': (BUILDER, '    if config.movss_merge_latency != 0\n        && !same_reg\n', '    if config.movss_merge_latency != 0\n',
                    'MOVSS of a register to itself merges too'),
 'E12-dest-lat-1': (BUILDER, '.filter(|&&(_, o, _)| o == dest_op).map(|&(_, _, l)| l).max().unwrap_or(1);', '.filter(|&&(_, o, _)| o == dest_op).map(|_| 1).max().unwrap_or(1);',
                    'the destination is read with latency 1, not the instruction\'s'),
 'E13-dest-twice': (BUILDER, 'if !input_reg_operands.iter().any(|&op| canonical_reg(reg_of(operands, op)) == canon) {', 'if true {',
                    'the destination is added again when it is already an input'),
 'E14-flag-reglat-1': (BUILDER, 'instr_input_reg_operands.iter().map(|&(n, _)| lat_data.get(n, flag_operand, None).unwrap_or(1)).max().unwrap_or(1);',
                       'instr_input_reg_operands.iter().map(|_| 1).max().unwrap_or(1);', 'the new flag outputs get latency 1 from the registers'),
 'E15-flag-new-in-lat': (BUILDER, 'lat_set(&mut latencies, (in_op, out_op), 0);', 'lat_set(&mut latencies, (in_op, out_op), 1);',
                         'the old flags are an input of the register outputs too'),
 'E16-flag-no-split': (BUILDER, '                && non_mem_pcs.len() == 2\n', '                && non_mem_pcs.len() == 99\n', 'two-uop INC/DEC forms are not split'),
 'E17-wb-gpr-flags': (PREP, ".filter(|&&(o, _)| matches!(list.operands.get(o as usize), Some(Operand::Reg { reg, .. }) if is_gp_reg(&canonical_reg(reg))))",
                      ".filter(|&&(o, _)| !matches!(list.operands.get(o as usize), Some(Operand::Mem { .. })))",
                      'with wbGprOnly, flags and vector results count too'),
 'E18-wb-classes-ignored': (SCHED, '(if cfg.wb_fma_only { m & !(1u8 << cls) } else { m }) == 0', 'm == 0', 'results of the same class conflict too'),
 'E19-wb-cleanup-all': (SCHED, 'let keep = taken.split_off(&clock);', 'let keep = taken.split_off(&i64::MAX);',
                        'the cleanup drops every claim, also those of later cycles'),
 'E20-wb-no-claim': (SCHED, '*taken.entry(c).or_insert(0) |= 1u8 << cls;', 'let _ = (c, cls);', 'a dispatched uop does not take its result cycle'),
 'E21-wb-class2': (SCHED, 'wb_cycle.is_some_and(|c| c > clock + 1)', 'wb_cycle.is_some_and(|c| c > clock + 2)', 'class 2 starts at 3 cycles'),
 'E22-wb-newest': (SCHED, 'sorted.sort_unstable();\n', 'sorted.sort_unstable();\n                sorted.reverse();\n', 'the newest conflict-free uop goes first'),
 'E23-wb-stack-sync': (PREP, '                wb_lat: 1,\n                wb_gpr_lat: 1,\n', '                wb_lat: NO_WB,\n                wb_gpr_lat: NO_WB,\n',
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
