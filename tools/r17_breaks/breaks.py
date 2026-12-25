"""The deliberate breaks of the round-17 mechanisms: name -> (file, old, new, what it changes)."""
CORE = 'crates/wuica-core/src/'
CACHE, FRONT, MOD = CORE + 'sim/op_cache.rs', CORE + 'sim/frontend.rs', CORE + 'sim/mod.rs'
STORE, SCHED, BUILD, CAN = CORE + 'store_commit.rs', CORE + 'sim/scheduler.rs', CORE + 'instr_builder.rs', CORE + 'canonical/mod.rs'
BREAKS = {
 # the entries of the op cache (that a fused branch takes no slot cannot be broken: it has no macro-ops either)
 'C1-set': (CACHE, 'div_euclid(64).rem_euclid(sets)', 'div_euclid(32).rem_euclid(sets)', 'blocks of 32 bytes choose the set'),
 'C2-rmw': (CACHE, 'is_rmw || (instr', '(instr', 'a read-modify-write instruction takes the slots of its macro-ops'),
 'C3-indexed': (CACHE, 'instr.output_mem_operands.iter().any(has_index) &&', 'false && instr.output_mem_operands.iter().any(has_index) &&', 'an indexed store takes the slots of its macro-ops'),
 'C4-indexed-vector': (CACHE, '&& instr.input_reg_operands.iter().all(is_gpr)', '|| instr.input_reg_operands.iter().any(|o| false && is_gpr(o))', 'an indexed vector store takes two slots'),
 'C6-fused-field': (CACHE, '(instr.is_branch_instr || instr.macro_fused_with_next_instr) as i64', 'instr.is_branch_instr as i64', 'a fused branch has no field'),
 'C7-nop': (CACHE, 'instr.instr_str.starts_with("NOP")', 'false', 'the displacement of a NOP is a field'),
 'C8-imm64': (CACHE, 'instr.op_cache_fields + is_64_bit_immediate as i64', 'instr.op_cache_fields + 0 * is_64_bit_immediate as i64', 'a 64-bit immediate is one field'),
 'C9-branch-field': (CACHE, '(instr.is_branch_instr || instr.macro_fused_with_next_instr) as i64', 'instr.macro_fused_with_next_instr as i64', 'a branch has no field'),
 'C10-two-slots': (CACHE, 'n_uops.min(2)', 'n_uops', 'an instruction can take more than two slots'),
 'C11-field-slots': (CACHE, '(fields - cfg.op_cache_entry_fields + 1).div_euclid(2).max(0)', '(fields - cfg.op_cache_entry_fields).max(0)', 'each field beyond the free ones costs a slot'),
 'C12-field-round': (CACHE, 'fields - cfg.op_cache_entry_fields + 1)', 'fields - cfg.op_cache_entry_fields)', 'a single field beyond the free ones is free'),
 # the 64-byte lines of the code: opCacheLinesAhead, linesPerGroup, branchesPerGroup
 'L1-ahead': (CACHE, '(self.ahead + 1).min(cfg.op_cache_lines_ahead)', 'cfg.op_cache_lines_ahead', 'all lines are there at once'),
 'L2-most': (CACHE, '(self.ahead + 1).min(cfg.op_cache_lines_ahead)', 'self.ahead + 1', 'any number of lines is generated ahead'),
 'L3-crossing': (FRONT, 'self.inst_len(inst) + branch_len - 1).div_euclid(64)', '0 * (self.inst_len(inst) + branch_len)).div_euclid(64)', 'an instruction that crosses is only in its first line'),
 'L4-fused': (FRONT, '.map_or(0, |i| i.len);', '.map_or(0, |i| 0 * i.len);', 'the fused branch does not count for the lines'),
 'L5-group-lines': (CORE + 'sim/renamer.rs', 'n_lines > self.cfg.lines_per_group &&', 'n_lines > self.cfg.lines_per_group + 1 &&', 'one more line per group'),
 'L6-group-first': (CORE + 'sim/renamer.rs', ' && group.lines != 0)', ')', 'the first instruction of a group can be too long for it'),
 'L7-group-round': (CORE + 'sim/renamer.rs', '(round, line) > last_line {\n                n_lines', 'line > last_line.1 {\n                n_lines', 'the lines of the next iteration are those of this one'),
 'L8-group-branches': (CORE + 'sim/renamer.rs', 'branches > self.cfg.branches_per_group)', 'branches > self.cfg.branches_per_group + 1)', 'one more branch per group'),
 'L9-group-pair': (CORE + 'sim/renamer.rs', 'has(inf::BRANCH | inf::MACRO_FUSED_NEXT) as i64', 'has(inf::BRANCH) as i64', 'a fused pair is no branch'),
 # which entries are held
 'C13-ways': (CACHE, 'demand.iter().all(|&n| n <= ways)', 'demand.iter().all(|&n| n < ways)', 'a loop that fills a set exactly is followed'),
 'C14-lru': (CACHE, '                held.remove(at);\n', '                held.remove(at);\n                held.insert(0, i);\n                continue;\n', 'a hit makes an entry the oldest'),
 'C15-fill': (CACHE, 'if n_fills == fill_entries {', 'if n_fills > fill_entries {', 'one entry more is written'),
 'C16-fill-hit': (CACHE, '                n_fills += 1;', '                n_fills += hit.is_none() as i64;', 'entries that hit after the miss do not count'),
 'C17-period': (CACHE, 'return points.split_off(first);', 'let _ = first;\n            return points;', 'the first iterations belong to the pattern'),
 'C18-min-iterations': (MOD, 'max(2 * op_cache_period + 4)', 'max(op_cache_period)', 'fewer iterations are simulated'),
 'C19-whole-periods': (MOD, 'if op_cache_period != 0 && last', 'if false && last', 'the throughput is not measured over whole periods'),
 # delivery
 'C20-entry-end': (FRONT, ' || self.fe.op_cache_miss.hits == Some(0) {', ' {', 'the entry goes on behind the first miss'),
 'C21-new-round': (CACHE, 'self.fe.op_cache_rnd as usize % miss.points.len()', '(self.fe.op_cache_rnd as usize + 1) % miss.points.len()', 'the pattern is one iteration ahead'),
 'C22-bytes-limit': (CACHE, '(2 * c.decode_bytes).min(', '(8 * c.decode_bytes).min(', 'more bytes wait for the decoders'),
 'C23-bytes-reset': (CACHE, '            self.fetched_bytes = 0;\n', '', 'bytes are left from the last miss'),
 'C24-clock-reset': (CACHE, '            self.last_decode_clock = clock;\n', '', 'bytes are fetched while the op cache delivers'),
 'C25-long': (CACHE, '(n != 0 && n_bytes > c.decode_long_instr_bytes)', '(n_bytes > 15 + n)', 'a long instruction is decoded at any place'),
 'C26-instrs': (CACHE, 'for n in 0..c.decode_instrs {', 'for n in 0..=c.decode_instrs {', 'one instruction more is decoded per cycle'),
 'C27-microcode': (CACHE, 'c.microcode_ops != 0 && n_uops > c.microcode_ops', 'false', 'a microcoded instruction does not hold up the decoders'),
 'C28-round-end': (CACHE, '            if self.fe.op_cache_round.0 == self.fe.op_cache_round.1 {\n                return;\n            }\n        }\n', '            if self.fe.op_cache_round.0 == self.fe.op_cache_round.1 {\n                self.fe.op_cache_round = self.new_round();\n            }\n        }\n',
                   'the decoders go on behind the taken branch'),
 # stores: the runs
 'S1-wide': (STORE, 'key != Some(new_key) || wide || s.size >= block', 'key != Some(new_key)', 'two wide stores to one block are one run'),
 'S2-wide-before': (STORE, ' || wide || s.size >= block {', ' || s.size >= block {', 'a narrow store joins the run of the wide one before it'),
 'S3-in-part': (STORE, 'b != 0 && b != self.unit_mask', 'b != 0', 'whole units wait too'),
 'S4-previous': (STORE, 'previous_key != Some(key) && ', '', 'the run before counts as well'),
 'S5-window': (STORE, 'next - r.0 >= window', 'next - r.0 > window', 'the window is one cycle longer'),
 'S6-units': (STORE, 'r.1 == key && r.2 & in_part != 0', 'r.1 == key', 'other units of the block wait too'),
 'S7-delay': (STORE, 'next = time + delay;', 'next += delay;', 'the delay comes on top of a cycle'),
 'S8-cross': (STORE, 'let part_end = end.min((pos / block + 1) * block);', 'let part_end = end;\n                    let part_end = part_end.min(pos + block);', 'a store that crosses a block writes one run'),
 # the iterations (aligning the terms that change from iteration to iteration too would only change the first one, which does not count)
 'S9-step': (STORE, '(block as usize / step as usize).max(2)', '2usize', 'the alignments repeat every second iteration'),
 'S10-warmup': (STORE, 'let warmup = period + 2;', 'let warmup = 0;', 'the first iterations count'),
 'S11-start': (STORE, '(-(widest.offset as i128)).rem_euclid(widest.size.min(8) as i128) as i64', '0', 'pointers are multiples of 8'),
 'S12-widest': (STORE, 's.size > w.size', 's.size >= w.size', 'the last of the widest stores is aligned'),
 'S14-best': (STORE, 'best as f64 / n > first.len() as f64 / 2.0', 'best as f64 / n > first.len() as f64', 'the search stops at one store per cycle'),
 'S15-keep': (STORE, 'None => start[terms] = before,', 'None => {\n                    let _ = before;\n                }', 'the last alignment that was tried is kept'),
 'S16-width': (STORE, 'if size != 0 {', 'if size != 0 && size <= 32 {', 'stores of more than 32 bytes are left out'),
 'S17-code': (STORE, 'InitPolicy::Diff, true, alignment_offset)', 'InitPolicy::Diff, true, 0)', 'the code starts at a multiple of 64'),
 'S18-loaded': (STORE, 'InitPolicy::Diff, true, alignment_offset)', 'InitPolicy::Diff, false, alignment_offset)', 'two loads of one pointer give two pointers'),
 'S19-first-store': (BUILD, 'position(|i| !i.output_mem_operands.is_empty()) {\n            let blocks_loads', 'rposition(|i| !i.output_mem_operands.is_empty()) {\n            let blocks_loads', 'the limit is at the last store'),
 # the alignments that the search leaves out
 'S22-shape-split': (STORE, 'if pos % block + s.size > block {', 'if false && pos % block + s.size > block {', 'alignments that split other stores are left out'),
 'S23-shape-follows': (STORE, '(follows && first == last_block) as u8', '(follows && first < last_block) as u8', 'alignments that join other stores are left out'),
 'S24-shape-unit': (STORE, 'shape.push((start % unit) as u8);', '', 'alignments at another place in the unit are left out'),
 # the limit
 'S20-block': (SCHED, 'if flags & pf::FIRST_STORE_COMMIT != 0 && self.sched', 'if false && self.sched', 'the first store does not wait'),
 'S21-add': (SCHED, 'self.sched.blocked_resources[r] += self.prep.store_commit_cycles;', 'self.sched.blocked_resources[r] = self.prep.store_commit_cycles;', 'what is left of the last iteration is dropped'),
}

from breaks_adlp import BREAKS_ADLP
BREAKS.update(BREAKS_ADLP)

if __name__ == '__main__':
    import sys, os
    name, root = sys.argv[1], sys.argv[2]
    f, old, new, _ = BREAKS[name]
    p = os.path.join(root, f)
    s = open(p).read()
    assert s.count(old) == 1, (name, s.count(old))
    open(p, 'w').write(s.replace(old, new))
