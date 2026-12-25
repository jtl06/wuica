//! What the name of an instruction or of a register says: `instrStr` tests of the Python code (domains, units and classes of vector
//! instructions, kinds of loads and shifts, register files). They run once per instruction, before the simulation.

use super::{inf, pf, FIRST_MMX, NO_VREG};
use crate::substr::has;

/// the first word of an instruction string, without a leading V and without what follows an underscore
pub(super) fn bare_mnemonic(instr_str: &str) -> &str {
    let m = instr_str.split(' ').next().unwrap_or("");
    m.strip_prefix('V').unwrap_or(m).split('_').next().unwrap_or("")
}

/// the first word of a uops.info string ends with ' ' or '_' (e.g. 'SHL (R64, I8)', 'SHL_D1 (R64, 1)')
pub(super) fn mnemonic_is(s: &str, m: &str) -> bool {
    s.strip_prefix(m).map_or(false, |r| r.starts_with(' ') || r.starts_with('_'))
}

/// whether the instruction string without a leading V begins with one of `prefixes`
pub(super) fn starts_with_one_of(instr_str: &str, prefixes: &[impl AsRef<str>]) -> bool {
    let s = instr_str.strip_prefix('V').unwrap_or(instr_str);
    prefixes.iter().any(|p| s.starts_with(p.as_ref()))
}

/// whether a MOV from memory writes an 8- or 16-bit register
pub(super) fn is_narrow_load(s: &str) -> bool {
    s.contains("R8") || s.contains("R16")
}

/// `re.match(r'^(SHL|SHR|SAR|SAL|ROL|ROR|SHLX|SHRX|SARX|RORX)[ _]', instrStr)`
pub(super) fn is_folded_shift(s: &str) -> bool {
    ["SHL", "SHR", "SAR", "SAL", "ROL", "ROR", "SHLX", "SHRX", "SARX", "RORX"].iter().any(|m| mnemonic_is(s, m))
}

/// whether a load of the instruction can get some bytes from a store and the others from the cache (`storeForwardPartialDelay`):
/// [`pf::PARTIAL_GPR`], [`pf::PARTIAL_XMM`] or 0
pub(super) fn partial_forward_kind(s: &str) -> u32 {
    match crate::x64::mem_width(s) {
        Some(128) if has(s, "XMM") && !has(s, "YMM") && !has(s, "ZMM") => pf::PARTIAL_XMM,
        // (F and K: x87 and mask registers)
        Some(16..=64) if !has(s, "MM") && !["MOVSX", "F", "K"].iter().any(|p| s.starts_with(p)) => pf::PARTIAL_GPR,
        _ => 0,
    }
}

/// the [`pf`] bits that the string of an instruction gives to all its properties
pub(super) fn string_flags(instr_str: &str) -> u32 {
    let mut f = partial_forward_kind(instr_str);
    if is_fma(instr_str) {
        f |= pf::FMA;
    }
    if has(instr_str, "M256") {
        f |= pf::M256;
    }
    if is_folded_shift(instr_str) {
        f |= pf::FOLD_SHIFT;
    }
    f
}

/// The register file that an output register operand counts toward (`ReorderBuffer.addUops`): [`pf::WRITES_VEC`] if `'MM' in reg`
/// (also TMM), else [`pf::WRITES_GPR`] unless the name starts with K, ST or TMM or is RFLAGS, RIP, MXCSR or an x87 control
/// register; the tests on the names are those of the reference, literally.
pub(crate) fn reg_file_kind(reg: &str) -> u32 {
    if has(reg, "MM") {
        pf::WRITES_VEC
    } else if !(reg.starts_with('K') || reg.starts_with("ST") || reg.starts_with("TMM"))
        && !matches!(reg, "RFLAGS" | "RIP" | "MXCSR" | "X87CONTROL" | "X87STATUS" | "X87TAG")
    {
        pf::WRITES_GPR
    } else {
        0
    }
}

/// the number of an XMM, YMM or ZMM register; those behind [`FIRST_MMX`] are the MMX registers, which have names of their own
pub(super) fn vec_reg_number(reg: &str) -> u8 {
    let number = |s: &str| s.parse().ok();
    match (reg.strip_prefix("MM"), reg.get(1..3)) {
        (Some(n), _) => number(n).map(|n: u8| FIRST_MMX + n),
        (None, Some("MM")) => reg.get(3..).and_then(number),
        _ => None,
    }
    .unwrap_or(NO_VREG)
}

/// `isScalarVecMove`: MOVSS/MOVSD (legacy or VEX) between vector registers (the first word without one leading 'V', without the
/// suffix of an encoding variant; no memory operand)
pub(crate) fn is_scalar_vec_move(instr_str: &str) -> bool {
    let m = instr_str.split(' ').next().unwrap_or("");
    let m = m.strip_prefix('V').unwrap_or(m);
    matches!(m.split('_').next().unwrap_or(""), "MOVSS" | "MOVSD") && !(has(instr_str, "(M") || has(instr_str, ", M"))
}

/// `instrStr.upper().startswith(('VFM', 'VFNM'))`: an FMA uop for `wbFmaOnly`
pub(crate) fn is_fma(instr_str: &str) -> bool {
    let upper = instr_str.to_uppercase();
    upper.starts_with("VFM") || upper.starts_with("VFNM")
}

/// the width of the elements that a scatter (VPSCATTERDD, VSCATTERQPD, ...) writes
pub(super) fn scatter_element_width(instr_str: &str) -> i64 {
    let m = bare_mnemonic(instr_str);
    if m.ends_with("PS") || m.ends_with("DD") || m.ends_with("QD") { 32 } else { 64 }
}

/// `BUDGET_OP_RE`: operations of [`super::costs::budget_cost`]'s class whose latency in the tables is above 1: tests and moves of masks to
/// general-purpose registers, and single-source operations whose memory form has only an upper bound in the data
pub(crate) fn is_budget_op(instr_str: &str) -> bool {
    const OPS: [&str; 17] = [
        "VPABSB", "VPABSW", "VPABSD", "VPSHUFD", "VPSHUFHW", "VPSHUFLW", "VPERMILPS", "VPERMILPD", "VMOVSHDUP", "VMOVSLDUP", "VMOVDDUP", "VPTEST",
        "VTESTPS", "VTESTPD", "VPMOVMSKB", "VMOVMSKPS", "VMOVMSKPD",
    ];
    OPS.iter().any(|m| mnemonic_is(instr_str, m))
}

/// the [`inf`] bit of a domain name of `domainBypassDelayMap` (0: none)
pub(super) fn domain_bit(name: &str) -> u32 {
    match name {
        "int" => inf::DOMAIN_INT,
        "fp" => inf::DOMAIN_FP,
        "xlane" => inf::DOMAIN_XLANE,
        _ => 0,
    }
}

/// index of a single [`inf`] domain bit in [`super::InstrInfo::map_delay`]
#[inline]
pub(crate) fn domain_index(bit: u32) -> usize {
    match bit {
        inf::DOMAIN_INT => 0,
        inf::DOMAIN_FP => 1,
        _ => 2,
    }
}

/// `isAES`: `re.match(r'^V?AES(ENC|DEC)(LAST)?[ _]', instrStr)` (a string that starts with 'V' cannot also match without it)
pub(crate) fn is_aes(instr_str: &str) -> bool {
    let m = instr_str.strip_prefix('V').unwrap_or(instr_str);
    let Some(rest) = m.strip_prefix("AESENC").or_else(|| m.strip_prefix("AESDEC")) else { return false };
    let rest = rest.strip_prefix("LAST").unwrap_or(rest);
    rest.starts_with(' ') || rest.starts_with('_')
}

/// `isVecOp`: the instruction string names an XMM, YMM or ZMM operand
pub(crate) fn is_vec_op(instr_str: &str) -> bool {
    has(instr_str, "XMM") || has(instr_str, "YMM") || has(instr_str, "ZMM")
}

/// units of [`cluster`]
pub(crate) const CL_IMUL: u8 = 1;
pub(crate) const CL_FMUL: u8 = 2;
pub(crate) const CL_INT: u8 = 3;
pub(crate) const CL_FLOGIC: u8 = 4;
pub(crate) const CL_AES: u8 = 5;

/// The unit of a vector instruction for `clusterBypassDelay`: vector integer multiplications, FP operations of 4 cycles, 1-cycle
/// integer operations (also PSADBW and the VEX forms of BLENDVPS, BLENDVPD and PBLENDVB, which have three uops), 1-cycle FP operations
/// (logic and other blends, also PBLENDD, the legacy PBLENDVB and MOVSS/MOVSD between registers), AES
/// rounds (only as consumers); 0 for all others.
pub(crate) fn cluster(instr_str: &str) -> u8 {
    if !(has(instr_str, "XMM") || has(instr_str, "YMM")) {
        return 0;
    }
    let m = instr_str.split(' ').next().unwrap_or("");
    let m = m.strip_prefix('V').unwrap_or(m);
    let m = m.split('_').next().unwrap_or("");
    let fp = ["PS", "PD", "SS", "SD"].iter().any(|s| m.ends_with(s));
    let starts = |l: &[&str]| l.iter().any(|p| m.starts_with(p));
    if starts(&["PMUL", "PMADD"]) {
        CL_IMUL
    } else if starts(&["FMADD", "FMSUB", "FNMADD", "FNMSUB", "FMADDSUB", "FMSUBADD", "CVTDQ2PS", "CVTPS2DQ", "CVTTPS2DQ"])
        || fp && starts(&["MUL", "MAX", "MIN", "CMP", "DIV", "SQRT", "RCP", "RSQRT", "ROUND"])
    {
        CL_FMUL
    } else if instr_str.starts_with("VBLENDV") || instr_str.starts_with("VPBLENDVB") {
        CL_INT
    } else if fp && starts(&["AND", "OR", "XOR", "BLEND"]) || m == "PBLENDD" || m == "PBLENDVB" || is_scalar_vec_move(instr_str) {
        CL_FLOGIC
    } else if m == "PSLLDQ" || m == "PSRLDQ" || m == "PCMPGTQ" {
        0
    } else if starts(&["PAND", "POR", "PXOR", "PADD", "PSUB", "PCMPEQ", "PCMPGT", "PMIN", "PMAX", "PAVG", "PABS", "PSLL", "PSRL", "PSRA", "PSIGN", "PSADBW"])
        || m == "MOVQ" && instr_str.ends_with("(XMM, XMM)") {
        CL_INT
    } else if is_aes(instr_str) {
        CL_AES
    } else {
        0
    }
}

/// `isFastAdd`: `re.match(r'^V?(ADD|SUB)(PS|PD|SS|SD)[ _]', instrStr)` (a string that starts with 'V' cannot also match without it)
pub(crate) fn is_fast_add(instr_str: &str) -> bool {
    let m = instr_str.strip_prefix('V').unwrap_or(instr_str);
    let Some(rest) = m.strip_prefix("ADD").or_else(|| m.strip_prefix("SUB")) else { return false };
    ["PS", "PD", "SS", "SD"].iter().any(|t| rest.strip_prefix(t).is_some_and(|r| r.starts_with(' ') || r.starts_with('_')))
}

/// Shuffles, unpacks and immediate blends of floating-point vectors that are integer-domain operations on Zen 3 (mnemonics without a
/// leading V; `INT_DOMAIN_FP_SHUFFLES`). BLENDPD and the variable blends are floating-point operations.
const INT_DOMAIN_FP_SHUFFLES: [&str; 13] =
    ["SHUFPS", "SHUFPD", "UNPCKLPS", "UNPCKHPS", "UNPCKLPD", "UNPCKHPD", "BLENDPS", "MOVLHPS", "MOVHLPS", "MOVSHDUP", "MOVSLDUP", "MOVDDUP", "INSERTPS"];

/// `vectorDomain`: the domain of a vector instruction for the bypass delay (`domainBypassDelay`): XLANE for VPERM2I128/VPERM2F128,
/// INT for vector integer instructions (P..., VP...), for MOVQ between two vector registers and for the shuffles of floating-point
/// vectors in [`INT_DOMAIN_FP_SHUFFLES`]; FP for floating-point operations (...PS/PD/SS/SD, FMA) and for MOVSS/MOVSD between vector
/// registers (a merge into the destination); 0 for others (the other moves, broadcasts, extracts, inserts, conversions, and
/// instructions without XMM/YMM operands). The tests are the reference's, in its order.
pub(crate) fn vector_domain(instr_str: &str) -> u32 {
    if !(has(instr_str, "XMM") || has(instr_str, "YMM")) {
        return 0;
    }
    let m = instr_str.split(' ').next().unwrap_or("");
    let m = m.strip_prefix('V').unwrap_or(m);
    let name = m.split('_').next().unwrap_or(""); // without the suffix of an encoding variant (MOVQ_0F7E, VSHUFPS_EVEX)
    if m.starts_with("MOVQ") && instr_str.ends_with("(XMM, XMM)") {
        inf::DOMAIN_INT
    } else if INT_DOMAIN_FP_SHUFFLES.contains(&name) {
        inf::DOMAIN_INT
    } else if (name == "MOVSS" || name == "MOVSD") && !(has(instr_str, "(M") || has(instr_str, ", M")) {
        inf::DOMAIN_FP
    } else if ["MOV", "BROADCAST", "EXTRACT", "INSERT", "CVT"].iter().any(|p| m.starts_with(p)) {
        0
    } else if m.starts_with("PERM2") {
        inf::DOMAIN_XLANE
    } else if m.starts_with('P') {
        inf::DOMAIN_INT
    } else if ["PS", "PD", "SS", "SD"].iter().any(|s| m.ends_with(s)) || ["FMADD", "FMSUB", "FNMADD", "FNMSUB"].iter().any(|p| m.starts_with(p)) {
        inf::DOMAIN_FP
    } else {
        0
    }
}

/// where a vector value comes from: the columns of `vecBypassCosts`
pub(crate) mod vc {
    /// memory, or never written by the code
    pub const LOAD: u8 = 0;
    /// a shuffle, a move from a general-purpose register, or a uop of another kind that ran on port 5
    pub const OTHER: u8 = 1;
    /// integer arithmetic, shift or logic; also FP logic and blends that ran on port 0 or 1
    pub const INT: u8 = 2;
    /// the multiply-add unit: FP arithmetic, minimum, maximum, compare, conversion, division, square root, integer multiply, leading zeros
    pub const FMA: u8 = 3;
    /// AES round or GF2P8
    pub const AES: u8 = 4;
    /// zeroing idiom
    pub const ZERO: u8 = 5;
}

/// the uop that reads the value: the rows of `vecBypassCosts`
pub(crate) mod vr {
    /// integer, logic, shuffle and other uops on port 5, or that cannot use port 0
    pub const PORT5: u8 = 0;
    /// those that can use port 0, on port 0 or 1, except moves to general-purpose registers and tests
    pub const PORT01: u8 = 1;
    /// those that cannot use port 0, on port 1 (shuffles)
    pub const SHUFFLE1: u8 = 2;
    /// FP addition, subtraction, multiplication, fused multiply-add
    pub const FP_ADD_MUL: u8 = 3;
    /// other FP uops of the multiply-add unit, and those with integer operands and a latency of 4 (VPLZCNT, PHMINPOSUW)
    pub const FP_OTHER: u8 = 4;
    /// integer multiplies
    pub const INT_MUL: u8 = 5;
    pub const AES: u8 = 6;
    /// not a vector instruction
    pub const NONE: u8 = 255;
}

/// [`vc`] class of the result and [`vr`] row (PORT5 for all that depend on the port) of an instruction string
pub(crate) fn vec_class(instr_str: &str) -> (u8, u8) {
    if !is_vec_op(instr_str) {
        return (vc::LOAD, vr::NONE);
    }
    let m = bare_mnemonic(instr_str);
    let any = |l: &[&str]| l.iter().any(|p| m.starts_with(p));
    let fp_type = ["PS", "PD", "SS", "SD"].iter().any(|t| m.ends_with(t));
    if is_aes(instr_str) || any(&["GF2P8"]) {
        (vc::AES, vr::AES)
    } else if (fp_type && any(&["ADD", "SUB", "MUL", "HADD", "HSUB"])) || any(&["FMADD", "FMSUB", "FNMADD", "FNMSUB"]) {
        (vc::FMA, vr::FP_ADD_MUL)
    } else if (fp_type && any(&["DIV", "SQRT", "MIN", "MAX", "CMP", "ROUND", "RNDSCALE", "UCOMI", "COMI", "RCP", "RSQRT", "DP", "GET", "SCALEF", "FIXUPIMM", "RANGE", "REDUCE"]))
        || any(&["CVT", "PLZCNT", "PHMINPOS"])
    {
        (vc::FMA, vr::FP_OTHER)
    } else if any(&["PMUL", "PMADD", "PDP"]) && !m.starts_with("PMULTISHIFT") {
        (vc::FMA, vr::INT_MUL)
    } else if any(&[
        "PADD", "PSUB", "PAND", "POR", "PXOR", "PMIN", "PMAX", "PABS", "PAVG", "PSIGN", "PSAD", "PTERNLOG", "PROL", "PROR", "MOVDQ", "PCLMUL", "PHADD", "PHSUB", "PSHLD",
        "PSHRD",
    ]) || (m == "MOVQ" && !instr_str.contains("R64"))
        || (any(&["PSLL", "PSRL", "PSRA"]) && !m.ends_with("DQ"))
        || (any(&["PCMPEQ", "PCMPGT"]) && !m.ends_with("GTQ"))
    {
        (vc::INT, vr::PORT5)
    } else {
        (vc::OTHER, vr::PORT5)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Key, MemAddrInfo};
    use super::*;
    use std::io::{BufRead, BufReader};

    /// `vecBypassCosts`: the column of the result and the row of the uop
    #[test]
    fn classes_of_vector_uops() {
        for (s, class) in [
            ("VPADDD (YMM, YMM, YMM)", (vc::INT, vr::PORT5)),
            ("PSHUFB (XMM, XMM)", (vc::OTHER, vr::PORT5)),
            ("PSRLDQ (XMM, I8)", (vc::OTHER, vr::PORT5)),
            ("PCMPGTQ (XMM, XMM)", (vc::OTHER, vr::PORT5)),
            ("VANDPS (YMM, YMM, YMM)", (vc::OTHER, vr::PORT5)),
            ("MOVQ (XMM, XMM)", (vc::INT, vr::PORT5)),
            ("MOVQ (XMM, R64)", (vc::OTHER, vr::PORT5)),
            ("VFMADD231PS (YMM, YMM, YMM)", (vc::FMA, vr::FP_ADD_MUL)),
            ("ADDSD (XMM, XMM)", (vc::FMA, vr::FP_ADD_MUL)),
            ("CVTDQ2PS (XMM, XMM)", (vc::FMA, vr::FP_OTHER)),
            ("MINPS (XMM, XMM)", (vc::FMA, vr::FP_OTHER)),
            ("PMULLW (XMM, XMM)", (vc::FMA, vr::INT_MUL)),
            ("AESENC (XMM, XMM)", (vc::AES, vr::AES)),
            ("ADD (R64, R64)", (vc::LOAD, vr::NONE)),
        ] {
            assert_eq!(vec_class(s), class, "{s}");
        }
        assert_eq!(bare_mnemonic("VPUNPCKLBW (XMM, XMM, XMM)"), "PUNPCKLBW");
        assert_eq!(bare_mnemonic("MOV_89 (R64, R64)"), "MOV");
    }

    /// `clusterBypassDelay`
    #[test]
    fn units_of_the_cluster_bypass() {
        for (s, unit) in [
            ("PMULLW (XMM, XMM)", CL_IMUL),
            ("VPMADDWD (YMM, YMM, YMM)", CL_IMUL),
            ("VFNMADD213PD (YMM, YMM, YMM)", CL_FMUL),
            ("ROUNDSD (XMM, XMM, I8)", CL_FMUL),
            ("ADDPS (XMM, XMM)", 0),
            ("VPADDD (YMM, YMM, YMM)", CL_INT),
            ("VBLENDVPS (XMM, XMM, XMM, XMM)", CL_INT),
            ("PBLENDVB (XMM, XMM)", CL_FLOGIC),
            ("XORPS (XMM, XMM)", CL_FLOGIC),
            ("PSLLDQ (XMM, I8)", 0),
            ("PSLLQ (XMM, I8)", CL_INT),
            ("AESDEC (XMM, XMM)", CL_AES),
            ("IMUL (R64, R64)", 0),
        ] {
            assert_eq!(cluster(s), unit, "{s}");
        }
    }

    #[test]
    fn names_of_registers_and_instructions() {
        for (reg, number) in [("XMM0", 0), ("YMM15", 15), ("ZMM31", 31), ("MM1", 33), ("MM7", 39), ("RAX", NO_VREG), ("K1", NO_VREG)] {
            assert_eq!(vec_reg_number(reg), number, "{reg}");
        }
        // foldedDelayInstrs, gprToVecOnePerCycle
        assert!(starts_with_one_of("VMOVD (XMM, R32)", &["MOVQ ", "MOVD "]));
        assert!(!starts_with_one_of("MOVDQA (XMM, XMM)", &["MOVQ ", "MOVD "]));
    }

    /// `storeForwardPartialDelay`
    #[test]
    fn loads_that_a_narrower_store_can_serve_in_part() {
        for (s, kind) in [
            ("MOV (R64, M64)", pf::PARTIAL_GPR),
            ("MOVZX (R32, M16)", pf::PARTIAL_GPR),
            ("ADD (R32, M32)", pf::PARTIAL_GPR),
            ("MOVSX (R32, M16)", 0),
            ("MOVZX (R32, M8)", 0),
            ("MOVDQU (XMM, M128)", pf::PARTIAL_XMM),
            ("VMOVDQU (YMM, M256)", 0),
            ("MOVQ (XMM, M64)", 0),
            ("ADD (R64, R64)", 0),
        ] {
            assert_eq!(partial_forward_kind(s), kind, "{s}");
        }
    }

    /// `twoSlotIndexedMem`, `loadQueueHold`
    #[test]
    fn forms_of_loads() {
        assert!(is_narrow_load("MOV (R16, M16)") && is_narrow_load("MOV (R8l, M8)") && !is_narrow_load("MOV (R32, M32)"));
        let address = |base, index, scale, disp| MemAddrInfo { base, index, scale: Some(scale), disp: Some(disp) };
        let r: Option<Key> = Some(1);
        assert!(!address(r, None, 1, 8).is_complex());
        assert!(!address(r, r, 1, 0).is_complex());
        assert!(address(r, r, 1, 8).is_complex());
        assert!(address(None, r, 4, 0).is_complex());
    }

    /// `vector_domain` against the reference's `vectorDomain` for every instruction string of every instruction table
    /// (`tests/vector_domain.txt.gz`: the domain, a tab, the string; written by `tools/export_vector_domains.py`)
    #[test]
    fn vector_domain_is_the_reference_s_for_every_instruction_string() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vector_domain.txt.gz");
        let file = std::fs::File::open(path).expect("crates/wuica-core/tests/vector_domain.txt.gz");
        let mut count = [0usize; 4]; // none, int, fp, xlane
        let mut wrong = Vec::new();
        for line in BufReader::new(flate2::read::GzDecoder::new(file)).lines() {
            let line = line.unwrap();
            let (domain, instr_str) = line.split_once('\t').expect("domain, tab, instruction string");
            let (i, expected) = match domain {
                "-" => (0, 0),
                "int" => (1, inf::DOMAIN_INT),
                "fp" => (2, inf::DOMAIN_FP),
                "xlane" => (3, inf::DOMAIN_XLANE),
                other => panic!("unknown domain {other:?}"),
            };
            count[i] += 1;
            let got = vector_domain(instr_str);
            if got != expected {
                let name = |d: u32| [(inf::DOMAIN_INT, "int"), (inf::DOMAIN_FP, "fp"), (inf::DOMAIN_XLANE, "xlane")].iter().find(|x| x.0 == d).map_or("-", |x| x.1);
                wrong.push(format!("{instr_str}: {} (reference: {domain})", name(got)));
            }
        }
        println!("{} instruction strings: {} without a domain, {} int, {} fp, {} xlane", count.iter().sum::<usize>(), count[0], count[1], count[2], count[3]);
        assert!(wrong.is_empty(), "{} of {} strings differ:\n  {}", wrong.len(), count.iter().sum::<usize>(), wrong.join("\n  "));
        // the file is the whole list (15,990 strings in round 13), and every domain occurs in it
        assert!(count.iter().sum::<usize>() >= 15_990 && count.iter().all(|&n| n > 0), "{count:?}");
    }

    /// `is_aes`, `is_vec_op`, `is_scalar_vec_move` and `is_fma` against the reference's `isAES`, `isVecOp`, `isScalarVecMove` and its
    /// test for an FMA uop (`wbFmaOnly`) for every instruction string of every instruction table (`tests/instr_classes.txt.gz`: 'a'
    /// for an AES round, 'v' for a vector operation, 's' for a scalar move between vector registers, 'f' for an FMA, in this order,
    /// or '-', a tab, the string; written by `tools/export_instr_classes.py`)
    #[test]
    fn the_instruction_classes_are_the_reference_s_for_every_instruction_string() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/instr_classes.txt.gz");
        let file = std::fs::File::open(path).expect("crates/wuica-core/tests/instr_classes.txt.gz");
        let mut n = 0usize;
        let mut count = [0usize; 4]; // AES, vector, scalar move, FMA
        let mut wrong = Vec::new();
        for line in BufReader::new(flate2::read::GzDecoder::new(file)).lines() {
            let line = line.unwrap();
            let (class, instr_str) = line.split_once('\t').expect("class, tab, instruction string");
            assert!(class == "-" || (!class.is_empty() && class.chars().all(|c| "avsf".contains(c))), "unknown class {class:?}");
            let expected = ['a', 'v', 's', 'f'].map(|c| class.contains(c));
            let got = [is_aes(instr_str), is_vec_op(instr_str), is_scalar_vec_move(instr_str), is_fma(instr_str)];
            n += 1;
            for (k, &e) in expected.iter().enumerate() {
                count[k] += e as usize;
            }
            if got != expected {
                wrong.push(format!("{instr_str}: AES, vector, scalar move, FMA {got:?} (reference: {class})"));
            }
        }
        println!("{n} instruction strings: {} AES rounds, {} vector operations, {} scalar moves, {} FMAs", count[0], count[1], count[2], count[3]);
        assert!(wrong.is_empty(), "{} of {n} strings differ:\n  {}", wrong.len(), wrong.join("\n  "));
        // the file is the whole list (15,990 strings in rounds 14 and 15), with every class in it
        assert!(n >= 15_990 && count.iter().all(|&c| c > 0) && count[1] > count[0], "{n} {count:?}");
    }
}
