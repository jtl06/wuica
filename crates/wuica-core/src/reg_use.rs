//! The registers that the instructions of a loop read and write, as numbers: for the rules that ask which addresses depend on which
//! registers (`storeForwardAppend`, `storeCommitBlocksLoads`).

use crate::decoded::MemAddr;
use crate::fasthash::LookupMap;
use crate::model::{InstrList, OpId, Operand};
use crate::x64::canonical_reg_cow;

/// a set of registers: bit r is the register with the number r
pub(crate) type RegisterSet = u128;

pub(crate) fn contains(set: RegisterSet, r: usize) -> bool {
    set >> r & 1 != 0
}

/// puts the register `r` into the set or takes it out
pub(crate) fn assign(set: &mut RegisterSet, r: usize, is_in: bool) {
    *set = *set & !(1 << r) | (is_in as RegisterSet) << r;
}

pub(crate) struct RegisterUse {
    /// the registers of the value that the instruction computes or stores (of LEA: those of its memory operand)
    pub value: Vec<usize>,
    /// those that it writes
    pub outputs: Vec<usize>,
}

pub(crate) struct RegisterUses {
    pub instrs: Vec<RegisterUse>,
    /// canonical register -> number
    pub numbers: LookupMap<String, usize>,
}

impl RegisterUses {
    pub fn new(list: &InstrList) -> RegisterUses {
        let mut numbers: LookupMap<String, usize> = LookupMap::default();
        let mut registers = |ops: &[OpId]| -> Vec<usize> {
            let names = ops.iter().flat_map(|&op| match &list.operands[op as usize] {
                Operand::Reg { reg, .. } => [Some(reg), None],
                Operand::Mem { mem_addr } => [mem_addr.base.as_ref(), mem_addr.index.as_ref()],
                _ => [None, None],
            });
            names
                .flatten()
                .map(|name| {
                    let name = canonical_reg_cow(name);
                    numbers.get(&*name).copied().unwrap_or_else(|| {
                        let n = numbers.len();
                        numbers.insert(name.into_owned(), n);
                        n
                    })
                })
                .collect()
        };
        let instrs = (list.instrs.iter())
            .map(|i| RegisterUse {
                value: [registers(&i.input_reg_operands), registers(&i.agen_operands)].concat(),
                outputs: registers(&i.output_reg_operands),
            })
            .collect();
        for i in &list.instrs {
            registers(&i.mem_addr_operands);
        }
        // (x86-64 has about 115, with the control and debug registers)
        assert!(numbers.len() <= RegisterSet::BITS as usize, "too many registers");
        RegisterUses { instrs, numbers }
    }

    /// the registers of the address of one memory operand (PUSH, POP and MOVS have two)
    pub fn of_address(&self, mem_addr: &MemAddr) -> Vec<usize> {
        [&mem_addr.base, &mem_addr.index].into_iter().flatten().filter_map(|r| self.numbers.get(&*canonical_reg_cow(r)).copied()).collect()
    }

    /// for each register the set that holds only itself
    pub fn singletons(&self) -> Vec<RegisterSet> {
        (0..self.numbers.len()).map(|r| 1 << r).collect()
    }
}

/// the union of the sets of `registers`
pub(crate) fn union(sets: &[RegisterSet], registers: &[usize]) -> RegisterSet {
    registers.iter().fold(0, |a, &r| a | sets[r])
}
