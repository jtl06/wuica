//! The way of the stores from their retirement to the cache on Zen 3, as a load sees it whose store forwarding fails
//! (`storeWriteBuffer`).
//!
//! 1. Retired stores enter a write buffer in program order, at most two per cycle; a store of a whole block enters alone. The buffer has
//!    `entries` entries: a store enters after the store `entries` places before it has left. (The second store of a cycle comes along with
//!    the first unless the first one had to wait for this.)
//! 2. Stores leave the buffer in program order, one per cycle, or two if they belong to the same run. A run is a sequence of consecutive
//!    stores to one block; a store of a whole block begins a new run. If a run writes only a part of an aligned unit, it is in the cache
//!    `partial` cycles after its first store has left; later runs are not in the cache before it. Such a run still takes a store that
//!    enters less than `linger` cycles after its first store left. What was in it is in the cache then; the new store is there `partial`
//!    cycles after it has left if the run still has only a part of a unit, else at once.
//! 3. A load whose bytes are not all in the youngest older store that has any of them waits until this store has entered the buffer. It
//!    then reads its bytes, in the next cycle, and they must all be in the cache or all in the buffer. Otherwise it is repeated `repeat`
//!    cycles later.

use super::prep::NONE;
use super::renamer::{AbstractAddress, AbstractValue};
use std::cmp::Reverse;
use std::collections::VecDeque;

/// `storeWriteBuffer`: (block, unit, entries, latency, repeat, partial, visible, linger)
pub(crate) type Rule = (i64, i64, i64, i64, i64, i64, i64, i64);

/// a run of stores
struct Run {
    base: (Option<u32>, Option<u32>, Option<i64>),
    /// the position of bit 64 of `bytes`, a multiple of the unit
    origin: i64,
    bytes: u128,
    low: i64,
    high: i64,
    /// when its first store leaves the buffer
    start: i64,
    /// the run cannot grow
    closed: bool,
    /// at the end of some cycle, it had written only a part of an aligned unit
    was_partial: bool,
}

/// a store in the buffer
#[derive(Clone, Copy)]
pub(crate) struct Entry {
    pub enters: i64,
    pub leaves: i64,
    pub run: u32,
}

#[derive(Default)]
pub(crate) struct WriteBuffer {
    entries: Vec<Entry>,
    runs: Vec<Run>,
    /// when the last stores leave
    leaves: VecDeque<i64>,
    last_enters: i64,
    /// another store can enter in the cycle `last_enters`
    second: bool,
    /// the last store left alone in its cycle
    alone: bool,
}

/// address expression without the displacement, and the displacement with the known offsets of the registers
fn split(a: &AbstractAddress) -> ((Option<u32>, Option<u32>, Option<i64>), i64) {
    let base = |v: Option<AbstractValue>| v.map(|v| v.base);
    let offset = |v: Option<AbstractValue>| v.map_or(0, |v| v.offset);
    let scale = a.2.filter(|&s| s != 0);
    let position = a.3.unwrap_or(0).wrapping_add(offset(a.0)).wrapping_add(offset(a.1).wrapping_mul(scale.unwrap_or(1)));
    ((base(a.0), base(a.1), scale), position)
}

impl WriteBuffer {
    /// a store of `width` bytes to `address` retires in cycle `clock`; returns the number of its entry
    pub fn add(&mut self, rule: Rule, clock: i64, address: Option<&AbstractAddress>, width: i64) -> u32 {
        let (block, unit, entries, _, _, partial, _, linger) = rule;
        let mut enters = clock;
        let mut first = true;
        if !self.leaves.is_empty() && clock <= self.last_enters {
            first = !self.second || width >= block;
            enters = self.last_enters + first as i64;
        }
        self.second = first;
        if first && self.leaves.len() as i64 >= entries {
            let free = self.leaves[self.leaves.len() - entries as usize] + 1;
            if free > enters {
                enters = free;
                self.second = false;
            }
        }
        if width >= block {
            self.second = false;
        }
        self.last_enters = enters;

        let (base, position) = address.map_or(((None, None, None), 0), split);
        let end = position + width;
        if first && !self.runs.is_empty() {
            let last = self.runs.len() - 1;
            self.runs[last].was_partial |= self.partial(last, unit);
        }
        let near = self.leaves.back().is_some_and(|&l| l + 1 >= enters);
        let one_block = address.is_some()
            && width < block
            && self.runs.last().is_some_and(|r| !r.closed && r.base == base && r.high.max(end) - r.low.min(position) <= block);
        // (the bytes of a partial run that are in the cache already; the run still takes stores for some cycles)
        let written = self.runs.last().is_some_and(|r| r.was_partial && enters >= r.start + partial);
        let same_run = one_block && near && !written;
        let continued = one_block && written && self.runs.last().is_some_and(|r| enters < r.start + linger);
        let mut leaves = enters;
        if let Some(&last) = self.leaves.back() {
            let together = same_run && self.alone && last >= enters;
            leaves = if together { last } else { enters.max(last + 1) };
            self.alone = !together;
        } else {
            self.alone = true;
        }
        if !same_run {
            let origin = position.div_euclid(unit) * unit;
            let closed = address.is_none();
            let mut run = Run { base, origin, bytes: 0, low: position, high: end, start: leaves, closed, was_partial: false };
            if let (true, Some(last)) = (continued, self.runs.last()) {
                (run.origin, run.bytes, run.low, run.high) = (last.origin, last.bytes, last.low, last.high);
            }
            self.runs.push(run);
        }
        let run = self.runs.last_mut().unwrap();
        run.low = run.low.min(position);
        run.high = run.high.max(end);
        // (at most 64 bytes, and those in the range of `bytes`)
        let (first, after) = ((position - run.origin + 64).max(0), (end.min(position + 64) - run.origin + 64).min(128));
        if first < after {
            run.bytes |= u128::MAX >> (128 - (after - first)) << first;
        }
        if self.leaves.len() as i64 >= entries {
            self.leaves.pop_front();
        }
        self.leaves.push_back(leaves);
        self.entries.push(Entry { enters, leaves, run: self.runs.len() as u32 - 1 });
        self.entries.len() as u32 - 1
    }

    /// the entry with the number `i` (NONE: None)
    pub fn entry(&self, i: u32) -> Option<Entry> {
        self.entries.get(i as usize).copied()
    }

    /// whether the run writes only a part of an aligned unit
    fn partial(&self, run: usize, unit: i64) -> bool {
        let all = (1u128 << unit) - 1;
        let mut bytes = self.runs[run].bytes;
        while bytes != 0 {
            let shift = bytes.trailing_zeros() as i64 / unit * unit;
            if bytes >> shift & all != all {
                return true;
            }
            bytes &= !(all << shift);
        }
        false
    }

    /// the cycle in which the bytes of a store (`e.leaves`: when the last store of its run that the load needs leaves) are in the cache
    pub fn in_cache(&self, rule: Rule, e: Entry) -> i64 {
        let (_, unit, _, _, _, partial, _, _) = rule;
        let mut c = e.leaves;
        // (a run is in the cache one cycle after the one before it, or later)
        for back in 0..=partial + 8 {
            let Some(r) = (e.run as i64 - back).try_into().ok().filter(|&r: &usize| r < self.runs.len()) else { break };
            if self.partial(r, unit) {
                c = c.max(self.runs[r].start + partial + back);
            }
        }
        c
    }
}

/// a load whose store forwarding fails
pub(crate) struct FailedLoad {
    /// the stores that its bytes come from: `Renamer::fail_store_list[stores.0 .. stores.0 + stores.1]`
    pub stores: (u32, u32),
    /// it can retire this many cycles before its result can be used
    pub retires_early: i64,
}

/// Appends the stores that the bytes of a load come from to `to`, each once: for each byte the youngest one of `stores` (store buffer
/// entry, position of its first byte in the load, width) that wrote it, NONE if there is none.
pub(crate) fn sources(stores: &mut [(u32, i64, i64)], bytes: i64, to: &mut Vec<u32>) {
    let start = to.len();
    stores.sort_unstable_by_key(|s| Reverse(s.0));
    for b in 0..bytes {
        let s = stores.iter().find(|s| (s.1..s.1 + s.2).contains(&b)).map_or(NONE, |s| s.0);
        if !to[start..].contains(&s) {
            to.push(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULE: Rule = (32, 4, 5, 17, 7, 2, 7, 5);

    /// an address in the block `base`
    fn at(base: u32, offset: i64) -> AbstractAddress {
        (Some(AbstractValue { base, offset }), None, None, None)
    }

    /// the cycles in which the stores (block, position, width) enter and leave; all retire in cycle 10
    fn times(stores: &[(u32, i64, i64)]) -> Vec<(i64, i64)> {
        let mut b = WriteBuffer::default();
        for &(base, offset, width) in stores {
            b.add(RULE, 10, Some(&at(base, offset)), width);
        }
        b.entries.iter().map(|e| (e.enters, e.leaves)).collect()
    }

    #[test]
    fn two_stores_enter_per_cycle_and_two_of_one_run_leave_together() {
        // one block
        assert_eq!(times(&[(1, 0, 8), (1, 8, 8), (1, 16, 8), (1, 24, 8)]), [(10, 10), (10, 10), (11, 11), (11, 11)]);
        // another block each
        assert_eq!(times(&[(1, 0, 8), (2, 0, 8), (3, 0, 8), (4, 0, 8)]), [(10, 10), (10, 11), (11, 12), (11, 13)]);
        // whole blocks
        assert_eq!(times(&[(1, 0, 32), (1, 32, 32), (1, 64, 32)]), [(10, 10), (11, 11), (12, 12)]);
    }

    #[test]
    fn a_store_enters_a_full_buffer_after_the_fifth_store_before_it_has_left() {
        let t = times(&(0..12).map(|i| (i, 0, 8)).collect::<Vec<_>>());
        assert_eq!(t.iter().map(|x| x.1).collect::<Vec<_>>(), (10..22).collect::<Vec<_>>());
        // (the ninth one enters when it is its turn, and the next one with it; the eleventh one has to wait, and the next one stays behind)
        assert_eq!(t[8..].iter().map(|x| x.0).collect::<Vec<_>>(), [14, 14, 16, 17]);
    }

    #[test]
    fn a_run_with_a_part_of_a_unit_is_in_the_cache_later() {
        let mut b = WriteBuffer::default();
        let mut cached = |clock, offset, width| {
            let i = b.add(RULE, clock, Some(&at(1, offset)), width);
            b.in_cache(RULE, b.entry(i).unwrap())
        };
        assert_eq!(cached(10, 0, 4), 10); // a whole unit
        assert_eq!(cached(20, 0, 1), 22);
        assert_eq!(cached(30, 64, 1), 32); // the first store of a run
        assert_eq!(cached(33, 65, 3), 33); // the same run, now with the whole unit
        assert!(b.entry(NONE).is_none());
    }

    #[test]
    fn each_byte_comes_from_the_youngest_store() {
        let mut to = vec![7];
        sources(&mut [(3, 0, 4), (5, 2, 1), (1, 0, 8)], 8, &mut to);
        assert_eq!(to, [7, 3, 5, 1]);
        to.clear();
        sources(&mut [(3, -4, 6)], 4, &mut to);
        assert_eq!(to, [3, NONE]);
    }
}
