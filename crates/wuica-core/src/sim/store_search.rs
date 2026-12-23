//! What the renamer knows about the stores beyond the operand-by-operand comparison: the most recent store to each canonical address
//! (`canonicalStores`, `findCanonicalStore`), and what the conditions of memory renaming ask about a store (`latestStores`,
//! `mayBeMemRenamed`).

use super::prep::{pf, Prep, NONE};
use super::{InitPolicy, SUop};
use crate::canonical::{Address, CanonicalAddresses, Cursors, LineMap, MemOperand};
use crate::config::UArchConfig;
use crate::mem_rename::RenameConditions;
use crate::model::InstrList;
use crate::reg_use::{assign, contains, union, RegisterSet, RegisterUses};
use crate::x64::canonical_reg;

/// The most recent store to each canonical address.
pub(crate) struct CanonicalStores {
    pub addresses: CanonicalAddresses,
    /// address -> store buffer entry. The numbers of the entries are in the order of the stores (as `StoreBufferEntry::seq`).
    stores: LineMap<u32>,
    /// the width in bytes of the widest store (`storeForwardOverlap`), otherwise 1: a load finds the stores to its address and to as
    /// many bytes before it, less 1, as they can reach
    max_bytes: u64,
    /// property -> its memory operand in `addresses` (NONE: neither a load nor a store with an address)
    operands: Vec<u32>,
    /// memory operand -> the lines of `stores` that it looked up last
    cursors: Vec<Cursors>,
    /// `storeForwardAppend` (None also if no load and store of the loop can append)
    append: Option<Append>,
    /// the last `find` found its store by `storeForwardAppend`
    pub appended: bool,
}

/// `storeForwardAppend`: a loop that appends bits or bytes to a stream reads the last, partly filled bytes, merges the new ones and writes
/// more bytes than it has read (`movzx r12d, [r9+r10]; or r15, r12; mov [r9+r10], r15`). The bytes after those that it read are not
/// kept, so the next address is within the bytes that it wrote, and the next load reads what this store wrote.
struct Append {
    /// memory operand -> its stream (NONE: its address is not a position in a stream)
    stream: Vec<u32>,
    /// memory operand (store) -> the loads that it may complete (`Append::new`)
    loads: Vec<Vec<u32>>,
    /// memory operand (load) -> its latest address, until a store completes it
    latest: Vec<Option<Address>>,
    /// memory operand (load) -> whether a store has completed it
    appends: Vec<bool>,
    /// stream -> its last store: address, entry, and whether it completed a load
    last: Vec<Option<(Address, u32, bool)>>,
}

impl Append {
    fn new(list: &InstrList, operands: &[MemOperand], bytes: &[u32]) -> Option<Append> {
        let wider = |l: usize, s: usize| {
            let after = !operands[l].is_store && operands[s].is_store && operands[s].instr > operands[l].instr;
            after && bytes[l] != 0 && bytes[s] > bytes[l]
        };
        if !(0..operands.len()).any(|l| (l + 1..operands.len()).any(|s| wider(l, s))) {
            return None;
        }
        let flow = Flow::new(list, operands);
        let mut streams: Vec<RegisterSet> = Vec::new();
        let stream: Vec<u32> = operands
            .iter()
            .enumerate()
            .map(|(k, _)| {
                let Some(roots) = flow.stream(k) else { return NONE };
                let n = streams.iter().position(|s| *s == roots).unwrap_or_else(|| {
                    streams.push(roots);
                    streams.len() - 1
                });
                n as u32
            })
            .collect();
        let mut loads = vec![Vec::new(); operands.len()];
        // the streams whose position depends on what the loop loads from them: records that hold their lengths. The loop can skip all that
        // it wrote
        let loads_of = |n: usize| -> Vec<usize> {
            let loads = operands.iter().zip(&stream).filter(|(o, &s)| !o.is_store && s == n as u32);
            loads.map(|(o, _)| o.instr).collect()
        };
        let address_of_load = |i: usize, tainted: RegisterSet, n: usize| {
            let of_instr = |&k: &usize| operands[k].instr == i && !operands[k].is_store && stream[k] == n as u32;
            (0..operands.len()).filter(of_instr).any(|k| flow.registers[k].iter().any(|&r| contains(tainted, r)))
        };
        let records: Vec<bool> = (0..streams.len()).map(|n| flow.reach_address(&loads_of(n), |i, t| address_of_load(i, t, n))).collect();
        for (l, load) in operands.iter().enumerate().filter(|&(l, _)| stream[l] != NONE) {
            let wider = |s: usize| wider(l, s) && stream[s] == stream[l];
            if records[stream[l] as usize] || !(0..operands.len()).any(wider) {
                continue;
            }
            let merged = flow.merged_by(load.instr);
            for (s, store) in operands.iter().enumerate().filter(|&(s, store)| wider(s) && merged[store.instr]) {
                if flow.can_overlap(s, store.mem_addr.scale, bytes[s]) {
                    loads[s].push(l as u32);
                }
            }
        }
        loads.iter().any(|l| !l.is_empty()).then(|| Append {
            latest: vec![None; operands.len()],
            appends: vec![false; operands.len()],
            last: vec![None; streams.len()],
            stream,
            loads,
        })
    }

    fn record(&mut self, operand: usize, address: Address, sbe: u32) {
        let mut completes = false;
        for (load, latest) in self.latest.iter_mut().enumerate().filter(|(_, latest)| **latest == Some(address)) {
            // (another store to this address does not change that the next append store has the same address)
            if self.loads[operand].contains(&(load as u32)) {
                *latest = None;
                self.appends[load] = true;
                completes = true;
            }
        }
        if self.stream[operand] != NONE {
            let last = &mut self.last[self.stream[operand] as usize];
            // (another store beside it, i.e. at the same position with another offset: the loop writes a larger object, and it is not known
            // which part the next load reads. A store to the same address does not show that)
            let beside = |l: (Address, u32, bool)| !l.2 && l.0.terms == address.terms && l.0.offset != address.offset;
            *last = Some((address, sbe, completes && !last.is_some_and(beside)));
        }
    }

    /// the store that a load reads for which no store with a known distance was found
    fn find(&self, operand: usize, address: Address) -> Option<u32> {
        if !self.appends[operand] {
            return None;
        }
        // (equal terms: the distance is known, and the store does not reach the load)
        self.last[self.stream[operand] as usize].filter(|&(stored, _, completed)| completed && stored.terms != address.terms).map(|l| l.1)
    }
}

/// How values go through the registers of the loop.
struct Flow {
    uses: RegisterUses,
    /// memory operand -> the registers of its address
    registers: Vec<Vec<usize>>,
    /// memory operand -> the registers at the start of the iteration that its address depends on, without a load in between
    addresses: Vec<RegisterSet>,
    /// the same for the base register alone
    bases: Vec<RegisterSet>,
    /// the registers that the loop carries (the value depends on itself some iterations before, without a load in between) and changes by
    /// a loaded value (`position += length[symbol]`). A loaded index alone (a histogram) is not carried, a counter does not change by
    /// a loaded value
    position: RegisterSet,
}

impl Flow {
    fn new(list: &InstrList, operands: &[MemOperand]) -> Flow {
        let uses = RegisterUses::new(list);
        let registers: Vec<Vec<usize>> = operands.iter().map(|o| uses.of_address(o.mem_addr)).collect();
        let base_of: Vec<Option<usize>> =
            operands.iter().map(|o| uses.numbers.get(&canonical_reg(o.mem_addr.base.as_deref()?)).copied()).collect();
        let n = uses.numbers.len();
        let (mut addresses, mut bases) = (vec![0; operands.len()], vec![0; operands.len()]);
        // register -> the registers at the start of the iteration that it depends on; and the registers with a loaded value in them
        let (mut state, mut loaded): (_, RegisterSet);
        let mut start_loaded = 0;
        loop {
            (state, loaded) = (uses.singletons(), start_loaded);
            for (i, instr) in uses.instrs.iter().enumerate() {
                for k in (0..operands.len()).filter(|&k| operands[k].instr == i) {
                    addresses[k] = union(&state, &registers[k]);
                    bases[k] = union(&state, base_of[k].as_slice());
                }
                let new = union(&state, &instr.value);
                let new_loaded = !list.instrs[i].input_mem_operands.is_empty() || instr.value.iter().any(|&r| contains(loaded, r));
                for &r in &instr.outputs {
                    state[r] = new;
                    assign(&mut loaded, r, new_loaded);
                }
            }
            if loaded | start_loaded == start_loaded {
                break;
            }
            start_loaded |= loaded;
        }
        // the transitive closure: the registers some iterations before that a register depends on
        let mut reach = state;
        for k in 0..n {
            for r in 0..n {
                if contains(reach[r], k) {
                    reach[r] |= reach[k];
                }
            }
        }
        let position = (0..n).fold(0, |a, r| a | reach[r] & start_loaded & 1 << r);
        Flow { uses, registers, addresses, bases, position }
    }

    /// the stream of a memory operand: the registers that its address depends on, if one of them is a position
    fn stream(&self, operand: usize) -> Option<RegisterSet> {
        Some(self.addresses[operand]).filter(|roots| roots & self.position != 0)
    }

    /// Marks the registers that hold a value computed from the values of the instructions `from`, after instruction `i`; returns whether
    /// that instruction computes or stores such a value.
    fn step(&self, tainted: &mut RegisterSet, from: &[usize], i: usize) -> bool {
        let instr = &self.uses.instrs[i];
        let taint = from.contains(&i) || instr.value.iter().any(|&r| contains(*tainted, r));
        for &r in &instr.outputs {
            assign(tainted, r, taint);
        }
        taint
    }

    /// the instructions of the iteration after a load whose value (a stored one, say) contains the loaded one
    fn merged_by(&self, load: usize) -> Vec<bool> {
        let mut tainted = 0;
        (0..self.uses.instrs.len()).map(|i| i >= load && self.step(&mut tainted, &[load], i)).collect()
    }

    /// Whether the address of one of the loads depends on the value of one of them, over all iterations. `address(i, set)`: whether the
    /// address of such a load of instruction `i` has a register of the set.
    fn reach_address(&self, loads: &[usize], address: impl Fn(usize, RegisterSet) -> bool) -> bool {
        let mut tainted = 0;
        loop {
            let before = tainted;
            for i in 0..self.uses.instrs.len() {
                if address(i, tainted) {
                    return true;
                }
                self.step(&mut tainted, loads, i);
            }
            // (each round adds a register, or the next one is the same)
            if tainted == before {
                return false;
            }
        }
    }

    /// Whether a store of `bytes` bytes can overlap the next one: not if the address moves in steps of at least as many.
    fn can_overlap(&self, operand: usize, scale: Option<i64>, bytes: u32) -> bool {
        scale.unwrap_or(1) < bytes as i64 || self.bases[operand] & self.position != 0
    }
}

impl CanonicalStores {
    /// `None` without `canonicalAddresses`, and if it cannot matter (see [`CanonicalAddresses::new`])
    pub fn new(list: &InstrList, prep: &Prep, config: &UArchConfig, init_policy: InitPolicy) -> Option<CanonicalStores> {
        if !config.canonical_addresses {
            return None;
        }
        let mut mem_operands = Vec::new();
        let mut operands = vec![NONE; prep.props.len()];
        let mut max_bytes = 1;
        for (prop, info) in prep.props.iter().enumerate() {
            // (no uop is both: they use different ports)
            if info.has(pf::LOAD | pf::STORE_ADDR) {
                let Some(mem_addr) = prep.written_mem_addr(list, prop) else { continue };
                operands[prop] = mem_operands.len() as u32;
                if info.has(pf::STORE_ADDR) && config.store_forward_overlap {
                    // (at most 64 bytes, as the reference)
                    max_bytes = max_bytes.max(prep.info[info.instr as usize].mem_width.unwrap_or(0) / 8).min(64);
                }
                mem_operands.push(MemOperand { instr: info.instr as usize, mem_addr, is_store: info.has(pf::STORE_ADDR) });
            }
        }
        let addresses = CanonicalAddresses::new(list, &mem_operands, init_policy, config.load_value_numbering)?;
        let cursors = vec![Cursors::NEW; mem_operands.len()];
        let append = if config.store_forward_append {
            let bytes: Vec<u32> = mem_operands.iter().map(|o| prep.info[o.instr].mem_width.unwrap_or(0) as u32 / 8).collect();
            Append::new(list, &mem_operands, &bytes)
        } else {
            None
        };
        let (stores, max_bytes) = (LineMap::default(), max_bytes as u64);
        Some(CanonicalStores { addresses, stores, max_bytes, operands, cursors, append, appended: false })
    }

    /// a store-address uop (with an address) that writes to the store buffer entry `sbe`
    pub fn record(&mut self, prop: usize, instr: usize, sbe: u32) {
        let operand = self.operands[prop] as usize;
        let address = self.addresses.address(operand);
        self.stores.insert(address, sbe, &mut self.cursors[operand]);
        if let Some(append) = &mut self.append {
            append.record(operand, address, sbe);
        }
        self.addresses.record_store(address, instr);
    }

    /// `findCanonicalStore`: the most recent store to the address of a load uop, or (`storeForwardOverlap`) to one of the 63 bytes before
    /// it if the store reaches the load's first byte. Returns the store buffer entry (or NONE) and the distance of the load from its
    /// first byte. `width`: the width in bits of the store of an entry
    pub fn find(&mut self, prop: usize, width: impl Fn(u32) -> i64) -> (u32, i64) {
        let operand = self.operands[prop] as usize;
        let mut address = self.addresses.address(operand);
        let load_address = address;
        let mut found = (NONE, 0);
        self.appended = false;
        let last = self.max_bytes - 1;
        address.offset = address.offset.wrapping_sub(last);
        self.stores.for_range(address, self.max_bytes, &mut self.cursors[operand], |from_start, &mut sbe| {
            let distance = (last - from_start) as i64;
            if (found.0 == NONE || sbe > found.0) && (distance == 0 || distance < width(sbe) / 8) {
                found = (sbe, distance);
            }
        });
        if let Some(append) = &mut self.append {
            append.latest[operand] = Some(load_address);
            if let (NONE, Some(sbe)) = (found.0, append.find(operand, load_address)) {
                // (a distance that is not 0: never memory renaming)
                found = (sbe, 1);
                self.appended = true;
            }
        }
        found
    }

    /// calls `f(store buffer entry, distance)` for the most recent store to each address `from` to `to` - 1 bytes after that of a load or
    /// store uop, in no particular order (`storeForwardFailCommit`)
    pub fn for_stores_from(&mut self, prop: usize, from: i64, to: i64, mut f: impl FnMut(u32, i64)) {
        let operand = self.operands[prop] as usize;
        let mut address = self.addresses.address(operand);
        address.offset = address.offset.wrapping_add(from as u64);
        self.stores.for_range(address, (to - from) as u64, &mut self.cursors[operand], |i, &mut sbe| f(sbe, from + i as i64));
    }
}

/// What `mayBeMemRenamed` asks about the loads and stores (`memRenamingAddressForms`, `memRenamingLatestStore`,
/// `memRenamingMaxStores`).
pub(crate) struct StoreOrder {
    /// `memRenamingRulesForAll`; otherwise the conditions hold only for the stores that the canonical address alone finds
    pub for_all: bool,
    /// `canonicalMatchRenamed`
    pub canonical_match_renamed: bool,
    conditions: RenameConditions,
    /// property -> whether its address form allows renaming
    form_allowed: Vec<bool>,
    /// `latestStores`: property of a store-address uop -> its latest store buffer entry
    latest: Vec<u32>,
}

impl StoreOrder {
    /// `None` if no load is asked about: without `canonicalAddresses` and `memRenamingRulesForAll`, and without a renamed load
    pub fn new(list: &InstrList, prep: &Prep, config: &UArchConfig) -> Option<StoreOrder> {
        if (!config.canonical_addresses && !config.mem_renaming_rules_for_all) || !list.instrs.iter().any(|i| i.mem_renaming) {
            return None;
        }
        let conditions = RenameConditions::new(config);
        let form_allowed = |(prop, info): (usize, &super::prep::PropInfo)| {
            if !info.has(pf::LOAD | pf::STORE_ADDR) || conditions.all_forms() {
                return true;
            }
            prep.written_mem_addr(list, prop).is_none_or(|m| {
                if info.has(pf::STORE_ADDR) {
                    conditions.store_form_allowed(m)
                } else {
                    conditions.load_form_allowed(&list.instrs[info.instr as usize], m)
                }
            })
        };
        Some(StoreOrder {
            for_all: config.mem_renaming_rules_for_all,
            canonical_match_renamed: config.canonical_match_renamed,
            conditions,
            form_allowed: prep.props.iter().enumerate().map(form_allowed).collect(),
            latest: vec![NONE; prep.props.len()],
        })
    }

    pub fn record(&mut self, prop: usize, sbe: u32) {
        self.latest[prop] = sbe;
    }

    /// `mayBeMemRenamed` for a load uop and the store buffer entry `sbe` that `store_uop` (a store-address uop) wrote
    pub fn may_be_renamed(&self, load_prop: usize, store_uop: &SUop, sbe: u32, n_stores_between: u64) -> bool {
        let store_prop = store_uop.prop as usize;
        self.form_allowed[load_prop]
            && self.form_allowed[store_prop]
            && self.conditions.order_allowed(self.latest[store_prop] == sbe, n_stores_between)
    }
}
