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

use crate::canonical::{CanonicalAddresses, MemOperand, Terms};
use crate::fasthash::LookupMap;
use crate::model::{InstrList, Operand};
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
    block: i64,
}

impl<'a> Follower<'a> {
    fn new(list: &'a InstrList, block: i64, alignment_offset: i64) -> Follower<'a> {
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
        // (always with initPolicy 'diff' and value numbering, whatever the options and the configuration are)
        let addresses = CanonicalAddresses::with_start(list, &operands, InitPolicy::Diff, true, alignment_offset);
        Follower { addresses, operands, of_instr, sizes, terms: LookupMap::default(), n_terms: 0, block }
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
}

impl Queue {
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
        self.recent.push_back((next, key, written));
        next
    }

    /// The cycles of all iterations after the first `warmup` ones; None if they are at least `limit`. `start`: the alignment of each set
    /// of terms (less than a block). `at_least[it]`: a lower bound of the cycles from iteration `it` on, for any alignment.
    fn cycles(&mut self, iterations: &[Vec<Store>], warmup: usize, start: &[i64], at_least: &[i64], limit: i64) -> Option<i64> {
        let block = self.rule.0;
        self.recent.clear();
        let (mut time, mut begin) = (0, 0);
        let (mut key, mut previous_key) = (None, None);
        let mut bytes = 0u64;
        let mut wide = false;
        for (it, stores) in iterations.iter().enumerate() {
            if it == warmup {
                begin = time;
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

/// `storeCommitCycles`: 0 if there is no limit. `alignment_offset`: the address of the block (for RIP-relative stores).
pub(crate) fn cycles_per_iteration(list: &InstrList, rule: Rule, alignment_offset: i64) -> f64 {
    let (block, unit, ..) = rule;
    assert!((1..=64).contains(&block) && unit > 0 && block % unit == 0, "storeCommitRule: blocks of at most 64 bytes, of whole units");
    let mut follower = Follower::new(list, block, alignment_offset);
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

    let mut queue = Queue { rule, unit_mask: u64::MAX >> (64 - unit), recent: VecDeque::new() };
    let first = &iterations[0];
    let mut start = vec![0i64; n_terms];
    let at_least = always_new_runs(&iterations, rule);
    let n = (iterations.len() - warmup) as f64;
    let mut best = queue.cycles(&iterations, warmup, &start, &at_least, i64::MAX).expect("no limit");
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
    if best <= at_least[warmup] || best as f64 / n <= first.len() as f64 / 2.0 {
        return best as f64 / n;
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
                    Some(c) => best = c,
                    None => start[terms] = before,
                }
            }
            r += 8;
        }
    }
    best as f64 / n
}
