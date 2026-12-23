//! The simulator skips cycles in which nothing can happen (`skip_idle_cycles` in crates/wuica-core/src/sim/scheduler.rs), but not with
//! `"details": true`, which logs every cycle: the rest of the response has to be the same. Needs `data/` (`tools/export_data.py`).

use serde_json::{json, Value};
use wuica::Engine;

/// (CPU, loop): instructions with a low throughput; in the first two, other uops wait for a fence
#[rustfmt::skip]
const LOOPS: &[(&str, &str)] = &[
    ("ICX", "62f27d088a07480fc8c4e37538c201660f38dcc1480fc8f30f6f06660f38dcc1480fc8f30f6f0648ffc975da480fc70f0faef00fc7f8"),
    ("HSW", "0faef8f7f9c5fb51c0480f42c348895e0848895e08480f42c348ffc975eb480f42c348895e0848895e08480f42c348ffc975eb"),
    // vcompressps [rdi], zmm0; cpuid; rdrand eax; each with dec rcx; jnz
    ("ADL-P", "62f27d488a0748ffc975f5"),
    ("ADL-E", "0fa248ffc975f9"),
    ("SKL", "0fc7f048ffc975f8"),
];

#[test]
fn skipped_cycles_change_nothing() {
    let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data");
    let mut engine = Engine::new();
    engine.load_uarch(&std::fs::read_to_string(format!("{data}/uarch.json")).expect("run tools/export_data.py")).unwrap();
    for &(arch, hex) in LOOPS {
        let table = engine.table_name(arch).unwrap().to_string();
        engine.load_arch(&table, &std::fs::read_to_string(format!("{data}/arch/{table}.json")).unwrap()).unwrap();
        let analyze = |details: bool| -> Value {
            let request = json!({"arch": arch, "hex": hex, "details": details, "trace": true, "minCycles": 500});
            serde_json::from_str(&engine.analyze_json(&request.to_string())).unwrap()
        };
        let (skipped, mut logged) = (analyze(false), analyze(true));
        assert!(logged.as_object_mut().unwrap().remove("details").is_some(), "{arch} {hex}: {logged}");
        assert_eq!(skipped, logged, "{arch} {hex}");
    }
}
