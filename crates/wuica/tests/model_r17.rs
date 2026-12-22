//! The parameters of model round 17 (see docs/PORTING.md, "Model round 17"): loops that do not fit in ZEN3's op cache (`opCacheSets`,
//! `opCacheWays`, `opCacheFillEntries`, `decodeInstrs`, `decodeBytes`, `decodeLongInstrBytes`), and the cycles in which the stores of a
//! loop leave the store queue (`storeCommitRule`). Two sets of cases that the reference ran, each in a new process, both made by
//! `tools/gen_model_r17_cases.py`, which has a section per mechanism:
//!
//! - `model_r17.jsonl.gz`: blocks with parameters set that must give another result than with the parameters `against` (otherwise the
//!   case would not test them), among them four loops that do not fit in the op cache of ZEN3 as it is.
//! - `model_r17_boundary.jsonl.gz`: the blocks of each mechanism with many values of its parameters.
//!
//! `model_r17_adlp.jsonl.gz` and `model_r17_adlp_boundary.jsonl.gz` are the same two sets for the parameters of ADL-P and ADL-E (`zeroLatencyDestNotRead`,
//! `wbMaxOvertakes`, `aesBypassDelay`, `fastAddDelaysAllInputs`, `foldedShiftPortCycles`, `unlaminatedStartEntries`, `vecMemBudget`,
//! `secondTakenBranchPort`, `storePairFoldedOffsets`, `preDecodeBlockSize` 32), made by `tools/gen_model_r17_adlp_cases.py`.
//!
//! `model_r17_final.jsonl.gz` and `model_r17_final_boundary.jsonl.gz` are the same two sets for the second and third wave of the round and the
//! decided rules (ZEN3, ADL-P, ICX), made by `tools/gen_model_r17_final_cases.py`; here `set` is mostly empty (the configurations as they are),
//! and `against` switches one rule off. The tests skip files that do not exist yet.
//!
//! wuica must give the same throughput, text and (where the case has it) `-json` trace.
//!
//! Fields of a case: `variant` (a name), `base` (the configuration), `set` and `against` (parameters with their JSON values), `file`,
//! `options`, `hex`, and the reference's `TP`, `stdout` and `json`, or its `error`.

use wuica::{Engine, Request};

fn root() -> &'static str {
    concat!(env!("CARGO_MANIFEST_DIR"), "/../..")
}

#[derive(serde::Deserialize)]
struct Case {
    variant: String,
    base: String,
    set: serde_json::Map<String, serde_json::Value>,
    /// (only in `model_r17.jsonl.gz`, `model_r17_adlp.jsonl.gz` and `model_r17_final.jsonl.gz`)
    against: Option<serde_json::Map<String, serde_json::Value>>,
    file: String,
    options: serde_json::Value,
    hex: String,
    #[serde(rename = "TP")]
    tp: Option<f64>,
    stdout: Option<String>,
    /// (only in some cases: the traces are most of the files' size)
    json: Option<serde_json::Value>,
    /// the reference's input error
    error: Option<String>,
}

fn request(arch: &str, c: &Case) -> Request {
    let o = &c.options;
    let mut r = Request::new(arch);
    r.hex = c.hex.clone();
    r.alignment_offset = o["alignmentOffset"].as_i64().unwrap_or(0);
    r.init_policy = o["initPolicy"].as_str().unwrap_or("diff").to_string();
    r.simple_front_end = o["simpleFrontEnd"].as_bool().unwrap_or(false);
    r.no_micro_fusion = o["noMicroFusion"].as_bool().unwrap_or(false);
    r.no_macro_fusion = o["noMacroFusion"].as_bool().unwrap_or(false);
    r.min_iterations = o["minIterations"].as_i64().unwrap_or(10);
    r.min_cycles = o["minCycles"].as_i64().unwrap_or(wuica_core::sim::REFERENCE_MIN_CYCLES); // the reference's default window
    r.include_trace = c.json.is_some();
    r
}

/// The cases of a file, and an engine whose configurations include one per case (the base configuration with the parameters set,
/// under a key of its own, and one more with those of `against`; the instruction table stays the base's).
fn load(file: &str) -> (Vec<Case>, Engine, Vec<String>) {
    let path = format!("{}/crates/wuica/tests/{file}", root());
    let cases: Vec<Case> = wuica_testkit::lines(&path).map(|l| serde_json::from_str(&l).unwrap()).collect();
    assert!(!cases.is_empty());
    let mut uarch: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{}/data/uarch.json", root())).expect("run tools/export_data.py")).unwrap();
    let configs = uarch["configs"].as_object_mut().unwrap();
    // (cases without parameters share the base configuration)
    let key = |(i, c): (usize, &Case)| if c.set.is_empty() && c.against.is_none() { c.base.clone() } else { format!("{}~{}~{i}", c.base, c.variant) };
    let keys: Vec<String> = cases.iter().enumerate().map(key).collect();
    for (c, key) in cases.iter().zip(&keys) {
        for (set, key) in [(Some(&c.set).filter(|_| *key != c.base), key.clone()), (c.against.as_ref(), against(key))] {
            let Some(set) = set else { continue };
            let mut config = configs[&c.base].clone();
            for (k, v) in set {
                assert!(config.get(k).is_some(), "{k} is not a field of the configuration");
                config[k] = v.clone();
            }
            configs.insert(key, config);
        }
    }
    let mut engine = Engine::new();
    engine.load_uarch(&uarch.to_string()).unwrap();
    let mut tables: Vec<&str> = cases.iter().map(|c| c.base.as_str()).collect();
    tables.sort();
    tables.dedup();
    for name in tables {
        engine.load_arch(name, &std::fs::read_to_string(format!("{}/data/arch/{name}.json", root())).unwrap()).unwrap();
    }
    (cases, engine, keys)
}

/// the key of the configuration with the parameters `against`
fn against(key: &str) -> String {
    format!("{key}~against")
}

/// compares a case with the reference; returns the description of the difference
fn check(engine: &Engine, key: &str, c: &Case) -> Option<String> {
    let result = engine.analyze(&request(key, c));
    if let Some(error) = &c.error {
        let expected = error.strip_prefix("InputError: ");
        return match (expected, &result) {
            (Some(expected), Err(e)) if e == expected => None,
            _ => Some(format!("the reference reports {error:?}, wuica {:?}", result.as_ref().err())),
        };
    }
    let r = match result {
        Ok(r) => r,
        Err(e) => return Some(format!("error {e}")),
    };
    if Some(r.tp) != c.tp {
        Some(format!("TP {} != {:?}", r.tp, c.tp))
    } else if Some(&r.text_with_hyperlinks) != c.stdout.as_ref() {
        Some("text differs".to_string())
    } else if let (Some(expected), Some(trace)) = (&c.json, &r.trace) {
        wuica_core::jsoncmp::diff(&trace.value(), expected).map(|d| format!("trace differs: {d}"))
    } else {
        None
    }
}

fn name(c: &Case) -> String {
    format!("{} ({} {} {} {})", c.variant, c.base, c.file, c.options, serde_json::Value::Object(c.set.clone()))
}

fn report(what: &str, n: usize, failures: &[String]) {
    println!("{what}: {n} cases, {} failures", failures.len());
    for f in failures.iter().take(40) {
        println!("  {f}");
    }
    assert!(failures.is_empty());
}

#[test]
fn each_round_17_parameter_matches_the_reference() {
    one_parameter_at_a_time("model_r17.jsonl.gz");
}

#[test]
fn each_round_17_parameter_of_adl_matches_the_reference() {
    one_parameter_at_a_time("model_r17_adlp.jsonl.gz");
}

#[test]
fn each_later_rule_of_round_17_matches_the_reference() {
    if exists("model_r17_final.jsonl.gz") {
        one_parameter_at_a_time("model_r17_final.jsonl.gz");
    }
}

/// whether a file of cases is there (it is made after the reference is finished); says that its test is skipped if not
fn exists(file: &str) -> bool {
    let there = std::path::Path::new(&format!("{}/crates/wuica/tests/{file}", root())).exists();
    if !there {
        println!("{file} does not exist: skipped (made by tools/gen_model_r17_final_cases.py)");
    }
    there
}

fn one_parameter_at_a_time(file: &str) {
    let (cases, engine, keys) = load(file);
    let mut failures = Vec::new();
    for (c, key) in cases.iter().zip(&keys) {
        if let Some(d) = check(&engine, key, c) {
            failures.push(format!("{}: {d}", name(c)));
        }
        // the parameters matter for this block: the other ones give another result
        let other = engine.analyze(&request(&against(key), c)).unwrap();
        if Some(&other.text_with_hyperlinks) == c.stdout.as_ref() {
            failures.push(format!("{}: the parameters {:?} give the same result", name(c), c.against));
        }
    }
    report("one parameter at a time", cases.len(), &failures);
}

#[test]
fn the_boundaries_of_each_round_17_mechanism_match_the_reference() {
    boundaries("model_r17_boundary.jsonl.gz");
}

#[test]
fn the_boundaries_of_each_round_17_mechanism_of_adl_match_the_reference() {
    boundaries("model_r17_adlp_boundary.jsonl.gz");
}

#[test]
fn the_boundaries_of_each_later_rule_of_round_17_match_the_reference() {
    if exists("model_r17_final_boundary.jsonl.gz") {
        boundaries("model_r17_final_boundary.jsonl.gz");
    }
}

fn boundaries(file: &str) {
    let (cases, engine, keys) = load(file);
    let mut failures = Vec::new();
    for (c, key) in cases.iter().zip(&keys) {
        if let Some(d) = check(&engine, key, c) {
            failures.push(format!("{}: {d}", name(c)));
        }
    }
    report("boundaries", cases.len(), &failures);
}
