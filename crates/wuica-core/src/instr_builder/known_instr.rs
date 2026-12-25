//! The body of the loop over the table entries in `getInstructions`: the instruction object for a decoded instruction and the table entry
//! that matches it.
//!
//! The Python code reads a dozen values from the table entry into local variables (`uops`, `retireSlots`, `portData`, `latData`, ...) and
//! then changes them, rule by rule. Here they are the fields of [`TableValues`], and each rule is one of its methods. [`known_instr`]
//! lists the rules in the order of the Python code, which matters: later rules replace or depend on what earlier ones set.

use super::get_instructions::Decoded;
use super::instr_operands::{build_operands, InstrOperands, NamedOperands};
use super::port_dicts::{port_add, replace_ports, Dict, PortDicts, PortVariant};
use super::{iclass_of_iform, py_int, rw, Settings};
use crate::config::UArchConfig;
use crate::data::{InstrEntry, LatData, LatKind, PerfData};
use crate::decoded::DecodedInstr;
use crate::model::{ExtraUops, Instr, Operand, TpKey};
use crate::substr::has;
use crate::x64::{canonical_reg, canonical_reg_cow, is_gp_reg};
use std::borrow::Cow;

/// Returns the instruction and the dict object of its `portData`. The operands are added to `operands`.
pub(super) fn known_instr<'t>(
    dec: &Decoded,
    entry: &'t InstrEntry,
    settings: Settings,
    dicts: &mut PortDicts<'t>,
    operands: &mut Vec<Operand>,
) -> (Instr, usize) {
    // what the table says, for the variant of the instruction
    let mut values = TableValues::new(dec, entry, settings, dicts);
    values.override_reg_latencies();
    values.override_gpr_vec_latencies();
    values.remove_uop_of_zero_idiom();
    values.use_same_register_variant();
    values.use_indexed_address_variant();
    let merged_dest = values.merge_movss_destination();

    // what the renamer does without a port
    let named = NamedOperands::new(dec.d, &values.lat_data, merged_dest);
    values.eliminate_moves(&named);
    values.execute_folded_narrow_moves(&named);
    values.add_immediates_in_renamer(&named);

    let instr_operands = build_operands(dec, entry, settings.config, &values.lat_data, values.may_be_eliminated, &named, operands);

    // decoders and ports
    values.require_complex_decoder();
    values.remove_port_1_for_zmm();
    values.undo_micro_fusion();
    values.use_branch_ports();

    let mut instruction = values.new_instr(instr_operands);
    instruction.folded_input_reg = values.folded_input_reg(&named);
    instruction.slot_ports = values.slot_ports(&named, instruction.folded_input_reg.is_some());
    instruction.mem_renaming = values.is_mem_renamed(&named, &instruction);
    (instruction, values.port_ref)
}

/// What the table says about an instruction (`perfData`), after the rules that were applied so far. (`'t`: the instruction table)
struct TableValues<'a, 't> {
    // what the rules look at
    dec: &'a Decoded<'a>,
    d: &'a DecodedInstr,
    entry: &'t InstrEntry,
    /// `instrData['string'].split(' ')[0]`: the mnemonic of the table entry
    first_word: &'t str,
    perf: &'t PerfData,
    settings: Settings<'a>,
    config: &'a UArchConfig,
    dicts: &'a mut PortDicts<'t>,
    // the values
    uops: i64,
    retire_slots: i64,
    uops_mite: i64,
    uops_ms: i64,
    lat_data: Cow<'t, LatData>,
    /// `portData`: a dict object of `dicts`
    port_ref: usize,
    div_cycles: i64,
    complex_decoder: bool,
    n_available_simple_decoders: i64,
    tp: Option<f64>,
    /// `mayBeEliminated`: a move that the renamer can eliminate
    may_be_eliminated: bool,
}

impl<'a, 't> TableValues<'a, 't> {
    fn new(dec: &'a Decoded<'a>, entry: &'t InstrEntry, settings: Settings<'a>, dicts: &'a mut PortDicts<'t>) -> Self {
        let config = settings.config;
        let data = dicts.data;
        let perf = &data.perf_data[entry.perf_data];
        let mut tp = perf.tp;
        if config.experimental {
            if let Some(tp_ms) = perf.tp_ms.filter(|&t| t != 0.0) {
                // max(TP or 0, perfData['TP_MS'])
                let old = tp.unwrap_or(0.0);
                tp = Some(if tp_ms > old { tp_ms } else { old });
            }
        }
        TableValues {
            dec,
            d: dec.d,
            entry,
            first_word: entry.string.split(' ').next().unwrap_or(""),
            perf,
            settings,
            config,
            uops: perf.uops.unwrap_or(0),
            retire_slots: perf.ret_slots.unwrap_or(1),
            uops_mite: perf.uops_mite.unwrap_or(1),
            uops_ms: perf.uops_ms.unwrap_or(0),
            lat_data: perf.lat.as_ref().map_or_else(Cow::default, Cow::Borrowed),
            port_ref: match dicts.table_dict(entry.perf_data, PortVariant::Base) {
                Some(id) => id,
                None => dicts.new_dict(Dict::new()),
            },
            div_cycles: perf.div_c.unwrap_or(0),
            complex_decoder: perf.compl_dec.unwrap_or(0) != 0,
            n_available_simple_decoders: perf.s_dec.unwrap_or(config.n_decoders),
            tp,
            may_be_eliminated: false,
            dicts,
        }
    }

    /// `portData = {...}`
    fn set_ports(&mut self, dict: Dict) {
        self.port_ref = self.dicts.new_dict(dict);
    }

    /// `portData = perfData.get(key, portData)`
    fn set_ports_of_variant(&mut self, variant: PortVariant) {
        if let Some(id) = self.dicts.table_dict(self.entry.perf_data, variant) {
            self.port_ref = id;
        }
    }

    /// `regLatencyOverrides`: every register-to-register latency of the form (dict(...): the last entry of a string counts)
    fn override_reg_latencies(&mut self) {
        if let Some(&(_, v)) = self.config.reg_latency_overrides.iter().rev().find(|(s, _)| *s == self.entry.string) {
            for e in self.lat_data.to_mut().entries.iter_mut().filter(|e| e.kind.is_none()) {
                e.lat = v;
            }
        }
    }

    /// `gprVecLatencyOverrides`: the latencies between a GPR and a vector register operand (operand i = 'REGi') of the form
    /// (dict(...): the last entry of a string counts)
    fn override_gpr_vec_latencies(&mut self) {
        let s = self.entry.string.as_str();
        let Some(&(_, v)) = self.config.gpr_vec_latency_overrides.iter().rev().find(|(form, _)| *form == *s) else { return };
        let open = s.find('(').unwrap_or_else(|| panic!("ValueError: substring not found in {s:?}"));
        let ops: Vec<&str> = s.get(open + 1..s.len() - 1).unwrap_or("").split(',').map(str::trim).collect();
        let gpr = |k: &str| -> bool {
            let i = py_int(&k[3..]);
            match usize::try_from(i).ok().and_then(|i| ops.get(i)) {
                Some(op) => op.starts_with('R'),
                None => panic!("IndexError: list index out of range ({s:?}, {k})"),
            }
        };
        for e in self.lat_data.to_mut().entries.iter_mut().filter(|e| e.kind.is_none()) {
            if e.inp.starts_with("REG") && e.out.starts_with("REG") && gpr(&e.inp) != gpr(&e.out) {
                e.lat = v;
            }
        }
    }

    /// `gmZeroIdiomNoPort`: the zero idioms with these mnemonics are done by the renamer.
    fn remove_uop_of_zero_idiom(&mut self) {
        if self.config.gm_zero_idiom_no_port.iter().any(|m| m == self.first_word) && self.is_zero_idiom() {
            self.uops = 0;
            self.set_ports(Dict::new());
            if !self.dec.same_reg {
                self.lat_data = Cow::default();
            }
        }
    }

    /// All source registers are the same register. (Without `vecRegMap` also with a memory operand, which is wrong, and not with another
    /// destination: the configurations with that behavior are left as they are.)
    fn is_zero_idiom(&self) -> bool {
        let d = self.d;
        let mut sources = d.reg_operands.iter().filter(|(n, _)| rw(d, n).contains('R')).map(|(_, r)| r);
        match sources.next() {
            Some(first) if self.config.vec_reg_map => d.mem_operands.is_empty() && sources.all(|r| r == first),
            _ => self.dec.same_reg && !self.config.vec_reg_map,
        }
    }

    /// `if sameReg:` the values for equal register operands (the keys with the suffix `_SR`), where the table has them
    fn use_same_register_variant(&mut self) {
        if !self.dec.same_reg {
            return;
        }
        let perf = self.perf;
        self.uops = perf.uops_sr.unwrap_or(self.uops);
        self.retire_slots = perf.ret_slots_sr.unwrap_or(self.retire_slots);
        self.uops_mite = perf.uops_mite_sr.unwrap_or(self.uops_mite);
        self.uops_ms = perf.uops_ms_sr.unwrap_or(self.uops_ms);
        if let Some(l) = &perf.lat_sr {
            self.lat_data = Cow::Borrowed(l);
        }
        self.set_ports_of_variant(PortVariant::SameReg);
        self.div_cycles = perf.div_c_sr.unwrap_or(self.div_cycles);
        self.complex_decoder = perf.compl_dec_sr.map_or(self.complex_decoder, |c| c != 0);
        self.n_available_simple_decoders = perf.s_dec_sr.unwrap_or(self.n_available_simple_decoders);
        self.tp = perf.tp_sr.or(self.tp);
    }

    /// `if usesIndexedAddr:` the values for an address with an index register (the keys with the suffix `_I`), where the table has them
    fn use_indexed_address_variant(&mut self) {
        if !self.dec.uses_indexed_addr {
            return;
        }
        let perf = self.perf;
        self.uops = perf.uops_i.unwrap_or(self.uops);
        self.retire_slots = perf.ret_slots_i.unwrap_or(self.retire_slots);
        self.uops_mite = perf.uops_mite_i.unwrap_or(self.uops_mite);
        self.uops_ms = perf.uops_ms_i.unwrap_or(self.uops_ms);
        self.set_ports_of_variant(PortVariant::Indexed);
        self.div_cycles = perf.div_c_i.unwrap_or(self.div_cycles);
        self.complex_decoder = perf.compl_dec_i.map_or(self.complex_decoder, |c| c != 0);
        self.n_available_simple_decoders = perf.s_dec_i.unwrap_or(self.n_available_simple_decoders);
        self.tp = perf.tp_i.or(self.tp);
    }

    /// `movssMergeLatency`: legacy MOVSS/MOVSD between two vector registers read their destination, with this latency. Returns the name of
    /// the destination operand if the rule applies.
    fn merge_movss_destination(&mut self) -> Option<&'a str> {
        let (d, config) = (self.d, self.config);
        let mnem = self.first_word.split('_').next().unwrap_or("");
        if config.movss_merge_latency == 0
            || self.dec.same_reg
            || !matches!(mnem, "MOVSS" | "MOVSD")
            || !self.entry.string.ends_with("(XMM, XMM)")
            || !d.mem_operands.is_empty()
        {
            return None;
        }
        let mut dest = d.reg_operands.iter().filter(|(n, r)| rw(d, n).contains('W') && has(r, "XMM")).map(|(n, _)| n.as_str());
        let (Some(dest), None) = (dest.next(), dest.next()) else { return None };
        self.lat_data.to_mut().set(dest, dest, None, config.movss_merge_latency);
        Some(dest)
    }

    /// `movzxSpecialCase`: a MOVZX of the low byte of a register that this microarchitecture does not eliminate
    fn is_movzx_special_case(&self, named: &NamedOperands) -> bool {
        !self.config.movzx_high8_alias_can_be_eliminated
            && matches!(self.entry.string.as_str(), "MOVZX (R64, R8l)" | "MOVZX (R32, R8l)")
            && matches!(named.input_regs[0].1, "SPL" | "BPL" | "SIL" | "DIL" | "R12B" | "R13B" | "R14B" | "R15B")
    }

    /// `mayBeEliminated`: which moves the renamer can eliminate, and the values of those that it cannot
    fn eliminate_moves(&mut self, named: &NamedOperands) {
        let movzx_special_case = self.is_movzx_special_case(named);
        let is_reg_move = has(&self.entry.string, "MOV") && named.input_regs.len() == 1 && named.output_regs.len() == 1;
        self.may_be_eliminated = is_reg_move && !movzx_special_case && self.uops == 0;
        if self.may_be_eliminated || movzx_special_case {
            self.uops = self.perf.uops_sr.unwrap_or(self.uops);
            self.set_ports_of_variant(PortVariant::SameReg);
            if let Some(l) = &self.perf.lat_sr {
                self.lat_data = Cow::Borrowed(l);
            }
        }
        // isRegMove
        if self.config.experimental && is_reg_move && self.d.mem_operands.is_empty() {
            self.eliminate_reg_moves_experimental(named.input_regs[0].0, named.output_regs[0].0, movzx_special_case);
        }
    }

    /// The rules of the experimental configurations for a move from the register operand `inp` to the register operand `out`
    fn eliminate_reg_moves_experimental(&mut self, inp: &str, out: &str, movzx_special_case: bool) {
        let (config, same_reg) = (self.config, self.dec.same_reg);
        if !same_reg && self.uops != 0 && self.lat_data.get(inp, out, None).unwrap_or(1) == 0 {
            // e.g., movzx on Golden Cove: uops.info measured a latency of 0, i.e., the instruction is eliminated at rename
            self.may_be_eliminated = true;
        }
        if same_reg && config.same_reg_move_eliminated && iclass_of_iform(&self.d.iform) == "MOV" {
            // e.g., 'mov eax, eax' on Zen 3
            self.may_be_eliminated = true;
            self.uops = 0;
            self.set_ports(Dict::new());
            self.lat_data = Cow::default();
        } else if same_reg || (movzx_special_case && config.movzx_low4_not_eliminated) {
            // A move whose source and destination are the same register (e.g., 'mov eax, eax', 'movzx ebx, bl') is not eliminated;
            // for the experimental configurations, the instruction data does not always contain its same-register variant.
            self.may_be_eliminated = false;
            self.uops = self.uops.max(1);
            self.use_alu_ports_if_none();
            let lat = self.lat_data.get(inp, out, None).unwrap_or(1).max(1);
            self.lat_data.to_mut().set(inp, out, None, lat);
        }
    }

    /// `if not portData: portData = {''.join(ALUPorts[uArchConfig.name]): 1}`
    fn use_alu_ports_if_none(&mut self) {
        if self.dicts.is_empty(self.port_ref) {
            self.set_ports(vec![(self.settings.alu_ports(), 1)]);
        }
    }

    /// `foldedNarrowMoveExecutes`: what the uop does if the renamer does not eliminate it
    fn execute_folded_narrow_moves(&mut self, named: &NamedOperands) {
        if self.config.folded_narrow_move_executes && self.may_be_eliminated && self.entry.string.contains("(R32, R") {
            self.use_alu_ports_if_none();
            self.lat_data.to_mut().set(named.input_regs[0].0, named.output_regs[0].0, None, 1);
        }
    }

    /// `renamerImmediateLimit`: the renamer sets a register to an immediate below this limit, and adds it to one, without a uop.
    fn add_immediates_in_renamer(&mut self, named: &NamedOperands) {
        let (d, limit) = (self.d, self.config.renamer_immediate_limit);
        if limit <= 0 || named.output_regs.len() != 1 {
            return;
        }
        let in_range = |v: i64| -limit <= v && v < limit;
        let s = self.entry.string.as_str();
        // (C7 /0 id)
        if d.iform == "MOV_GPRv_IMMz" && s.starts_with("MOV (R64") && in_range(last_imm32(&d.opcode)) {
            self.uops = 0;
            self.set_ports(Dict::new());
        }
        let is_add = matches!(s, "ADD (R64, I32)" | "ADD (RAX, I32)" | "SUB (R64, I32)" | "SUB (RAX, I32)");
        if is_add && in_range(last_imm32(&d.opcode)) {
            // as the form with an 8-bit immediate
            self.uops = 0;
            self.set_ports(Dict::new());
            let reg = named.output_regs[0].0;
            self.lat_data.to_mut().set(reg, reg, None, 0);
        } else if s == "LEA_B_D32 (R64)" && !d.mem_operands.values().all(|m| in_range(m.disp.unwrap_or(0))) {
            self.uops = 1;
            self.set_ports(vec![(self.settings.alu_ports(), 1)]);
            for e in self.lat_data.to_mut().entries.iter_mut() {
                e.lat = 1;
            }
        }
    }

    /// `complexDecoder`: instructions with more than one uop, and `pop rsp`/`pop r12` (`pop5CRequiresComplexDecoder`,
    /// `pop5CEndsDecodeGroup`)
    fn require_complex_decoder(&mut self) {
        if self.uops_ms != 0 || self.uops_mite + self.uops_ms > 1 {
            self.complex_decoder = true;
        }
        if matches!(self.entry.string.as_str(), "POP (R16)" | "POP (R64)") && self.d.opcode.ends_with("5C") {
            self.complex_decoder |= self.config.pop5c_requires_complex_decoder;
            if self.config.pop5c_ends_decode_group {
                self.n_available_simple_decoders = 0;
            }
        }
    }

    /// If an instruction uses zmm registers, port 1 is not available for other vector instructions.
    fn remove_port_1_for_zmm(&mut self) {
        let applies = |p: &str| p.contains('1') && p != "1";
        if !self.dec.zmm_rule_applies || !self.dicts.any_key(self.port_ref, applies) {
            return;
        }
        self.port_ref = self.dicts.copy(self.port_ref);
        let dict = self.dicts.get_mut(self.port_ref);
        if self.config.zmm_ports_keep_order {
            // the instruction is split into the same uops with and without ZMM code
            for (p, u) in std::mem::take(dict) {
                port_add(dict, &if applies(&p) { p.replace('1', "") } else { p }, u);
            }
        } else {
            replace_ports(dict, applies, |p| p.replace('1', ""));
        }
    }

    /// `noMicroFusion`: each uop has its own place in the decoders and in the reorder buffer.
    fn undo_micro_fusion(&mut self) {
        if !self.settings.no_micro_fusion {
            return;
        }
        self.retire_slots = self.uops.max(self.uops_mite + self.uops_ms);
        self.uops_mite = self.retire_slots - self.uops_ms;
        if self.uops_mite > 4 {
            self.uops_ms += self.uops_mite - 4;
            self.uops_mite = 4;
        }
        if self.uops_mite > 1 {
            self.complex_decoder = true;
            self.n_available_simple_decoders =
                (5 - self.uops_mite).min(self.n_available_simple_decoders).min(if self.uops_ms != 0 { 0 } else { 3 });
        }
    }

    /// `branchPorts`: a new dict, in which the port combinations without a memory port become the branch ports
    fn use_branch_ports(&mut self) {
        let config = self.config;
        let Some(branch_ports) = config.branch_ports.as_deref().filter(|p| !p.is_empty()) else { return };
        if !matches!(self.d.category.as_str(), "COND_BR" | "UNCOND_BR") || self.dicts.is_empty(self.port_ref) {
            return;
        }
        let is_mem_port = |p: char| [&config.load_ports, &config.store_addr_ports, &config.store_data_ports].iter().any(|ports| ports.contains(p));
        let mut new_port_data = Dict::new();
        for (p, u) in self.dicts.items(self.port_ref) {
            let k = if p.chars().any(is_mem_port) { p.as_str() } else { branch_ports };
            port_add(&mut new_port_data, k, u);
        }
        self.set_ports(new_port_data);
    }

    /// `Instr(...)`: the instruction with these values and operands; the attributes that later rules set have their defaults.
    fn new_instr(&self, ops: InstrOperands) -> Instr {
        let (d, dec, entry) = (self.d, self.dec, self.entry);
        let iform = d.iform.as_str();
        Instr {
            is_unknown: false,
            asm: d.asm.clone(),
            opcode: d.opcode.clone(),
            pos_nominal_opcode: d.pos_nominal_opcode as i64,
            instr_str: entry.string.clone(),
            port_data: Vec::new(), // set at the end of get_instructions
            uops: self.uops,
            retire_slots: self.retire_slots,
            uops_mite: self.uops_mite,
            uops_ms: self.uops_ms,
            div_cycles: self.div_cycles,
            input_reg_operands: ops.input_regs,
            input_flag_operands: ops.input_flags,
            input_mem_operands: ops.input_mems,
            output_reg_operands: ops.output_regs,
            output_flag_operands: ops.output_flags,
            output_mem_operands: ops.output_mems,
            mem_addr_operands: ops.mem_addr_regs,
            agen_operands: ops.agens,
            latencies: ops.latencies,
            tp: self.tp,
            immediate: d.imm0,
            lcp_stall: dec.lcp_stall,
            implicit_rsp_change: dec.implicit_rsp_change,
            may_be_eliminated: self.may_be_eliminated,
            complex_decoder: self.complex_decoder,
            n_available_simple_decoders: Some(self.n_available_simple_decoders),
            has_lock_prefix: entry.has_lock_prefix(),
            is_branch_instr: dec.is_branch_instr,
            is_serializing_instr: SERIALIZING_IFORMS.contains(&iform),
            is_load_serializing: matches!(iform, "MFENCE" | "LFENCE"),
            is_store_serializing: matches!(iform, "MFENCE" | "SFENCE"),
            macro_fusible_with: match &entry.macro_fusible {
                Some(with) if !self.settings.no_macro_fusion => with.clone(),
                _ => Default::default(),
            },
            macro_fused_with_prev_instr: false,
            macro_fused_with_next_instr: false,
            cannot_be_in_dsb_due_to_jcc_erratum: false,
            folded_input_reg: None,
            slot_ports: None,
            mem_renaming: false,
            tp_key: TpKey::InstrStr(entry.string.clone()),
            extra_uops: self.perf.extra_uops.as_deref().and_then(ExtraUops::from_data),
            op_cache_fields: 0,
            split_load_pattern: None,
            store_commit_cycles: 0.0,
            is_taken_branch_uop_instr: false,
            is_next_to_last_instr: false,
            is_last_instr: false,
            uop_properties_list: Vec::new(),
            reg_merge_uop_properties_list: Vec::new(),
        }
    }

    /// `foldedInputReg` (`renameImmediateFolding`): the register to which the renamer adds the immediate of an ADD, SUB, INC, DEC or LEA
    /// without a uop
    fn folded_input_reg(&self, named: &NamedOperands) -> Option<String> {
        if !self.config.rename_immediate_folding || self.uops != 0 || self.may_be_eliminated || self.dec.same_reg {
            return None;
        }
        let &(_, output_reg) = named.output_regs.first()?;
        match iclass_of_iform(&self.d.iform) {
            "ADD" | "SUB" | "INC" | "DEC" => Some(canonical_reg(output_reg)),
            "LEA" => self.d.mem_operands.values().filter_map(|m| m.base.as_deref()).find(|b| !b.is_empty()).map(canonical_reg),
            _ => None,
        }
    }

    /// `slotPorts` (`portRankEliminated`): the ports among whose uops an instruction without a uop has a place all the same
    fn slot_ports(&mut self, named: &NamedOperands, has_folded_input_reg: bool) -> Option<String> {
        if !self.config.port_rank_eliminated {
            return None;
        }
        if self.uops == 0 && !self.may_be_eliminated {
            if has_folded_input_reg {
                return Some(self.settings.alu_ports());
            }
            if self.dec.same_reg {
                // the ports of the instruction with different registers, if that is a single uop
                let base = self.dicts.table_dict(self.entry.perf_data, PortVariant::Base)?;
                return match self.dicts.items(base).as_slice() {
                    [(p, 1)] => Some(p.clone()),
                    _ => None,
                };
            }
        }
        if self.may_be_eliminated && self.dicts.is_empty(self.port_ref) {
            // a move has its place among the uops with the same ports, whether it is eliminated or not
            let vector = named.output_regs.iter().any(|(_, r)| r.contains("MM"));
            return Some(if vector { "015".to_string() } else { self.settings.alu_ports() });
        }
        None
    }

    /// `memRenaming` (`memoryRenaming`): the instruction's load can be renamed: it gets the value of an earlier store without the latency
    /// of a load
    fn is_mem_renamed(&self, named: &NamedOperands, instruction: &Instr) -> bool {
        let config = self.config;
        let is_plain_load = !named.input_mems.is_empty() && named.output_mems.is_empty();
        let renamed = match config.memory_renaming.as_deref() {
            Some("data") => self.perf.mem_rename.unwrap_or(0) != 0,
            Some("latency") => {
                let mem_latencies = self.lat_data.entries.iter().filter(|e| e.kind == Some(LatKind::Mem) && e.inp == e.out).map(|e| e.lat);
                // loads into general-purpose registers are renamed as well
                let is_gpr_load = is_plain_load
                    && !named.output_regs.is_empty()
                    && named.output_regs.iter().all(|(_, r)| is_gp_reg(&canonical_reg_cow(r)));
                mem_latencies.min().is_some_and(|l| l <= 1) || is_gpr_load
            }
            _ => false,
        };
        if !renamed || !is_plain_load {
            return renamed;
        }
        // memRenamingWidths, memRenamingExcluded: the loads that are not renamed
        let width_excluded = config.mem_renaming_widths.as_ref().filter(|w| !w.is_empty()).is_some_and(|widths| {
            // the width of the access is not in memRenamingWidths
            !instruction.access_width().is_some_and(|w| widths.iter().any(|&x| i64::from(x) == w))
        });
        let iclass = iclass_of_iform(&self.d.iform);
        !(width_excluded || config.mem_renaming_excluded.iter().any(|x| x == iclass))
    }
}

/// the last four bytes of an instruction (hex digits) as a signed immediate
fn last_imm32(opcode: &str) -> i64 {
    let n = opcode.len();
    let bytes: Vec<u8> = (n - 8..n).step_by(2).map(|i| u8::from_str_radix(&opcode[i..i + 2], 16).unwrap()).collect();
    i64::from(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}
/// `UnknownInstr`: an instruction that is not in the table
pub(super) fn unknown_instr(d: &DecodedInstr) -> Instr {
    Instr {
        is_unknown: true,
        asm: d.asm.clone(),
        opcode: d.opcode.clone(),
        pos_nominal_opcode: d.pos_nominal_opcode as i64,
        instr_str: String::new(),
        port_data: Vec::new(),
        uops: 0,
        retire_slots: 1,
        uops_mite: 1,
        uops_ms: 0,
        div_cycles: 0,
        input_reg_operands: Vec::new(),
        input_flag_operands: Vec::new(),
        input_mem_operands: Vec::new(),
        output_reg_operands: Vec::new(),
        output_flag_operands: Vec::new(),
        output_mem_operands: Vec::new(),
        mem_addr_operands: Vec::new(),
        agen_operands: Vec::new(),
        latencies: Vec::new(),
        tp: None,
        immediate: Some(0),
        lcp_stall: false,
        implicit_rsp_change: 0,
        may_be_eliminated: false,
        complex_decoder: false,
        n_available_simple_decoders: None,
        has_lock_prefix: false,
        is_branch_instr: false,
        is_serializing_instr: false,
        is_load_serializing: false,
        is_store_serializing: false,
        macro_fusible_with: Default::default(),
        macro_fused_with_prev_instr: false,
        macro_fused_with_next_instr: false,
        cannot_be_in_dsb_due_to_jcc_erratum: false,
        folded_input_reg: None,
        slot_ports: None,
        mem_renaming: false,
        tp_key: TpKey::InstrStr(String::new()),
        extra_uops: None,
        op_cache_fields: 0,
        split_load_pattern: None,
        store_commit_cycles: 0.0,
        is_taken_branch_uop_instr: false,
        is_next_to_last_instr: false,
        is_last_instr: false,
        uop_properties_list: Vec::new(),
        reg_merge_uop_properties_list: Vec::new(),
    }
}

const SERIALIZING_IFORMS: &[&str] = &[
    "LFENCE",
    "CPUID",
    "IRET",
    "IRETD",
    "RSM",
    "INVD",
    "INVEPT_GPR64_MEMdq",
    "INVLPG_MEMb",
    "INVVPID_GPR64_MEMdq",
    "LGDT_MEMs64",
    "LIDT_MEMs64",
    "LLDT_MEMw",
    "LLDT_GPR16",
    "LTR_MEMw",
    "LTR_GPR16",
    "MOV_CR_CR_GPR64",
    "MOV_DR_DR_GPR64",
    "WBINVD",
    "WRMSR",
];

#[cfg(test)]
mod tests {
    use super::*;

    /// `renamerImmediateLimit`
    #[test]
    fn the_last_four_bytes_are_the_immediate() {
        for (opcode, imm) in [("4881C000FCFFFF", -1024), ("4805FF030000", 1023), ("48C7C000000080", i64::from(i32::MIN))] {
            assert_eq!(last_imm32(opcode), imm, "{opcode}");
        }
    }
}
