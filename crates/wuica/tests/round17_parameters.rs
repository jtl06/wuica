//! The second and the third set of round-17 parameters and those of round 18: each one, alone (with the parameters that it needs), changes the throughput of a
//! short loop in the direction of its rule. No values are compared: those are in the case files and fixtures, which are made from the
//! reference. For the rules without a parameter, short loops whose prediction has to be near the measured value.
//! Needs `data/` (`tools/export_data.py`); the parameters are set here, whatever the exported configurations have.

use serde_json::Value;
use wuica::{Engine, Request};
use Change::{Faster, Slower};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Change {
    Faster,
    Slower,
}

/// (CPU, parameter, its value, the parameters that it needs, loop, what the parameter does to it)
#[rustfmt::skip]
const CASES: &[(&str, &str, &str, &str, &str, Change)] = &[
    ("ZEN3", "memOpsPerGroup", r#"3"#, r#"{}"#, "c5fe7f5e40488b14fe5b4c8d4c98084863c35b48ffc975e8", Slower),
    ("ZEN3", "aguGroupPort", r#""i""#, r#"{}"#, "5b5b5b5b48ffc975f7", Slower),
    ("ZEN3", "twoSlotIndexedMem", r#"true"#, r#"{}"#, "483b043e480fc8483b043e5348ffc975ef", Slower),
    ("ZEN3", "loadQueueSize", r#"44"#, r#"{"loadQueueHold": 9}"#, "5b5b5b48ffc975f8", Slower),
    ("ZEN3", "microcodeDispatch", r#"[[["SHLD (R", "SHRD (R"], 1, 1], [["BSF (R16, R", "BSF (R32, R", "BSF (R64, R", "CMPXCHG (R16", "CMPXCHG (R32", "CMPXCHG (R64"], 2, 0], [["BSR (R16, R", "BSR (R32, R", "BSR (R64, R"], 3, 0]]"#, r#"{}"#, "480fa4d8054d0fbdc148ffc975f2", Slower),
    ("ZEN3", "divCarriedRemainder", r#"[[["DIV (R64", "DIV (M64"], 9, 12], [["DIV (R32", "DIV (M32"], 3, 6]]"#, r#"{}"#, "41f7f348ffc975f8", Slower),
    ("ZEN3", "fpSchedulers", r#"[["kmo", 32], ["lnp", 32]]"#, r#"{}"#, "c4e27900d3c5f1fec2c4e27900d348ffc975ed", Slower),
    ("ZEN3", "storeForwardAppend", r#"true"#, r#"{}"#, "0fb6064809d04889064803b7000a000048ffc975eb", Slower),
    ("ADL-P", "storeForwardAppend", r#"true"#, r#"{}"#, "0fb6064809d04889064803b7000a000048ffc975eb", Slower),
    ("ADL-P", "portRankWindow", r#"2"#, r#"{}"#, "0f92c048ffc975f8", Slower),
    ("ADL-P", "portRankEliminated", r#"true"#, r#"{"portRankWindow": 2}"#, "4893430314a831c0430314a848f7dbc4e37538c20166480f7ec04893488b06f30f70e0b1430314a8c5a5c2c9115b48f7dbc4e37d39c8014883da0053488b06c5fe6f5e20430314a85b8914be66480f7ec0c4e2f5aad348ffc975a5", Slower),
    ("ADL-P", "splitLoadAllocatesReg", r#"true"#, r#"{"vecRegFileSize": 24}"#, "480fafc0480fafc0480fafc0480fafc0c5e9fe0cfec5e9fe0cfec5e9fe0cfec5e9fe0cfec5e9fe0cfec5e9fe0cfec5e9fe0cfec5e9fe0cfe48ffc975c3", Slower),
    ("ICX", "internalUopAllocatesReg", r#"true"#, r#"{}"#, "f3480fbcd8c4e27940c9f20f51e1f30f7f0ec4e27940c94c8d4c98080f107608c4e3754cc2308914bec4e3754cc2304c8d4c9808480344be105b0f1076080f107608f20f5ed9f3480fbcd8c4e37538c201c4e37538c201c4e37538c201c4e27940c9c4e3754cc23048f7d0c5ec54cbc5f5fec2f30f7f0ef20f5ed98914be66480f6ecb4c8d4c9808f20f5ed98914be4863c34c8d4c9808f3480fbcd80f107608f30f7f5610c5f5fec28914bec4e37d39c80148ffc90f8545ffffff", Slower),
    ("ADL-P", "loadBufferSize", r#"8"#, r#"{}"#, "480fafc0480fafc0480fafc0480fafc0480fafc0480fafc0488b1e488b1e488b1e488b1e488b1e488b1e488b1e488b1e488b1e488b1e488b1e488b1e48ffc975bf", Slower),
    ("ADL-P", "storeBufferSize", r#"8"#, r#"{}"#, "480fafc0480fafc0480fafc0480fafc0480fafc0480fafc048891e48891e48891e48891e48891e48891e48891e48891e48891e48891e48891e48891e48ffc975bf", Slower),
    ("ICX", "wbFlags", r#"true"#, r#"{"wbConflictPorts": "01", "wbGprOnly": true}"#, "0f2ec69048ffc975f7", Slower),
    ("ICX", "wbFirstResult", r#"true"#, r#"{"wbConflictPorts": "01", "wbGprOnly": true}"#, "4883c7014883c701c44293f6e6c44293f6e648ffc975e9", Slower),
    ("ICX", "wbNoLoopBranch", r#"true"#, r#"{"wbConflictPorts": "01", "wbGprOnly": true, "wbFlags": true}"#, "0f50c148ffc975f8", Faster),
    ("ICX", "vecBypassCosts", r#"[[0, 0, 0, 1, 2, 3], [0, 0, 0, 2, 2, 3], [0, 0, 0, 1, 2, 0], [0, 0, 1, 1, 2, 1], [0, 0, 1, 1, 2, 2], [0, 0, 0, 1, 1, 0], [1, 1, 1, 3, 1, 4]]"#, r#"{"aesBypassDelay": 0}"#, "660f38dcc1f20f59c148ffc975f2", Slower),
    ("ICX", "zeroLiveInOperands", r#"["PUNPCKLBW", "PUNPCKHBW", "PUNPCKLWD", "PUNPCKHWD", "PUNPCKLDQ", "PUNPCKHDQ", "PSADBW"]"#, r#"{"aesBypassDelay": 0, "vecBypassCosts": [[0, 0, 0, 1, 2, 3], [0, 0, 0, 2, 2, 3], [0, 0, 0, 1, 2, 0], [0, 0, 1, 1, 2, 1], [0, 0, 1, 1, 2, 2], [0, 0, 0, 1, 1, 0], [1, 1, 1, 3, 1, 4]]}"#, "660f61d148ffc975f7", Slower),
    ("ADL-P", "loadBanks", r#"1"#, r#"{}"#, "5b5b0f10760848ffc975f5", Faster),
    ("ADL-P", "movzxLow4NotEliminated", r#"true"#, r#"{}"#, "440fb6e6410fb6f4440fb6e6410fb6f448ffc975eb", Slower),
    ("ADL-P", "foldedNarrowMoveExecutes", r#"true"#, r#"{}"#, "4883c00189c34883c30189d84883c00189c34883c30189d848ffc975e3", Slower),
    ("ADL-P", "fusedCompareNotUnlaminated", r#"true"#, r#"{}"#, "9090909090483b04fe75f5", Faster),
    ("ADL-P", "renamerImmediateLimit", r#"1024"#, r#"{}"#, "48c7c00100000048c7c00100000048c7c00100000048c7c00100000048c7c00100000048c7c00100000048ffc975d1", Faster),
    ("ADL-P", "storeForwardFailCommit", r#"[7, 14, 7]"#, r#"{}"#, "483114c148ffc975f7", Slower),
    ("ADL-P", "firstStoreWrittenAlone", r#"true"#, r#"{"storeForwardFailCommit": [7, 14, 7]}"#, "480fb11ef30f6f06f30f7f0e48ffc975ef", Slower),
    ("ADL-P", "storeForwardFailLoads", r#"2"#, r#"{"storeForwardFailCommit": [7, 14, 7]}"#, "f30f6f06884601f30f6f06f30f6f0648ffc975ec", Slower),
    ("ADL-P", "storeForwardPartialDelay", r#"14"#, r#"{"storeForwardFailCommit": [7, 14, 7]}"#, "0f92c0f30f6f060f92c048890648ffc975ee", Faster),
    ("ADL-P", "intDividerPort", r#""1""#, r#"{"intDividerPortCycles": 2}"#, "49f7fa4d0fbdc1f20f5ed9f20f5ed948ffc975ec", Faster),
    // (4 loads and 4 other 256-bit uops: 1.33 cycles without the limiter, 2.46 measured)
    ("ADL-P", "activityWindow", r#"72"#, r#"{"activityRates": [1000, 1053, 1338], "activityTrigger": 1155, "activityWeights": [[256, 173, 173], [159, 159, 159], [209, 117, 33]], "activityPerCycle": 327}"#, "c5fe6f27c44115d4c7c5fe6f6f60c44115d4cfc5fe6fb7c0000000c44115d4d7c5fe6fbf20010000c44115d4df0410ffcb75cd", Slower),
    ("ADL-P", "clusterBypassDelay", r#"1"#, r#"{}"#, "660f38dcc1f20f59c148ffc975f2", Slower),
    ("ADL-P", "unlaminatedPerCycle", r#"2"#, r#"{}"#, "48f7d0483b043e483b043e483b043e48ffc975ec", Slower),
    ("ZEN3", "storeCommitBlocksLoads", r#"true"#, r#"{}"#, "483114c148ffc975f7", Slower),
    ("ZEN3", "microcodeAlone", r#"true"#, r#"{}"#, "480fa4d805f3480fb8c3480fa4d80548ffc975ec", Slower),
    ("ZEN3", "vecRegMap", r#"true"#, r#"{"vecRegFileSize": 40}"#, "f30f6f0648ffc975f7", Slower),
    ("ZEN3", "storeWriteBuffer", r#"[32, 4, 5, 17, 7, 2, 7, 5]"#, r#"{}"#, "483114c148ffc975f7", Slower),
    ("ZEN3", "wideStoreForwardDelay", r#"1"#, r#"{}"#, "c5fe7f5e40c5fe7f5e40c5fdd7c0f20f113cfec4e2d5b83cfec5ec54cb48ffc975de", Faster),
    ("ZEN3", "storeDataFinish", r#"1"#, r#"{"RBWidth": 16}"#, "ff3748ffc975f9", Faster),
    ("ZEN3", "queueBinding", r#"[3, 3, 24]"#, r#"{}"#, "483b043e4883c70148ffc975f3", Faster),
    ("ZEN3", "aluSlotMicrocodeCovers", r#"true"#, r#"{"microcodeDispatch": [[["SHLD (R", "SHRD (R"], 1, 1], [["BSF (R16, R", "BSF (R32, R", "BSF (R64, R", "CMPXCHG (R16", "CMPXCHG (R32", "CMPXCHG (R64"], 2, 0], [["BSR (R16, R", "BSR (R32, R", "BSR (R64, R"], 3, 0]]}"#, "c442b3f6c2c442b3f6c2480fbdc34983c3014983c4014983c5014983c6014983c7014883c6014883c70148ffc975d1", Faster),
    ("ZEN3", "gprToVecOnePerCycle", r#"true"#, r#"{"queueBinding": [3, 0, 24]}"#, "660f6ed0660f6ed0480f42c3480f42c348ffc975eb", Slower),
    // (this one and the next one need the ZEN3 table that the parameters came with)
    ("ZEN3", "gprToVecNoFpEntry", r#"true"#, r#"{"fpSchedulers": [["kmo", 10], ["lnp", 10]]}"#, "0f3acc37010f3acc3701c4e255b8e6c4e255b8e6c4e37538c201c4e37538c201c4e37538c20166480f6ecb48ffc975d0", Faster),
    ("ZEN3", "idiomWritesFlags", r#"true"#, r#"{}"#, "4d0fafc131d24983d10048ffc975f1", Faster),
    ("ZEN3", "wbFirstResult", r#"true"#, r#"{"wbConflictPorts": "b"}"#, "c1e00548f764cd0048ffc975f3", Faster),
    ("ADL-P", "storeForwardWideCross", r#"true"#, r#"{"storeForwardFailCommit": [7, 14, 7]}"#, "0f1106488b460466480f6ec048ffc975ef", Slower),
    ("ADL-P", "storeForwardHiddenStores", r#"true"#, r#"{"storeForwardFailCommit": [7, 14, 7]}"#, "48890688168b460448ffc975f3", Slower),
    ("ADL-P", "dsbTakenBranchEndsCycle", r#"true"#, r#"{}"#, "c1c007410f38ccd5c1c00748ffc975f0", Slower),
    ("ADL-P", "microcodeExtraCycles", r#"[["AESKEYGENASSIST", 12, 12]]"#, r#"{}"#, "660f3adfca0148ffc975f5", Slower),
    ("ADL-P", "lsdStackAndHigh8", r#"true"#, r#"{}"#, "48c1e2035348ffc975f6", Slower),
    ("ADL-P", "memRenamingNotFromVector", r#"true"#, r#"{}"#, "660fd606488b0666480f6ec048ffc975ef", Slower),
    ("ADL-P", "storeForwardEarly", r#"true"#, r#"{}"#, "4801043e483b043e483b043e483b043e48ffc975eb", Faster),
    ("ADL-P", "foldedDelayInstrs", r#"["BSWAP", "BT", "BZHI", "BEXTR", "CQO", "MOVBE", "MOVD", "MOVQ", "PINSR", "CVTSI2S"]"#, r#"{}"#, "4883c001480fc848ffc975f4", Slower),
    ("ADL-P", "foldedFlagDelay", r#"1"#, r#"{}"#, "4d0fafc14983c2014983d10048ffc975ef", Faster),
    ("ADL-P", "foldedStoreDataDelay", r#"1"#, r#"{}"#, "4883c0018906486306480fafc048ffc975ee", Slower),
    ("ADL-P", "memRenamingFoldedOnlyMov", r#"true"#, r#"{}"#, "4883c0014889068b0648ffc975f2", Slower),
    ("ICX", "adcMemLateCarry", r#"true"#, r#"{}"#, "c462797915dedc0b0003fa440fb63948c1ff020f6f1648c1ff024c1944fe084c1944fe0848ffc975d7", Slower),
    ("ICX", "activityUnits", r#"4460"#, r#"{"activityWindow": 128, "activityRates": [1000, 1000, 1000], "activityTrigger": 1000}"#, "c5eb587608c5eb587608420f131ccf48ffc975ec", Slower),
    ("ICX", "accessWeights", r#"[[200, 200, 229, 314, 870, 0], [305, 341, 413, 550, 832, 101]]"#, r#"{"activityWindow": 128, "activityRates": [1000, 1000, 1000], "activityTrigger": 1000}"#, "c5fd7f4e2062f1ff486f6c470148ffc975ee", Slower),
    // round 18: the 64-byte lines of the code (five long NOPs; six of 9 and five of 14 bytes) and three branches
    ("ZEN3", "opCacheLinesAhead", r#"8"#, r#"{}"#, "66666666662e0f1f84000000000066666666662e0f1f84000000000066666666662e0f1f84000000000066666666662e0f1f84000000000066666666662e0f1f84000000000048ffc975b5", Slower),
    ("ZEN3", "linesPerGroup", r#"2"#, r#"{}"#, "660f1f840000000000660f1f840000000000660f1f840000000000660f1f840000000000660f1f840000000000660f1f84000000000066666666662e0f1f84000000000066666666662e0f1f84000000000066666666662e0f1f84000000000066666666662e0f1f84000000000066666666662e0f1f84000000000048ffc90f857bffffff", Slower),
    ("ZEN3", "branchesPerGroup", r#"2"#, r#"{}"#, "7200720048ffc975f7", Slower),
    ("ICX", "retireDelay", r#"7"#, r#"{"RBWidth": 40}"#, "5b48ffc975fa", Slower),
    ("ICX", "microcodeAfterOddCycles", r#"true"#, r#"{}"#, "4d85ff62d27d28c4cc48ffc975f2", Slower),
    ("ICX", "intDividerPortCyclesBySize", r#"[0, 0, 1]"#, r#"{"intDividerPort": "1"}"#, "c4e27940c949f7fac4e27940c948ffc975ee", Slower),
    ("ICX", "mulHighSecondUop", r#"true"#, r#"{"RSWidth": 24}"#, "c44293f6e6480fa4d8054883c305c44293f6e64883c3054883c30548ffc975e0", Faster),
    ("ZEN3", "noStackSyncUops", r#"true"#, r#"{}"#, "41544989e1415c4989e048ffc975f1", Faster),
    ("ADL-P", "idiomWritesFlags", r#"true"#, r#"{}"#, "4d0fafd34d39ea4531c04983d30048ffc975ed", Faster),
    ("ICX", "idiomWritesFlags", r#"true"#, r#"{}"#, "4d0fafca4983c1014531c04983d3004d0fafd348ffc975e8", Faster),
    ("ICX", "storeForwardHiddenStores", r#"true"#, r#"{"storeForwardFailCommit": [7, 16, 7]}"#, "488906880e8b460448ffc975f3", Slower),
    ("ICX", "zmmPortsKeepOrder", r#"true"#, r#"{"aesBypassDelay": 0, "vecBypassCosts": [[0, 0, 0, 1, 2, 3], [0, 0, 0, 2, 2, 3], [0, 0, 0, 1, 2, 0], [0, 0, 1, 1, 2, 1], [0, 0, 1, 1, 2, 2], [0, 0, 0, 1, 1, 0], [1, 1, 1, 3, 1, 4]]}"#, "c58a5adb62d11548feee49ffcf75f1", Slower),
    // (eliminated vector moves)
    ("ADL-P", "portRankEliminated", r#"true"#, r#"{"portRankWindow": 2}"#, "c5d9dbcfc57928c6c4c159fee7c531dec148ffc975ea", Faster),
];

/// Rules without a parameter of their own: (CPU, the parameters that the loop needs, loop, bounds of its throughput, which hold the value
/// measured on this CPU; without the rule the prediction is outside)
#[rustfmt::skip]
const SHARED: &[(&str, &str, &str, (f64, f64))] = &[
    // a CALL stores 64 bits: call; mov rbx, [rsp+1]; add rsp, 8 (measured 16.0)
    ("ADL-P", r#"{"storeForwardFailCommit": [7, 14, 7]}"#, "e800000000488b5c24014883c40848ffc975ed", (14.0, 18.0)),
    // PUSH of 16 bits: push r14w; mov rbx, [rsp+2]; add rsp, 2 (1.0)
    ("ADL-P", r#"{"storeForwardFailCommit": [7, 14, 7]}"#, "664156488b5c24024883c40248ffc975ef", (0.9, 1.1)),
    // POP moves RSP by a constant: 8 x pop; sub rsp, 64 (2.67), and pop rax; 5 x mov r8, [rsp-8]; sub rsp, 8 (3.02)
    ("ADL-P", r#"{"loadBanks": 1}"#, "585b585b585b585b4883ec4048ffc975ef", (2.6, 2.75)),
    ("ADL-P", r#"{"loadBanks": 1}"#, "584c8b4424f84c8b4424f84c8b4424f84c8b4424f84c8b4424f84883ec0848ffc975dd", (2.9, 3.1)),
    // the bank of a gather does not depend on the position of the code: a gather and two loads of the same bank (3.03)
    ("ADL-P", r#"{"loadBanks": 1}"#, "c5797ffac4e26990040f488b8780000000488b978000000048ffc975e3", (2.9, 3.1)),
    // two operands relative to RIP with equal displacements: mov [rip+256], r11; mov rbx, [rip+256]; add r11, rbx (19.2 with an overlap of 1 byte)
    ("ADL-P", r#"{"storeForwardFailCommit": [7, 14, 7]}"#, "4c891d00010000488b1d000100004901db48ffc975ea", (18.0, 21.0)),
    // storeForwardAppend: an ordinary store before two appends (ZEN3: 9.0 to 9.8), and one between the load and the append store (7.5 to 8.1)
    ("ZEN3", r#"{"storeForwardAppend": true}"#, "4c8936440fb6264d01e74c893e440fb6174c01d6440fb6264d01e74c893e440fb6174c01d648ffc975d6", (8.5, 10.0)),
    ("ADL-P", r#"{"storeForwardAppend": true}"#, "440fb6264d09ec4c892e4c89264c8b174c01d648ffc975e8", (6.5, 8.1)),
];

fn root() -> &'static str {
    concat!(env!("CARGO_MANIFEST_DIR"), "/../..")
}

fn json(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}

/// the throughput of a loop with the parameters `set`; all others of `CASES` are absent, which turns them off
fn throughput(uarch: &Value, table: &str, cpu: &str, set: &Value, hex: &str) -> f64 {
    prediction(uarch, table, cpu, set, hex).unwrap()
}

fn prediction(uarch: &Value, table: &str, cpu: &str, set: &Value, hex: &str) -> Result<f64, String> {
    let mut uarch = uarch.clone();
    let config = uarch["configs"][cpu].as_object_mut().unwrap();
    for (_, name, ..) in CASES {
        config.remove(*name);
    }
    config.extend(set.as_object().unwrap().clone());
    let mut engine = Engine::new();
    engine.load_uarch(&uarch.to_string()).unwrap();
    engine.load_arch(cpu, table).unwrap();
    let mut request = Request::new(cpu);
    request.hex = hex.to_string();
    engine.analyze(&request).map(|r| r.tp)
}

#[test]
fn the_shared_rules_hold() {
    let read = |file: &str| std::fs::read_to_string(format!("{}/data/{file}", root())).expect("run tools/export_data.py");
    let uarch = json(&read("uarch.json"));
    let mut wrong = Vec::new();
    for &(cpu, needs, hex, (low, high)) in SHARED {
        let tp = throughput(&uarch, &read(&format!("arch/{cpu}.json")), cpu, &json(needs), hex);
        if !(low..=high).contains(&tp) {
            wrong.push(format!("{cpu} {hex}: {tp}, not {low} to {high}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn each_parameter_alone_changes_a_loop_in_the_direction_of_its_rule() {
    let read = |file: &str| std::fs::read_to_string(format!("{}/data/{file}", root())).expect("run tools/export_data.py");
    let uarch = json(&read("uarch.json"));
    let mut wrong = Vec::new();
    for &(cpu, name, value, needs, hex, change) in CASES {
        let table = read(&format!("arch/{cpu}.json"));
        let mut set = json(needs);
        let off = throughput(&uarch, &table, cpu, &set, hex);
        set[name] = json(value);
        let on = throughput(&uarch, &table, cpu, &set, hex);
        if !(if change == Slower { on > off } else { on < off }) {
            wrong.push(format!("{cpu} {name}: {off} -> {on}, not {change:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn parameters_that_do_not_fit_together_are_an_error() {
    let read = |file: &str| std::fs::read_to_string(format!("{}/data/{file}", root())).expect("run tools/export_data.py");
    let (uarch, table) = (json(&read("uarch.json")), read("arch/ZEN3.json"));
    for (set, says) in [
        (r#"{"queueBinding": [3, 3, 24], "schedulerQueues": []}"#, "queueBinding"),
        (r#"{"queueBinding": [3, 3, 24], "schedulerQueues": [["ag", 24], ["bh", 24], ["ci", 24]]}"#, "queueBinding"),
        (r#"{"queueBinding": [9, 3, 24]}"#, "queueBinding"),
        (r#"{"vecRegMap": true, "vecRegFileSize": 20}"#, "vecRegFileSize"),
    ] {
        let error = prediction(&uarch, &table, "ZEN3", &json(set), "f30f6f0648ffc975f7").unwrap_err();
        assert!(error.contains(says), "{set}: {error}");
    }
}
