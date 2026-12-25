//! `Renamer`, `StoreBufferEntry`, and `AbstractValueGenerator` (from `utils.py`).

use std::cmp::Reverse;
use super::store_search::{CanonicalStores, StoreOrder};
use super::prep::{inf, pf, AvKind, Key, MemAddrInfo, KEY_NONE, NONE};
use super::idx;
use super::{crash, FxHashMap, InitPolicy, LamCounts, RenamedOperand, SFused, SLam, Sim, SimError, READY_UNSET, UNSET};
use crate::config::Slots;
use crate::model::InstrList;

/// What the uops of an issue group use of it.
#[derive(Default)]
struct IssueGroup {
    slots: i64,
    mem_ops: i64,
    branches: i64,
    /// the number of 64-byte lines of code and the last one: (round, line)
    lines: i64,
    last_line: (i64, i64),
}

/// `AbstractValue`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct AbstractValue {
    pub base: u32,
    pub offset: i64,
}

/// (base, index, scale, disp)
pub(crate) type AbstractAddress = (Option<AbstractValue>, Option<AbstractValue>, Option<i64>, Option<i64>);

/// `sameLineFoldedOffsets` (`storePairFoldedOffsets`): the registers of both addresses have the same base values and the addresses
/// are less than 64 bytes apart
pub(crate) fn same_line_folded_offsets(a: &AbstractAddress, b: &AbstractAddress) -> bool {
    let base = |v: Option<AbstractValue>| v.map(|v| v.base);
    if base(a.0) != base(b.0) || base(a.1) != base(b.1) || a.2 != b.2 {
        return false;
    }
    let offset = |v: Option<AbstractValue>| v.map_or(0, |v| v.offset as i128);
    // (a scale of None or 0 counts as 1)
    let eff = |a: &AbstractAddress| a.3.unwrap_or(0) as i128 + offset(a.0) + offset(a.1) * a.2.filter(|&s| s != 0).unwrap_or(1) as i128;
    (eff(a) - eff(b)).abs() < 64
}

/// The abstract addresses (the keys of `storeBufferEntryDict` and `memValueDict`), interned: each distinct key (including
/// `None`) gets a number, and the two dicts become arrays indexed by it. They are only looked up, never iterated.
#[derive(Default)]
pub(crate) struct AddressTable {
    ids: FxHashMap<Option<AbstractAddress>, u32>,
    /// id -> abstract address
    pub values: Vec<Option<AbstractAddress>>,
    /// id -> `storeBufferEntryDict[key]` (NONE if not in the dict)
    sbe: Vec<u32>,
    /// id -> `memValueDict[key]`: (width, abstract value)
    mem_value: Vec<Option<(i64, AbstractValue)>>,
    /// for each address expression (`Prep::mem_addrs`, and one more for none), the last key computed for it and its id (NONE:
    /// none yet): the key of an expression only changes when one of its registers gets a new abstract value
    last: Vec<(Option<AbstractAddress>, u32)>,
}

impl AddressTable {
    fn new(n_mem_addrs: usize) -> AddressTable {
        AddressTable { last: vec![(None, NONE); n_mem_addrs + 1], ..Default::default() }
    }

    /// [`AddressTable::intern`] of the key of the address expression `site` (NONE: none)
    #[inline]
    fn intern_at(&mut self, site: u32, key: Option<AbstractAddress>) -> u32 {
        let slot = (site as usize).min(self.last.len() - 1);
        let (k, id) = self.last[slot];
        if id != NONE && k == key {
            return id;
        }
        let id = self.intern(key);
        self.last[slot] = (key, id);
        id
    }

    fn intern(&mut self, key: Option<AbstractAddress>) -> u32 {
        let next = idx(self.values.len());
        let id = *self.ids.entry(key).or_insert(next);
        if id == next {
            self.values.push(key);
            self.sbe.push(NONE);
            self.mem_value.push(None);
        }
        id
    }
}

/// `StoreBufferEntry`
pub(crate) struct StoreBufferEntry {
    /// the abstract address: an id of `Renamer::addrs`
    pub abstract_address: u32,
    /// uops that write to this entry
    pub uops: SmallU32List,
    pub address_ready_cycle: Option<i64>,
    pub data_ready_cycle: Option<i64>,
    /// width of the store (bits)
    pub width: Option<i64>,
    pub renamable: bool,
    /// the stored value was computed by the renamer (`memRenamingFoldedOnlyMov`)
    pub folded: bool,
    /// the store reads (a part of) a vector register
    pub vector: bool,
    /// `seq`: the order of the stores (`storeForwardOverlap`, `canonicalAddresses` or `memRenamingRulesForAll`; 0 for stores without
    /// an address or without one of the parameters)
    pub seq: u64,
    /// `storeForwardFailCommit`: the cycle in which the store is written to the cache (UNSET: not known yet)
    pub written: i64,
    /// `storeForwardFailLoads`: the loads that waited for `written` so far
    pub waiting_loads: u32,
    /// `storeForwardPartialDelay`: the store before this one that began at the same address (NONE: none)
    pub replaced: u32,
    /// `storeWriteBuffer`: its entry in the write buffer (NONE: it has not retired)
    pub buffer_entry: u32,
}

/// `storeBufferByBase` (`storeForwardOverlap`): (base, index, scale) -> {displacement: store buffer entry}. Each (base, index,
/// scale) is a group: a list of (displacement, entry) nodes in one arena (pointer loops make a new group in every iteration: no
/// allocation per group). A displacement appears once per group; a later store with it replaces the entry, as in the dict. The
/// search takes the entry with the largest `seq`, which does not depend on the order of the dict (the `seq` are distinct).
#[derive(Default)]
pub(crate) struct StoresByBase {
    groups: FxHashMap<(Option<AbstractValue>, Option<AbstractValue>, Option<i64>), u32>,
    /// first node of each group (NONE: none)
    heads: Vec<u32>,
    /// (displacement, store buffer entry, next node)
    nodes: Vec<(i64, u32, u32)>,
}

impl StoresByBase {
    /// `storeBufferByBase.setdefault(key[:3], {})[key[3] or 0] = sbe`
    fn insert(&mut self, key: &AbstractAddress, sbe: u32) {
        let next = idx(self.heads.len());
        let g = *self.groups.entry((key.0, key.1, key.2)).or_insert(next);
        if g == next {
            self.heads.push(NONE);
        }
        let d = key.3.unwrap_or(0);
        let mut n = self.heads[g as usize];
        while n != NONE {
            if self.nodes[n as usize].0 == d {
                self.nodes[n as usize].1 = sbe;
                return;
            }
            n = self.nodes[n as usize].2;
        }
        self.nodes.push((d, sbe, self.heads[g as usize]));
        self.heads[g as usize] = idx(self.nodes.len()) - 1;
    }
}

/// A list of `u32` that stores its first elements inline.
#[derive(Default, Clone)]
pub(crate) struct SmallU32List {
    len: u32,
    inline: [u32; 4],
    spill: Vec<u32>,
}

impl SmallU32List {
    pub fn push(&mut self, x: u32) {
        if (self.len as usize) < self.inline.len() {
            self.inline[self.len as usize] = x;
        } else {
            self.spill.push(x);
        }
        self.len += 1;
    }

    pub fn len(&self) -> usize {
        self.len as usize
    }

    pub fn get(&self, i: usize) -> u32 {
        if i < self.inline.len() {
            self.inline[i]
        } else {
            self.spill[i - self.inline.len()]
        }
    }
}

/// A small ordered list of keys (a value of `multiUseGPRDict`/`multiUseSIMDDict`) that stores up to 6 keys inline.
#[derive(Default, Clone)]
pub(crate) struct SmallKeys {
    len: u32,
    spilled: bool,
    inline: [Key; 6],
    heap: Vec<Key>,
}

impl SmallKeys {
    pub fn as_slice(&self) -> &[Key] {
        if self.spilled {
            &self.heap
        } else {
            &self.inline[..self.len as usize]
        }
    }

    pub fn len(&self) -> usize {
        self.len as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn push(&mut self, k: Key) {
        if self.spilled {
            self.heap.push(k);
        } else if (self.len as usize) < self.inline.len() {
            self.inline[self.len as usize] = k;
        } else {
            self.heap.extend_from_slice(&self.inline);
            self.heap.push(k);
            self.spilled = true;
        }
        self.len += 1;
    }

    pub fn retain(&mut self, f: impl Fn(&Key) -> bool) {
        if self.spilled {
            self.heap.retain(|k| f(k));
            self.len = idx(self.heap.len());
        } else {
            let mut n = 0;
            for i in 0..self.len as usize {
                let k = self.inline[i];
                if f(&k) {
                    self.inline[n] = k;
                    n += 1;
                }
            }
            self.len = n as u32;
        }
    }

    /// removes the element at `pos`, keeping the order
    pub fn remove(&mut self, pos: usize) {
        if self.spilled {
            self.heap.remove(pos);
        } else {
            let n = self.len as usize;
            assert!(pos < n);
            self.inline.copy_within(pos + 1..n, pos);
        }
        self.len -= 1;
    }
}

/// `RenameDictEntry`
#[derive(Clone, Copy)]
struct RenameDictEntry {
    renamed_op: u32,
    renamed_by_elim_32bit_move: bool,
}

/// `AbstractValueGenerator`
struct AbstractValueGenerator {
    init_policy: InitPolicy,
    load_value_numbering: bool,
    // (memValueDict is in Renamer::addrs)
    next_base: u32,
    init_value: AbstractValue,
    abstract_value_dict: Vec<Option<AbstractValue>>,
    cur_instr_rnd_abstract_value_dict: Vec<(Key, AbstractValue)>,
}

impl AbstractValueGenerator {
    fn generate_fresh_abstract_value(&mut self) -> AbstractValue {
        let v = AbstractValue { base: self.next_base, offset: 0 };
        self.next_base += 1;
        v
    }

    /// `getAbstractValueForReg` for a register (key of the canonical register)
    fn get_abstract_value_for_reg(&mut self, key: Key) -> AbstractValue {
        if let Some(v) = self.abstract_value_dict[key as usize] {
            return v;
        }
        let v = if self.init_policy == InitPolicy::Diff { self.generate_fresh_abstract_value() } else { self.init_value };
        self.abstract_value_dict[key as usize] = Some(v);
        v
    }

    /// `getAddressKey`
    fn get_address_key(&mut self, m: &MemAddrInfo) -> AbstractAddress {
        let base = m.base.map(|k| self.get_abstract_value_for_reg(k));
        let index = m.index.map(|k| self.get_abstract_value_for_reg(k));
        (base, index, m.scale, m.disp)
    }

    fn finish_cur_instr(&mut self) {
        for &(k, v) in &self.cur_instr_rnd_abstract_value_dict {
            self.abstract_value_dict[k as usize] = Some(v);
        }
        self.cur_instr_rnd_abstract_value_dict.clear();
    }
}

pub(crate) struct Renamer {
    abs_val_gen: AbstractValueGenerator,
    rename_dict: Vec<Option<RenameDictEntry>>,
    // renamed operands written by the current instruction
    cur_instr_rnd_rename_dict: Vec<(Key, RenameDictEntry)>,
    /// `curInstrPseudoOpDict`: the renamed operand of each pseudo operand, by its number in the listing (`OpId`; NONE: not written yet). A
    /// table and not a list to search, since a microcoded instruction can have thousands of them. Not cleared after an instruction: a
    /// uop only reads what an earlier uop of the same instance wrote.
    pseudo_ops: Vec<u32>,
    n_gpr_move_elim_in_cycle: CycleCounter,
    /// renamed operand -> registers
    multi_use_gpr_dict: Vec<(u32, SmallKeys)>,
    multi_use_gpr_dict_use_in_cycle: CycleCounter,
    n_simd_move_elim_in_cycle: CycleCounter,
    multi_use_simd_dict: Vec<(u32, SmallKeys)>,
    multi_use_simd_dict_use_in_cycle: CycleCounter,
    renamer_active_cycle: i64,
    /// `microcodeDispatch`: the instance that is being dispatched, the cycles that are left for it (nothing else is dispatched),
    /// and the slots that it takes from the next cycle
    microcode_inst: u32,
    microcode_cycles: i64,
    microcode_slots: i64,
    cur_store_buffer_entry: u32,
    /// the abstract addresses, with `storeBufferEntryDict` and `memValueDict`
    pub addrs: AddressTable,
    /// register -> width of the operation if its value was computed by the renamer
    folded_width: Vec<Option<i64>>,
    cur_instr_folded_width: Vec<(Key, i64)>,
    /// last uop for which register merge uops were issued
    last_reg_merge_issued: u32,
    pub sbes: Vec<StoreBufferEntry>,
    /// `storeBufferByBase` (`storeForwardOverlap`)
    stores_by_base: StoresByBase,
    /// `storeSeq`
    store_seq: u64,
    /// `canonicalAddr` and `canonicalStores` (`canonicalAddresses`)
    pub canonical: Option<Box<CanonicalStores>>,
    /// `latestStores` and the conditions of memory renaming
    pub store_order: Option<Box<StoreOrder>>,
    /// `failSerial[0]`: the ready cycle of the last load whose forwarding failed (`storeForwardFailInterval`; the uops that share the
    /// cell are those with `forward_fails`, if the interval is not 0)
    pub fail_serial_last: Option<i64>,
    /// `storeForwardFailCommit`: the store written to the cache last, and whether the next one can be written in the same cycle
    pub last_written: Option<(u32, bool)>,
    /// `storeWriteBuffer`
    pub write_buffer: super::write_buffer::WriteBuffer,
    /// `storeWriteBuffer`: the loads whose forwarding fails, the stores that their bytes come from, and a reused buffer
    pub failed_loads: Vec<super::write_buffer::FailedLoad>,
    pub fail_store_list: Vec<u32>,
    fail_stores_buf: Vec<(u32, i64, i64)>,
}

impl Renamer {
    /// `AbstractValueGenerator.__init__` with initPolicy 'stack': RSP and RBP get fresh abstract values (the other registers start
    /// with the common initial value); a register without a key is not used by the block
    pub fn seed_stack_registers(&mut self, rsp: Option<Key>, rbp: Option<Key>) {
        let g = &mut self.abs_val_gen;
        for k in [rsp, rbp] {
            let v = g.generate_fresh_abstract_value();
            if let Some(k) = k {
                g.abstract_value_dict[k as usize] = Some(v);
            }
        }
    }

    /// `window`: `moveEliminationPipelineLength`
    /// `n_mem_addrs`: the number of address expressions (`Prep::mem_addrs`); `n_operands`: of operands of the listing
    pub fn new(init_policy: InitPolicy, load_value_numbering: bool, n_keys: usize, window: i64, n_mem_addrs: usize, n_operands: usize) -> Renamer {
        let mut g = AbstractValueGenerator {
            init_policy,
            load_value_numbering,
            next_base: 0,
            init_value: AbstractValue { base: 0, offset: 0 },
            abstract_value_dict: vec![None; n_keys],
            cur_instr_rnd_abstract_value_dict: Vec::new(),
        };
        g.init_value = g.generate_fresh_abstract_value();
        Renamer {
            abs_val_gen: g,
            rename_dict: vec![None; n_keys],
            cur_instr_rnd_rename_dict: Vec::new(),
            pseudo_ops: vec![NONE; n_operands],
            n_gpr_move_elim_in_cycle: CycleCounter::new(window),
            multi_use_gpr_dict: Vec::new(),
            multi_use_gpr_dict_use_in_cycle: CycleCounter::new(window),
            n_simd_move_elim_in_cycle: CycleCounter::new(window),
            multi_use_simd_dict: Vec::new(),
            multi_use_simd_dict_use_in_cycle: CycleCounter::new(window),
            renamer_active_cycle: 0,
            microcode_inst: NONE,
            microcode_cycles: 0,
            microcode_slots: 0,
            cur_store_buffer_entry: NONE,
            addrs: AddressTable::new(n_mem_addrs),
            folded_width: vec![None; n_keys],
            cur_instr_folded_width: Vec::new(),
            last_reg_merge_issued: NONE,
            sbes: Vec::new(),
            stores_by_base: StoresByBase::default(),
            store_seq: 0,
            canonical: None,
            store_order: None,
            fail_serial_last: None,
            last_written: None,
            write_buffer: Default::default(),
            failed_loads: Vec::new(),
            fail_store_list: Vec::new(),
            fail_stores_buf: Vec::new(),
        }
    }
}

/// A per-cycle counter of the renamer (`nGPRMoveElimInCycle` etc.): one value for each of the cycles 0, 1, ... (cycle 0 is 0),
/// of which only the last `window` are read (`moveEliminationPipelineLength`): they are kept in a ring (all of them if the
/// window is large).
struct CycleCounter {
    ring: Vec<i64>,
    /// the length of the ring; 0: no ring, `ring` holds all values
    len: i64,
    /// the number of values pushed (the cycle of the next value)
    n: i64,
}

impl CycleCounter {
    fn new(window: i64) -> CycleCounter {
        // (a power of two, so that the position is a mask)
        let len = if window <= 4096 { (window.max(1) as u64).next_power_of_two() as i64 } else { 0 };
        let mut c = CycleCounter { ring: vec![0; len as usize], len, n: 0 };
        c.push(0);
        c
    }

    fn push(&mut self, v: i64) {
        if self.len == 0 {
            self.ring.push(v);
        } else {
            self.ring[(self.n & (self.len - 1)) as usize] = v;
        }
        self.n += 1;
    }

    /// `d.get(cycle, 0)`, for cycles in the window `n - window .. n`; 0 for cycles that are not set yet or negative
    #[inline]
    fn get_or_0(&self, cycle: i64) -> i64 {
        if cycle < 0 || cycle >= self.n {
            0
        } else if self.len == 0 {
            self.ring[cycle as usize]
        } else {
            debug_assert!(cycle >= self.n - self.len);
            self.ring[(cycle & (self.len - 1)) as usize]
        }
    }
}

/// see `Sim::grow_large_ren_lists` (64 MB)
pub(crate) const LARGE_REN_LISTS: usize = 1 << 24;

/// `d[key] = value` for the small insertion-ordered dicts
fn dict_set<K: PartialEq, V>(d: &mut Vec<(K, V)>, key: K, value: V) {
    match d.iter_mut().find(|e| e.0 == key) {
        Some(e) => e.1 = value,
        None => d.push((key, value)),
    }
}

impl<'a> Sim<'a> {
    /// A large list of operands grows by a quarter, not to twice its size: the thousands of uops of RDRAND on SKL read more than a thousand
    /// operands each, and the old and the new list have to fit into the memory of a WebAssembly module. (The list always has room for
    /// the uops of a cycle after this; if it had not, `push` would grow it.)
    #[cold]
    #[inline(never)]
    pub(crate) fn grow_large_ren_lists(&mut self) {
        let capacity = self.ren_lists.capacity();
        if capacity - self.ren_lists.len() < 1 << 16 {
            self.ren_lists.reserve_exact(capacity / 4);
        }
    }

    fn new_renamed_operand(&mut self, uop: u32, ready: i64, lat: i64) -> u32 {
        self.ren_ops.push(RenamedOperand { uop, ready, lat });
        (self.ren_ops.len() - 1) as u32
    }

    /// `renameDict.setdefault(key, RenameDictEntry(RenamedOperand(ready=-1), False))`
    fn rename_dict_setdefault(&mut self, key: Key) -> RenameDictEntry {
        if let Some(e) = self.rn.rename_dict[key as usize] {
            return e;
        }
        let r = self.new_renamed_operand(NONE, -1, 1);
        let e = RenameDictEntry { renamed_op: r, renamed_by_elim_32bit_move: false };
        self.rn.rename_dict[key as usize] = Some(e);
        e
    }

    /// `AbstractValueGenerator.__computeAbstractValue`
    fn compute_abstract_value(&mut self, instr: usize) -> AbstractValue {
        let info = &self.prep.info[instr];
        let g = &mut self.rn.abs_val_gen;
        if g.load_value_numbering && info.has(inf::HAS_INPUT_MEM) && !info.has(inf::HAS_OUTPUT_MEM) {
            if let (Some(width), Some(mem)) = (info.mov_load_width, self.prep.mem_addr(info.in_mem0)) {
                let id = self.rn.addrs.intern_at(info.in_mem0, Some(g.get_address_key(mem)));
                if self.rn.addrs.mem_value[id as usize].map(|v| v.0) != Some(width) {
                    let fresh = g.generate_fresh_abstract_value();
                    self.rn.addrs.mem_value[id as usize] = Some((width, fresh));
                }
                return self.rn.addrs.mem_value[id as usize].unwrap().1;
            }
        }
        if let Some(in_reg0) = info.in_reg0 {
            let abs_val = g.get_abstract_value_for_reg(in_reg0);
            match info.av_kind {
                AvKind::Copy => abs_val,
                AvKind::Add(imm) => AbstractValue { base: abs_val.base, offset: abs_val.offset.wrapping_add(imm) },
                AvKind::Sub(imm) => AbstractValue { base: abs_val.base, offset: abs_val.offset.wrapping_sub(imm) },
                AvKind::Inc => AbstractValue { base: abs_val.base, offset: abs_val.offset.wrapping_add(1) },
                AvKind::Dec => AbstractValue { base: abs_val.base, offset: abs_val.offset.wrapping_sub(1) },
                AvKind::Fresh => g.generate_fresh_abstract_value(),
            }
        } else {
            g.generate_fresh_abstract_value()
        }
    }

    /// `AbstractValueGenerator.setAbstractValueForCurInstr`
    fn set_abstract_value_for_cur_instr(&mut self, key: Key, instr: usize) {
        let v = self.compute_abstract_value(instr);
        dict_set(&mut self.rn.abs_val_gen.cur_instr_rnd_abstract_value_dict, key, v);
    }

    /// `Renamer.getStoreBufferKey`, interned
    /// (`site`: the index of `mem_addr` in `Prep::mem_addrs`, or NONE)
    fn get_store_buffer_key(&mut self, site: u32, mem_addr: Option<&MemAddrInfo>) -> u32 {
        let key = mem_addr.map(|m| self.rn.abs_val_gen.get_address_key(m));
        self.rn.addrs.intern_at(site, key)
    }

    /// The store that a load reads if memory operands are compared operand by operand (`storeBufferEntryDict`, `storeBufferByBase`): the
    /// store buffer entry (or NONE) and the distance of the load from its first byte.
    #[inline]
    fn find_store_by_operands(&mut self, mem_addr_id: u32, mem_addr: &MemAddrInfo) -> (u32, i64) {
        let key = self.get_store_buffer_key(mem_addr_id, Some(mem_addr));
        let mut sbe = self.rn.addrs.sbe[key as usize];
        let mut overlap_offset = 0i64;
        if !self.cfg.store_forward_overlap {
            return (sbe, overlap_offset);
        }
        if let Some(k) = self.rn.addrs.values[key as usize] {
            // the most recent store whose bytes contain the load's first byte (storeForwardOverlap)
            let d = k.3.unwrap_or(0);
            let sb = &self.rn.stores_by_base;
            if let Some(&g) = sb.groups.get(&(k.0, k.1, k.2)) {
                let mut n = sb.heads[g as usize];
                while n != NONE {
                    let (ds, e, next) = sb.nodes[n as usize];
                    let es = &self.rn.sbes[e as usize];
                    if let Some(w) = es.width.filter(|&w| w != 0) {
                        if ds < d && d < ds + w.div_euclid(8) && (sbe == NONE || es.seq > self.rn.sbes[sbe as usize].seq) {
                            sbe = e;
                            overlap_offset = d - ds;
                        }
                    }
                    n = next;
                }
            }
        }
        (sbe, overlap_offset)
    }

    /// Creates what the renamer keeps about the stores for `canonicalAddresses` and `memRenamingRulesForAll`, and marks the uops that
    /// need it, so that the others only test a flag.
    pub(crate) fn init_store_search(&mut self, list: &InstrList, init_policy: InitPolicy) {
        self.rn.canonical = CanonicalStores::new(list, &self.prep, self.cfg, init_policy).map(Box::new);
        self.rn.store_order = StoreOrder::new(list, &self.prep, self.cfg).map(Box::new);
        let (tracked, canonical) = (self.rn.canonical.is_some() || self.rn.store_order.is_some(), &self.rn.canonical);
        for info in &mut self.prep.props {
            if tracked && info.has(pf::LOAD | pf::STORE_ADDR) && info.mem_addr != NONE {
                info.flags |= pf::TRACKED;
            }
            let ends_instr = info.flags & (pf::LAST | pf::REG_MERGE | pf::STACK_SYNC) == pf::LAST;
            if ends_instr && canonical.as_ref().is_some_and(|c| c.addresses.has_effect(info.instr as usize)) {
                info.flags |= pf::CANONICAL_EFFECT;
            }
        }
    }

    /// a store-address uop with an address that writes to the store buffer entry `sbe`
    #[inline(never)]
    fn track_store(&mut self, prop_id: usize, sbe: u32) {
        if let Some(order) = &mut self.rn.store_order {
            order.record(prop_id, sbe);
        }
        if let Some(canonical) = &mut self.rn.canonical {
            canonical.record(prop_id, self.prep.props[prop_id].instr as usize, sbe);
        }
    }

    /// The same with `canonicalAddresses` or `memRenamingRulesForAll` (`findCanonicalStore`), and whether the load can get the value by
    /// memory renaming (`mayBeMemRenamed`).
    #[inline(never)]
    fn find_store(&mut self, prop_id: usize, mem_addr_id: u32, mem_addr: &MemAddrInfo) -> (u32, i64, bool) {
        // the store that the canonical address finds counts, also if it finds none
        let found = self.rn.canonical.as_mut().map(|canonical| {
            let sbes = &self.rn.sbes;
            canonical.find(prop_id, |e| sbes[e as usize].width.unwrap_or(0))
        });
        if let Some((NONE, _)) = found {
            return (NONE, 0, true);
        }
        let (mut sbe, mut overlap_offset) = self.find_store_by_operands(mem_addr_id, mem_addr);
        // The operand-by-operand comparison tells whether the canonical address was needed. The distance is always that of the canonical
        // addresses: the abstract values of the operands do not follow the implicit changes of RSP (PUSH and POP between the two).
        let mut canonical_only = false;
        if let Some((store, distance)) = found {
            canonical_only = store != sbe;
            (sbe, overlap_offset) = (store, distance);
        }
        let mut renaming_allowed = true;
        if let (Some(order), true) = (&self.rn.store_order, sbe != NONE && self.prep.props[prop_id].has(pf::MEM_RENAMING)) {
            if canonical_only || order.for_all {
                let sb = &self.rn.sbes[sbe as usize];
                renaming_allowed = (!canonical_only || order.canonical_match_renamed)
                    && order.may_be_renamed(prop_id, &self.uops[sb.uops.get(0) as usize], sbe, self.rn.store_seq - sb.seq);
            }
        }
        (sbe, overlap_offset, renaming_allowed)
    }

    /// calls `f(store, distance)` for the most recent store to each address `from` to `to` - 1 bytes after that of a load or store
    #[inline(never)]
    fn for_stores_from(&mut self, prop_id: usize, mem_addr_id: u32, mem_addr: &MemAddrInfo, from: i64, to: i64, mut f: impl FnMut(u32, i64)) {
        if let (Some(canonical), true) = (self.rn.canonical.as_mut(), self.prep.props[prop_id].has(pf::TRACKED)) {
            canonical.for_stores_from(prop_id, from, to, f);
            return;
        }
        let key = self.get_store_buffer_key(mem_addr_id, Some(mem_addr));
        let Some(k) = self.rn.addrs.values[key as usize] else { return };
        let sb = &self.rn.stores_by_base;
        let Some(&g) = sb.groups.get(&(k.0, k.1, k.2)) else { return };
        let mut n = sb.heads[g as usize];
        while n != NONE {
            let (ds, e, next) = sb.nodes[n as usize];
            let distance = ds - k.3.unwrap_or(0);
            if (from..to).contains(&distance) {
                f(e, distance);
            }
            n = next;
        }
    }

    /// `storeForwardFailCommit`: the youngest store that begins after the first byte of a load and before its end (NONE: none)
    fn find_store_inside(&mut self, prop_id: usize, mem_addr_id: u32, mem_addr: &MemAddrInfo, width: Option<i64>) -> u32 {
        let bytes = width.unwrap_or(0) / 8;
        let mut found = NONE;
        if bytes > 1 {
            self.for_stores_from(prop_id, mem_addr_id, mem_addr, 1, bytes, |e, _| {
                if found == NONE || e > found {
                    found = e;
                }
            });
        }
        found
    }

    /// the bytes that a store writes (0: not known)
    fn store_bytes(&self, sbe: u32) -> i64 {
        self.rn.sbes[sbe as usize].width.unwrap_or(0) / 8
    }

    /// `storeForwardHiddenStores`, `storeWriteBuffer`: the youngest of `sbe` and the older stores to its address, down to those that are in the cache, that
    /// writes more than `bytes` bytes (NONE: none)
    fn find_wider_store(&self, sbe: u32, bytes: i64) -> u32 {
        let mut e = sbe;
        while e != NONE && self.store_bytes(e) <= bytes {
            e = self.rn.sbes[e as usize].replaced;
            if e != NONE && self.in_cache(e) {
                return NONE;
            }
        }
        e
    }

    /// `storeForwardHiddenStores`, `storeWriteBuffer`: what the other searches found for a load of `bytes` bytes (the youngest store with its first byte, the
    /// distance of the load from the first byte of that store, and the youngest store that begins inside of the load), or a younger store
    /// that they do not see, because a younger one, to the same address, did not write any byte of the load
    #[inline(never)]
    fn find_hidden_store(
        &mut self,
        prop_id: usize,
        mem_addr_id: u32,
        mem_addr: &MemAddrInfo,
        bytes: i64,
        (sbe, overlap_offset, inner): (u32, i64, u32),
    ) -> (u32, i64, u32) {
        let mut heads = SmallU32List::default();
        self.for_stores_from(prop_id, mem_addr_id, mem_addr, -63, bytes, |e, distance| {
            heads.push(e);
            heads.push((distance + 64) as u32);
        });
        let (mut found, mut offset, mut hidden) = (NONE, 0, false);
        for i in (0..heads.len()).step_by(2) {
            let (head, distance) = (heads.get(i), heads.get(i + 1) as i64 - 64);
            let e = self.find_wider_store(head, (-distance).max(0));
            if e != NONE && (found == NONE || e > found) {
                (found, offset, hidden) = (e, -distance, e != head);
            }
        }
        let younger = |than: u32| than == NONE || found > than;
        if !hidden || !younger(sbe) || !younger(inner) {
            (sbe, overlap_offset, inner)
        } else if offset < 0 {
            (sbe, overlap_offset, found)
        } else {
            (found, offset, NONE)
        }
    }

    /// `storeForwardPartialDelay`: for a load of `bytes` bytes whose youngest store `sbe` has only the first ones, the youngest older
    /// store that wrote one of the others (NONE: none that may still wait)
    #[inline(never)]
    fn find_older_store(&mut self, prop_id: usize, mem_addr_id: u32, mem_addr: &MemAddrInfo, bytes: i64, sbe: u32) -> u32 {
        let store_bytes = |sim: &Sim, e: u32| sim.rn.sbes[e as usize].width.unwrap_or(0) / 8;
        let first = store_bytes(self, sbe);
        let mut candidates = SmallU32List::default();
        // (a store writes at most 64 bytes, as in `CanonicalStores::find`)
        self.for_stores_from(prop_id, mem_addr_id, mem_addr, -63, bytes, |e, distance| {
            if distance != 0 {
                candidates.push(e);
                candidates.push((distance + 64) as u32);
            }
        });
        let mut found = NONE;
        for i in (0..candidates.len()).step_by(2) {
            let (mut e, distance) = (candidates.get(i), candidates.get(i + 1) as i64 - 64);
            if self.cfg.store_forward_hidden_stores {
                e = self.find_wider_store(e, first - distance);
                if e == NONE {
                    continue;
                }
            }
            if distance + store_bytes(self, e) > first && (found == NONE || e > found) {
                found = e;
            }
        }
        // the stores before it to the same address, down to those that are in the cache
        let mut e = self.rn.sbes[sbe as usize].replaced;
        while e != NONE && (found == NONE || e > found) && !self.in_cache(e) {
            if store_bytes(self, e) > first {
                found = e;
            }
            e = self.rn.sbes[e as usize].replaced;
        }
        if found != NONE && self.in_cache(found) {
            return NONE;
        }
        found
    }

    /// `storeWriteBuffer`: the entry in `Renamer::failed_loads` of a load of `bytes` bytes: the older stores that wrote some of them and
    /// may still wait
    #[inline(never)]
    fn find_fail_stores(&mut self, prop_id: usize, mem_addr_id: u32, mem_addr: &MemAddrInfo, bytes: i64) -> u32 {
        // (store buffer entry, position in the load, width)
        let mut stores = std::mem::take(&mut self.rn.fail_stores_buf);
        stores.clear();
        self.for_stores_from(prop_id, mem_addr_id, mem_addr, -63, bytes, |e, distance| stores.push((e, distance, 0)));
        // (and the stores before them to the same addresses)
        let mut i = 0;
        while i < stores.len() {
            let sb = &self.rn.sbes[stores[i].0 as usize];
            stores[i].2 = sb.width.unwrap_or(0) / 8;
            // (a store that has left the buffer long ago is in the cache; `regs.clock` is the cycle before this one)
            if self.rn.write_buffer.entry(sb.buffer_entry).is_some_and(|b| b.enters + 32 <= self.regs.clock) {
                stores.swap_remove(i);
                continue;
            }
            if sb.replaced != NONE && stores.len() < 256 {
                stores.push((sb.replaced, stores[i].1, 0));
            }
            i += 1;
        }
        stores.retain(|s| s.1 + s.2 > 0);
        let start = self.rn.fail_store_list.len();
        super::write_buffer::sources(&mut stores, bytes, &mut self.rn.fail_store_list);
        let n = self.rn.fail_store_list.len() - start;
        self.rn.failed_loads.push(super::write_buffer::FailedLoad { stores: (idx(start), idx(n)), retires_early: 0 });
        self.rn.fail_stores_buf = stores;
        idx(self.rn.failed_loads.len() - 1)
    }

    /// `storeWriteBuffer`: a store retires in cycle `clock`
    pub(crate) fn enter_write_buffer(&mut self, clock: i64, sbe: u32) {
        let rule = self.cfg.store_write_buffer.unwrap();
        let sb = &self.rn.sbes[sbe as usize];
        let address = self.rn.addrs.values[sb.abstract_address as usize].as_ref();
        let entry = self.rn.write_buffer.add(rule, clock, address, sb.width.unwrap_or(0) / 8);
        self.rn.sbes[sbe as usize].buffer_entry = entry;
    }

    /// whether a load dispatched from now on finds the bytes of the store in the cache (`storeForwardFailCommit`)
    fn in_cache(&self, sbe: u32) -> bool {
        let written = self.rn.sbes[sbe as usize].written;
        let visible = self.cfg.store_forward_fail_commit.map_or(0, |c| c.0);
        // (`regs.clock`: the last cycle of the reorder buffer)
        written != UNSET && written + visible <= self.regs.clock
    }

    /// `storeForwardFailCommit`: a store retires in cycle `clock`; when it is written to the cache
    pub(crate) fn write_store(&mut self, clock: i64, sbe: u32) {
        let mut written = clock;
        let mut pairs = !self.cfg.first_store_written_alone;
        if let Some((last, last_pairs)) = self.rn.last_written {
            let last_cycle = self.rn.sbes[last as usize].written;
            if clock <= last_cycle {
                let line = |s: u32| self.rn.addrs.values[self.rn.sbes[s as usize].abstract_address as usize];
                let same_line = match (line(last), line(sbe)) {
                    // (as for the store ports)
                    (Some(a), Some(b)) if self.cfg.store_pair_folded_offsets => same_line_folded_offsets(&a, &b),
                    (Some(a), Some(b)) => {
                        (a.0, a.1, a.2) == (b.0, b.1, b.2) && (a.3.unwrap_or(0) - b.3.unwrap_or(0)).abs() < 64
                    }
                    _ => false,
                };
                if last_pairs && same_line {
                    written = last_cycle;
                    pairs = false;
                } else {
                    written = last_cycle + 1;
                    pairs = true;
                }
            }
        }
        self.rn.sbes[sbe as usize].written = written;
        self.rn.last_written = Some((sbe, pairs));
    }

    /// the renamed operand that the store-data uops of a store read (NONE: none, or more than one)
    fn stored_operand(&self, sbe: u32) -> u32 {
        let store = &self.rn.sbes[sbe as usize];
        let mut stored = (0..store.uops.len())
            .map(|i| &self.uops[store.uops.get(i) as usize])
            .filter(|uop| self.prep.props[uop.prop as usize].has(pf::STORE_DATA))
            .flat_map(|uop| uop.ren_in());
        match (stored.next(), stored.next()) {
            (Some(i), None) => self.ren_lists[i as usize],
            _ => NONE,
        }
    }

    /// Adds a laminated uop to an issue group; false: it does not fit.
    #[inline]
    fn add_to_group(&self, group: &mut IssueGroup, lam: u32) -> bool {
        let (l, cfg) = (&self.lams[lam as usize], self.cfg);
        let slots = group.slots + l.n_fused_uops as i64 + l.counts.extra_slots as i64;
        let mem_ops = l.counts.mem_ops as i64;
        if slots > cfg.issue_width || (mem_ops != 0 && group.mem_ops != 0 && group.mem_ops + mem_ops > cfg.mem_ops_per_group) {
            return false;
        }
        if (cfg.lines_per_group != 0 || cfg.branches_per_group != 0) && !self.add_code_lines(group, l.first_uop) {
            return false;
        }
        group.slots = slots;
        group.mem_ops += mem_ops;
        true
    }

    /// `linesPerGroup`, `branchesPerGroup`: the part of `add_to_group` for the instruction that starts with `first_uop`
    fn add_code_lines(&self, group: &mut IssueGroup, first_uop: u32) -> bool {
        let uop = &self.uops[first_uop as usize];
        let prop = &self.prep.props[uop.prop as usize];
        if !prop.has(pf::FIRST) {
            return true;
        }
        let (mut n_lines, mut last_line) = (group.lines, group.last_line);
        let round = self.insts[uop.instr_instance as usize].rnd;
        for line in self.lines_of(uop.instr_instance) {
            if n_lines == 0 || (round, line) > last_line {
                n_lines += 1;
                last_line = (round, line);
            }
        }
        let branches = group.branches + self.prep.info[prop.instr as usize].has(inf::BRANCH | inf::MACRO_FUSED_NEXT) as i64;
        if (self.cfg.lines_per_group != 0 && n_lines > self.cfg.lines_per_group && group.lines != 0)
            || (self.cfg.branches_per_group != 0 && branches > self.cfg.branches_per_group)
        {
            return false;
        }
        (group.lines, group.last_line, group.branches) = (n_lines, last_line, branches);
        true
    }

    /// whether the next issue group has more loads than the load queue has free entries (`loadQueueSize`): then the whole group
    /// waits
    pub(crate) fn load_queue_is_full(&mut self, clock: i64) -> bool {
        let cfg = self.cfg;
        if cfg.load_queue_size == 0 {
            return false;
        }
        // (`load_queue_used` is an upper bound as long as the freed entries are not subtracted)
        let most = cfg.issue_width * self.prep.max_lam_loads;
        if self.sched.load_queue_used + most <= cfg.load_queue_size {
            return false;
        }
        while self.sched.load_queue_free.peek().is_some_and(|&Reverse(c)| c <= clock) {
            self.sched.load_queue_free.pop();
            self.sched.load_queue_used -= 1;
        }
        let n_loads = self.next_group_loads();
        n_loads != 0 && self.sched.load_queue_used + n_loads > cfg.load_queue_size
    }

    /// the loads of the group that `renamer_cycle` would issue now, with all its reasons to end a group that the configurations with
    /// `loadQueueSize` have
    fn next_group_loads(&self) -> i64 {
        let mut group = IssueGroup { slots: self.rn.microcode_slots, ..Default::default() };
        let mut n_loads = 0;
        let (mut inst, mut cycles) = (self.rn.microcode_inst, self.rn.microcode_cycles);
        let mut microcoded = false;
        for (i, &lam) in self.idq.iter().enumerate() {
            let l = &self.lams[lam as usize];
            let uop = &self.uops[l.first_uop as usize];
            let prop = &self.prep.props[uop.prop as usize];
            if self.prep.any_microcode_dispatch {
                let own_cycles = self.prep.info[prop.instr as usize].microcode_dispatch.0;
                if inst != uop.instr_instance {
                    if cycles > 0 || microcoded || (own_cycles > 0 && i > 0) {
                        break;
                    }
                    if own_cycles > 0 {
                        (inst, cycles, group.slots) = (uop.instr_instance, own_cycles, 0);
                    }
                }
                microcoded = own_cycles > 0;
            }
            // (merge uops are a group of their own)
            if (prop.has(pf::FIRST_MERGE) && (i > 0 || self.rn.last_reg_merge_issued != l.first_uop))
                || (prop.has(pf::FIRST_SERIALIZING) && !self.rob_is_executed(self.regs.clock))
                || !self.add_to_group(&mut group, lam)
            {
                break;
            }
            n_loads += l.counts.loads as i64;
        }
        n_loads
    }

    /// `Renamer.cycle`: writes the fused uops that are issued in this cycle to `renamer_uops` (which must be empty). In order: take
    /// uops from the IDQ as long as they fit; decide which moves are eliminated; rename every uop; count the move-elimination slots.
    pub(crate) fn renamer_cycle(&mut self, renamer_uops: &mut Vec<u32>) -> Result<(), SimError> {
        debug_assert!(renamer_uops.is_empty());
        self.rn.renamer_active_cycle += 1;

        self.take_issue_group(renamer_uops);

        if self.rn.microcode_cycles > 0 {
            self.rn.microcode_cycles -= 1;
        } else if !renamer_uops.is_empty() {
            self.rn.microcode_slots = 0;
        }

        let (n_gpr_move_elim, n_simd_move_elim) = self.eliminate_moves(renamer_uops)?;
        if n_gpr_move_elim == 0 && !self.cfg.move_elimination_gpr_all_aliases_must_be_overwritten {
            self.rn.multi_use_gpr_dict.retain(|e| e.1.len() > 1);
        }
        if n_simd_move_elim == 0 {
            self.rn.multi_use_simd_dict.retain(|e| e.1.len() > 1);
        }

        for &fused in renamer_uops.iter() {
            for u in self.fused[fused as usize].unfused_uops() {
                self.rename_uop(u)?;
            }
        }

        self.rn.n_gpr_move_elim_in_cycle.push(n_gpr_move_elim);
        self.rn.n_simd_move_elim_in_cycle.push(n_simd_move_elim);

        self.rn.multi_use_gpr_dict.retain(|e| !e.1.is_empty());
        let n = self.rn.multi_use_gpr_dict.len() as i64;
        self.rn.multi_use_gpr_dict_use_in_cycle.push(n);

        self.rn.multi_use_simd_dict.retain(|e| !e.1.is_empty());
        let n = self.rn.multi_use_simd_dict.len() as i64;
        self.rn.multi_use_simd_dict_use_in_cycle.push(n);

        Ok(())
    }

    /// The first loop of `Renamer.cycle`: moves uops from the IDQ to `renamer_uops` until one of them has to wait for the next cycle.
    /// Each `break` is a reason to wait.
    #[inline]
    fn take_issue_group(&mut self, renamer_uops: &mut Vec<u32>) {
        let cfg = self.cfg;
        let mut n_unlaminated: i64 = 0;
        // (its slots are the fused uops and the extra slots of twoSlotIndexedMem and microcodeDispatch)
        let mut group = IssueGroup { slots: self.rn.microcode_slots, ..Default::default() };
        let mut microcoded = false;
        // the entries of the IDQ that are issued in this cycle (without merge uops)
        let mut n_entries: i64 = 0;
        self.sched.dispatch_slots.clear();
        while let Some(&lam) = self.idq.front() {
            let first_unfused_uop = self.lams[lam as usize].first_uop;
            let prop = &self.prep.props[self.uops[first_unfused_uop as usize].prop as usize];
            let (flags, ii) = (prop.flags, prop.instr as usize);
            if flags & pf::FIRST_MERGE != 0 {
                if !renamer_uops.is_empty() {
                    break;
                }
                if self.rn.last_reg_merge_issued != first_unfused_uop {
                    self.issue_merge_uops(first_unfused_uop, ii, renamer_uops);
                    break;
                }
            }

            if flags & pf::FIRST_SERIALIZING != 0 && !self.rob_is_executed(self.regs.clock) {
                break;
            }
            // (behind the serializing check: the cycles of CPUID begin when it is taken)
            if self.prep.any_microcode_dispatch {
                let inst = self.uops[first_unfused_uop as usize].instr_instance;
                let (cycles, slots) = self.prep.info[ii].microcode_dispatch;
                if self.rn.microcode_inst != inst {
                    // the cycles of a microcoded instruction are its own
                    if self.rn.microcode_cycles > 0 || microcoded || (cycles > 0 && !renamer_uops.is_empty()) {
                        break;
                    }
                    if cycles > 0 {
                        self.rn.microcode_inst = inst;
                        self.rn.microcode_cycles = cycles;
                        self.rn.microcode_slots = slots;
                        group.slots = 0;
                    }
                }
                microcoded = cycles > 0;
            }
            let fused_uops = self.lams[lam as usize].fused_uops();
            let first_slot = group.slots as usize; // (its own extra slots come after it)
            if !self.add_to_group(&mut group, lam) {
                break;
            }
            if fused_uops.len() > 1 {
                if cfg.unlaminated_per_cycle != 0 && n_unlaminated >= cfg.unlaminated_per_cycle {
                    break;
                }
                n_unlaminated += 1;
            }
            if cfg.unlaminated_start_entries != 0 && fused_uops.len() > 1 && n_entries >= cfg.unlaminated_start_entries {
                break; // unlaminatedStartEntries
            }
            n_entries += 1;
            self.sched.dispatch_slots.extend((0..fused_uops.len()).map(|i| (first_slot + i) as u8));
            renamer_uops.extend(fused_uops);
            self.idq.pop_front();
        }
    }

    /// Issues the register-merge uops of an instruction, in a cycle of their own before it. `first_uop`: the first uop of the
    /// instruction `ii`
    fn issue_merge_uops(&mut self, first_uop: u32, ii: usize, renamer_uops: &mut Vec<u32>) {
        let (first_merge_prop, n_merge_props) = (self.prep.info[ii].first_merge_prop, self.prep.info[ii].n_merge_props);
        let inst = self.uops[first_uop as usize].instr_instance;
        for merge_prop in first_merge_prop..first_merge_prop + n_merge_props {
            let u = self.new_uop(merge_prop, inst);
            let merge_lam = idx(self.lams.len());
            let merge_uop = idx(self.fused.len());
            let holds = self.prep.fused_holds(&self.uops[u as usize..u as usize + 1]);
            self.fused.push(SFused { first_uop: u, n_uops: 1, laminated_uop: merge_lam, issued: UNSET, retired: UNSET, retire_idx: UNSET, holds });
            self.uops[u as usize].fused_uop = merge_uop;
            self.sched.dispatch_slots.push(renamer_uops.len() as u8);
            renamer_uops.push(merge_uop);
            self.lams.push(SLam {
                first_fused_uop: merge_uop,
                n_fused_uops: 1,
                first_uop: u,
                n_uops: 1,
                added_to_idq: UNSET,
                uop_source: None,
                counts: LamCounts::default(), // (it never waits in the IDQ)
            });
            self.reg_merge_uops.push((inst, merge_lam));
        }
        self.rn.last_reg_merge_issued = first_uop;
    }

    /// Marks the moves of the issue group that are eliminated, as long as move-elimination slots are free. Returns how many moves
    /// between general-purpose and between vector registers there are.
    #[inline]
    fn eliminate_moves(&mut self, renamer_uops: &[u32]) -> Result<(i64, i64), SimError> {
        let cfg = self.cfg;
        let mut n_gpr_move_elim: i64 = 0;
        let mut n_simd_move_elim: i64 = 0;
        if !self.prep.any_elim_candidate {
            return Ok((0, 0));
        }
        let blocked_slots = &cfg.move_elim_blocked_slots;
        for (slot, &fused) in renamer_uops.iter().enumerate() {
            if !blocked_slots.is_empty() && blocked_slots.contains(&(slot as i64)) {
                continue; // moveElimBlockedSlots
            }
            for u in self.fused[fused as usize].unfused_uops() {
                let prop = &self.prep.props[self.uops[u as usize].prop as usize];
                if !prop.has(pf::ELIM_CANDIDATE) {
                    continue;
                }
                let Some(canonical_inp_reg) = self.prep.info[prop.instr as usize].in_reg0 else {
                    // unreachable: mayBeEliminated requires one input register operand, which is kept for such instructions
                    return Err(crash("IndexError: list index out of range (inputRegOperands)"));
                };
                let key_info = &self.prep.keys.info[canonical_inp_reg as usize];
                let rn = &self.rn;
                let (slots, n_eliminated, in_cycle, in_use) = if key_info.is_gpr {
                    let used = (&rn.n_gpr_move_elim_in_cycle, &rn.multi_use_gpr_dict_use_in_cycle);
                    (&cfg.move_elimination_gpr_slots, &mut n_gpr_move_elim, used.0, used.1)
                } else if key_info.has_mm {
                    let used = (&rn.n_simd_move_elim_in_cycle, &rn.multi_use_simd_dict_use_in_cycle);
                    (&cfg.move_elimination_simd_slots, &mut n_simd_move_elim, used.0, used.1)
                } else {
                    continue;
                };
                let n_possible = match slots {
                    Slots::Unlimited(_) => 1,
                    Slots::Limited(slots) => {
                        // the slots of the last cycles are not free again yet: those taken since then, and those in use before
                        let (cycle, length) = (rn.renamer_active_cycle, cfg.move_elimination_pipeline_length);
                        let taken = (1..length).map(|i| in_cycle.get_or_0(cycle - i)).sum::<i64>();
                        slots - *n_eliminated - taken - in_use.get_or_0(cycle - length)
                    }
                };
                if n_possible > 0 {
                    *n_eliminated += 1;
                    self.uops[u as usize].eliminated = true;
                }
            }
        }
        Ok((n_gpr_move_elim, n_simd_move_elim))
    }

    /// The body of the second loop over the uops in `Renamer.cycle`: what the uop reads and writes gets its renamed operands, and a
    /// load finds its store. There are four kinds of uops: an eliminated move, a uop that is executed, XCHG without a uop, and other
    /// instructions that the renamer does by itself.
    fn rename_uop(&mut self, u: u32) -> Result<(), SimError> {
        let cfg = self.cfg;
        let prop_id = self.uops[u as usize].prop as usize;
        let ii = self.prep.props[prop_id].instr as usize;
        let prop_flags = self.prep.props[prop_id].flags;

        if cfg.folded_narrow_move_executes && self.uops[u as usize].eliminated {
            let info = &self.prep.info[ii];
            let narrow = info.has(inf::OUT_REG0_IS_32);
            if narrow && info.in_reg0.is_some_and(|k| self.rn.folded_width[k as usize].is_some()) {
                self.uops[u as usize].eliminated = false;
            }
        }
        if self.uops[u as usize].eliminated {
            self.rename_eliminated_move(ii)?;
        } else if prop_flags & pf::RENAMED != 0 {
            self.rename_memory_access(u, prop_id, ii)?;
            self.rename_inputs(u, prop_id)?;
            self.rename_outputs(u, prop_id, ii);
        } else if self.prep.info[ii].swaps_names {
            self.swap_names(ii);
        } else {
            self.rename_without_execution(u, ii);
        }

        if prop_flags & pf::ENDS_INSTR != 0 {
            self.finish_renaming_instr(u, ii, prop_flags)?;
        }
        Ok(())
    }

    /// The current instruction writes the register or flag `key`: its new name is `renamed_op`
    #[inline(always)]
    fn set_name(&mut self, key: Key, renamed_op: u32) {
        dict_set(&mut self.rn.cur_instr_rnd_rename_dict, key, RenameDictEntry { renamed_op, renamed_by_elim_32bit_move: false });
    }

    /// An eliminated move: the output register gets the name of the input register, and both are noted as aliases of it
    fn rename_eliminated_move(&mut self, ii: usize) -> Result<(), SimError> {
        let info = &self.prep.info[ii];
        let is_32bit_move = info.has(inf::OUT_REG0_IS_32);
        // unreachable: mayBeEliminated requires one input register operand, which is kept for such instructions
        let canonical_inp_reg = info.in_reg0.ok_or_else(|| crash("IndexError: list index out of range (inputRegOperands)"))?;
        if info.out_regs.1 == 0 {
            // unreachable: mayBeEliminated requires one output register operand
            return Err(crash("IndexError: list index out of range (outputRegOperands)"));
        }
        let canonical_out_reg = self.prep.out_reg_list[info.out_regs.0 as usize].0;
        let is_gpr = self.prep.keys.info[canonical_inp_reg as usize].is_gpr;

        let entry = self.rename_dict_setdefault(canonical_inp_reg);
        dict_set(
            &mut self.rn.cur_instr_rnd_rename_dict,
            canonical_out_reg,
            RenameDictEntry { renamed_op: entry.renamed_op, renamed_by_elim_32bit_move: is_32bit_move },
        );
        if let Some(w) = self.rn.folded_width[canonical_inp_reg as usize] {
            dict_set(&mut self.rn.cur_instr_folded_width, canonical_out_reg, w);
        }
        let cur_multi_use_dict = if is_gpr { &mut self.rn.multi_use_gpr_dict } else { &mut self.rn.multi_use_simd_dict };
        let pos = match cur_multi_use_dict.iter().position(|e| e.0 == entry.renamed_op) {
            Some(p) => p,
            None => {
                cur_multi_use_dict.push((entry.renamed_op, SmallKeys::default()));
                cur_multi_use_dict.len() - 1
            }
        };
        for k in [canonical_inp_reg, canonical_out_reg] {
            if !cur_multi_use_dict[pos].1.as_slice().contains(&k) {
                cur_multi_use_dict[pos].1.push(k);
            }
        }
        self.set_abstract_value_for_cur_instr(canonical_out_reg, ii);
        Ok(())
    }

    /// The memory side of a uop that is executed: a store address opens an entry of the store buffer, the uops of the store join it,
    /// and a load finds the stores that it reads from. Nothing for the other uops.
    #[inline(always)]
    fn rename_memory_access(&mut self, u: u32, prop_id: usize, ii: usize) -> Result<(), SimError> {
        let prop = &self.prep.props[prop_id];
        let (is_store_addr, is_store_data, is_load) = (prop.has(pf::STORE_ADDR), prop.has(pf::STORE_DATA), prop.has(pf::LOAD));
        if !(is_store_addr || is_store_data || is_load) {
            return Ok(());
        }
        let mem_addr_id = prop.mem_addr;
        let mem_addr = self.prep.mem_addr(mem_addr_id).copied();
        if is_store_addr {
            self.enter_store(prop_id, ii, mem_addr_id, mem_addr);
        }
        if is_store_addr || is_store_data {
            let sbe = self.rn.cur_store_buffer_entry;
            if sbe == NONE {
                // unreachable: the store-address uop of an instruction precedes its store-data uops and is never eliminated
                // (eliminable moves have one non-memory uop in the tables)
                return Err(crash("AttributeError: 'NoneType' object has no attribute 'uops'"));
            }
            self.uops[u as usize].store_buffer_entry = sbe;
            self.rn.sbes[sbe as usize].uops.push(u);
        }
        // a load uop without an address (the port data of an instruction without a memory input operand has a load port, e.g.
        // PCMPESTRI with register operands on SNB/IVB, OUT, INS) reads no store and gets no fast pointer chasing (fork fix; upstream:
        // AttributeError)
        if let (true, Some(mem_addr)) = (is_load, mem_addr) {
            self.rename_load(u, prop_id, ii, mem_addr_id, &mem_addr);
        }
        Ok(())
    }

    /// Makes the store-buffer entry of a store, which becomes the current one
    #[inline]
    fn enter_store(&mut self, prop_id: usize, ii: usize, mem_addr_id: u32, mem_addr: Option<MemAddrInfo>) {
        let cfg = self.cfg;
        let tracked = self.prep.props[prop_id].has(pf::TRACKED);
        let width = self.prep.info[ii].mem_width;
        let key = self.get_store_buffer_key(mem_addr_id, mem_addr.as_ref());
        let sbe_id = idx(self.rn.sbes.len());
        let mut sbe = StoreBufferEntry {
            abstract_address: key,
            uops: SmallU32List::default(),
            address_ready_cycle: None,
            data_ready_cycle: None,
            written: UNSET,
            waiting_loads: 0,
            replaced: NONE,
            buffer_entry: NONE,
            width,
            renamable: true,
            folded: false,
            vector: self.prep.info[ii].has(inf::VEC_OP),
            seq: 0,
        };
        self.rn.cur_store_buffer_entry = sbe_id;
        self.rn.addrs.sbe[key as usize] = sbe_id;
        let search_behind = cfg.store_forward_partial_delay.is_some() || cfg.store_forward_hidden_stores || cfg.store_write_buffer.is_some();
        if let (true, Some(m)) = (search_behind, &mem_addr) {
            self.for_stores_from(prop_id, mem_addr_id, m, 0, 1, |e, _| sbe.replaced = e);
            if cfg.store_write_buffer.is_some() {
                // (this store wrote all bytes of the narrower ones)
                while sbe.replaced != NONE && self.store_bytes(sbe.replaced) <= width.unwrap_or(0) / 8 {
                    sbe.replaced = self.rn.sbes[sbe.replaced as usize].replaced;
                }
            }
        }
        if tracked {
            self.track_store(prop_id, sbe_id);
        }
        if cfg.store_forward_overlap || tracked {
            // (an address: `key is not None`)
            if let Some(k) = self.rn.addrs.values[key as usize] {
                self.rn.store_seq += 1;
                sbe.seq = self.rn.store_seq;
                if cfg.store_forward_overlap {
                    self.rn.stores_by_base.insert(&k, sbe_id);
                }
            }
        }
        self.record_stored_value(key, ii);
        self.set_memory_renaming_rules(&mut sbe, ii);
        self.rn.sbes.push(sbe);
    }

    /// `recordStore` (`loadValueNumbering`): remembers which value is at the address `key`, if a move stored a register there
    #[inline(always)]
    fn record_stored_value(&mut self, key: u32, ii: usize) {
        if !self.rn.abs_val_gen.load_value_numbering {
            return;
        }
        let info = &self.prep.info[ii];
        self.rn.addrs.mem_value[key as usize] = match (info.mov_store_width, info.in_reg0) {
            (Some(width), Some(in_reg0)) => Some((width, self.rn.abs_val_gen.get_abstract_value_for_reg(in_reg0))),
            _ => None,
        };
    }

    /// Whether a later load can take the value of this store by renaming (`renamable`, `folded`): the conditions on the store
    #[inline(always)]
    fn set_memory_renaming_rules(&self, sbe: &mut StoreBufferEntry, ii: usize) {
        let cfg = self.cfg;
        let info = &self.prep.info[ii];
        if let Some(widths) = cfg.mem_renaming_widths.as_ref().filter(|w| !w.is_empty()) {
            if !info.renamable_store_width.is_some_and(|w| widths.iter().any(|&x| x as i64 == w)) {
                sbe.renamable = false;
            }
        }
        if cfg.mem_renaming_not_from_vector && sbe.vector {
            sbe.renamable = false;
        }
        if cfg.mem_renaming_folded_only_mov {
            // (in_reg0: the register that a MOV or PUSH stores)
            sbe.folded = info.stores_plain && info.in_reg0.is_some_and(|k| self.rn.folded_width[k as usize].is_some());
        }
        if cfg.mem_renaming_folded_check {
            if let Some(width) = sbe.width.filter(|&w| w != 0) {
                let (s, n) = info.in_regs;
                if self.prep.in_reg_list[s as usize..(s + n) as usize].iter().any(|&k| self.rn.folded_width[k as usize].unwrap_or(0) > width) {
                    sbe.renamable = false;
                }
            }
        }
    }

    /// A load uop: finds the store that its bytes come from, and whether and how that store forwards them
    #[inline]
    fn rename_load(&mut self, u: u32, prop_id: usize, ii: usize, mem_addr_id: u32, mem_addr: &MemAddrInfo) {
        let cfg = self.cfg;
        let prop_flags = self.prep.props[prop_id].flags;
        let load_width = self.prep.info[ii].mem_width;
        self.uops[u as usize].lat_reduced_due_to_fast_ptr_chasing = self.is_fast_pointer_chase(mem_addr);

        // sbe: the store at the address of the load, or whose bytes begin `overlap_offset` bytes before it;
        // inner: the youngest store that has some byte of the load, but not the first one
        let (mut sbe, mut overlap_offset, renaming_allowed) = if prop_flags & pf::TRACKED == 0 {
            let (sbe, offset) = self.find_store_by_operands(mem_addr_id, mem_addr);
            (sbe, offset, true)
        } else {
            self.find_store(prop_id, mem_addr_id, mem_addr)
        };
        let mut inner = if cfg.store_forward_fail_commit.is_some() || cfg.store_write_buffer.is_some() {
            self.find_store_inside(prop_id, mem_addr_id, mem_addr, load_width)
        } else {
            NONE
        };
        if cfg.store_forward_hidden_stores && cfg.store_forward_fail_commit.is_some() || cfg.store_write_buffer.is_some() {
            let bytes = load_width.unwrap_or(0) / 8;
            (sbe, overlap_offset, inner) = self.find_hidden_store(prop_id, mem_addr_id, mem_addr, bytes, (sbe, overlap_offset, inner));
        }

        let uop = &mut self.uops[u as usize];
        uop.store_buffer_entry = sbe;
        if inner != NONE && (sbe == NONE || inner > sbe) {
            // the youngest store does not have the first byte of the load
            uop.store_buffer_entry = inner;
            uop.forward_fails = true;
            uop.mem_renaming_blocked = true;
        } else if sbe != NONE {
            self.set_forwarding(u, prop_id, ii, sbe, overlap_offset, renaming_allowed);
            if self.uops[u as usize].partial_forward {
                let older = self.find_older_store(prop_id, mem_addr_id, mem_addr, load_width.unwrap_or(0) / 8, sbe);
                self.uops[u as usize].older_store = older;
            }
        }
        if prop_flags & (pf::EARLY_FORWARD | pf::EARLY_FROM_GPR) != 0 && sbe != NONE && !self.uops[u as usize].forward_fails {
            // storeForwardEarly
            let appended = prop_flags & pf::TRACKED != 0 && self.rn.canonical.as_ref().is_some_and(|c| c.appended);
            let early = prop_flags & pf::EARLY_FORWARD != 0 || !self.rn.sbes[sbe as usize].vector;
            self.uops[u as usize].early_forward = early && !appended;
        }
        if self.uops[u as usize].forward_fails && cfg.store_write_buffer.is_some() {
            let stores = self.find_fail_stores(prop_id, mem_addr_id, mem_addr, load_width.unwrap_or(0) / 8);
            self.uops[u as usize].older_store = stores;
        }
    }

    /// `latReducedDueToFastPtrChasing`: the address of the load is a small displacement from a register that another load has just
    /// written
    #[inline]
    fn is_fast_pointer_chase(&self, mem_addr: &MemAddrInfo) -> bool {
        // the instruction that wrote a register last
        let writer = |entry: Option<RenameDictEntry>| -> Option<usize> {
            let uop = self.ren_ops[entry?.renamed_op as usize].uop;
            (uop != NONE).then(|| self.prep.props[self.uops[uop as usize].prop as usize].instr as usize)
        };
        let name = |key: Option<Key>| key.and_then(|k| self.rn.rename_dict[k as usize]);
        let base = name(mem_addr.base);
        self.cfg.fast_pointer_chasing
            && (0..2048).contains(&mem_addr.disp.unwrap_or(0))
            && !base.is_some_and(|e| e.renamed_by_elim_32bit_move)
            && writer(base).is_some_and(|i| self.prep.info[i].has(inf::FAST_PTR_CHASING_SOURCE))
            && (mem_addr.index.is_none() || writer(name(mem_addr.index)).is_some_and(|i| self.prep.info[i].has(inf::NO_UOPS)))
    }

    /// How the store `sbe`, which has the first byte of the load `u`, forwards to it: not at all if it does not have all bytes
    /// (`forward_fails`, or a part of them, `partial_forward`), by memory renaming (`renamed_from`), or normally.
    /// `overlap_offset`: the bytes from the address of the store to that of the load
    #[inline]
    fn set_forwarding(&mut self, u: u32, prop_id: usize, ii: usize, sbe: u32, overlap_offset: i64, renaming_allowed: bool) {
        let cfg = self.cfg;
        let prop_flags = self.prep.props[prop_id].flags;
        let sb = &self.rn.sbes[sbe as usize];
        let uop = &mut self.uops[u as usize];
        let load_width = self.prep.info[ii].mem_width.unwrap_or(0);
        let store_width = sb.width.unwrap_or(0);
        if store_width != 0 && load_width > store_width - 8 * overlap_offset {
            uop.forward_fails = true;
            // storeForwardPartialDelay
            let min_width = if prop_flags & pf::PARTIAL_GPR != 0 { 8 } else { 32 };
            uop.partial_forward = cfg.store_forward_partial_delay.is_some()
                && cfg.store_forward_fail_commit.is_some()
                && prop_flags & (pf::PARTIAL_GPR | pf::PARTIAL_XMM) != 0
                && overlap_offset == 0
                && store_width >= min_width;
        } else if cfg.store_forward_wide_cross
            && cfg.store_forward_fail_commit.is_some()
            && store_width > 64
            && load_width != 0
        {
            // storeForwardWideCross
            let block = (load_width / 8).max(8);
            if overlap_offset / block != (overlap_offset + load_width / 8 - 1) / block {
                uop.forward_fails = true;
            }
        }
        if cfg.mem_renaming_widths.as_ref().is_some_and(|w| !w.is_empty()) {
            uop.mem_renaming_blocked = !sb.renamable || load_width > store_width || overlap_offset > 0;
        }
        uop.mem_renaming_blocked |= !renaming_allowed || sb.folded && !(load_width == 64 && self.prep.info[ii].is_plain_mov);
        if prop_flags & pf::MEM_RENAMING != 0 && !uop.mem_renaming_blocked {
            self.uops[u as usize].renamed_from = self.stored_operand(sbe);
        }
    }

    /// Looks up the names of what the uop reads, and appends them to `ren_lists`
    #[inline(always)]
    fn rename_inputs(&mut self, u: u32, prop_id: usize) -> Result<(), SimError> {
        let ren_in_start = idx(self.ren_lists.len());
        let (in_start, n_in) = self.prep.props[prop_id].in_keys;
        // foldedInputs: a register whose value was computed by the renamer, read by an instruction that gets it later
        let late_register = self.prep.props[prop_id].fold_delay;
        let folds = late_register || self.cfg.folded_flag_delay != 0;
        let mut folded_in = 0u32;
        for i in in_start..in_start + n_in {
            let k = &self.prep.in_key_list[i as usize];
            let (op, is_pseudo, key) = (k.op, k.is_pseudo, k.key);
            let ren_op = if is_pseudo {
                let ren_op = self.rn.pseudo_ops[op as usize];
                if ren_op == NONE {
                    // unreachable: a pseudo operand is written by an earlier uop of the same instruction; only move
                    // elimination skips a write, and eliminable moves have a single uop (tables)
                    return Err(crash("KeyError: curInstrPseudoOpDict"));
                }
                debug_assert_eq!(
                    self.uops[self.ren_ops[ren_op as usize].uop as usize].instr_instance, self.uops[u as usize].instr_instance,
                    "a pseudo operand of another instance"
                );
                ren_op
            } else {
                // (width 0: the flags of such an instruction, see foldedFlagDelay)
                if folds && self.rn.folded_width[key as usize].is_some_and(|w| w == 0 || late_register) && i - in_start < 32 {
                    folded_in |= 1 << (i - in_start);
                }
                self.rename_dict_setdefault(key).renamed_op
            };
            self.ren_lists.push(ren_op);
        }
        let n_in = (idx(self.ren_lists.len()) - ren_in_start) as u16; // (at most 65535 operands: checked in Prep::new)
        let uop = &mut self.uops[u as usize];
        uop.folded_in = folded_in;
        uop.ren = ren_in_start;
        uop.n_in = n_in;
        Ok(())
    }

    /// Gives what the uop writes new names, and appends them to `ren_lists`, behind its inputs
    #[inline(always)]
    fn rename_outputs(&mut self, u: u32, prop_id: usize, ii: usize) {
        let ren_out_start = idx(self.ren_lists.len());
        let (out_start, n_out) = self.prep.props[prop_id].out_keys;
        for i in out_start..out_start + n_out {
            let k = &self.prep.out_key_list[i as usize];
            let (op, is_pseudo, key, is_reg, lat) = (k.op, k.is_pseudo, k.key, k.is_reg, k.lat);
            let ren_op = self.new_renamed_operand(u, READY_UNSET, lat);
            self.ren_lists.push(ren_op);
            if is_pseudo {
                self.rn.pseudo_ops[op as usize] = ren_op;
            } else {
                if self.prep.info[ii].old_dest_counts && self.prep.keys.info[key as usize].has_mm {
                    self.uops[u as usize].old_dest = self.rn.rename_dict[key as usize].map_or(NONE, |e| e.renamed_op);
                }
                self.set_name(key, ren_op);
                if is_reg {
                    self.set_abstract_value_for_cur_instr(key, ii);
                }
            }
        }
        self.uops[u as usize].n_out = (idx(self.ren_lists.len()) - ren_out_start) as u16;
    }

    /// An instruction that the renamer does by itself: a zeroing idiom (`xor eax, eax`), whose outputs are ready at once, or a small
    /// constant that is added to a register (`add rax, 1` on Golden Cove), whose result is ready as soon as the input is
    fn rename_without_execution(&mut self, u: u32, ii: usize) {
        let info = &self.prep.info[ii];
        let (out_start, n_out) = info.out_regs;
        let folded_input_reg = info.folded_input_reg;
        let flags = info.renamer_flags.into_iter().filter(|&k| k != KEY_NONE);
        for i in out_start..out_start + n_out {
            let (out_key, out_size) = self.prep.out_reg_list[i as usize];
            if let Some(folded_input_reg) = folded_input_reg {
                let entry = self.rename_dict_setdefault(folded_input_reg);
                self.set_name(out_key, entry.renamed_op);
                dict_set(&mut self.rn.cur_instr_folded_width, out_key, out_size);
                for key in flags.clone() {
                    // foldedFlagDelay
                    self.set_name(key, entry.renamed_op);
                    dict_set(&mut self.rn.cur_instr_folded_width, key, 0);
                }
                // the register has a new value (e.g., add r9, 1 changes the address of [rax+r9*4])
                self.set_abstract_value_for_cur_instr(out_key, ii);
            } else {
                let r = self.new_renamed_operand(u, -1, 1);
                self.set_name(out_key, r);
            }
        }
        if folded_input_reg.is_none() {
            for key in flags {
                // idiomWritesFlags
                let r = self.new_renamed_operand(u, -1, 1);
                self.set_name(key, r);
            }
        }
    }

    /// Behind the last uop of an instruction: the names that it wrote become visible to the next one
    #[inline(always)]
    fn finish_renaming_instr(&mut self, u: u32, ii: usize, prop_flags: u32) -> Result<(), SimError> {
        // (nothing to discard if both dicts are empty)
        if !self.rn.multi_use_gpr_dict.is_empty() || !self.rn.multi_use_simd_dict.is_empty() {
            self.discard_overwritten_aliases(self.uops[u as usize].eliminated)?;
        }

        // foldedWidth and renameDict.update(curInstrRndRenameDict) (independent for each key: one loop)
        let rn = &mut self.rn;
        for &(key, entry) in &rn.cur_instr_rnd_rename_dict {
            rn.folded_width[key as usize] = rn.cur_instr_folded_width.iter().find(|e| e.0 == key).map(|e| e.1);
            rn.rename_dict[key as usize] = Some(entry);
        }
        rn.cur_instr_folded_width.clear();
        rn.abs_val_gen.finish_cur_instr();
        if prop_flags & pf::CANONICAL_EFFECT != 0 {
            if let Some(canonical) = &mut rn.canonical {
                canonical.addresses.finish_instr(ii);
            }
        }
        rn.cur_instr_rnd_rename_dict.clear();
        Ok(())
    }

    /// The registers that the current instruction overwrites are no longer aliases of what they named (`multiUseGPRDict`,
    /// `multiUseSIMDDict`). `eliminated`: the instruction is an eliminated move
    fn discard_overwritten_aliases(&mut self, eliminated: bool) -> Result<(), SimError> {
        let rn = &mut self.rn;
        for &(key, cur_entry) in &rn.cur_instr_rnd_rename_dict {
            let Some(prev) = rn.rename_dict[key as usize] else { continue };
            let prev_ren_op = prev.renamed_op;
            if eliminated && prev_ren_op == cur_entry.renamed_op {
                continue;
            }
            let key_info = &self.prep.keys.info[key as usize];
            let gpr_aliases = if key_info.is_gpr { rn.multi_use_gpr_dict.iter_mut().find(|e| e.0 == prev_ren_op) } else { None };
            if let Some(e) = gpr_aliases {
                // discard: a register whose value was computed by the renamer shares the renamed operand of its input
                // without being an alias created by move elimination
                e.1.retain(|&k| k != key);
            } else if key != KEY_NONE && key_info.has_mm {
                if let Some(e) = rn.multi_use_simd_dict.iter_mut().find(|e| e.0 == prev_ren_op && !e.1.is_empty()) {
                    // unreachable error: every SIMD register renamed to an operand in multiUseSIMDDict is in its set (eliminated moves
                    // add both registers; the tables have no eliminable GPR<->SIMD move)
                    let p = e.1.as_slice().iter().position(|&k| k == key).ok_or_else(|| crash("KeyError: multiUseSIMDDict"))?;
                    e.1.remove(p);
                }
            }
        }
        Ok(())
    }

    /// XCHG without a uop: the two registers change places; a value is ready when it was before
    #[inline(never)]
    fn swap_names(&mut self, ii: usize) {
        let out_start = self.prep.info[ii].out_regs.0;
        let [a, b] = [0, 1].map(|i| self.prep.out_reg_list[out_start as usize + i].0);
        for (to, from) in [(a, b), (b, a)] {
            let entry = self.rename_dict_setdefault(from);
            let entry = RenameDictEntry { renamed_op: entry.renamed_op, renamed_by_elim_32bit_move: false };
            dict_set(&mut self.rn.cur_instr_rnd_rename_dict, to, entry);
            if let Some(w) = self.rn.folded_width[from as usize] {
                dict_set(&mut self.rn.cur_instr_folded_width, to, w);
            }
            let v = self.rn.abs_val_gen.get_abstract_value_for_reg(from);
            dict_set(&mut self.rn.abs_val_gen.cur_instr_rnd_abstract_value_dict, to, v);
        }
        // (the registers that share a renamed operand after eliminated moves)
        for e in &mut self.rn.multi_use_gpr_dict {
            let has = |k: Key| e.1.as_slice().contains(&k);
            let (old, new) = match (has(a), has(b)) {
                (true, false) => (a, b),
                (false, true) => (b, a),
                _ => continue,
            };
            e.1.retain(|&k| k != old);
            e.1.push(new);
        }
    }
}
