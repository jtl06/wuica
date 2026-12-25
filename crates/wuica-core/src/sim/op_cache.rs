//! AMD: what fits in an entry of the op cache, the lines of code that it waits for, and loops that do not fit in it (`opCacheSets`; `opCacheMissPoints`, `opCacheSlotsAndFields`, `startOpCacheRound` and
//! `decodeOpCacheMiss` of the reference).
//!
//! An iteration runs from the op cache up to the first entry that misses; everything after it, up to the taken loop branch, comes from
//! the decoders, cached or not. Only the first `opCacheFillEntries` entries after the miss are written, so the point of the first miss
//! moves from iteration to iteration, in a pattern that repeats. The pattern is computed once per loop, before the simulation.

use super::prep::InstrInfo;
use super::Sim;
use crate::config::UArchConfig;
use crate::model::{Instr, InstrList, Operand};
use crate::x64::{canonical_reg_cow, is_gp_reg};

/// The state of the front end for a loop that does not fit.
#[derive(Default)]
pub(crate) struct OpCacheMiss {
    /// `opCacheMissPoints`: for each iteration of the repeating pattern the number of instructions before the first miss (None: the
    /// whole iteration hits); empty: the loop fits
    points: Vec<Option<i64>>,
    /// `opCacheHits`: the instructions before the miss that are still to be delivered in this iteration (None: no switch)
    pub hits: Option<i64>,
    /// code bytes that the decoders have available
    fetched_bytes: i64,
    last_decode_clock: i64,
}

impl OpCacheMiss {
    /// the number of iterations after which the pattern repeats (0: the loop fits)
    pub fn period(&self) -> i64 {
        self.points.len() as i64
    }

    /// an instruction is delivered from the op cache
    #[inline]
    pub fn count_hit(&mut self, clock: i64) {
        if let Some(hits) = &mut self.hits {
            *hits -= 1;
            self.fetched_bytes = 0;
            self.last_decode_clock = clock;
        }
    }
}

/// What the instructions in an op-cache entry use of it.
#[derive(Default)]
pub(crate) struct EntryUse {
    slots: i64,
    fields: i64,
}

impl EntryUse {
    /// adds an instruction, with the field of the branch that is fused with it; false: it does not fit
    pub fn add(&mut self, info: &InstrInfo, cfg: &UArchConfig) -> bool {
        let slots = self.slots + info.op_cache_slots;
        let fields = self.fields + info.op_cache_fields;
        let slots_for_fields = (fields - cfg.op_cache_entry_fields + 1).div_euclid(2).max(0);
        // (an empty entry takes every instruction)
        if self.slots != 0 && info.op_cache_slots != 0 && slots + slots_for_fields > cfg.op_cache_entry_ops {
            return false;
        }
        (self.slots, self.fields) = (slots, fields);
        true
    }
}

/// `opCacheLinesAhead`: the 64-byte lines of code whose address is generated
#[derive(Default)]
pub(crate) struct CodeLines {
    /// generated lines from which no instruction was delivered yet
    ahead: i64,
    /// (round, line) of the last instruction that was delivered
    last: (i64, i64),
}

impl CodeLines {
    /// one line per cycle
    #[inline]
    pub fn generate(&mut self, cfg: &UArchConfig) {
        self.ahead = (self.ahead + 1).min(cfg.op_cache_lines_ahead);
    }

    /// whether an instruction in these lines can be delivered; uses the lines that are new
    #[inline]
    pub fn are_ready(&mut self, round: i64, lines: [i64; 2], cfg: &UArchConfig) -> bool {
        for line in lines {
            if cfg.op_cache_lines_ahead != 0 && (round, line) > self.last {
                if self.ahead == 0 {
                    return false;
                }
                self.ahead -= 1;
                self.last = (round, line);
            }
        }
        true
    }
}

/// The op slots of an instruction with `n_uops` macro-ops in an op-cache entry: at most two; two for an instruction that reads and
/// writes memory and for an indexed store of general-purpose registers. One for a microcoded one (`microcodeDispatch`), none for a branch that is fused with the instruction before it.
pub(super) fn slots(list: &InstrList, instr: &Instr, n_uops: i64, is_microcoded: bool) -> i64 {
    let has_index = |&op: &u32| matches!(&list.operands[op as usize], Operand::Mem { mem_addr } if mem_addr.index.as_deref().is_some_and(|i| !i.is_empty()));
    let is_gpr = |&op: &u32| matches!(&list.operands[op as usize], Operand::Reg { reg, .. } if is_gp_reg(&canonical_reg_cow(reg)));
    let is_rmw = !instr.input_mem_operands.is_empty() && !instr.output_mem_operands.is_empty();
    if instr.macro_fused_with_prev_instr {
        0
    } else if is_microcoded {
        1
    } else if is_rmw || (instr.output_mem_operands.iter().any(has_index) && instr.input_reg_operands.iter().all(is_gpr)) {
        2
    } else {
        n_uops.min(2)
    }
}

/// The 32-bit fields (immediate, displacement, branch target) of an instruction in an op-cache entry, with the target of the branch
/// that is fused with it.
pub(super) fn fields(instr: &Instr) -> i64 {
    if instr.macro_fused_with_prev_instr || instr.instr_str.starts_with("NOP") {
        0
    } else {
        let is_64_bit_immediate = instr.instr_str.contains("I64");
        instr.op_cache_fields + is_64_bit_immediate as i64 + (instr.is_branch_instr || instr.macro_fused_with_next_instr) as i64
    }
}

/// `opCacheMissPoints` for the entries of an iteration: (set, index of the first instruction), with sets below `sets`.
fn miss_points(entries: &[(usize, i64)], sets: usize, ways: usize, fill_entries: i64) -> Vec<Option<i64>> {
    let mut demand = vec![0usize; sets];
    for &(set, _) in entries {
        demand[set] += 1;
    }
    if demand.iter().all(|&n| n <= ways) {
        return Vec::new();
    }
    // for each set: the entries that it holds, least recently used first
    let mut cache: Vec<Vec<i64>> = vec![Vec::new(); sets];
    let mut points = Vec::new();
    // the states before each iteration (a pattern has about 20 at most: compared one by one)
    let mut seen: Vec<Vec<Vec<i64>>> = Vec::new();
    loop {
        if let Some(first) = seen.iter().position(|s| *s == cache) {
            return points.split_off(first);
        }
        seen.push(cache.clone());
        let mut point = None;
        let mut n_fills = 0;
        for &(set, i) in entries {
            let held = &mut cache[set];
            let hit = held.iter().position(|&e| e == i);
            if hit.is_none() && point.is_none() {
                point = Some(i);
            }
            if point.is_some() {
                if n_fills == fill_entries {
                    break;
                }
                n_fills += 1;
            }
            if let Some(at) = hit {
                held.remove(at);
            } else if held.len() == ways {
                held.remove(0);
            }
            held.push(i);
        }
        points.push(point);
    }
}

impl Sim<'_> {
    /// The part of `FrontEnd.__init__` for `opCacheSets`: creates the first round (also if the loop fits, as the reference does).
    pub(crate) fn init_op_cache_miss(&mut self) {
        let Some(sets) = self.cfg.op_cache_sets.filter(|&n| n != 0) else { return };
        if self.fe.unroll {
            return;
        }
        self.fe.op_cache_round = self.new_round();
        let (first, end) = self.fe.op_cache_round;
        let mut entries: Vec<(usize, i64)> = Vec::new();
        let mut entry = EntryUse::default();
        for inst in first..end {
            let info = &self.prep.info[self.inst_instr(inst)];
            let fits = entry.add(info, self.cfg);
            if entries.is_empty() || !fits {
                entries.push((self.inst_addr(inst).div_euclid(64).rem_euclid(sets) as usize, (inst - first) as i64));
                if !fits {
                    entry = EntryUse::default();
                    entry.add(info, self.cfg);
                }
            }
        }
        let miss = &mut self.fe.op_cache_miss;
        miss.points = miss_points(&entries, sets as usize, self.cfg.op_cache_ways.max(0) as usize, self.cfg.op_cache_fill_entries);
        miss.hits = miss.points.first().copied().flatten();
    }

    /// Whether the decoders deliver the next instructions (`opCacheMissPoints and startOpCacheRound() == 0`). Starts the next iteration
    /// of a loop that does not fit if the current one is complete.
    #[inline]
    pub(crate) fn op_cache_misses_now(&mut self) -> bool {
        if self.fe.op_cache_miss.points.is_empty() {
            return false;
        }
        if self.fe.op_cache_round.0 == self.fe.op_cache_round.1 {
            let miss = &mut self.fe.op_cache_miss;
            miss.hits = miss.points[self.fe.op_cache_rnd as usize % miss.points.len()];
            self.fe.op_cache_round = self.new_round();
        }
        self.fe.op_cache_miss.hits == Some(0)
    }

    /// `decodeOpCacheMiss`: delivers the next instructions of a loop that does not fit from the decoders (`decodeInstrs`).
    pub(crate) fn decode_op_cache_miss(&mut self, clock: i64) {
        let c = self.cfg;
        let miss = &mut self.fe.op_cache_miss;
        miss.fetched_bytes = (2 * c.decode_bytes).min(miss.fetched_bytes + c.decode_bytes * (clock - miss.last_decode_clock));
        miss.last_decode_clock = clock;
        for n in 0..c.decode_instrs {
            let inst = self.fe.op_cache_round.0;
            let n_bytes = self.inst_len(inst);
            if n_bytes > self.fe.op_cache_miss.fetched_bytes || (n != 0 && n_bytes > c.decode_long_instr_bytes) {
                return;
            }
            self.fe.op_cache_miss.fetched_bytes -= n_bytes;
            self.deliver_macro_ops(clock, inst);
            let n_uops = self.insts[inst as usize].n_uops as i64;
            // (microcodeDispatch: the time of these instructions is counted at the dispatch)
            if self.prep.info[self.inst_instr(inst)].microcode_dispatch.0 == 0 && c.microcode_ops != 0 && n_uops > c.microcode_ops {
                self.fe.microcode_busy_cycles = (n_uops + c.microcode_width - 1).div_euclid(c.microcode_width) - 1;
                return;
            }
            if self.fe.op_cache_round.0 == self.fe.op_cache_round.1 {
                return;
            }
        }
    }
}
