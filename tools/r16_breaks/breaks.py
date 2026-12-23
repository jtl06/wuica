"""The deliberate breaks of the round-16 mechanisms: name -> (file, old, new, what it changes)."""
CORE = 'crates/wuica-core/src/'
CAN, RULES, OFFSET, TERMS = (CORE + 'canonical/' + f for f in ('mod.rs', 'rules.rs', 'offset.rs', 'terms.rs'))
LINES, SEARCH, RENAMER = CORE + 'canonical/lines.rs', CORE + 'sim/store_search.rs', CORE + 'sim/renamer.rs'
COND, FACILE = CORE + 'mem_rename.rs', CORE + 'facile.rs'
BREAKS = {
 # the address of an operand
 'F1-rip-origin': (RULES, 'sum.offset = Offset::new(end_address).add(Offset::new(disp));', 'sum.offset = Offset::new(disp);',
                   'RIP-relative addresses do not count the position of the instruction'),
 'F2-rip-zero': (RULES, '        if disp != 0 {\n            sum.origin = Origin::Code;', '        if true {\n            sum.origin = Origin::Code;',
                 'displacement 0 is an address in the code, not a relocation'),
 'F3-lea-relocation': (CAN, 'Origin::RelocationOfInstr => self.terms.fresh(false).terms(),', 'Origin::RelocationOfInstr => origins[1],',
                       'each LEA of a relocation gives the same address'),
 'F4-push-address': (RULES, 'if is_store && instr.implicit_rsp_change != 0 &&', 'if false && is_store && instr.implicit_rsp_change != 0 &&',
                     'PUSH and CALL write at the old RSP'),
 'F5-implicit-rsp': (CAN, 'RspChange::Add(instr.implicit_rsp_change)', 'RspChange::None', 'the implicit change of RSP is not followed'),
 'F6-enter': (CAN, '"ENTER" | "LEAVE"', '"LEAVE"', 'ENTER changes RSP by a constant (LEAVE names RSP as an operand it writes, so dropping LEAVE here changes nothing)'),
 'F7-scale': (RULES, 'sum.factor = m.scale.filter(|&s| s != 0).unwrap_or(1) as i8;', 'sum.factor = 1;', 'the scale of the index is ignored'),
 'F8-address32': (RULES, 'any(|r| is_gp_reg(r) && reg_size(r) == 32)', 'any(|_| false)', 'a 32-bit address is not truncated'),
 # the values
 'F9-trunc-constant': (CAN, 'if terms == Terms::NONE && f.truncate {\n            offset = Offset::new(offset.mod_2_32());', 'if false {\n            offset = Offset::new(offset.mod_2_32());',
                       'a 32-bit constant does not wrap around'),
 'F10-trunc-again': (CAN, 'if terms == Terms::NONE || terms.as_symbol().is_some_and(|s| s.is_32_bit()) {', 'if terms == Terms::NONE {',
                     'a value that has 32 bits is another one after a 32-bit MOV'),
 'F11-movsxd': (CAN, 'self.derive(SEXT32, v.terms, Offset::ZERO, false).terms()', 'v.terms', 'MOVSXD is the same as a 32-bit MOV'),
 'F12-movsxd-constant': (CAN, 'offset: Offset::new(x as i32 as i64) }', 'offset: Offset::new(x) }', 'MOVSXD of a constant extends with zeros'),
 'F13-extend-offset': (CAN, 'Value::symbol(self.derive(operation, v.terms, v.offset, is_32_bit))', 'Value::symbol(self.derive(operation, v.terms, Offset::ZERO, is_32_bit))',
                       'MOVZX of x and of x + 1 give the same value'),
 'F14-extend-high8': (RULES, '(is_high8_reg(from) as u32) << 18', '0 << 18', 'MOVZX of CH and of CL give the same value'),
 'F15-bytes-below': (CAN, '                        below = v;\n                        bytes = (l, h);\n', '                        let _ = (v, l, h);\n',
                     'a second MOV CL, 3 gives a new value'),
 'F16-bytes-high': (RULES, '(_, true) => Rule::InsertBytes { reg, low: None, high: Some(bytes[0]) },', '(_, true) => Rule::InsertBytes { reg, low: Some(bytes[0]), high: None },',
                    'MOV CH writes the low byte'),
 'F17-bytes-16': (RULES, '(16, _) => Rule::InsertBytes { reg, low: Some(bytes[0]), high: Some(bytes[1]) },', '(16, _) => Rule::InsertBytes { reg, low: Some(bytes[0]), high: None },',
                  'MOV CX writes one byte'),
 'F18-sub-reg': (RULES, 'let sign = if mnemonic == "ADD" { 1 } else { -1 };', 'let sign = 1;', 'SUB adds'),
 'F19-zero-idiom': (RULES, '"XOR" | "SUB" if instr.immediate.is_none()', '"XOR" | "SUB" if false && instr.immediate.is_none()',
                    'XOR and SUB of a register and itself are not 0'),
 'F20-offset-zero': (OFFSET, 'self == Offset::ZERO', 'self.low == 0', 'an offset that is a multiple of 2^64 counts as 0'),
 'F21-stack-rbp': (CAN, '[RSP, RBP].contains(&(slot as Slot))', '[RSP].contains(&(slot as Slot))', "initPolicy 'stack': RBP starts like the other registers"),
 # loaded values
 'F22-store-width': (CAN, '|_, &mut (w, value)| known = (w == width).then_some(value)', '|_, &mut (w, value)| known = (w != 0).then_some(value)',
                     'a load gets a stored value of another width'),
 'F23-store-below': (CAN, 'offset: address.offset.wrapping_sub(7), ..address }, 7 + effect.bytes,', 'offset: address.offset, ..address }, effect.bytes,',
                     'a store does not overwrite a value that starts before it'),
 'F24-store-trunc': (CAN, '(width, if width == 64 { value } else { self.truncate(value) })', '(width, value)', 'a 32-bit store keeps the upper half'),
 'F25-load-replaces': (CAN, '                if v.0 != width {\n                    v.0 = 0;\n                }\n', '                let _ = (v, width);\n',
                       'a load whose value does not matter leaves a value of another width'),
 'F26-slots-of-bases': (CAN, 'bases_differ: init_policy == InitPolicy::Diff,', 'bases_differ: true,', 'addresses with different base registers always differ'),
 'F27-slots-written': (CAN, 'if instr.implicit_rsp_change != 0 { bit(RSP) } else { 0 }', '0', 'stack slots count as fixed although PUSH and POP move RSP'),
 'F28-slots-anywhere': (CAN, '        width & self.anywhere != 0\n            || width', '        width', 'a load through another register does not read a stack slot'),
 # the search
 'F29-overlap': (SEARCH, 'if info.has(pf::STORE_ADDR) && config.store_forward_overlap {', 'if false {', 'only a store to the same address counts'),
 'F30-oldest': (SEARCH, 'sbe > found.0', 'sbe < found.0', 'the oldest overlapping store counts'),
 'F31-reach': (SEARCH, 'distance < width(sbe) / 8', 'distance <= width(sbe) / 8', 'a store reaches one byte too far'),
 'F32-lines': (LINES, 'for k in 0..(first + n).div_ceil(64) {', 'for k in 0..1 {', 'a range of addresses is only looked up in its first line'),
 'F33-same-store': (RENAMER, 'canonical_only = store != sbe;', 'canonical_only = (store, distance) != (sbe, overlap_offset);',
                    'the distance of the canonical address counts for a store that both comparisons find'),
 # memory renaming
 'F34-latest': (COND, '(is_latest_store || !self.latest_store)', 'true', 'memRenamingLatestStore is ignored'),
 'F35-max': (COND, 'n_stores_between <= max', 'n_stores_between < max', 'one store less may be in between'),
 'F36-base-disp': (COND, 'AddressForms::BaseDisp => is_base_disp(address),\n            AddressForms::NoIndex => has_no_index(address),\n        }', 'AddressForms::BaseDisp => true,\n            AddressForms::NoIndex => has_no_index(address),\n        }', "'baseDisp' only asks about the store"),
 'F37-base-disp-store': (COND, 'AddressForms::BaseDisp => is_base_disp(address),\n            AddressForms::NoIndex => has_no_index(address),\n            _ => true,', 'AddressForms::NoIndex => has_no_index(address),\n            _ => true,', "'baseDisp' only asks about the load"),
 'F38-base-disp-rip': (COND, '.is_some_and(|b| b != "RIP")', '.is_some()', "RIP is a base register for 'baseDisp'"),
 'F39-rmw': (COND, 'load.output_mem_operands.is_empty() || address.index.is_none()', 'true', "'noIndexedRMW' is ignored"),
 'F40-for-all': (RENAMER, 'if canonical_only || order.for_all {', 'if canonical_only {', 'memRenamingRulesForAll is ignored'),
 'F41-match-renamed': (RENAMER, '(!canonical_only || order.canonical_match_renamed)', 'true', 'canonicalMatchRenamed is ignored'),
 # the dependency graph
 'F42-graph-rounds': (FACILE, 'n_prev_rounds: if canonical.is_some() { 8 } else { 2 },', 'n_prev_rounds: if canonical.is_some() { 7 } else { 2 },', 'the graph looks back 6 iterations, not 7'),
 'F43-graph-distance': (FACILE, 'distance: self.n_prev_rounds - w.round,', 'distance: (self.n_prev_rounds - w.round).min(1),', 'each edge spans one iteration at most'),
 'F44-graph-renamed': (FACILE, 'if load.mem_renaming && config.canonical_match_renamed {', 'if false {', 'the graph has the chains of renamed loads'),
}

if __name__ == '__main__':
    import sys, os
    name, root = sys.argv[1], sys.argv[2]
    f, old, new, _ = BREAKS[name]
    p = os.path.join(root, f)
    s = open(p).read()
    assert s.count(old) == 1, (name, s.count(old))
    open(p, 'w').write(s.replace(old, new))
