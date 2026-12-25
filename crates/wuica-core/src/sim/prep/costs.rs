//! What a uop takes from the accounts of the scheduler (`vecMemBudget`, `vecStoreBudget`, `fmaUnitBudget`, `accessBudget`) and for how long it
//! blocks the port of the integer divider.

use super::classes::{bare_mnemonic, is_budget_op, scatter_element_width, vc, vec_class};
use super::{pf, BudgetCost, NO_WB};
use crate::config::UArchConfig;
use crate::model::{Instr, UopProperties};
use crate::substr::has;

/// [`BudgetCost`] of a uop with the [`pf`] bits `flags` and the largest latency `lat` (NO_WB: none); `only_p015`: it has ports, all of
/// them among 0, 1 and 5
pub(super) fn budget_cost(config: &UArchConfig, instr_str: &str, flags: u32, div_cycles: i64, lat: i64, only_p015: bool) -> BudgetCost {
    if config.vec_mem_budget == 0 {
        return BudgetCost::default();
    }
    let (w, m) = (&config.vec_mem_weights, &config.mem_budget_weights);
    let wide = flags & pf::M256 != 0;
    let cost = |first: i64, second: i64, waits_for: Option<u8>| BudgetCost { cost: [first, second], waits_for };
    if flags & pf::LOAD != 0 {
        if wide { cost(w.0, m.0, Some(1)) } else { cost(w.1, 0, None) }
    } else if flags & pf::STORE_DATA != 0 {
        if wide { cost(w.2, m.1, Some(1)) } else { cost(w.3, 0, None) }
    } else if flags & pf::STORE_ADDR == 0
        && div_cycles == 0
        && has(instr_str, "YMM")
        && only_p015
        && ((if lat == NO_WB { 1 } else { lat }) <= 1 || is_budget_op(instr_str))
    {
        // isBudgetVecOp
        cost(100, 0, Some(0))
    } else {
        BudgetCost::default()
    }
}

/// what a uop takes from the accounts of `fmaUnitBudget` and `accessBudget`; `wide_code`: the code uses 512-bit registers
pub(super) fn activity_cost(cfg: &UArchConfig, instr_str: &str, access_width: impl Fn() -> Option<i64>, p: &UopProperties, wide_code: bool) -> [i64; 2] {
    let mut cost = [0, 0];
    let access = p.is_load_uop || p.is_store_data_uop;
    if let &[_, _, w] = &cfg.fma_unit_budget[..] {
        if access || (!p.is_store_address_uop && uses_fma_unit(instr_str, p)) {
            cost[0] = w;
        }
    }
    if access && !cfg.access_budget.is_empty() {
        if let Some(w) = cfg.access_weights.get(wide_code as usize) {
            // (a load counts by the widest vector register of its instruction, also when it reads fewer bytes, as a broadcast, VPMOVZX
            // or VINSERTI128 does; a store by what it writes, one element for a store of a scatter; a prefetch, which brings nothing to a register, has the smallest weight)
            let reg = [("ZMM", 512), ("YMM", 256), ("XMM", 128)].iter().find(|r| has(instr_str, r.0)).map_or(0, |r| r.1);
            let mem = if instr_str.starts_with("PREFETCH") { Some(8) } else { access_width() };
            let bits = match mem {
                Some(m) if p.is_load_uop => reg.max(m),
                Some(m) => m,
                None if p.is_store_data_uop && instr_str.contains("SCATTER") => scatter_element_width(instr_str),
                None if reg == 0 => 64,
                None => reg,
            };
            cost[1] = w[match bits {
                ..=32 => 0,
                ..=64 => 1,
                ..=128 => 2,
                ..=256 => 3,
                _ => 4,
            }];
        }
    }
    cost
}

/// `fmaUnitBudget`: a uop of the multiply-add unit (FP arithmetic, minimum, maximum, compare, conversion, integer multiply, VPLZCNT,
/// PHMINPOSUW), an AES round, GF2P8 or PCLMULQDQ. Not UCOMIS and COMIS, not the shuffles of these instructions, and no divide
fn uses_fma_unit(instr_str: &str, p: &UopProperties) -> bool {
    let m = bare_mnemonic(instr_str);
    if p.is_load_uop || p.is_store_data_uop || p.div_cycles != 0 || m.starts_with("UCOMI") || m.starts_with("COMI") {
        return false;
    }
    if m.starts_with("PCLMUL") {
        return true;
    }
    matches!(vec_class(instr_str).0, vc::FMA | vc::AES) && p.possible_ports.as_deref().unwrap_or(&[]).iter().any(|q| q == "0")
}

/// `vecStoreBudget`: the weight of a uop, and whether it waits for the account
pub(super) fn budget128(cfg: &UArchConfig, instr: &Instr, p: &UopProperties) -> (i64, bool) {
    let &[_, _, load, store, op1, op3, op4, _, op3_256, op4_256] = &cfg.vec_store_budget[..] else { return (0, false) };
    if p.is_load_uop {
        return (load, false);
    }
    if p.is_store_data_uop {
        return (store, false);
    }
    let s = &instr.instr_str;
    let ports = p.possible_ports.as_deref().unwrap_or(&[]);
    // (the 16-bit multipliers do not take part)
    if p.is_store_address_uop || p.div_cycles != 0 || !(s.contains("XMM") || s.contains("YMM")) || ports.is_empty()
        || ports.iter().any(|q| !["0", "1", "5"].contains(&&**q))
        || ["PMULL", "PMULH", "PMADD"].iter().any(|m| s.strip_prefix('V').unwrap_or(s).starts_with(m))
    {
        return (0, false);
    }
    let lat = p.latencies.iter().map(|&(_, l)| l).max().unwrap_or(1);
    // (256-bit operations with latency 1 use the accounts of vecMemBudget)
    match (s.contains("YMM"), lat) {
        (true, ..=1) => (0, false),
        (true, 2..=3) => (op3_256, op3_256 != 0),
        (true, _) => (op4_256, op4_256 != 0),
        (false, ..=1) => (op1, true),
        (false, 2..=3) => (op3, true),
        (false, _) => (op4, true),
    }
}

/// `intDividerPort`: the cycles for which a uop of the integer divider blocks its port (one for 8-bit and 16-bit divisors); 0 for all other uops
pub(super) fn int_div(cfg: &UArchConfig, instr_str: &str, div_cycles: i64) -> i64 {
    let Some(divisor) = instr_str.strip_prefix('I').unwrap_or(instr_str).strip_prefix("DIV (") else { return 0 };
    if div_cycles == 0 || cfg.int_divider_port.is_empty() {
        0
    } else if let &[small, r32, r64] = &cfg.int_divider_port_cycles_by_size[..] {
        // (1: the port is only taken in the cycle of the uop itself)
        let is = |sizes: &[&str]| sizes.iter().any(|p| divisor.starts_with(p));
        (if is(&["R8", "M8", "R16", "M16"]) { small } else if is(&["R32", "M32"]) { r32 } else { r64 }) + 1
    } else if ["R8", "M8", "R16", "M16"].iter().any(|p| divisor.starts_with(p)) {
        1
    } else {
        cfg.int_divider_port_cycles.max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::config_with;
    use crate::x64::mem_width;

    /// `intDividerPort`
    #[test]
    fn port_cycles_of_the_integer_divider() {
        let on = config_with(serde_json::json!({"intDividerPort": "1", "intDividerPortCycles": 2}));
        let off = config_with(serde_json::json!({}));
        for (s, div_cycles, cycles) in [
            ("DIV (R64)", 10, 2),
            ("IDIV (M32)", 6, 2),
            ("DIV (R16)", 6, 1),
            ("IDIV (M8)", 6, 1),
            ("DIV (R64)", 0, 0), // (a uop that does not use the divider)
            ("DIVPS (XMM, XMM)", 3, 0),
        ] {
            assert_eq!(int_div(&on, s, div_cycles), cycles, "{s}");
            assert_eq!(int_div(&off, s, div_cycles), 0, "{s}");
        }
        let by_size = config_with(serde_json::json!({"intDividerPort": "1", "intDividerPortCyclesBySize": [0, 1, 5]}));
        for (s, div_cycles, cycles) in [("DIV (R16)", 6, 1), ("IDIV (M32)", 6, 2), ("DIV (R64)", 10, 6), ("DIV (R64)", 0, 0)] {
            assert_eq!(int_div(&by_size, s, div_cycles), cycles, "{s}");
        }
    }

    /// a uop of the kind 'load', 'store' (its data) or another one, on port 0
    fn uop(kind: &str) -> UopProperties {
        UopProperties {
            possible_ports: Some(vec!["0".into()]),
            input_operands: Vec::new(),
            output_operands: Vec::new(),
            latencies: Vec::new(),
            div_cycles: 0,
            is_load_uop: kind == "load",
            forward_delay: 0,
            forward_fail_delay: 0,
            is_store_address_uop: false,
            mem_addr: None,
            is_store_data_uop: kind == "store",
            is_first_uop_of_instr: true,
            is_last_uop_of_instr: true,
            is_reg_merge_uop: false,
        }
    }

    /// `fmaUnitBudget`, `accessBudget`
    #[test]
    fn weights_of_uops_for_the_budgets() {
        let on = config_with(serde_json::json!({
            "fmaUnitBudget": [10, 100, 7], "accessBudget": [10, 100], "accessWeights": [[1, 2, 3, 4, 5], [6, 7, 8, 9, 10]]
        }));
        let off = config_with(serde_json::json!({}));
        for (s, kind, wide_code, cost) in [
            ("MOV (R64, M64)", "load", false, [7, 2]),
            ("MOVZX (R32, M16)", "load", false, [7, 1]),
            ("VMOVUPS (YMM, M256)", "load", false, [7, 4]),
            ("VMOVUPS (YMM, M256)", "load", true, [7, 9]),
            ("VPBROADCASTD (YMM, M32)", "load", false, [7, 4]), // (the register counts)
            ("PREFETCHT0 (M8)", "load", false, [7, 1]),
            ("MOVQ (M64, XMM)", "store", false, [7, 2]), // (the bytes count)
            ("VMOVUPS (M512, ZMM)", "store", true, [7, 10]),
            ("VFMADD231PS (YMM, YMM, YMM)", "", false, [7, 0]),
            ("ADD (R64, R64)", "", false, [0, 0]),
        ] {
            assert_eq!(activity_cost(&on, s, || mem_width(s), &uop(kind), wide_code), cost, "{s}");
            assert_eq!(activity_cost(&off, s, || mem_width(s), &uop(kind), wide_code), [0, 0], "{s}");
        }
    }

    /// `fmaUnitBudget`
    #[test]
    fn uops_of_the_multiply_add_unit() {
        for (s, uses) in [
            ("MULPS (XMM, XMM)", true),
            ("VPMULLW (YMM, YMM, YMM)", true),
            ("AESENC (XMM, XMM)", true),
            ("PCLMULQDQ (XMM, XMM, I8)", true),
            ("UCOMISD (XMM, XMM)", false),
            ("PADDD (XMM, XMM)", false),
            ("IMUL (R64, R64)", false),
        ] {
            assert_eq!(uses_fma_unit(s, &uop("")), uses, "{s}");
            assert!(!uses_fma_unit(s, &uop("load")), "{s}");
        }
        assert!(!uses_fma_unit("DIVPS (XMM, XMM)", &UopProperties { div_cycles: 3, ..uop("") }));
    }
}
