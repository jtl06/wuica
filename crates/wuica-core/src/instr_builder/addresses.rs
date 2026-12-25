//! What the rules for loads and stores need to know about addresses, as far as it can be told from the code: which accesses are in
//! the same cache line, by how much an address register advances per iteration, which loads cross a line or meet in a cache bank.

use super::{mem_addr_of, reg_of};
use crate::decoded::MemAddr;
use crate::model::{Instr, Operand};
use crate::x64::{canonical_reg, gp_reg_index, mem_width, reg_size};

/// (base, index, scale, disp // 64): the cache line of an address expression, as far as it can be told from the code
pub(super) type Line = (Option<String>, Option<String>, Option<i64>, i64);

pub(super) fn line_of(m: &MemAddr) -> Line {
    (m.base.clone(), m.index.clone(), m.scale, m.disp.unwrap_or(0).div_euclid(64))
}

/// `affineDelta(instr, reg)`: the constant that the instruction adds to the 32- or 64-bit general-purpose register `reg` (index of
/// [`gp_reg_index`]), or `None` if it changes it otherwise
/// (`lea`: also LEA of the register plus a displacement)
pub(super) fn affine_delta(instr: &Instr, operands: &[Operand], reg: usize, lea: bool) -> Option<i64> {
    let mnemonic = instr.instr_str.split(' ').next().unwrap_or("");
    if !instr.output_reg_operands.iter().any(|&op| {
        let r = reg_of(operands, op);
        gp_reg_index(r) == Some(reg) && matches!(reg_size(r), 32 | 64)
    }) {
        return None;
    }
    if (mnemonic == "ADD" || mnemonic == "SUB")
        && instr.immediate.is_some()
        && instr.input_reg_operands.first().is_some_and(|&op| gp_reg_index(reg_of(operands, op)) == Some(reg))
        && instr.input_mem_operands.is_empty()
    {
        let imm = instr.immediate.expect("checked");
        return Some(if mnemonic == "ADD" { imm } else { -imm });
    }
    if (mnemonic == "INC" || mnemonic == "DEC") && instr.input_mem_operands.is_empty() && instr.output_mem_operands.is_empty() {
        return Some(if mnemonic == "INC" { 1 } else { -1 });
    }
    if lea && mnemonic.starts_with("LEA") {
        let m = mem_addr_of(operands, *instr.agen_operands.first()?);
        let no_index = m.index.as_deref().is_none_or(str::is_empty);
        if no_index && m.base.as_deref().and_then(gp_reg_index) == Some(reg) {
            return Some(m.disp.unwrap_or(0));
        }
    }
    None
}

/// (version, offset) of each general-purpose register (index of [`gp_reg_index`]), relative to the start of an iteration
pub(super) type RegState = [(i64, i64); 16];

/// the index of RSP ([`gp_reg_index`])
pub(super) const RSP: usize = 4;

/// the instruction moves RSP by a constant (`Instr::implicit_rsp_change`) and does nothing else to it
pub(super) fn is_stack_operation(instr: &Instr) -> bool {
    ["PUSH", "POP", "CALL", "RET"].iter().any(|m| instr.instr_str.starts_with(m))
}

/// `registerVersions`: the values of the general-purpose registers in one iteration, relative to their values at its start, as
/// (version, offset): adding an immediate (ADD, SUB, INC, DEC) changes the offset, also what PUSH, POP, CALL and RET add to RSP; any other
/// write gives a new version. Returns the state before each instruction and the state at the end of the iteration.
pub(super) fn register_versions(instructions: &[Instr], operands: &[Operand], lea: bool) -> (Vec<RegState>, RegState) {
    let mut state: RegState = [(0, 0); 16];
    let mut before = Vec::with_capacity(instructions.len());
    let mut n_versions = 0;
    for instr in instructions {
        before.push(state);
        if is_stack_operation(instr) {
            state[RSP].1 += instr.implicit_rsp_change;
        }
        for &op in &instr.output_reg_operands {
            let Some(reg) = gp_reg_index(reg_of(operands, op)) else { continue };
            match affine_delta(instr, operands, reg, lea) {
                Some(d) => state[reg].1 += d,
                None => {
                    n_versions += 1;
                    state[reg] = (n_versions, 0);
                }
            }
        }
    }
    (before, state)
}

/// `addressLineKey`: (registers with their versions, scale, cache line of the offset) of an address
pub(super) type LineKey = (Option<String>, Option<i64>, Option<String>, Option<i64>, Option<i64>, i64);

pub(super) fn address_line_key(m: &MemAddr, state: &RegState) -> LineKey {
    // getCanonicalReg; registers that are not general-purpose registers (RIP) have the state (0, 0)
    let reg_state = |r: &str| gp_reg_index(r).map_or((0, 0), |i| state[i]);
    let (vb, ob) = m.base.as_deref().map_or((None, 0), |b| {
        let (v, o) = reg_state(b);
        (Some(v), o)
    });
    let (vi, oi) = m.index.as_deref().map_or((None, 0), |x| {
        let (v, o) = reg_state(x);
        (Some(v), o)
    });
    (
        m.base.as_deref().map(canonical_reg),
        vb,
        m.index.as_deref().map(canonical_reg),
        vi,
        m.scale,
        (ob + m.scale.unwrap_or(0) * oi + m.disp.unwrap_or(0)).div_euclid(64),
    )
}

/// `loadBanks`: which instructions have a load that cannot use a third load port. A bank (4 bytes of a cache line, the same bank for all
/// lines) is read at most twice per cycle. Only loads whose address is the same modulo 64 in every iteration can keep a bank busy: the
/// address registers are only changed by adding immediates, and the stride is a multiple of 64. (Loads of other streams and of
/// data-dependent addresses meet the bank of another load only now and then.) If more than two thirds of all loads read the same bank, that
/// bank limits the loop, and its loads get two ports. Software prefetches and loads that memory renaming serves use a load port, but no bank.
pub(super) fn bank_limited_loads(
    instructions: &[Instr],
    operands: &[Operand],
    before: &[RegState],
    end: &RegState,
    same_alignment: bool,
    alignment_offset: i64,
) -> Vec<bool> {
    // (address registers, offset, stride) of an access of instruction i, whose next instruction is at next_addr; None: not known. The
    // index of a gather counts as a register that does not change, with the value 0: all its elements in one bank
    let address = |i: usize, next_addr: i64, m: &MemAddr| -> Option<(Vec<(String, i64)>, i64, i64)> {
        let (mut regs, mut offset, mut stride) = (Vec::new(), m.disp.unwrap_or(0), 0);
        let base = m.base.as_deref().filter(|b| !b.is_empty()).map(|b| (b, 1));
        let index = m.index.as_deref().filter(|x| !x.is_empty()).map(|x| (x, m.scale.filter(|&s| s != 0).unwrap_or(1)));
        for (r, c) in base.into_iter().chain(index) {
            regs.push((canonical_reg(r), c));
            match gp_reg_index(r) {
                Some(k) if before[i][k].0 == 0 && end[k].0 == 0 => {
                    offset += c * before[i][k].1;
                    stride += c * end[k].1;
                }
                Some(_) => return None,
                None if r == "RIP" => offset += next_addr,
                None => {}
            }
        }
        regs.sort();
        Some((regs, offset, stride))
    };
    let next_addrs: Vec<i64> = instructions
        .iter()
        .scan(alignment_offset, |a, instr| {
            *a += (instr.opcode.len() / 2) as i64;
            Some(*a)
        })
        .collect();
    let width = |instr: &Instr| instr.access_width().unwrap_or(32).div_euclid(8).clamp(1, 64);
    // (instruction, registers, offset, bytes) of the stores of general-purpose registers with a known address
    let mut stores = Vec::new();
    for (i, instr) in instructions.iter().enumerate() {
        // (the value of a vector register, an immediate or a return address is not renamed)
        if instr.is_call() || instr.instr_str.contains("MM") || (instr.instr_str.starts_with("MOV ") && instr.immediate.is_some()) {
            continue;
        }
        for &op in &instr.output_mem_operands {
            let m = mem_addr_of(operands, op);
            if let Some((regs, mut offset, _)) = address(i, next_addrs[i], m) {
                // (PUSH and CALL move RSP before they store, POP before it computes the address of a store)
                if is_stack_operation(instr) && m.base.as_deref() == Some("RSP") {
                    offset += instr.implicit_rsp_change;
                }
                // (a store without a width in its name (STOS, MOVS) gives no load its value)
                stores.push((i, regs, offset, instr.access_width().map_or(0, |_| width(instr))));
            }
        }
    }
    // (instruction, address registers, bit mask of the banks) of the loads with a fixed address modulo 64
    let mut fixed: Vec<(usize, Vec<(String, i64)>, u16)> = Vec::new();
    let mut n_loads = 0;
    for (i, instr) in instructions.iter().enumerate() {
        if instr.instr_str.starts_with("NOP") {
            continue; // no load
        }
        for &op in &instr.input_mem_operands {
            n_loads += 1;
            let m = mem_addr_of(operands, op);
            let Some((regs, offset, stride)) = address(i, next_addrs[i], m).filter(|a| a.2 % 64 == 0) else { continue };
            let size = width(instr);
            let renamed = instr.mem_renaming
                && m.index.as_deref().is_none_or(str::is_empty)
                && stores.iter().any(|(j, r, o, w)| (stride == 0 || *j < i) && *r == regs && *o == offset && *w >= size);
            if renamed || instr.instr_str.starts_with("PREFETCH") {
                continue;
            }
            let banks = (offset.div_euclid(4)..=(offset + size - 1).div_euclid(4)).fold(0u16, |b, k| b | 1 << k.rem_euclid(16));
            fixed.push((i, regs, banks));
        }
    }
    let mut limited = vec![false; instructions.len()];
    for bank in 0..16 {
        let reads = |f: &&(usize, Vec<(String, i64)>, u16)| f.2 & (1 << bank) != 0;
        for f in fixed.iter().filter(reads) {
            let n = fixed.iter().filter(reads).filter(|g| same_alignment || g.1 == f.1).count();
            if 3 * n > 2 * n_loads {
                limited[f.0] = true;
            }
        }
    }
    limited
}

/// `splitLoadPatterns`: sets `split_load_pattern` of the loads that cross a 64-byte line in some iterations. Loads are grouped by their
/// address registers; a group's registers must be changed only by adding immediates (register_versions), which gives the offset of each
/// load from the group's unknown start address and the stride per iteration. The start address is assumed to have the alignment (mod
/// 64) with the fewest crossing loads.
pub(super) fn split_load_patterns(instructions: &mut [Instr], operands: &[Operand], before: &[RegState], end: &RegState) {
    fn gcd(a: i64, b: i64) -> i64 {
        if b == 0 { a } else { gcd(b, a % b) }
    }
    // (sorted (register, coefficient) pairs, [(instruction, offset, size, stride)]) in the order of the first load of each group
    let mut groups: Vec<(Vec<(String, i64)>, Vec<(usize, i64, i64, i64)>)> = Vec::new();
    for (i, instr) in instructions.iter().enumerate() {
        for &op in &instr.input_mem_operands {
            let m = mem_addr_of(operands, op);
            let size = mem_width(&instr.instr_str).unwrap_or(0).div_euclid(8);
            if size < 2
                || (["PUSH", "POP", "LEA", "PREFETCH", "NOP"].iter().any(|p| instr.instr_str.starts_with(p)) && !instr.instr_str.starts_with("POPCNT"))
            {
                continue;
            }
            let mut regs: Vec<(String, i64)> = Vec::new();
            if let Some(b) = m.base.as_deref().filter(|b| !b.is_empty()) {
                regs.push((canonical_reg(b), 1));
            }
            if let Some(x) = m.index.as_deref().filter(|x| !x.is_empty()) {
                regs.push((canonical_reg(x), m.scale.filter(|&s| s != 0).unwrap_or(1)));
            }
            let mut ok = true;
            let (mut offset, mut stride) = (m.disp.unwrap_or(0), 0);
            for (r, c) in &regs {
                match gp_reg_index(r) {
                    Some(k) if before[i][k].0 == 0 && end[k].0 == 0 => {
                        offset += c * before[i][k].1;
                        stride += c * end[k].1;
                    }
                    _ => ok = false,
                }
            }
            if !ok {
                continue;
            }
            regs.sort();
            match groups.iter_mut().find(|(k, _)| *k == regs) {
                Some((_, loads)) => loads.push((i, offset, size, stride)),
                None => groups.push((regs, vec![(i, offset, size, stride)])),
            }
        }
    }
    for (_, loads) in &groups {
        let stride = loads[0].3.rem_euclid(64);
        let period = 64 / gcd(stride, 64);
        // whether a load crosses in iteration k, if the start address is r
        let crosses = |r: i64, &(_, off, size, _): &(usize, i64, i64, i64), k: i64| (r + off + stride * k).rem_euclid(64) + size > 64;
        let count = |r: i64| loads.iter().map(|l| (0..period).filter(|&k| crosses(r, l, k)).count()).sum::<usize>();
        // min(range(64), key=...): the first minimum
        let best = (0..64).min_by_key(|&r| count(r)).expect("non-empty range");
        for load in loads {
            let (i, pattern) = (load.0, (0..period).map(|k| crosses(best, load, k)).collect::<Vec<bool>>());
            if pattern.iter().any(|&b| b) {
                let instr = &mut instructions[i];
                instr.split_load_pattern = Some(match instr.split_load_pattern.take() {
                    None => pattern,
                    Some(old) => old.iter().zip(&pattern).map(|(&a, &b)| a || b).collect(),
                });
            }
        }
    }
}
