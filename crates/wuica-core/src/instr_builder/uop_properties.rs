//! `computeUopProperties` (`uiCA.py`): the uops of each instruction, from its port data, operands and latencies.
//!
//! The table only gives latencies between the operands of the whole instruction. The uops are made up so that they reproduce them: load
//! uops, then the uops without a memory access, then store uops, connected by pseudo operands.

use super::{mem_addr_of, new_operand, reg_of};
use crate::config::UArchConfig;
use crate::decoded::MemAddr;
use crate::model::{port_name, ExtraUops, Instr, OpId, Operand, PortName, UopProperties};
use std::collections::{BTreeMap, VecDeque};

/// `computeUopProperties`
pub(super) fn compute_uop_properties(instructions: &mut [Instr], operands: &mut Vec<Operand>, config: &UArchConfig) {
    for instr in instructions.iter_mut().filter(|instr| !instr.macro_fused_with_prev_instr) {
        instr.uop_properties_list = UopBuilder::new(instr, operands, config).uops();
    }
}

/// `UopProperties(instr, possiblePorts, inputOperands, outputOperands, {})` with the defaults of the other attributes
pub(super) fn uop_properties(
    possible_ports: Option<Vec<PortName>>,
    input_operands: Vec<OpId>,
    output_operands: Vec<OpId>,
) -> UopProperties {
    UopProperties {
        possible_ports,
        input_operands,
        output_operands,
        latencies: Vec::new(),
        div_cycles: 0,
        is_load_uop: false,
        forward_delay: 0,
        forward_fail_delay: 0,
        is_store_address_uop: false,
        mem_addr: None,
        is_store_data_uop: false,
        is_first_uop_of_instr: false,
        is_last_uop_of_instr: false,
        is_reg_merge_uop: false,
    }
}

/// A uop that has all its results one cycle after its inputs
fn one_cycle_uop(possible_ports: Option<Vec<PortName>>, input_operands: Vec<OpId>, output_operands: Vec<OpId>) -> UopProperties {
    let latencies = output_operands.iter().map(|&op| (op, 1)).collect();
    UopProperties { latencies, ..uop_properties(possible_ports, input_operands, output_operands) }
}

/// The possible ports of a uop with the port combination `pc`: one character each
fn ports(pc: &str) -> Option<Vec<PortName>> {
    let mut names = Vec::with_capacity(pc.len());
    names.extend(pc.chars().map(port_name));
    Some(names)
}

fn concat(a: &[OpId], b: &[OpId]) -> Vec<OpId> {
    a.iter().chain(b).copied().collect()
}

/// Makes the uops of one instruction.
struct UopBuilder<'a, 'o> {
    instr: &'a Instr,
    operands: &'o mut Vec<Operand>,
    config: &'a UArchConfig,
    /// the port combination of each uop, by what the uop does (`loadPcs`, `storeAddressPcs`, `storeDataPcs`, `nonMemPcs`)
    load_pcs: Vec<&'a str>,
    store_address_pcs: Vec<&'a str>,
    store_data_pcs: Vec<&'a str>,
    non_mem_pcs: Vec<&'a str>,
    /// the values that the load uops give to the uops without a memory access, and those that these give to the store uops
    load_pseudo_ops: Vec<OpId>,
    store_pseudo_ops: Vec<OpId>,
}

/// The uops without a memory access, in the order in which they are issued: `before`, `base`, `after`, and behind the uops of the store
/// `behind_store`.
struct NonMemUops {
    /// they make values that `base` needs
    before: Vec<UopProperties>,
    /// makes the results of the instruction
    base: UopProperties,
    /// the others: they only occupy ports, unless a rule gives them a result
    after: Vec<UopProperties>,
    behind_store: Option<UopProperties>,
}

/// Latencies between the inputs and outputs of the uops without a memory access (`adjustedLatencies`)
struct AdjustedLatencies(Vec<((OpId, OpId), i64)>);

impl AdjustedLatencies {
    fn set(&mut self, in_op: OpId, out_op: OpId, lat: i64) {
        match self.0.iter_mut().find(|(k, _)| *k == (in_op, out_op)) {
            Some((_, l)) => *l = lat,
            None => self.0.push(((in_op, out_op), lat)),
        }
    }

    fn get(&self, in_op: OpId, out_op: OpId) -> i64 {
        self.0.iter().find(|(k, _)| *k == (in_op, out_op)).map_or(1, |(_, l)| *l)
    }
}

impl<'a, 'o> UopBuilder<'a, 'o> {
    fn new(instr: &'a Instr, operands: &'o mut Vec<Operand>, config: &'a UArchConfig) -> Self {
        let mut b = UopBuilder {
            instr,
            operands,
            config,
            load_pcs: Vec::new(),
            store_address_pcs: Vec::new(),
            store_data_pcs: Vec::new(),
            non_mem_pcs: Vec::new(),
            load_pseudo_ops: Vec::new(),
            store_pseudo_ops: Vec::new(),
        };
        for (pc, n) in &instr.port_data {
            let uses_any = |config_ports: &str| config_ports.chars().any(|p| pc.contains(p));
            let list = if uses_any(&config.store_addr_ports) {
                &mut b.store_address_pcs
            } else if uses_any(&config.load_ports) {
                &mut b.load_pcs
            } else if uses_any(&config.store_data_ports) {
                &mut b.store_data_pcs
            } else {
                &mut b.non_mem_pcs
            };
            for _ in 0..*n {
                list.push(pc.as_str());
            }
        }
        // each store has a store-address and a store-data uop: the address uop can be one of those on the load ports
        while b.store_data_pcs.len() > b.store_address_pcs.len() {
            if let Some(pc) = b.load_pcs.pop() {
                b.store_address_pcs.push(pc);
            } else {
                b.store_data_pcs.pop();
            }
        }
        b
    }

    /// `instr.UopPropertiesList`
    fn uops(mut self) -> Vec<UopProperties> {
        // nonMemUopProps need to come after loadUopProps, and storeUopProps after nonMemUopProps because of PseudoOps and micro-fusion
        let mut list = self.load_uops();
        let store_uops = self.store_uops();
        self.put_divider_uop_first();
        let mut behind_store = None;
        if self.is_register_and_flags_pair() {
            list.extend(self.register_and_flags_uops());
        } else if self.is_shift_with_flag_merge() {
            list.extend(self.shift_with_flag_merge_uops());
        } else if !self.non_mem_pcs.is_empty() {
            let uops = self.non_mem_uops();
            list.extend(uops.before);
            list.push(uops.base);
            list.extend(uops.after);
            behind_store = uops.behind_store;
        }
        list.extend(store_uops);
        list.extend(behind_store);

        for _ in 0..(self.instr.retire_slots - list.len() as i64) {
            list.push(uop_properties(None, Vec::new(), Vec::new()));
        }
        let Some(last) = list.len().checked_sub(1) else {
            panic!("IndexError: instruction {:?} has no uops and no retire slots", self.instr.asm);
        };
        list[0].is_first_uop_of_instr = true;
        list[last].is_last_uop_of_instr = true;
        list
    }

    /// `latencies.get((i, o))` (the keys of `instr.latencies` are unique)
    fn latency(&self, i: OpId, o: OpId) -> Option<i64> {
        self.instr.latencies.iter().find(|&&(a, b, _)| a == i && b == o).map(|&(_, _, l)| l)
    }

    /// `instr.instrStr.split(' ')[0]`
    fn mnemonic(&self) -> &'a str {
        self.instr.instr_str.split(' ').next().unwrap_or("")
    }

    /// The address of the `i`-th load or store: that of the `i`-th memory operand, or of the last one if there are fewer
    fn mem_addr(&self, mem_operands: &[OpId], i: usize) -> Option<MemAddr> {
        let last = mem_operands.len().checked_sub(1)?;
        Some(mem_addr_of(self.operands, mem_operands[i.min(last)]).clone())
    }

    /// `loadUopProps`
    fn load_uops(&mut self) -> Vec<UopProperties> {
        let instr = self.instr;
        let mut uops = Vec::new();
        for i in 0..self.load_pcs.len() {
            let output_operands = if !self.non_mem_pcs.is_empty() {
                let out_op = new_operand(self.operands, Operand::Pseudo);
                self.load_pseudo_ops.push(out_op);
                vec![out_op]
            } else {
                instr.output_reg_operands.clone()
            };
            let mem_addr = self.mem_addr(&instr.input_mem_operands, i);
            uops.push(UopProperties {
                latencies: self.load_uop_latencies(&output_operands, mem_addr.as_ref()),
                is_load_uop: true,
                mem_addr,
                forward_delay: self.forward_delay(),
                forward_fail_delay: self.config.store_forward_fail_delay,
                ..uop_properties(ports(self.load_pcs[i]), instr.mem_addr_operands.clone(), output_operands)
            });
        }
        uops
    }

    fn load_uop_latencies(&self, output_operands: &[OpId], mem_addr: Option<&MemAddr>) -> Vec<(OpId, i64)> {
        let config = self.config;
        let mut latencies: Vec<(OpId, i64)> = output_operands.iter().map(|&o| (o, config.load_latency)).collect(); // ToDo: actual latencies
        if config.is_amd && self.non_mem_pcs.is_empty() {
            // e.g., vector loads have a higher latency than integer loads
            for (out_op, l) in latencies.iter_mut() {
                // max(...) of the latencies from the address registers; the first of equal elements, which are equal numbers
                *l = self.instr.mem_addr_operands.iter().filter_map(|&a| self.latency(a, *out_op)).max().unwrap_or(config.load_latency);
            }
        }
        if config.complex_address_load_delay != 0 && mem_addr.is_some_and(is_complex_address) {
            // (`uopLatencies[outOp] += delay` for each output operand)
            for o in output_operands {
                if let Some(e) = latencies.iter_mut().find(|e| e.0 == *o) {
                    e.1 += config.complex_address_load_delay;
                }
            }
        }
        latencies
    }

    /// `forwardDelay` of the load uops: how much later than a load from the cache a load has the value of an earlier store
    fn forward_delay(&self) -> i64 {
        let (instr, config) = (self.instr, self.config);
        if !instr.output_mem_operands.is_empty() {
            return self.rmw_forward_delay();
        }
        if let Some(d) = config.load_op_forward_delay.filter(|_| !self.non_mem_pcs.is_empty()) {
            return d;
        }
        let mut delay = config.store_forward_delay;
        if let Some(delays) = config.vector_store_forward_delay.as_ref().filter(|d| !d.is_empty()) {
            // forwarding into a vector register (vectorStoreForwardDelay): [xmm, ymm] by the widest vector output register
            let vec_out: Vec<&str> =
                instr.output_reg_operands.iter().map(|&op| reg_of(self.operands, op)).filter(|r| r.contains("MM")).collect();
            if !vec_out.is_empty() {
                let wide = vec_out.iter().any(|r| r.starts_with("YMM") || r.starts_with("ZMM"));
                delay += delays[usize::from(wide && config.wide_store_forward_delay == 0)];
            }
        }
        delay
    }

    /// `forwardDelay` for the load of an instruction that also stores (read-modify-write)
    fn rmw_forward_delay(&self) -> i64 {
        let config = self.config;
        // `ROTATE_CARRY_RMW_RE.match(instr.instrStr)`: r'^(RCL|RCR)[ _]'
        let is_rotate_carry = ["RCL", "RCR"]
            .iter()
            .any(|m| self.instr.instr_str.strip_prefix(m).is_some_and(|r| r.starts_with(' ') || r.starts_with('_')));
        match config.rotate_carry_rmw_forward_delay {
            Some(d) if is_rotate_carry => d,
            _ if self.non_mem_pcs.len() == 1 && !self.instr.mem_renaming => config.rmw_forward_delay + config.simple_rmw_forward_delay,
            _ => config.rmw_forward_delay,
        }
    }

    /// `storeUopProps`: a store-address and a store-data uop for each store
    fn store_uops(&mut self) -> Vec<UopProperties> {
        let instr = self.instr;
        let mut uops = Vec::new();
        for i in 0..self.store_address_pcs.len().min(self.store_data_pcs.len()) {
            // storeAddress uop needs to be added before storeData uop (the order is important for the renamer)
            uops.push(UopProperties {
                is_store_address_uop: true,
                mem_addr: self.mem_addr(&instr.output_mem_operands, i),
                ..uop_properties(ports(self.store_address_pcs[i]), instr.mem_addr_operands.clone(), Vec::new())
            });
            let input_operands = if !self.non_mem_pcs.is_empty() {
                let input_operand = new_operand(self.operands, Operand::Pseudo);
                self.store_pseudo_ops.push(input_operand);
                vec![input_operand]
            } else {
                concat(&instr.input_reg_operands, &instr.input_flag_operands)
            };
            uops.push(UopProperties {
                is_store_data_uop: true,
                ..uop_properties(ports(self.store_data_pcs[i]), input_operands, Vec::new())
            });
        }
        uops
    }

    /// `intDividerPortCyclesBySize`: the uop that uses the divider (the base uop) is one of the uops of the divider's port
    fn put_divider_uop_first(&mut self) {
        let config = self.config;
        if config.int_divider_port_cycles_by_size.is_empty() || self.instr.div_cycles == 0 || !matches!(self.mnemonic(), "DIV" | "IDIV") {
            return;
        }
        if let Some(i) = self.non_mem_pcs.iter().position(|&pc| pc == config.int_divider_port) {
            self.non_mem_pcs[..=i].rotate_right(1); // (the others stay in their order)
        }
    }

    /// The instruction has `n` uops, no memory operand, and reads and writes both registers and flags.
    fn is_register_form(&self, n: usize) -> bool {
        let instr = self.instr;
        instr.mem_addr_operands.is_empty()
            && self.non_mem_pcs.len() == n
            && !instr.input_reg_operands.is_empty()
            && !instr.output_reg_operands.is_empty()
            && !instr.input_flag_operands.is_empty()
            && !instr.output_flag_operands.is_empty()
    }

    /// `gmFlagMerge`, two-uop register forms (inc, dec)
    fn is_register_and_flags_pair(&self) -> bool {
        self.is_register_form(2) && self.config.gm_flag_merge.iter().any(|m| m == self.mnemonic())
    }

    /// One uop computes the register, the other the flags from the registers and the old flags.
    fn register_and_flags_uops(&self) -> [UopProperties; 2] {
        let instr = self.instr;
        [
            one_cycle_uop(ports(self.non_mem_pcs[0]), instr.input_reg_operands.clone(), instr.output_reg_operands.clone()),
            one_cycle_uop(
                ports(self.non_mem_pcs[1]),
                concat(&instr.input_reg_operands, &instr.input_flag_operands),
                instr.output_flag_operands.clone(),
            ),
        ]
    }

    /// special case for, e.g., SHL (R64, CL)
    fn is_shift_with_flag_merge(&self) -> bool {
        let instr = self.instr;
        let all = |ins: &[OpId], outs: &[OpId], value: i64| ins.iter().all(|&i| outs.iter().all(|&o| self.latency(i, o) == Some(value)));
        self.is_register_form(3)
            && all(&instr.input_reg_operands, &instr.output_reg_operands, 1)
            && all(&instr.input_reg_operands, &instr.output_flag_operands, 2)
            && all(&instr.input_flag_operands, &instr.output_reg_operands, 0)
            && all(&instr.input_flag_operands, &instr.output_flag_operands, 2)
    }

    /// One uop computes the register, one reads the old flags, and the third makes the new flags from the results of both.
    fn shift_with_flag_merge_uops(&mut self) -> [UopProperties; 3] {
        let instr = self.instr;
        let r_pseudo_op = new_operand(self.operands, Operand::Pseudo);
        let f_pseudo_op = new_operand(self.operands, Operand::Pseudo);
        [
            one_cycle_uop(
                ports(self.non_mem_pcs[0]),
                instr.input_reg_operands.clone(),
                concat(&instr.output_reg_operands, &[r_pseudo_op]),
            ),
            one_cycle_uop(ports(self.non_mem_pcs[1]), instr.input_flag_operands.clone(), vec![f_pseudo_op]),
            one_cycle_uop(ports(self.non_mem_pcs[2]), vec![r_pseudo_op, f_pseudo_op], instr.output_flag_operands.clone()),
        ]
    }

    /// `nonMemUopProps` in the general case. The base uop makes all results; it reads the inputs with the lowest latency itself. Inputs
    /// with a longer latency go through another uop first, one uop for each latency, as long as there are uops.
    fn non_mem_uops(&mut self) -> NonMemUops {
        let instr = self.instr;
        // inputRegOperands + inputFlagOperands + (memAddrOperands if agenOperands else [])
        let mut arch_inputs = concat(&instr.input_reg_operands, &instr.input_flag_operands);
        if !instr.agen_operands.is_empty() {
            arch_inputs.extend(&instr.mem_addr_operands);
        }
        let arch_outputs = concat(&instr.output_reg_operands, &instr.output_flag_operands);
        let adjusted = self.adjusted_latencies(&arch_inputs, &arch_outputs);
        // nonMemInputOperands, nonMemOutputOperands
        let inputs = concat(&arch_inputs, &self.load_pseudo_ops);
        let outputs = concat(&arch_outputs, &self.store_pseudo_ops);

        // maps latencies to inputs with these latencies
        let mut lat_classes: BTreeMap<i64, Vec<OpId>> = BTreeMap::new();
        for &in_op in &inputs {
            let min_lat = outputs.iter().map(|&out_op| adjusted.get(in_op, out_op)).max().unwrap_or(1);
            lat_classes.entry(min_lat).or_default().push(in_op);
        }

        let mut remaining_lat_class_levels: VecDeque<i64> = lat_classes.keys().copied().collect();
        let min_lat_level = remaining_lat_class_levels.pop_front().unwrap_or(1);
        // the list object minLatClass is the inputOperands of the base uop, which is extended below
        let mut base_inputs: Vec<OpId> = lat_classes.get(&min_lat_level).cloned().unwrap_or_default();
        let base_latencies: Vec<(OpId, i64)> = outputs
            .iter()
            .map(|&out_op| (out_op, base_inputs.iter().map(|&in_op| adjusted.get(in_op, out_op)).max().unwrap_or(1)))
            .collect();

        let mut before: Vec<UopProperties> = Vec::new();
        let mut after: Vec<UopProperties> = Vec::new();
        for pc in &self.non_mem_pcs[1..] {
            if let Some(lat_level) = remaining_lat_class_levels.pop_front() {
                let pseudo_op = new_operand(self.operands, Operand::Pseudo);
                base_inputs.push(pseudo_op);
                let mut uop = uop_properties(ports(pc), lat_classes[&lat_level].clone(), vec![pseudo_op]);
                uop.latencies = vec![(pseudo_op, lat_level - min_lat_level)];
                before.push(uop);
            } else {
                let inputs = if instr.extra_uops == Some(ExtraUops::Mul) { Vec::new() } else { inputs.clone() };
                after.push(uop_properties(ports(pc), inputs, Vec::new()));
            }
        }
        before.reverse(); // (appendleft)

        for lat_level in &remaining_lat_class_levels {
            // nonMemUopProps[-1].inputOperands.extend(...): the base uop, or the list that the uops after it share
            if after.is_empty() {
                base_inputs.extend(&lat_classes[lat_level]);
            } else {
                for uop in after.iter_mut() {
                    uop.input_operands.extend(&lat_classes[lat_level]);
                }
            }
        }

        let mut base = uop_properties(ports(self.non_mem_pcs[0]), base_inputs, outputs);
        base.latencies = base_latencies;
        base.div_cycles = instr.div_cycles;
        let mut uops = NonMemUops { before, base, after, behind_store: None };
        self.move_high_half_to_second_uop(&mut uops);
        self.carry_late_in_adc_to_memory(&mut uops, arch_outputs);
        uops
    }

    /// `adjustedLatencies`: the latencies between the inputs and outputs of the uops without a memory access: those of the instruction,
    /// without the latency of its load and store uops
    fn adjusted_latencies(&self, arch_inputs: &[OpId], arch_outputs: &[OpId]) -> AdjustedLatencies {
        let (instr, load_latency) = (self.instr, self.config.load_latency);
        // max([max(1, latencies.get((inOp, outMemOp), 1) - x) for outMemOp in outputMemOperands] or [1])
        let lat_to_mem = |in_op: OpId, x: i64| -> i64 {
            instr.output_mem_operands.iter().map(|&m| (self.latency(in_op, m).unwrap_or(1) - x).max(1)).max().unwrap_or(1)
        };
        let mut adjusted = AdjustedLatencies(Vec::new());
        for &in_op in arch_inputs {
            for &out_op in arch_outputs {
                adjusted.set(in_op, out_op, self.latency(in_op, out_op).unwrap_or(1));
            }
            for &store_pseudo_op in &self.store_pseudo_ops {
                adjusted.set(in_op, store_pseudo_op, lat_to_mem(in_op, 4)); // ToDo
            }
        }
        if instr.agen_operands.is_empty() {
            for &in_mem_addr_op in &instr.mem_addr_operands {
                for &load_pseudo_op in &self.load_pseudo_ops {
                    for &out_op in arch_outputs {
                        let l = (self.latency(in_mem_addr_op, out_op).unwrap_or(1) - load_latency).max(1); // ToDo
                        adjusted.set(load_pseudo_op, out_op, l);
                    }
                }
            }
        }
        for &in_mem_op in &instr.input_mem_operands {
            for &load_pseudo_op in &self.load_pseudo_ops {
                for &store_pseudo_op in &self.store_pseudo_ops {
                    // with memory renaming, only the latency of the operation itself remains on the path through memory
                    let l = if instr.mem_renaming { 1 } else { lat_to_mem(in_mem_op, load_latency) }; // ToDo
                    adjusted.set(load_pseudo_op, store_pseudo_op, l);
                }
            }
        }
        adjusted
    }

    /// `mulHighSecondUop`: the second uop of a widening multiply makes the high half of the product, which is the register output with the
    /// longest latency.
    fn move_high_half_to_second_uop(&self, uops: &mut NonMemUops) {
        let NonMemUops { base, after, .. } = uops;
        let ([second], &[a, b]) = (&mut after[..], &self.instr.output_reg_operands[..]) else { return };
        if !self.config.mul_high_second_uop
            || !second.possible_ports.as_ref().is_some_and(|p| p.len() == 1)
            || !matches!(self.mnemonic(), "MUL" | "MULX" | "IMUL")
        {
            return;
        }
        let reg_lat = |o: OpId| base.latencies.iter().find(|(x, _)| *x == o).map_or(0, |(_, l)| *l);
        let (lat_a, lat_b) = (reg_lat(a), reg_lat(b));
        if lat_a == lat_b {
            return;
        }
        let (high, lat_high) = if lat_a > lat_b { (a, lat_a) } else { (b, lat_b) };
        second.output_operands = vec![high];
        second.latencies = vec![(high, lat_high)];
        base.output_operands.retain(|&o| o != high);
        base.latencies.retain(|x| x.0 != high);
    }

    /// `adcMemLateCarry`: ADC and SBB of a register to memory. The first uop adds the register and the loaded value, the second adds the
    /// carry for the store, and the third, which is issued behind the uops of the store, makes the flags.
    fn carry_late_in_adc_to_memory(&mut self, uops: &mut NonMemUops, arch_outputs: Vec<OpId>) {
        let instr = self.instr;
        if !self.config.adc_mem_late_carry
            || !matches!(self.mnemonic(), "ADC" | "SBB")
            || instr.input_reg_operands.is_empty()
            || self.load_pseudo_ops.len() != 1
            || self.store_pseudo_ops.len() != 1
            || uops.before.len() + uops.after.len() != 2
        {
            return;
        }
        // the first uop has the port combination with the most ports
        let mut pcs = self.non_mem_pcs.clone();
        pcs.sort_by_key(|&pc| std::cmp::Reverse(pc.chars().count()));
        let sum = new_operand(self.operands, Operand::Pseudo);
        let mut add = uop_properties(ports(pcs[0]), concat(&instr.input_reg_operands, &self.load_pseudo_ops), vec![sum]);
        // a high-byte register (R8h) is read one cycle later
        add.latencies = vec![(sum, 1 + i64::from(instr.instr_str.contains("R8h")))];
        let sum_and_carry = concat(&instr.input_flag_operands, &[sum]);
        *uops = NonMemUops {
            before: vec![add],
            base: one_cycle_uop(ports(pcs[1]), sum_and_carry.clone(), self.store_pseudo_ops.clone()),
            after: Vec::new(),
            behind_store: Some(one_cycle_uop(ports(pcs[2]), sum_and_carry, arch_outputs)),
        };
    }
}

/// `complexAddressLoadDelay`: `memAddr.get('index') and ((memAddr.get('scale') or 1) > 1 or (memAddr.get('base') and memAddr.get('disp')))`
fn is_complex_address(m: &MemAddr) -> bool {
    let truthy = |s: &Option<String>| s.as_deref().is_some_and(|s| !s.is_empty());
    truthy(&m.index) && (m.scale.filter(|&s| s != 0).unwrap_or(1) > 1 || (truthy(&m.base) && m.disp.is_some_and(|d| d != 0)))
}
