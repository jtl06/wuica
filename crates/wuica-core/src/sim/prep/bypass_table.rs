//! The bypass delays: a value reaches some units later than its latency says, because they are far from the unit that computed it.
//!
//! Each CPU has a short table ([`rows`]). A row says: a value from these units is so many cycles late for those units. The rows that
//! apply to an instruction depend only on its name, so they are found before the simulation, as two sets per uop ([`Rows`]): those that
//! it matches as the producer of a value, and those that it matches as the consumer. The rows in both sets give the delay
//! (`sim/scheduler/bypass.rs`).
//!
//! The configurations have the reference's parameters (`domainBypassDelay`, `aesBypassDelay`, ...); [`rows`] is the only place that
//! reads them. ICX's `vecBypassCosts` is not here: its delays depend on the ports that both uops got.

use super::builder::invalid;
use super::classes::{is_aes, is_fast_add, is_scalar_vec_move, is_vec_op, unit_of, vector_domain};
use crate::config::UArchConfig;
use crate::sim::SimError;
use crate::substr::has;

/// What an instruction is, for this table. An instruction can be several of them.
pub(crate) mod unit {
    /// the domains (`vectorDomain`): vector integer, floating point, 128-bit lane crossing
    pub const INT_DOMAIN: u32 = 1;
    pub const FP_DOMAIN: u32 = 1 << 1;
    pub const LANE_CROSSING: u32 = 1 << 2;
    /// MOVSS or MOVSD between registers
    pub const SCALAR_MOVE: u32 = 1 << 3;
    /// the multipliers: integer; floating point (all FP operations of 4 cycles, not the additions)
    pub const INT_MUL: u32 = 1 << 4;
    pub const FP_MUL: u32 = 1 << 5;
    /// an FP_MUL instruction that rounds
    pub const ROUND: u32 = 1 << 6;
    /// operations of 1 cycle: integer; floating point (logic, blends)
    pub const INT_SIMPLE: u32 = 1 << 7;
    pub const FP_SIMPLE: u32 = 1 << 8;
    pub const AES: u32 = 1 << 9;
    /// an AES instruction with ZMM registers
    pub const AES_512: u32 = 1 << 13;
    /// ADDPS, SUBSD, ...: they pass their results to each other faster than to others
    pub const FAST_ADD: u32 = 1 << 10;
    pub const SHA1RNDS4: u32 = 1 << 11;
    /// any vector instruction
    pub const VECTOR: u32 = 1 << 12;
}
use unit::*;

fn units(instr_str: &str) -> u32 {
    let mut u = vector_domain(instr_str) | unit_of(instr_str);
    for (is_one, bit) in [
        (u & FP_DOMAIN != 0 && is_scalar_vec_move(instr_str), SCALAR_MOVE),
        (u & FP_MUL != 0 && instr_str.strip_prefix('V').unwrap_or(instr_str).starts_with("ROUND"), ROUND),
        (is_aes(instr_str), AES),
        (is_aes(instr_str) && has(instr_str, "ZMM"), AES_512),
        (is_fast_add(instr_str), FAST_ADD),
        (instr_str.starts_with("SHA1RNDS4"), SHA1RNDS4),
        (is_vec_op(instr_str), VECTOR),
    ] {
        if is_one {
            u |= bit;
        }
    }
    u
}

/// the instructions that are one of `any` (0: all instructions) and none of `but_not`
#[derive(Clone, Copy, PartialEq)]
struct Units {
    any: u32,
    but_not: u32,
}

const fn any(any: u32) -> Units {
    Units { any, but_not: 0 }
}

const fn all_but(but_not: u32) -> Units {
    Units { any: 0, but_not }
}

impl Units {
    const fn but_not(self, but_not: u32) -> Units {
        Units { but_not, ..self }
    }

    fn has(self, units: u32) -> bool {
        (self.any == 0 || units & self.any != 0) && units & self.but_not == 0
    }
}

/// a condition that only the simulation can check
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum When {
    Always,
    /// the producer, or the consumer, is on port 0 or 1
    ProducerOnPort01,
    ConsumerOnPort01,
    /// the consumer does not also write the register
    OnlyRead,
}

/// what the simulation needs of a row
#[derive(Clone, Copy)]
pub(crate) struct BypassDelay {
    pub cycles: i64,
    pub when: When,
    /// false: the value is late. True: the whole uop is late, by the largest of these delays
    pub whole_uop: bool,
}

struct Row<'a> {
    from: Units,
    to: Units,
    delay: BypassDelay,
    /// the producer's mnemonic (without V) begins with this; of the rows with the same `from` and `to`, the first that fits counts
    mnemonic: &'a str,
    /// Not only for vector registers, also for general-purpose ones: the address of an operand in memory, RSP from the stack engine.
    /// The hardware has no such delay; the reference's older rules do not look at the register.
    any_register: bool,
}

impl<'a> Row<'a> {
    fn new(from: Units, to: Units, cycles: i64) -> Row<'a> {
        Row { from, to, delay: BypassDelay { cycles, when: When::Always, whole_uop: false }, mnemonic: "", any_register: false }
    }
    fn when(mut self, when: When) -> Row<'a> {
        self.delay.when = when;
        self
    }
    fn whole_uop(mut self, whole_uop: bool) -> Row<'a> {
        self.delay.whole_uop = whole_uop;
        self
    }
    fn mnemonic(mut self, mnemonic: &'a str) -> Row<'a> {
        self.mnemonic = mnemonic;
        self
    }
    fn any_register(mut self) -> Row<'a> {
        self.any_register = true;
        self
    }
}

/// the table of a CPU
fn rows(cfg: &UArchConfig) -> Vec<Row<'_>> {
    let mut t = Vec::new();

    // domainBypassDelay (ZEN3): from each domain to the other two
    let c = cfg.domain_bypass_delay;
    if c != 0 {
        t.push(Row::new(any(INT_DOMAIN), any(FP_DOMAIN | LANE_CROSSING), c).any_register());
        t.push(Row::new(any(FP_DOMAIN), any(INT_DOMAIN | LANE_CROSSING), c).any_register());
        t.push(Row::new(any(LANE_CROSSING), any(INT_DOMAIN | FP_DOMAIN), c).any_register());
    }

    // domainBypassDelayMap (ADL-E): from one domain to another, by the producer's mnemonic
    let domain = |name: &str| match name {
        // (scalarMoveIntDomain: MOVSS is an integer operation)
        "int" if cfg.scalar_move_int_domain => Some(any(INT_DOMAIN | SCALAR_MOVE)),
        "fp" if cfg.scalar_move_int_domain => Some(any(FP_DOMAIN).but_not(SCALAR_MOVE)),
        "int" => Some(any(INT_DOMAIN)),
        "fp" => Some(any(FP_DOMAIN)),
        "xlane" => Some(any(LANE_CROSSING)),
        _ => None,
    };
    for (from, to, mnemonic, c) in &cfg.domain_bypass_delay_map {
        if let (Some(from), Some(to)) = (domain(from), domain(to)) {
            if from != to {
                t.push(Row::new(from, to, *c).mnemonic(mnemonic).any_register());
            }
        }
    }

    // aesBypassDelay (ADL-P): into and out of the AES unit
    let c = cfg.aes_bypass_delay;
    if c != 0 {
        t.push(Row::new(any(AES), any(VECTOR).but_not(AES), c).any_register());
        t.push(Row::new(any(VECTOR).but_not(AES), any(AES), c).any_register());
    }

    // shaSrcBypassDelay (ICX): into the second source of SHA1RNDS4
    let c = cfg.sha_src_bypass_delay;
    if c != 0 {
        t.push(Row::new(all_but(SHA1RNDS4), any(SHA1RNDS4), c).when(When::OnlyRead).any_register());
    }

    // clusterBypassDelay (ADL-P): between the multipliers and the units of 1 cycle
    let c = cfg.cluster_bypass_delay;
    if c != 0 {
        t.push(Row::new(any(INT_MUL | FP_MUL), any(INT_SIMPLE | FP_SIMPLE | AES).but_not(AES_512), c).when(When::ConsumerOnPort01).whole_uop(true));
        for (to, c) in [(any(FP_MUL).but_not(ROUND), c), (any(ROUND), 2 * c)] {
            t.push(Row::new(any(INT_SIMPLE), to, c).whole_uop(true));
            t.push(Row::new(any(FP_SIMPLE), to, c).when(When::ProducerOnPort01).whole_uop(true));
        }
    }

    // fastAddBypassDelay, fastAddDelaysAllInputs (ADL-P): out of the adder with the short way back to itself
    let c = cfg.fast_add_bypass_delay.unwrap_or(0);
    if c != 0 {
        t.push(Row::new(any(FAST_ADD), all_but(FAST_ADD), c).whole_uop(cfg.fast_add_delays_all_inputs));
    }
    t
}

/// The rows that an instruction or a uop matches: bit `i` is row `i`.
#[derive(Clone, Copy, Default)]
pub(crate) struct Rows {
    /// as the producer of a value
    pub from: u32,
    /// as the consumer
    pub to: u32,
}

/// The table of a CPU while the uops are prepared.
pub(super) struct BypassTable<'a> {
    rows: Vec<Row<'a>>,
    /// the rows with `any_register`
    any_register: u32,
}

impl<'a> BypassTable<'a> {
    pub fn new(cfg: &'a UArchConfig) -> Result<BypassTable<'a>, SimError> {
        let rows = rows(cfg);
        if rows.len() > u32::BITS as usize {
            return Err(invalid("too many bypass delays"));
        }
        let any_register = rows.iter().enumerate().filter(|(_, r)| r.any_register).fold(0, |m, (i, _)| m | 1 << i);
        Ok(BypassTable { rows, any_register })
    }

    pub fn delays(&self) -> Vec<BypassDelay> {
        self.rows.iter().map(|r| r.delay).collect()
    }

    pub fn of_instr(&self, instr_str: &str) -> Rows {
        let mut m = Rows::default();
        if self.rows.is_empty() {
            return m;
        }
        let units = units(instr_str);
        let mnemonic = instr_str.strip_prefix('V').unwrap_or(instr_str);
        for (i, row) in self.rows.iter().enumerate() {
            if row.to.has(units) {
                m.to |= 1 << i;
            }
            let an_earlier_one_fits = || (0..i).any(|k| m.from >> k & 1 != 0 && self.rows[k].from == row.from && self.rows[k].to == row.to);
            if row.from.has(units) && mnemonic.starts_with(row.mnemonic) && !an_earlier_one_fits() {
                m.from |= 1 << i;
            }
        }
        m
    }

    /// the rows of a uop of an instruction with the rows `instr`. Loaded values and stored ones have no delay.
    pub fn of_uop(&self, instr: Rows, is_load: bool, is_store_data: bool, is_stack_sync: bool, reads_vector: bool) -> Rows {
        let from = if is_load { 0 } else { instr.from };
        let to = if is_store_data { 0 } else { instr.to };
        Rows {
            from: if is_stack_sync { from & self.any_register } else { from },
            to: if reads_vector { to } else { to & self.any_register },
        }
    }
}
