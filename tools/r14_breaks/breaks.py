"""The deliberate breaks of the round-14 mechanisms: name -> (file, old, new, what it changes)."""
KNOWN_INSTR = 'crates/wuica-core/src/instr_builder/known_instr.rs'
FRONT = 'crates/wuica-core/src/sim/frontend.rs'
PREP_CLASSES = 'crates/wuica-core/src/sim/prep/classes.rs'
SCHED_BYPASS = 'crates/wuica-core/src/sim/scheduler/bypass.rs'
BREAKS = {
 'D1-aes-store': (SCHED_BYPASS, 'if self.cfg.aes_bypass_delay == 0 || self.cons.has(pf::STORE_DATA) {',
                  'if self.cfg.aes_bypass_delay == 0 {',
                  'the store-data uop of an AES result gets the delay'),
 'D2-aes-load': (SCHED_BYPASS, 'if !self.prod.has(pf::LOAD) && both_vec', 'if both_vec', 'a load uop as producer counts'),
 'D3-aes-one-way': (SCHED_BYPASS, '(fp & inf::AES != 0) != (fc & inf::AES != 0)', '(fp & inf::AES != 0) && (fc & inf::AES == 0)',
                    'only out of an AES round, not into one'),
 # (the consumer's test cannot be broken visibly: every instruction that reads the result of an AES round names a vector register)
 'D4-aes-any-producer': (SCHED_BYPASS, 'fp & inf::VEC_OP != 0 && fc & inf::VEC_OP != 0;', 'fc & inf::VEC_OP != 0;',
                         'a producer that is not a vector instruction counts (the address of an AES round with a memory operand)'),
 'D5-aes-last': (PREP_CLASSES, 'let rest = rest.strip_prefix("LAST").unwrap_or(rest);\n    rest.starts_with', 'rest.starts_with',
                 'AESENCLAST and AESDECLAST are not rounds'),
 'D6-vec-zmm': (PREP_CLASSES, 'has(instr_str, "XMM") || has(instr_str, "YMM") || has(instr_str, "ZMM")\n', 'has(instr_str, "XMM") || has(instr_str, "YMM")\n',
                'an instruction with only ZMM operands is not a vector instruction'),
 'D7-sha-load': (SCHED_BYPASS, '&& !self.prod.has(pf::LOAD)\n            && !self.prod_instr.has(inf::SHA1RNDS4)',
                 '&& !self.prod_instr.has(inf::SHA1RNDS4)', 'a load uop as producer of the source counts'),
 'D8-sha-self': (SCHED_BYPASS, '            && !self.prod_instr.has(inf::SHA1RNDS4)\n', '',
                 'the source from another SHA1RNDS4 gets the delay'),
 'D9-sha-dest': (SCHED_BYPASS, '&& self.cons.src_only_in & (1u32.checked_shl(i).unwrap_or(0)) != 0\n', '\n',
                 'the destination of SHA1RNDS4 gets the delay too'),
 'D10-lat-all-kinds': (KNOWN_INSTR, '*s == self.entry.string) {\n            for e in self.lat_data.to_mut().entries.iter_mut().filter(|e| e.kind.is_none()) {',
                       '*s == self.entry.string) {\n            for e in self.lat_data.to_mut().entries.iter_mut() {',
                       'memory and address latencies are overridden too'),
 'D11-lat-first-wins': (KNOWN_INSTR, 'config.reg_latency_overrides.iter().rev().find(', 'config.reg_latency_overrides.iter().find(',
                        'the first entry of a string counts'),
 'D12-sets-full-early': (FRONT, 'if demand[&st] > ways {', 'if demand[&st] >= ways {', 'a set that is exactly full counts as overfilled'),
 'D13-sets-retain-less': (FRONT, 'if *u + entries[i] <= retain {', 'if *u + entries[i] < retain {', 'an overfilled set keeps one entry less'),
 'D14-sets-lsd': (FRONT, '            self.find_cacheable_addresses(&cache_blocks_for_first_round);\n            if let Some(sets) = self.cfg.dsb_sets {\n                self.apply_dsb_sets(&cache_blocks_for_first_round, sets)?;\n            }\n',
                  '            self.find_cacheable_addresses(&cache_blocks_for_first_round);\n', 'the per-set rule is not applied (sanity: every case of the rule fails)'),
}

if __name__ == '__main__':
    import sys, os
    name, root = sys.argv[1], sys.argv[2]
    f, old, new, _ = BREAKS[name]
    p = os.path.join(root, f)
    s = open(p).read()
    assert s.count(old) == 1, (name, s.count(old))
    open(p, 'w').write(s.replace(old, new))
