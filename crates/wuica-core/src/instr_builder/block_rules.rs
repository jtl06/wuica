//! The last part of `getInstructions`: the rules that look at all instructions of the block, after its main loop.

use super::addresses::{address_line_key, bank_limited_loads, line_of, register_versions, split_load_patterns, Line, LineKey};
use super::mem_addr_of;
use super::port_dicts::{move_one_uop, replace_ports, within, Dict};
use crate::config::UArchConfig;
use crate::model::{ExtraUops, Instr, OpId, Operand, TpKey};

/// The instructions of the block, while the rules change them. Each method is one rule, and does nothing on a microarchitecture that does
/// not have it; `get_instructions` calls them in the order of the Python code.
pub(super) struct Block<'a> {
    pub(super) config: &'a UArchConfig,
    pub(super) operands: &'a [Operand],
    pub(super) instructions: Vec<Instr>,
    /// the `portData` of each instruction
    pub(super) port_data: Vec<Dict>,
}

impl Block<'_> {
    /// The finished instructions, with their port data.
    pub(super) fn into_instructions(self) -> Vec<Instr> {
        let mut instructions = self.instructions;
        for (instr, dict) in instructions.iter_mut().zip(self.port_data) {
            instr.port_data = dict;
        }
        instructions
    }

    /// (instruction, memory operand) of each operand in the lists that `of` selects
    fn mem_operands(&self, of: impl Fn(&Instr) -> &[OpId]) -> Vec<(usize, OpId)> {
        let mut found = Vec::new();
        for (i, instr) in self.instructions.iter().enumerate() {
            found.extend(of(instr).iter().map(|&op| (i, op)));
        }
        found
    }

    /// `loadLineSlots`: a load that can use all load ports gets only the first `loadLineSlots` of them, unless another load reads another
    /// part of the same line. With `loadBanks`, the loads that a cache bank limits get them instead ([`bank_limited_loads`]).
    pub(super) fn limit_ports_of_loads(&mut self, alignment_offset: i64) {
        let config = self.config;
        let Some(load_line_slots) = config.load_line_slots.filter(|&n| n != 0) else { return };
        // (instruction, line, displacement) for each load
        let loads: Vec<(usize, Line, i64)> = self
            .mem_operands(|instr| &instr.input_mem_operands)
            .into_iter()
            .map(|(i, op)| {
                let m = mem_addr_of(self.operands, op);
                (i, line_of(m), m.disp.unwrap_or(0))
            })
            .collect();
        let limited = if config.load_banks != 0 {
            let (before, end) = register_versions(&self.instructions, self.operands, true);
            Some(bank_limited_loads(&self.instructions, self.operands, &before, &end, config.load_banks == 1, alignment_offset))
        } else {
            None
        };
        let restricted_ports: String = config.load_ports.chars().skip(load_line_slots as usize).collect();
        for (i, line, offset) in &loads {
            let keeps_all_ports = match &limited {
                Some(limited) => !limited[*i],
                None => loads.iter().any(|(i2, l, o)| i2 != i && l == line && o != offset),
            };
            if keeps_all_ports {
                continue;
            }
            replace_ports(
                &mut self.port_data[*i],
                |pc| within(&config.load_ports, pc),
                |pc| pc.chars().filter(|&p| !restricted_ports.contains(p)).collect(),
            );
        }
    }

    /// `storeLineRestrictedPorts`: the store-data uop of a store to a line that no other store of the iteration writes cannot use these
    /// ports (nor those that only vector stores can use).
    pub(super) fn limit_ports_of_stores(&mut self) {
        let config = self.config;
        if config.store_line_restricted_ports.is_empty() {
            return;
        }
        // two stores of an iteration write the same line if their address registers hold the same values (register versions, see
        // register_versions; e.g., 'inc [rsp+rdx*4]' twice with 'movzx edx, al' between them: different lines)
        let (before, _) = register_versions(&self.instructions, self.operands, false);
        let stores: Vec<(usize, LineKey)> = self
            .mem_operands(|instr| &instr.output_mem_operands)
            .into_iter()
            .map(|(i, op)| (i, address_line_key(mem_addr_of(self.operands, op), &before[i])))
            .collect();
        let is_left = |p: char| !config.store_line_restricted_ports.contains(p) && !config.vector_store_data_ports.contains(p);
        for (i, line) in &stores {
            if stores.iter().any(|(i2, l)| i2 != i && l == line) {
                continue;
            }
            // also vector stores
            replace_ports(
                &mut self.port_data[*i],
                |pc| within(pc, &config.store_data_ports),
                |_| config.store_data_ports.chars().filter(|&p| is_left(p)).collect(),
            );
        }
    }

    /// The uops that only occupy ports (`extraUops`) and that this loop does not lose: removes them from the port data (AMD).
    pub(super) fn remove_extra_uops(&mut self) {
        let config = self.config;
        if !config.is_amd {
            return;
        }
        let (instructions, port_data) = (&self.instructions, &mut self.port_data);
        // the first multiplies and moves whose slots coincide with those of the microcoded instructions
        if config.alu_slot_microcode_covers {
            let cycles = |i: &Instr| {
                let of = |rule: &&(Vec<String>, i64, i64)| rule.0.iter().any(|p| i.instr_str.starts_with(p.as_str()));
                config.microcode_dispatch.iter().find(of).map_or(0, |rule| rule.1)
            };
            let covered: i64 = instructions.iter().map(cycles).filter(|&c| c > 1).sum();
            let loses_slots = |i: &Instr| matches!(i.extra_uops, Some(ExtraUops::Mul | ExtraUops::Move));
            for (i, dict) in instructions.iter().zip(&mut *port_data).filter(|x| loses_slots(x.0)).take(covered as usize) {
                if i.extra_uops == Some(ExtraUops::Mul) {
                    dict.retain(|(pc, _)| pc != "ad");
                    dict.iter_mut().filter(|(pc, _)| pc == "abcd").for_each(|(_, n)| *n = 1);
                } else {
                    dict.retain(|(pc, _)| !within(pc, "abcd"));
                }
            }
        }

        // the ALU slots that a move from a vector to a general-purpose register loses coincide with those of a widening multiply: the
        // first moves, one for each multiply, keep no integer uop
        let n_muls = instructions.iter().filter(|i| i.extra_uops == Some(ExtraUops::Mul)).count();
        let moves = instructions.iter().zip(port_data).filter(|(i, _)| i.extra_uops == Some(ExtraUops::Move));
        for (_, dict) in moves.take(n_muls) {
            dict.retain(|(pc, _)| !within(pc, "abcd"));
        }
    }

    /// `splitLoadCycles`: finds the loads that cross a cache line ([`split_load_patterns`]).
    pub(super) fn find_split_loads(&mut self) {
        if self.config.split_load_cycles == 0 {
            return;
        }
        let (before, end) = register_versions(&self.instructions, self.operands, false);
        split_load_patterns(&mut self.instructions, self.operands, &before, &end);
    }

    /// `narrowStorePenalty`: 8- and 16-bit stores in a block that writes at least two lines.
    pub(super) fn penalize_narrow_stores(&mut self) {
        let config = self.config;
        if config.narrow_store_penalty == 0 {
            return;
        }
        let mut lines: Vec<Line> = Vec::new();
        for (_, op) in self.mem_operands(|instr| &instr.output_mem_operands) {
            let line = line_of(mem_addr_of(self.operands, op));
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
        let is_narrow_store = |instr: &Instr| !instr.output_mem_operands.is_empty() && has_narrow_mem_operand(&instr.instr_str);
        let narrow = self.instructions.iter().position(is_narrow_store);
        if let (Some(narrow), true) = (narrow, lines.len() >= 2) {
            // modeled as a throughput limit for one of the narrow stores (with its own key, see Scheduler)
            let instr = &mut self.instructions[narrow];
            let old = instr.tp.unwrap_or(0.0);
            let limit = (lines.len() as i64 + config.narrow_store_penalty) as f64;
            instr.tp = Some(if limit > old { limit } else { old });
            instr.tp_key = TpKey::Own("narrowStore".to_string(), narrow);
        }
    }

    /// `isLastInstr`, `isNextToLastInstr`, and the instruction with the uop of the taken branch at the end of the loop
    /// (`secondTakenBranchPort`).
    pub(super) fn mark_last_instructions(&mut self) {
        let Some(last) = self.instructions.len().checked_sub(1) else { return };
        self.instructions[last].is_last_instr = true;
        if last > 0 {
            self.instructions[last - 1].is_next_to_last_instr = true;
        }
        if self.instructions[last].is_branch_instr && self.config.second_taken_branch_port.as_deref().is_some_and(|p| !p.is_empty()) {
            let with_branch_uop = self.instr_with_branch_uop(last);
            self.instructions[with_branch_uop].is_taken_branch_uop_instr = true;
        }
    }

    /// `takenBranchPort`: the uop of the branch at the end of the loop, which is taken, can only use this port.
    pub(super) fn use_taken_branch_port(&mut self) {
        let Some(taken_branch_port) = self.config.taken_branch_port.as_deref().filter(|p| !p.is_empty()) else { return };
        let Some(last) = self.instructions.len().checked_sub(1) else { return };
        if !self.instructions[last].is_branch_instr {
            return;
        }
        let with_branch_uop = self.instr_with_branch_uop(last);
        // ''.join(list(instructions[-1].portData.keys())[:1])
        let first_ports_of_last = self.port_data[last].first().map(|(p, _)| p.clone()).unwrap_or_default();
        let dict = &mut self.port_data[with_branch_uop];
        // the loop ends at the first item that is changed: the items before it are unchanged
        let found = dict.iter().position(|(p, _)| p.contains(taken_branch_port) && (*p == first_ports_of_last || with_branch_uop == last));
        if let Some(i) = found {
            move_one_uop(dict, i, taken_branch_port);
        }
    }

    /// `branchUopInstr`: the instruction that has the uop of the branch `last` at the end of the block. The uop of a macro-fused branch
    /// belongs to the previous instruction.
    fn instr_with_branch_uop(&self, last: usize) -> usize {
        if self.instructions[last].macro_fused_with_prev_instr && last > 0 {
            last - 1
        } else {
            last
        }
    }
}

/// `re.search(r'\(M(8|16)\b', instrStr)`
fn has_narrow_mem_operand(instr_str: &str) -> bool {
    let b = instr_str.as_bytes();
    let is_word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut start = 0;
    while let Some(pos) = instr_str[start..].find("(M") {
        let rest = &b[start + pos + 2..];
        for width in [&b"8"[..], &b"16"[..]] {
            if rest.starts_with(width) && rest.get(width.len()).is_none_or(|&c| !is_word(c)) {
                return true;
            }
        }
        start += pos + 2;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_mem_operands() {
        assert!(has_narrow_mem_operand("MOV (M8, R8l)"));
        assert!(has_narrow_mem_operand("MOV (M16, R16)"));
        assert!(has_narrow_mem_operand("ADD (M8, I8)"));
        assert!(has_narrow_mem_operand("SETZ (M8)"));
        assert!(!has_narrow_mem_operand("FSTP (M80)"));
        assert!(!has_narrow_mem_operand("MOV (M64, R64)"));
        assert!(!has_narrow_mem_operand("MOVZX (R32, M8)"));
        assert!(!has_narrow_mem_operand("MOVDQA (M128, XMM)"));
    }
}
