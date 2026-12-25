//! What a uop adds to the activity of the core (`activityWindow`), and for how long it blocks the port of the integer divider.

use super::classes::{bare_mnemonic, scatter_element_width, vc, vec_class};
use super::pf;
use crate::config::UArchConfig;
use crate::model::UopProperties;
use crate::substr::has;

/// `activityWindow`: what the dispatch of a uop costs, for the first and the second limit (a store address counts with its store data);
/// `wide_code`: the code uses 512-bit registers
pub(super) fn window_cost(cfg: &UArchConfig, instr_str: &str, flags: u32, access_width: impl Fn() -> Option<i64>, p: Option<&UopProperties>, wide_code: bool) -> [i64; 2] {
    if cfg.activity_window == 0 || flags & pf::STORE_ADDR != 0 && flags & pf::STORE_DATA == 0 {
        return [0, 0];
    }
    let kind = if flags & pf::LOAD != 0 { 0 } else if flags & pf::STORE_DATA != 0 { 1 } else { 2 };
    let unit = cfg.activity_units != 0 && (kind != 2 || p.is_some_and(|p| uses_fma_unit(instr_str, p)));
    let first = match cfg.access_weights.get(wide_code as usize) {
        Some(w) => p.map_or(0, |p| access_cost(w, instr_str, access_width, p)),
        None => {
            // (a load or store counts by its own width, as a broadcast reads less than it writes)
            let width = match kind {
                2 if has(instr_str, "YMM") => 0,
                2 if has(instr_str, "XMM") => 1,
                2 => 2,
                _ if flags & pf::M256 != 0 => 0,
                _ if has(instr_str, "XMM") || has(instr_str, "YMM") => 1,
                _ => 2,
            };
            cfg.activity_weights[kind][width]
        }
    };
    [first, unit as i64 * 1000]
}

/// whether an instruction raises the power license of the core: a 256-bit FP operation or integer multiplication. Not logic, shuffles, blends,
/// shifts, integer additions, AES, PSADBW, and the estimates RCP and RSQRT (measured with the counters `CORE_POWER.LICENSE_*`)
pub(super) fn raises_license(instr_str: &str) -> bool {
    const OPS: [&str; 19] = [
        "ADDP", "SUBP", "ADDSUBP", "HADDP", "HSUBP", "MULP", "DIVP", "SQRTP", "MAXP", "MINP", "CMPP", "DPP", "ROUNDP", "CVT", "FM", "FNM", "PMUL",
        "PMADD", "PDP",
    ];
    has(instr_str, "YMM") && instr_str.strip_prefix('V').is_some_and(|m| OPS.iter().any(|o| m.starts_with(o)))
}

/// `accessWeights`: the activity of a load or store by its width
fn access_cost(w: &[i64; 6], instr_str: &str, access_width: impl Fn() -> Option<i64>, p: &UopProperties) -> i64 {
    if !p.is_load_uop && !p.is_store_data_uop {
        return 0;
    }
    // (a load counts by the widest vector register of its instruction, also when it reads fewer bytes, as a broadcast, VPMOVZX
    // or VINSERTI128 does; a store by what it writes, one element for a store of a scatter; a prefetch, which brings nothing to a register,
    // as the narrowest one)
    let reg = [("ZMM", 512), ("YMM", 256), ("XMM", 128)].iter().find(|r| has(instr_str, r.0)).map_or(0, |r| r.1);
    let mem = if instr_str.starts_with("PREFETCH") { Some(8) } else { access_width() };
    let bits = match mem {
        Some(m) if p.is_load_uop => reg.max(m),
        Some(m) => m,
        None if p.is_store_data_uop && instr_str.contains("SCATTER") => scatter_element_width(instr_str),
        None if reg == 0 => 64,
        None => reg,
    };
    w[match bits {
        ..=32 => 0,
        ..=64 => 1,
        ..=128 => 2,
        ..=256 => 3,
        _ => 4,
    }]
}

/// `activityUnits`: a uop of the multiply-add unit (FP arithmetic, minimum, maximum, compare, conversion, integer multiply, VPLZCNT,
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

    /// `accessWeights`, `activityUnits`
    #[test]
    fn activity_of_accesses_and_units() {
        let weights = [[1, 2, 3, 4, 5, 0], [6, 7, 8, 9, 10, 0]];
        let on = config_with(serde_json::json!({"activityWindow": 128, "activityUnits": 4460, "accessWeights": weights}));
        let off = config_with(serde_json::json!({"activityUnits": 4460, "accessWeights": weights}));
        for (s, flags, kind, wide_code, cost) in [
            ("MOV (R64, M64)", pf::LOAD, "load", false, [2, 1000]),
            ("MOVZX (R32, M16)", pf::LOAD, "load", false, [1, 1000]),
            ("VMOVUPS (YMM, M256)", pf::LOAD, "load", false, [4, 1000]),
            ("VMOVUPS (YMM, M256)", pf::LOAD, "load", true, [9, 1000]),
            ("VPBROADCASTD (YMM, M32)", pf::LOAD, "load", false, [4, 1000]), // (the register counts)
            ("PREFETCHT0 (M8)", pf::LOAD, "load", false, [1, 1000]),
            ("MOVQ (M64, XMM)", pf::STORE_DATA, "store", false, [2, 1000]), // (the bytes count)
            ("VMOVUPS (M512, ZMM)", pf::STORE_DATA, "store", true, [10, 1000]),
            ("MOV (M64, R64)", pf::STORE_ADDR, "", false, [0, 0]),
            ("VFMADD231PS (YMM, YMM, YMM)", 0, "", false, [0, 1000]),
            ("ADD (R64, R64)", 0, "", false, [0, 0]),
        ] {
            assert_eq!(window_cost(&on, s, flags, || mem_width(s), Some(&uop(kind)), wide_code), cost, "{s}");
            assert_eq!(window_cost(&off, s, flags, || mem_width(s), Some(&uop(kind)), wide_code), [0, 0], "{s}");
        }
    }

    /// `activityWeights`
    #[test]
    fn activity_of_uops_by_their_kind() {
        let weights = [[1, 2, 3], [4, 5, 6], [7, 8, 9]];
        let on = config_with(serde_json::json!({"activityWindow": 72, "activityWeights": weights}));
        for (s, flags, cost) in [
            ("VMOVDQU (YMM, M256)", pf::LOAD | pf::M256, 1),
            ("VPBROADCASTD (YMM, M32)", pf::LOAD, 2), // (by its own width)
            ("MOV (R64, M64)", pf::LOAD, 3),
            ("VMOVDQU (M256, YMM)", pf::STORE_DATA | pf::M256, 4),
            ("MOV (M64, R64)", pf::STORE_DATA, 6),
            ("MOV (M64, R64)", pf::STORE_ADDR, 0),
            ("VPADDD (YMM, YMM, YMM)", 0, 7),
            ("PADDD (XMM, XMM)", 0, 8),
            ("ADD (R64, R64)", 0, 9),
        ] {
            assert_eq!(window_cost(&on, s, flags, || mem_width(s), None, false), [cost, 0], "{s}");
        }
    }

    /// as the counters `CORE_POWER.LICENSE_*` of an Alder Lake P-core show it
    #[test]
    fn instructions_that_raise_the_power_license() {
        for s in ["VMULPS (YMM, YMM, YMM)", "VFMADD213PS (YMM, YMM, YMM)", "VPMULLW (YMM, YMM, YMM)", "VCVTPS2PD (YMM, XMM)", "VPMADDUBSW (YMM, YMM, YMM)"] {
            assert!(raises_license(s), "{s}");
        }
        for s in ["VPADDD (YMM, YMM, YMM)", "VRCPPS (YMM, YMM)", "VPSADBW (YMM, YMM, YMM)", "VPMOVZXBW (YMM, XMM)", "VMULPS (XMM, XMM, XMM)", "VPHADDD (YMM, YMM, YMM)"] {
            assert!(!raises_license(s), "{s}");
        }
    }

    /// `activityUnits`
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
