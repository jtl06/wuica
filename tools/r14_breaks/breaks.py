"""The deliberate breaks of the round-14 mechanisms: name -> (file, old, new, what it changes)."""
KNOWN_INSTR = 'crates/wuica-core/src/instr_builder/known_instr.rs'
FRONT = 'crates/wuica-core/src/sim/frontend.rs'
PREP_CLASSES = 'crates/wuica-core/src/sim/prep/classes.rs'
BYPASS_TABLE = 'crates/wuica-core/src/sim/prep/bypass_table.rs'
BREAKS = {
 'D1-aes-store': (BYPASS_TABLE, 'let to = if is_store_data { 0 } else { instr.to };', 'let to = instr.to;', 'the store-data uop of an AES result gets the delay'),
 'D2-aes-load': (BYPASS_TABLE, 'let from = if is_load { 0 } else { instr.from };', 'let from = instr.from;', 'a load uop as producer counts'),
 'D3-aes-one-way': (BYPASS_TABLE, '        t.push(Row::new(any(VECTOR).but_not(AES), any(AES), c).any_register());\n', '', 'only out of an AES round, not into one'),
 # (the consumer's test cannot be broken visibly: every instruction that reads the result of an AES round names a vector register)
 'D4-aes-any-producer': (BYPASS_TABLE, 'any(VECTOR).but_not(AES), any(AES), c', 'all_but(AES), any(AES), c', 'a producer that is not a vector instruction counts (the address of an AES round with a memory operand)'),
 'D5-aes-last': (PREP_CLASSES, 'let rest = rest.strip_prefix("LAST").unwrap_or(rest);\n    rest.starts_with', 'rest.starts_with',
                 'AESENCLAST and AESDECLAST are not rounds'),
 'D6-vec-zmm': (PREP_CLASSES, 'has(instr_str, "XMM") || has(instr_str, "YMM") || has(instr_str, "ZMM")\n', 'has(instr_str, "XMM") || has(instr_str, "YMM")\n',
                'an instruction with only ZMM operands is not a vector instruction'),
 'D7-sha-load': (BYPASS_TABLE, 'let from = if is_load { 0 } else { instr.from };', 'let from = instr.from;', 'a load uop as producer of the source counts'),
 'D8-sha-self': (BYPASS_TABLE, 'all_but(SHA1RNDS4), any(SHA1RNDS4)', 'all_but(0), any(SHA1RNDS4)', 'the source from another SHA1RNDS4 gets the delay'),
 'D9-sha-dest': (BYPASS_TABLE, '.when(When::OnlyRead)', '', 'the destination of SHA1RNDS4 gets the delay too'),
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
