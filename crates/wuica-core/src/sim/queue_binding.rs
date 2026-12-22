//! `queueBinding`: how Zen 3 binds the integer micro-ops of an issue group to its four scheduler queues (ALU0 with AGU0, ALU1 with AGU1,
//! ALU2 with AGU2, ALU3 with the branch unit), and so to ports.
//!
//! A fused micro-op goes to one queue with all its parts. Its class is the set of queues that have a port for its ALU part; a store
//! takes an ALU place like an ALU micro-op, in one of the queues with a load port; a load alone takes no ALU place and never waits
//! (`aguGroupPort` chooses its port; here only its entry is counted).
//! Each cycle, for the longest run of waiting ALU micro-ops that fits (at most one per queue; two if it is their only queue; one
//! branch, which has a port of its own in queue 3, and two stores may join four others):
//! 1. micro-ops with a single queue take it;
//! 2. the others, those with fewer possible queues first, each take the queue with the fewest entries (`queueBinding[0]` cycles ago;
//!    equal: the lower number) that is not full and has no ALU micro-op of this cycle yet: the set of queues of this cycle;
//! 3. in program order, each gets the lowest-numbered queue of that set that leaves a possible queue for every later one.
//!
//! An entry counts from the cycle of the binding until one cycle after the dispatch to the port. The address part of a load-op or a
//! store has an entry of its own only if its operands are not ready in time for the first possible dispatch.

use super::prep::{pf, Prep, PropInfo};
use super::{Sim, NO_PORT};
use crate::config::UArchConfig;

/// "no queue" for `SUop::queue`
pub(crate) const NO_QUEUE: u8 = u8::MAX;

/// a fused micro-op on its way to the scheduler
#[derive(Clone, Copy)]
pub(super) struct Bound {
    pub fused: u32,
    /// its place in its issue group, and its dispatch slot in the cycle of the issue
    pub issue_slot: u8,
    pub dispatch_slot: u8,
}

pub(super) struct QueueBinding {
    /// the entries of each queue, now and at the end of the last cycles (index: cycle modulo 8)
    count: [i64; 4],
    history: [[i64; 4]; 8],
    /// the micro-ops that found no queue yet
    items: Vec<Item>,
    /// for each uop property
    props: Vec<Prop>,
    /// the queues with a load port (bits)
    agu_queues: u8,
    /// the port of the branch unit (a mask)
    branch_unit: u32,
}

/// a fused micro-op that needs a queue
#[derive(Clone, Copy)]
struct Item {
    bound: Bound,
    kind: Kind,
    /// the queues of `kind.mask` that are not full in this cycle
    open: u8,
    /// the queue that it gets
    queue: u8,
}

#[derive(Clone, Copy, Default)]
struct Kind {
    /// the queues with a port for its ALU part (bits); 0: takes no ALU place
    mask: u8,
    /// [`item`] bits
    flags: u8,
}

impl Item {
    #[inline]
    fn has(&self, f: u8) -> bool {
        self.kind.flags & f != 0
    }
}

mod item {
    /// a branch that has a port of its own in queue 3
    pub const BRANCH: u8 = 1;
    /// a branch that also needs the ALU of queue 3
    pub const ALU_BRANCH: u8 = 1 << 1;
    /// a move from a general-purpose to a vector register (`gprToVecOnePerCycle`)
    pub const TO_VEC: u8 = 1 << 2;
    /// a store alone
    pub const STORE: u8 = 1 << 3;
    /// the store of a read-modify-write instruction: goes to the queue of the item before it
    pub const FOLLOWS: u8 = 1 << 4;
    /// has a uop on a load port
    pub const LOAD_PORT: u8 = 1 << 5;
    /// has such a uop or, unless it follows, a store address
    pub const MEM: u8 = 1 << 6;
}

/// what `bind_group` asks about a uop property
#[derive(Clone, Copy)]
struct Prop {
    part: Part,
    /// on ALU3, it takes the branch unit, too
    takes_branch_unit: bool,
    /// its first port in each queue
    ports: [u8; 4],
    /// the fused micro-op that begins with this uop, if it is not eliminated
    fused: Kind,
}

/// the part of a uop in the entry of its fused micro-op
#[derive(Clone, Copy, PartialEq)]
enum Part {
    /// none: a uop without a port or on one of an FP scheduler, or one that only stands for result slots or lost cycles
    None,
    Alu,
    /// a load or a store address on a load port, which `aguGroupPort` chooses
    Agu,
    /// a store address on another port
    StoreAddr,
}

impl QueueBinding {
    /// None without `queueBinding`
    pub fn new(prep: &Prep, cfg: &UArchConfig, queue_of_port: &[u32], agu_mask: u32) -> Option<Box<QueueBinding>> {
        if cfg.queue_binding.is_empty() {
            return None;
        }
        let mask = |names: &[u8]| (0..prep.ports.len()).filter(|&p| names.contains(&prep.ports[p])).fold(0u32, |m, p| m | 1 << p);
        let (alu12, alu3, branch_unit) = (mask(b"bc"), mask(b"d"), mask(b"q"));
        let fp = cfg.fp_schedulers.iter().fold(0, |m, s| m | mask(s.0.as_bytes()));
        let queues = |mask: u32| {
            let on = |p: usize, q: u32| q < 4 && mask >> p & 1 != 0;
            queue_of_port.iter().enumerate().filter(|&(p, &q)| on(p, q)).fold(0u8, |a, (_, &q)| a | 1 << q)
        };
        let agu_queues = queues(agu_mask);
        let first_port = |mask: u32, q: u32| {
            let port = (0..prep.ports.len()).find(|&p| queue_of_port[p] == q && mask >> p & 1 != 0);
            port.map_or(NO_PORT, |p| p as u8)
        };
        let counts = |p: &PropInfo| p.has(pf::HAS_PORTS) && !prep.is_unqueued(p, agu_mask);
        let on_fp = |p: &PropInfo| p.has(pf::HAS_PORTS) && fp >> p.port0 & 1 != 0;
        // the kind of a fused micro-op with these uops
        let kind = |uops: &[PropInfo]| {
            let mut k = Kind::default();
            let (mut store, mut store_addr) = (false, false);
            for p in uops {
                let has = |mask: u32| p.port_mask & mask != 0;
                let load_port = has(agu_mask);
                if load_port {
                    k.flags |= item::LOAD_PORT;
                }
                store_addr |= p.has(pf::STORE_ADDR);
                if !counts(p) {
                    continue;
                }
                // (store data of a general-purpose register or an immediate)
                store |= p.has(pf::STORE_DATA) && !on_fp(p) && prep.ports[p.port0 as usize] != b'x';
                let alu_queues = queues(p.port_mask);
                if !load_port && alu_queues != 0 {
                    k.mask = alu_queues;
                    k.flags &= item::LOAD_PORT;
                    if has(branch_unit) && !has(alu3) {
                        k.flags |= item::BRANCH;
                    }
                    if has(alu3) && (has(branch_unit) || !has(alu12)) {
                        k.flags |= item::ALU_BRANCH;
                    }
                    if cfg.gpr_to_vec_one_per_cycle && prep.info[p.instr as usize].gpr_to_vec {
                        k.flags |= item::TO_VEC;
                    }
                }
            }
            if store && k.mask == 0 {
                k.mask = agu_queues;
                k.flags |= item::STORE;
            }
            if k.flags & item::LOAD_PORT != 0 || store_addr {
                k.flags |= item::MEM;
            }
            k
        };
        let prop = |p: &PropInfo| Prop {
            part: if !counts(p) || on_fp(p) {
                Part::None
            } else if p.port_mask & agu_mask != 0 {
                Part::Agu
            } else if p.has(pf::STORE_ADDR) {
                Part::StoreAddr
            } else {
                Part::Alu
            },
            takes_branch_unit: p.port_mask & alu12 == 0 && !prep.is_unqueued(p, 0),
            ports: [0, 1, 2, 3].map(|q| first_port(p.port_mask, q)),
            fused: kind(std::slice::from_ref(p)),
        };
        let mut props: Vec<Prop> = prep.props.iter().map(prop).collect();
        for info in &prep.info {
            for f in &prep.tmpl_fused[info.tmpl_fused.0 as usize..][..info.tmpl_fused.1 as usize] {
                let first = (info.first_prop + f.first_uop) as usize;
                if f.n_uops > 1 {
                    props[first].fused = kind(&prep.props[first..first + f.n_uops as usize]);
                }
            }
        }
        Some(Box::new(QueueBinding { count: [0; 4], history: [[0; 4]; 8], items: Vec::new(), props, agu_queues, branch_unit }))
    }

    /// whether no further group can be issued (None: `schedulerQueues` decides)
    pub fn is_full(&self, cfg: &UArchConfig) -> Option<bool> {
        if self.items.len() as i64 > cfg.queue_binding.get(1).copied().unwrap_or(0) {
            return Some(true);
        }
        // the queues with a load port together need room for a group
        let size = queue_size(cfg)?;
        Some(self.count.iter().take(3).map(|&c| (size - c).max(0)).sum::<i64>() < cfg.issue_width)
    }

    /// the ports (a mask) that take no micro-op in the cycle in which ALU3 gets this one: the branch unit if it needs both
    pub fn blocked_by_alu3(&self, prop: u32) -> u32 {
        if self.props[prop as usize].takes_branch_unit { self.branch_unit } else { 0 }
    }

    /// the end of the dispatch in cycle `clock`; `left`: the queues of the micro-ops dispatched in the cycle before
    pub fn end_dispatch(&mut self, clock: i64, left: impl Iterator<Item = u8>) {
        for q in left {
            if let Some(c) = self.count.get_mut(q as usize) {
                *c -= 1;
            }
        }
        self.history[clock as usize % 8] = self.count;
    }
}

/// `queueBinding[2]`: the entries of a queue (None: not limited)
fn queue_size(cfg: &UArchConfig) -> Option<i64> {
    cfg.queue_binding.get(2).copied().filter(|&n| n != 0)
}

impl<'a> Sim<'a> {
    /// Takes over the fused micro-ops of an issue group (if there is one), binds those that can be bound in this cycle to queues and
    /// ports, and puts them into `Scheduler::bound`. The others wait.
    #[inline(never)]
    pub(super) fn bind_group(&mut self, clock: i64, new_uops: &[u32]) {
        self.sched.bound.clear();
        let Some(mut b) = self.sched.binding.take_if(|b| !new_uops.is_empty() || !b.items.is_empty()) else { return };
        let mut items = std::mem::take(&mut b.items);
        let n_waited = items.len();
        let (mut n_mem, mut any_load_alone) = (0, false);
        for (slot, &f) in new_uops.iter().enumerate() {
            let it = self.queue_item(slot, f, &mut items, &b);
            n_mem += it.has(item::MEM) as usize;
            any_load_alone |= it.kind.mask == 0 && it.has(item::MEM);
            items.push(it);
        }
        // by the entries that the choice sees
        let order = by_entries(match self.cfg.queue_binding[0] {
            0 => &b.count,
            lag => &b.history[(clock - lag) as usize % 8],
        });
        // the ALU micro-ops up to the first one whose queues are all full
        let size = queue_size(self.cfg).unwrap_or(i64::MAX);
        let full = (0..4).filter(|&q| b.count[q] >= size).fold(0u8, |a, q| a | 1 << q);
        let mut alu = List::default();
        for (i, it) in items.iter_mut().enumerate().filter(|x| x.1.kind.mask != 0) {
            it.open = it.kind.mask & !full;
            if it.open == 0 {
                break;
            }
            alu.push(i as u8);
        }
        while !place_round(&mut items, alu.get(), &order) {
            alu.n -= 1;
        }
        let n_placed = alu.get().last().map_or(0, |&i| i as usize + 1);
        let load_queues = if any_load_alone { load_queues(b.agu_queues, &order, n_mem) } else { List::default() };
        let mut n_mem_before = 0;
        let mut prev_queue = NO_QUEUE;
        let mut n_waiting = 0;
        for i in 0..items.len() {
            let it = items[i];
            if it.kind.mask != 0 {
                prev_queue = if i < n_placed { it.queue } else { NO_QUEUE };
            }
            let queue = if it.kind.mask != 0 || it.has(item::FOLLOWS) {
                if prev_queue == NO_QUEUE {
                    items[n_waiting] = it;
                    n_waiting += 1;
                    continue;
                }
                prev_queue
            } else {
                NO_QUEUE
            };
            self.sched.bound.push(it.bound);
            let load_queue = if load_queues.n == 0 { NO_QUEUE } else { load_queues.items[n_mem_before % load_queues.n] };
            n_mem_before += (i >= n_waited && it.has(item::MEM)) as usize;
            self.enter_queue(clock, it.bound.fused, queue, load_queue, &mut b);
        }
        items.truncate(n_waiting);
        b.items = items;
        self.sched.binding = Some(b);
    }

    /// the [`Item`] of a fused micro-op that is issued in this cycle; `items`: those before it
    fn queue_item(&self, slot: usize, fused: u32, items: &mut [Item], b: &QueueBinding) -> Item {
        let uop = |f: u32| &self.uops[self.fused[f as usize].first_uop as usize];
        let first = uop(fused);
        // (an eliminated move has one uop)
        let mut kind = if first.eliminated { Kind::default() } else { b.props[first.prop as usize].fused };
        if kind.flags & item::STORE != 0 && slot > 0 {
            // a read-modify-write is one macro-op: its store goes to the queue of the operation, which needs a load port
            if let Some(l) = items.last_mut().filter(|l| l.kind.mask != 0 && uop(l.bound.fused).instr_instance == first.instr_instance) {
                kind.mask = 0;
                kind.flags = item::FOLLOWS | if kind.flags & item::LOAD_PORT != 0 { item::MEM } else { 0 };
                if l.kind.mask & b.agu_queues != 0 {
                    l.kind.mask &= b.agu_queues;
                }
            }
        }
        let dispatch_slot = self.sched.dispatch_slots.get(slot).copied().unwrap_or(0);
        Item { bound: Bound { fused, issue_slot: slot as u8, dispatch_slot }, kind, open: 0, queue: NO_QUEUE }
    }

    /// a fused micro-op is bound to `queue` (NO_QUEUE: a load alone, which goes to `load_queue`)
    fn enter_queue(&mut self, clock: i64, fused: u32, queue: u8, load_queue: u8, b: &mut QueueBinding) {
        for u in self.fused[fused as usize].unfused_uops() {
            let uop = &mut self.uops[u as usize];
            let p = &b.props[uop.prop as usize];
            if p.part == Part::None || uop.eliminated {
                continue;
            }
            if queue == NO_QUEUE {
                if p.part == Part::Agu {
                    uop.queue = load_queue;
                    b.count[load_queue as usize] += 1;
                    return;
                }
                continue;
            }
            if p.part != Part::Agu {
                uop.actual_port = p.ports[queue as usize];
            }
            // the address part of a load-op or a store has an entry of its own only if it has to wait
            if p.part == Part::Alu || !self.can_run_at_once(clock, u) {
                self.uops[u as usize].queue = queue;
                b.count[queue as usize] += 1;
            }
        }
    }

    /// whether the operands of a uop that enters the scheduler are ready when it could first be dispatched
    fn can_run_at_once(&mut self, clock: i64, u: u32) -> bool {
        let first = clock + self.cfg.issue_dispatch_delay;
        self.uops[u as usize].ren_in().all(|j| {
            let r = self.ren_lists[j as usize];
            self.get_ready_cycle(r).is_some_and(|c| c <= first)
        })
    }
}

/// a short list: some of the micro-ops of a cycle, in program order (`Item` indices; more room than a cycle can need), or queues
#[derive(Clone, Copy, Default)]
struct List {
    items: [u8; 32],
    n: usize,
}

impl List {
    fn push(&mut self, i: u8) {
        self.items[self.n] = i;
        self.n += 1;
    }

    fn get(&self) -> &[u8] {
        &self.items[..self.n]
    }

    fn remove(&mut self, j: usize) -> usize {
        let i = self.items[j];
        self.items.copy_within(j + 1..self.n, j);
        self.n -= 1;
        i as usize
    }
}

/// the four queues, those with fewer entries first (equal: the lower number)
fn by_entries(occ: &[i64; 4]) -> [u8; 4] {
    let mut order = [0, 1, 2, 3];
    for i in 1..4 {
        let mut j = i;
        while j > 0 && occ[order[j] as usize] < occ[order[j - 1] as usize] {
            order.swap(j, j - 1);
            j -= 1;
        }
    }
    order
}

/// the first queue of `order` that is in a set (bits)
fn first_in(set: u8, order: &[u8; 4]) -> Option<u8> {
    order.iter().copied().find(|&q| set >> q & 1 != 0)
}

/// The queues of the loads of a group that take no ALU place, whatever queues the other micro-ops get: the first `n_mem` queues of
/// `order` that are in a set (bits), by number. A load gets the one of its place among the memory operations of the group.
fn load_queues(set: u8, order: &[u8; 4], n_mem: usize) -> List {
    let chosen = order.iter().filter(|&&q| set >> q & 1 != 0).take(n_mem).fold(0u8, |a, q| a | 1 << q);
    let mut l = List::default();
    (0..4).filter(|q| chosen >> q & 1 != 0).for_each(|q| l.push(q));
    l
}

/// `Item::queue` for the ALU micro-ops `alu` of one cycle; false if they do not fit
fn place_round(items: &mut [Item], alu: &[u8], order: &[u8; 4]) -> bool {
    let (mut used, mut n_fixed, mut n_to_vec) = (0u8, [0; 4], 0);
    let mut free = List::default();
    for &i in alu {
        let it = &mut items[i as usize];
        n_to_vec += it.has(item::TO_VEC) as i32;
        if it.kind.mask.count_ones() > 1 {
            free.push(i);
            continue;
        }
        it.queue = it.kind.mask.trailing_zeros() as u8;
        n_fixed[it.queue as usize] += 1;
        if n_fixed[it.queue as usize] > 2 {
            return false;
        }
        used |= it.kind.mask;
    }
    if n_to_vec > 1 {
        return false;
    }
    // one branch (it has a port of its own in queue 3) and two stores may join four other micro-ops
    let mut branch_unit_used = false;
    let n_places = 4 - used.count_ones() as usize;
    if free.n > n_places {
        if let Some(j) = free.get().iter().position(|&i| items[i as usize].has(item::BRANCH) && items[i as usize].open & 8 != 0) {
            items[free.remove(j)].queue = 3;
            branch_unit_used = true;
        }
    }
    for _ in 0..2 {
        if free.n <= n_places {
            break;
        }
        if let Some(j) = free.get().iter().position(|&i| items[i as usize].has(item::STORE)) {
            let it = &mut items[free.remove(j)];
            it.queue = first_in(it.open, order).unwrap_or(0);
        }
    }
    if free.n > n_places {
        return false; // (more than one per queue)
    }
    // the queues that each of the others can still take (queue 3 takes one branch per cycle)
    let mut possible = [0u8; 4];
    for (m, &i) in possible.iter_mut().zip(free.get()) {
        let it = &items[i as usize];
        *m = it.open & !if branch_unit_used && it.has(item::BRANCH | item::ALU_BRANCH) { 8 } else { 0 };
    }
    let possible = &possible[..free.n];
    if let &[m] = possible {
        // (the most frequent case)
        let Some(q) = first_in(m & !used, order) else { return false };
        items[free.items[0] as usize].queue = q;
        return true;
    }
    let mut set = 0u8;
    for n in 0..=4 {
        for &m in possible.iter().filter(|m| m.count_ones() == n) {
            match first_in(m & !used & !set, order) {
                Some(q) => set |= 1 << q,
                None => return false,
            }
        }
    }
    let mut queues = [0u8; 4];
    if !assign(possible, set, &mut queues) {
        return false;
    }
    for (&i, q) in free.get().iter().zip(queues) {
        items[i as usize].queue = q;
    }
    true
}

/// gives each micro-op the lowest-numbered queue of `set` among its possible ones that leaves a possible queue for every later one
fn assign(possible: &[u8], set: u8, queues: &mut [u8]) -> bool {
    let Some((&m, rest)) = possible.split_first() else { return true };
    (0..4).filter(|q| m & set & 1 << q != 0).any(|q| {
        queues[0] = q;
        assign(rest, set & !(1 << q), &mut queues[1..])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANY: u8 = 0b1111;
    /// the queues with the entries 5, 1, 2 and 0
    const ORDER: [u8; 4] = [3, 1, 2, 0];

    /// the queues of ALU micro-ops with these (possible queues, flags) in one cycle
    fn place(alu: &[(u8, u8)]) -> Option<Vec<u8>> {
        let bound = Bound { fused: 0, issue_slot: 0, dispatch_slot: 0 };
        let item = |&(mask, flags): &(u8, u8)| Item { bound, kind: Kind { mask, flags }, open: mask, queue: NO_QUEUE };
        let mut items: Vec<Item> = alu.iter().map(item).collect();
        let all: Vec<u8> = (0..alu.len() as u8).collect();
        place_round(&mut items, &all, &ORDER).then(|| items.iter().map(|i| i.queue).collect())
    }

    #[test]
    fn queues_with_few_entries_come_first() {
        assert_eq!(by_entries(&[5, 1, 2, 0]), ORDER);
        assert_eq!(by_entries(&[4, 4, 4, 4]), [0, 1, 2, 3]);
        assert_eq!(first_in(0b0101, &ORDER), Some(2));
        assert_eq!(first_in(0, &ORDER), None);
        // loads alone: the emptiest queues with a load port, by number
        assert_eq!(load_queues(0b0111, &ORDER, 1).get(), [1]);
        assert_eq!(load_queues(0b0111, &ORDER, 2).get(), [1, 2]);
        assert_eq!(load_queues(0b0111, &ORDER, 4).get(), [0, 1, 2]);
    }

    #[test]
    fn a_group_takes_the_emptiest_queues_in_program_order() {
        assert_eq!(place(&[(ANY, 0)]).unwrap(), [3]);
        assert_eq!(place(&[(ANY, 0), (ANY, 0)]).unwrap(), [1, 3]);
        assert_eq!(place(&[(ANY, 0); 4]).unwrap(), [0, 1, 2, 3]);
        // the second one leaves queue 1 to the third one
        assert_eq!(place(&[(0b1001, 0), (0b0110, 0), (0b0010, 0)]).unwrap(), [3, 2, 1]);
        // queue 1 has fewer entries than queue 2, and the first one chooses first
        assert_eq!(place(&[(0b0110, 0), (0b0011, 0)]).unwrap(), [1, 0]);
    }

    #[test]
    fn limits_of_a_cycle() {
        assert_eq!(place(&[(0b0010, 0), (0b0010, 0)]).unwrap(), [1, 1]);
        assert!(place(&[(0b0010, 0); 3]).is_none());
        assert!(place(&[(ANY, 0); 5]).is_none());
        // a fifth one: a branch, or a store
        assert_eq!(place(&[(ANY, 0), (ANY, 0), (ANY, 0), (ANY, 0), (0b1001, item::BRANCH)]).unwrap(), [0, 1, 2, 3, 3]);
        assert_eq!(place(&[(ANY, 0), (0b0111, item::STORE), (ANY, 0), (ANY, 0), (ANY, 0)]).unwrap(), [0, 1, 1, 2, 3]);
        // gprToVecOnePerCycle
        assert!(place(&[(ANY, item::TO_VEC); 2]).is_none());
    }
}
