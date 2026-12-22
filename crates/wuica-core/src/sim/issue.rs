//! The issue log (not in the reference): per cycle, how many fused uops the renamer issued and, if fewer than the issue width,
//! why. Recorded only by [`super::simulate_with_issue_log`]; it reads the state of the simulation and changes nothing, so the
//! results of a simulation with and without it are the same.
//!
//! The cause of a cycle with fewer than `issueWidth` issued uops, in the order in which the simulation checks it:
//! - `R`: the reorder buffer was full (`ReorderBuffer.isFull`: nothing is issued); `ReorderBuffer.isFull` for another reason: `T`, the
//!   store buffer was full (`storeBufferSize`); `L`, the load buffer (`loadBufferSize`); `V`, `G`, no free vector or general-purpose
//!   register (`vecRegFileSize`, `gprRegFileSize`);
//! - `S`: the scheduler (reservation station) was full (`Scheduler.isFull`: nothing is issued);
//! - `L`: the load queue was full (`loadQueueSize`: nothing is issued);
//! - `F`: the front end did not deliver enough: the IDQ ran empty;
//! - `O`: other: the next uop did not fit into the cycle (its fused uops, or `unlaminatedStartEntries`), a serializing instruction waited for the reorder
//!   buffer to drain, or register merge uops were inserted.
//!
//! It also has, per cycle, the ports with a ready uop that dispatched none, and why ([`holds`]).

use super::Sim;
pub use super::scheduler::holds;

pub const FULL: u8 = b'.';
pub const ROB_FULL: u8 = b'R';
pub const STORES_FULL: u8 = b'T';
pub const LOADS_FULL: u8 = b'L';
pub const NO_VEC_REG: u8 = b'V';
pub const NO_GPR: u8 = b'G';
pub const RS_FULL: u8 = b'S';
pub const FRONT_END: u8 = b'F';
pub const OTHER: u8 = b'O';

/// The issue log of a simulation.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IssueLog {
    /// `issueWidth`
    pub width: i64,
    /// per cycle (index = clock): the number of fused uops issued
    pub issued: Vec<u8>,
    /// per cycle: [`FULL`] or the cause of the lost issue slots
    pub cause: Vec<u8>,
    /// (cycle, port index, reason of [`holds`]), by cycle
    pub holds: Vec<(i64, u8, u8)>,
    /// the steady-state window: cycles `first_cycle + 1 ..= last_cycle` issue the uops of the rounds `first_round + 1 ..=
    /// last_round` (the round's last uop of the last decoded instruction ends a round, as for the throughput)
    pub first_cycle: i64,
    pub last_cycle: i64,
    pub first_round: i64,
    pub last_round: i64,
}

impl Sim<'_> {
    /// records cycle `clock`, in which `n_issued` fused uops were issued
    pub(crate) fn log_issue(&mut self, clock: i64, n_issued: usize) {
        // the renamer does not change the reorder buffer or the scheduler, so their state is the one that was checked
        let width = self.cfg.issue_width;
        let cause = if n_issued as i64 >= width {
            FULL
        } else if n_issued == 0 && self.rob_is_full() {
            self.why_rob_is_full()
        } else if n_issued == 0 && self.scheduler_is_full() {
            RS_FULL
        } else if n_issued == 0 && self.load_queue_is_full(clock) {
            LOADS_FULL
        } else if self.idq.is_empty() {
            FRONT_END
        } else {
            OTHER
        };
        if let Some(log) = self.issue_log.as_mut() {
            log.issued.push(n_issued.min(u8::MAX as usize) as u8);
            log.cause.push(cause);
        }
    }

    /// the check of `rob_is_full` that is true
    fn why_rob_is_full(&self) -> u8 {
        let (cfg, r, w) = (self.cfg, &self.regs, self.cfg.issue_width);
        if self.rob.len() as i64 + w > cfg.rb_width {
            return ROB_FULL;
        }
        let next = || self.idq.iter().take(w as usize).map(|&lam| &self.lams[lam as usize].counts);
        if cfg.store_buffer_size.is_some_and(|n| r.n_stores + next().map(|c| c.stores as i64).sum::<i64>() > n) {
            STORES_FULL
        } else if cfg.load_buffer_size.is_some_and(|n| r.n_loads + next().map(|c| c.loads as i64).sum::<i64>() > n) {
            LOADS_FULL
        } else if cfg.gpr_reg_file_size.is_some_and(|n| r.n_gpr + w > n) {
            NO_GPR
        } else {
            NO_VEC_REG
        }
    }
}
