# The rules of the four new models

ZEN3, ADL-P, ICX and ADL-E are uiCA's Intel models plus the rules below. This file lists each rule once: what the hardware does,
how we know it, and what it is worth. [DESIGN.md](DESIGN.md#model-round-17) has the values, `crates/wuica-core/src/config.rs`
the exact definitions.

**What is listed.** Every parameter whose value in one of the four models occurs in none of the 12 original Intel configurations
(SNB to TGL, RKL): 134 parameters (ZEN3 63, ADL-P 71, ICX 45, ADL-E 44). `tests-js/web_rules_doc.mjs`
computes this list from `data/uarch.json` and fails if one is missing here. The smaller numbers in
[ACCURACY.md](ACCURACY.md#fewer-rules) (58, 63, 42, 36; ADL-P has lost one more since) leave out the parameters in which the original models differ among
themselves, such as widths, and two that only make ADL-E's tables. Parameters that form one rule share a row. Names, port lists
and widths are in "Plain facts" at the end.

**Evidence.**

- **observed**: probe loops isolate it, or hardware counters show it.
- **documented**: a document says so; it is named.
- **fitted**: chosen because throughputs come out better, or no cause is known.
- **unknown**: no source found. On ADL-E these are values that came with the copy of ADL-P's configuration and were never
  measured on the E-core.

If a rule is observed but its number is a fit, the number has a row of its own. Sources in brackets: F is the comment at the
parameter in `microArchConfigs.py` of the [fork](https://github.com/jtl06/uiCA) at commit `e06d99f`; other commits are the
fork's; the documents are those in this folder. "Probe loops, round 17" are the working notes of that round, which are not in
the repository. SOG 19h is AMD's Software Optimization Guide for Family 19h. "Model round 17" of DESIGN.md marks its fits and
says that the other numbers and rules there were read from probe loops.

The 97 rows below, counted once per CPU:

| Evidence | ZEN3 | ADL-P | ICX | ADL-E | All |
|---|---:|---:|---:|---:|---:|
| observed | 40 | 39 | 30 | 18 | 127 |
| documented | 3 | 0 | 0 | 0 | 3 |
| fitted | 7 | 3 | 5 | 2 | 17 |
| unknown | 1 | 3 | 0 | 8 | 12 |
| all | 51 | 45 | 35 | 28 | 159 |

**Worth.** What the predictions lose when the parameters of the row go back to uiCA's values and all else stays. Measured at
commit `a7372f4` (the power limiter: after its new weights) on the development loops of the third set (791 on ZEN3, 719 on ADL-P, 825 on ICX; 1,000 cycles). `-1.7 / +0.65 / 46`
means: 1.7 points fewer loops within 10 % (mean of the libraries), 0.65 points more mean error, 46 predictions changed.
Without any change: 87.7 % and 4.4 % (ZEN3), 97.1 % and 2.3 % (ADL-P), 95.8 % and 2.9 % (ICX). "No loop": no prediction changes.
There are no measurements for ADL-E in this set, so its column only counts how many of ADL-P's 719 loops get another prediction;
[ACCURACY-HISTORY.md](ACCURACY-HISTORY.md#round-15) has what the steps of round 15 gave on measured loops.

Two cautions. The rules were made with these loops in view, so the numbers say what a rule does for them, not how well it
carries over to other code. And rules overlap: a rule can be worth little alone because another one covers for it.

## The rules

### Loads and stores

| Rule | Parameters | CPUs | Evidence | Worth |
|---|---|---|---|---|
| A load that reads what an earlier store wrote gets the value from the register that was stored, without a delay (memory renaming). | `memoryRenaming` | ZEN3, ADL-P, ADL-E | **observed** (ZEN3, ADL-P): store-reload chains run at 1 cycle, 7 on ICX [F; `8aa1dec`]; **observed** (ADL-E): four and eight chained pairs of store and reload take 2.0 and 4.1 cycles [F] | ZEN3 -1.7 / +0.65 / 46; ADL-P -1.4 / +0.85 / 47; ADL-E 44 loops change (with the next four rows) |
| Only loads and stores of some widths are renamed: 32 and 64 bits on ZEN3, also 8 on ADL-P. | `memRenamingWidths` | ZEN3, ADL-P, ADL-E | **observed** (ZEN3, ADL-P): the chains with other widths take 6.7 to 8.9 cycles [F; `a5ef6c2`]; **unknown** (ADL-E): ADL-P's value | ZEN3 -0.1 / 0 / 5; ADL-P 0 / +0.01 / 4; ADL-E 5 loops change |
| A 64-bit sum of the renamer that is stored with fewer bits is not renamed. | `memRenamingFoldedCheck` | ADL-P | **observed**: `mov eax,[m]; add rax,1; mov [m],eax` takes 7.3 cycles, 1 with a 32-bit add [F; `a5ef6c2`] | ADL-P no loop |
| A load with an index register or relative to RIP is not renamed. | `memRenamingSimpleAddress` | ADL-P | **observed**: 65 loops: 6.0 to 8.1 cycles with an index, 1 to 2 without [F] | ADL-P no loop |
| A load that finds its store only by the computed address is renamed only from the latest execution of the store. | `memRenamingLatestStore` | ZEN3, ADL-P, ADL-E | **observed**: 457 probe loops on the four CPUs [ACCURACY-HISTORY, Round 16] | ZEN3 no loop; ADL-P no loop; ADL-E no loop |
| A load finds its store by the value of the address, not by how the address is written. | `canonicalAddresses` | ZEN3, ADL-P, ICX, ADL-E | **observed**: chains through advancing pointers, stack frames and LEA; 148 probe loops per CPU [ACCURACY-HISTORY, Round 16; DESIGN, Canonical addresses] | ZEN3 no loop; ADL-P no loop; ICX no loop; ADL-E no loop |
| Two loads from an address that was not written in between give the same value, so a pointer that is loaded again is the same pointer. | `loadValueNumbering` | ZEN3, ADL-P, ICX, ADL-E | **observed** (ICX): `mov rdi,[r12]; add qword ptr [rdi],1` is a chain of 6 to 7 cycles [`a5ef6c2`]; **unknown** (ZEN3, ADL-P, ADL-E): switched on with ICX; no measurement of its own found | ZEN3 -0.1 / 0 / 2; ADL-P 0 / 0 / 2; ICX 0 / 0 / 4; ADL-E 1 loop changes |
| A load gets the value of a store 6 cycles after the data is ready on ZEN3, 5 on ADL-P and ADL-E (uiCA: 4). | `storeForwardDelay` | ZEN3, ADL-P, ADL-E | **observed** (ZEN3): `mov [m],rax; add rax,[m]` takes 8.24 cycles [F]; **fitted** (ADL-P): 5 fits random loops better than 4 [F]; **unknown** (ADL-E): ADL-P's value | ZEN3 -1.0 / +0.14 / 58; ADL-P -0.2 / +0.04 / 41; ADL-E 30 loops change |
| The same delay for read-modify-write instructions: 3 on ZEN3, 5 on ICX, and 1 more on ADL-P and ADL-E if the operation is one uop. | `rmwForwardDelay`, `simpleRMWForwardDelay` | ZEN3, ADL-P, ICX, ADL-E | **observed** (ZEN3): 8- and 16-bit chains take 6.9 and 6.3 cycles [F]; **observed** (ADL-P): such chains take 7.3 cycles [F]; **fitted** (ICX): fits short loops and most random ones; the real delay depends on when the load executes [F]; **unknown** (ADL-E): ADL-P's value | ZEN3 no loop; ADL-P 0 / 0 / 4; ICX 0 / 0 / 4; ADL-E no loop |
| Forwarding into a vector register takes 2 cycles more, into a YMM register 3. | `vectorStoreForwardDelay` | ZEN3 | **observed**: 27 forwarding probes, all within 1 cycle [F] | ZEN3 -0.7 / +0.11 / 41 |
| A load forwards from a store that contains its bytes, also at another offset. | `storeForwardOverlap` | ZEN3, ADL-P, ICX, ADL-E | **observed** (ZEN3, ADL-P, ICX): chains such as `mov [m],rax; add eax,[m+4]` [F]; **unknown** (ADL-E): ADL-P's value | ZEN3 -0.3 / +0.10 / 6; ADL-P -0.2 / +0.04 / 4; ICX -0.4 / +0.17 / 7; ADL-E 2 loops change |
| A load that needs bytes from a store and cannot get all of them waits until the store is in the cache. Stores get there in order after they retire. | `storeForwardFailCommit` | ADL-P, ICX, ADL-E | **observed** (ADL-P, ICX): fresh probes within 5 %: ADL-P 32 to 244 of 356, ICX 37 to 219 of 340 [F]; **observed** (ADL-E): 72 loops [F] | ADL-P -0.1 / +0.12 / 7; ICX -0.1 / +0.14 / 8; ADL-E 7 loops change (ADL-P with the next row) |
| Two details of this rule: a load that gets a part of its bytes from the store, and which bytes of a 32-byte store forward. | `storeForwardPartialDelay`, `storeForwardWideCross` | ADL-P | **observed**: probe loops, round 17 [F] | first: ADL-P 0 / 0 / 4; second: ADL-P no loop |
| The same on ZEN3, where stores go through a write buffer that merges neighbors. | `storeWriteBuffer` | ZEN3 | **observed**: probe loops, round 17; a load wider than its store takes 18 cycles [F] | ZEN3 -0.7 / +0.14 / 7 |
| The size of that write buffer: 5 entries, blocks of 32 bytes. | - (numbers of `storeWriteBuffer`) | ZEN3 | **fitted**: "little support" in the source [F] | no switch of its own |
| A loop that appends to a stream reads the bytes that it wrote last, although the step is not known. | `storeForwardAppend` | ZEN3, ADL-P | **observed**: ADL-P: mean error of 52 loops 76 to 14 %; the conditions that select the loops are cautious choices, not measured [F] | ZEN3 no loop; ADL-P no loop |
| Stores leave the store queue in program order, one run of stores to a 32-byte block per cycle. | `storeCommitRule` | ZEN3 | **observed**: 394 store probes, within 5 %: 186 to 341 [F] | ZEN3 -1.9 / +0.62 / 18 |
| A load cannot start in some of the cycles in which stores leave the queue. | `storeCommitBlocksLoads` | ZEN3 | **observed**: two byte stores and 2, 4, 6, 8 loads: 2.5, 3.4, 3.9, 4.5 cycles [F] | ZEN3 -0.2 / +0.03 / 5 |
| A load that crosses a cache line keeps its port busy for 2 cycles (ZEN3, ICX) or 3 (ADL-P). | `splitLoadCycles` | ZEN3, ADL-P, ICX, ADL-E | **observed** (ZEN3, ADL-P, ICX): loops of 4 to 8 crossing loads [F; ACCURACY-HISTORY, Round 9]; **unknown** (ADL-E): ADL-P's value | ZEN3 -0.1 / +0.03 / 7; ADL-P 0 / +0.01 / 5; ICX -0.1 / 0 / 6; ADL-E 4 loops change |
| Three loads per cycle need three banks: 16 banks of 4 bytes, two reads each. Otherwise two loads per cycle. | `loadBanks`, `loadLineSlots` | ADL-P | **observed**: the 57 loops where this rule and the older rule by lines disagree, within 5 %: 1 to 44 [F] | ADL-P 0 / 0 / 1; against the older rule by lines ADL-P -0.6 / +0.16 / 116 |
| Two stores of a cycle are to one line if their addresses are, with the offsets that the renamer knows. | `storePairFoldedOffsets` | ADL-P | **observed**: a copy loop with `add rax,32` takes 0.67 to 0.74 cycles, 1.00 without the rule [F] | ADL-P -0.3 / +0.06 / 8 |
| Loads and stores hold an entry of the load buffer and store buffer from issue to retirement (ADL-P 192 and 112, ICX 128 and 72). | `loadBufferSize`, `storeBufferSize` | ADL-P, ICX | **observed**: the step is between 192 and 193 loads and so on, with 9 load forms and 10 store forms [F] | ADL-P no loop; ICX +0.2 / -0.03 / 6 |
| A load holds one of 44 entries until 9 cycles after its dispatch. | `loadQueueSize`, `loadQueueHold` | ZEN3 | **observed**: probe loops, round 17 [DESIGN, Model round 17] | ZEN3 -0.9 / +0.12 / 20 |
| A load with a scaled index, or with base, index and displacement, takes 1 cycle more. | `complexAddressLoadDelay` | ZEN3 | **observed**: 76 address chains; the AMD guide (SOG 19h, 2.6.2) gives 4 or 5 cycles [F; ACCURACY-HISTORY, Known errors as of round 16] | ZEN3 -1.3 / +0.13 / 235 |

### Issue, registers and queues

| Rule | Parameters | CPUs | Evidence | Worth |
|---|---|---|---|---|
| An issue group has at most 3 uops for the load ports. | `memOpsPerGroup` | ZEN3 | **observed**: probe loops, round 17 [DESIGN, Model round 17] | ZEN3 -2.2 / +0.15 / 213 |
| Loads are spread over the load ports within their group only. | `aguGroupPort` | ZEN3 | **observed**: probe loops, round 17 [DESIGN, Model round 17] | ZEN3 -0.8 / +0.16 / 204 |
| Read-modify-writes, CMOVcc from memory and most integer instructions with an indexed address take two issue slots. | `twoSlotIndexedMem` | ZEN3 | **observed**: probe loops, round 17 [DESIGN, Model round 17; ACCURACY, Round 17] | ZEN3 -1.2 / +0.11 / 124 |
| Microcoded instructions are dispatched alone; some short ones block a known number of cycles. | `microcodeAlone`, `microcodeDispatch` | ZEN3 | **observed**: probe loops, round 17 [DESIGN, Model round 17] | ZEN3 +0.1 / +0.05 / 16; list alone ZEN3 -0.2 / +0.04 / 12 |
| An instruction with more than two macro-ops is microcoded. | `microcodeOps` | ZEN3 | **fitted**: chosen on random loops [F] | cannot be switched off alone. With the row above: ZEN3 -0.4 / +0.15 / 28 |
| PUSH, POP, CALL and RET cause no stack-synchronization uop. | `noStackSyncUops` | ZEN3 | **observed**: loops with RSP take what the same loops with R14 take; CALL and RET were not measured [F] | ZEN3 no loop |
| At most two unlaminated uops are issued per cycle, and such a uop starts in the first three queue entries of its group. | `unlaminatedPerCycle`, `unlaminatedStartEntries` | ADL-P | **observed**: loops within 5 %: 5 to 44 of 48; positions: 58 of 62 within 3 % [F] | ADL-P -1.1 / +0.32 / 29 |
| A compare with an indexed operand stays one uop if it is fused with a branch. | `fusedCompareNotUnlaminated` | ADL-P | **observed**: probe loops with CMP and TEST, 8 to 64 bits, round 17 [F] | ADL-P -0.5 / +0.02 / 2 |
| Integer uops wait in a queue per group of ports, and issue stops when one queue is full. | `schedulerQueues` | ZEN3, ADL-P, ICX, ADL-E | **observed** (ADL-P, ICX): window probes, 717 on ICX; the sizes put the start of the slowdown where it was measured [F; ACCURACY-HISTORY, Round 14]; **observed** (ADL-E): window probes, all 42 for the integer queues within 5 % [F]; **documented** (ZEN3): four queues of 24 (SOG 19h, 2.10.1); the model has 26, which has no effect since `queueBinding` counts for itself [F] | ZEN3 -4.5 / +1.04 / 308; ADL-P -6.3 / +1.37 / 411; ICX -6.3 / +1.34 / 557; ADL-E 456 loops change (ZEN3 with the next row) |
| The integer uops of a group are bound together to the four queues, by how full these were 3 cycles before. | `queueBinding` | ZEN3 | **observed**: one ALU uop per queue and cycle, the choice at issue; the numbers 3 and 3 were chosen with probes, 24 is SOG 19h, 2.10.1 [F; ACCURACY, Round 17] | ZEN3 -2.3 / +0.57 / 310 |
| Two FP schedulers, chosen by the parity of the dispatch slot. Later uops wait in a queue in front of them. | `fpSchedulers`, `fpSchedulerPorts` | ZEN3 | **observed**: probe loops, round 17 [DESIGN, Model round 17] | ZEN3 -6.5 / +1.17 / 349 (without any FP scheduler) |
| Waiting FP uops go to the emptier scheduler, and a scheduler takes new uops directly only below 26. | - | ZEN3 | **fitted**: the correct rule is not known [DESIGN, Model round 17; ACCURACY, Round 17] | no switch of its own |
| At most 26 of the waiting vector uops can be dispatched; the others wait in order. | `fpSchedulerSize`, `fpSchedulerPorts` | ADL-E | **fitted**: 16 of 26 probes; "only roughly set" [F] | ADL-E 234 loops change |
| Moves from general-purpose to vector registers take no entry in an FP scheduler. | `gprToVecNoFpEntry` | ZEN3 | **observed**: probe loops with long bodies, round 17 [DESIGN, Model round 17] | ZEN3 -0.4 / +0.04 / 40 |
| Uops that write a vector register take one of a limited number of physical registers. | `vecRegFileSize` | ADL-P, ICX, ADL-E | **observed** (ADL-P): the slowdown starts at 286, 142 and 93 fillers with 1, 2 and 3 registers each [F]; **observed** (ADL-E): 18 of 18 window probes [F]; **observed** (ICX): window probes; the size of 192 is a fit together with the delay below [F] | ADL-P 0 / +0.01 / 10; ICX -0.8 / +0.27 / 108; ADL-E 27 loops change (all vector register parameters together) |
| The register file counts names: moves and zeroed registers take none. | `vecRegMap` | ZEN3 | **observed**: probe loops, round 17 [F; ACCURACY, Round 17] | ZEN3 -3.7 / +0.69 / 261; without any limit on vector registers ZEN3 -10.9 / +2.12 / 260 |
| The size of that file, 156, with the delay of 6 cycles before a freed register is used again. | `vecRegFileSize`, `vecRegFreeDelay` | ZEN3 | **fitted**: right only as a pair [F; ACCURACY, Round 17] | against 160 registers and no delay: ZEN3 -3.0 / +0.65 / 260; without the delay ZEN3 -1.8 / +0.48 / 259 |
| A freed vector register can be used again only some cycles after retirement (ADL-P and ADL-E 10, ICX 7). | `vecRegFreeDelay` | ADL-P, ICX, ADL-E | **fitted** (ADL-P): ZEN3's older value, which reproduces the jump in the probes [F]; **fitted** (ICX): fit to step probes [F; ACCURACY, Round 17]; **unknown** (ADL-E): ADL-P's value | ADL-P 0 / +0.01 / 9; ICX 0 / +0.08 / 106; ADL-E 27 loops change |
| Values that only pass between the uops of one instruction take a vector register too. | `splitLoadAllocatesReg`, `internalUopAllocatesReg` | ADL-P, ICX | **observed**: 45 forms, within 5 %: ADL-P 22 to 106 of 197 loops, ICX 5 to 212 of 305 [F] | ADL-P 0 / 0 / 7; ICX -0.5 / +0.06 / 42 |
| A uop retires 7 cycles after its result. | `retireDelay` | ICX | **observed**: the same 7 in probes of the reorder buffer, load buffer and store buffer [F] | ICX -0.4 / +0.09 / 345 |

### What the renamer does by itself

| Rule | Parameters | CPUs | Evidence | Worth |
|---|---|---|---|---|
| Adding a small constant (ADD, SUB, INC, DEC, LEA) takes no execution. | `renameImmediateFolding` | ADL-P | **observed**: a chain of such adds runs faster than one per cycle; uops.info lists no uop [`81fee10`; F] | ADL-P -0.3 / +0.13 / 69 (with the next row) |
| A shift of such a sum gets it 2 cycles late and holds its port for 2 cycles. | `foldedShiftDelay`, `foldedShiftPortCycles` | ADL-P | **observed**: `add r,2; shl r,5` takes 3 cycles; K pairs of LEA and SHR take K + 0.5 cycles [F] | ADL-P -0.1 / +0.04 / 3 |
| `mov eax,eax` is eliminated. | `sameRegMoveEliminated` | ZEN3 | **observed**: `mov r11d,r11d; sub r11,r12` takes 1 cycle [F; `b039cbd`] | ZEN3 0 / 0 / 3 |
| MOVZX from SPL to R15B is executed. | `movzxLow4NotEliminated` | ADL-P | **observed**: all 16 sources [F] | ADL-P 0 / 0 / 10 |
| A move in the fourth slot of its group is executed. | `moveElimBlockedSlots` | ICX | **observed**: counter of executed uops on 51 loops. In the groups of the model the rule gives the exact count on only 17 of them (slot five: 30) [F] | ICX -2.6 / +1.00 / 422 |
| POPCNT, LZCNT, TZCNT and mask blends do not wait for their destination. | `zeroLatencyDestNotRead` | ADL-P, ICX, ADL-E | **observed**: four adds and a POPCNT: 1.4 to 1.9 cycles, 5 if it waited [F] | ADL-P -0.2 / +0.15 / 7; ICX -0.4 / +0.05 / 11; ADL-E 5 loops change |
| Vector zeroing idioms take no execution port. | `gmZeroIdiomNoPort` | ZEN3, ADL-E | **observed**: ZEN3: probe loops, round 17; ADL-E: eight alone take 2.00 cycles [F] | ZEN3 0 / +0.01 / 12; ADL-E 45 loops change |
| ROUNDPS, ROUNDPD, VPERMQ and VPERMPD wait for their old destination. | `gmDestFalseDep` | ADL-E | **observed**: probe loops, round 15 [ACCURACY-HISTORY, Round 15] | ADL-E 1 loop changes |
| Legacy MOVSS and MOVSD between registers wait for their old destination. | `movssMergeLatency` | ADL-P, ADL-E | **observed** (ADL-E): four in a row take 4.01 cycles [F]; **unknown** (ADL-P): no measurement found (the instructions keep the upper part of the register) | ADL-P no loop; ADL-E no loop |
| The flags are one register: INC, DEC, rotates and other partial writers form a chain. | `gmFlagMerge` | ADL-E | **observed**: four pairs with ADC take 13.00 cycles for each of these [F] | ADL-E 73 loops change |
| What the four models do with the tables: the measured throughput limits microcoded instructions, moves of a register to itself are executed, shifts by CL do not read the flags. | `experimental` | ZEN3, ADL-P, ICX, ADL-E | **observed** (ZEN3, ADL-P, ICX): loops with these instructions [`26b48f6`, `b039cbd`, `a5ef6c2`]; **unknown** (ADL-E): ADL-P's value | ZEN3 -0.3 / +0.06 / 12; ADL-P -3.3 / +1.08 / 83; ICX -0.8 / +0.38 / 77; ADL-E 379 loops change |

### Ports and dispatch

| Rule | Parameters | CPUs | Evidence | Worth |
|---|---|---|---|---|
| A uop takes the port of its rank among the like uops of the last two issue slots; eliminated ones count. | `portAssignment`, `portRankWindow`, `portRankEliminated` | ADL-P, ICX | **observed**: port counters: exact for 956 of 956 loops on ADL-P, 914 of 936 on ICX (364 and 412 before) [F] | ADL-P -0.9 / +0.39 / 466; ICX -2.8 / +0.61 / 637 (against uiCA's rule for the slots; `portAssignment` cannot be switched off: 255 loops give no result) |
| A uop goes to the port where the fewest uops wait. | `portAssignment` | ADL-E | **fitted**: chosen with the ports for throughput probes; the chip binds some uops worse [ACCURACY-HISTORY, Round 15 and Known errors] | ADL-E 564 loops change |
| The branch that closes the loop runs on one port, 6 or the jump port D. Two of them per cycle can also use port 0 (ADL-P). | `takenBranchPort`, `secondTakenBranchPort` | ADL-P, ADL-E | **observed** (ADL-P): port counters; a loop of 3 fused uops takes 0.56 cycles [F; `86ce3ad`]; **observed** (ADL-E): 16 adds and a taken jump take 4.5 cycles [F] | ADL-P 0 / +0.05 / 202; ADL-E no loop (the port 0 alone ADL-P -0.3 / +0.05 / 4) |
| Branches run on ALU0 and a branch unit, two per cycle; a fused ALU-and-branch pair needs ALU0 or ALU3. | `branchPorts`, `fusedALUBranchPorts` | ZEN3 | **documented**: SOG 19h, 2.10.2, for the branch ports; ALU3 for fused pairs from loops of round 17 [F] | ZEN3 -0.4 / +0.19 / 219 |
| CMP and TEST with memory operands and more ALU instructions fuse with a branch. | `amdBranchFusionRules` | ZEN3 | **documented**: SOG 19h, 2.8.5; also the counter of retired macro-ops on 29 loops [F] | ZEN3 -0.8 / +0.20 / 36 |
| A port cannot deliver two results in one cycle. General-purpose results count (ADL-P port 1; ICX ports 0, 1, 5, also flags). | `wbConflictPorts`, `wbGprOnly`, `wbFlags` | ZEN3, ADL-P, ICX | **observed** (ZEN3): probe loops with ALU1, round 17 [F]; **observed** (ADL-P): a chain of adds next to K multiplies slows by 0.3, 0.7, 1.2 cycles [F]; **observed** (ICX): a 1-cycle uop waits for every younger 3-cycle uop of the port; 311 random loops within 5 %: 139 to 159 [F] | ZEN3 -1.4 / +0.21 / 70; ADL-P -0.6 / +0.14 / 73; ICX -3.0 / +0.50 / 166 (all parameters of write-back conflicts together) |
| The same on the FP ports: FMA, other uops of 2 or more cycles, and 1-cycle uops conflict with each other. | `wbConflictPorts`, `wbFmaOnly`, `wbLatClasses` | ADL-E | **observed**: chains of merges next to one FP operation, 0.2 to 0.3 cycles slower [F] | ADL-E 185 loops change |
| A uop with two results claims the cycle of the first one. | `wbFirstResult` | ZEN3, ADL-P, ICX | **observed** (ZEN3): widening multiplies, 153 of 153 probes [F]; **observed** (ADL-P): 109 loops with MULX and other uops for port 1, within 5 %: 73 to 102 [probe loops, round 17]; **observed** (ICX): hash loops with the multiply replaced by other uops [probe loops, round 17] | ZEN3 +0.1 / +0.05 / 33; ADL-P -0.1 / -0.01 / 27; ICX 0 / 0 / 1 |
| The same for the other instructions with two latencies (BLSR, ANDN, BTS, ...). | - (part of `wbFirstResult`) | ZEN3 | **fitted** [F] | no switch of its own |
| How often younger uops overtake one that waits for a free result cycle: 4 (ZEN3), 16 (ADL-P), 71 (ICX). | `wbMaxOvertakes` | ZEN3, ADL-P, ICX | **observed** (ZEN3, ICX): probe loops, round 17 [F; DESIGN, Model round 17]; **fitted** (ADL-P): the probes fit every limit from 2 to 32 [F; ACCURACY, Round 17] | ZEN3 -0.3 / +0.09 / 26; ADL-P -0.1 / +0.09 / 13; ICX -0.1 / +0.02 / 3 |
| The uop with the loop branch takes no part in these conflicts. | `wbNoLoopBranch` | ICX | **fitted**: stands in for the port of the branch, which the model gets wrong [DESIGN, Model round 17; ACCURACY, Known errors] | ICX -0.1 / 0 / 29 |
| Eight general-purpose registers can be read per cycle. | `gprReadPorts` | ICX | **observed**: about 430 loops, then 150 fresh random ones, within 10 %: 58 to 76 % [F] | ICX -0.5 / +0.06 / 86 |
| The integer divider is a unit of its own behind port 1. | `intDividerPort` | ADL-P, ICX | **observed** (ADL-P): divides next to 3 to 11 uops for port 1 [F]; **observed** (ICX): probe loops, round 17 [DESIGN, Model round 17] | ADL-P 0 / +0.09 / 7; ICX 0 / +0.05 / 7 |
| Some instructions share one unit: the lane-crossing ones on ZEN3, SHA256RNDS2 and SHA1RNDS4 on ADL-P and ICX. | `sharedThroughputKeys` | ZEN3, ADL-P, ICX | **observed** (ZEN3): 58 probe loops: two kinds together take the sum of their times [F; ACCURACY-HISTORY, Known errors as of round 16]; **observed** (ICX): one of the two every 3 cycles [F]; **unknown** (ADL-P): each kind alone was measured (one every 3 cycles), that they share was not [F] | ZEN3 -0.7 / +0.15 / 32; ADL-P no loop; ICX no loop |

### Delays between units, multiplies, microcode

| Rule | Parameters | CPUs | Evidence | Worth |
|---|---|---|---|---|
| A value that passes between the integer and FP units comes 1 cycle later (ZEN3), or up to 3 later from FP to integer (ADL-E). | `domainBypassDelay`, `domainBypassDelayMap` | ZEN3, ADL-E | **observed** (ZEN3): alternating chains take 8.0 cycles, 4.0 with one kind [F; ACCURACY-HISTORY, Rounds 10 and 13]; **observed** (ADL-E): alternating chains; FP instructions that were not probed get 3 [F] | ZEN3 -0.4 / +0.07 / 89; ADL-E 45 loops change |
| MOVSS and MOVSD between registers belong to the integer side. | `scalarMoveIntDomain` | ADL-E | **observed**: ADDPS, MOVSS, ADDPS chains take 7 cycles [F] | ADL-E 1 loop changes |
| A move between general-purpose and vector registers takes 5 cycles each way. | `gprVecLatencyOverrides` | ADL-E | **observed**: the round trip of 10 cycles; the split 5 + 5 is an assumption [F] | ADL-E 70 loops change |
| What a vector uop waits for a value of another unit depends on the pair of units (table of 7 x 6). | `vecBypassCosts` | ICX | **observed**: 2,100 loops, then 350 fresh ones, within 5 %: 136 to 306 [F] | ICX -1.4 / +0.31 / 199 |
| An FP add of 2 cycles reaches other kinds of uops 1 cycle later, and this holds for all their inputs. | `fastAddBypassDelay`, `fastAddDelaysAllInputs` | ADL-P | **observed**: 14 pairs; a chain of eight MULPS with an old ADDPS result takes 40 cycles, not 32 [F] | ADL-P -2.8 / +0.40 / 94 |
| An AES round and another vector operation are 1 cycle apart. | `aesBypassDelay` | ADL-P | **observed**: chains take 6.0 cycles per pair; AES alone 3.0 [F] | ADL-P -0.2 / +0.03 / 8 |
| Crossing between the multipliers and the 1-cycle units takes 1 cycle. | `clusterBypassDelay` | ADL-P | **observed**: fresh chains within 5 %: 2 to 89 of 89 [F] | ADL-P -0.1 / +0.05 / 85 |
| The high half of a 64-bit multiply comes from the uop on port 5. | `mulHighSecondUop` | ICX | **fitted**: in probe loops MULX delays 1-cycle uops on port 5, but the rule repairs some of these loops and makes others worse [probe loops, round 17] | ICX -0.5 / +0.04 / 38 |
| ADC and SBB to memory add the carry in a second step. | `adcMemLateCarry` | ICX | **observed**: chains through the carry take 1 cycle per instruction; fresh random loops 22 to 37 of 40 [F; probe loops, round 17] | ICX -0.4 / +0.07 / 4 |
| SHA1RNDS4 takes 6 cycles from both inputs. | `regLatencyOverrides` | ICX | **observed**: chain probes, round 14 [F] | ICX no loop |
| Some microcoded AES and SHA instructions take extra cycles in the front end. | `microcodeExtraCycles` | ADL-P, ICX | **observed**: fresh loops within 5 %: ICX 0 to 71 of 72, ADL-P 6 to 63 of 68; the cause is not known [probe loops, round 17] | ADL-P no loop; ICX no loop |

### Front end

| Rule | Parameters | CPUs | Evidence | Worth |
|---|---|---|---|---|
| The op cache delivers one entry per cycle, of up to 8 slots. | `opCacheEntryOps` | ZEN3 | **observed**: loops of NOPs: 9 macro-ops take 2 cycles [F; `4a1aef9`] | cannot be switched off alone (the rows below need it). All op-cache parameters together: ZEN3 -2.9 / +0.90 / 190 |
| Four 32-bit fields (constants, displacements, branch targets) of an entry are free; each two more take a slot. | `opCacheEntryFields` | ZEN3 | **observed**: probe loops, round 18 [F; DESIGN, Model round 17] | ZEN3 -3.6 / +0.98 / 146 |
| The front end makes the address of one 64-byte line of code per cycle, up to 8 ahead. | `opCacheLinesAhead` | ZEN3 | **observed**: 444 fresh loops within 5 %: 63.5 to 84.9 % (with the next row) [F; ACCURACY, Round 18] | ZEN3 -0.8 / +0.29 / 6 |
| A dispatch group has instructions of at most two lines. | `linesPerGroup` | ZEN3 | **observed**: as above [F; ACCURACY, Round 18] | ZEN3 +0.1 / +0.10 / 139 |
| A loop that does not fit in the op cache (64 sets) runs from the decoders behind the first miss, and only 127 entries are filled after it. | `opCacheSets`, `opCacheFillEntries` | ZEN3 | **observed**: 1,500 loop bodies and the counter of op-cache misses [F] | ZEN3 -0.8 / +0.15 / 8 |
| The uop cache is full by set: 64 sets of 6 entries. | `DSBSets` | ADL-P, ICX | **observed** (ICX): 123 loop bodies, 1 wrong; blocks 4 KiB apart [F]; **observed** (ADL-P): ICX's rule on the bodies of round 17; 7 entries fit a little better [F] | ADL-P -1.0 / +0.17 / 24; ICX -1.5 / +0.30 / 23 |
| A set that overflows keeps 4 of its entries. | `DSBSetRetain` | ICX | **fitted**: 55 loop bodies, 49 within 5 % [F] | ICX -0.8 / +0.08 / 28 |
| The loop buffer holds several copies of a short loop, so that uops of two iterations are issued together. | `LSDUnrolling` | ADL-P, ICX, ADL-E | **observed** (ADL-P): NOP loops; 9 copies up to 8 uops [F; `86ce3ad`]; **observed** (ICX): NOP loops of 63 lengths. The chip has no loop buffer; the table stands in for its uop cache [F]; **observed** (ADL-E): NOP loops up to 32 bytes; longer loops are not modeled [F] | ADL-P -0.7 / +0.25 / 172; ICX -1.4 / +0.36 / 347; ADL-E 281 loops change |
| A small loop takes at least one cycle per 64-byte line that it touches. | `lsdLineDelivery` | ICX | **observed**: 13 of 13 offsets [F] | ICX -0.9 / +0.24 / 10 |
| A taken branch ends the cycle of the uop cache; used only in loops with microcode. | `dsbTakenBranchEndsCycle` | ADL-P | **observed**: probe loops with AESKEYGENASSIST, round 17 [F; DESIGN, Model round 17] | ADL-P no loop |

### Power limiter

| Rule | Parameters | CPUs | Evidence | Worth |
|---|---|---|---|---|
| Dense code runs at full speed until the activity of a window reaches a limit; then the core stops until the average is down to a fixed rate. | `activityWindow`, `activityRates`, `activityTrigger`, `activityWeights`, `accessWeights`, `activityUnits` | ADL-P, ICX | **observed** (ADL-P): counters of empty cycles and power licenses, branch records; the weights are a linear fit to 1,130 loops that stop, mean error 1.4 % [F; ACCURACY, The power limiter of ADL-P]; **observed** (ICX): the same counters; 39 fresh loops within 2 %: 51 to 97 % [F; ACCURACY, Round 18] | ADL-P -1.6 / +0.33 / 21; ICX no loop |

### Rules without a parameter

| Rule | Parameters | CPUs | Evidence | Worth |
|---|---|---|---|---|
| A load finds the youngest store with its bytes also behind a younger, narrower store to the same address. | - | ZEN3, ADL-P, ICX, ADL-E | **observed**: probe loops on all four CPUs, after round 18 [DESIGN, Rules without a parameter] | no switch |
| 64-bit and one-operand multiplies cost four ALU slots. | - | ZEN3 | **fitted**: `extraUops` `mul` in the table [DESIGN, The tables] | in the table |
| Moves from vector to general-purpose registers lose their ALU slot next to such a multiply. | - | ZEN3 | **fitted**: `extraUops` `move` in the table [DESIGN, The tables] | in the table |
| XOR, SUB and CMP of a register with itself and `nop [m]` take no uop; XCHG takes two slots and swaps the names; moves from general-purpose to vector registers use FP2. | - | ZEN3 | **observed**: probe loops, round 17 [DESIGN, The tables] | in the table |
| Gathers are not microcoded; indexed read-modify-writes, moves between general-purpose and vector registers, KMOV and DIV have measured values. | - | ICX | **observed**: probe loops, round 17 [DESIGN, The tables] | in the table |
| Shuffles, unpacks and immediate blends of FP vectors and `movq` belong to the integer side. | - | ZEN3 | **observed**: 233 probe loops [ACCURACY-HISTORY, Known errors as of round 16] | in the code (`vector_domain`) |

## Set, but without effect

| CPU | Parameter | Why |
|---|---|---|
| ZEN3 | the sizes in `schedulerQueues` | `queueBinding` has its own count; with 96 entries instead of 26 no prediction changes |
| ZEN3 | the `q` in `fusedALUBranchPorts` | no prediction changes without it |
| ADL-P | `RSWidth` 205 | `schedulerQueues` are full first; without this limit no prediction changes |
| ADL-E | `RSWidth` 256 | the same |
| ADL-E | `loadLineSlots` | it keeps two load ports, and the E-core has only two |
| ADL-E | `foldedShiftDelay`, `memRenamingFoldedCheck` | they need `renameImmediateFolding`, which is off |
| ADL-E | `fastAddBypassDelay` | empty, which means the same as 0 |

## Plain facts

Sizes, ports and names. They are not rules, and were not switched off one by one.

| Fact | Parameters | Value and evidence |
|---|---|---|
| Uops issued per cycle | `issueWidth` | ZEN3 6: documented (SOG 19h, 2.9.6) and observed [F]. ADL-P 6: unknown ("commonly cited figures", not checked against Intel's manual [F]) |
| Reorder buffer | `RBWidth` | ZEN3 256: documented (SOG 19h, 2.10.3) [F]. ADL-P 512: unknown, as above. ADL-E 256: observed, window probes [F] |
| Scheduler, in all | `RSWidth` | ADL-P 205: unknown ("unverified" [F]). ADL-E 256: unknown. No effect, see above |
| Decoders, uop cache and queue | `nDecoders`, `DSBWidth`, `IDQWidth` | ADL-P 6, 8, 144: unknown, as above. ADL-E 6, 8: ADL-P's values, used only for loops of more than 64 uops; the E-core has no uop cache. ZEN3 `DSBWidth` 8: not meant to be used, ZEN3 has no model of a uop cache of this kind [F] |
| Predecoder | `preDecodeWidth`, `preDecodeBlockSize`, `IQWidth` | ADL-P 8, 32, 70: observed, NOP bodies; every queue of 35 or more fits [F] |
| Latency of a load | `loadLatency` | ZEN3 4: documented (SOG 19h, 2.12) [F]. ADL-E 4: observed, a pointer chain [F] |
| Ports | `loadPorts`, `storeAddrPorts`, `storeDataPorts`, `fusiblePorts`, `dividerPort`, `portNames` | ZEN3: documented (SOG 19h, as cited in LLVM's `X86ScheduleZnver3.td`) [F]. ADL-P: the names of uops.info [F]. ADL-E: labels of the model |
| `pop rsp` and the complex decoder | `pop5CRequiresComplexDecoder` | ZEN3 off: no model of the decoders, no effect |
| Names, and which rules and tables apply | `name`, `XEDName`, `isAMD`, `dataFrom` | `isAMD` selects ZEN3's front end and port choice. ICX takes the tables of RKL (`dataFrom`), because its moves are eliminated as on RKL and not as on ICL: observed [F] |
| How ADL-E's tables are made | `gmPortTable`, `gmSplitWideAB` | read only by the fork's `convertXML.py`: ports from throughput probes, and 256-bit FP operations as one uop on each FP port: observed [F; ACCURACY-HISTORY, Round 15] |

## Not listed

Corrections of uiCA that hold for every CPU, the original ones too, are no rules of these four models: operands relative to RIP are compared by
their address, the widths that CALL, PUSH, POP and POPCNT access, RET without a store uop. They follow from the definition of the instructions.
[DESIGN.md](DESIGN.md#model-round-17) ("Rules without a parameter") and [DEVIATIONS.md](DEVIATIONS.md) have them.

Rules that were seen in probes and taken out again, because hardly any real loop shows them, are in
[ACCURACY.md](ACCURACY.md#fewer-rules); what was measured and never modeled is in its "Known errors".
