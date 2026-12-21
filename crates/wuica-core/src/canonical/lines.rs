//! A map from canonical addresses to values, grouped by 64-byte line: the values of the addresses near another one are found with one
//! or two lookups (the reference looks up every address of the range), and with none if the same operand looked at the line before
//! ([`Cursors`]). Entries are never removed: a store to an address is found however long ago it was, as in the reference. An entry
//! takes 8 bytes and its value; a line 16 bytes and 17 in the hash map.

use super::{Address, Terms};
use crate::fasthash::LookupMap;

const NONE: u32 = u32::MAX;
const LINE_BITS: u32 = 6;

#[derive(PartialEq, Eq, Hash)]
struct LineKey {
    terms: Terms,
    /// the number of the line (58 bits; in two halves, so that the key has no padding)
    line: [u32; 2],
}

struct Line {
    /// the positions that have an entry
    present: u64,
    /// the entry that was made last
    head: u32,
}

struct Entry<T> {
    value: T,
    next: u32,
    /// the position in the line
    pos: u8,
}

pub(crate) struct LineMap<T> {
    ids: LookupMap<LineKey, u32>,
    lines: Vec<Line>,
    entries: Vec<Entry<T>>,
}

/// The lines that a memory operand looked up last, one with an even and one with an odd number (a range of addresses is in one line or
/// in two neighbors). The addresses of an operand are often in the same line as in the iteration before.
#[derive(Clone, Copy)]
pub(crate) struct Cursors([Cursor; 2]);

#[derive(Clone, Copy)]
struct Cursor {
    line: u64,
    terms: Terms,
    /// the line, or ABSENT and the number of lines that the map had when it did not have this one
    state: u32,
}

/// (more lines than this do not fit into the memory of the entries' numbers)
const ABSENT: u32 = 1 << 31;

impl Cursors {
    /// (no line has this number)
    pub const NEW: Cursors = Cursors([Cursor { line: u64::MAX, terms: Terms::NONE, state: ABSENT }; 2]);
}

impl<T> Default for LineMap<T> {
    fn default() -> Self {
        LineMap { ids: LookupMap::default(), lines: Vec::new(), entries: Vec::new() }
    }
}

impl<T> LineMap<T> {
    /// the line, or a number that is at least ABSENT
    #[inline]
    fn find_line(&self, terms: Terms, line: u64, cursors: &mut Cursors) -> u32 {
        let absent = ABSENT | self.lines.len() as u32;
        let cursor = &mut cursors.0[(line & 1) as usize];
        if cursor.line != line || cursor.terms != terms || (cursor.state >= ABSENT && cursor.state != absent) {
            let state = self.ids.get(&LineKey { terms, line: [line as u32, (line >> 32) as u32] }).copied().unwrap_or(absent);
            *cursor = Cursor { line, terms, state };
        }
        cursor.state
    }

    /// `map[address] = value`
    #[inline]
    pub fn insert(&mut self, address: Address, value: T, cursors: &mut Cursors) {
        let line = address.offset >> LINE_BITS;
        let pos = (address.offset & 63) as u8;
        let mut id = self.find_line(address.terms, line, cursors);
        if id >= ABSENT {
            id = crate::sim::idx(self.lines.len());
            assert!(id < ABSENT, "more than 2^31 lines");
            self.ids.insert(LineKey { terms: address.terms, line: [line as u32, (line >> 32) as u32] }, id);
            self.lines.push(Line { present: 0, head: NONE });
            cursors.0[(line & 1) as usize].state = id;
        }
        let l = &mut self.lines[id as usize];
        if l.present >> pos & 1 == 0 {
            l.present |= 1 << pos;
            self.entries.push(Entry { value, next: l.head, pos });
            l.head = crate::sim::idx(self.entries.len()) - 1;
            return;
        }
        let mut i = l.head;
        loop {
            let e = &mut self.entries[i as usize];
            if e.pos == pos {
                e.value = value;
                return;
            }
            i = e.next;
        }
    }

    /// calls `f(distance, value)` for each entry of the addresses `address + 0 .. address + n` (modulo 2^64), in no particular order
    #[inline]
    pub fn for_range(&mut self, address: Address, n: u64, cursors: &mut Cursors, mut f: impl FnMut(u64, &mut T)) {
        let first = address.offset & 63;
        for k in 0..(first + n).div_ceil(64) {
            let line_start = (address.offset - first).wrapping_add(64 * k);
            let id = self.find_line(address.terms, line_start >> LINE_BITS, cursors);
            let Some(l) = self.lines.get(id as usize) else { continue };
            // the positions of this line that are in the range
            let from = if k == 0 { first } else { 0 };
            let n_here = (first + n - 64 * k).min(64) - from;
            let mut wanted = l.present & (u64::MAX >> (64 - n_here)) << from;
            let mut i = l.head;
            while wanted != 0 {
                let e = &mut self.entries[i as usize];
                if wanted >> e.pos & 1 != 0 {
                    wanted &= !(1 << e.pos);
                    f(line_start.wrapping_add(e.pos as u64).wrapping_sub(address.offset), &mut e.value);
                }
                i = e.next;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn ranges_find_what_a_map_finds() {
        let terms = [Terms::NONE, crate::canonical::terms::TermTable::new().fresh(false).terms()];
        let mut map: LineMap<u32> = LineMap::default();
        let mut model: HashMap<(usize, u64), u32> = HashMap::new();
        // (operands that come back to a line, and find one that was not there the last time)
        let mut cursors = [Cursors::NEW; 5];
        let mut seed = 1u64;
        for i in 0..20_000u32 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let t = (seed >> 60) as usize & 1;
            // around 0, where the offsets wrap; the first ones far apart, so that lines are missing
            let offset = ((seed >> 33) % if i < 2_000 { 70_000 } else { 700 }).wrapping_sub(350);
            let start = offset.wrapping_sub((seed >> 20) % 70);
            let n = 1 + (seed >> 10) % 200;
            let range = Address { terms: terms[t], offset: start };
            check(&mut map, &model, t, range, n, &mut cursors[i as usize % 4]);
            model.insert((t, offset), i);
            // (sometimes with the cursors of an operand that looks up ranges)
            let k = if seed >> 50 & 1 == 0 { i as usize % 4 } else { 4 };
            map.insert(Address { terms: terms[t], offset }, i, &mut cursors[k]);
            check(&mut map, &model, t, range, n, &mut cursors[i as usize % 4]);
        }
    }

    fn check(map: &mut LineMap<u32>, model: &HashMap<(usize, u64), u32>, t: usize, range: Address, n: u64, cursors: &mut Cursors) {
        let mut found = Vec::new();
        map.for_range(range, n, cursors, |d, v| found.push((d, *v)));
        found.sort();
        let expected: Vec<(u64, u32)> = (0..n).filter_map(|d| Some((d, *model.get(&(t, range.offset.wrapping_add(d)))?))).collect();
        assert_eq!(found, expected);
    }
}
