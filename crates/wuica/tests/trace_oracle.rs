//! The trace (`-json` output) as `SimResult::trace_json` writes it, compared byte for byte with the text of the tree of values
//! it was built from before (`SimResult::to_json`, feature `trace-oracle`, turned on for the tests only): cases of the
//! simulation fixtures (the sets main and extra, and more if `fixtures/generated/more_sim_fixtures.jsonl.gz` is there) on all
//! CPUs, and blocks of unusual shapes on every CPU at 500 and 1,000 cycles (the SHA-256 showcase, the largest block;
//! register-merge and stack-sync uops; eliminated uops; the LSD; unrolled blocks; a port that dispatches twice in a cycle).
//! The test also counts these shapes in what it compared and fails if one of them did not occur, so that the comparison
//! cannot pass by not reaching them.
//!
//! By default the fixtures are sampled: every SAMPLE-th case of each set and configuration, in the order of the file (1,112
//! cases with the set more, and the 192 blocks; about 9 s alone on the 12-core Mac): the gate. The full comparison, every case
//! of the fixtures (26,431 traces with the blocks; about 65 s):
//!
//!     WUICA_TRACE_ORACLE_ALL=1 cargo test --profile check-fast -p wuica --test trace_oracle -- --nocapture
//!
//! Run it whenever crates/wuica-core/src/sim/trace.rs or crates/wuica-core/src/sim/output.rs changes (docs/PORTING.md, "Checks").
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
}

/// Every SAMPLE-th case of each set and configuration is compared by default.
const SAMPLE: usize = 24;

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
    /// a key of a cycle whose first event came after another key's in the reference's order of keys (counted up to 3)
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
    // (parses the text: only until a few traces have shown it)
    let keys_reordered = s.lock().unwrap().keys_reordered < 3 && reordered(text);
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
    // (the set `more` is not in CI's data asset: the counts asserted at the end follow the sets that are there)
    let has_more = std::path::Path::new(&more).exists();
    if has_more {
        sets.push(("more", vec![format!("{dir}/instr_fixtures.jsonl.gz"), format!("{dir}/extra_instr_fixtures.jsonl.gz")], more));
    }
    let n_threads = env("WUICA_THREADS").map_or(8, |s| s.parse().unwrap()).clamp(1, std::thread::available_parallelism().map_or(4, |n| n.get()));
    let mut per_set = Vec::new();
    for (set, instr_files, sim_file) in sets {
        let t0 = std::time::Instant::now();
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
        let mut seen: HashMap<String, usize> = HashMap::new();
        let rx = Arc::new(Mutex::new(rx));
        let mut workers = Vec::new();
        for _ in 0..n_threads {
            let (rx, uarch, shapes, failures, instr_cases) = (rx.clone(), uarch.clone(), shapes.clone(), failures.clone(), instr_cases.clone());
            workers.push(std::thread::spawn(move || loop {
                let Ok(line) = rx.lock().unwrap().recv() else { break };
                let h: Header = serde_json::from_str(&line).unwrap();
                if h.error.is_some() {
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
        // (the lines without their `json` field: the reference's trace is not needed, and the copy without it reads fast)
        for line in wuica_testkit::lines_without_json(&sim_file) {
            if !all {
                let arch = serde_json::from_str::<serde_json::Value>(&line).unwrap()["arch"].as_str().unwrap_or_default().to_string();
                let n = seen.entry(arch).or_default();
                *n += 1;
                if (*n - 1) % SAMPLE != 0 {
                    continue;
                }
            }
            tx.send(line).unwrap();
        }
        drop(tx);
        for w in workers {
            w.join().unwrap();
        }
        per_set.push(format!("{set} {} ({:.1} s)", shapes.lock().unwrap().traces - before, t0.elapsed().as_secs_f64()));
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
        // dividers (extra-src/x_div.s): a port that dispatches twice in a cycle (ICL, RKL, ICX, ADL-P)
        ("divider", "31d248f7f141f7f8f20f5ec1660f51d3c5d45e2649ffcf75e7".into(), 0, "diff"),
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
    let t0 = std::time::Instant::now();
    // (one task per block, CPU and window, the largest first, on the test's threads)
    let mut tasks: Vec<(usize, &str, &wuica_core::config::UArchConfig, i64)> = Vec::new();
    for (b, _) in blocks.iter().enumerate() {
        for (arch, config) in uarch.configs.iter().filter(|(k, _)| !k.contains('_')) {
            for min_cycles in [500, 1000] {
                tasks.push((b, arch.as_str(), config, min_cycles));
            }
        }
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..n_threads {
            let (uarch, tables, shapes, failures, blocks, tasks, next) = (&uarch, &tables, &shapes, &failures, &blocks, &tasks, &next);
            scope.spawn(move || {
                while let Some(&(b, arch, config, min_cycles)) = tasks.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let (label, hex, offset, policy) = &blocks[b];
                    let code = wuica_xed::parse_hex(hex).unwrap();
                    let decoded = wuica_xed::decode(&code, &config.xed_name).unwrap();
                    let list = build_instructions(&decoded.instrs, config, uarch, &tables[&config.name], *offset, false, false);
                    let o = options(&serde_json::json!({ "initPolicy": policy, "alignmentOffset": offset, "minCycles": min_cycles }));
                    match simulate(&list, config, uarch, &o) {
                        Ok(r) => check(&format!("{label} {arch} {min_cycles}"), &r, arch, shapes, failures),
                        Err(e) => failures.lock().unwrap().push(format!("{label} {arch}: {e}")),
                    }
                }
            });
        }
    });
    per_set.push(format!("blocks {} ({:.1} s)", shapes.lock().unwrap().traces - before, t0.elapsed().as_secs_f64()));

    let s = shapes.lock().unwrap();
    let failures = failures.lock().unwrap();
    println!("traces compared: {} ({}), {} MB of text; {s:?}", s.traces, per_set.join(", "), s.bytes >> 20);
    for f in failures.iter().take(20) {
        println!("  {f}");
    }
    assert!(failures.is_empty(), "{} traces differ or failed", failures.len());
    // (the sample: 1,304 traces with the set `more`, 1,152 without it, at least 60 per CPU; the full run: 26,431 and
    // 23,012, at least 1,153 per CPU either way; see docs/PORTING.md)
    let (want, per_cpu) = match (all, has_more) {
        (true, true) => (26_000, 1_100),
        (true, false) => (22_800, 1_100),
        (false, true) => (1_250, 50),
        (false, false) => (1_100, 50),
    };
    assert!(s.traces >= want, "only {} traces", s.traces);
    let cpus: Vec<&String> = uarch.configs.keys().filter(|k| !k.contains('_')).collect();
    assert!(cpus.len() >= 16 && cpus.iter().all(|c| s.by_arch.get(*c).is_some_and(|&n| n >= per_cpu)), "every CPU at least {per_cpu}: {:?}", s.by_arch);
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
