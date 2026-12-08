//! The trace (`-json` output) as `SimResult::trace_json` writes it, compared byte for byte with the text of the tree of values
//! it was built from before (`SimResult::to_json`, feature `trace-oracle`, turned on for the tests only): every trace of the
//! simulation fixtures (the sets main and extra, and more if `fixtures/generated/more_sim_fixtures.jsonl.gz` is there), all
//! of them on all CPUs, and blocks of unusual shapes (the SHA-256 showcase, the largest block, on every CPU; register-merge and
//! stack-sync uops; eliminated uops; the LSD; unrolled blocks). The test also counts these shapes in what it compared and fails
//! if one of them did not occur, so that the comparison cannot pass by not reaching them.
//!
//! `WUICA_TRACE_ORACLE_ALL=1`: every case of the fixtures, also those without a `-json` output in the fixture (about 26,000).
//! `WUICA_THREADS`: the number of threads (default 8).

use serde::Deserialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};
use wuica_core::config::UArch;
use wuica_core::data::ArchData;
use wuica_core::instr_builder::build_instructions;
use wuica_core::model::InstrList;
use wuica_core::sim::{simulate, InitPolicy, SimOptions, SimResult, UopSource};

fn root() -> String {
    concat!(env!("CARGO_MANIFEST_DIR"), "/../..").to_string()
}

#[derive(Deserialize)]
struct Header {
    file: String,
    arch: String,
    options: serde_json::Value,
    error: Option<String>,
    json: Option<serde::de::IgnoredAny>,
}

fn instr_key(file: &str, arch: &str, options: &serde_json::Value) -> String {
    format!("{file}|{arch}|{}|{}|{}", options["alignmentOffset"], options["noMicroFusion"], options["noMacroFusion"])
}

/// What the compared traces contained.
#[derive(Default, Debug)]
struct Shapes {
    traces: usize,
    bytes: usize,
    reg_merge: usize,
    stack_sync: usize,
    eliminated: usize,
    lsd: usize,
    unrolled: usize,
    /// a cycle with two dispatches to one port (the dict keeps the first one's place and the second one's uop)
    port_twice: usize,
    /// a fractional execution cycle (written in the cycle it lies in)
    fractional: usize,
    /// a key of a cycle whose first event came after another key's in the reference's order of keys
    keys_reordered: usize,
    /// cases skipped: no instruction objects in the fixtures
    no_instr_fixture: usize,
    by_arch: BTreeMap<String, usize>,
}

/// Compares the two texts; on success, adds what the trace contains to `s`.
fn check(name: &str, r: &SimResult, arch: &str, s: &Mutex<Shapes>, failures: &Mutex<Vec<String>>) {
    let new = r.trace_json();
    let old = serde_json::to_string(&r.to_json()).unwrap();
    if new.get() != old {
        let at = new.get().bytes().zip(old.bytes()).position(|(a, b)| a != b).unwrap_or(new.get().len().min(old.len()));
        let lo = at.saturating_sub(120);
        failures.lock().unwrap().push(format!(
            "{name}: the texts differ at byte {at} ({} and {} bytes)\n    new {}\n    old {}",
            new.get().len(),
            old.len(),
            &new.get()[lo..(at + 120).min(new.get().len())],
            &old[lo..(at + 120).min(old.len())]
        ));
        return;
    }
    // the shapes of this trace
    let text = new.get();
    let eliminated = r.fused_uops.iter().any(|f| f.issued.is_some_and(|c| f.unfused_uops().any(|u| r.uops[u as usize].executed == Some(c as f64))));
    let mut dispatches = HashSet::new();
    let port_twice = r.uops.iter().filter_map(|u| Some((u.dispatched?, u.actual_port))).any(|k| !dispatches.insert(k));
    let fractional = r.uops.iter().any(|u| u.executed.is_some_and(|e| e.fract() != 0.0));
    let lsd = r.laminated_uops.iter().any(|l| l.uop_source == Some(UopSource::Lsd));
    let keys_reordered = text.contains("[{\"cycle\"") && reordered(text);
    let mut s = s.lock().unwrap();
    s.traces += 1;
    s.bytes += text.len();
    s.reg_merge += text.contains("\"regMergeUop\":true") as usize;
    s.stack_sync += text.contains("\"stackSyncUop\":true") as usize;
    s.eliminated += eliminated as usize;
    s.lsd += lsd as usize;
    s.unrolled += r.unroll as usize;
    s.port_twice += port_twice as usize;
    s.fractional += fractional as usize;
    s.keys_reordered += keys_reordered as usize;
    *s.by_arch.entry(arch.to_string()).or_default() += 1;
}

/// whether a cycle lists its keys in another order than the reference's dict would if all came at once
fn reordered(text: &str) -> bool {
    const ORDER: [&str; 10] =
        ["addedToIQ", "removedFromIQ", "addedToIDQ", "removedFromIDQ", "addedToRB", "removedFromRB", "addedToRS", "readyForDispatch", "dispatched", "executed"];
    let v: serde_json::Value = serde_json::from_str(text).unwrap();
    v["cycles"].as_array().unwrap().iter().any(|c| {
        let ranks: Vec<usize> = c.as_object().unwrap().keys().filter_map(|k| ORDER.iter().position(|o| o == k)).collect();
        ranks.windows(2).any(|w| w[0] > w[1])
    })
}

fn options(o: &serde_json::Value) -> SimOptions {
    SimOptions {
        alignment_offset: o["alignmentOffset"].as_i64().unwrap_or(0),
        init_policy: match o["initPolicy"].as_str().unwrap_or("diff") {
            "diff" => InitPolicy::Diff,
            "same" => InitPolicy::Same,
            "stack" => InitPolicy::Stack,
            p => panic!("initPolicy {p}"),
        },
        simple_front_end: o["simpleFrontEnd"].as_bool().unwrap_or(false),
        min_iterations: o["minIterations"].as_i64().unwrap_or(10),
        min_cycles: o["minCycles"].as_i64().unwrap_or(wuica_core::sim::REFERENCE_MIN_CYCLES),
    }
}

#[test]
fn trace_text_is_the_same_as_the_oracles() {
    let env = |name: &str| std::env::var(name).ok().filter(|s| !s.is_empty());
    let all = env("WUICA_TRACE_ORACLE_ALL").is_some();
    let uarch = Arc::new(UArch::from_json(&std::fs::read_to_string(format!("{}/data/uarch.json", root())).expect("run tools/export_data.py")).unwrap());
    let shapes = Arc::new(Mutex::new(Shapes::default()));
    let failures = Arc::new(Mutex::new(Vec::<String>::new()));
    let dir = format!("{}/fixtures/generated", root());
    let mut sets = vec![
        ("main", vec![format!("{dir}/instr_fixtures.jsonl.gz")], format!("{dir}/sim_fixtures.jsonl.gz")),
        ("extra", vec![format!("{dir}/extra_instr_fixtures.jsonl.gz")], format!("{dir}/extra_sim_fixtures.jsonl.gz")),
    ];
    let more = format!("{dir}/more_sim_fixtures.jsonl.gz");
    if std::path::Path::new(&more).exists() {
        sets.push(("more", vec![format!("{dir}/instr_fixtures.jsonl.gz"), format!("{dir}/extra_instr_fixtures.jsonl.gz")], more));
    }
    let n_threads = env("WUICA_THREADS").map_or(8, |s| s.parse().unwrap()).clamp(1, std::thread::available_parallelism().map_or(4, |n| n.get()));
    let mut per_set = Vec::new();
    for (set, instr_files, sim_file) in sets {
        let mut instr_cases: HashMap<String, String> = HashMap::new();
        for line in instr_files.iter().flat_map(wuica_testkit::lines) {
            let h: Header = serde_json::from_str(&line).unwrap();
            if h.error.is_none() {
                instr_cases.insert(instr_key(&h.file, &h.arch, &h.options), line);
            }
        }
        let instr_cases = Arc::new(instr_cases);
        let before = shapes.lock().unwrap().traces;
        let (tx, rx) = sync_channel::<String>(4 * n_threads);
        let rx = Arc::new(Mutex::new(rx));
        let mut workers = Vec::new();
        for _ in 0..n_threads {
            let (rx, uarch, shapes, failures, instr_cases) = (rx.clone(), uarch.clone(), shapes.clone(), failures.clone(), instr_cases.clone());
            workers.push(std::thread::spawn(move || loop {
                let Ok(line) = rx.lock().unwrap().recv() else { break };
                let h: Header = serde_json::from_str(&line).unwrap();
                if h.error.is_some() || (h.json.is_none() && !all) {
                    continue;
                }
                let name = format!("{set}: {} {} {}", h.file, h.arch, h.options);
                // (as in wuica-core's sim_fixtures: a case whose instruction objects are not in the fixtures is skipped)
                let Some(instr_line) = instr_cases.get(&instr_key(&h.file, &h.arch, &h.options)) else {
                    shapes.lock().unwrap().no_instr_fixture += 1;
                    continue;
                };
                let list: InstrList = serde_json::from_str(instr_line).unwrap();
                match simulate(&list, &uarch.configs[&h.arch], &uarch, &options(&h.options)) {
                    Ok(r) => check(&name, &r, &h.arch, &shapes, &failures),
                    Err(e) => failures.lock().unwrap().push(format!("{name}: {e}")),
                }
            }));
        }
        for line in wuica_testkit::lines(&sim_file) {
            tx.send(line).unwrap();
        }
        drop(tx);
        for w in workers {
            w.join().unwrap();
        }
        per_set.push(format!("{set} {}", shapes.lock().unwrap().traces - before));
    }

    // blocks of unusual shapes, on every CPU, at the reference's window and longer
    let showcase = {
        let js = std::fs::read_to_string(format!("{}/web/js/showcase.js", root())).unwrap();
        let start = js.find("SHA256_BLOCK_HEX = [").unwrap();
        let end = start + js[start..].find("\n]").unwrap();
        js[start..end].split('\'').skip(1).step_by(2).collect::<String>()
    };
    let blocks: Vec<(&str, String, i64, &str)> = vec![
        // the largest block: 2,949 instructions
        ("SHA-256 showcase", showcase, 0, "diff"),
        // partial-register writes: register-merge uops on the CPUs that have them
        ("merge", "88c38ac4b4014801d849ffcf75f1".into(), 0, "diff"),
        // push / pop with rsp read: stack-sync uops
        ("stack sync", "50584889e049ffcf75f5".into(), 0, "stack"),
        // zero idioms and moves: eliminated uops; a short loop: the LSD where there is one
        ("eliminated", "31c04889c34d31c949ffcf75f5".into(), 0, "diff"),
        // no branch at the end: unrolled
        ("unrolled", "4801d84801c3".into(), 0, "diff"),
    ];
    let tables: HashMap<String, ArchData> = uarch
        .configs
        .values()
        .map(|c| c.name.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .map(|n| {
            let data = ArchData::from_json(&std::fs::read_to_string(format!("{}/data/arch/{n}.json", root())).unwrap()).unwrap();
            (n, data)
        })
        .collect();
    let before = shapes.lock().unwrap().traces;
    std::thread::scope(|scope| {
        for (label, hex, offset, policy) in &blocks {
            for (arch, config) in uarch.configs.iter().filter(|(k, _)| !k.contains('_')) {
                let (uarch, tables, shapes, failures) = (&uarch, &tables, &shapes, &failures);
                scope.spawn(move || {
                    let code = wuica_xed::parse_hex(hex).unwrap();
                    let decoded = wuica_xed::decode(&code, &config.xed_name).unwrap();
                    let list = build_instructions(&decoded.instrs, config, uarch, &tables[&config.name], *offset, false, false);
                    for min_cycles in [500, 1000] {
                        let o = options(&serde_json::json!({ "initPolicy": policy, "alignmentOffset": offset, "minCycles": min_cycles }));
                        match simulate(&list, config, uarch, &o) {
                            Ok(r) => check(&format!("{label} {arch} {min_cycles}"), &r, arch, shapes, failures),
                            Err(e) => failures.lock().unwrap().push(format!("{label} {arch}: {e}")),
                        }
                    }
                });
            }
        }
    });
    per_set.push(format!("blocks {}", shapes.lock().unwrap().traces - before));

    let s = shapes.lock().unwrap();
    let failures = failures.lock().unwrap();
    println!("traces compared: {} ({}), {} MB of text; {s:?}", s.traces, per_set.join(", "), s.bytes >> 20);
    for f in failures.iter().take(20) {
        println!("  {f}");
    }
    assert!(failures.is_empty(), "{} traces differ or failed", failures.len());
    assert!(s.traces >= 2000, "only {} traces", s.traces);
    let cpus: Vec<&String> = uarch.configs.keys().filter(|k| !k.contains('_')).collect();
    assert!(cpus.len() >= 16 && cpus.iter().all(|c| s.by_arch.get(*c).is_some_and(|&n| n >= 10)), "every CPU: {:?}", s.by_arch);
    for (what, n) in [
        ("register-merge uops", s.reg_merge),
        ("stack-sync uops", s.stack_sync),
        ("eliminated uops", s.eliminated),
        ("the LSD", s.lsd),
        ("unrolled blocks", s.unrolled),
        ("a port dispatched twice in a cycle", s.port_twice),
        ("a fractional execution cycle", s.fractional),
        ("keys of a cycle out of the dict's order", s.keys_reordered),
    ] {
        assert!(n > 0, "no compared trace has {what}");
    }
}
