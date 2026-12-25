//! `Prep::new`: builds the tables of [`Prep`], instruction by instruction. [`Builder`] owns the tables while they grow. The properties of the
//! uops are made in [`super::uop_props`], the attributes of the instructions in [`super::instr_info`].

use super::classes::vr;
use super::{inf, pf, InKey, InstrInfo, Key, Keys, MemAddrInfo, OutKey, PortList, Prep, PropInfo};
use super::{CL_AES, CL_FLOGIC, CL_FMUL, CL_IMUL, CL_INT, KEY_NONE, NONE, NO_WB, RES_DIV};
use crate::config::{UArch, UArchConfig};
use crate::decoded::MemAddr;
use crate::model::{Instr, InstrList, TpKey, UopProperties};
use crate::sim::{idx, FxHashMap, SimError};
use crate::substr::has;

pub(super) fn invalid(msg: impl Into<String>) -> SimError {
    SimError::InvalidInput(msg.into())
}

/// The tables of [`Prep`] while they grow, and what all instructions need. The numbers of the keys and the indices into the lists follow
/// from the order in which the entries are added.
pub(super) struct Builder<'a> {
    pub list: &'a InstrList,
    pub config: &'a UArchConfig,
    pub prep: Prep,
    /// the key of RSP
    pub rsp: Key,
    /// whether the code stores something (`vecStoreBudget` has no effect without a store)
    pub has_store: bool,
    /// whether the code uses 512-bit registers (`accessBudget`)
    pub wide_code: bool,
    /// the stack-sync uops of all instructions have the same ports and operands
    pub stack_sync: StackSyncUop,
    /// throughput key -> index into `blockedResources`
    tp_res: FxHashMap<&'a TpKey, usize>,
}

/// the ports of a uop
#[derive(Clone, Copy)]
pub(super) struct PortSet {
    /// index of the first one in `Prep::port_lists`
    pub start: u32,
    pub n: u8,
    pub mask: u32,
    /// the first one (0 if there is none)
    pub first: u8,
    pub list: PortList,
}

/// `UopProperties(instr, ALUPorts, [RSP], [RSP], {RSP: 1}, isFirstUopOfInstr=True)`: its ports, and its entries in `Prep::in_key_list` and
/// `Prep::out_key_list`
pub(super) struct StackSyncUop {
    pub ports: PortSet,
    pub in_key: u32,
    pub out_key: u32,
}

/// the instruction whose entries are being added
pub(super) struct Current<'a> {
    pub instr: &'a Instr,
    /// its number
    pub ii: usize,
    /// index into `blockedResources` of its throughput key
    pub tp_res: usize,
}

/// where the properties of an instruction are in `Prep::props`
pub(super) struct PropRanges {
    pub first: u32,
    pub first_merge: u32,
    pub stack_sync: u32,
}

impl Prep {
    pub fn new(list: &InstrList, config: &UArchConfig, uarch: &UArch) -> Result<Prep, SimError> {
        let mut b = Builder::new(list, config, uarch)?;
        for (ii, instr) in list.instrs.iter().enumerate() {
            let cur = Current { instr, ii, tp_res: b.throughput_resource(&instr.tp_key) };
            let props = b.add_props(&cur)?;
            let grouping = b.add_grouping(instr);
            let info = b.instr_info(&cur, props, grouping)?;
            b.prep.info.push(info);
        }
        Ok(b.finish())
    }

    /// no instruction yet, for a CPU with the ports `all_ports`
    fn empty(list: &InstrList, config: &UArchConfig, all_ports: &[String]) -> Result<Prep, SimError> {
        let mut ports = Vec::new();
        let mut port_idx = [u8::MAX; 256];
        let mut port_hex = Vec::new();
        for (i, p) in all_ports.iter().enumerate() {
            if p.len() != 1 || i >= 32 {
                return Err(invalid("port names must be single characters"));
            }
            let c = p.as_bytes()[0];
            ports.push(c);
            port_idx[c as usize] = i as u8;
            port_hex.push((c as char).to_digit(16).map_or(-1, |d| d as i64));
        }
        let mask_of = |names: &[u8]| (0..ports.len()).filter(|&p| names.contains(&ports[p])).fold(0u32, |m, p| m | 1 << p);
        // blockedResources: 'div', 'port' + p, 'storeCommit', and the TP keys
        let store_commit_res = 1 + ports.len();
        Ok(Prep {
            p015: mask_of(b"015"),
            p0_mask: mask_of(b"0"),
            p01_mask: mask_of(b"01"),
            mem_ops_mask: if config.mem_ops_per_group != 0 { mask_of(config.load_ports.as_bytes()) } else { 0 },
            fp_scheduler_mask: if config.fp_scheduler_size != 0 { mask_of(config.fp_scheduler_ports.as_bytes()) } else { 0 },
            split_load_allocates_reg: config.split_load_allocates_reg,
            internal_uop_allocates_reg: config.internal_uop_allocates_reg,
            ports,
            port_idx,
            port_hex,
            n_operands: list.operands.len(),
            n_resources: 1 + store_commit_res,
            store_commit_res,
            store_commit_cycles: list.instrs.iter().map(|i| i.store_commit_cycles).find(|&c| c != 0.0).unwrap_or(0.0),
            tp_key_blocks_port: false,
            // the tables that grow with the instructions
            keys: Keys::new(),
            props: Vec::new(),
            info: Vec::new(),
            port_lists: Vec::new(),
            in_key_list: Vec::new(),
            out_key_list: Vec::new(),
            in_reg_list: Vec::new(),
            out_reg_list: Vec::new(),
            mem_addrs: Vec::new(),
            group_lams: Vec::new(),
            group_fused: Vec::new(),
            // what `Builder::finish` finds in the tables
            uses_budget: false,
            uses_activity: false,
            max_gpr_in: 0,
            any_microcode_dispatch: false,
            any_elim_candidate: false,
            max_lam_loads: 0,
            max_lam_stores: 0,
            tmpl_uops: Vec::new(),
            tmpl_fused: Vec::new(),
            tmpl_lams: Vec::new(),
        })
    }
}

impl<'a> Builder<'a> {
    fn new(list: &'a InstrList, config: &'a UArchConfig, uarch: &UArch) -> Result<Builder<'a>, SimError> {
        let all_ports = uarch.all_ports.get(&config.name).ok_or_else(|| invalid("no ports for this configuration"))?;
        let alu_ports = uarch.alu_ports.get(&config.name).ok_or_else(|| invalid("no ALU ports for this configuration"))?;
        check_parameters(config, alu_ports)?;
        let mut prep = Prep::empty(list, config, all_ports)?;
        let rsp = prep.keys.intern("RSP");
        let ports = prep.add_ports(alu_ports)?;
        let stack_sync = StackSyncUop { ports, in_key: idx(prep.in_key_list.len()), out_key: idx(prep.out_key_list.len()) };
        prep.in_key_list.push(InKey { op: NONE, is_pseudo: false, key: rsp });
        prep.out_key_list.push(OutKey { op: NONE, is_pseudo: false, key: rsp, is_reg: true, lat: 1 });
        Ok(Builder {
            list,
            config,
            prep,
            rsp,
            has_store: list.instrs.iter().any(|i| i.uop_properties_list.iter().any(|p| p.is_store_data_uop)),
            wide_code: !config.access_budget.is_empty() && list.instrs.iter().any(|i| has(&i.instr_str, "ZMM")),
            stack_sync,
            tp_res: FxHashMap::default(),
        })
    }

    /// index into `blockedResources` of the throughput key `key`: instructions with the same key share it
    fn throughput_resource(&mut self, key: &'a TpKey) -> usize {
        if let Some(&res) = self.tp_res.get(key) {
            return res;
        }
        let res = self.named_resource(key).unwrap_or(1 + self.prep.store_commit_res + self.tp_res.len());
        self.tp_res.insert(key, res);
        self.prep.n_resources = self.prep.n_resources.max(res + 1);
        res
    }

    /// blockedResources also holds 'div', 'port' + p and 'storeCommit': a key of sharedThroughputKeys with one of these names is that
    /// resource (an instruction string never is)
    fn named_resource(&mut self, key: &TpKey) -> Option<usize> {
        let TpKey::InstrStr(s) = key else { return None };
        if s == "div" {
            return Some(RES_DIV);
        }
        if s == "storeCommit" {
            return Some(self.prep.store_commit_res);
        }
        let port = s.strip_prefix("port").filter(|p| p.len() == 1)?.as_bytes()[0];
        let i = self.prep.ports.iter().position(|&c| c == port)?;
        self.prep.tp_key_blocks_port = true;
        Some(1 + i)
    }

    /// adds an address expression; returns its index
    pub fn add_mem_addr(&mut self, ii: usize, m: &MemAddr) -> u32 {
        let keys = &mut self.prep.keys;
        let info = MemAddrInfo {
            base: m.base.as_deref().map(|r| keys.reg(r)),
            index: m.index.as_deref().map(|r| keys.reg(r)),
            scale: m.scale,
            disp: self.list.displacement(ii, m),
        };
        self.prep.mem_addrs.push(info);
        idx(self.prep.mem_addrs.len()) - 1
    }

    /// adds the grouping of the uops of an instruction; returns `InstrInfo::grouping`
    fn add_grouping(&mut self, instr: &Instr) -> (u32, u32, u32) {
        let (group_lams, group_fused) = (&mut self.prep.group_lams, &mut self.prep.group_fused);
        let (lam_start, fused_start) = (idx(group_lams.len()), idx(group_fused.len()));
        if !instr.uop_properties_list.is_empty() {
            compute_uop_grouping(instr, &instr.uop_properties_list, self.config, group_fused, group_lams);
        }
        (lam_start, idx(group_lams.len()) - lam_start, fused_start)
    }

    /// the attributes that depend on the finished tables of the properties and instructions, and the templates of the instances
    fn finish(self) -> Prep {
        let (config, mut prep) = (self.config, self.prep);
        set_bypass(&mut prep.props, &prep.info, &prep.in_key_list, &prep.keys, config);
        prep.max_gpr_in = prep.props.iter().map(|p| prep.n_gpr_in(p)).max().unwrap_or(0);
        // (if no uop waits for an account, the budget changes nothing, except with gprReadPorts: the budget's order of the ports then
        // decides whose registers are read)
        prep.uses_budget = config.vec_mem_budget != 0
            && (config.gpr_read_ports != 0 || prep.props.iter().any(|p| p.budget.waits_for.is_some() || p.budget128.1));
        prep.uses_activity = prep.props.iter().any(|p| p.activity != [0, 0]);
        prep.any_microcode_dispatch = prep.info.iter().any(|i| i.microcode_dispatch.0 > 0);
        prep.any_elim_candidate = prep.props.iter().any(|p| p.has(pf::ELIM_CANDIDATE));
        for i in 0..prep.props.len() {
            let p = &prep.props[i];
            let on_fp2 = p.n_ports == 1 && prep.ports[p.port0 as usize] == b'm';
            let no_fp_entry = config.gpr_to_vec_no_fp_entry && on_fp2 && prep.info[p.instr as usize].gpr_to_vec;
            let no_result = !config.queue_binding.is_empty() && prep.is_unqueued(p, 0);
            let p = &mut prep.props[i];
            p.no_fp_entry = no_fp_entry;
            if no_result {
                (p.wb_lat, p.wb_gpr_lat) = (NO_WB, NO_WB);
            }
        }
        prep.build_templates();
        prep
    }
}

impl Prep {
    /// the index of a port
    pub(super) fn port_of(&self, p: &str) -> Result<u8, SimError> {
        let i = if p.len() == 1 { self.port_idx[p.as_bytes()[0] as usize] } else { u8::MAX };
        if i == u8::MAX {
            Err(invalid(format!("unknown port {p}")))
        } else {
            Ok(i)
        }
    }

    /// adds the ports of a uop to `port_lists`
    pub(super) fn add_ports<S: AsRef<str>>(&mut self, names: &[S]) -> Result<PortSet, SimError> {
        let start = idx(self.port_lists.len());
        let mut mask = 0u32;
        for port in names {
            let i = self.port_of(port.as_ref())?;
            self.port_lists.push(i);
            mask |= 1 << i;
        }
        let n = u8::try_from(names.len()).map_err(|_| invalid("too many ports"))?;
        let first = self.port_lists.get(start as usize).copied().unwrap_or(0);
        Ok(PortSet { start, n, mask, first, list: port_list_of(names) })
    }

    /// the number of general-purpose registers that a uop reads
    fn n_gpr_in(&self, p: &PropInfo) -> i64 {
        let inputs = &self.in_key_list[p.in_keys.0 as usize..(p.in_keys.0 + p.in_keys.1) as usize];
        inputs.iter().filter(|k| self.keys.info[k.key as usize].is_gpr).count() as i64
    }
}

/// `possiblePorts == [...]` tests
fn port_list_of<S: AsRef<str>>(names: &[S]) -> PortList {
    let eq = |l: &[&str]| names.len() == l.len() && names.iter().zip(l).all(|(a, b)| a.as_ref() == *b);
    if eq(&["2", "3"]) {
        PortList::P23
    } else if eq(&["4", "9"]) {
        PortList::P49
    } else if eq(&["7", "8"]) {
        PortList::P78
    } else if eq(&["0", "1", "5"]) {
        PortList::P015
    } else {
        PortList::Other
    }
}

/// the combinations of parameters that the simulator cannot run
fn check_parameters(c: &UArchConfig, alu_ports: &[impl AsRef<str>]) -> Result<(), SimError> {
    if !c.queue_binding.is_empty() {
        if c.queue_binding.len() != 3 || !(0..8).contains(&c.queue_binding[0]) {
            return Err(invalid("queueBinding needs three values, the first one from 0 to 7"));
        }
        let has_queue = |p: &str| c.scheduler_queues.iter().any(|q| q.0.contains(p));
        if c.scheduler_queues.len() != 4 || !alu_ports.iter().all(|p| has_queue(p.as_ref())) || !c.load_ports.chars().all(|p| has_queue(p.encode_utf8(&mut [0; 4]))) {
            return Err(invalid("queueBinding needs four schedulerQueues with all ALU and load ports"));
        }
    }
    // (the registers with a name keep theirs: 16, and the 8 MMX registers when they were written)
    if c.vec_reg_map && c.vec_reg_file_size.is_some_and(|n| n < 24 + c.issue_width) {
        return Err(invalid("vecRegMap needs a vecRegFileSize of at least 24 + issueWidth"));
    }
    Ok(())
}

/// `computeUopGrouping`. The uops of a fused-domain uop and the fused-domain uops of a laminated-domain uop are consecutive, so
/// the grouping is described by sizes: appends the number of uops of each fused-domain uop to `fused_sizes`, and the number of
/// fused-domain uops of each laminated-domain uop to `lam_sizes`.
fn compute_uop_grouping(instr: &Instr, props: &[UopProperties], config: &UArchConfig, fused_sizes: &mut Vec<u32>, lam_sizes: &mut Vec<u32>) {
    let is_fusible = |p: &UopProperties| match &p.possible_ports {
        Some(ports) => ports.iter().any(|p| config.fusible_ports.contains(&**p)),
        None => false,
    };
    let n = props.len();
    // the fused-domain uops: (first uop, number of uops)
    let mut fused: Vec<(usize, usize)> = Vec::new();
    let mut next = 0; // the front of `unfusedDomainUops`
    for i in 0..(instr.retire_slots - 1).max(0) {
        if next == n {
            break;
        }
        let uop = next;
        next += 1;
        if is_fusible(&props[uop]) && (n - next) as i64 >= instr.retire_slots - i {
            next += 1;
            fused.push((uop, 2));
        } else {
            fused.push((uop, 1));
        }
    }
    fused.push((next, n - next));

    let n_laminated = (instr.uops_mite + instr.uops_ms).min(fused.len() as i64);
    let mut pos = 0; // the front of `fusedDomainUops`
    for i in 0..(n_laminated - 1).max(0) {
        let f = fused[pos];
        pos += 1;
        if f.1 == 1 && is_fusible(&props[f.0]) && (fused.len() - pos) as i64 >= n_laminated - i {
            pos += 1;
            lam_sizes.push(2);
        } else {
            lam_sizes.push(1);
        }
    }
    lam_sizes.push((fused.len() - pos) as u32);
    fused_sizes.extend(fused.iter().map(|f| f.1 as u32));
}

/// sets `PropInfo::bypass`: false only if no bypass delay can apply to the uop, whatever wrote its inputs
fn set_bypass(props: &mut [PropInfo], info: &[InstrInfo], in_key_list: &[InKey], keys: &Keys, cfg: &UArchConfig) {
    let fast_add = cfg.fast_add_bypass_delay.is_some_and(|d| d != 0);
    for p in props {
        let i = &info[p.instr as usize];
        let store_data = p.has(pf::STORE_DATA);
        let reads_vec = || {
            in_key_list[p.in_keys.0 as usize..(p.in_keys.0 + p.in_keys.1) as usize]
                .iter()
                .any(|k| k.key == KEY_NONE || keys.info[k.key as usize].has_mm)
        };
        p.bypass = cfg.sha_src_bypass_delay != 0 && i.has(inf::SHA1RNDS4)
            || cfg.vec_bypass_costs.is_some() && i.vec_class.1 != vr::NONE
            || !store_data
                && (cfg.domain_bypass_delay != 0 && i.flags & inf::DOMAINS != 0
                    || !cfg.domain_bypass_delay_map.is_empty() && i.map_domain != 0
                    || cfg.cluster_bypass_delay != 0
                        && !p.has(pf::LOAD)
                        && matches!(i.cluster, CL_IMUL | CL_FMUL | CL_INT | CL_FLOGIC | CL_AES)
                    || cfg.aes_bypass_delay != 0 && i.has(inf::VEC_OP)
                    || fast_add && !i.has(inf::FAST_ADD) && reads_vec());
    }
}
