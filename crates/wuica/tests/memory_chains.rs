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
    // the same with the address in rax and lea, without the test before it (whose uop shares ports with lea on ICX: with it, some
    // iterations wait a cycle for a port, 6.13, and the chain alone is no longer 98 % of the throughput)
    let r = analyze(&engine, "ICX", "488b5020488d4a0148894820c6022c49ffcf75ec");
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
    // a load of what two stores wrote (add eax, 1; mov [rsp+8], eax; mov byte ptr [rsp+8], dl): the chain is that of the older one
    // (measured: 19.0 on both; the model has a cycle more on ADL-P)
    for (arch, load) in [("ZEN3", 17), ("ADL-P", 18)] {
        let r = analyze(&engine, arch, "8b44240883c001894424088854240848ffc975ec");
        check(&r).unwrap();
        let steps = load_inc_store("mov eax, dword ptr [rsp+0x8]", "add eax, 0x1", "mov dword ptr [rsp+0x8], eax", "[rsp+0x8]");
        assert_eq!(chains(&r)[0].1, [(steps[0].0.clone(), load, steps[0].2.clone()), steps[1].clone(), steps[2].clone()], "{arch}");
    }
    // the same without a chain (mov [rsp+8], eax; mov rbx, [rsp+8]): the load is named; not where forwarding works (rax)
    for arch in ["ICX", "ZEN3"] {
        let failed = |hex: &str| analyze(&engine, arch, hex).failed_forwards.iter().map(|f| (f.row, f.address.clone().unwrap())).collect::<Vec<_>>();
        assert_eq!(failed("89442408488b5c240848ffc975f2"), [(1, "[rsp+0x8]".to_string())], "{arch}");
        assert_eq!(failed("4889442408488b5c240848ffc975f1"), [], "{arch}");
    }
    // the store is written after older instructions retire (imul rdx, rdx nine times: 27, the critical path): the load waits for
    // them, not for a chain through memory
    for arch in ["ICX", "ZEN3", "ADL-P"] {
        let r = analyze(&engine, arch, "488b44240889442408480fafd2480fafd2480fafd2480fafd2480fafd2480fafd2480fafd2480fafd2480fafd248ffc975ce");
        assert_eq!((r.tp, &r.bottlenecks[..], r.memory_chains.len()), (27.0, &["Dependencies".to_string()][..], 0), "{arch}");
    }
    // the value goes to a multiplication (ICX: a bypass delay of 1 from the integer addition) and comes from a store of 32 bytes
    // (ZEN3: a cycle later): vmovups ymm0, [rsp+0x20]; vpaddd ymm0, ymm0, ymm1; vmulps ymm0, ymm0, ymm2; vmovups [rsp+0x20], ymm0
    for (arch, latencies) in [("ICX", [5, 2, 4, 1]), ("ZEN3", [9, 2, 3, 1]), ("ADL-P", [5, 2, 4, 1])] {
        let r = analyze(&engine, arch, "c5fc10442420c5fdfec1c5fc59c2c5fc1144242048ffc975e7");
        check(&r).unwrap();
        assert_eq!(chains(&r)[0].1.iter().map(|s| s.1).collect::<Vec<_>>(), latencies, "{arch}");
    }
    // without a branch (unrolled)
    let r = analyze(&engine, "SKL", "488b4424084883c0014889442408");
    check(&r).unwrap();
    assert_eq!(r.mode, "unroll");
    assert_eq!(chains(&r).len(), 1);
}

/// Chains through addresses that instructions of the loop compute (ICX, ZEN3, ADL-P, ADL-E compare addresses by value since model
/// round 16; SKL compares registers): the store and the load that are named, their latencies, and no chain where the CPU renames
/// the memory (the store of the iteration before: distance 1 is renamed, distance 2 is not on ZEN3, ADL-P and ADL-E).
#[test]
fn chains_through_addresses_that_move() {
    let engine = engine();
    let run = |arch: &str, hex: &str| {
        let r = analyze(&engine, arch, hex);
        check(&r).unwrap();
        r
    };
    let chain = |cycles: f64, steps: &[(&str, i64, Option<&str>)]| vec![(cycles, steps.iter().map(|(l, n, a)| (l.to_string(), *n, a.map(str::to_string))).collect::<Vec<_>>())];

    // a pointer that moves: mov rax, [rdi]; add rax, 1; mov [rdi+8], rax; add rdi, 8; dec rcx; jnz
    let pointer = "488b074883c001488947084883c70848ffc975ec";
    // the pointer from lea: lea rsi, [rdi+8]; mov rax, [rdi]; add rax, 1; mov [rsi], rax; mov rdi, rsi; dec rcx; jnz
    let lea = "488d7708488b074883c0014889064889f748ffc975ea";
    // a stack frame that moves: sub rsp, 16; mov rax, [rsp+16]; add rax, 1; mov [rsp], rax; dec rcx; jnz
    let frame = "4883ec10488b4424104883c0014889042448ffc975ea";
    // push rax; add rax, 1; mov [rsp], rax; pop rax; dec rcx; jnz
    let push_pop = "504883c001488904245848ffc975f1";
    // an index that counts down: mov rax, [rdi+rcx*8]; add rax, 1; mov [rdi+rcx*8-8], rax; dec rcx; jnz
    let index = "488b04cf4883c001488944cff848ffc975ee";
    let add = ("add rax, 0x1", 1, None);
    for (hex, load, address, store) in [
        (pointer, "mov rax, qword ptr [rdi]", "[rdi]", "mov qword ptr [rdi+0x8], rax"),
        (lea, "mov rax, qword ptr [rdi]", "[rdi]", "mov qword ptr [rsi], rax"),
        (frame, "mov rax, qword ptr [rsp+0x10]", "[rsp+0x10]", "mov qword ptr [rsp], rax"),
        (index, "mov rax, qword ptr [rdi+rcx*8]", "[rdi+rcx*8]", "mov qword ptr [rdi+rcx*8-0x8], rax"),
    ] {
        // ICX has no memory renaming: 4 (forwarding) + 1 + 1
        let r = run("ICX", hex);
        assert_eq!((r.tp, chains(&r)), (6.0, chain(6.0, &[(load, 4, Some(address)), add, (store, 1, None)])), "{hex}");
        // renamed (ADL-P does not rename a load with an index)
        for arch in ["ZEN3", "ADL-P", "ADL-E"] {
            let r = run(arch, hex);
            if (arch, hex) == ("ADL-P", index) {
                // (the add of a small constant is done at renaming; the store gets its value a cycle later, foldedStoreDataDelay)
                assert_eq!(chains(&r), chain(6.0, &[(load, 5, Some(address)), (store, 1, None)]));
            } else {
                assert!(r.tp < 2.0 && r.memory_chains.is_empty(), "{arch} {hex}: {} {:?}", r.tp, r.memory_chains);
            }
        }
    }
    // (the operand of pop is implicit, so its address is not in the label that `check` looks at)
    let r = analyze(&engine, "ICX", push_pop);
    assert_eq!((r.tp, chains(&r)), (6.0, chain(6.0, &[("pop rax", 4, Some("[rsp]")), add, ("mov qword ptr [rsp], rax", 1, None)])));
    for arch in ["ZEN3", "ADL-P", "ADL-E"] {
        assert!(run(arch, push_pop).memory_chains.is_empty(), "{arch}");
    }
    // the 12 original Intel configurations compare registers: a pointer that moves gives no chain
    for arch in ["SKL", "HSW", "ICL", "CLX"] {
        assert!(run(arch, pointer).memory_chains.is_empty(), "{arch}");
        assert!(run(arch, frame).memory_chains.is_empty(), "{arch}");
    }

    // the store of two iterations before (mov [rdi+16], rax): one chain over two iterations
    let two = "488b074883c001488947104883c70848ffc975ec";
    for (arch, forward, eliminated, cycles) in [("ICX", 4, false, 3.0), ("ZEN3", 6, false, 4.0), ("ADL-P", 5, true, 3.0), ("ADL-E", 5, false, 3.5)] {
        let mut steps = vec![("mov rax, qword ptr [rdi]", forward, Some("[rdi]"))];
        steps.extend((!eliminated).then_some(add));
        steps.push(("mov qword ptr [rdi+0x10], rax", 1, None));
        assert_eq!(chains(&run(arch, two)), chain(cycles, &steps), "{arch}");
    }
    // a store that is narrower than the load: forwarding fails, and that is in the load's latency (mov [rdi+8], eax)
    let narrow = "488b074883c0018947084883c70848ffc975ed";
    for (arch, load) in [("ICX", 18), ("ZEN3", 17), ("ADL-P", 20), ("ADL-E", 20)] {
        assert_eq!(chains(&run(arch, narrow))[0].1[0], ("mov rax, qword ptr [rdi]".to_string(), load, Some("[rdi]".to_string())), "{arch}");
    }
    // a vector (no memory renaming on any CPU): movups xmm0, [rdi]; paddd xmm0, xmm1; movups [rdi+16], xmm0; add rdi, 16; ...
    let vector = "0f1007660ffec10f1147104883c71048ffc975ec";
    for (arch, forward) in [("ICX", 4), ("ZEN3", 8), ("ADL-P", 5), ("ADL-E", 5)] {
        let steps = [("movups xmm0, xmmword ptr [rdi]", forward, Some("[rdi]")), ("paddd xmm0, xmm1", 1, None), ("movups xmmword ptr [rdi+0x10], xmm0", 1, None)];
        assert_eq!(chains(&run(arch, vector)), chain((forward + 2) as f64, &steps), "{arch}");
    }

    // no chain: the load reads what no store wrote (mov [rdi], rax after the load of [rdi]; add rdi, 8), and two pointers that were
    // set up outside the loop are different addresses (mov rax, [rdi]; add rax, 1; mov [rsi], rax; add rdi, 8; add rsi, 8)
    for hex in ["488b074883c0014889074883c70848ffc975ed", "488b074883c0014889064883c7084883c60848ffc975e9"] {
        for arch in ["SKL", "ICX", "ZEN3", "ADL-P", "ADL-E"] {
            let r = run(arch, hex);
            assert!(r.tp < 2.0 && r.memory_chains.is_empty(), "{arch} {hex}");
        }
    }
}

/// A long block in which each load starts a chain of its own through much of the block: all chains of a block of 200
/// instructions, and an end to the search in one of 9,900 (without it about 12 million steps, a response of 430 MB).
#[test]
fn the_steps_of_all_chains_have_a_limit() {
    let engine = engine();
    // mov [rax], eax; mov rax, [rax]; mov [rax+4], ebx; mov rbx, [rbx+3]; ...; jnz to the start
    let units = ["8900", "488b00", "895804", "488b5803"];
    let block = |n: usize| {
        let mut hex: String = (0..n).map(|i| units[i % 4]).collect();
        let len = hex.len() as i32 / 2 + 6;
        hex.push_str("0f85");
        (-len).to_le_bytes().iter().for_each(|b| hex.push_str(&format!("{b:02x}")));
        hex
    };
    for arch in ["ZEN3", "ADL-P"] {
        let n_steps = |r: &Response| r.memory_chains.iter().map(|c| c.steps.len()).sum::<usize>();
        let short = analyze(&engine, arch, &block(200));
        assert!(short.memory_chains.len() >= 50 && n_steps(&short) < 10_000, "{arch}: {}", short.memory_chains.len());
        let long = analyze(&engine, arch, &block(9900));
        check(&long).unwrap();
        assert!((10_000..20_000).contains(&n_steps(&long)), "{arch}: {} steps", n_steps(&long));
    }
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
