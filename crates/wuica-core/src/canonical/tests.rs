//! Which store each load reads, and whether memory renaming applies, against the reference's renamer; and the edges of the latency
//! graph against the reference's (`tests/canonical_addresses.jsonl.gz`, made by `tools/gen_address_cases.py`, which describes the
//! format). The printed result does not show a wrong store: a renamed load and an independent one can take the same time.

use crate::config::UArch;
use crate::facile::latency_edges;
use crate::model::{Instr, InstrList, Operand};
use crate::sim::{simulate, InitPolicy, SimOptions, SimResult};
use std::io::{BufRead, BufReader};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
/// (`FIRST_ROUND`, `MIN_ITERATIONS`, `MIN_CYCLES` of the generator)
const FIRST_ROUND: i64 = 8;
const MIN_ITERATIONS: i64 = 24;
const MIN_CYCLES: i64 = 100;

#[derive(serde::Deserialize)]
struct Case {
    name: String,
    arch: String,
    set: serde_json::Map<String, serde_json::Value>,
    #[serde(rename = "initPolicy")]
    init_policy: String,
    operands: Vec<Operand>,
    instrs: Vec<Instr>,
    reads: Vec<String>,
    graph: String,
}

/// the loads of a round as the generator writes them, from the recorded loads of the result
fn reads(r: &SimResult, rnd: i64) -> String {
    let mut loads = Vec::new();
    for l in &r.load_log {
        let round_of = |uop: u32| r.instr_instances[r.uops[uop as usize].instr_instance as usize].rnd;
        let instr_of = |uop: u32| r.instr_instances[r.uops[uop as usize].instr_instance as usize].instr;
        if round_of(l.load) == rnd {
            loads.push(match l.store {
                None => format!("{}", instr_of(l.load)),
                Some(store) => format!(
                    "{}<{}.{}{}{}",
                    instr_of(l.load),
                    instr_of(store),
                    rnd - round_of(store),
                    if l.renamed { "r" } else { "" },
                    if l.forward_fails { "f" } else { "" }
                ),
            });
        }
    }
    loads.join(" ")
}

#[test]
fn each_load_reads_the_store_that_the_reference_finds() {
    let uarch = UArch::from_json(&std::fs::read_to_string(format!("{ROOT}/data/uarch.json")).expect("run tools/export_data.py")).unwrap();
    let file = std::fs::File::open(format!("{ROOT}/crates/wuica-core/tests/canonical_addresses.jsonl.gz")).unwrap();
    let (mut n, mut n_loads, mut n_stores, mut n_renamed, mut n_far) = (0, 0, 0, 0, 0);
    let mut failures = Vec::new();
    for line in BufReader::new(flate2::read::GzDecoder::new(file)).lines() {
        let c: Case = serde_json::from_str(&line.unwrap()).unwrap();
        let mut config = serde_json::to_value(&uarch.configs[&c.arch]).unwrap();
        for (k, v) in &c.set {
            assert!(config.get(k).is_some(), "{k} is not a field of the configuration");
            config[k] = v.clone();
        }
        let config = serde_json::from_value(config).unwrap();
        let list = InstrList { operands: c.operands, instrs: c.instrs };
        let init_policy = match c.init_policy.as_str() {
            "diff" => InitPolicy::Diff,
            "same" => InitPolicy::Same,
            "stack" => InitPolicy::Stack,
            other => panic!("unknown policy {other}"),
        };
        let options = SimOptions { init_policy, min_iterations: MIN_ITERATIONS, min_cycles: MIN_CYCLES, ..Default::default() };
        let name = format!("{} ({}, {})", c.name, c.arch, c.init_policy);
        n += 1;
        let r = simulate(&list, &config, &uarch, &options).unwrap();
        for (rnd, expected) in (FIRST_ROUND..).zip(&c.reads) {
            let got = reads(&r, rnd);
            if got != *expected {
                failures.push(format!("{name}: round {rnd} reads {got:?}, in the reference {expected:?}"));
                break;
            }
            n_loads += got.split(' ').filter(|l| !l.is_empty()).count();
            n_stores += got.matches('<').count();
            n_renamed += got.matches('r').count();
            n_far += got.split(' ').filter(|l| l.contains('<') && !l.contains(".0") && !l.contains(".1")).count();
        }
        let edges = latency_edges(&list, &config, &c.init_policy);
        let graph = edges.iter().map(|e| format!("{}>{}:{}/{}", e.source, e.target, e.cost, e.time)).collect::<Vec<_>>().join(" ");
        if graph != c.graph {
            failures.push(format!("{name}: latency graph\n    {graph}\n    in the reference\n    {}", c.graph));
        }
    }
    println!("{n} cases, {n_loads} loads: {n_stores} read a store ({n_renamed} renamed, {n_far} from two or more iterations before), {} failures", failures.len());
    for f in failures.iter().take(20) {
        println!("  {f}");
    }
    assert!(failures.is_empty());
    assert!(n > 1_500 && n_renamed > 3_000 && n_far > 250, "the cases reach every kind of read");
}
