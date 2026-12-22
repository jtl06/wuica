//! `CanonicalAddresses` (`canonicalAddresses`): addresses as sums, so that two memory operands with the same address are recognized
//! however they write it (`[rdi+8]` after `add rdi, 8` and `[rdi+16]` before it).
//!
//! The value of a register is a linear form: a set of terms (symbol, coefficient) and an offset. A symbol stands for an unknown
//! value, e.g. that of a register before the loop or a loaded one. Two addresses are the same if their forms are equal; if only the
//! offsets differ, the distance is known; otherwise they are treated as different. Which instructions are followed, and how, is
//! described at [`rules::Rule`]; every other one gives its destination a new symbol.
//!
//! Differences to the reference that do not change a result:
//! - The effect of each instruction is worked out once, not each time it is executed ([`rules`]).
//! - A register only gets the values that can reach an address ([`live_values`]): most instructions of most blocks have no effect.
//! - Terms are compared by number ([`terms`]), offsets by two residues ([`offset`]).
//! - The end address of an instruction is counted from the start of the block, not from its alignment offset: only differences
//!   between code addresses are ever visible (except to [`crate::store_commit`], which gives the start: [`CanonicalAddresses::with_start`]).
//!
//! Nothing here depends on the order of a hash map or on the numbers of the symbols: they are only compared for equality.

mod lines;
mod offset;
mod rules;
mod terms;

pub(crate) use lines::{Cursors, LineMap};
pub(crate) use terms::Terms;

use crate::decoded::MemAddr;
use crate::fasthash::{LookupMap, LookupSet};
use crate::model::{Instr, InstrList};
use crate::sim::InitPolicy;
use offset::Offset;
use rules::{bit, Origin, OtherRegisters, Rule, Slot, Sum, NO_SLOT, RBP, RSP};
use terms::{Symbol, TermTable};

/// The address of a memory operand: equal addresses have equal terms and offsets (modulo 2^64).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Address {
    pub terms: Terms,
    pub offset: u64,
}

/// The value of a register.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Value {
    terms: Terms,
    offset: Offset,
}

impl Value {
    fn symbol(s: Symbol) -> Value {
        Value { terms: s.terms(), offset: Offset::ZERO }
    }
}

/// A [`Sum`] with the registers as slots, and its last result: the terms only change when those of a register do, which is rare
/// (adding a constant changes the offset).
struct Form {
    offset: Offset,
    origin: Terms,
    /// terms of the base, terms of the index, terms of the result
    last: (Terms, Terms, Terms),
    base: Slot,
    index: Slot,
    factor: i8,
    truncate: bool,
}

/// index into `CanonicalAddresses::forms`
type FormId = u32;

/// A memory operand whose addresses are asked for with [`CanonicalAddresses::address`].
#[derive(Clone, Copy)]
pub(crate) struct MemOperand<'a> {
    /// the instruction (index into `InstrList::instrs`)
    pub instr: usize,
    pub mem_addr: &'a MemAddr,
    pub is_store: bool,
}

/// What an instruction writes to its only output register: a [`Rule`] whose sums are [`Form`]s.
#[derive(Clone, Copy)]
enum Compute {
    Fresh { is_32_bit: bool },
    Sum(FormId),
    SignExtend(Slot),
    Extend { reg: Slot, operation: u32, is_32_bit: bool },
    InsertBytes { reg: Slot, low: Option<u8>, high: Option<u8> },
    /// `access`: index into `CanonicalAddresses::load_cursors`
    Load { address: FormId, width: u8, access: u32 },
}

#[derive(Clone, Copy)]
enum RspChange {
    None,
    Add(i64),
    Fresh,
}

/// What `finishInstr` does for an instruction.
#[derive(Clone, Copy)]
enum Effect {
    None,
    /// the only output register gets this value (and nothing else happens)
    Set(Slot, Compute),
    /// index into `CanonicalAddresses::other_effects`
    Other(u32),
}

struct OtherEffect {
    rsp: RspChange,
    /// the value of the only output register; `None`: each output gets a new symbol
    compute: Option<Compute>,
    /// the output registers whose values are needed
    outputs: Vec<Slot>,
    /// a load whose value is not needed: it still replaces a value of another width in memory (address, width, access)
    replaces: Option<(FormId, u8, u32)>,
}

/// What `recordStore` does for an instruction: the width in bytes, and the width in bits and the register of a stored value that a
/// load can need (`MOV_STORE`).
#[derive(Clone, Copy)]
struct StoreEffect {
    bytes: u64,
    value: Option<(u8, Slot)>,
}

/// What the registers of an instruction are read and written for.
struct Uses {
    /// the registers in the addresses of its loads and stores
    addresses: u64,
    /// its outputs, except for the implicit change of RSP
    outputs: u64,
    sets_rsp: bool,
    /// (`loadValueNumbering`) the width, the register and the address of a MOV store
    stored: Option<(u8, Slot, Sum)>,
    /// (`loadValueNumbering`) the width of the value that it loads
    loaded: Option<u8>,
    /// the value of its output register, worked out when it is first needed (`Some(None)`: not one output register)
    rule: Option<Option<Rule>>,
}

/// The loads whose values are needed (`loadValueNumbering`), and so the stored values that are.
///
/// A load gets the value of a store of the same width to the same address. Most addresses are only known in the simulation, but two
/// addresses with the same base register and different displacements are different if no instruction writes to that register (e.g. the
/// stack slots of a function's body): such an address is `fixed`.
struct NeededLoads {
    /// the registers that an instruction writes to
    written: u64,
    /// whether registers have different values at the start (`initPolicy`), so that addresses with different base registers differ too
    bases_differ: bool,
    /// the widths of the loads (bit 5: 32, bit 6: 64), and of those whose address is not fixed
    widths: u8,
    anywhere: u8,
    /// the others: (width, address)
    fixed: LookupSet<(u8, Slot, u64)>,
}

impl NeededLoads {
    /// the base register and the displacement of a fixed address
    fn fixed_address(&self, address: &Sum) -> Option<(Slot, u64)> {
        let fixed = address.origin == Origin::None && address.index == NO_SLOT && !address.truncate && bit(address.base) & self.written == 0;
        fixed.then(|| (if self.bases_differ { address.base } else { NO_SLOT }, address.offset.mod_2_64()))
    }

    fn insert(&mut self, address: &Sum, width: u8) {
        self.widths |= width;
        match self.fixed_address(address) {
            Some((base, disp)) => {
                self.fixed.insert((width, base, disp));
            }
            None => self.anywhere |= width,
        }
    }

    /// whether one of the loads can get a value that is stored to `address`
    fn can_read(&self, address: &Sum, width: u8) -> bool {
        width & self.anywhere != 0
            || width & self.widths != 0 && self.fixed_address(address).is_none_or(|(base, disp)| self.fixed.contains(&(width, base, disp)))
    }

    fn len(&self) -> (u8, u8, usize) {
        (self.widths, self.anywhere, self.fixed.len())
    }
}

/// The values that can reach an address: for each instruction the registers whose values are needed after it; the needed loads are
/// added to `loads`. `rule`: the rule of an instruction.
///
/// The instructions are executed again and again in the same order, so this is a backward pass that is repeated until nothing changes.
fn live_values(uses: &mut [Uses], loads: &mut NeededLoads, mut rule: impl FnMut(usize) -> Option<Rule>) -> Vec<u64> {
    let mut after = vec![0u64; uses.len()];
    let mut live = 0u64;
    loop {
        let before = (live, loads.len());
        for (i, u) in uses.iter_mut().enumerate().rev() {
            after[i] = live;
            let needed = live & u.outputs != 0;
            live &= !u.outputs;
            if u.sets_rsp {
                live &= !bit(RSP);
            }
            if needed {
                if let Some(rule) = u.rule.get_or_insert_with(|| rule(i)) {
                    live |= rule.inputs();
                    if let Rule::Load { address, width } = rule {
                        loads.insert(address, *width);
                    }
                }
            }
            live |= u.addresses;
            if let Some((width, reg, address)) = &u.stored {
                if loads.can_read(address, *width) {
                    live |= bit(*reg);
                }
            }
        }
        if (live, loads.len()) == before {
            return after;
        }
    }
}

/// The operations of `derivedSymbols` whose keys have a set of terms (and an offset); those of [`rules::Rule::Extend`] and
/// [`insert_bytes_operation`] are larger.
const ZEXT32: u32 = 0;
const SEXT32: u32 = 1;

/// ('bytes', ..., low, high) as a number
fn insert_bytes_operation(low: Option<u8>, high: Option<u8>) -> u32 {
    let byte = |b: Option<u8>| b.map_or(256, |b| b as u32);
    1 << 31 | byte(low) << 9 | byte(high)
}

/// a value in memory: (width in bits, value); width 0: overwritten
type MemValue = (u8, Value);

pub(crate) struct CanonicalAddresses {
    terms: TermTable,
    /// `derivedSymbols`: (operation, operand) -> symbol, so that the same operation on the same value gives the same symbol
    derived: LookupMap<(u32, Terms, Offset), Symbol>,
    /// `partialWrites`: symbol -> (value below the write, bytes 0 and 1 where known)
    partial_writes: LookupMap<Symbol, (Value, Option<u8>, Option<u8>)>,
    /// slot -> value
    regs: Vec<Value>,
    /// `memValues` (`loadValueNumbering`), if a value that is loaded can reach an address
    mem_values: Option<LineMap<MemValue>>,
    /// the lines in `mem_values` of each load and (by instruction) of each store
    load_cursors: Vec<Cursors>,
    store_cursors: Vec<Cursors>,
    forms: Vec<Form>,
    /// by instruction
    effects: Vec<Effect>,
    other_effects: Vec<OtherEffect>,
    /// by instruction, if there are `mem_values`
    stores: Vec<StoreEffect>,
}

impl CanonicalAddresses {
    /// `operands`: the memory operands of the block that load or store. `None` if none of them loads or none stores: then no load
    /// reads from a store of the block, whatever the addresses are.
    pub fn new(list: &InstrList, operands: &[MemOperand], init_policy: InitPolicy, load_value_numbering: bool) -> Option<CanonicalAddresses> {
        if operands.iter().all(|o| o.is_store) || !operands.iter().any(|o| o.is_store) {
            return None;
        }
        Some(Self::with_start(list, operands, init_policy, load_value_numbering, 0))
    }

    /// The same for any operands (`CanonicalAddresses(...)` of the reference). `start`: the address of the block, for a caller to which
    /// not only the differences between addresses in the code matter.
    pub fn with_start(list: &InstrList, operands: &[MemOperand], init_policy: InitPolicy, load_value_numbering: bool, start: i64) -> CanonicalAddresses {
        let ends = rules::end_addresses(list, start);
        let instrs = &list.instrs;
        let mut others = OtherRegisters::default();
        let sums: Vec<Sum> = operands.iter().map(|o| rules::address(o.mem_addr, ends[o.instr], &instrs[o.instr], o.is_store, &mut others)).collect();
        let mut uses: Vec<Uses> = instrs
            .iter()
            .map(|instr| Uses {
                addresses: 0,
                outputs: 0,
                sets_rsp: instr.implicit_rsp_change != 0 && matches!(rules::mnemonic(&instr.instr_str), "ENTER" | "LEAVE"),
                stored: None,
                loaded: if load_value_numbering { rules::loaded_width(instr) } else { None },
                rule: None,
            })
            .collect();
        for (o, sum) in operands.iter().zip(&sums) {
            uses[o.instr].addresses |= sum.inputs();
            if o.is_store && load_value_numbering {
                uses[o.instr].stored = rules::stored_value(list, &instrs[o.instr], &mut others).map(|(width, reg)| (width, reg, *sum));
            }
        }
        let (live_after, loads) = loop {
            let n_slots = others.n_slots();
            for (instr, u) in instrs.iter().zip(&mut uses) {
                u.outputs = instr.output_reg_operands.iter().filter_map(|&op| others.find(rules::reg_of(list, op))).fold(0, |set, slot| set | bit(slot));
            }
            let mut loads = NeededLoads {
                written: uses.iter().zip(instrs).fold(0, |set, (u, instr)| set | u.outputs | if instr.implicit_rsp_change != 0 { bit(RSP) } else { 0 }),
                bases_differ: init_policy == InitPolicy::Diff,
                widths: 0,
                anywhere: 0,
                fixed: LookupSet::default(),
            };
            let live = live_values(&mut uses, &mut loads, |i| rules::output_rule(list, &instrs[i], ends[i], load_value_numbering, &mut others));
            // (otherwise a rule reads a register that is not general-purpose, e.g. MOV (R64, SEG): the instructions that write it)
            if others.n_slots() == n_slots {
                break (live, loads);
            }
        };
        let loaded_widths = loads.widths;
        // a load whose value is not needed, but which replaces a value of another width in memory
        for (i, u) in uses.iter_mut().enumerate() {
            if u.loaded.is_some_and(|width| loaded_widths & !width != 0) && u.rule.is_none() {
                u.rule = Some(rules::output_rule(list, &instrs[i], ends[i], load_value_numbering, &mut others));
            }
        }

        let mut terms = TermTable::new();
        let common = Value::symbol(terms.fresh(false));
        let regs = (0..others.n_slots())
            .map(|slot| match init_policy {
                InitPolicy::Diff => Value::symbol(terms.fresh(false)),
                InitPolicy::Stack if [RSP, RBP].contains(&(slot as Slot)) => Value::symbol(terms.fresh(false)),
                InitPolicy::Same | InitPolicy::Stack => common,
            })
            .collect();
        let origins = [terms.fresh(false).terms(), terms.fresh(false).terms()];
        let mut c = CanonicalAddresses {
            terms,
            derived: LookupMap::default(),
            partial_writes: LookupMap::default(),
            regs,
            mem_values: (loaded_widths != 0).then(LineMap::default),
            load_cursors: Vec::new(),
            store_cursors: Vec::new(),
            forms: Vec::with_capacity(sums.len()),
            effects: Vec::with_capacity(instrs.len()),
            other_effects: Vec::new(),
            stores: Vec::new(),
        };
        for sum in &sums {
            c.add_form(sum, origins);
        }
        for (i, instr) in instrs.iter().enumerate() {
            let effect = c.effect(instr, &uses[i], uses[i].rule.flatten().as_ref(), live_after[i], loaded_widths, origins);
            c.effects.push(effect);
        }
        if c.mem_values.is_some() {
            c.stores = (instrs.iter().zip(&uses))
                .map(|(instr, u)| StoreEffect {
                    bytes: if instr.output_mem_operands.is_empty() { 0 } else { rules::store_bytes(instr) },
                    value: u.stored.as_ref().filter(|(width, _, address)| loads.can_read(address, *width)).map(|&(width, reg, _)| (width, reg)),
                })
                .collect();
            c.store_cursors = vec![Cursors::NEW; instrs.len()];
        }
        c
    }

    fn effect(&mut self, instr: &Instr, uses: &Uses, rule: Option<&Rule>, live: u64, loaded_widths: u8, origins: [Terms; 2]) -> Effect {
        let needed = live & uses.outputs;
        let compute = rule.filter(|_| needed != 0).map(|rule| self.compile(rule, origins));
        let replaces = match rule {
            // (only a value of another width is replaced)
            Some(Rule::Load { address, width }) if needed == 0 && loaded_widths & !width != 0 => {
                Some((self.add_form(address, origins), *width, self.new_load()))
            }
            _ => None,
        };
        let rsp = if instr.implicit_rsp_change == 0 || live & !uses.outputs & bit(RSP) == 0 {
            RspChange::None
        } else if uses.sets_rsp {
            RspChange::Fresh
        } else {
            RspChange::Add(instr.implicit_rsp_change)
        };
        let outputs = || (0..64).filter(|&slot| needed & bit(slot) != 0);
        match (rsp, compute, replaces) {
            (RspChange::None, None, None) if needed == 0 => Effect::None,
            // (a rule has exactly one output)
            (RspChange::None, Some(compute), None) => Effect::Set(outputs().next().unwrap_or(NO_SLOT), compute),
            _ => {
                self.other_effects.push(OtherEffect { rsp, compute, outputs: outputs().collect(), replaces });
                Effect::Other(self.other_effects.len() as u32 - 1)
            }
        }
    }

    fn new_load(&mut self) -> u32 {
        self.load_cursors.push(Cursors::NEW);
        self.load_cursors.len() as u32 - 1
    }

    fn add_form(&mut self, sum: &Sum, origins: [Terms; 2]) -> FormId {
        let origin = match sum.origin {
            Origin::None => Terms::NONE,
            Origin::Code => origins[0],
            Origin::Relocation => origins[1],
            // ('relocation', endAddress): the end addresses differ, so each instruction has a symbol of its own
            Origin::RelocationOfInstr => self.terms.fresh(false).terms(),
        };
        let Sum { offset, base, index, factor, truncate, .. } = *sum;
        self.forms.push(Form { offset, origin, last: (Terms::UNKNOWN, Terms::UNKNOWN, Terms::NONE), base, index, factor, truncate });
        crate::sim::idx(self.forms.len()) - 1
    }

    fn compile(&mut self, rule: &Rule, origins: [Terms; 2]) -> Compute {
        match *rule {
            Rule::Fresh { is_32_bit } => Compute::Fresh { is_32_bit },
            Rule::Sum(sum) => Compute::Sum(self.add_form(&sum, origins)),
            Rule::SignExtend(reg) => Compute::SignExtend(reg),
            Rule::Extend { reg, operation, is_32_bit } => Compute::Extend { reg, operation, is_32_bit },
            Rule::InsertBytes { reg, low, high } => Compute::InsertBytes { reg, low, high },
            Rule::Load { address, width } => Compute::Load { address: self.add_form(&address, origins), width, access: self.new_load() },
        }
    }

    /// `getAddress`: the address of memory operand `operand` (index into the `operands` given to [`CanonicalAddresses::new`]), before
    /// the instruction changes its registers
    #[inline]
    pub fn address(&mut self, operand: usize) -> Address {
        self.address_of(operand as FormId)
    }

    /// `recordStore`: called for each store (in program order) with its address
    #[inline]
    pub fn record_store(&mut self, address: Address, instr: usize) {
        if self.mem_values.is_some() {
            self.record_value(address, instr);
        }
    }

    fn record_value(&mut self, address: Address, instr: usize) {
        let effect = self.stores[instr];
        let value = effect.value.map(|(width, reg)| {
            let value = self.regs[reg as usize];
            (width, if width == 64 { value } else { self.truncate(value) })
        });
        let mem_values = self.mem_values.as_mut().expect("checked by record_store");
        let cursors = &mut self.store_cursors[instr];
        // the values of all addresses whose (up to 8) bytes the store can overlap
        mem_values.for_range(Address { offset: address.offset.wrapping_sub(7), ..address }, 7 + effect.bytes, cursors, |_, v| v.0 = 0);
        if let Some(value) = value {
            mem_values.insert(address, value, cursors);
        }
    }

    /// whether [`Self::finish_instr`] does anything for the instruction
    pub fn has_effect(&self, instr: usize) -> bool {
        !matches!(self.effects[instr], Effect::None)
    }

    /// `finishInstr`: called for each instruction (in program order), after `address` and `record_store`; it can be left out for an
    /// instruction without an effect
    #[inline]
    pub fn finish_instr(&mut self, instr: usize) {
        match self.effects[instr] {
            Effect::None => (),
            Effect::Set(slot, compute) => {
                let v = self.compute(compute);
                self.regs[slot as usize] = v;
            }
            Effect::Other(i) => self.apply(i as usize),
        }
    }

    fn apply(&mut self, i: usize) {
        let OtherEffect { rsp, compute, replaces, ref outputs } = self.other_effects[i];
        let n_outputs = outputs.len();
        if let Some((address, width, access)) = replaces {
            let address = self.address_of(address);
            let mem_values = self.mem_values.as_mut().expect("kept if a value is loaded");
            mem_values.for_range(address, 1, &mut self.load_cursors[access as usize], |_, v| {
                if v.0 != width {
                    v.0 = 0;
                }
            });
        }
        let value = compute.map(|c| self.compute(c));
        match rsp {
            RspChange::None => (),
            RspChange::Add(change) => {
                let v = &mut self.regs[RSP as usize];
                v.offset = v.offset.add(Offset::new(change));
            }
            RspChange::Fresh => self.regs[RSP as usize] = self.fresh(false),
        }
        for k in 0..n_outputs {
            let v = match value {
                Some(v) => v,
                None => self.fresh(false),
            };
            self.regs[self.other_effects[i].outputs[k] as usize] = v;
        }
    }

    fn fresh(&mut self, is_32_bit: bool) -> Value {
        Value::symbol(self.terms.fresh(is_32_bit))
    }

    /// `__derived`
    fn derive(&mut self, operation: u32, terms: Terms, offset: Offset, is_32_bit: bool) -> Symbol {
        *self.derived.entry((operation, terms, offset)).or_insert_with(|| self.terms.fresh(is_32_bit))
    }

    /// the terms of `__truncate`
    fn truncate_terms(&mut self, terms: Terms) -> Terms {
        if terms == Terms::NONE || terms.as_symbol().is_some_and(|s| s.is_32_bit()) {
            terms
        } else {
            self.derive(ZEXT32, terms, Offset::ZERO, true).terms()
        }
    }

    /// `__truncate`: the low 32 bits, zero-extended. The offset stays as it is (only a constant wraps around).
    fn truncate(&mut self, v: Value) -> Value {
        if v.terms == Terms::NONE {
            return Value { terms: v.terms, offset: Offset::new(v.offset.mod_2_32()) };
        }
        Value { terms: self.truncate_terms(v.terms), offset: v.offset }
    }

    /// the terms of a [`Sum`]
    #[inline]
    fn terms_of(&mut self, form: FormId) -> Terms {
        let f = &self.forms[form as usize];
        let terms = |slot: Slot| if slot == NO_SLOT { Terms::NONE } else { self.regs[slot as usize].terms };
        let (base, index) = (terms(f.base), terms(f.index));
        if f.last.0 == base && f.last.1 == index {
            f.last.2
        } else {
            self.evaluate_terms(form, base, index)
        }
    }

    /// The value of a [`Sum`].
    #[inline]
    fn evaluate(&mut self, form: FormId) -> Value {
        let terms = self.terms_of(form);
        let f = &self.forms[form as usize];
        let mut offset = f.offset;
        if f.base != NO_SLOT {
            offset = offset.add(self.regs[f.base as usize].offset);
        }
        if f.index != NO_SLOT {
            offset = offset.add(self.regs[f.index as usize].offset.mul(f.factor as i64));
        }
        if terms == Terms::NONE && f.truncate {
            offset = Offset::new(offset.mod_2_32());
        }
        Value { terms, offset }
    }

    /// The value of a [`Sum`] as an address.
    #[inline]
    fn address_of(&mut self, form: FormId) -> Address {
        let terms = self.terms_of(form);
        let f = &self.forms[form as usize];
        let low = |slot: Slot| if slot == NO_SLOT { 0 } else { self.regs[slot as usize].offset.mod_2_64() };
        let mut offset = f.offset.mod_2_64().wrapping_add(low(f.base)).wrapping_add(low(f.index).wrapping_mul(f.factor as i64 as u64));
        if terms == Terms::NONE && f.truncate {
            offset &= 0xffff_ffff;
        }
        Address { terms, offset }
    }

    #[inline(never)]
    fn evaluate_terms(&mut self, form: FormId, base: Terms, index: Terms) -> Terms {
        let Form { origin, factor, truncate, .. } = self.forms[form as usize];
        let sum = self.terms.add(origin, base);
        let scaled = self.terms.mul(index, factor as i64);
        let mut terms = self.terms.add(sum, scaled);
        if truncate {
            terms = self.truncate_terms(terms);
        }
        self.forms[form as usize].last = (base, index, terms);
        terms
    }

    /// `__compute`
    fn compute(&mut self, c: Compute) -> Value {
        match c {
            Compute::Fresh { is_32_bit } => self.fresh(is_32_bit),
            Compute::Sum(form) => self.evaluate(form),
            Compute::SignExtend(reg) => {
                let v = self.truncate(self.regs[reg as usize]);
                if v.terms == Terms::NONE {
                    let x = v.offset.mod_2_32();
                    Value { terms: v.terms, offset: Offset::new(x as i32 as i64) }
                } else {
                    Value { terms: self.derive(SEXT32, v.terms, Offset::ZERO, false).terms(), offset: v.offset }
                }
            }
            Compute::Extend { reg, operation, is_32_bit } => {
                let v = self.regs[reg as usize];
                Value::symbol(self.derive(operation, v.terms, v.offset, is_32_bit))
            }
            Compute::InsertBytes { reg, low, high } => {
                // `__insertBytes`: a symbol for the value below the write and the constants in its two low bytes, so that the same write
                // in each iteration ('mov cl, 3') leaves the same value
                let mut below = self.regs[reg as usize];
                let mut bytes = (None, None);
                if let Some(symbol) = below.terms.as_symbol().filter(|_| below.offset.is_zero()) {
                    if let Some(&(v, l, h)) = self.partial_writes.get(&symbol) {
                        below = v;
                        bytes = (l, h);
                    }
                }
                let (low, high) = (low.or(bytes.0), high.or(bytes.1));
                let symbol = self.derive(insert_bytes_operation(low, high), below.terms, below.offset, false);
                self.partial_writes.insert(symbol, (below, low, high));
                Value::symbol(symbol)
            }
            Compute::Load { address, width, access } => {
                let address = self.address_of(address);
                let cursors = &mut self.load_cursors[access as usize];
                let mem_values = self.mem_values.as_mut().expect("kept if a value is loaded");
                let mut known = None;
                mem_values.for_range(address, 1, cursors, |_, &mut (w, value)| known = (w == width).then_some(value));
                known.unwrap_or_else(|| {
                    let value = Value::symbol(self.terms.fresh(width == 32));
                    mem_values.insert(address, (width, value), cursors);
                    value
                })
            }
        }
    }
}

#[cfg(test)]
mod tests;
