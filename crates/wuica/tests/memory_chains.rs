//! The loop-carried chains through memory (`memoryChains` of the response, wuica_core::memchain): hand-checked cases (named
//! where the simulated throughput is the chain's, nothing where it is not), and on the simulation fixtures, every chain is
//! well formed and accounts for the throughput of its response.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use wuica::{Engine, Request, Response};

fn root() -> &'static str {
    concat!(env!("CARGO_MANIFEST_DIR"), "/../..")
}

fn engine() -> Engine {
    let mut engine = Engine::new();
    engine.load_uarch(&std::fs::read_to_string(format!("{}/data/uarch.json", root())).expect("run tools/export_data.py")).unwrap();
    for entry in std::fs::read_dir(format!("{}/data/arch", root())).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_str().unwrap().to_string();
        engine.load_arch(&name, &std::fs::read_to_string(&path).unwrap()).unwrap();
    }
    engine
}

fn analyze(engine: &Engine, arch: &str, hex: &str) -> Response {
    let mut request = Request::new(arch);
    request.hex = hex.to_string();
    engine.analyze(&request).unwrap()
}

/// The chains of a response as (cycles, [(instruction, latency, address)])
fn chains(r: &Response) -> Vec<(f64, Vec<(String, i64, Option<String>)>)> {
    r.memory_chains.iter().map(|c| (c.cycles, c.steps.iter().map(|s| (r.rows[s.row].label.clone(), s.latency, s.address.clone())).collect())).collect()
}

/// Checks the memory chains of a response against its other fields; an error message if they do not fit.
fn check(r: &Response) -> Result<(), String> {
    for (k, c) in r.memory_chains.iter().enumerate() {
        if c.steps.is_empty() || c.steps[0].address.is_none() {
            return Err(format!("chain {k}: does not start at a load that reads a store: {c:?}"));
        }
        if !(c.cycles >= 0.98 * r.tp && c.cycles * 0.98 <= r.tp) {
            return Err(format!("chain {k}: {} cycles per iteration do not account for the throughput {}", c.cycles, r.tp));
        }
        let latency: i64 = c.steps.iter().map(|s| s.latency).sum();
        let iterations = latency as f64 / c.cycles;
        if iterations < 1.0 || iterations.fract() != 0.0 {
            return Err(format!("chain {k}: {latency} cycles are not a whole number of iterations of {} cycles", c.cycles));
        }
        for s in &c.steps {
            let row = r.rows.get(s.row).filter(|x| x.kind == "instr").ok_or_else(|| format!("chain {k}: row {} is not an instruction", s.row))?;
            if let Some(a) = &s.address {
                if !row.label.contains(a.as_str()) {
                    return Err(format!("chain {k}: the address {a} is not in {}", row.label));
                }
            }
        }
    }
    Ok(())
}

#[test]
fn hand_checked_chains() {
    let engine = engine();
    let load_inc_store = |load: &str, op: &str, store: &str, address: &str| {
        vec![(load.to_string(), 4, Some(address.to_string())), (op.to_string(), 1, None), (store.to_string(), 1, None)]
    };

    // the loop of the report: mov rax, [rbp+0x20]; inc rax; mov [rbp+0x20], rax (and a branch, both of whose paths the
    // block runs): 6 cycles per iteration on ICX (forwarding 4, inc 1, the store's data 1), where the static Dependencies
    // limit is 1.00 and uiCA names no bottleneck
    let v3 = "488b4d084839c874f7488b5500c604022c488b452048ffc04889452049ffcf75df";
    for arch in ["ICX", "SKL"] {
        let r = analyze(&engine, arch, v3);
        check(&r).unwrap();
        assert_eq!(r.tp, 6.0);
        assert_eq!(chains(&r), [(6.0, load_inc_store("mov rax, qword ptr [rbp+0x20]", "inc rax", "mov qword ptr [rbp+0x20], rax", "[rbp+0x20]"))], "{arch}");
    }
    // the same with the address in rax and lea
    let r = analyze(&engine, "ICX", "488b50204839502874f6488d4a0148894820c6022c49ffcf75e6");
    check(&r).unwrap();
    assert_eq!(chains(&r), [(6.0, load_inc_store("mov rdx, qword ptr [rax+0x20]", "lea rcx, ptr [rdx+0x1]", "mov qword ptr [rax+0x20], rcx", "[rax+0x20]"))]);

    // mov rax, [rsp+8]; add rax, 1; mov [rsp+8], rax: 6 cycles on SKL and ICX; ZEN3 and ADL-P rename the memory (1.00):
    // nothing, also where the static Dependencies limit is 6.00 (ZEN3)
    let memchain = "488b4424084883c001488944240848ffc975ed";
    for arch in ["SKL", "ICX"] {
        let r = analyze(&engine, arch, memchain);
        assert_eq!(chains(&r), [(6.0, load_inc_store("mov rax, qword ptr [rsp+0x8]", "add rax, 0x1", "mov qword ptr [rsp+0x8], rax", "[rsp+0x8]"))], "{arch}");
    }
    for arch in ["ZEN3", "ADL-P"] {
        let r = analyze(&engine, arch, memchain);
        assert_eq!(r.tp, 1.0);
        assert!(r.memory_chains.is_empty(), "{arch}: {:?}", r.memory_chains);
    }

    // no store read by a load: nothing (cmp r8, rdx; jz; mov byte ptr [rdx], 0x2c; inc rdx; dec r15; jnz)
    for arch in ["SKL", "ICX", "ZEN3", "ADL-P", "HSW"] {
        assert!(analyze(&engine, arch, "4939d074fbc6022c48ffc249ffcf75f0").memory_chains.is_empty(), "{arch}");
    }

    // two independent chains of the same length: both
    let r = analyze(&engine, "SKL", "488b4424084883c0014889442408488b5c24104883c30148895c241048ffc975df");
    check(&r).unwrap();
    assert_eq!(r.memory_chains.iter().map(|c| (c.cycles, c.steps[0].address.as_deref().unwrap())).collect::<Vec<_>>(), [(6.0, "[rsp+0x8]"), (6.0, "[rsp+0x10]")]);
    // two of different lengths (add: 6, imul: 8): the longer one only
    let r = analyze(&engine, "SKL", "488b4424084883c0014889442408488b5c2410480fafdb48895c241048ffc975df");
    check(&r).unwrap();
    assert_eq!(r.tp, 8.0);
    let mut imul = load_inc_store("mov rbx, qword ptr [rsp+0x10]", "imul rbx, rbx", "mov qword ptr [rsp+0x10], rbx", "[rsp+0x10]");
    imul[1].1 = 3;
    assert_eq!(chains(&r), [(8.0, imul)]);

    // a read-modify-write (add qword ptr [rsp+8], 1): one instruction; ICX 7 (load-op forwarding 5), ZEN3 renames it
    let rmw = "48834424080148ffc975f5";
    let r = analyze(&engine, "ICX", rmw);
    check(&r).unwrap();
    assert_eq!(chains(&r), [(7.0, vec![("add qword ptr [rsp+0x8], 0x1".to_string(), 7, Some("[rsp+0x8]".to_string()))])]);
    assert!(analyze(&engine, "ZEN3", rmw).memory_chains.is_empty());

    // the store is to another address than the load: no chain (1.00)
    let r = analyze(&engine, "SKL", "488b4424084883c001488944241048ffc975ed");
    assert!(r.tp < 2.0 && r.memory_chains.is_empty());
    // a load and a store through a base register that advances every iteration (add rdi, 8): no chain
    for arch in ["SKL", "ICX", "ZEN3"] {
        assert!(analyze(&engine, arch, "488b074883c0014889074883c70848ffc975ed").memory_chains.is_empty(), "{arch}");
    }
    // a register chain (imul rbx, rbx three times: 9) longer than the memory chain (6): nothing (the critical path names it)
    for arch in ["SKL", "ICX"] {
        let r = analyze(&engine, arch, "488b4424084883c0014889442408480fafdb480fafdb480fafdb48ffc975e1");
        assert_eq!(r.tp, 9.0);
        assert!(r.memory_chains.is_empty(), "{arch}");
    }

    // through two locations in one iteration: [rsp+8] -> [rsp+0x10] -> [rsp+8], 11 cycles
    let r = analyze(&engine, "SKL", "488b4424084889442410488b5c24104883c30148895c240848ffc975e3");
    check(&r).unwrap();
    assert_eq!(r.tp, 11.0);
    let c = chains(&r);
    assert_eq!(c[0].1.iter().filter_map(|s| s.2.as_deref()).collect::<Vec<_>>(), ["[rsp+0x8]", "[rsp+0x10]"]);
    // a load wider than the store (failed forwarding): its delay is in the load's latency (ICX: 4 + 14)
    let r = analyze(&engine, "ICX", "8b44240883c001668944240848ffc975ef");
    check(&r).unwrap();
    assert_eq!((r.tp, chains(&r)[0].1[0].1), (20.0, 18));
    // without a branch (unrolled)
    let r = analyze(&engine, "SKL", "488b4424084883c0014889442408");
    check(&r).unwrap();
    assert_eq!(r.mode, "unroll");
    assert_eq!(chains(&r).len(), 1);
}

#[test]
fn memory_chains_account_for_the_throughput_on_fixtures() {
    let engine = engine();
    let lines: Vec<String> = wuica_testkit::lines_without_json(format!("{}/fixtures/generated/sim_fixtures.jsonl.gz", root())).collect();
    let next = AtomicUsize::new(0);
    let (checked, with_chain) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let failures: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(line) = lines.get(i) else { break };
                let cut = line.find(", \"json\": ").unwrap_or(line.len() - 1);
                let c: serde_json::Value = serde_json::from_str(&format!("{}}}", &line[..cut])).unwrap();
                if c.get("error").is_some_and(|e| !e.is_null()) {
                    continue;
                }
                let o = &c["options"];
                let mut request = Request::new(c["arch"].as_str().unwrap());
                request.hex = c["hex"].as_str().unwrap().to_string();
                request.alignment_offset = o["alignmentOffset"].as_i64().unwrap_or(0);
                request.init_policy = o["initPolicy"].as_str().unwrap_or("diff").to_string();
                request.simple_front_end = o["simpleFrontEnd"].as_bool().unwrap_or(false);
                request.no_micro_fusion = o["noMicroFusion"].as_bool().unwrap_or(false);
                request.no_macro_fusion = o["noMacroFusion"].as_bool().unwrap_or(false);
                let Ok(r) = engine.analyze(&request) else { continue };
                checked.fetch_add(1, Ordering::Relaxed);
                if !r.memory_chains.is_empty() {
                    with_chain.fetch_add(1, Ordering::Relaxed);
                }
                if let Err(e) = check(&r) {
                    failures.lock().unwrap().push(format!("{} {}: {e}", c["file"], c["arch"]));
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    println!("{} cases checked, {} with a memory chain, {} failures", checked.into_inner(), with_chain.load(Ordering::Relaxed), failures.len());
    for f in failures.iter().take(30) {
        println!("  {f}");
    }
    assert!(failures.is_empty());
    assert!(with_chain.into_inner() > 10);
}
