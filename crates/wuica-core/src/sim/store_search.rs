//! What the renamer knows about the stores beyond the operand-by-operand comparison: the most recent store to each canonical address
//! (`canonicalStores`, `findCanonicalStore`), and what the conditions of memory renaming ask about a store (`latestStores`,
//! `mayBeMemRenamed`).

use super::prep::{pf, Prep, NONE};
use super::{InitPolicy, SUop};
use crate::canonical::{CanonicalAddresses, Cursors, LineMap, MemOperand};
use crate::config::UArchConfig;
use crate::mem_rename::RenameConditions;
use crate::model::InstrList;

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
        Some(CanonicalStores { addresses, stores: LineMap::default(), max_bytes: max_bytes as u64, operands, cursors })
    }

    /// a store-address uop (with an address) that writes to the store buffer entry `sbe`
    pub fn record(&mut self, prop: usize, instr: usize, sbe: u32) {
        let operand = self.operands[prop] as usize;
        let address = self.addresses.address(operand);
        self.stores.insert(address, sbe, &mut self.cursors[operand]);
        self.addresses.record_store(address, instr);
    }

    /// `findCanonicalStore`: the most recent store to the address of a load uop, or (`storeForwardOverlap`) to one of the 63 bytes before
    /// it if the store reaches the load's first byte. Returns the store buffer entry (or NONE) and the distance of the load from its
    /// first byte. `width`: the width in bits of the store of an entry
    pub fn find(&mut self, prop: usize, width: impl Fn(u32) -> i64) -> (u32, i64) {
        let operand = self.operands[prop] as usize;
        let mut address = self.addresses.address(operand);
        let mut found = (NONE, 0);
        let last = self.max_bytes - 1;
        address.offset = address.offset.wrapping_sub(last);
        self.stores.for_range(address, self.max_bytes, &mut self.cursors[operand], |from_start, &mut sbe| {
            let distance = (last - from_start) as i64;
            if (found.0 == NONE || sbe > found.0) && (distance == 0 || distance < width(sbe) / 8) {
                found = (sbe, distance);
            }
        });
        found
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
