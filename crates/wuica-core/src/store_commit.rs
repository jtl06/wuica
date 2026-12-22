//! The cycles per iteration in which the stores of a loop leave the store queue (`storeCommitRule`; `storeCommitCycles` in the
//! reference's utils.py).
//!
//! `storeCommitRule` = (block size, unit, window, delay). Stores leave the queue in program order, one run per cycle; a run is a sequence
//! of consecutive stores to one aligned block. A store that crosses into the next block takes part in two runs; a store as wide as a
//! block is a run of its own. A run that writes only a part of an aligned unit that another run (except the one before it) wrote less
//! than `window` cycles ago leaves `delay` cycles after the run before it, instead of one.
//!
//! The addresses are those of [`CanonicalAddresses`], followed over several iterations; addresses with different terms are different
//! blocks. The unknown terms are taken as multiples of 8 (or as what aligns the widest store with these terms in the first iteration), with
//! the alignment to the block for which the stores take the fewest cycles.
//!
//! `storeCommitBlocksLoads`: loads do not start in the cycles up to a run that writes only a part of an aligned unit (all cycles since
//! the run before it): the loads of an iteration need further cycles, three loads each. A run through a pointer that advances by an unknown amount counts only if the
//! run before it belongs to another stream: two runs of one stream may be in one block. (Ryzen 7 7735U: two byte stores to different
//! blocks and 2, 4, 6, 8 loads: 2.5, 3.4, 3.9, 4.5 cycles; with 32-bit stores 2.0, 2.0, 2.7, 3.3.)

use crate::canonical::{CanonicalAddresses, MemOperand, Terms};
use crate::fasthash::LookupMap;
use crate::model::{InstrList, Operand};
use crate::reg_use::RegisterUses;
use crate::sim::InitPolicy;
use crate::x64::mem_width;
use std::collections::VecDeque;

type Rule = (i64, i64, i64, i64);

/// A store of an iteration.
#[derive(Clone, Copy)]
struct Store {
    /// the number of its set of terms
    terms: u32,
    /// `address[1]` as a signed number
    offset: i64,
    /// the block of `offset` (rounded down), and the position in it
    block: i64,
    pos: i64,
    /// in bytes, not 0
    size: i64,
}

/// The iterations of the loop: which bytes its stores write (`follow`).
struct Follower<'a> {
    addresses: CanonicalAddresses,
    operands: Vec<MemOperand<'a>>,
    /// for each instruction its memory operands in `operands`, and for each operand the width of the store in bytes
    of_instr: Vec<std::ops::Range<usize>>,
    sizes: Vec<i64>,
    terms: LookupMap<Terms, u32>,
    n_terms: u32,
    /// `storeCommitBlocksLoads` (else empty): the stream of each operand (`streams`) and of each set of terms
    operand_streams: Vec<u32>,
    streams: Vec<u32>,
    block: i64,
}

/// For each instruction the number of its stream: equal if the addresses of the memory operands depend on the same registers (over all
/// iterations, without a load in between).
fn streams(list: &InstrList) -> Vec<u32> {
    let uses = RegisterUses::new(list);
    // register -> the registers at the start of an earlier iteration that it depends on
    let mut state = uses.singletons();
    let mut addresses = vec![Vec::new(); uses.instrs.len()];
    loop {
        let start = state.clone();
        for (i, instr) in uses.instrs.iter().enumerate() {
            addresses[i] = uses.union(&state, &instr.address);
            let new = uses.union(&state, &instr.value);
            for &r in &instr.outputs {
                state[r].clone_from(&new);
            }
        }
        // (what a register depended on in the iterations before, too)
        for (new, old) in state.iter_mut().zip(&start) {
            new.iter_mut().zip(old).for_each(|(a, &b)| *a |= b);
        }
        if state == start {
            break;
        }
    }
    let mut sets: Vec<&Vec<bool>> = Vec::new();
    let mut number = |a| {
        let known = sets.iter().position(|&s| s == a);
        known.unwrap_or_else(|| {
            sets.push(a);
            sets.len() - 1
        }) as u32
    };
    addresses.iter().map(|a| number(a)).collect()
}

impl<'a> Follower<'a> {
    fn new(list: &'a InstrList, block: i64, blocks_loads: bool, alignment_offset: i64) -> Follower<'a> {
        let (mut operands, mut of_instr, mut sizes) = (Vec::new(), Vec::new(), Vec::new());
        for (i, instr) in list.instrs.iter().enumerate() {
            let start = operands.len();
            for &op in &instr.output_mem_operands {
                let Operand::Mem { mem_addr } = &list.operands[op as usize] else { panic!("memory operand expected") };
                operands.push(MemOperand { instr: i, mem_addr, is_store: true });
                sizes.push(mem_width(&instr.instr_str).unwrap_or(0) / 8);
            }
            of_instr.push(start..operands.len());
        }
        let streams = if blocks_loads { streams(list) } else { vec![] };
        let operand_streams = operands.iter().filter_map(|o: &MemOperand| streams.get(o.instr).copied()).collect();
        // (always with initPolicy 'diff' and value numbering, whatever the options and the configuration are)
        let addresses = CanonicalAddresses::with_start(list, &operands, InitPolicy::Diff, true, alignment_offset);
        Follower { addresses, operands, of_instr, sizes, terms: LookupMap::default(), n_terms: 0, operand_streams, streams: vec![], block }
    }

    /// the stores of the next iteration
    fn iteration(&mut self, stores: &mut Vec<Store>) {
        for i in 0..self.of_instr.len() {
            for k in self.of_instr[i].clone() {
                let address = self.addresses.address(k);
                self.addresses.record_store(address, self.operands[k].instr);
                let size = self.sizes[k];
                if size != 0 {
                    let offset = address.offset as i64;
                    let new = self.n_terms;
                    let terms = *self.terms.entry(address.terms).or_insert(new);
                    self.n_terms += (terms == new) as u32;
                    if terms == new && !self.operand_streams.is_empty() {
                        self.streams.push(self.operand_streams[k]);
                    }
                    stores.push(Store { terms, offset, block: offset.div_euclid(self.block), pos: offset.rem_euclid(self.block), size });
                }
            }
            self.addresses.finish_instr(i);
        }
    }
}

fn gcd(a: u128, b: u128) -> u128 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// A run that has left the queue: cycle, (terms, block), the units that it wrote.
type Run = (i64, (u32, i64), u64);

/// The simulation of the queue: `cycles` in the reference, whose table of the last write to each unit is a list of the last runs here
/// (no other one is less than `window` cycles ago).
struct Queue {
    rule: Rule,
    /// the bytes of the first unit
    unit_mask: u64,
    recent: VecDeque<Run>,
    /// the cycles up to the last run in which no load starts: all since the run before it if it writes a part of a unit, else none
    blocked: i64,
    /// the same for all runs after the warmup (`cycles`); 0 without `storeCommitBlocksLoads`
    all_blocked: i64,
    /// for each set of terms its stream (empty without `storeCommitBlocksLoads`), and whether it occurs in more than one iteration
    streams: Vec<u32>,
    known: Vec<bool>,
}

impl Queue {
    /// whether the blocked cycles of the run `key` count (`storeCommitBlocksLoads`)
    fn blocks_loads(&self, key: (u32, i64), previous_key: Option<(u32, i64)>) -> bool {
        let stream = |key: (u32, i64)| self.streams[key.0 as usize];
        !self.streams.is_empty() && (self.known[key.0 as usize] || previous_key.is_some_and(|p| stream(p) != stream(key)))
    }

    /// a run to the block `key` that writes the bytes `bytes` leaves after `time`: returns its cycle
    fn commit(&mut self, time: i64, key: (u32, i64), previous_key: Option<(u32, i64)>, bytes: u64) -> i64 {
        let (block, unit, window, delay) = self.rule;
        let (mut written, mut in_part) = (0u64, 0u64);
        for u in 0..block / unit {
            let b = bytes >> (u * unit) & self.unit_mask;
            written |= ((b != 0) as u64) << u;
            in_part |= ((b != 0 && b != self.unit_mask) as u64) << u;
        }
        let mut next = time + 1;
        while self.recent.front().is_some_and(|r| next - r.0 >= window) {
            self.recent.pop_front();
        }
        if in_part != 0 && previous_key != Some(key) && self.recent.iter().any(|r| r.1 == key && r.2 & in_part != 0) {
            next = time + delay;
        }
        self.blocked = if in_part != 0 { next - time } else { 0 };
        self.recent.push_back((next, key, written));
        next
    }

    /// The cycles of all iterations after the first `warmup` ones; None if they are at least `limit`. `start`: the alignment of each set
    /// of terms (less than a block). `at_least[it]`: a lower bound of the cycles from iteration `it` on, for any alignment.
    fn cycles(&mut self, iterations: &[Vec<Store>], warmup: usize, start: &[i64], at_least: &[i64], limit: i64) -> Option<i64> {
        let block = self.rule.0;
        self.recent.clear();
        self.all_blocked = 0;
        let (mut time, mut begin) = (0, 0);
        let (mut key, mut previous_key) = (None, None);
        let mut bytes = 0u64;
        let mut wide = false;
        for (it, stores) in iterations.iter().enumerate() {
            if it == warmup {
                begin = time;
                self.all_blocked = 0;
            }
            if it >= warmup && time - begin + at_least[it] >= limit {
                return None;
            }
            for s in stores {
                let mut pos = s.pos + start[s.terms as usize];
                let end = pos + s.size;
                while pos < end {
                    let new_key = (s.terms, s.block + pos / block);
                    let part_end = end.min((pos / block + 1) * block);
                    if key != Some(new_key) || wide || s.size >= block {
                        if let Some(key) = key {
                            time = self.commit(time, key, previous_key, bytes);
                            if self.blocks_loads(key, previous_key) {
                                self.all_blocked += self.blocked;
                            }
                        }
                        previous_key = key;
                        key = Some(new_key);
                        bytes = 0;
                        wide = s.size >= block;
                    }
                    bytes |= u64::MAX >> (64 - (part_end - pos)) << (pos % block);
                    pos = part_end;
                }
            }
        }
        (time - begin < limit).then_some(time - begin)
    }
}

/// For each iteration the number of stores from it on that always start a run, and so take at least one cycle: those with other terms
/// than the store before, or as wide as a block. (0 if a run can leave together with the one before it: `delay` = 0.)
fn always_new_runs(iterations: &[Vec<Store>], (block, _, _, delay): Rule) -> Vec<i64> {
    let mut previous = None;
    let mut n: Vec<i64> = Vec::with_capacity(iterations.len());
    for stores in iterations {
        let mut new = 0;
        for s in stores {
            new += (previous.is_some_and(|p| p != s.terms || s.size >= block) && delay > 0) as i64;
            previous = Some(s.terms);
        }
        n.push(new);
    }
    for it in (1..n.len()).rev() {
        n[it - 1] += n[it];
    }
    n
}

/// What the alignment `start` of a set of terms changes for its stores, given in program order with whether the store before (of any
/// terms) has these terms too: for each store, where the first block boundary splits it (0: nowhere) and, after a store with the same
/// terms, whether it begins in the block in which that one ends; and the position in the unit. Two alignments with the same shape make
/// the same runs with the same overlaps, so the same cycles.
fn shape(stores: &[(&Store, bool)], start: i64, (block, unit, ..): Rule, shape: &mut Vec<u8>) {
    shape.clear();
    shape.push((start % unit) as u8);
    let mut last_block = 0;
    for &(s, follows) in stores {
        let pos = s.pos + start;
        let first = s.block + pos / block;
        let split = if pos % block + s.size > block { block - pos % block } else { 0 };
        shape.push((split << 1) as u8 | (follows && first == last_block) as u8);
        last_block = s.block + (pos + s.size - 1) / block;
    }
}

/// `storeCommitCycles`: 0 if there is no limit. `blocks_loads`: `storeCommitBlocksLoads`. `alignment_offset`: the address of the block (for RIP-relative stores).
pub(crate) fn cycles_per_iteration(list: &InstrList, rule: Rule, blocks_loads: bool, alignment_offset: i64) -> f64 {
    let (block, unit, ..) = rule;
    assert!((1..=64).contains(&block) && unit > 0 && block % unit == 0, "storeCommitRule: blocks of at most 64 bytes, of whole units");
    let mut follower = Follower::new(list, block, blocks_loads, alignment_offset);
    let mut iterations: Vec<Vec<Store>> = Vec::new();
    let mut follow = |iterations: &mut Vec<Vec<Store>>, n: usize| {
        while iterations.len() < n {
            let mut stores = Vec::with_capacity(iterations.first().map_or(0, Vec::len));
            follower.iteration(&mut stores);
            iterations.push(stores);
        }
        follower.n_terms as usize
    };
    follow(&mut iterations, 3);
    if iterations[0].is_empty() {
        return 0.0;
    }
    // the number of iterations after which the alignments repeat
    let mut step = block as u128;
    for (s1, s2) in iterations[1].iter().zip(&iterations[2]) {
        if s1.terms == s2.terms {
            step = gcd(step, (s2.offset as i128 - s1.offset as i128).unsigned_abs());
        }
    }
    let period = (block as usize / step as usize).max(2);
    let n_terms = follow(&mut iterations, 2 * period + 2);
    let warmup = period + 2;

    let mut known = vec![false; n_terms];
    for (a, b) in iterations.iter().zip(&iterations[1..]) {
        for s in a.iter().filter(|s| b.iter().any(|t| t.terms == s.terms)) {
            known[s.terms as usize] = true;
        }
    }
    let unit_mask = u64::MAX >> (64 - unit);
    let mut queue = Queue { rule, unit_mask, recent: VecDeque::new(), blocked: 0, all_blocked: 0, streams: follower.streams, known };
    let first = &iterations[0];
    let mut start = vec![0i64; n_terms];
    let at_least = always_new_runs(&iterations, rule);
    let n = (iterations.len() - warmup) as f64;
    let mut best = queue.cycles(&iterations, warmup, &start, &at_least, i64::MAX).expect("no limit");
    let mut blocked = queue.all_blocked;
    // the terms of the first iteration, in their order (they have the first numbers), that the second one has too
    let n_first = first.iter().map(|s| s.terms + 1).max().unwrap_or(0);
    let mut repeated = vec![false; n_terms];
    for s in &iterations[1] {
        repeated[s.terms as usize] = true;
    }
    // the first of the widest stores of each
    let mut widest: Vec<Option<&Store>> = vec![None; n_first as usize];
    for s in first {
        let w = &mut widest[s.terms as usize];
        if w.is_none_or(|w| s.size > w.size) {
            *w = Some(s);
        }
    }
    // loads and the runs that write a part of a unit do not share cycles
    let loads: usize = list.instrs.iter().map(|i| i.input_mem_operands.len()).sum();
    let result = |best: i64, blocked: i64| {
        let with_loads = if blocked > 0 { blocked as f64 / n + loads as f64 / 3.0 } else { 0.0 };
        (best as f64 / n).max(with_loads)
    };
    if best <= at_least[warmup] || best as f64 / n <= first.len() as f64 / 2.0 {
        return result(best, blocked);
    }
    // the stores of these terms in all iterations, for `shape`
    let mut stores_of: Vec<Vec<(&Store, bool)>> = vec![Vec::new(); n_first as usize];
    let mut previous = None;
    for s in iterations.iter().flatten() {
        if s.terms < n_first {
            stores_of[s.terms as usize].push((s, previous == Some(s.terms)));
        }
        previous = Some(s.terms);
    }
    let mut tried: Vec<Vec<u8>> = Vec::new();
    for (terms, widest) in widest.into_iter().enumerate().filter(|&(terms, _)| repeated[terms]) {
        let widest = widest.expect("a store of the first iteration has these terms");
        // the alignments tried so far: none of them takes fewer cycles than the best one
        tried.clear();
        tried.push(Vec::new());
        shape(&stores_of[terms], start[terms], rule, &mut tried[0]);
        let mut r = (-(widest.offset as i128)).rem_euclid(widest.size.min(8) as i128) as i64;
        while r < block && best > at_least[warmup] && best as f64 / n > first.len() as f64 / 2.0 {
            let mut new = Vec::new();
            shape(&stores_of[terms], r, rule, &mut new);
            if !tried.contains(&new) {
                tried.push(new);
                let before = std::mem::replace(&mut start[terms], r);
                match queue.cycles(&iterations, warmup, &start, &at_least, best) {
                    Some(c) => (best, blocked) = (c, queue.all_blocked),
                    None => start[terms] = before,
                }
            }
            r += 8;
        }
    }
    result(best, blocked)
}
