//! The front end: `FrontEnd`, `DSB`, `MicrocodeSequencer`, `Decoder`, `PreDecoder`, `ReorderBuffer`, the cache-block generators
//! and the DSB helpers.
//!
//! The instruction instances that a cache-block generator creates for one cache block are created one after the other, so a
//! cache block is a range of instance indices ([`Block`]). The queues of blocks (`DSBBlockQueue`, `B16BlockQueue`) are stored
//! as one queue of entries and a queue of block lengths, and the lists that the Python methods return are written to buffers
//! that are reused from cycle to cycle.

use super::prep::{inf, pf, NONE, NO_VREG};
use super::idx;
use super::op_cache::OpCacheMiss;
use super::{crash, FxHashSet, Sim, SimError, UopSource};
use std::collections::{BTreeMap, VecDeque};

/// a cache block: the instruction instances `.0 .. .1`
pub(crate) type Block = (u32, u32);

/// `a % m` (Python's, which rounds toward negative infinity); without a division for the block sizes (powers of two)
#[inline(always)]
fn py_mod(a: i64, m: i64) -> i64 {
    if m > 0 && m & (m - 1) == 0 {
        a & (m - 1)
    } else {
        a.rem_euclid(m)
    }
}

/// `a // m` (Python's); a shift for powers of two
#[inline(always)]
fn py_div(a: i64, m: i64) -> i64 {
    if m > 0 && m & (m - 1) == 0 {
        a >> m.trailing_zeros()
    } else {
        a.div_euclid(m)
    }
}

fn block_vec(b: Block) -> Vec<u32> {
    (b.0..b.1).collect()
}

/// `DSBEntry`
pub(crate) struct DsbEntry {
    slot: usize,
    inst: u32,
    /// laminated uop or NONE
    uop: u32,
    /// `MSUops`: the laminated uops `ms_uops.0 .. ms_uops.0 + ms_uops.1`
    ms_uops: (u32, u32),
    requires_extra_entry: bool,
}

/// a queue of lists of `DSBEntry` (`DSBBlockQueue`, and the result of `getDSBBlocks`): the entries of all blocks, and the
/// number of entries of each block
#[derive(Default)]
pub(crate) struct DsbBlockQueue {
    entries: VecDeque<DsbEntry>,
    block_lens: VecDeque<u32>,
}

impl DsbBlockQueue {
    /// the number of blocks
    fn len(&self) -> usize {
        self.block_lens.len()
    }

    fn is_empty(&self) -> bool {
        self.block_lens.is_empty()
    }

    fn start_block(&mut self) {
        self.block_lens.push_back(0);
    }

    /// the number of entries of the last block
    fn last_block_len(&self) -> usize {
        *self.block_lens.back().unwrap() as usize
    }

    /// appends an entry to the last block
    fn push(&mut self, e: DsbEntry) {
        *self.block_lens.back_mut().unwrap() += 1;
        self.entries.push_back(e);
    }

    /// `self[0][0]`
    fn first_entry(&self) -> Option<&DsbEntry> {
        match self.block_lens.front() {
            Some(&n) if n > 0 => self.entries.front(),
            _ => None,
        }
    }

    /// `self[0][-1]` (None if the first block is empty or there is no block)
    fn first_block_last_entry(&self) -> Option<&DsbEntry> {
        match self.block_lens.front() {
            Some(&n) if n > 0 => self.entries.get(n as usize - 1),
            _ => None,
        }
    }

    /// `self[0].popleft()`
    fn pop_first_entry(&mut self) -> Option<DsbEntry> {
        match self.block_lens.front_mut() {
            Some(n) if *n > 0 => {
                *n -= 1;
                self.entries.pop_front()
            }
            _ => None,
        }
    }

    /// `not self[0]`
    fn first_block_is_empty(&self) -> bool {
        self.block_lens.front() == Some(&0)
    }

    /// `self.popleft()` for an empty first block
    fn pop_empty_first_block(&mut self) {
        debug_assert!(self.first_block_is_empty());
        self.block_lens.pop_front();
    }

}

/// `addressesInDSB`: a set of addresses. The addresses that are added are those of the instances of the first round, which lie in
/// `base .. base + len` (the length of the code); they are stored as bits. Other addresses (there are none) would be in `other`.
pub(crate) struct AddressSet {
    base: i64,
    len: i64,
    bits: Vec<u64>,
    other: FxHashSet<i64>,
}

impl AddressSet {
    fn new(base: i64, len: i64) -> AddressSet {
        AddressSet { base, len, bits: vec![0; (len.max(0) as usize).div_ceil(64)], other: FxHashSet::default() }
    }

    /// the offset of `a` in the bits
    #[inline]
    fn offset(&self, a: i64) -> Option<usize> {
        match a.checked_sub(self.base) {
            Some(off) if off >= 0 && off < self.len => Some(off as usize),
            _ => None,
        }
    }

    fn insert(&mut self, a: i64) {
        match self.offset(a) {
            Some(off) => self.bits[off / 64] |= 1 << (off % 64),
            None => {
                self.other.insert(a);
            }
        }
    }

    #[inline]
    fn contains(&self, a: i64) -> bool {
        match self.offset(a) {
            Some(off) => self.bits[off / 64] & (1 << (off % 64)) != 0,
            None => !self.other.is_empty() && self.other.contains(&a),
        }
    }

    fn remove(&mut self, a: i64) {
        match self.offset(a) {
            Some(off) => self.bits[off / 64] &= !(1 << (off % 64)),
            None => {
                self.other.remove(&a);
            }
        }
    }
}

/// see `microcodeAfterOddCycles`
#[derive(Default)]
struct DsbRun {
    cycles: i64,
    joined_taken_branch: bool,
    /// the uops delivered in the last cycle
    last_uops: usize,
}

/// The register files of the reorder buffer (`vecRegFileSize`, `gprRegFileSize`): the registers allocated and those freed at a
/// later cycle. The reference keeps the frees in one heap of (cycle, vector, general-purpose) and subtracts every entry whose
/// cycle has come; since only the sums of the released entries matter, two queues of (cycle, count) are the same: the cycles of
/// each kind are pushed in increasing order (the retire cycle plus a constant), so each queue stays sorted.
pub(crate) struct RegFiles {
    /// `regFiles`: one of the two sizes is set
    pub enabled: bool,
    pub n_vec: i64,
    pub n_gpr: i64,
    pub vec_frees: VecDeque<(i64, i64)>,
    pub gpr_frees: VecDeque<(i64, i64)>,
    /// `ReorderBuffer.clock`: the cycle of its last `cycle` (-1 before the first)
    pub clock: i64,
    /// `vecRegMap`: the physical register of each register name (NONE: zero, or an MMX register that was not written yet), the number of names that point to each physical register,
    /// the unused numbers, and what the fused uops in flight release when they retire (fused uop, physical register)
    map: [u32; super::prep::N_VREGS],
    refs: Vec<u32>,
    unused: Vec<u32>,
    releases: VecDeque<(u32, u32)>,
    /// entries of the load and store buffers in use (`loadBufferSize`, `storeBufferSize`)
    pub n_loads: i64,
    pub n_stores: i64,
}

impl RegFiles {
    pub fn new(cfg: &crate::config::UArchConfig) -> RegFiles {
        RegFiles {
            enabled: cfg.vec_reg_file_size.is_some() || cfg.gpr_reg_file_size.is_some(),
            n_vec: if cfg.vec_reg_map { 16 } else { 0 },
            n_gpr: 0,
            map: std::array::from_fn(|i| if i < 16 { i as u32 } else { NONE }),
            refs: vec![1; 16],
            unused: vec![],
            releases: VecDeque::new(),
            vec_frees: VecDeque::new(),
            gpr_frees: VecDeque::new(),
            clock: -1,
            n_loads: 0,
            n_stores: 0,
        }
    }

    /// a new physical vector register (`vecRegMap`)
    fn alloc_vec(&mut self) -> u32 {
        self.n_vec += 1;
        match self.unused.pop() {
            Some(r) => {
                self.refs[r as usize] = 1;
                r
            }
            None => {
                self.refs.push(1);
                self.refs.len() as u32 - 1
            }
        }
    }

    /// `vecRegMap`: a uop of the fused uop `fused` is issued, which does `v` to the map
    #[inline(never)]
    fn rename_vec(&mut self, fused: u32, v: super::prep::VecRegUse, eliminated: bool) {
        for _ in 0..v.internal {
            let r = self.alloc_vec();
            self.releases.push_back((fused, r));
        }
        if v.dest == NO_VREG {
            return;
        }
        let new = if eliminated && v.src != NO_VREG {
            let r = self.map[v.src as usize];
            if r != NONE {
                self.refs[r as usize] += 1;
            }
            r
        } else if v.zero {
            NONE
        } else {
            self.alloc_vec()
        };
        let old = std::mem::replace(&mut self.map[v.dest as usize], new);
        if old != NONE {
            self.releases.push_back((fused, old));
        }
    }

    /// `vecRegMap`: the fused uop retires; returns the number of registers that become free
    #[inline(never)]
    fn retire_vec(&mut self, fused: u32) -> i64 {
        let mut n = 0;
        while let Some(&(f, r)) = self.releases.front() {
            if f != fused {
                break;
            }
            self.releases.pop_front();
            self.refs[r as usize] -= 1;
            if self.refs[r as usize] == 0 {
                self.unused.push(r);
                n += 1;
            }
        }
        n
    }

    /// `heappush(pendingFrees, (cycle, ...))` of `n` registers of one kind
    fn schedule(q: &mut VecDeque<(i64, i64)>, cycle: i64, n: i64) {
        match q.back_mut() {
            Some(last) if last.0 == cycle => last.1 += n,
            _ => q.push_back((cycle, n)),
        }
    }

    /// pops the entries due by cycle `c`; returns the number of registers released
    fn release(q: &mut VecDeque<(i64, i64)>, c: i64) -> i64 {
        let mut n = 0;
        while let Some(&(cycle, k)) = q.front() {
            if cycle > c {
                break;
            }
            n += k;
            q.pop_front();
        }
        n
    }
}

/// the state of `CacheBlockGenerator`
struct CacheBlockGenerator {
    unroll: bool,
    rnd: i64,
    pos: usize,
    next_addr: i64,
}

pub(crate) struct FrontEnd {
    pub unroll: bool,
    pub alignment_offset: i64,
    instruction_queue: VecDeque<u32>,
    /// the instances of the current round of the op cache that have not been delivered yet: `.0 .. .1`
    pub op_cache_round: Block,
    pub op_cache_rnd: i64,
    /// loops that do not fit in the op cache (`opCacheSets`)
    pub op_cache_miss: OpCacheMiss,
    /// remaining cycles in which the microcode sequencer delivers an instruction (`microcodeBusyCycles`)
    pub microcode_busy_cycles: i64,
    rsp_offset: i64,
    pub all_generated_instr_instances: Vec<u32>,
    addresses_in_dsb: AddressSet,
    pub lsd_unroll_count: i64,
    /// `nextLSDDelivery` (`lsdLineDelivery`): the first cycle in which the LSD delivers again
    next_lsd_delivery: i64,
    /// the 64-byte lines of a round (`lsdLineDelivery`; reused)
    lsd_lines: Vec<i64>,
    /// None, MITE, DSB or LSD
    pub uop_source: Option<UopSource>,
    cbg: CacheBlockGenerator,
    // CacheBlocksForNextRoundGenerator
    nrg_cache_blocks: Vec<Block>,
    nrg_prev_rnd: i64,
    // MicrocodeSequencer
    ms_uop_queue: VecDeque<u32>,
    ms_stalled: i64,
    ms_post_stall: i64,
    /// there was a microcoded instruction (see `dsbTakenBranchEndsCycle`)
    dsb_after_ms: bool,
    /// `microcodeAfterOddCycles`: the reads of the uop cache since the last microcoded instruction (None before the first one)
    dsb_run: Option<DsbRun>,
    // DSB
    dsb_block_queue: DsbBlockQueue,
    dsb_delay_in_prev_cycle: bool,
    /// `DSB.lastEntry`: the instance of the last entry read in the current cycle (NONE: none), and whether that entry completes
    /// its instruction (no uop of its own, uops for the MS, or the last uop of the instruction)
    dsb_last_entry: (u32, bool),
    // PreDecoder
    /// `B16BlockQueue`: the instances of all blocks of 16 bytes (32 with a `preDecodeBlockSize` of 32), and the number of instances of
    /// each block
    b16_entries: VecDeque<u32>,
    b16_block_lens: VecDeque<u32>,
    cur_block: VecDeque<u32>,
    non_stalled_predec_cycles_for_cur_block: i64,
    pre_dec_queue: Vec<u32>,
    predec_stalled: i64,
    partial_instr_i: u32,
    // reused buffers
    /// the uops issued in a cycle
    issue_uops: Vec<u32>,
    /// (instruction instance, laminated uop or NONE) from the decoders or the DSB
    instr_i_uops: Vec<(u32, u32)>,
    /// laminated uops added to the IDQ
    new_uops: Vec<u32>,
    round_blocks: Vec<Block>,
    split_buf1: Vec<u32>,
    split_buf2: Vec<u32>,
    split_buf3: Vec<u32>,
}

impl FrontEnd {
    /// `code_len`: the length of the code in bytes
    pub fn new(unroll: bool, alignment_offset: i64, code_len: i64) -> FrontEnd {
        FrontEnd {
            unroll,
            alignment_offset,
            instruction_queue: VecDeque::new(),
            op_cache_round: (0, 0),
            op_cache_rnd: 0,
            op_cache_miss: OpCacheMiss::default(),
            microcode_busy_cycles: 0,
            rsp_offset: 0,
            all_generated_instr_instances: Vec::new(),
            addresses_in_dsb: AddressSet::new(alignment_offset, code_len),
            lsd_unroll_count: 1,
            next_lsd_delivery: 0,
            lsd_lines: Vec::new(),
            uop_source: None,
            cbg: CacheBlockGenerator { unroll: true, rnd: 0, pos: 0, next_addr: alignment_offset },
            nrg_cache_blocks: Vec::new(),
            nrg_prev_rnd: 0,
            ms_uop_queue: VecDeque::new(),
            ms_stalled: 0,
            ms_post_stall: 0,
            dsb_after_ms: false,
            dsb_run: None,
            dsb_block_queue: DsbBlockQueue::default(),
            dsb_delay_in_prev_cycle: false,
            dsb_last_entry: (NONE, false),
            b16_entries: VecDeque::new(),
            b16_block_lens: VecDeque::new(),
            cur_block: VecDeque::new(),
            non_stalled_predec_cycles_for_cur_block: 0,
            pre_dec_queue: Vec::new(),
            predec_stalled: 0,
            partial_instr_i: NONE,
            issue_uops: Vec::new(),
            instr_i_uops: Vec::new(),
            new_uops: Vec::new(),
            round_blocks: Vec::new(),
            split_buf1: Vec::new(),
            split_buf2: Vec::new(),
            split_buf3: Vec::new(),
        }
    }
}

impl<'a> Sim<'a> {
    // ---- helpers ----

    pub(crate) fn inst_instr(&self, inst: u32) -> usize {
        self.insts[inst as usize].instr as usize
    }

    pub(crate) fn inst_addr(&self, inst: u32) -> i64 {
        self.insts[inst as usize].address
    }

    pub(crate) fn inst_len(&self, inst: u32) -> i64 {
        self.prep.info[self.inst_instr(inst)].len
    }

    /// `[ii for ii in block if b*size <= ii.address % modulus < (b+1)*size]`, written to `out`
    fn split_part(&self, block: &[u32], modulus: i64, size: i64, b: i64, out: &mut Vec<u32>) {
        out.clear();
        for &ii in block {
            let a = py_mod(self.inst_addr(ii), modulus);
            if b * size <= a && a < (b + 1) * size {
                out.push(ii);
            }
        }
    }

    /// `[[ii for ii in block if b*size <= ii.address % modulus < (b+1)*size] for b in range(0, n)]`
    fn split(&self, block: &[u32], modulus: i64, size: i64, n: i64) -> Vec<Vec<u32>> {
        (0..n)
            .map(|b| {
                let mut v = Vec::new();
                self.split_part(block, modulus, size, b, &mut v);
                v
            })
            .collect()
    }

    fn split_32_to_16(&self, block: &[u32]) -> Vec<Vec<u32>> {
        self.split(block, 32, 16, 2)
    }

    fn split_64_to_32(&self, block: &[u32]) -> Vec<Vec<u32>> {
        self.split(block, 64, 32, 2)
    }

    /// `instrInstanceCrossesPredecBlockBoundary`
    fn crosses_predec_block_boundary(&self, inst: u32, block_size: i64) -> bool {
        py_mod(self.inst_addr(inst), block_size) + self.inst_len(inst) > block_size
    }

    // ---- generators ----

    /// `next(CacheBlockGenerator(instructions, unroll, alignmentOffset))`
    fn next_cache_block(&mut self) -> Block {
        let n = self.instrs.len();
        let first = idx(self.insts.len());
        loop {
            let instr = self.fe.cbg.pos;
            let (addr, rnd) = (self.fe.cbg.next_addr, self.fe.cbg.rnd);
            self.new_instr_instance(instr, addr, rnd);
            let g = &mut self.fe.cbg;
            g.pos += 1;
            if g.pos == n {
                g.pos = 0;
                g.rnd += 1;
            }
            if !g.unroll && instr == n - 1 {
                g.next_addr = self.fe.alignment_offset;
                return (first, idx(self.insts.len()));
            }
            let prev_addr = g.next_addr;
            g.next_addr = prev_addr + self.prep.info[instr].len;
            if prev_addr.div_euclid(64) != g.next_addr.div_euclid(64) {
                return (first, idx(self.insts.len()));
            }
        }
    }

    /// `next(CacheBlocksForNextRoundGenerator(instructions, alignmentOffset))`: the cache blocks of one round, written to `out`.
    /// The generator creates the first cache block of the following round before it returns.
    fn next_round_cache_blocks(&mut self, out: &mut Vec<Block>) {
        out.clear();
        loop {
            let cache_block = self.next_cache_block();
            let cur_rnd = self.insts[cache_block.1 as usize - 1].rnd;
            if self.fe.nrg_prev_rnd != cur_rnd {
                std::mem::swap(out, &mut self.fe.nrg_cache_blocks);
                self.fe.nrg_prev_rnd = cur_rnd;
                self.fe.nrg_cache_blocks.push(cache_block);
                return;
            }
            self.fe.nrg_cache_blocks.push(cache_block);
        }
    }

    // ---- DSB helpers ----

    /// `getDSBBlocks`: appends the blocks to `dsb_blocks`
    fn get_dsb_blocks(&self, cache_block: &[u32], dsb_blocks: &mut DsbBlockQueue) {
        let mut remaining_entries_in_cur_block: i64 = 0;
        // the first instruction that is not macro-fused with the previous one always starts a new block
        let mut started = false;
        for &inst in cache_block {
            let ii = self.inst_instr(inst);
            let info = &self.prep.info[ii];
            if info.has(inf::MACRO_FUSED_PREV) {
                continue;
            }
            let (uops_mite, uops_ms) = (info.uops_mite, info.uops_ms);
            let n_required_entries = info.dsb_required_entries;
            let requires_extra_entry = info.has(inf::DSB_EXTRA_ENTRY);
            if uops_ms != 0 || n_required_entries + requires_extra_entry as i64 > remaining_entries_in_cur_block {
                remaining_entries_in_cur_block = 6;
                dsb_blocks.start_block();
                started = true;
            }
            assert!(started, "getDSBBlocks: no current block");
            let i = &self.insts[inst as usize];
            let (first_uop, n_uops) = (i.first_uop, i.n_uops);
            let n_mite = (uops_mite.max(0) as u32).min(n_uops);
            if uops_mite != 0 {
                for k in 0..n_mite {
                    let lam = first_uop + k;
                    let slot = dsb_blocks.last_block_len();
                    if k as i64 == uops_mite - 1 {
                        dsb_blocks.push(DsbEntry { slot, inst, uop: lam, ms_uops: (first_uop + n_mite, n_uops - n_mite), requires_extra_entry });
                    } else {
                        dsb_blocks.push(DsbEntry { slot, inst, uop: lam, ms_uops: (0, 0), requires_extra_entry: false });
                    }
                    remaining_entries_in_cur_block -= 1;
                }
            } else if uops_ms != 0 {
                let slot = dsb_blocks.last_block_len();
                dsb_blocks.push(DsbEntry { slot, inst, uop: NONE, ms_uops: (first_uop, n_uops), requires_extra_entry: false });
            } else {
                let slot = dsb_blocks.last_block_len();
                dsb_blocks.push(DsbEntry { slot, inst, uop: NONE, ms_uops: (0, 0), requires_extra_entry: false });
                remaining_entries_in_cur_block -= 1;
            }
            if requires_extra_entry {
                remaining_entries_in_cur_block -= 1;
            }
            if uops_ms != 0 {
                remaining_entries_in_cur_block = 0;
            }
        }
    }

    /// `len(getDSBBlocks(cacheBlock))`
    fn n_dsb_blocks(&self, cache_block: &[u32]) -> usize {
        let mut q = DsbBlockQueue::default();
        self.get_dsb_blocks(cache_block, &mut q);
        q.len()
    }

    /// `canBeInDSB`
    fn can_be_in_dsb(&self, block: &[u32], dsb_block_size: i64) -> bool {
        if dsb_block_size == 32 && self.n_dsb_blocks(block) > 3 {
            return false;
        }
        if dsb_block_size == 64 && self.n_dsb_blocks(block) > 6 {
            return false;
        }
        if self.prep.info[self.inst_instr(*block.last().unwrap())].has(inf::JCC_ERRATUM) {
            return false;
        }
        let b32_blocks = if dsb_block_size == 32 { vec![block.to_vec()] } else { self.split_64_to_32(block) };
        for b32_block in b32_blocks {
            let mut b16 = self.split_32_to_16(&b32_block);
            let mut b16_2 = b16.pop().unwrap();
            let mut b16_1 = b16.pop().unwrap();
            if !b16_1.is_empty() && !b16_2.is_empty() {
                let last = *b16_1.last().unwrap();
                if self.inst_addr(last).rem_euclid(16) + self.prep.info[self.inst_instr(last)].pos_nominal_opcode >= 16 {
                    b16_2.insert(0, b16_1.pop().unwrap());
                }
            }
            let lcp_and_fusible = |inst: u32| {
                let f = self.prep.info[self.inst_instr(inst)].flags;
                f & inf::LCP_STALL != 0 && f & inf::MACRO_FUSIBLE != 0
            };
            if !b16_1.is_empty() && lcp_and_fusible(*b16_1.last().unwrap()) && b16_2.iter().filter(|&&i| lcp_and_fusible(i)).count() >= 2 {
                // if there are too many instructions with an lcpStall, the block cannot be cached
                return false;
            }
        }
        true
    }

    // ---- FrontEnd ----

    /// `FrontEnd.__init__`
    pub(crate) fn front_end_init(&mut self, simple_front_end: bool) -> Result<(), SimError> {
        self.init_op_cache_miss();
        self.fe.uop_source = if simple_front_end { None } else { Some(UopSource::Mite) };
        if self.fe.unroll || simple_front_end {
            self.fe.cbg.unroll = true;
            return Ok(());
        }
        self.fe.cbg.unroll = false;
        let mut cache_blocks_for_first_round = Vec::new();
        self.next_round_cache_blocks(&mut cache_blocks_for_first_round);
        let bs = self.cfg.dsb_block_size;

        let all_blocks_can_be_cached = if bs == 32 {
            cache_blocks_for_first_round
                .iter()
                .all(|&cb| self.split_64_to_32(&block_vec(cb)).iter().filter(|b| !b.is_empty()).all(|b| self.can_be_in_dsb(b, bs)))
        } else {
            cache_blocks_for_first_round.iter().all(|&b| self.can_be_in_dsb(&block_vec(b), bs))
        };
        let all_instrs_can_be_used_by_lsd = cache_blocks_for_first_round
            .iter()
            .flat_map(|&b| b.0..b.1)
            .all(|ii| self.prep.info[self.inst_instr(ii)].has(inf::CAN_BE_USED_BY_LSD));
        let n_uops: i64 = cache_blocks_for_first_round.iter().flat_map(|&b| b.0..b.1).map(|ii| self.insts[ii as usize].n_uops as i64).sum();
        if all_blocks_can_be_cached && self.cfg.lsd_enabled && all_instrs_can_be_used_by_lsd && n_uops <= self.cfg.idq_width {
            self.fe.uop_source = Some(UopSource::Lsd);
            self.fe.lsd_unroll_count = self.cfg.lsd_unrolling.get(&n_uops.to_string()).map_or(1, |&n| n as i64);
            let mut blocks = cache_blocks_for_first_round;
            let mut round = Vec::new();
            for _ in 0..self.fe.lsd_unroll_count - 1 {
                self.next_round_cache_blocks(&mut round);
                blocks.extend_from_slice(&round);
            }
            for cache_block in blocks {
                self.add_new_cache_block(cache_block);
            }
        } else {
            self.find_cacheable_addresses(&cache_blocks_for_first_round);
            if let Some(sets) = self.cfg.dsb_sets {
                self.apply_dsb_sets(&cache_blocks_for_first_round, sets)?;
            }
            for &cache_block in &cache_blocks_for_first_round {
                self.add_new_cache_block(cache_block);
            }
            if self.fe.addresses_in_dsb.contains(self.fe.alignment_offset) {
                self.fe.uop_source = Some(UopSource::Dsb);
            }
        }
        Ok(())
    }

    /// The per-set capacity of the uop cache (`DSBSets`, in `FrontEnd.__init__`): a 64-byte block of the body goes to the set that
    /// the line of its last instruction selects (counted from the line of the body's first instruction), and its entries count
    /// against `DSBSetWays`. In a set that needs more, only its first blocks (in body order) up to `DSBSetRetain` entries stay
    /// cached. The front end leaves the uop cache at the first block that is not cached and returns only at the loop branch, so
    /// every block from that one on is decoded.
    fn apply_dsb_sets(&mut self, cache_blocks: &[Block], sets: i64) -> Result<(), SimError> {
        let ways = self.cfg.dsb_set_ways;
        let retain = self.cfg.dsb_set_retain;
        // unreachable: a loop body has an instruction, and a cache block is not empty
        if cache_blocks.iter().any(|b| b.0 >= b.1) {
            return Err(crash("IndexError: list index out of range"));
        }
        if sets == 0 {
            return Err(crash("ZeroDivisionError: integer division or modulo by zero"));
        }
        let base = self.inst_addr(cache_blocks[0].0).div_euclid(64);
        // Python's %: the result has the sign of the divisor
        let set_of = |line: i64| {
            let r = (line - base) % sets;
            if r != 0 && (r < 0) != (sets < 0) {
                r + sets
            } else {
                r
            }
        };
        let block_sets: Vec<i64> = cache_blocks.iter().map(|b| set_of(self.inst_addr(b.1 - 1).div_euclid(64))).collect();
        let entries: Vec<i64> = cache_blocks.iter().map(|&b| self.n_dsb_blocks(&block_vec(b)) as i64).collect();
        let mut demand: BTreeMap<i64, i64> = BTreeMap::new();
        for (st, n) in block_sets.iter().zip(&entries) {
            *demand.entry(*st).or_insert(0) += n;
        }
        let mut used: BTreeMap<i64, i64> = BTreeMap::new();
        let mut hole = false;
        for (i, &b) in cache_blocks.iter().enumerate() {
            let st = block_sets[i];
            if demand[&st] > ways {
                // (a block that does not fit is not cached; a later, smaller block of the set can still fit)
                let u = used.entry(st).or_insert(0);
                if *u + entries[i] <= retain {
                    *u += entries[i];
                } else {
                    hole = true;
                }
            }
            if hole {
                for inst in b.0..b.1 {
                    let a = self.inst_addr(inst);
                    self.fe.addresses_in_dsb.remove(a);
                }
            }
        }
        Ok(())
    }

    /// `FrontEnd.cycle`: one cycle of the whole pipeline. The back end goes first, so that a uop spends at least one cycle in each part;
    /// then the front end puts new uops in the IDQ, if there is room, from the one place that it uses now.
    pub(crate) fn front_end_cycle(&mut self, clock: i64) -> Result<(), SimError> {
        let mut issue_uops = std::mem::take(&mut self.fe.issue_uops);
        issue_uops.clear();
        if !self.scheduler_is_full() && !self.rob_is_full() && !self.load_queue_is_full(clock) {
            self.renamer_cycle(&mut issue_uops)?;
        }
        if self.issue_log.is_some() {
            self.log_issue(clock, issue_uops.len());
        }
        for &fused in &issue_uops {
            self.fused[fused as usize].issued = clock;
        }
        self.rob_cycle(clock, &issue_uops);
        self.scheduler_cycle(clock, &issue_uops)?;
        self.fe.issue_uops = issue_uops;

        let cfg = self.cfg;
        if self.idq.len() as i64 + cfg.dsb_width > cfg.idq_width {
            return Ok(());
        }

        match self.fe.uop_source {
            None if cfg.op_cache_entry_ops != 0 => {
                if self.fe.microcode_busy_cycles != 0 {
                    self.fe.microcode_busy_cycles -= 1;
                } else if self.op_cache_misses_now() {
                    self.decode_op_cache_miss(clock);
                } else if self.idq.len() as i64 + cfg.op_cache_entry_ops <= cfg.idq_width {
                    self.deliver_op_cache_entry(clock);
                }
            }
            None => self.deliver_without_front_end(clock),
            Some(UopSource::Lsd) => {
                if self.idq.is_empty() && (!cfg.lsd_line_delivery || clock >= self.fe.next_lsd_delivery) {
                    self.deliver_from_lsd(clock);
                }
            }
            Some(_) => self.deliver_from_dsb_or_decoders(clock)?,
        }
        Ok(())
    }

    /// AMD: delivers one entry of the op cache. An instruction's macro-ops are not split between entries.
    #[inline]
    fn deliver_op_cache_entry(&mut self, clock: i64) {
        let cfg = self.cfg;
        let mut n_ops = 0;
        let mut n_fields = 0;
        let mut entry_window: Option<i64> = None;
        loop {
            if self.fe.op_cache_round.0 == self.fe.op_cache_round.1 {
                self.fe.op_cache_round = self.new_round();
            }
            let inst = self.fe.op_cache_round.0;
            let ii = self.inst_instr(inst);
            let dispatched_alone = self.prep.info[ii].microcode_dispatch.0 > 0;
            let slots = if dispatched_alone {
                1
            } else {
                self.insts[inst as usize].n_uops as i64 + self.prep.info[ii].has(inf::I64) as i64
            };
            let window = (self.inst_addr(inst) + self.inst_len(inst) - 1).div_euclid(64);
            let fields = self.prep.info[ii].op_cache_fields;
            if let Some(w) = entry_window {
                if n_ops + slots > cfg.op_cache_entry_ops
                    || window != w
                    || (cfg.op_cache_entry_fields != 0 && n_fields + fields > self.op_cache_field_capacity(n_ops + slots))
                {
                    break;
                }
            } else {
                entry_window = Some(window);
            }
            self.fe.op_cache_miss.count_hit(clock);
            self.deliver_macro_ops(clock, inst);
            n_ops += slots;
            n_fields += fields;
            let n_uops = self.insts[inst as usize].n_uops as i64;
            if dispatched_alone {
                break; // it ends the entry; the renamer keeps its cycles free (`microcodeDispatch`)
            }
            if cfg.microcode_ops != 0 && n_uops > cfg.microcode_ops {
                // a microcoded instruction ends the entry; the microcode sequencer delivers its macro-ops
                self.fe.microcode_busy_cycles = (n_uops + cfg.microcode_width - 1).div_euclid(cfg.microcode_width) - 1;
                break;
            }
            if self.fe.op_cache_round.0 == self.fe.op_cache_round.1 || self.fe.op_cache_miss.hits == Some(0) {
                break; // the entry ends at the end of the loop and where the front end switches to the decoders
            }
        }
    }

    /// `simpleFrontEnd`: every uop is there when the renamer needs it
    fn deliver_without_front_end(&mut self, clock: i64) {
        let cfg = self.cfg;
        while (self.idq.len() as i64) < cfg.issue_width {
            let (first, end) = self.next_cache_block();
            for inst in first..end {
                self.fe.all_generated_instr_instances.push(inst);
                for lam in self.insts[inst as usize].uops() {
                    let first = self.lams[lam as usize].first_uop;
                    self.add_stack_sync_uop(clock, first);
                    if cfg.is_amd {
                        // the dispatch width is in macro-ops
                        self.idq.push_back(lam);
                        self.lams[lam as usize].added_to_idq = clock;
                        continue;
                    }
                    for uop in self.lams[lam as usize].unfused_uops() {
                        let new_lam = self.wrap_uop(uop);
                        self.idq.push_back(new_lam);
                    }
                }
            }
        }
    }

    /// The loop buffer (LSD): delivers the loop body, as many times as it is unrolled there
    fn deliver_from_lsd(&mut self, clock: i64) {
        let line_delivery = self.cfg.lsd_line_delivery;
        let mut round = std::mem::take(&mut self.fe.round_blocks);
        let mut lines = std::mem::take(&mut self.fe.lsd_lines);
        let mut n_lines = 0;
        for _ in 0..self.fe.lsd_unroll_count {
            self.next_round_cache_blocks(&mut round);
            lines.clear();
            for &cache_block in &round {
                self.add_new_cache_block(cache_block);
                if line_delivery {
                    // the 64-byte lines that the bytes of the loop body touch
                    for inst in cache_block.0..cache_block.1 {
                        let (a, len) = (self.inst_addr(inst), self.inst_len(inst));
                        lines.extend(a.div_euclid(64)..=(a + len - 1).div_euclid(64));
                    }
                }
            }
            if line_delivery {
                // len(set(lines))
                lines.sort_unstable();
                lines.dedup();
                n_lines += lines.len() as i64;
            }
        }
        if line_delivery {
            self.fe.next_lsd_delivery = clock + n_lines;
        }
        self.fe.round_blocks = round;
        self.fe.lsd_lines = lines;
    }

    /// The uop cache (DSB), the decoders (MITE) and the microcode sequencer: queues the next cache blocks for them, and moves the uops
    /// of this cycle to the IDQ
    #[inline]
    fn deliver_from_dsb_or_decoders(&mut self, clock: i64) -> Result<(), SimError> {
        while self.fe.dsb_block_queue.len() < 2 && self.fe.b16_block_lens.len() < 4 {
            if self.fe.unroll {
                let cache_block = self.next_cache_block();
                self.add_new_cache_block(cache_block);
            } else {
                let mut round = std::mem::take(&mut self.fe.round_blocks);
                self.next_round_cache_blocks(&mut round);
                for &cache_block in &round {
                    self.add_new_cache_block(cache_block);
                }
                self.fe.round_blocks = round;
            }
        }

        let mut new_uops = std::mem::take(&mut self.fe.new_uops);
        new_uops.clear();
        if self.ms_is_busy() {
            self.ms_cycle(&mut new_uops);
        } else if self.fe.uop_source == Some(UopSource::Mite) {
            self.decode(clock, &mut new_uops)?;
        } else if self.fe.uop_source == Some(UopSource::Dsb) {
            self.read_dsb(&mut new_uops)?;
        }
        for &lam in &new_uops {
            let first = self.lams[lam as usize].first_uop;
            self.add_stack_sync_uop(clock, first);
            self.idq.push_back(lam);
            self.lams[lam as usize].added_to_idq = clock;
        }
        self.fe.new_uops = new_uops;
        Ok(())
    }

    /// One cycle of the predecoder and the decoders; at the end of the loop, back to the DSB if it holds the loop's start
    #[inline]
    fn decode(&mut self, clock: i64, new_uops: &mut Vec<u32>) -> Result<(), SimError> {
        self.pre_decoder_cycle(clock);
        let mut new_instr_i_uops = std::mem::take(&mut self.fe.instr_i_uops);
        new_instr_i_uops.clear();
        self.decoder_cycle(clock, &mut new_instr_i_uops)?;
        new_uops.extend(new_instr_i_uops.iter().filter(|x| x.1 != NONE).map(|x| x.1));
        if !self.fe.unroll {
            if let Some(&(cur_inst, _)) = new_instr_i_uops.last() {
                let info = &self.prep.info[self.inst_instr(cur_inst)];
                if info.has(inf::LAST_DECODED)
                    && info.has(inf::BRANCH | inf::MACRO_FUSED_NEXT)
                    && self.fe.addresses_in_dsb.contains(self.fe.alignment_offset)
                {
                    self.fe.uop_source = Some(UopSource::Dsb);
                }
            }
        }
        self.fe.instr_i_uops = new_instr_i_uops;
        Ok(())
    }

    /// One cycle of the DSB; if it does not hold the next instruction, the decoders are next
    #[inline]
    fn read_dsb(&mut self, new_uops: &mut Vec<u32>) -> Result<(), SimError> {
        let mut new_instr_i_uops = std::mem::take(&mut self.fe.instr_i_uops);
        new_instr_i_uops.clear();
        self.dsb_cycle(&mut new_instr_i_uops)?;
        if let (Some(run), true) = (&mut self.fe.dsb_run, self.fe.ms_uop_queue.is_empty()) {
            run.cycles += 1;
            run.last_uops = new_instr_i_uops.iter().filter(|x| x.1 != NONE).count();
        }
        new_uops.extend(new_instr_i_uops.iter().filter(|x| x.1 != NONE).map(|x| x.1));
        // the check uses the last entry read from the DSB in this cycle, not the last uop (fork fix: an entry of a microcoded
        // instruction or of one without uops has no uop of its own, and a branch macro-fused with the previous instruction has
        // no entry; upstream stays on the DSB, delivers a later block too early and fails once the DSB queue is empty)
        let (cur_inst, complete) = self.fe.dsb_last_entry;
        if cur_inst != NONE && complete {
            let ii = self.inst_instr(cur_inst);
            let next_addr = if self.prep.info[ii].has(inf::LAST_DECODED) {
                self.fe.alignment_offset
            } else if self.prep.info[ii].has(inf::MACRO_FUSED_NEXT) {
                self.inst_addr(cur_inst) + self.inst_len(cur_inst) + self.prep.info[ii + 1].len
            } else {
                self.inst_addr(cur_inst) + self.inst_len(cur_inst)
            };
            if !self.fe.addresses_in_dsb.contains(next_addr) {
                self.fe.uop_source = Some(UopSource::Mite);
            }
        }
        self.fe.instr_i_uops = new_instr_i_uops;
        Ok(())
    }

    /// `FrontEnd.opCacheFieldCapacity`
    fn op_cache_field_capacity(&self, n_ops: i64) -> i64 {
        let c = self.cfg;
        c.op_cache_max_fields.min(c.op_cache_entry_fields + 2 * (c.op_cache_entry_ops - n_ops))
    }

    /// `FrontEnd.newRound`
    pub(crate) fn new_round(&mut self) -> Block {
        let first = idx(self.insts.len());
        let mut addr = self.fe.alignment_offset;
        for instr in 0..self.instrs.len() {
            let rnd = self.fe.op_cache_rnd;
            self.new_instr_instance(instr, addr, rnd);
            addr += self.prep.info[instr].len;
        }
        self.fe.op_cache_rnd += 1;
        (first, idx(self.insts.len()))
    }

    /// adds the next instruction of the round, `inst`, to the IDQ (op cache and AMD's decoders)
    pub(crate) fn deliver_macro_ops(&mut self, clock: i64, inst: u32) {
        self.fe.op_cache_round.0 += 1;
        self.fe.all_generated_instr_instances.push(inst);
        for lam in self.insts[inst as usize].uops() {
            let first = self.lams[lam as usize].first_uop;
            self.add_stack_sync_uop(clock, first);
            self.idq.push_back(lam);
            self.lams[lam as usize].added_to_idq = clock;
        }
    }

    /// `FrontEnd.findCacheableAddresses`
    fn find_cacheable_addresses(&mut self, cache_blocks_for_first_round: &[Block]) {
        let bs = self.cfg.dsb_block_size;
        for &cache_block in cache_blocks_for_first_round {
            let split_cache_blocks: Vec<Vec<u32>>;
            if bs == 32 {
                split_cache_blocks = self.split_64_to_32(&block_vec(cache_block)).into_iter().filter(|b| !b.is_empty()).collect();
                if self.cfg.both_32byte_blocks_must_be_cacheable && split_cache_blocks.iter().any(|b| !self.can_be_in_dsb(b, bs)) {
                    return;
                }
            } else {
                split_cache_blocks = vec![block_vec(cache_block)];
            }
            for block in &split_cache_blocks {
                if self.can_be_in_dsb(block, bs) {
                    for &inst in block {
                        let a = self.inst_addr(inst);
                        self.fe.addresses_in_dsb.insert(a);
                    }
                } else {
                    return;
                }
            }
        }
    }

    /// `FrontEnd.addNewCacheBlock`
    fn add_new_cache_block(&mut self, cache_block: Block) {
        let (first, end) = cache_block;
        self.fe.all_generated_instr_instances.extend(first..end);
        if self.fe.uop_source == Some(UopSource::Lsd) {
            for inst in first..end {
                self.insts[inst as usize].source = Some(UopSource::Lsd);
                for lam in self.insts[inst as usize].uops() {
                    self.idq.push_back(lam);
                    self.lams[lam as usize].uop_source = Some(UopSource::Lsd);
                }
            }
            return;
        }
        let bs = self.cfg.dsb_block_size;
        let mut cb = std::mem::take(&mut self.fe.split_buf1);
        let mut block = std::mem::take(&mut self.fe.split_buf2);
        cb.clear();
        cb.extend(first..end);
        // blocks: splitTo32ByteBlocks(cacheBlock) if DSBBlockSize == 32 else [cacheBlock]
        let n_blocks = if bs == 32 { 2 } else { 1 };
        let mut b16_block = std::mem::take(&mut self.fe.split_buf3);
        for b in 0..n_blocks {
            if bs == 32 {
                self.split_part(&cb, 64, 32, b, &mut block);
            } else {
                block.clear();
                block.extend_from_slice(&cb);
            }
            if block.is_empty() {
                continue;
            }
            if self.fe.addresses_in_dsb.contains(self.inst_addr(block[0])) {
                for &inst in &block {
                    self.insts[inst as usize].source = Some(UopSource::Dsb);
                }
                // DSBBlockQueue.extend(getDSBBlocks(block))
                let mut queue = std::mem::take(&mut self.fe.dsb_block_queue);
                self.get_dsb_blocks(&block, &mut queue);
                self.fe.dsb_block_queue = queue;
            } else {
                for &inst in &block {
                    self.insts[inst as usize].source = Some(UopSource::Mite);
                }
                // split32ByteBlockTo16ByteBlocks, split64ByteBlockTo32ByteBlocks (the predecoder gets 32-byte blocks) or
                // split64ByteBlockTo16ByteBlocks
                let predec_bs = self.cfg.pre_decode_block_size;
                let (modulus, size, n_b16) = if bs == 32 {
                    (32, 16, 2)
                } else if predec_bs == 32 {
                    (64, 32, 2)
                } else {
                    (64, 16, 4)
                };
                for b16 in 0..n_b16 {
                    self.split_part(&block, modulus, size, b16, &mut b16_block);
                    if b16_block.is_empty() {
                        continue;
                    }
                    let last = *b16_block.last().unwrap();
                    self.fe.b16_entries.extend(b16_block.iter().copied());
                    self.fe.b16_block_lens.push_back(idx(b16_block.len()));
                    if self.prep.info[self.inst_instr(last)].has(inf::BRANCH) && self.crosses_predec_block_boundary(last, predec_bs) {
                        // branch instr. ends in next block
                        self.fe.b16_block_lens.push_back(0);
                    }
                }
            }
        }
        self.fe.split_buf1 = cb;
        self.fe.split_buf2 = block;
        self.fe.split_buf3 = b16_block;
    }

    /// `FrontEnd.addStackSyncUop`
    fn add_stack_sync_uop(&mut self, clock: i64, uop: u32) {
        let prop = &self.prep.props[self.uops[uop as usize].prop as usize];
        if !prop.has(pf::FIRST) || self.cfg.no_stack_sync_uops {
            return;
        }
        let ii = prop.instr as usize;
        let info = &self.prep.info[ii];
        let mut requires_sync_uop = false;

        if self.fe.rsp_offset != 0 && info.has(inf::READS_RSP_EXPLICITLY) {
            requires_sync_uop = true;
            self.fe.rsp_offset = 0;
        }
        self.fe.rsp_offset += info.implicit_rsp_change;
        if self.fe.rsp_offset > 192 {
            requires_sync_uop = true;
            self.fe.rsp_offset = 0;
        }
        if info.has(inf::WRITES_RSP) {
            self.fe.rsp_offset = 0;
        }

        if requires_sync_uop {
            let inst = self.uops[uop as usize].instr_instance;
            let stack_sync_prop = info.stack_sync_prop;
            let stack_sync_uop = self.new_uop(stack_sync_prop, inst);
            let lam = self.wrap_uop(stack_sync_uop);
            self.idq.push_back(lam);
            self.lams[lam as usize].added_to_idq = clock;
            self.lams[lam as usize].uop_source = Some(UopSource::Se);
            self.stack_sync_uops.push((inst, lam));
        }
    }

    // ---- DSB ----

    /// `DSB.cycle`: writes the result to `ret_list` (which must be empty)
    fn dsb_cycle(&mut self, ret_list: &mut Vec<(u32, u32)>) -> Result<(), SimError> {
        debug_assert!(ret_list.is_empty());
        self.fe.dsb_last_entry = (NONE, false);
        let dsb_width = self.cfg.dsb_width;
        let bs = self.cfg.dsb_block_size;
        let Some(first_entry) = self.fe.dsb_block_queue.first_entry() else {
            // unreachable: the DSB queue is used up only at the end of a round's DSB blocks, where the source switches to MITE
            // (the check uses the last entry, fork fix); it switches back after the round's last instruction is decoded, when
            // the loop that adds cache blocks has queued the next round, whose first block is in the DSB
            return Err(crash("IndexError: deque index out of range (DSBBlockQueue)"));
        };
        let new_dsb_block_started = first_entry.slot == 0;
        let mut second_dsb_block_loaded = false;
        let mut remaining_slots = dsb_width;
        let delay_in_prev_cycle = self.fe.dsb_delay_in_prev_cycle;
        self.fe.dsb_delay_in_prev_cycle = false;
        // the local variable DSBBlock is the first block of the queue, or a block that is empty and was removed from the queue
        let mut dsb_block_is_empty = false;
        while remaining_slots > 0 {
            if dsb_block_is_empty {
                let last = self.fe.dsb_last_entry.0;
                let after_taken_branch = last != NONE && self.prep.info[self.inst_instr(last)].has(inf::LAST_DECODED);
                if after_taken_branch && self.cfg.dsb_taken_branch_ends_cycle && self.fe.dsb_after_ms {
                    return Ok(());
                }
                let next_ok = if self.fe.dsb_block_queue.is_empty() {
                    false
                } else {
                    self.fe.dsb_block_queue.first_block_last_entry().map_or(true, |e| e.ms_uops.1 == 0)
                };
                if !second_dsb_block_loaded && next_ok {
                    second_dsb_block_loaded = true;
                    dsb_block_is_empty = false;
                    let Some(&(prev_inst, _)) = ret_list.last() else {
                        // unreachable: every entry has a uop (added to ret_list) or MS uops (which end the cycle); no
                        // instruction in the tables has uopsMITE == uopsMS == 0
                        return Err(crash("IndexError: list index out of range (DSB.cycle)"));
                    };
                    let Some(next) = self.fe.dsb_block_queue.first_entry() else {
                        // unreachable: a DSB block is created with an entry and removed when it becomes empty, so the first
                        // block of a non-empty queue has an entry
                        return Err(crash("IndexError: deque index out of range (DSBBlock)"));
                    };
                    let next_inst = next.inst;
                    if self.inst_addr(prev_inst) + self.inst_len(prev_inst) != self.inst_addr(next_inst)
                        && !self.prep.info[self.inst_instr(prev_inst)].has(inf::LAST_DECODED)
                    {
                        // next instr not in DSB
                        return Ok(());
                    }
                } else {
                    return Ok(());
                }
            }

            {
                let Some(entry) = self.fe.dsb_block_queue.first_entry() else {
                    // unreachable: a DSB block is created with an entry and removed when it becomes empty, so the first block
                    // of a non-empty queue has an entry
                    return Err(crash("IndexError: deque index out of range (DSBBlock)"));
                };
                if entry.requires_extra_entry && remaining_slots < 2 {
                    return Ok(());
                }
                let (inst, last) = (entry.inst, self.fe.dsb_last_entry.0);
                if last != NONE && last != inst {
                    let info = &self.prep.info[self.inst_instr(last)];
                    let loop_branch = info.has(inf::LAST_DECODED) && info.has(inf::BRANCH | inf::MACRO_FUSED_NEXT);
                    if let (Some(run), true) = (&mut self.fe.dsb_run, loop_branch) {
                        run.joined_taken_branch = true;
                    }
                }
            }
            let entry = self.fe.dsb_block_queue.pop_first_entry().unwrap();
            let complete = entry.uop == NONE || entry.ms_uops.1 != 0 || {
                let l = &self.lams[entry.uop as usize];
                self.prep.props[self.uops[(l.first_uop + l.n_uops - 1) as usize].prop as usize].has(pf::LAST)
            };
            self.fe.dsb_last_entry = (entry.inst, complete);
            if entry.uop != NONE {
                ret_list.push((entry.inst, entry.uop));
                self.lams[entry.uop as usize].uop_source = Some(UopSource::Dsb);
                if entry.requires_extra_entry {
                    remaining_slots = 0;
                    self.fe.dsb_delay_in_prev_cycle = true;
                } else {
                    remaining_slots -= 1;
                }
            }
            if entry.ms_uops.1 != 0 {
                self.ms_add_uops(entry.ms_uops, UopSource::Dsb);
                remaining_slots = 0;
            }

            if self.fe.dsb_block_queue.first_block_is_empty() {
                self.fe.dsb_block_queue.pop_empty_first_block();
                dsb_block_is_empty = true;
                if remaining_slots != 0 && !self.fe.dsb_block_queue.is_empty() && dsb_width == 6 {
                    let Some(next) = self.fe.dsb_block_queue.first_entry() else {
                        // unreachable: a DSB block is created with an entry and removed when it becomes empty, so the first
                        // block of a non-empty queue has an entry
                        return Err(crash("IndexError: deque index out of range (DSBBlock)"));
                    };
                    let next_instr_addr = self.inst_addr(next.inst);
                    let next_instr_in_same_memory_block = py_div(next_instr_addr, bs) == py_div(self.inst_addr(entry.inst), bs);
                    let is_last_decoded = self.prep.info[self.inst_instr(entry.inst)].has(inf::LAST_DECODED);
                    if bs == 32 && next_instr_in_same_memory_block && is_last_decoded && !delay_in_prev_cycle {
                        remaining_slots = 0;
                    } else if !next_instr_in_same_memory_block {
                        if new_dsb_block_started {
                            match ret_list.len() {
                                1 | 2 => remaining_slots = 4,
                                3 | 4 => remaining_slots = 2,
                                5 => remaining_slots = 1,
                                _ => {}
                            }
                        } else if is_last_decoded {
                            if ret_list.len() == 1 || (ret_list.len() == 2 && entry.slot >= 4) {
                                remaining_slots = 4;
                            } else {
                                remaining_slots = remaining_slots.min(2);
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    // ---- MicrocodeSequencer ----

    /// `MicrocodeSequencer.cycle`: writes the uops to `uops` (which must be empty)
    fn ms_cycle(&mut self, uops: &mut Vec<u32>) {
        if self.fe.ms_stalled != 0 {
            self.fe.ms_stalled -= 1;
        } else if !self.fe.ms_uop_queue.is_empty() {
            while uops.len() < 4 {
                match self.fe.ms_uop_queue.pop_front() {
                    Some(u) => uops.push(u),
                    None => break,
                }
            }
            if self.fe.ms_uop_queue.is_empty() {
                self.fe.ms_stalled = self.fe.ms_post_stall;
            }
        }
    }

    /// `MicrocodeSequencer.addUops`: adds the laminated uops `uops.0 .. uops.0 + uops.1`
    fn ms_add_uops(&mut self, uops: (u32, u32), prev_uop_source: UopSource) {
        self.fe.ms_uop_queue.extend(uops.0..uops.0 + uops.1);
        self.fe.dsb_after_ms = true;
        let run = if self.cfg.microcode_after_odd_cycles { self.fe.dsb_run.replace(DsbRun::default()) } else { None };
        let first = &self.uops[self.lams[uops.0 as usize].first_uop as usize];
        let extra = self.prep.info[self.prep.props[first.prop as usize].instr as usize].microcode_extra_cycles;
        for lam in uops.0..uops.0 + uops.1 {
            self.lams[lam as usize].uop_source = Some(UopSource::Ms);
        }
        if prev_uop_source == UopSource::Mite {
            self.fe.ms_stalled = 1 + extra.1;
            self.fe.ms_post_stall = 1;
        } else if prev_uop_source == UopSource::Dsb {
            let odd = run.is_some_and(|r| r.cycles % 2 == 1 && r.joined_taken_branch && r.last_uops > 1);
            self.fe.ms_stalled = self.cfg.dsb_ms_stall + extra.0 + odd as i64;
            self.fe.ms_post_stall = 0;
        }
    }

    /// `MicrocodeSequencer.isBusy`
    fn ms_is_busy(&self) -> bool {
        !self.fe.ms_uop_queue.is_empty() || self.fe.ms_stalled != 0
    }

    // ---- Decoder ----

    /// `Decoder.cycle`: writes the result to `uops_list` (which must be empty)
    fn decoder_cycle(&mut self, clock: i64, uops_list: &mut Vec<(u32, u32)>) -> Result<(), SimError> {
        let cfg = self.cfg;
        debug_assert!(uops_list.is_empty());
        let mut n_decoded_instrs = 0;
        let mut remaining_decoder_slots = cfg.n_decoders;
        // unreachable: the predecoder sets predecoded before it adds an instance to the instruction queue
        let predecoded = |sim: &Sim, inst: u32| super::opt(sim.insts[inst as usize].predecoded).ok_or_else(|| crash("TypeError: predecoded is None"));
        while let Some(&inst) = self.fe.instruction_queue.front() {
            let info = &self.prep.info[self.inst_instr(inst)];
            let (flags, uops_mite, uops_ms, n_available_simple_decoders) = (info.flags, info.uops_mite, info.uops_ms, info.n_available_simple_decoders);
            if flags & inf::MACRO_FUSED_PREV != 0 {
                self.fe.instruction_queue.pop_front();
                self.insts[inst as usize].removed_from_iq = clock;
                continue;
            }
            if predecoded(self, inst)? + cfg.predecode_decode_delay > clock {
                break;
            }
            if !uops_list.is_empty() && flags & inf::COMPLEX_DECODER != 0 {
                break;
            }
            if flags & inf::MACRO_FUSIBLE != 0 {
                if !cfg.macro_fusible_instr_can_be_decoded_as_last_instr && n_decoded_instrs == cfg.n_decoders - 1 {
                    break;
                }
                if self.fe.instruction_queue.len() <= 1 || predecoded(self, self.fe.instruction_queue[1])? + cfg.predecode_decode_delay > clock {
                    break;
                }
            }
            self.fe.instruction_queue.pop_front();
            self.insts[inst as usize].removed_from_iq = clock;

            let (first_uop, n_uops) = (self.insts[inst as usize].first_uop, self.insts[inst as usize].n_uops);
            let n_mite = (uops_mite.max(0) as u32).min(n_uops);
            if uops_mite != 0 {
                for lam in first_uop..first_uop + n_mite {
                    uops_list.push((inst, lam));
                    self.lams[lam as usize].uop_source = Some(UopSource::Mite);
                }
            } else {
                uops_list.push((inst, NONE));
            }

            if uops_ms != 0 {
                self.ms_add_uops((first_uop + n_mite, n_uops - n_mite), UopSource::Mite);
                break;
            }

            if flags & inf::COMPLEX_DECODER != 0 {
                let Some(n) = n_available_simple_decoders else {
                    // unreachable: only instructions from the tables can need the complex decoder, and they always have
                    // nAvailableSimpleDecoders
                    return Err(crash("TypeError: nAvailableSimpleDecoders is None"));
                };
                remaining_decoder_slots = (remaining_decoder_slots - 1).min(n);
            } else {
                remaining_decoder_slots -= 1;
            }
            n_decoded_instrs += 1;
            if remaining_decoder_slots <= 0 {
                break;
            }
            if flags & (inf::BRANCH | inf::MACRO_FUSED_NEXT) != 0 {
                break;
            }
        }
        Ok(())
    }

    // ---- PreDecoder ----

    /// `PreDecoder.cycle`
    fn pre_decoder_cycle(&mut self, clock: i64) {
        let cfg = self.cfg;
        let block_size = cfg.pre_decode_block_size;
        if self.fe.predec_stalled == 0 {
            if self.fe.pre_dec_queue.is_empty()
                && (!self.fe.b16_block_lens.is_empty() || self.fe.partial_instr_i != NONE)
                && self.fe.instruction_queue.len() as i64 + cfg.pre_decode_width <= cfg.iq_width
            {
                if self.fe.partial_instr_i != NONE {
                    self.fe.pre_dec_queue.push(self.fe.partial_instr_i);
                    self.fe.partial_instr_i = NONE;
                }

                if self.fe.cur_block.is_empty() {
                    let Some(n) = self.fe.b16_block_lens.pop_front() else { return };
                    self.fe.cur_block.extend(self.fe.b16_entries.drain(..n as usize));
                    let lcp: i64 = self.fe.cur_block.iter().filter(|&&ii| self.prep.info[self.inst_instr(ii)].has(inf::LCP_STALL)).count() as i64 * 3;
                    self.fe.predec_stalled = (lcp - (self.fe.non_stalled_predec_cycles_for_cur_block - 1).max(0)).max(0);
                    self.fe.non_stalled_predec_cycles_for_cur_block = 0;
                }

                while !self.fe.cur_block.is_empty() && (self.fe.pre_dec_queue.len() as i64) < cfg.pre_decode_width {
                    if self.crosses_predec_block_boundary(self.fe.cur_block[0], block_size) {
                        break;
                    }
                    let ii = self.fe.cur_block.pop_front().unwrap();
                    self.fe.pre_dec_queue.push(ii);
                }

                if self.fe.cur_block.len() == 1 {
                    let inst = self.fe.cur_block[0];
                    if self.crosses_predec_block_boundary(inst, block_size) {
                        let offset_of_nominal_opcode = py_mod(self.inst_addr(inst), block_size) + self.prep.info[self.inst_instr(inst)].pos_nominal_opcode;
                        if (self.fe.pre_dec_queue.len() as i64) < cfg.pre_decode_width || offset_of_nominal_opcode >= block_size {
                            self.fe.partial_instr_i = inst;
                            self.fe.cur_block.pop_front();
                        }
                    }
                }

                self.fe.non_stalled_predec_cycles_for_cur_block += 1;
            }

            if self.fe.predec_stalled == 0 {
                for i in 0..self.fe.pre_dec_queue.len() {
                    let inst = self.fe.pre_dec_queue[i];
                    self.insts[inst as usize].predecoded = clock;
                    self.fe.instruction_queue.push_back(inst);
                }
                self.fe.pre_dec_queue.clear();
            }
        }
        self.fe.predec_stalled = (self.fe.predec_stalled - 1).max(0);
    }

    // ---- ReorderBuffer ----

    /// `ReorderBuffer.isFull`. With register files, it first releases the registers that can be allocated again in the cycle of
    /// the next issue (`ReorderBuffer.clock + 1`), as the reference does; releasing them again with the same cycle changes nothing,
    /// so calling it more than once in a cycle (the issue log) gives the same state.
    pub(crate) fn rob_is_full(&mut self) -> bool {
        let w = self.cfg.issue_width;
        if self.rob.len() as i64 + w > self.cfg.rb_width {
            return true;
        }
        if self.cfg.load_buffer_size.is_some() || self.cfg.store_buffer_size.is_some() {
            let (mut l, mut s) = (self.regs.n_loads, self.regs.n_stores);
            let cfg = self.cfg;
            let fits = |l: i64, s: i64| cfg.load_buffer_size.map_or(true, |n| l <= n) && cfg.store_buffer_size.map_or(true, |n| s <= n);
            // (most cycles are far from the limits)
            if !fits(l + w * self.prep.max_lam_loads, s + w * self.prep.max_lam_stores) {
                for &lam in self.idq.iter().take(w as usize) {
                    let c = &self.lams[lam as usize].counts;
                    l += c.loads as i64;
                    s += c.stores as i64;
                }
                if !fits(l, s) {
                    return true;
                }
            }
        }
        if self.regs.enabled {
            let r = &mut self.regs;
            let c = r.clock + 1;
            r.n_vec -= RegFiles::release(&mut r.vec_frees, c);
            r.n_gpr -= RegFiles::release(&mut r.gpr_frees, c);
            // (vecRegMap: a group in which no uop takes a vector register does not wait for one)
            if self.cfg.vec_reg_file_size.is_some_and(|s| r.n_vec + w > s) && (!self.cfg.vec_reg_map || self.group_takes_vec()) {
                return true;
            }
            let r = &self.regs;
            if self.cfg.gpr_reg_file_size.is_some_and(|s| r.n_gpr + w > s) {
                return true;
            }
        }
        false
    }

    /// `vecRegMap`: whether one of the next uops takes a vector register
    fn group_takes_vec(&self) -> bool {
        self.idq.iter().take(self.cfg.issue_width as usize).any(|&lam| self.lams[lam as usize].counts.takes_vec)
    }

    /// whether all uops in the reorder buffer have their results (`retireDelay` does not hold up a serializing instruction)
    pub(crate) fn rob_is_executed(&self, clock: i64) -> bool {
        self.rob.is_empty()
            || self.cfg.retire_delay != 0
                && self.rob.iter().all(|&f| self.fused[f as usize].of(&self.uops).iter().all(|u| u.executed < clock as f64))
    }

    /// `storeForwardFailCommit`, `storeWriteBuffer`: a fused uop with stores retires
    #[inline(never)]
    fn stores_retire(&mut self, clock: i64, fused: u32) {
        for u in self.fused[fused as usize].unfused_uops() {
            let uop = &self.uops[u as usize];
            if !self.prep.props[uop.prop as usize].has(pf::STORE_DATA) {
                continue;
            }
            // (once for each store, which may have several store-data uops)
            let sbe = uop.store_buffer_entry;
            if self.cfg.store_write_buffer.is_some() {
                if self.rn.sbes[sbe as usize].buffer_entry == NONE {
                    self.enter_write_buffer(clock, sbe);
                }
            } else if self.rn.sbes[sbe as usize].written == super::UNSET {
                self.write_store(clock - self.cfg.retire_delay, sbe);
            }
        }
    }

    /// `ReorderBuffer.cycle`
    fn rob_cycle(&mut self, clock: i64, new_uops: &[u32]) {
        self.regs.clock = clock;
        // retireUops
        let mut n_retired_in_same_cycle = 0;
        let executed_before = (clock - self.cfg.retire_delay) as f64;
        for _ in 0..self.cfg.retire_width {
            let Some(&fused) = self.rob.front() else { break };
            let all_executed = self.fused[fused as usize].of(&self.uops).iter().all(|u| u.executed < executed_before);
            if all_executed {
                self.rob.pop_front();
                let holds = self.fused[fused as usize].holds;
                self.regs.n_loads -= holds.loads as i64;
                self.regs.n_stores -= holds.stores as i64;
                self.retire_queue.push_back(fused);
                self.fused[fused as usize].retired = clock;
                self.fused[fused as usize].retire_idx = n_retired_in_same_cycle;
                n_retired_in_same_cycle += 1;
                if holds.stores != 0 && (self.cfg.store_forward_fail_commit.is_some() || self.cfg.store_write_buffer.is_some()) {
                    self.stores_retire(clock, fused);
                }
                if self.regs.enabled {
                    // (the kinds counted when the uop was issued: eliminated and the properties do not change after that)
                    let n_vec = if self.cfg.vec_reg_map && holds.vec != 0 { self.regs.retire_vec(fused) } else { holds.vec as i64 };
                    if n_vec != 0 {
                        RegFiles::schedule(&mut self.regs.vec_frees, clock + 1 + self.cfg.vec_reg_free_delay, n_vec);
                    }
                    if holds.gpr != 0 {
                        RegFiles::schedule(&mut self.regs.gpr_frees, clock + 1 + self.cfg.gpr_reg_free_delay, 1);
                    }
                }
            } else {
                break;
            }
        }
        // addUops
        for &fused in new_uops {
            self.rob.push_back(fused);
            let range = self.fused[fused as usize].unfused_uops();
            let mut any_eliminated = false;
            for u in range.clone() {
                let uop = &mut self.uops[u as usize];
                any_eliminated |= uop.eliminated;
                if !self.prep.props[uop.prop as usize].has(pf::HAS_PORTS) || uop.eliminated {
                    uop.executed = clock as f64;
                }
            }
            if any_eliminated {
                self.fused[fused as usize].holds = self.prep.fused_holds(&self.uops[range.start as usize..range.end as usize]);
            }
            let holds = self.fused[fused as usize].holds;
            self.regs.n_loads += holds.loads as i64;
            self.regs.n_stores += holds.stores as i64;
            if !self.cfg.vec_reg_map {
                self.regs.n_vec += holds.vec as i64;
            } else if holds.vec != 0 {
                for u in range {
                    let uop = &self.uops[u as usize];
                    self.regs.rename_vec(fused, self.prep.props[uop.prop as usize].vreg, uop.eliminated);
                }
            }
            self.regs.n_gpr += holds.gpr as i64;
        }
    }
}
