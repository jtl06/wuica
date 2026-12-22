//! The registers that the instructions of a loop read and write, as numbers: for the rules that ask which addresses depend on which
//! registers (`storeForwardAppend`, `storeCommitBlocksLoads`).

use crate::fasthash::LookupMap;
use crate::model::{InstrList, OpId, Operand};
use crate::x64::canonical_reg;

pub(crate) struct RegisterUse {
    /// the registers of the value that the instruction computes or stores (of LEA: those of its memory operand)
    pub value: Vec<usize>,
    /// those of the address of its memory operand
    pub address: Vec<usize>,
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
                Operand::Reg { reg, .. } => vec![reg],
                Operand::Mem { mem_addr } => mem_addr.base.iter().chain(&mem_addr.index).collect(),
                _ => vec![],
            });
            names
                .map(|name| {
                    let n = numbers.len();
                    *numbers.entry(canonical_reg(name)).or_insert(n)
                })
                .collect()
        };
        let instrs = (list.instrs.iter())
            .map(|i| RegisterUse {
                value: [registers(&i.input_reg_operands), registers(&i.agen_operands)].concat(),
                address: registers(&i.mem_addr_operands),
                outputs: registers(&i.output_reg_operands),
            })
            .collect();
        RegisterUses { instrs, numbers }
    }

    /// for each register the set that holds only itself (register -> whether it is in the set)
    pub fn singletons(&self) -> Vec<Vec<bool>> {
        let n = self.numbers.len();
        (0..n).map(|r| (0..n).map(|q| q == r).collect()).collect()
    }

    /// the union of the sets of `registers`
    pub fn union(&self, sets: &[Vec<bool>], registers: &[usize]) -> Vec<bool> {
        (0..self.numbers.len()).map(|q| registers.iter().any(|&r| sets[r][q])).collect()
    }
}
