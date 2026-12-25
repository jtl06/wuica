"""The deliberate breaks of the round-12 mechanisms: name -> (file, old, new, what it changes)."""
PREP_BUILD = 'crates/wuica-core/src/sim/prep/builder.rs'
BREAKS = {
 'C1-scale1-complex': ('crates/wuica-core/src/instr_builder/uop_properties.rs', 'm.scale.filter(|&s| s != 0).unwrap_or(1) > 1', 'm.scale.filter(|&s| s != 0).unwrap_or(1) >= 1',
                       'an index with scale 1 counts as complex'),
 'C2-no-disp-check': ('crates/wuica-core/src/instr_builder/uop_properties.rs', '(truthy(&m.base) && m.disp.is_some_and(|d| d != 0))', 'truthy(&m.base)',
                      'base and index are complex without a displacement'),
 'C3-no-index-check': ('crates/wuica-core/src/instr_builder/uop_properties.rs', 'truthy(&m.index) && (m.scale', '(m.scale',
                       'a scale counts without an index'),
 'C4-positive-delay': ('crates/wuica-core/src/instr_builder/uop_properties.rs', 'if config.complex_address_load_delay != 0 && ', 'if config.complex_address_load_delay > 0 && ',
                       'a negative delay is ignored'),
 'C5-key-equality': ('crates/wuica-core/src/instr_builder/get_instructions.rs', 'instruction.instr_str.starts_with(p.as_str())', 'instruction.instr_str == *p',
                     'a key matches by equality instead of by prefix'),
 'C6-key-first-wins': ('crates/wuica-core/src/instr_builder/get_instructions.rs', 'instruction.tp_key = TpKey::InstrStr(key.clone());\n        }',
                       'instruction.tp_key = TpKey::InstrStr(key.clone());\n            break;\n        }', 'the first matching key wins'),
 'C7-key-own-resource': (PREP_BUILD, 'let TpKey::InstrStr(s) = key else', 'let (false, TpKey::InstrStr(s)) = (true, key) else',
                         "a key named 'div' or 'port' + p gets a resource of its own"),
 'C8-queue-full': ('crates/wuica-core/src/sim/scheduler.rs', 'c + self.cfg.issue_width > *size', 'c + self.cfg.issue_width >= *size',
                   'a scheduler queue is full one entry early'),
}

if __name__ == '__main__':
    import sys, os
    name, root = sys.argv[1], sys.argv[2]
    f, old, new, _ = BREAKS[name]
    p = os.path.join(root, f)
    s = open(p).read()
    assert s.count(old) == 1, (name, s.count(old))
    open(p, 'w').write(s.replace(old, new))
