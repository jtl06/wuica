//! The later ZEN3 changes and the ICX changes of model round 17 (see docs/PORTING.md, "Model round 17, second part"): the uops of multiplies and
//! of moves from vector registers that only occupy ports (`extraUops` in ZEN3's table), the unrolling of loops from ICX's uop cache
//! (`LSDUnrolling`), changed table entries, and two parameters that ICX does not set (`gprReadPorts`, also together with ADL-P's `vecMemBudget`,
//! and `zeroLatencyDestNotRead`). Two sets of cases that the reference ran, each in a new process, both made by `tools/gen_model_r17_rest_cases.py`:
//!
//! - `model_r17_rest.jsonl.gz`: blocks that must give another result with the parameters `against`; there `extraUops` stands for the table
//!   without the extra uops of this kind.
//! - `model_r17_rest_boundary.jsonl.gz`: the blocks of each mechanism at its edges, with other options and parameter values.
//!
//! wuica must give the same throughput, text and (where the case has it) `-json` trace. The fields of a case are those of `model_r17.rs`.

use wuica::{Engine, Request};

fn root() -> &'static str {
    concat!(env!("CARGO_MANIFEST_DIR"), "/../..")
}

#[derive(serde::Deserialize)]
struct Case {
    variant: String,
    base: String,
    set: serde_json::Map<String, serde_json::Value>,
    /// (only in `model_r17_rest.jsonl.gz`)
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
    for kind in EXTRA_UOPS {
        for ports in ["allPorts", "ALUPorts"] {
            uarch[ports][without_extra_uops(kind)] = uarch[ports]["ZEN3"].clone();
        }
    }
    let configs = uarch["configs"].as_object_mut().unwrap();
    let keys: Vec<String> = cases.iter().enumerate().map(|(i, c)| format!("{}~{}~{i}", c.base, c.variant)).collect();
    for (c, key) in cases.iter().zip(&keys) {
        for (set, key) in [(Some(&c.set), key.clone()), (c.against.as_ref(), against(key))] {
            let Some(set) = set else { continue };
            let mut config = configs[&c.base].clone();
            for (k, v) in set {
                if k == "extraUops" {
                    config["name"] = without_extra_uops(v.as_str().unwrap()).into();
                    continue;
                }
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
        let table = std::fs::read_to_string(format!("{}/data/arch/{name}.json", root())).unwrap();
        engine.load_arch(name, &table).unwrap();
        if name == "ZEN3" && cases.iter().any(|c| c.against.is_some()) {
            let table: serde_json::Value = serde_json::from_str(&table).unwrap();
            for kind in EXTRA_UOPS {
                let mut table = table.clone();
                let entries = table["perfData"].as_array_mut().unwrap();
                let n = entries.iter().filter(|p| p["extraUops"] == kind).count();
                assert!(n > 0, "no entry with extraUops {kind}");
                for p in entries.iter_mut().filter(|p| p["extraUops"] == kind) {
                    p.as_object_mut().unwrap().remove("extraUops");
                }
                engine.load_arch(&without_extra_uops(kind), &table.to_string()).unwrap();
            }
        }
    }
    (cases, engine, keys)
}

/// the values of `extraUops` in ZEN3's table
const EXTRA_UOPS: [&str; 3] = ["mul", "move", "imul"];

/// the name of ZEN3's table without the extra uops of a kind
fn without_extra_uops(kind: &str) -> String {
    format!("ZEN3 without {kind}")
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
fn each_later_round_17_change_matches_the_reference() {
    let (cases, engine, keys) = load("model_r17_rest.jsonl.gz");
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
fn the_boundaries_of_each_later_round_17_mechanism_match_the_reference() {
    let (cases, engine, keys) = load("model_r17_rest_boundary.jsonl.gz");
    let mut failures = Vec::new();
    for (c, key) in cases.iter().zip(&keys) {
        if let Some(d) = check(&engine, key, c) {
            failures.push(format!("{}: {d}", name(c)));
        }
    }
    report("boundaries", cases.len(), &failures);
}
