import copy
from typing import Dict

class MicroArchConfig:
   def __init__(self, name, XEDName, IQWidth, DSBWidth, IDQWidth, issueWidth, RBWidth, RSWidth, retireWidth, pop5CRequiresComplexDecoder,
                macroFusibleInstrCanBeDecodedAsLastInstr, branchCanBeLastInstrInCachedBlock, both32ByteBlocksMustBeCacheable=False, nDecoders=4,
                preDecodeWidth=5, preDecodeBlockSize=16, predecodeDecodeDelay=3, issueDispatchDelay=5, DSB_MS_Stall=4, pop5CEndsDecodeGroup=True,
                high8RenamedSeparately=True, movzxHigh8AliasCanBeEliminated=True, moveEliminationPipelineLength=2, moveEliminationGPRSlots=4,
                moveEliminationSIMDSlots=4, moveEliminationGPRAllAliasesMustBeOverwritten=True, LSDEnabled=True, LSDUnrolling={}, fastPointerChasing=True,
                slow256BitMemAcc=False, DSBBlockSize=32, simplePortAssignment=False, isAMD=False, loadPorts='23', storeAddrPorts='78',
                storeDataPorts='49', fusiblePorts='237', dividerPort='0', loadLatency=5, portNames=None, experimental=False, portAssignment=None,
                renameImmediateFolding=False, takenBranchPort=None, memoryRenaming=None, sameRegMoveEliminated=False, loadLineSlots=None, dataFrom=None, storeForwardDelay=4, storeLineRestrictedPorts='', narrowStorePenalty=0, storeCommitRule=None, opCacheEntryOps=0, simpleRMWForwardDelay=0, rmwForwardDelay=None, vectorStoreDataPorts='', opCacheEntryFields=0, opCacheMaxFields=0, memRenamingWidths=None,
                memRenamingExcluded=(), memRenamingFoldedCheck=False, storeForwardFailDelay=0,
                loadValueNumbering=False, canonicalAddresses=False, canonicalMatchRenamed=True, memRenamingAddressForms='all',
                memRenamingLatestStore=False, memRenamingMaxStores=None, memRenamingRulesForAll=False, microcodeOps=0, microcodeWidth=4, foldedShiftDelay=0, loadOpForwardDelay=None, rotateCarryRMWForwardDelay=None, domainBypassDelay=0, fpSchedulerSize=0, fpSchedulerPorts='', splitLoadCycles=0,
                vecRegFileSize=None, gprRegFileSize=None, vecRegFreeDelay=0, gprRegFreeDelay=0, storeForwardOverlap=False, vectorStoreForwardDelay=None,
                storeForwardFailInterval=0, branchPorts=None, fusedALUBranchPorts=None, amdBranchFusionRules=False,
                moveElimBlockedSlots=(), lsdLineDelivery=False, schedulerQueues=(), fastAddBypassDelay=0, aesBypassDelay=0, regLatencyOverrides=(), shaSrcBypassDelay=0, domainBypassDelayMap=(), gmFlagMerge=(), gmZeroIdiomNoPort=(), gmDestFalseDep=(), movssMergeLatency=0, scalarMoveIntDomain=False, wbConflictPorts='', wbFmaOnly=False, wbLatClasses=False, wbGprOnly=False, gprVecLatencyOverrides=(),
                complexAddressLoadDelay=0, sharedThroughputKeys=(), gprReadPorts=0,
                zeroLatencyDestNotRead=False, wbMaxOvertakes=None,
                fastAddDelaysAllInputs=False, foldedShiftPortCycles=0, unlaminatedStartEntries=0, vecMemBudget=0, vecMemBudgetCap=0,
                vecMemWeights=(0, 0, 0, 0), memBudgetWeights=(0, 0), secondTakenBranchPort=None, storePairFoldedOffsets=False,
                memOpsPerGroup=0, aguGroupPort='', twoSlotIndexedMem=False, loadQueueSize=0, loadQueueHold=0, fpSchedulers=(), divCarriedRemainder=(), microcodeDispatch=(), storeForwardAppend=False):
      self.name = name
      self.XEDName = XEDName # see obj/wkit/bin/xed -chip-check-list
      self.IQWidth = IQWidth # width of the instruction queue
      self.DSBWidth = DSBWidth
      self.IDQWidth = IDQWidth # width of the instruction decode queue
      self.issueWidth = issueWidth # number of (fused-domain) uops that can be issued per cycle
      self.RBWidth = RBWidth # width of the reorder buffer
      self.RSWidth = RSWidth # width of the reservation station
      self.retireWidth = retireWidth # number of uops that can be retired per cycle
      self.pop5CRequiresComplexDecoder = pop5CRequiresComplexDecoder # pop rsp and pop r12 require the complex decoder
      self.macroFusibleInstrCanBeDecodedAsLastInstr = macroFusibleInstrCanBeDecodedAsLastInstr # if True, a macro-fusible instr. can be decoded on the last decoder or when the instruction queue is empty
      self.branchCanBeLastInstrInCachedBlock = branchCanBeLastInstrInCachedBlock # probably because of JCC Erratum https://www.intel.com/content/dam/support/us/en/documents/processors/mitigations-jump-conditional-code-erratum.pdf
      self.both32ByteBlocksMustBeCacheable = both32ByteBlocksMustBeCacheable # a 32 byte block can only be in the DSB if the other 32 byte block in the same 64 byte block is also cacheable
      self.nDecoders = nDecoders # number of decoders
      self.preDecodeWidth = preDecodeWidth # number of instructions that can be predecoded per cycle
      self.preDecodeBlockSize = preDecodeBlockSize # block size of the predecoder
      self.predecodeDecodeDelay = predecodeDecodeDelay # minimum delay between predecoding and decoding
      self.issueDispatchDelay = issueDispatchDelay # minimum delay between issuing and dispatching
      self.DSB_MS_Stall = DSB_MS_Stall # number of stall cycles when switching from DSB to MS
      self.pop5CEndsDecodeGroup = pop5CEndsDecodeGroup # after pop rsp and pop r12, no other instr. can be decoded in the same cycle
      self.high8RenamedSeparately = high8RenamedSeparately # whether the high8 register are renamed separately from the low8 registers
      self.movzxHigh8AliasCanBeEliminated = movzxHigh8AliasCanBeEliminated # whether movzx can be eliminated if the second register has the same encoding as a high8 register
      self.moveEliminationPipelineLength = moveEliminationPipelineLength
      self.moveEliminationGPRSlots = moveEliminationGPRSlots # the number of slots or 'unlimited'
      self.moveEliminationSIMDSlots = moveEliminationSIMDSlots # the number of slots or 'unlimited'
      self.moveEliminationGPRAllAliasesMustBeOverwritten = moveEliminationGPRAllAliasesMustBeOverwritten
      self.LSDEnabled = LSDEnabled
      self.LSDUnrolling = LSDUnrolling
      self.fastPointerChasing = fastPointerChasing
      self.slow256BitMemAcc = slow256BitMemAcc # 256-bit memory load/store uops block the load/store units twice
      self.DSBBlockSize = DSBBlockSize
      self.DSBSets = None # per-set uop-cache capacity: number of sets (None: off); see FrontEnd.__init__
      self.DSBSetWays = 6 # 6-uop entries per set
      self.DSBSetRetain = 0 # entries of an overfilled set that stay cached
      self.simplePortAssignment = simplePortAssignment # assign ports with equal probability
      # Experimental AMD support: only the back end is modeled. The front end is reduced to a dispatch-width limit (in macro-ops), uops are
      # assigned to the least-loaded applicable port, and ports are named with single letters (see portNames).
      self.isAMD = isAMD
      self.loadPorts = loadPorts # ports with load AGUs; a uop on one of these ports is a load (or, if there is a store-data uop without address uop, a store-address) uop
      self.storeAddrPorts = storeAddrPorts # ports that can only be used by store-address uops
      self.storeDataPorts = storeDataPorts # ports used by store-data uops
      self.fusiblePorts = fusiblePorts # a uop on one of these ports can be micro-fused with the next uop of the instruction
      self.dividerPort = dividerPort # port that is connected to the divider
      self.loadLatency = loadLatency # latency of a load uop
      self.portNames = portNames or {} # display names for ports, e.g., {'a': 'ALU0'}
      self.experimental = experimental # not included in '-arch all'
      self.portAssignment = portAssignment # None: select the port assignment algorithm based on the number of ports; 'ICL': use the algorithm for ICL
      self.renameImmediateFolding = renameImmediateFolding # add/sub with an 8-bit immediate, inc, dec, and lea with base (+disp.) are handled by the renamer
      self.takenBranchPort = takenBranchPort # if set, the branch at the end of the loop can only use this port
      # Memory renaming: a load that reads what an earlier store to the same address (with the same addressing expression) wrote gets the value
      # directly from the register that the store read. None: not supported; 'data': the instructions are marked in the instruction data
      # (convertXML.py); 'latency': read-modify-write instructions for which uops.info measured a memory-to-memory latency of at most 1 cycle
      self.memoryRenaming = memoryRenaming
      # restrictions of memory renaming for loads into general-purpose registers (None/empty: none): the memory widths (in bits) of loads and
      # stores that can be renamed (a load is renamed only if it is not wider than the store), the instructions (iclasses) whose loads are
      # never renamed, and whether a value computed by the renamer (renameImmediateFolding) can be renamed only if it is stored with the
      # full width of the operation
      self.memRenamingWidths = memRenamingWidths
      self.memRenamingExcluded = memRenamingExcluded
      self.memRenamingFoldedCheck = memRenamingFoldedCheck
      # additional store-forwarding delay if a load reads more bytes than the store it depends on (e.g., 'mov [rsp+8], eax; mov rax, [rsp+8]')
      self.storeForwardFailDelay = storeForwardFailDelay
      # a MOV load from an (abstract) address that was not written since the last MOV load or store there yields the same value (e.g., the
      # pointer in 'mov rdi, [r12]; add qword ptr [rdi], 1' is the same in every iteration, so that the add forms a chain through memory)
      self.loadValueNumbering = loadValueNumbering
      # a load finds the most recent store to its address also if the two write the address differently ('sub rsp, 32' between [rsp+8] and
      # [rsp+40], a pointer that advances between them, 'lea rdi, [rsi+8]'; see CanonicalAddresses in utils.py). False: only if base, index,
      # scale and displacement agree one by one
      self.canonicalAddresses = canonicalAddresses
      # canonicalAddresses: whether a load that finds its store only by the canonical address can be memory-renamed (memoryRenaming); if False, it
      # always uses store forwarding
      self.canonicalMatchRenamed = canonicalMatchRenamed
      # conditions for the renaming of such a load (mayBeMemRenamed in utils.py). The address forms: 'all'; 'noIndexedRMW': not a read-modify-write
      # instruction with an index register; 'baseDisp': load and store both have the form base + displacement (no index, not RIP-relative)
      self.memRenamingAddressForms = memRenamingAddressForms
      # the store must be the latest execution of its store instruction (a pointer that advances by one element per iteration: the store of the
      # previous iteration; not if the loop reads what it stored two or more iterations before)
      self.memRenamingLatestStore = memRenamingLatestStore
      self.memRenamingMaxStores = memRenamingMaxStores # if set: at most this many other stores between the store and the load
      # whether these conditions also apply to loads that find their store by comparing the operands one by one
      self.memRenamingRulesForAll = memRenamingRulesForAll
      # AMD (op cache, see opCacheEntryOps): if > 0, an instruction with more than this many macro-ops is microcoded: it ends the current
      # op-cache entry, and no other instruction is delivered until the microcode sequencer has delivered its macro-ops, microcodeWidth per cycle
      self.microcodeOps = microcodeOps
      self.microcodeWidth = microcodeWidth
      # renameImmediateFolding: additional latency for a shift or rotate (also SHLX, SHRX, SARX, RORX) that reads a register whose value was
      # computed by the renamer (e.g., the result of 'add rax, 1')
      self.foldedShiftDelay = foldedShiftDelay
      # store-forwarding delay for the loads of read-modify-write RCL and RCR (None: rmwForwardDelay)
      self.rotateCarryRMWForwardDelay = rotateCarryRMWForwardDelay
      self.loadOpForwardDelay = loadOpForwardDelay # store-forwarding delay for the loads of load-op instructions (None: storeForwardDelay)
      # if set: the number of different cache lines that loads can access per cycle; loads to the same line at different offsets share an access.
      # Modeled statically: a load may only use the load ports after the first loadLineSlots ones if another load of the loop accesses the same
      # cache line at a different offset (see instructions.py).
      self.loadLineSlots = loadLineSlots
      self.rmwForwardDelayOverride = rmwForwardDelay # store-forwarding delay for loads of read-modify-write instructions (None: storeForwardDelay)
      self.simpleRMWForwardDelay = simpleRMWForwardDelay # additional store-forwarding delay for loads of read-modify-write instructions whose operation is a single uop
      self.storeForwardDelay = storeForwardDelay # delay between the address and data of a store being ready and a load that reads it
      # store-data ports that a store may only use if another store of the loop writes to the same cache line (see instructions.py)
      self.storeLineRestrictedPorts = storeLineRestrictedPorts
      self.vectorStoreDataPorts = vectorStoreDataPorts # store-data ports that are only used by vector stores
      # if > 0: a loop with an 8- or 16-bit store and stores to L >= 2 different cache lines takes at least L + narrowStorePenalty cycles per iteration
      self.narrowStorePenalty = narrowStorePenalty
      # (block size, unit, window, delay): cycles per iteration in which the stores leave the store queue; see storeCommitCycles in utils.py
      self.storeCommitRule = storeCommitRule
      # with storeCommitRule: no load starts in the cycles up to a run of stores that writes only a part of a unit (see storeCommitCycles)
      self.storeCommitBlocksLoads = False
      # AMD (simple front end): if > 0, the op cache delivers one entry of up to this many macro-ops per cycle; an entry ends at the end of the loop
      self.opCacheEntryOps = opCacheEntryOps
      self.opCacheMaxFields = opCacheMaxFields
      self.opCacheEntryFields = opCacheEntryFields # if > 0: maximum number of immediate and displacement fields in an op cache entry
      # AMD: capacity of the op cache: number of sets (None: every loop fits), entries per set, and the number of entries that are written after
      # an iteration has missed (see opCacheMissPoints in uiCA.py). Code that misses comes from the decoders: up to decodeInstrs instructions
      # and decodeBytes bytes per cycle; an instruction longer than decodeLongInstrBytes is only decoded as the first one of a cycle
      self.opCacheSets = None
      self.opCacheWays = 8
      self.opCacheFillEntries = 0
      self.decodeInstrs = 4
      self.decodeBytes = 16
      self.decodeLongInstrBytes = 8
      self.dataFrom = dataFrom # use the instruction data of this microarchitecture (convertXML.py copies it)
      # if > 0: a load that crosses a 64-byte line occupies its load port for this many cycles (only where the addresses of the loop make
      # the crossing knowable, see splitLoadPatterns in instructions.py)
      self.splitLoadCycles = splitLoadCycles
      # AMD: if > 0, at most this many uops for the ports fpSchedulerPorts wait in the FP scheduler; younger ones wait in order in the
      # non-scheduling queue (they are not dispatched before they enter the scheduler)
      self.fpSchedulerSize = fpSchedulerSize
      self.fpSchedulerPorts = fpSchedulerPorts
      # if > 0: additional latency when a vector instruction of the floating-point domain reads a value of the integer domain or vice
      # versa (see vectorDomain in uiCA.py)
      self.domainBypassDelay = domainBypassDelay
      # ((producer domain, consumer domain, producer mnemonic prefix, cycles), ...): additional latency when a vector instruction of
      # the consumer domain reads a value of the producer domain (vectorDomain in uiCA.py); the first matching entry applies, the
      # prefix is matched without a leading 'V' ('' matches every producer); one value per direction, unlike domainBypassDelay
      self.domainBypassDelayMap = domainBypassDelayMap
      # mnemonics that wait for the old flags and pass them on when they do not write every status flag (flags renamed as one unit)
      self.gmFlagMerge = gmFlagMerge
      # ports whose uops write results over one result path per port: a uop is not dispatched in a cycle in which its result would
      # arrive in the same cycle as that of an earlier uop of the port (write-back conflict)
      self.wbConflictPorts = wbConflictPorts
      self.wbLatClasses = wbLatClasses
      self.wbGprOnly = wbGprOnly # only uops with a general-purpose register result take part in the write-back conflicts
      self.wbFmaOnly = wbFmaOnly
      self.gmZeroIdiomNoPort = gmZeroIdiomNoPort # mnemonics whose same-register forms take no execution port (AMD: also if only the
                                                   # sources are the same register)
      # if > 0: legacy MOVSS/MOVSD between two vector registers read their destination (they keep its upper part) with this latency
      self.movssMergeLatency = movssMergeLatency
      self.scalarMoveIntDomain = scalarMoveIntDomain
      self.gmDestFalseDep = gmDestFalseDep # mnemonics or instruction strings whose register destination is also an input (the old value)
      # ((instruction string, latency), ...): the latency between a general-purpose register operand and a vector register operand
      # of these forms (either direction); their other latencies are kept (instructions.py)
      self.gprVecLatencyOverrides = gprVecLatencyOverrides
      # Register files (None: no limit). At most vecRegFileSize macro-ops that write a vector register (XMM/YMM/ZMM/MM), and at most
      # gprRegFileSize that write a general-purpose register, are in flight (issued and their register not yet freed); eliminated moves
      # do not count. A register is freed when its macro-op retires, and can be allocated again vecRegFreeDelay
      # (gprRegFreeDelay) cycles later. Issue stops
      # when a full issue group would not fit (as for RBWidth). The size is the number of physical registers minus those that hold the
      # architectural state.
      self.vecRegFileSize = vecRegFileSize
      self.gprRegFileSize = gprRegFileSize
      self.vecRegFreeDelay = vecRegFreeDelay
      self.gprRegFreeDelay = gprRegFreeDelay
      # if True: a load whose first byte lies inside an older store with the same base, index and scale but another displacement reads
      # from that store (forwarded with the normal delay if it fits in the rest of the store, else a forwarding failure); otherwise such a
      # load is independent of the store
      self.storeForwardOverlap = storeForwardOverlap
      # (xmm, ymm): additional forwarding delay when the load's instruction writes a 128-bit (or narrower) or a 256-bit vector register
      self.vectorStoreForwardDelay = vectorStoreForwardDelay
      # if > 0: loads whose forwarding fails are handled one at a time: each one's value is ready no earlier than this many cycles after
      # the previous failing load's
      self.storeForwardFailInterval = storeForwardFailInterval
      # if set: the ports of conditional and unconditional branches (their non-memory uops), replacing those of the instruction data
      self.branchPorts = branchPorts
      # AMD: if set, a fused pair whose first instruction writes a general-purpose register (ADD, SUB, INC, DEC, AND, OR, XOR + Jcc) executes
      # on these ports instead of the branch's (a branch unit that is also an ALU); CMP and TEST + Jcc keep the branch's ports
      self.fusedALUBranchPorts = fusedALUBranchPorts
      # AMD: the branch-fusion rules of the Software Optimization Guide for family 19h (2.8.5): instructions with a memory operand can
      # be fused with a following branch (when the instruction data says they are fusible), but not if the instruction has both an
      # immediate and a displacement or uses RIP-relative addressing, or if the two instructions are longer than 15 bytes together; INC
      # and DEC are not fused with branches that depend on CF. If False, instructions with a memory operand are not fused.
      self.amdBranchFusionRules = amdBranchFusionRules
      # positions in the issue (rename) group, counted from 0, in which an eliminable move is not eliminated (it executes)
      self.moveElimBlockedSlots = moveElimBlockedSlots
      # if True: a loop delivered by the loop stream detector is delivered at most one 64-byte line per cycle (the uops of the next
      # iterations enter the IDQ no earlier than one cycle per line of the previous delivery after it)
      self.lsdLineDelivery = lsdLineDelivery
      # scheduler queues: ((ports, size), ...); a uop that waits in the scheduler counts toward the first queue whose ports contain the port
      # it was assigned at issue; issue stops when a queue would not have room for a full issue group (as for RSWidth, which still caps all)
      self.schedulerQueues = schedulerQueues
      # if > 0: the result of a fast FP add/sub (ADDPS/PD/SS/SD, SUBPS/PD/SS/SD, also VEX) reaches a consumer that is not one of these this many
      # cycles later
      self.fastAddBypassDelay = fastAddBypassDelay
      # cycles added to an input of a vector uop when exactly one of producer and consumer is an AES round (AESENC, AESDEC and their LAST
      # forms; ICX probes: AES and a vector integer, shuffle or FP operation in a chain take 2 cycles more per round trip than their latencies)
      self.aesBypassDelay = aesBypassDelay
      # ((instruction string, latency), ...): every register-to-register latency of these forms (instructions.py)
      self.regLatencyOverrides = regLatencyOverrides
      # cycles added to the second source of SHA1RNDS4 when its producer is another kind of vector operation (ICX probes)
      self.shaSrcBypassDelay = shaSrcBypassDelay
      # if > 0: a load whose address has a scaled index (scale 2, 4 or 8) or a base, an index and a displacement takes this many cycles
      # longer (the load uops of all instructions, whichever address register the dependency comes through)
      self.complexAddressLoadDelay = complexAddressLoadDelay
      # ((key, (prefix of an instruction's uops.info string, ...)), ...): the instructions that match a prefix share one throughput limit
      # (Instr.TPKey): each blocks it for its own TP
      self.sharedThroughputKeys = sharedThroughputKeys
      # if > 0: the uops dispatched in one cycle read at most this many general-purpose registers from the register file (Scheduler.dispatchUops
      # and Scheduler.nGPRReads); the ports are served by kind: ALU, load, store data, store address; a port whose oldest ready uop does not fit
      # stays idle in this cycle. With vecMemBudget (no CPU has both), the ports are served in the order of the budget, which depends on it, also
      # when no uop waits for an account; the oldest ready uop of a port is counted, also if wbConflictPorts or the budget then dispatch a
      # younger one or none
      self.gprReadPorts = gprReadPorts
      # if True: a register operand that an instruction only writes (according to XED) is not an input if uops.info measured a latency of 0 from
      # its old value to all outputs (POPCNT, LZCNT, TZCNT with 32- and 64-bit registers; the mask blends), unless the form merges under a mask
      # (instructions.py); if False, the instruction waits for the old value
      self.zeroLatencyDestNotRead = zeroLatencyDestNotRead
      # AMD: if > 0, a dispatch group contains at most this many uops that can use a load port (loads and store addresses; a read-modify-write
      # counts once); an instruction that would exceed it starts the next group, unless it is the first with such uops
      self.memOpsPerGroup = memOpsPerGroup
      # AMD: if not None, a uop that only has load ports gets, among its ports, the one with the fewest uops of the current dispatch group (uops of earlier
      # groups do not count); ties: this port first, then the one that was not used for the longest time
      self.aguGroupPort = aguGroupPort
      # AMD: if True, some instructions of one macro-op take two slots of a dispatch group (see hasTwoIssueSlots in instructions.py); both are in the same group
      self.twoSlotIndexedMem = twoSlotIndexedMem
      # if loadQueueSize > 0: every load uop takes one of loadQueueSize entries when it is issued, and frees it loadQueueHold cycles after it was dispatched to
      # a port (one more with an address that complexAddressLoadDelay delays), in any order; nothing is issued in a cycle in which the next group
      # has more load uops than there are free entries
      self.loadQueueSize = loadQueueSize
      self.loadQueueHold = loadQueueHold
      # AMD: if not empty, the two schedulers (ports, number of entries) for the uops with these ports, instead of fpSchedulerSize and its port choice. A uop
      # goes to the scheduler (dispatch slot % 2), or, if it has no port there, to the other one, if this scheduler holds fewer than its
      # size - issueWidth waiting uops and the non-scheduling queue is empty; otherwise it joins the queue. At the end of each cycle, up to four uops
      # leave the queue in order, at most two per scheduler: to the one with fewer waiting uops (if equal: number (position + cycle) % 2), or to the
      # other one if this is not possible. In a scheduler, a uop with two possible ports gets the one with fewer waiting uops; ties alternate.
      self.fpSchedulers = fpSchedulers
      # list of (forms, latency, divider cycles): if RDX of a DIV of one of these forms (prefixes of its string) is the remainder of the last DIV of these
      # forms before it, in the same or the previous iteration, also through copies by MOV, all its latencies are longer by the second value, and it
      # blocks the divider for the third one (the quotient of such a division fills the whole register)
      self.divCarriedRemainder = divCarriedRemainder
      # AMD: list of (forms, D, S): an instruction of one of these forms (prefixes of its string) starts a dispatch group, no other instruction is dispatched
      # in the D cycles from this one on, and it then takes the first S slots of the group after them (unless this group starts with another such
      # instruction). When it is delivered from the op cache, it takes one slot and ends its entry; microcodeOps does not apply to it. (Whether the loop
      # fits in the op cache is counted as if it were an ordinary instruction, see opCacheMissPoints in uiCA.py.)
      self.microcodeDispatch = microcodeDispatch
      # A load whose youngest older store with one of its bytes does not have all of them waits for the way of the stores into the cache: (block size, unit,
      # entries, latency, repeat, partial, visible, linger); see WriteBuffer and findStoresOfBytes in uiCA.py.
      # - A retired store enters the write buffer, at most two per cycle, not both if one is as wide as a block; the first one of a cycle not before an entry
      #   is free. A store that is close enough to those of the last run (one block together) joins it; one run leaves per cycle, two stores at most.
      # - A run that has written only a part of an aligned unit is in the cache 'partial' cycles after its first store left (also the runs after it, in
      #   order); 2 cycles after this no store joins it any more, but one that enters less than 'linger' cycles after it continues it as a new run.
      # - The load reads once the store has entered. If it is dispatched less than 'visible' cycles after this, its value is ready 'latency' cycles after this
      #   and at least 'repeat' cycles later than normal, and it repeats this while some of its bytes are in the cache and some are not. Two loads that wait
      #   for the same store share a cycle.
      # It replaces storeForwardFailDelay and storeForwardFailInterval and needs canonicalAddresses.
      self.storeWriteBuffer = None
      # AMD: (lag, waiting, size): the integer uops are bound to the four queues of schedulerQueues (its sizes are not used) when they are issued, instead of
      # to the least-loaded port. Per cycle, each queue takes one fused uop with an ALU uop or a store, those with the fewest entries 'lag' cycles ago
      # first, and one branch and two stores more; uops that do not get a queue wait, in order, for the next cycle. Nothing is issued if more than
      # 'waiting' of them wait or if the queues (of 'size' entries) are full. See bindToQueues in uiCA.py. Uops that only stand for lost cycles or result
      # slots of an instruction are not bound (see setQueueProperties). Port q dispatches nothing in a cycle in which port d dispatches a branch.
      self.queueBinding = ()
      # with queueBinding: one uop per cycle that moves a value from a general-purpose to a vector register is bound; its FP uop has no entry in fpSchedulers
      self.gprToVecOnePerCycle = False
      self.gprToVecNoFpEntry = False
      # AMD, with vecRegFileSize: if True, the vector registers are counted with a map of names: a uop that writes a register takes a new physical one, an
      # eliminated move gives the one of its source another name, zero idioms need none, and an instruction with several FP uops takes one for each value
      # between them until it retires. A physical register is free vecRegFreeDelay cycles after the uop that overwrote its last name has retired. At the
      # start 16 are in use. Only uops that take a register wait.
      self.vecRegMap = False
      # if > 0, a load that gets its value from a 256-bit store waits this many cycles more, and the first value of vectorStoreForwardDelay holds for all
      # vector registers
      self.wideStoreForwardDelay = 0
      # number of cycles after its dispatch in which a store-data uop is finished, for the retirement (None: 2, as every other uop without a latency)
      self.storeDataFinish = None
      # if True, an instruction that uses RSP after a PUSH, POP, CALL or RET needs no stack-synchronization uop
      self.noStackSyncUops = False
      # AMD: if True, the ALU slots that widening multiplies and moves from a vector to a general-purpose register lose (Instr.extraUops) coincide with those
      # of the instructions of microcodeDispatch with D > 1: for each of their D cycles, one such multiply keeps only one uop besides that of ALU1, or one
      # such move none (a fit)
      self.aluSlotMicrocodeCovers = False
      # AMD: if True, every other instruction with more than microcodeOps macro-ops is treated in the same way, with D = macro-ops / microcodeWidth (rounded
      # up) and S = 0
      self.microcodeAlone = False
      # if True, loads that append to a stream ('movzx r12d, byte ptr [r9+r10]; or r15, r12; mov [r9+r10], r15; add r10, r13' with a loaded R13) get
      # their data from the last store of the stream, although the distance is unknown (see AppendRule in utils.py); needs canonicalAddresses
      self.storeForwardAppend = storeForwardAppend
      # write-back conflicts (wbConflictPorts): if set, a ready uop whose result cycle is taken is overtaken by younger uops of its port in at
      # most this many cycles; after that, the port waits for it (None: no limit, the uop starves while 3-cycle uops saturate the port)
      self.wbMaxOvertakes = wbMaxOvertakes
      # fastAddBypassDelay: if True, a consumer that is not a fast FP add/sub gets all of its inputs that many cycles later when any of its
      # register inputs was written by one (also if that value has been ready for long); if False, only the input that the add/sub wrote is late
      self.fastAddDelaysAllInputs = fastAddDelaysAllInputs
      # if > 0: a shift or rotate that reads a register whose value was computed by the renamer (see foldedShiftDelay) occupies its port for this
      # many cycles
      self.foldedShiftPortCycles = foldedShiftPortCycles
      # if > 0: an unlaminated uop (one entry of the instruction queue, several issue slots) can only be issued if it is one of the first this many
      # entries that are issued in the cycle; otherwise it starts the next issue group
      self.unlaminatedStartEntries = unlaminatedStartEntries
      # if > 0: 256-bit operations share a budget per cycle with loads and stores. Each cycle adds vecMemBudget to each of two accounts (which
      # hold at most vecMemBudgetCap); a uop that needs an account is only dispatched while it is above 0, and its weight is subtracted (the
      # account may become negative). First account: a load or store-data uop takes its weight in vecMemWeights (256-bit load, narrower load,
      # 256-bit store, narrower store) but does not wait; a 256-bit operation of the class isBudgetVecOp (uiCA.py) takes 100 and waits. Second
      # account: 256-bit loads and store-data uops take memBudgetWeights (load, store) and wait.
      self.vecMemBudget = vecMemBudget
      self.vecMemBudgetCap = vecMemBudgetCap
      self.vecMemWeights = vecMemWeights
      self.memBudgetWeights = memBudgetWeights
      # if set (with takenBranchPort): when two iterations of a loop are issued in the same cycle, the uop of the second branch uses this port
      # if fewer uops wait for it than for takenBranchPort
      self.secondTakenBranchPort = secondTakenBranchPort
      # if True, two stores through registers whose abstract values differ only by renamer-known offsets (e.g. an index advanced by a folded add)
      # count as one line for pairing (ports 4 and 9) when their effective displacements are less than 64 bytes apart
      self.storePairFoldedOffsets = storePairFoldedOffsets
      self.sameRegMoveEliminated = sameRegMoveEliminated # whether 'mov eax, eax' etc. are eliminated (only used for the experimental configurations)
      # portAssignment 'ICL', if > 0: how a uop with several possible ports chooses among them (sorted by usage) in slot s of its issue group: the
      # rank is the number of uops with exactly the same possible ports in the portRankWindow slots before it, plus one for every slot before these
      self.portRankWindow = 0
      # with portRankWindow: eliminated moves, zero idioms and additions computed by the renamer count as uops with the ports they would have
      self.portRankEliminated = False
      # with vecRegFileSize: the load of a load-op instruction with a vector register operand that is issued on its own (not micro-fused with the
      # operation) takes a vector register for the loaded value
      self.splitLoadAllocatesReg = False
      # with vecRegFileSize: so does each uop of such an instruction that is neither load nor store and passes its result only to other uops of it
      self.internalUopAllocatesReg = False
      # entries of the load buffer and the store buffer (None: no limit); a load uop or a store holds one from issue to retirement, and no group is
      # issued while the loads (stores) of the next issueWidth uops do not fit
      self.loadBufferSize = None
      self.storeBufferSize = None
      # with wbGprOnly: a uop without a general-purpose register result, but with flags, writes its result when the flags are ready
      self.wbFlags = False
      # with wbGprOnly: of two general-purpose register results (MUL, MULX), the first one counts
      self.wbFirstResult = False
      # Delays between the vector units: a table of rows (the reading uop, see vecReaderRow in uiCA.py) and columns (what made the value: memory or
      # nothing in the loop, other, integer, multiply-add unit, AES, zero idiom; see vecValueClass). The largest entry over a uop's operands
      # (general-purpose registers excepted) and the old value of its destination register is added to its last operand
      self.vecBypassCosts = None
      # with vecBypassCosts: instructions (first word, without a leading V) for which an operand that the loop never writes counts as a zero idiom
      self.zeroLiveInOperands = ()
      # 'movzx r32/r64, r8' with a source whose number has the low three bits 4 to 7 (SPL, BPL, SIL, DIL, R12B to R15B) is executed, not eliminated
      # (for the configurations without movzxHigh8AliasCanBeEliminated, the table has this)
      self.movzxLow4NotEliminated = False
      # with renameImmediateFolding: a move with a 32-bit destination from a register whose value the renamer computed is executed, not eliminated
      self.foldedNarrowMoveExecutes = False
      # a macro-fused CMP or TEST with memory and an index register is not unlaminated
      self.fusedCompareNotUnlaminated = False
      # 'mov r64, imm32' and, with renameImmediateFolding, 'add r64, imm32' and 'sub r64, imm32' with -limit <= imm < limit are handled by the renamer,
      # 'lea r64, [base+disp32]' with a displacement outside of these limits is executed (0: off)
      self.renamerImmediateLimit = 0
      # (beginning of the uops.info string, cycles after the uop cache, cycles after the decoders): the microcode sequencer starts that much later than
      # DSB_MS_Stall (after the uop cache) or 1 cycle (after the decoders)
      self.microcodeExtraCycles = ()
      # an instruction without a uop that writes flags (XOR and SUB of a register with itself, CLC) gives them at once; not one that the renamer computes
      # from another value (foldedFlagDelay). False: a reader depends on the instruction that wrote flags before
      self.idiomWritesFlags = False
      # a value that the renamer computed (renameImmediateFolding) and a MOV or PUSH stored reaches only a 64-bit MOV, MOVBE or POP at rename
      self.memRenamingFoldedOnlyMov = False
      # other instructions with foldedShiftDelay: beginnings of the uops.info string without a leading V. They do not hold their port (foldedShiftPortCycles)
      self.foldedDelayInstrs = ()
      # with renameImmediateFolding: the flags of an ADD, SUB, INC or DEC that the renamer computes are ready this many cycles after its input (0: they
      # are not modeled, a reader depends on the instruction that wrote flags before)
      self.foldedFlagDelay = 0
      # with renameImmediateFolding: additional latency for the data of a store
      self.foldedStoreDataDelay = 0
      # with storeForwardFailCommit: a load of B bytes from a store of more than 8 bytes that has all of them fails to forward if they lie in more than
      # one of the pieces of max(8, B) bytes of the store
      self.storeForwardWideCross = False
      # with storeForwardFailCommit: a load reads from the youngest store that wrote one of its bytes also if a later, narrower store to the address of
      # this store wrote none of them (as long as both are not yet in the cache)
      self.storeForwardHiddenStores = False
      # a load that does not write memory gets the value of a store that has all of its bytes one cycle earlier, if the instruction has no vector register
      # operand and does not sign-extend, or if it is one load uop into an XMM register and the store has no vector register operand
      self.storeForwardEarly = False
      # no load gets its value at rename from a store whose instruction has a vector register operand
      self.memRenamingNotFromVector = False
      # implicit changes of RSP (PUSH, POP) and writes of AH, BH, CH, DH do not keep a loop out of the loop stream detector (which delivers no stack
      # synchronization uops)
      self.lsdStackAndHigh8 = False
      # once the microcode sequencer has delivered a uop, the uop cache does not go on to another block in the cycle in which it delivers the end of the
      # loop
      self.dsbTakenBranchEndsCycle = False
      # A cache line has 16 banks of 4 bytes (address bits 2 to 5), and at most two loads per cycle read the same bank (of any line). Replaces the test
      # of loadLineSlots, modeled statically in the same way (see bankLimitedLoads in instructions.py): if a bank limits the loop, the loads that always
      # read it may only use the first loadLineSlots load ports. 0: off; 1: address registers are multiples of 64; 2: loads with different address
      # registers never share a bank
      self.loadBanks = 0
      # A load waits for the youngest older store that wrote any of its bytes, if that store does not have all of them: (visible, latency, repeat). The
      # stores are written to the cache in program order after they have retired, up to two of the same line per cycle; W is the cycle in which the
      # store is written. A load that is dispatched before W + visible gets its value at the latest of W + latency, its normal time + repeat, and the
      # time from storeForwardFailDelay; a later one is not delayed. None: only storeForwardFailDelay and storeForwardFailInterval
      self.storeForwardFailCommit = None
      # with storeForwardFailCommit: a store that did not have to wait for the one before it is written alone (not paired with the next)
      self.firstStoreWrittenAlone = False
      # with storeForwardFailCommit: if this many loads have already waited for the store, a further one needs 'repeat' more cycles (None: no limit)
      self.storeForwardFailLoads = None
      # cycles between the multipliers and the units for integer and logic operations with a latency of 1 (bypassClass in uiCA.py), added once to the
      # latest input: a uop on port 0 or 1 reads a result of a multiplier, or a multiplier reads an integer result or a logic result from port 0 or 1
      # (ROUND: twice as many)
      self.clusterBypassDelay = 0
      # In loops with a store, vector operations share a budget with loads and stores: (added per cycle, largest value, load uop, store-data uop, 128-bit
      # operation with a latency of 1, of 2 or 3, of 4 or more, largest debt (without effect), 256-bit operation with a latency of 2 or 3, of 4 or more).
      # Loads and stores take their weight but do not wait; an operation (getStoreBudgetCost in uiCA.py) is only dispatched while the account is above 0
      self.vecStoreBudget = ()
      # if > 0: at most this many unlaminated uops (entries of the instruction queue with several issue slots) are issued per cycle; the next one starts the
      # next issue group
      self.unlaminatedPerCycle = 0
      # port behind which integer divides have a divider of their own ('': they use the divider behind dividerPort). A divide waits in a queue of its
      # own; when it goes, the port takes no other uop for intDividerPortCycles cycles (one cycle for an 8- or 16-bit divisor)
      self.intDividerPort = ''
      self.intDividerPortCycles = 0
      # with storeForwardFailCommit: a narrower store at the first byte of the load does not block it if the load reads 2 to 8 bytes for general-purpose
      # registers (without sign extension), or 16 bytes into XMM registers from a store of at least 4 bytes; the value is available
      # storeForwardDelay + this many cycles after the store's address and data, and the load only waits for older stores of the other bytes
      self.storeForwardPartialDelay = None
      # if > 0: a fused uop retires only this many cycles later than its results allow; the stores are written to the cache as without this
      # (storeForwardFailCommit), and a serializing instruction does not wait for the retirement, only for the results
      self.retireDelay = 0
      # with wbConflictPorts: the uop with the branch that closes the loop neither needs nor takes a result cycle
      self.wbNoLoopBranch = False
      # (a, m, w): loads, stores and the uops of the multiply-add unit share an account. Each cycle adds a (up to m); each dispatched load, store-data or
      # multiply-add uop (isFMAUnitUop in uiCA.py) takes w; only the last kind waits until the account holds w, and younger uops of its port may
      # overtake it
      self.fmaUnitBudget = ()
      # (a, m): loads and stores take from an account to which each cycle adds a (up to m). A load or store-data uop is only dispatched while the account is
      # above 0 (otherwise its port stays idle, also for younger uops), and takes its weight, by the number of bytes (up to 4, 8, 16, 32, 64; see
      # getAccessWeight in uiCA.py): accessWeights[1] in code with a ZMM register, accessWeights[0] in other code
      self.accessBudget = ()
      self.accessWeights = ()
      # with intDividerPort, instead of intDividerPortCycles: further cycles in which the port takes no other uop after a divide, by the size of the divisor
      # (up to 16 bits, 32, 64); the uop that occupies the divider is then the first uop of the instruction that can only use intDividerPort
      self.intDividerPortCyclesBySize = ()
      # if True: ADC and SBB with a memory destination and a register source add the register to the loaded value first and the carry flag after that, in two
      # uops (the value to store, and the flags), so the carry goes from one of them to the next in one cycle
      self.adcMemLateCarry = False
      # if True: the second uop of a MUL, MULX or one-operand IMUL of 64 bits computes the high half (from the inputs of the first one, which writes only
      # the low half)
      self.mulHighSecondUop = False
      # if True: one more cycle after the uop cache if it was read in an odd number of cycles since the last microcoded instruction, in one of them past the
      # branch that closes the loop, and in the last one for more than one uop
      self.microcodeAfterOddCycles = False
      # if True: taking port 1 away from the vector instructions in code with ZMM registers keeps the order of an instruction's port data (which decides the
      # uop that is the last one); if False, the changed entries go to the end
      self.zmmPortsKeepOrder = False

   @property
   def rmwForwardDelay(self):
      return self.storeForwardDelay if (self.rmwForwardDelayOverride is None) else self.rmwForwardDelayOverride

MicroArchConfigs: Dict[str, MicroArchConfig] = {}

MicroArchConfigs['SKL'] = MicroArchConfig( # https://en.wikichip.org/wiki/intel/microarchitectures/skylake_(client)#Pipeline
   name = 'SKL',
   XEDName = 'SKYLAKE',
   IQWidth = 25,
   # nDecoders = 4, # wikichip seems to be wrong
   DSBWidth = 6,
   IDQWidth = 64,
   issueWidth = 4,
   RBWidth = 224,
   RSWidth = 97,
   retireWidth = 4,
   pop5CRequiresComplexDecoder = True,
   pop5CEndsDecodeGroup = False,
   macroFusibleInstrCanBeDecodedAsLastInstr = True,
   branchCanBeLastInstrInCachedBlock = False,
   both32ByteBlocksMustBeCacheable = True,
   movzxHigh8AliasCanBeEliminated = False,
   moveEliminationPipelineLength = 2,
   LSDEnabled = False,
   DSB_MS_Stall = 2,
)

MicroArchConfigs['SKX'] = copy.deepcopy(MicroArchConfigs['SKL'])
MicroArchConfigs['SKX'].name = 'SKX'
MicroArchConfigs['SKX'].XEDName = 'SKYLAKE_SERVER'

MicroArchConfigs['KBL'] = copy.deepcopy(MicroArchConfigs['SKL'])
MicroArchConfigs['KBL'].name = 'KBL'

MicroArchConfigs['CFL'] = copy.deepcopy(MicroArchConfigs['SKL'])
MicroArchConfigs['CFL'].name = 'CFL'

MicroArchConfigs['CLX'] = copy.deepcopy(MicroArchConfigs['SKL'])
MicroArchConfigs['CLX'].name = 'CLX'
MicroArchConfigs['CLX'].XEDName = 'CASCADE_LAKE'
MicroArchConfigs['CLX'].LSDEnabled = True
MicroArchConfigs['CLX'].LSDUnrolling = {1:2, 2:2, 3:6, 4:6, 5:6, 6:2, 7:3, 8:3, 9:3, 10:3, 11:3, 12:3, 13:3, 14:2, 15:2, 16:2, 17:2, 18:2, 19:2, 20:2,
                                        21:2, 22:2, 23:2, 24:2, 25:2, 26: 2, 27:2, 28:2}

MicroArchConfigs['HSW'] = MicroArchConfig( # https://en.wikichip.org/wiki/intel/microarchitectures/haswell_(client)#Core
   name = 'HSW',
   XEDName = 'HASWELL',
   IQWidth = 20,
   DSBWidth = 4,
   IDQWidth = 56,
   issueWidth = 4,
   RBWidth = 192,
   RSWidth = 60,
   retireWidth = 4,
   pop5CRequiresComplexDecoder = True,
   pop5CEndsDecodeGroup = True,
   macroFusibleInstrCanBeDecodedAsLastInstr = False,
   branchCanBeLastInstrInCachedBlock = True,
   both32ByteBlocksMustBeCacheable = False,
   movzxHigh8AliasCanBeEliminated = False,
   moveEliminationPipelineLength = 2,
   DSB_MS_Stall = 4,
   LSDUnrolling = {1:8, 2:8, 3:8, 4:8, 5:6, 6:5, 7:4, 8:4, 9:3, 10:3, 11:3, 12:3, 13:2, 14:2, 15:2, 16: 2, 17:2, 18:2, 19:2,
                   20: 2, 21:2, 22:2, 23:2, 24:2, 25:2, 26:2, 27:2, 28: 2}
)

MicroArchConfigs['BDW'] = copy.deepcopy(MicroArchConfigs['HSW'])
MicroArchConfigs['BDW'].name = 'BDW'
MicroArchConfigs['BDW'].XEDName = 'BROADWELL'

MicroArchConfigs['IVB'] = MicroArchConfig( # https://en.wikichip.org/wiki/intel/microarchitectures/ivy_bridge_(client)
   name = 'IVB',
   XEDName = 'IVYBRIDGE',
   IQWidth = 20,
   DSBWidth = 4,
   IDQWidth = 56,
   issueWidth = 4,
   RBWidth = 168,
   RSWidth = 54,
   retireWidth = 4,
   pop5CRequiresComplexDecoder = True,
   pop5CEndsDecodeGroup = True,
   macroFusibleInstrCanBeDecodedAsLastInstr = False,
   branchCanBeLastInstrInCachedBlock = True,
   both32ByteBlocksMustBeCacheable = False,
   moveEliminationPipelineLength = 3,
   moveEliminationGPRAllAliasesMustBeOverwritten = False,
   LSDUnrolling = {},
   slow256BitMemAcc = True
)

MicroArchConfigs['SNB'] = copy.deepcopy(MicroArchConfigs['IVB'])
MicroArchConfigs['SNB'].name = 'SNB'
MicroArchConfigs['SNB'].XEDName = 'SANDYBRIDGE'
MicroArchConfigs['SNB'].IDQWidth = 28

MicroArchConfigs['ICL'] = MicroArchConfig( # https://en.wikichip.org/wiki/intel/microarchitectures/sunny_cove
   name = 'ICL',
   XEDName = 'ICE_LAKE',
   IQWidth = 25, # ?
   DSBWidth = 6,
   IDQWidth = 70,
   issueWidth = 5,
   RBWidth = 352,
   RSWidth = 160,
   retireWidth = 8,
   pop5CRequiresComplexDecoder = True,
   pop5CEndsDecodeGroup = False,
   macroFusibleInstrCanBeDecodedAsLastInstr = True,
   branchCanBeLastInstrInCachedBlock = True,
   LSDEnabled = True,
   DSB_MS_Stall = 2,
   fastPointerChasing = False,
   high8RenamedSeparately = False,
   movzxHigh8AliasCanBeEliminated = False,
   moveEliminationGPRSlots = 0,
   moveEliminationSIMDSlots = 'unlimited',
   LSDUnrolling = {1:6, 2:6, 3:6, 4:6, 5:6, 6:6, 7:4, 8:4, 9:3, 10:3, 11:3, 12:3, 13:2, 14:2, 15:2, 16:2, 17:2, 18:2, 19:2,
                   20:2, 21:2, 22:2, 23:2, 24:2, 25:2, 26:2, 27:2, 28:2, 29:2, 30:2},
   DSBBlockSize = 64
)

MicroArchConfigs['TGL'] = copy.deepcopy(MicroArchConfigs['ICL'])
MicroArchConfigs['TGL'].name = 'TGL'
MicroArchConfigs['TGL'].XEDName = 'TIGER_LAKE'

MicroArchConfigs['RKL'] = copy.deepcopy(MicroArchConfigs['ICL'])
MicroArchConfigs['RKL'].name = 'RKL'
MicroArchConfigs['RKL'].moveEliminationGPRSlots = 'unlimited'

MicroArchConfigs['CLX_SimplePorts'] = copy.deepcopy(MicroArchConfigs['CLX'])
MicroArchConfigs['CLX_SimplePorts'].simplePortAssignment = True

MicroArchConfigs['CLX_noLSD'] = copy.deepcopy(MicroArchConfigs['CLX'])
MicroArchConfigs['CLX_noLSD'].LSDEnabled = False

MicroArchConfigs['CLX_noLSDUnrolling'] = copy.deepcopy(MicroArchConfigs['CLX'])
MicroArchConfigs['CLX_noLSDUnrolling'].LSDUnrolling = {}

MicroArchConfigs['CLX_noMoveElim'] = copy.deepcopy(MicroArchConfigs['CLX'])
MicroArchConfigs['CLX_noMoveElim'].moveEliminationGPRSlots = 0
MicroArchConfigs['CLX_noMoveElim'].moveEliminationSIMDSlots = 0

MicroArchConfigs['CLX_fullMoveElim'] = copy.deepcopy(MicroArchConfigs['CLX'])
MicroArchConfigs['CLX_fullMoveElim'].moveEliminationGPRSlots = 'unlimited'
MicroArchConfigs['CLX_fullMoveElim'].moveEliminationSIMDSlots = 'unlimited'

MicroArchConfigs['CLX_SimplePorts_noMoveElim'] = copy.deepcopy(MicroArchConfigs['CLX'])
MicroArchConfigs['CLX_SimplePorts_noMoveElim'].simplePortAssignment = True
MicroArchConfigs['CLX_SimplePorts_noMoveElim'].moveEliminationGPRSlots = 0
MicroArchConfigs['CLX_SimplePorts_noMoveElim'].moveEliminationSIMDSlots = 0

# Experimental: AMD Zen 3 (family 19h). Back end only; see the comments at 'isAMD' above.
# Sources: AMD Software Optimization Guide for Family 19h Processors (SOG 19h) as cited in LLVM's X86ScheduleZnver3.td, and measurements on
# a Ryzen 7 7735U (Zen 3+).
#   ALU0-3 = a-d (ALU0: divider; ALU1: multiplier; ALU0 and ALU3: branches, see convertXML.py), AGU0-2 = g-i, integer store data = s,t
#   (at most two stores per cycle), FP0-5 = k-p, FP store data = x
MicroArchConfigs['ZEN3'] = MicroArchConfig(
   name = 'ZEN3',
   XEDName = 'ALL', # the XED version used here has no chip definition for Zen 3, and its AMD chips lack BMI1 (TZCNT would decode as BSF)
   IQWidth = 25, # not used (no front-end model)
   DSBWidth = 8, # not used (no front-end model)
   IDQWidth = 64, # not used (no front-end model)
   issueWidth = 6, # macro-ops dispatched per cycle (SOG 19h, 2.9.6; confirmed by measurement)
   RBWidth = 256, # SOG 19h, 2.10.3
   RSWidth = 160, # 4x24 integer + 2x32 FP scheduler entries; modeled as one pool
   retireWidth = 8, # SOG 19h, 2.10.3
   pop5CRequiresComplexDecoder = False,
   pop5CEndsDecodeGroup = False,
   macroFusibleInstrCanBeDecodedAsLastInstr = True,
   branchCanBeLastInstrInCachedBlock = True,
   high8RenamedSeparately = False,
   moveEliminationGPRSlots = 'unlimited',
   moveEliminationSIMDSlots = 'unlimited',
   LSDEnabled = False,
   fastPointerChasing = False,
   isAMD = True,
   experimental = True,
   memoryRenaming = 'data',
   # perf, Ryzen 7 7735U (store-reload chains such as 'mov eax, [rsp+8]; add eax, 1; mov [rsp+8], eax', 1 cycle per iteration): loads are renamed
   # only for 32- and 64-bit MOV and POP; chains with MOVZX, MOVSX or MOVSXD loads, or 8- or 16-bit loads, take 7.8-8.9 cycles
   memRenamingWidths = (32, 64),
   memRenamingExcluded = ('MOVZX', 'MOVSX', 'MOVSXD'),
   loadValueNumbering = True,
   # perf, Ryzen 7 7735U: 8- and 16-bit read-modify-write instructions (not memory-renamed) form chains of about uops.info's latency
   # ('add word ptr [rsi+64], 3': 6.9 cycles per iteration, 'shl word ptr [rsi+64], 3': 6.3), i.e., one cycle less than with the
   # default forwarding delay
   rmwForwardDelay = 3,
   # perf, Ryzen 7 7735U: a store and a load-op instruction that reads it ('mov [rsi+64], rax; add rax, [rsi+64]'; load-op instructions
   # are not memory-renamed) form a chain of 8.24 cycles per iteration
   storeForwardDelay = 6,
   # perf, Ryzen 7 7735U (round 11, 27 forwarding probes: a chain through a store and a load of it): a 1-, 2-, 4- or 8-byte load at
   # any offset inside an older 8-, 16- or 32-byte store forwards with the same latency as at offset 0 (e.g. 'mov [rsi+256], rax;
   # add eax, [rsi+260]': 8.2 cycles per iteration, before: independent, 1.0); forwarding into an xmm register takes 2 cycles more,
   # into a ymm register 3 ('vmovdqu [rsi+256], ymm0; vpaddd ymm0, ymm0, [rsi+256]': 11.0). With these, all 27 probes are within 1 cycle.
   storeForwardOverlap = True,
   vectorStoreForwardDelay = (2, 3),
   vectorStoreDataPorts = 'x',
   # perf, Ryzen 7 7735U (round 17, 394 store probes: 341 within 5 %, 186 with the rule before: two stores per cycle to one 64-byte line, and a constant
   # for loops with 8- or 16-bit stores): stores leave the store queue in program order, one run of consecutive stores to an aligned 32-byte
   # block per cycle. 'mov [rsi], rax; mov [rsi+16], rax': 1.00 cycle per iteration, [rsi] and [rsi+32]: 2.00, [rsi], [rsi+32], [rsi+8],
   # [rsi+40]: 4.00, the same four in address order: 2.11. A run that writes a part of a 4-byte unit written in the 4 cycles before waits (a
   # read-modify-write of the unit): 'mov byte ptr [rsi], al; mov [rsi+128], rbx': 5.00; two byte stores per iteration through a pointer that
   # advances by 2, each followed by a store to a fixed address: 8.50 (only a store that starts a new unit does not wait); 16-bit
   # stores in pairs that fill a unit: no wait (2.02).
   storeCommitRule = (32, 4, 5, 4),
   memOpsPerGroup = 3,
   aguGroupPort = 'i',
   twoSlotIndexedMem = True,
   loadQueueSize = 44,
   loadQueueHold = 9,
   fpSchedulers = (('kmo', 32), ('lnp', 32)),
   storeForwardAppend = True,
   microcodeDispatch = ((('SHLD (R', 'SHRD (R'), 1, 1),
                        (('BSF (R16, R', 'BSF (R32, R', 'BSF (R64, R', 'CMPXCHG (R16', 'CMPXCHG (R32', 'CMPXCHG (R64'), 2, 0),
                        (('BSR (R16, R', 'BSR (R16, M', 'BSR (R32, R', 'BSR (R32, M', 'BSR (R64, R', 'BSR (R64, M'), 3, 0),
                        (('SHLD (M', 'SHRD (M'), 1, 0),
                        (('BTC (M16, R', 'BTC (M32, R', 'BTC (M64, R', 'BTR (M16, R', 'BTR (M32, R', 'BTR (M64, R', 'BTS (M16, R', 'BTS (M32, R',
                          'BTS (M64, R'), 2, 0),
                        (('DPPD (XMM, XMM', 'VDPPD (XMM, XMM, XMM'), 2, 0),
                        (('DPPS (XMM, XMM', 'VDPPS (XMM, XMM, XMM', 'VDPPS (YMM'), 3, 0)),
   divCarriedRemainder = ((('DIV (R64', 'DIV (M64'), 9, 12), (('DIV (R32', 'DIV (M32'), 3, 6)),
   # perf, Ryzen 7 7735U: 8 nops + dec/jnz (9 macro-ops): 2 cycles per iteration (dispatch width alone: 1.5); 10 nops: 2; 12: 2.17; 14: 2.5.
   # An entry does not span a 64-byte boundary, and a 64-bit immediate uses two slots (4 x 'mov r64, imm64' + dec/jnz: 2 cycles; 7 (70 bytes): 3)
   opCacheEntryOps = 8,
   # perf, Ryzen 7 7735U (microbench SET=opc): immediate and displacement fields (8 or 32 bits, integer or vector instructions) also limit an
   # entry: with 8 macro-ops at most 3 (two loads with displacements and one immediate: 1.34 cycles per iteration; two immediates: 2.00), each
   # unused op slot holds two more, and at most 5 in total (7 ops and 5 fields: 1.28; 6 ops and 6 fields: 2.00); the size of the fields and of
   # the instructions does not matter
   opCacheEntryFields = 3,
   opCacheMaxFields = 5,
   # Instructions with more than two macro-ops are microcoded. Such an instruction ends its op-cache entry (it may still join the entry
   # before it), and no other instruction is delivered until the microcode sequencer has delivered its macro-ops, 4 per cycle. Fitted on
   # random loops (perf, Ryzen 7 7735U, microbench dev9): 'pcmpestri xmm1, [rsi+r14+32], 1' with 7 integer instructions: 5.01 cycles per
   # iteration (4.00 predicted without this rule, 5.00 with it); 'cmpxchg r9, r8' with 8: 4.00 (3.00 -> 4.00). uops.info's throughput of
   # such instructions is about ceil(macro-ops / 4) + 1 (CMPXCHG (R64, R64), 5 macro-ops: 3; PCMPESTRM (XMM, M128, I8), 12: 4).
   # Not explained: 'vmpsadbw xmm3, xmm5, xmm9, 1' (4 macro-ops) with 6 integer instructions takes 3.00 cycles (predicted 2.00).
   # Round 17: they are also dispatched alone, 4 macro-ops per cycle (microcodeAlone); this replaces the time of the sequencer.
   microcodeOps = 2,
   microcodeWidth = 4,
   # perf, Ryzen 7 7735U (microbench lb/r10b.txt): a vector value that passes between the integer domain (vpaddd, vpalignr, ...) and the
   # floating-point domain (vmaxps, vandps, vmulps, FMA, ...) arrives one cycle later in each direction: chains of 4 alternating
   # 'vpaddd'/'vmaxps', 'vpalignr'/'vmaxps' or 'vpalignr'/'vandps' take 8.0 cycles per iteration, 4 of one kind 4.0; integer shuffles,
   # shifts, blends and multiplies next to vpaddd: no delay. vperm2i128 forms a domain of its own ('vperm2i128' + 'vpaddd' twice: 12.95,
   # latencies 3 + 1; 'vperm2i128' alone: 3). Loads, stores and other moves have no domain.
   # Shuffles, unpacks and immediate blends of floating-point vectors (shufps/pd, unpck*, blendps, movlhps, movhlps, movshdup, movsldup, movddup,
   # insertps; xmm, ymm and memory-source forms, legacy and VEX) and movq between vector registers are integer-domain operations: 6.00 cycles
   # per iteration in a chain with addps, 2.00 with paddd. blendpd, the variable blends and movss/movsd between vector registers are
   # floating-point operations (4.00 with addps or addpd, 4.01 with paddd). See vectorDomain in uiCA.py.
   domainBypassDelay = 1,
   # perf, Ryzen 7 7735U (microbench lb/r9b.txt): a chain of K FMAs per iteration (independent iterations) takes 4.05, 5.07, 6.48, 10.09
   # and 18.86 cycles per iteration for K = 8, 10, 12, 16, 24 (latency 4, two FMA pipes: K/2 without a limit on the uops that wait): about
   # 56 FP uops wait in the scheduler, younger ones in the non-scheduling queue
   fpSchedulerSize = 56,
   fpSchedulerPorts = 'klmnop',
   # perf, Ryzen 7 7735U (round 11, window probes: two independent 60-cycle chains of 20 'vmulpd' separated by N instructions that write
   # vector registers): flat up to N = 112, then a jump of 12 cycles at N = 116 and about 1 cycle per 4 more, with ymm or xmm
   # destinations, with or without vector loads among them. 144 in-flight writers reproduce the onset (consistent with 160 physical
   # registers minus the 16 architectural YMM registers; the Software Optimization Guide gives no FP register count); a register
   # freed at retirement that can be allocated again only 10 cycles later reproduces the jump and the slope, also for chains of 10
   # and 30 (mean error per probe group, 5 groups of 13-23 probes: 1.4-3.6 %; without the
   # delay 8-18 %; delays 8 / 12: 1.1-6.7 / 2.2-3.6 %). Fillers that are all vector loads cost more than modeled (9 %, unexplained).
   vecRegFileSize = 144,
   vecRegFreeDelay = 10,
   # perf, Ryzen 7 7735U (microbench lb/r9a.txt): a 32-byte load that crosses a 64-byte line occupies its load port for 2 cycles (4 such
   # loads per iteration: 3.96 cycles, 8: 7.97; 'vmovups ymm, [rdi+4k]' for k = 0..7 from a pointer that advances by 32, 3.5 crossing
   # loads per iteration: 6.00, predicted 5.78); also 8- and 16-byte loads (6 crossing 8-byte loads: 4.03); the latency is 1 cycle longer
   # (not modeled). Only crossings that the addresses of the loop make knowable (see splitLoadPatterns in instructions.py).
   splitLoadCycles = 2,
   # SOG 19h, 2.10.2: ALU0 has branch capability and a separate branch unit (BRU, port 'q') is attached to scheduler 3. Loop benchmarks
   # (microbench lb/r9b.txt, r9c.txt): a fused CMP/TEST + Jcc takes no ALU slot (3 adds + 'inc rax' + 'cmp rcx, rax; jne': 1.00 cycles per
   # iteration, before 1.50, now 1.00), K adds + a fused DEC + Jcc take (K + 1) / 4 cycles (the fused pair needs an ALU: ALU0), and at
   # most two branches execute per cycle (K x not-taken 'test; jne' + 'dec; jne': (K + 1) / 2). Of the 193 loop benchmarks of rounds 9
   # and 10, 123 -> 131 within 10 % (MAPE 12.1 -> 9.5 %).
   branchPorts = 'aq',
   # (Round 17: with the binding to the queues, port d, too, and one of d and q per cycle.)
   fusedALUBranchPorts = 'adq',
   # SOG 19h, 2.8.5: CMP/TEST with a memory operand and the reg/mem forms of the fusible instructions fuse with a following Jcc;
   # retired macro-ops (perf, Ryzen 7 7735U, real-loop diagnosis): 29 development loops with 'cmp'/'test' with a memory operand + Jcc
   # retire one macro-op fewer per iteration than the model had
   amdBranchFusionRules = True,
   # perf, Ryzen 7 7735U (round 12, microbench/pb: probes t_* and u_*, chains through the address): [base], [base+disp] and [base+index]
   # 4 cycles; [base+index*2/4/8], with or without a displacement, and [base+index+disp] 5 cycles, whichever register is on the chain,
   # after a load or an ALU op, for load-ops (xor, popcnt, imul), sign-extending loads (5 -> 6) and vector loads (9 -> 10 with the move
   # back); the three table-driven CRC steps of the real loops: 8.02 / 7.98 / 7.00 cycles, before 7 / 7 / 6. SOG 19h, 2.6.2: 4- or
   # 5-cycle integer load-to-use latency.
   complexAddressLoadDelay = 1,
   # SOG 19h, 2.10.1: four integer schedulers of 24 entries; 2.10.2: each with one ALU and an AGU (0-2) or the branch unit (3). Window
   # probes (round 12, microbench/pb: probes w_*: a 60-cycle chain, N fillers that wait for it, a second 60-cycle chain): slower from 24
   # IMUL fillers (ALU1 only; 76.1 cycles, before 60.0, now 77.0), from 48 RORX (ALU1/2; 77.1, now 75.5) and from 88 LEA (any ALU; 74.1,
   # now 74.5); fillers that do not wait cost nothing. The size is the one that reproduces the onsets with the rule of
   # schedulerQueues (issue stops when a queue has no room for a full issue group): 57 of the 69 window probes within 5 % (before 40).
   schedulerQueues = (('ag', 26), ('bh', 26), ('ci', 26), ('dq', 26)),
   # perf, Ryzen 7 7735U (round 12, microbench/pb: probes l_*): the lane-crossing and ymm-widening instructions share one unit: two of
   # one kind and two of another take the sum of their times (vextracti128 + vinserti128 4.00 cycles, vextracti128 + vpmovzxbw 4.49,
   # vpmovzxbw + vpermq 5.23, three kinds 6.39 and 7.22; before 2.0 to 3.3, now 4.0 to 7.0), while each kind alone was right
   sharedThroughputKeys = (('lanecross', ('VEXTRACTI128 ', 'VEXTRACTF128 ', 'VINSERTI128 ', 'VINSERTF128 ', 'VPERM2I128 ', 'VPERM2F128 ',
                                         'VPERMQ (YMM', 'VPERMPD (YMM', 'VPERMD (YMM', 'VPERMPS (YMM', 'VPBROADCASTB (YMM', 'VPBROADCASTW (YMM',
                                         'VPBROADCASTD (YMM', 'VPBROADCASTQ (YMM', 'VBROADCASTSS (YMM', 'VBROADCASTSD (YMM', 'VBROADCASTI128 ',
                                         'VBROADCASTF128 ', 'VPMOVZXBW (YMM', 'VPMOVZXBD (YMM', 'VPMOVZXBQ (YMM', 'VPMOVZXWD (YMM',
                                         'VPMOVZXWQ (YMM', 'VPMOVZXDQ (YMM', 'VPMOVSXBW (YMM', 'VPMOVSXBD (YMM', 'VPMOVSXBQ (YMM',
                                         'VPMOVSXWD (YMM', 'VPMOVSXWQ (YMM', 'VPMOVSXDQ (YMM')),),
   sameRegMoveEliminated = True, # perf, Ryzen 7 7735U (microbench SET=movs): 'mov r11d, r11d; sub r11, r12' runs at 1 cycle per iteration
   loadPorts = 'ghi',
   storeAddrPorts = 'yz', # virtual ports for the store-address uops of read-modify-write instructions; see convertXML.py
   storeDataPorts = 'stx',
   fusiblePorts = 'ghi',
   dividerPort = 'a',
   loadLatency = 4, # SOG 19h, 2.12 (integer loads)
   portNames = {'a': 'ALU0', 'b': 'ALU1', 'c': 'ALU2', 'd': 'ALU3', 'q': 'BR', 'g': 'AGU0', 'h': 'AGU1', 'i': 'AGU2', 's': 'SD0', 't': 'SD1',
                'k': 'FP0', 'l': 'FP1', 'm': 'FP2', 'n': 'FP3', 'o': 'FP4', 'p': 'FP5', 'x': 'FPSt', 'y': '(SA0)', 'z': '(SA1)'},
)

# Experimental: Alder Lake P-cores (Golden Cove). Based on the ICL configuration; apart from the LSD, the front-end parameters and the port
# assignment were not reverse-engineered for this microarchitecture (use -simpleFrontEnd to ignore the front end).
# Widths and buffer sizes are the commonly cited figures for Golden Cove; they were NOT checked against Intel's optimization manual. The
# reservation station is modeled as one pool. Ports as named by uops.info: 0, 1, 5, 6, B (ALUs), 2, 3, A (loads), 4, 9 (store data), 7, 8 (store address).
# Measured on a Core i7-12650H: register moves are eliminated, and the instructions that uops.info reports with zero uops (64-bit add/sub with an
# 8-bit immediate, inc, dec, lea with base and displacement) have zero latency but occupy an issue slot.
MicroArchConfigs['ADL-P'] = copy.deepcopy(MicroArchConfigs['ICL'])
MicroArchConfigs['ADL-P'].name = 'ADL-P'
MicroArchConfigs['ADL-P'].XEDName = 'ALDER_LAKE'
MicroArchConfigs['ADL-P'].nDecoders = 6
MicroArchConfigs['ADL-P'].DSBWidth = 8
MicroArchConfigs['ADL-P'].IDQWidth = 144
MicroArchConfigs['ADL-P'].issueWidth = 6
MicroArchConfigs['ADL-P'].RBWidth = 512
MicroArchConfigs['ADL-P'].RSWidth = 205 # unverified
MicroArchConfigs['ADL-P'].retireWidth = 8
MicroArchConfigs['ADL-P'].moveEliminationGPRSlots = 'unlimited'
# LSD: measured on a Core i7-12650H with perf (microbench/lsd_experiment.py): loops of nops with up to 35 uops are delivered by the LSD, and
# their cycle counts are explained by these unroll counts (for loops with fewer than 7 uops, the count cannot be determined this way).
MicroArchConfigs['ADL-P'].LSDEnabled = True
MicroArchConfigs['ADL-P'].LSDUnrolling = dict([(n, 6) for n in range(1, 7)] + [(7, 9), (8, 9)] + [(n, 5) for n in range(9, 19)] + [(n, 3) for n in range(19, 33)] + [(n, 2) for n in range(33, 36)])
MicroArchConfigs['ADL-P'].loadPorts = '23A'
MicroArchConfigs['ADL-P'].fusiblePorts = '237A'
MicroArchConfigs['ADL-P'].portAssignment = 'ICL'
MicroArchConfigs['ADL-P'].renameImmediateFolding = True
# perf, Core i7-12650H: the (macro-fused) branch at the end of a loop is always executed on port 6, while branches that are not taken
# also use port 0 (e.g., microbench loops imul_indep3 and test_jcc3)
MicroArchConfigs['ADL-P'].takenBranchPort = '6'
# perf, Core i7-12650H (microbench/smallloop_experiment.py, measurements/adl-p_i7-12650H/perf_loads.json): three loads per cycle only if they
# access at most two cache lines, e.g., [rsi], [rsi+8], [rsi+64]: 1 cycle; [rsi], [rsi+64], [rsi+128] or three loads from [rsi]: 1.5 cycles.
# Loops with fewer than 7 uops: their cycle counts (e.g., 5 uops: 1.25-1.32 cycles) are explained if the LSD unrolls them (here: 6 times), so
# that uops of different iterations are issued in the same cycle.
MicroArchConfigs['ADL-P'].loadLineSlots = 2
# perf, Core i7-12650H (microbench SET=rmw): e.g., 'add dword ptr [rsi+64], 3' and 'add byte ptr [rsi+64], 3' run at 1 cycle per iteration, while the
# forms with a register source and the 16-bit forms take more than 7 cycles. This agrees with the memory-to-memory latencies measured by
# uops.info (1 vs. 6 or more cycles).
# perf, Core i7-12650H: a read-modify-write instruction that is not memory-renamed and whose operation is a single uop (e.g.,
# 'add word ptr [rsi+64], 3' or 'add dword ptr [rsi+64], ecx') forms a chain of 7.3 cycles per iteration, one more than uops.info's
# latency; for instructions with more uops (shift by cl, adc, rcl, shld) uops.info's latency fits
MicroArchConfigs['ADL-P'].simpleRMWForwardDelay = 1
MicroArchConfigs['ADL-P'].memoryRenaming = 'latency' # and loads into general-purpose registers, see instructions.py
# perf, Core i7-12650H (store-reload chains such as 'mov eax, [rsp+8]; add eax, 1; mov [rsp+8], eax', 1 cycle per iteration; found with real-code
# blocks from BHive, microbench/real): not renamed (6.7-7.8 cycles) are 16-bit loads, MOVSXD loads, and values of 64-bit operations that the renamer
# computes (add/sub with immediate, lea) if they are stored with 32 or 8 bits ('mov eax, [rsp+8]; add rax, 1; mov [rsp+8], eax'); 8-bit loads
# ('movzx eax, byte ptr [rsp+8]; add eax, 1; mov [rsp+8], al') are renamed
MicroArchConfigs['ADL-P'].memRenamingWidths = (8, 32, 64)
MicroArchConfigs['ADL-P'].memRenamingExcluded = ('MOVSX', 'MOVSXD')
MicroArchConfigs['ADL-P'].memRenamingFoldedCheck = True
# perf, Core i7-12650H: 'mov rax, [rsp+8]; mov [rsp+8], eax' (a load that is wider than the store) takes 20 cycles per iteration
MicroArchConfigs['ADL-P'].storeForwardFailDelay = 15
# perf, Core i7-12650H: random loops with a store and a load from the same address that is not memory-renamed (e.g. a vector store and
# load, 'movaps [rsi+7232], xmm7; movaps xmm2, [rsi+7232]') fit a forwarding delay of 5 better than 4 (microbench dev9, fresh, holdout2/3: +0.1..+0.4%
# within 10%, 1-2 loops broken per set)
MicroArchConfigs['ADL-P'].storeForwardDelay = 5
MicroArchConfigs['ADL-P'].rmwForwardDelayOverride = 4 # read-modify-write chains (microbench SET=rmw2, rmwctx) fit the default delay
MicroArchConfigs['ADL-P'].loadValueNumbering = True
# perf, Core i7-12650H (microbench SET=fold7): a register whose value the renamer computed is used by most instructions at no cost ('add r13, 2;
# and r13, r8', also add, sub, xor, lea, not, neg, andn, stores: 1 cycle per iteration), but shifts and rotates get it two cycles later ('add r13, 2;
# shl r13, 5', also lea/inc/sub + shl/shr/rol/ror/shlx: 3 cycles; 'shl r13, 5' alone: 1) and CMOVcc and ADC one cycle later ('add r13, 2; cmovz
# r13, r8': 2; not modeled: it made the check sets slightly worse); IMUL, POPCNT, TZCNT (port 1) at no cost
MicroArchConfigs['ADL-P'].foldedShiftDelay = 2
MicroArchConfigs['ADL-P'].experimental = True
# perf, Core i7-12650H (microbench lb/r9a.txt): a load that crosses a 64-byte line costs as much as three loads (modeled as 3 cycles
# of its port; 4 crossing
# 8- or 32-byte loads per iteration: 4.26 cycles, 8: 8.52; 32-byte loads at 4-byte offsets from a pointer that advances by 32, 3.5
# crossing per iteration: 5.07, predicted 5.02); the latency is 7 cycles longer (not modeled)
MicroArchConfigs['ADL-P'].splitLoadCycles = 3

# Experimental: Ice Lake server (Sunny Cove). uops.info only has measurements for client Ice Lake, on which move elimination for general-purpose
# registers is disabled. On a Xeon Gold 6314U, it is enabled (perf, microbench SET=movs: 'mov r9d, ebx; mov ebx, r9d; or rbx, r8' and the movzx
# variant run at 1.1 cycles per iteration instead of 3). ICX therefore uses the configuration and the instruction data of Rocket Lake (Cypress
# Cove, a port of Sunny Cove with move elimination): mean error on 92 scalar microbench loops measured on the Xeon 6.6%, ICL 17.9%.
# Timings of vector loops on this Xeon were not reproducible (e.g., a chain of vpaddd: 1 or 4 cycles per iteration in different runs) and were
# not used.
MicroArchConfigs['ICX'] = copy.deepcopy(MicroArchConfigs['RKL'])
MicroArchConfigs['ICX'].name = 'ICX'
MicroArchConfigs['ICX'].XEDName = 'ICE_LAKE_SERVER'
MicroArchConfigs['ICX'].dataFrom = 'RKL'
MicroArchConfigs['ICX'].experimental = True
# Store-to-load forwarding (no memory renaming on Sunny Cove), perf, Xeon Gold 6314U: its latency depends on when the load executes. Chains
# through memory take 7.0-7.5 cycles per iteration in short loops ('mov [rsi], rax; mov rax, [rsi]; add rax, 1': 7.48, predicted 6 with the
# default delay; read-modify-write chains, microbench SET=rmw2, rmwctx: 7.0-7.5), but often only about 4 in loops with more instructions
# (random loops, e.g. a store and a 32-bit reload in a chain: 4.06). For read-modify-write instructions the delay is one cycle longer than the
# default (fits the short loops and most random ones); for other loads the default fits the random loops better (fresh set: 81.6% within 10%
# vs. 80.9% with 5).
MicroArchConfigs['ICX'].rmwForwardDelayOverride = 5
# perf, Xeon Gold 6314U: 'mov rax, [rsp+8]; mov [rsp+8], eax' (a load that is wider than the store) takes 19 cycles per iteration
MicroArchConfigs['ICX'].storeForwardFailDelay = 14
# perf, Xeon Gold 6314U: a store and a load-op instruction that reads it in a chain ('mov [rsi+7168], rdx; add rdx, [rsi+7168]') take 7.5-8 cycles
# per iteration in random loops (microbench dev11, found with fuzz/ablate.py; 6 with the default delay); a delay of 5 fits them better than 6
MicroArchConfigs['ICX'].loadOpForwardDelay = 5
MicroArchConfigs['ICX'].loadValueNumbering = True
# perf, Xeon Gold 6314U, random loops (microbench dev13): read-modify-write RCL/RCR chains are one cycle shorter than with rmwForwardDelay
# ('rcl qword ptr [rsi+6656], cl' 11.1 cycles per iteration, predicted 13 with 5; 'rcl word ptr [rsi+6912], 1' 7.1, predicted 9). Other
# shifts and rotates on memory are also about one cycle shorter there (6.0-6.3 instead of 7), but take 6.8-7.3 in the short loops of
# microbench SET=rmw2 and rmwctx (timing-dependent forwarding, see above), so they keep the delay of 5.
MicroArchConfigs['ICX'].rotateCarryRMWForwardDelay = 4
# perf, Xeon Gold 6314U (microbench lb/r9a.txt): a load that crosses a 64-byte line occupies its load port for 2 cycles (4 crossing
# 8- or 32-byte loads per iteration: 4.00 cycles, 8: 8.00; 32-byte loads at 4-byte offsets from a pointer that advances by 32: 6.00,
# predicted 6.00); the latency is 6 cycles longer (not modeled)
MicroArchConfigs['ICX'].splitLoadCycles = 2
# Round 11 (perf, Xeon Gold 6314U, ICX real-loop diagnosis; window probes: two independent 88-cycle vmulpd chains separated by N
# fillers that write ymm registers): flat up to N = 144, 106.7 cycles at N = 160, then about 0.2 cycles per filler. 176 in-flight vector
# writers with registers reusable 10 cycles after retirement (the ZEN3 mechanism) reproduce the onset (108.0 at 160) and the slope
# (127.0 / 152.5 at 256 / 384, measured 128.6 / 154.0); the documented file (224 registers; 192 beyond the 32 architectural zmm) puts the
# onset at 176 fillers (88.0 at 160) and is an upper bound; the other 16 registers held are not explained.
MicroArchConfigs['ICX'].vecRegFileSize = 176
MicroArchConfigs['ICX'].vecRegFreeDelay = 10
# Round 11 (perf, Xeon Gold 6314U, forwarding probes): a 1/2/4-byte load at an offset inside an older 8- or 16-byte store forwards with
# the latency of an exact match (5 cycles per chain; before: independent, 1); into ymm 1 cycle more than into xmm or a GPR (6 against 5);
# a 16-byte load of four 4-byte stores costs 18 cycles of throughput per failing load (1, 2, 4 per iteration: 18.0, 36.0, 72.0; before
# 2, 4, 8; now 18, 36, 72). Not modeled: zmm (7.7).
MicroArchConfigs['ICX'].storeForwardOverlap = True
MicroArchConfigs['ICX'].vectorStoreForwardDelay = (0, 1)
MicroArchConfigs['ICX'].storeForwardFailInterval = 18
# Round 11 (perf, Xeon Gold 6314U, 26 move-elimination probes plus 25 of the diagnosis; uops executed): in loops that take a whole
# number of cycles, the number of eliminable moves that execute per iteration depends only on how many there are (0 for 1-3, 1 for 4-8,
# 2 for 10 and 12), not on their sources, destinations, width (GPR, xmm, ymm), spacing or the loop length: exactly the moves that the
# renamer sees in the fourth slot (index 3) of its 5-wide group, the groups starting at the iteration's first uop. In the model's issue
# groups (the loop stream detector unrolls small loops, the hardware does not) index 3 reproduces 17 of 51 probes' executed moves
# (index 4: 30; none: 6).
MicroArchConfigs['ICX'].moveElimBlockedSlots = (3,)
# Round 11 (perf, Xeon Gold 6314U): lsd.uops is 0 on all dev loops (no LSD on this core; the model keeps the LSD as the stand-in for
# the uop cache's steady state), and a small loop takes at least one cycle per 64-byte line its bytes touch: 4- and 7-instruction loops
# at every 4th offset run at 1.1-1.6 cycles inside one line and at 2.00 whenever they touch two (13 of 13 such offsets; model 1.50; with
# the line delivery 2.01 on 12, 1.52 on one where only the last byte of the loop branch is in the next line). 72 front-end probes
# (N long NOPs) are unchanged except two that touch a second line (2.00, 1.99; now 2.00, 2.00; before 1.50, 1.75).
MicroArchConfigs['ICX'].lsdLineDelivery = True
# Round 14 (perf, Xeon Gold 6314U, window probes: two independent 90-cycle imul chains separated by N fillers that wait for the first
# chain; 717 loops, two passes each): waiting uops fill separate queues. The slowdown starts at 64 waiting ALU uops (alike for uops that
# write a register, set only flags, can use only ports 0 and 6 or only port 5, and for vector uops behind a chain on port 5), at 48 loads, at
# 48 store-address uops and at 36 store-data uops. Mixed half and half with ALU uops, loads start at 48 to 50 loads and store-data uops at 36
# to 38, so they are not in the ALU uops' queue; loads and store-address uops together start at 48 in all (one queue); loads and store-data
# uops together at 36 to 38 of each. Fillers that do not wait cost nothing up to the reorder buffer. The sizes are those of a sweep of the
# model against the probes (the model counts the waiting uops of a queue, the chains' own included, and stops issue when a full issue group
# would not fit): waiting probes below the onsets of the load and store buffers and the register files within 5 %: 184 -> 446 of 507. Not
# reproduced: store-data and store-address waiters together start at 48 in all (model: 68), and the mixes of ALU uops and loads start 12 to 16
# fillers later than in the model. RSWidth (160) stays as the overall cap.
MicroArchConfigs['ICX'].schedulerQueues = (('0156', 84), ('2378', 46), ('49', 38))
# Round 14 (perf, Xeon Gold 6314U, single-form chain probes, 82 loops, two passes each): an AES round (AESENC, AESDEC and their LAST forms)
# next to another vector operation in a chain takes 2 cycles more per round trip than the latencies (AES and VPXOR 6.0 per pair, model 4.0; the
# same with integer, shuffle and FP operations; AES rounds alone 3.0 per operation, as in the data): one cycle in each direction. SHA1RNDS4
# takes 6.0 per operation through either register (data: 6 and 5), and 2 cycles more through its second source when another operation
# produces it (fed by PADDD or SHA1NEXTE 9.0 per pair). AES and SHA probes within 5 %: 23 -> 52 of 56. Not reproduced: SHA256RNDS2 next to other
# operations (7.0 per pair against 5.0), SHA1NEXTE through its source.
MicroArchConfigs['ICX'].aesBypassDelay = 1
MicroArchConfigs['ICX'].shaSrcBypassDelay = 2
MicroArchConfigs['ICX'].regLatencyOverrides = (('SHA1RNDS4 (XMM, XMM, I8)', 6),)
# Round 14 (perf, Xeon Gold 6314U, bodies of 512 to 6,144 NOPs or chain-free instructions of 2 to 8 bytes, with the uop-cache and
# legacy-decoder uop counters): the uop cache holds a 64-byte block in one of 64 sets of 6 entries of 6 uops. Of blocks of 3 entries
# placed 4 KiB apart two run from the uop cache, three, five and nine do not (9 to 27 entries in all), and five and nine such blocks
# 4,160 bytes apart do (six loops; 32 sets of 12 and 16 of 24 do not match them); over 123 bodies the sets separate those that
# run from the uop cache from those that do not with 1 error, a total of 384 entries with 8 (bodies of 5-byte instructions run out at 355
# to 371 entries). An overfilled set keeps 4 entries (fitted on 55 bodies: 49 within 5 %). On 54 new bodies of real instruction mixes,
# four passes each: within 5 % 52 (before 11); 440 entries and more 35 of 35, 360 to 439 entries 9 of 11 (two at -5.2 and -5.5 %).
# Not modeled: a block with more than 18 uops in a 32-byte half is not cached; bodies of 7-byte NOPs run 9 % slower from the uop cache.
# Round 17 (perf, Xeon Gold 6314U; NOP loops of 1- and 2-byte instructions at four offsets, 63 lengths, and 26 loops of mixed instructions): a
# loop of N uops (macro-fused branch included) that is delivered from the uop cache runs at N/5 cycles per iteration, except for N <= 5 (1),
# 7 (1.5), 9 and 10 (2) and 13 to 15 (3). RKL's numbers of unrolled copies give 1.33 cycles for 6 uops (measured 1.20), 2.33 for 11 (2.20),
# 3.50 for 16 (3.20) and 4.00 for 18 (3.60). Five copies have no rounding loss; the other lengths keep RKL's number.
MicroArchConfigs['ICX'].LSDUnrolling = {**MicroArchConfigs['ICX'].LSDUnrolling, **{n: 5 for n in [6, 8, 11, 12] + list(range(16, 71))}}
# Round 17 (perf, Xeon Gold 6314U, about 430 loops, then 150 random loops generated after the rule was fixed): eight reads of general-purpose
# registers per cycle. Copy loops with two loads and two stores per cycle and indexed addresses take 1.76 to 1.99 cycles (predicted 1.20);
# with a zero-idiom index, or with the base only, 1.20. New random loops within 10 %: 58 -> 76 %; limits of 7 and 9: 84 % and 59 % there, but
# 6, 7, 9 and 10 are clearly worse on the 430.
MicroArchConfigs['ICX'].gprReadPorts = 8
MicroArchConfigs['ICX'].DSBSets = 64
MicroArchConfigs['ICX'].DSBSetWays = 6
MicroArchConfigs['ICX'].DSBSetRetain = 4
# Round 11 (perf, Core i7-12650H, window probes of the ADL-P real-loop diagnosis: two 120-cycle chains separated by N fillers that wait
# for the first chain): waiting ALU/vector uops, loads and store uops fill separate queues (onsets at 88 ALU and 96 vector fillers, 72 loads, 64
# store-data uops; ALU and load fillers together 136; fillers that do not wait cost nothing up to 192). Each size puts the model's
# onset on the measured one (the model counts the waiting uops of a queue, the chains' own included, and stops issue when a full
# 6-uop group would not fit): 110 / 70 / 50. Commonly cited Golden Cove figures (97 math, 70 load, 38 store; not found in a primary
# source) agree for loads; 97 starts the vector probe 8-16 fillers early (13-19 cycles too slow), 38 the store probe at 40 instead of 64.
# RSWidth (205) stays as the overall cap.
MicroArchConfigs['ADL-P'].schedulerQueues = (('0156B', 110), ('23A', 70), ('4789', 50))
# Round 11 (ADL-P diagnosis, 14 probe pairs): the 2-cycle fast FP add/sub reaches another add/sub in 2 cycles but every other kind of
# consumer (mul, FMA, max, min, cvt, logic, shuffle, integer add, blend) one cycle later
MicroArchConfigs['ADL-P'].fastAddBypassDelay = 1
# Round 11 (ADL-P diagnosis probes): a GPR load at an offset inside an older store forwards in 6 cycles ('mov [rsi+256], rax; add eax,
# [rsi+260]': 7.0 per iteration); failing 16-byte loads of four 4-byte stores 17.0 / 34.0 / 68.0 cycles for 1 / 2 / 4 per iteration
MicroArchConfigs['ADL-P'].storeForwardOverlap = True
MicroArchConfigs['ADL-P'].storeForwardFailInterval = 17
# Round 11 (ADL-P diagnosis, window probe: N vpaddd xmm fillers between two 120-cycle chains): flat to 224, 126.2 at 240, a jump to 147.0 at
# 256, then about 0.25 per filler. 264 in-flight vector writers with the ZEN3/ICX free delay of 10 cycles reproduce it (mean error about
# 3 %; without the delay about 6 %, the jump missing). Documented: 332 vector registers (Intel's figure for Golden Cove); 264 is the
# probe's onset.
MicroArchConfigs['ADL-P'].vecRegFileSize = 264
MicroArchConfigs['ADL-P'].vecRegFreeDelay = 10
# Round 11 (ADL-P diagnosis, window probe: N 'lea r, [r13+r14]' fillers): slower from 192 fillers (127.2); 232 in-flight GPR writers put
# the model's onset there (128.0; past it about 4 % low). Documented: 280 integer registers.
MicroArchConfigs['ADL-P'].gprRegFileSize = 232


# Gracemont (Alder Lake E-core): back end from throughput probes on a Core i7-12650H E-core (CPUs 12-15, perf
# 'cpu_atom'); instruction data from uops.info ADL-E (uop counts, throughputs, latencies; no ports: they are synthesized in convertXML.py
# from gm_ports.json). Not modeled: the front end (loops of up to 64 fused uops are delivered at the issue width, which the probes show for
# loops of at most 32 bytes); larger loops use the inherited decoder settings.
MicroArchConfigs['ADL-E'] = copy.deepcopy(MicroArchConfigs['ADL-P'])
MicroArchConfigs['ADL-E'].name = 'ADL-E'
MicroArchConfigs['ADL-E'].gmPortTable = 'gm_ports.json'
MicroArchConfigs['ADL-E'].portAssignment = 'leastLoaded'
MicroArchConfigs['ADL-E'].issueWidth = 5        # probes: N one-byte NOPs + dec/jnz = (N+2)/5 cycles for N = 4..24
MicroArchConfigs['ADL-E'].RBWidth = 256          # probes: two 150-cycle chains overlap up to 208 NOPs between them, not at 224
MicroArchConfigs['ADL-E'].RSWidth = 256
# Queues for waiting uops (issue stops when a queue has no room for a full issue group; counted by assigned port), from the window
# probes (two 150-cycle imul chains with N waiting adds or loads between them): all 42 within 5 % for ALU 42-48 with loads 40-48 (7
# without queues); the middle of that range. Port-bound probes shift slightly (112 -> 117 of 189 single-form and pair probes within
# 5 %). Vector uops: one shared queue; with N independent waiting vector uops behind a chain, the onset is at 88 (vpaddd) to 96
# (vaddps); sizes 86-96 reproduce 38 of 40 such probes, the middle of that range is used. Store queue: not probed (no limit).
MicroArchConfigs['ADL-E'].schedulerQueues = (('0156', 44), ('23', 44), ('ABC', 91))
# Of the waiting vector uops at most 26 are in the scheduler; younger ones wait in order (as for ZEN3's FP scheduler). Probes:
# chains of dependent vector uops run 30-60 % slower than with one queue alone; 26 reproduces 16 of 26 of them (24: 10, 28: 14,
# 30: 13), so the size is only roughly set.
MicroArchConfigs['ADL-E'].fpSchedulerSize = 26
MicroArchConfigs['ADL-E'].fpSchedulerPorts = 'ABC'
# 256-bit FP add, mul, FMA, min, max and compares: one uop on each of the two FP ports (convertXML.py)
MicroArchConfigs['ADL-E'].gmSplitWideAB = True
# Vector domain crossings (alternating chains): FP -> vector integer 3 cycles (addps, addss, maxps, cmpps, FMA, roundps), 2 from mulps
# and mulpd, 0 from the FP logic ops (andps, andnps, orps, xorps, andpd); vector integer -> FP 0 (seven consumers). Other FP producers
# (mulss, mulsd, divps, ...) were not probed and take 3.
MicroArchConfigs['ADL-E'].domainBypassDelayMap = (('fp', 'int', 'MULP', 2), ('fp', 'int', 'AND', 0), ('fp', 'int', 'OR', 0),
                                                  ('fp', 'int', 'XOR', 0), ('fp', 'int', '', 3))
# GPR <-> vector crossings: every measured round trip is 10 cycles (vmovq, vmovd, movq, vpinsrq, vpextrq/d, vpmovmskb, vmovmskps,
# vcvttss2si in any pairing), 11 with vcvtsi2ss into the vector register (uops.info: 9 each way). Only the round trip can be measured;
# it is split 5 + 5. VEX/legacy and 32/64-bit twins of the measured forms take the same values.
MicroArchConfigs['ADL-E'].gprVecLatencyOverrides = (
                                                    ('MOVQ (XMM, R64)', 5),
                                                    ('VMOVQ (XMM, R64)', 5),
                                                    ('MOVD (XMM, R32)', 5),
                                                    ('VMOVD (XMM, R32)', 5),
                                                    ('PINSRQ (XMM, R64, I8)', 5),
                                                    ('VPINSRQ (XMM, XMM, R64, I8)', 5),
                                                    ('PINSRD (XMM, R32, I8)', 5),
                                                    ('VPINSRD (XMM, XMM, R32, I8)', 5),
                                                    ('CVTSI2SS (XMM, R32)', 6),
                                                    ('CVTSI2SS (XMM, R64)', 6),
                                                    ('VCVTSI2SS (XMM, XMM, R32)', 6),
                                                    ('VCVTSI2SS (XMM, XMM, R64)', 6),
                                                    ('MOVQ (R64, XMM)', 5),
                                                    ('VMOVQ (R64, XMM)', 5),
                                                    ('MOVD (R32, XMM)', 5),
                                                    ('VMOVD (R32, XMM)', 5),
                                                    ('PEXTRQ (R64, XMM, I8)', 5),
                                                    ('VPEXTRQ (R64, XMM, I8)', 5),
                                                    ('PEXTRD (R32, XMM, I8)', 5),
                                                    ('VPEXTRD (R32, XMM, I8)', 5),
                                                    ('PMOVMSKB (R32, XMM)', 5),
                                                    ('VPMOVMSKB (R32, XMM)', 5),
                                                    ('MOVMSKPS (R32, XMM)', 5),
                                                    ('VMOVMSKPS (R32, XMM)', 5),
                                                    ('CVTTSS2SI (R32, XMM)', 5),
                                                    ('CVTTSS2SI (R64, XMM)', 5),
                                                    ('VCVTTSS2SI (R32, XMM)', 5),
                                                    ('VCVTTSS2SI (R64, XMM)', 5),
)
MicroArchConfigs['ADL-E'].loadPorts = '23'
MicroArchConfigs['ADL-E'].storeAddrPorts = '78'
# '4' and '9': uiCA pairs two stores to one 64-byte line (probes: 2 stores per cycle to one line, 1 to different lines)
MicroArchConfigs['ADL-E'].storeDataPorts = '49'
MicroArchConfigs['ADL-E'].fusiblePorts = '2378'
# Probes: one taken branch per cycle, on a jump port that takes no ALU slot (16 adds + taken jmp: 4.5 cycles)
MicroArchConfigs['ADL-E'].takenBranchPort = 'D'
MicroArchConfigs['ADL-E'].loadLatency = 4        # probe: 'mov rax, [rdi+rax]' chain 4 cycles per link (uops.info ADL-E: 4)
MicroArchConfigs['ADL-E'].IDQWidth = 64
MicroArchConfigs['ADL-E'].LSDEnabled = True
MicroArchConfigs['ADL-E'].LSDUnrolling = {n: 5 for n in range(1, 65)}
MicroArchConfigs['ADL-E'].renameImmediateFolding = False
# Probes: chained 'mov [rsi+8k], rax; mov rax, [rsi+8k]' issue- or store-bound (4 pairs 2.02, 8 pairs 4.08; 24 / 48 without
# renaming); RMW to one address 1.18 per iteration; ADL-P's renaming rules (GPR data) reproduce 10 more memory probes and change no other
# probe.
MicroArchConfigs['ADL-E'].memoryRenaming = 'latency'
# Not modeled: partial flags writers (inc, dec, rol, bt) chaining through the flags (9 inc + dec = 10.0 cycles); treating the flags as one
# register reproduced 27 more probes and lost 26 (ptest/vtestps loops,
# cmov and inc mixes), so it was left out.
MicroArchConfigs['ADL-E'].fastAddBypassDelay = None
# Probes: N independent vector writers behind a chain slow down from between 176 and 192; 182-196 reproduce 18 of 18
MicroArchConfigs['ADL-E'].vecRegFileSize = 189
MicroArchConfigs['ADL-E'].gprRegFileSize = None

# Two byte stores to different blocks and 2, 4, 6, 8 loads: 2.5, 3.4, 3.9, 4.5 cycles; with 32-bit stores 2.0, 2.0, 2.7, 3.3
MicroArchConfigs['ZEN3'].storeCommitBlocksLoads = True

# Flags are renamed as one unit: an instruction that does not write every status flag waits for the old flags (1 cycle) and passes
# them on, so the flag writers of a loop form one chain (probes: 'adc rax, rbx; X' x4 = 13.00 cycles for each of these; adc8 17.00)
MicroArchConfigs['ADL-E'].gmFlagMerge = ('INC', 'DEC', 'ROL', 'ROR', 'BT', 'CLC', 'STC', 'CMC', 'SAHF', 'ADCX', 'ADOX')
# Vector zero idioms take no port (8 alone: 2.00 cycles xmm, 3.67 ymm = issue bound; 6 x (zero + FMA): FMA port bound)
MicroArchConfigs['ADL-E'].gmZeroIdiomNoPort = ('XORPS', 'XORPD', 'VXORPS', 'VXORPD', 'PXOR', 'VPXOR', 'PSUBB', 'PSUBW', 'PSUBD', 'PSUBQ',
                                                'VPSUBB', 'VPSUBW', 'VPSUBD', 'VPSUBQ')
MicroArchConfigs['ADL-E'].gmDestFalseDep = ('ROUNDPS', 'ROUNDPD', 'VROUNDPS', 'VROUNDPD', 'VPERMQ (YMM, YMM, I8)',
                                          'VPERMPD (YMM, YMM, I8)')
MicroArchConfigs['ADL-E'].wbConflictPorts = 'AB'
MicroArchConfigs['ADL-E'].wbFmaOnly = True
# With wbFmaOnly: three result classes conflict with each other on ports A and B: FMA, other uops of latency 2 or more (FP add, mul,
# max, convert, vpmulld) and 1-cycle uops. One independent vaddps/vmulps/vmaxps/vcvtdq2ps per iteration makes a chain of 1-cycle
# merges, paddd or shufps 0.2-0.3 cycles per iteration slower; vandps and vpaddd do not; an FP add does not slow an FP add chain.
MicroArchConfigs['ADL-E'].wbLatClasses = True
# batch MV: four legacy movss/movsd xmm, xmm in a row through one register 4.01 cycles, with orps/paddd/shufps 2.00 (merge latency 1)
MicroArchConfigs['ADL-E'].movssMergeLatency = 1
# movss/movsd between vector registers (legacy and VEX) are vector integer operations for domain crossings: addps -> movss -> addps
# chains take 7 cycles (3 + 1 + 3), paddd -> movss and movss -> paddd/pshufd/shufps 2
MicroArchConfigs['ADL-E'].scalarMoveIntDomain = True
# Write-back conflicts on port 1 (probes on a Core i7-12650H P-core: a 1-cycle add/lea/xor chain beside K independent 3-cycle port-1
# uops (imul, pext, popcnt) slows by about 0.3 / 0.7 / 1.2 cycles for K = 1 / 2 / 3; 1-cycle port-1 uops (bswap, bts) do not slow it;
# vector multiply/FMA results on port 1 do not slow 1-cycle vector chains). Only uops with a general-purpose register result take part.
MicroArchConfigs['ADL-P'].wbConflictPorts = '1'
MicroArchConfigs['ADL-P'].wbGprOnly = True
# Loads find their store by the canonical address (perf, forwarding probes on the four CPUs: 'mov rax, [rdi]; add rax, 1; mov [rdi+8], rax;
# add rdi, 8' takes 6.6 / 1.0 / 1.0 / 1.5 cycles per iteration on ICX / ZEN3 / ADL-P / ADL-E, with four adds 9.0 / 4.0 / 4.0 / 4.0; before, the
# load was independent of the store). Memory renaming of such a load needs the latest execution of the store instruction (a load of what was
# stored two iterations before, four adds: 5.5 / 4.5 / 5.0 on ZEN3 / ADL-P / ADL-E); on ZEN3 also at most 15 stores in between; on ADL-P
# base + displacement on both sides ([rdi+rcx*8], four adds: 9.3); on ADL-E no read-modify-write with an index. On ZEN3 the conditions hold for
# every load; on ADL-P and ADL-E they are limited to the added matches (no development loop changes if they are extended; the probes for
# ADL-P say that they should be: 'mov rax, [rsi+rcx*8]; ...; mov [rsi+rcx*8], rax' with four adds takes 9.0, predicted 4).
for cpu in ('ICX', 'ZEN3', 'ADL-P', 'ADL-E'):
   MicroArchConfigs[cpu].canonicalAddresses = True
MicroArchConfigs['ZEN3'].memRenamingLatestStore = True
MicroArchConfigs['ZEN3'].memRenamingMaxStores = 15
MicroArchConfigs['ZEN3'].memRenamingRulesForAll = True
# Loops that do not fit in the op cache (perf, Ryzen 7 7735U, op-cache miss counter 0x28F umask 4, about 1,500 generated straight-line bodies
# of up to 30 KB): 64 sets of 8 entries, the set is the 64-byte line of the entry's first byte, least recently used entries are replaced.
# In long straight-line code an entry continues into the next line. It holds at most 8 slots, and each two 32-bit fields beyond 4 cost one slot
# (immediate, displacement and branch target: 1 field each, 64-bit immediate: 2); an instruction takes 1 slot per macro-op, at most 2, and 2 if
# it reads and writes memory or is an indexed store of a general-purpose register. An iteration runs from the op cache up to the first entry
# that misses; everything after it, up to the taken loop branch, comes from the decoders, whether it is cached or not. Only the first 127
# entries after the miss are written, so the point of the first miss moves from iteration to iteration in a short pattern. The number of
# lines that miss is within 3 % or 3 lines for 447 of 480 mixed bodies, and 478 are right about whether the body fits.
# Decoders (bodies of 1- to 12-byte instructions): 4 instructions per cycle (cmp + jcc: two), 16 bytes per cycle; 10-byte movabs: 1 per cycle.
# A switch and back costs no cycles that the queue in front of dispatch does not hide (an extra one: -4 to -9 cycles); not modeled.
MicroArchConfigs['ZEN3'].opCacheSets = 64
MicroArchConfigs['ZEN3'].opCacheFillEntries = 127
MicroArchConfigs['ZEN3'].microcodeAlone = True
MicroArchConfigs['ZEN3'].aluSlotMicrocodeCovers = True
# perf, Ryzen 7 7735U (round 17): the results of ALU1 (1, 3 or 4 cycles) conflict; widening multiplies claim the cycle of their first result (measured, for
# the other instructions with two latencies a fit)
MicroArchConfigs['ZEN3'].wbConflictPorts = 'b'
MicroArchConfigs['ZEN3'].wbFirstResult = True
MicroArchConfigs['ZEN3'].wbMaxOvertakes = 4
# perf, Ryzen 7 7735U (round 17): the four integer queues. Measured: one ALU uop per queue and cycle, the choice by the entries of some cycles before, no
# choice at the dispatch; the three numbers were chosen with probes (24 entries: also SOG 19h, 2.10.1)
MicroArchConfigs['ZEN3'].queueBinding = (3, 3, 24)
MicroArchConfigs['ZEN3'].gprToVecOnePerCycle = True
MicroArchConfigs['ZEN3'].gprToVecNoFpEntry = True
# perf, Ryzen 7 7735U (round 17): moves and zero idioms take no vector register, instructions with several FP uops take more than one. The map is measured,
# the two numbers (before: 144 and 10, without the 16 registers that are always in use) are a fit.
MicroArchConfigs['ZEN3'].vecRegMap = True
MicroArchConfigs['ZEN3'].vecRegFileSize = 156
MicroArchConfigs['ZEN3'].vecRegFreeDelay = 6
# perf, Ryzen 7 7735U (round 17): these forms with the same register as both sources take a macro-op, but no FP port and no vector register, also if they
# write another register
MicroArchConfigs['ZEN3'].gmZeroIdiomNoPort = ('VPXOR', 'VXORPS', 'VXORPD', 'VPANDN', 'VANDNPS', 'VANDNPD', 'VPSUBB', 'VPSUBW', 'VPSUBD', 'VPSUBQ',
                                              'VPCMPGTB', 'VPCMPGTW', 'VPCMPGTD', 'VPCMPGTQ')
# perf, Ryzen 7 7735U (round 17): the width of the store counts, not that of the destination of the load
MicroArchConfigs['ZEN3'].wideStoreForwardDelay = 1
MicroArchConfigs['ZEN3'].storeDataFinish = 1
MicroArchConfigs['ZEN3'].idiomWritesFlags = True # see AMD_SAME_REG_NO_UOP_RE in convertXML.py
# Failed store forwarding (perf, Ryzen 7 7735U, round 17): the load waits until the store has entered the write buffer. The 5 entries and the block of 32
# bytes have little support, the other numbers are from probes ('mov rax, [rsp+8]; mov [rsp+8], eax', a load that is wider than the store: 18 cycles)
MicroArchConfigs['ZEN3'].storeWriteBuffer = (32, 4, 5, 17, 7, 2, 7, 5)
# perf, Ryzen 7 7735U (round 17, loops with PUSH and POP, and MOV, LEA, loads, stores or load-ops with RSP): they take what the same loops with R14 take
# ('push r12; mov r9, rsp; pop r12; mov r8, rsp': 1.00 cycle per iteration, 2.00 with synchronization uops)
MicroArchConfigs['ZEN3'].noStackSyncUops = True
MicroArchConfigs['ADL-P'].memRenamingLatestStore = True
MicroArchConfigs['ADL-P'].memRenamingAddressForms = 'baseDisp'
MicroArchConfigs['ADL-E'].memRenamingLatestStore = True
MicroArchConfigs['ADL-E'].memRenamingAddressForms = 'noIndexedRMW'
# POPCNT, LZCNT and TZCNT do not read their destination (perf, Core i7-12650H, 32- and 64-bit registers, register and memory source: four adds to
# r8 followed by 'popcnt r8, r14' take 1.4-1.5 cycles per iteration on a P-core and 1.8-1.9 on an E-core; 5.0 if it waited for r8, as BSF does)
MicroArchConfigs['ADL-P'].zeroLatencyDestNotRead = True
MicroArchConfigs['ADL-E'].zeroLatencyDestNotRead = True
# also on ICX (perf, Xeon Gold 6314U, round 17; the instruction followed by 4 vmulps or 4 imul on its result, back to its own destination), and
# VBLENDMPS and VPBLENDMD/Q with a mask: 2.0 to 3.5 cycles per iteration, predicted 7 to 17. VCVTPD2PS ymm{k1}, [mem] does depend on it (20.1).
MicroArchConfigs['ICX'].zeroLatencyDestNotRead = True
# Three independent popcnt and eight lea per iteration run at 3.00 cycles, port 1 executes only the popcnt. Without a limit, one lea on port 1
# starves until it blocks the reorder buffer (predicted: 3.67). The probes are reproduced by every limit from 2 to 32 cycles.
MicroArchConfigs['ADL-P'].wbMaxOvertakes = 16
# One additional cycle between an AES round and another vector operation, in both directions (perf, Core i7-12650H P-core: aesenc + pxor, paddd,
# shufps or andps in a chain 6.0 cycles per pair, aesenc alone 3.0)
MicroArchConfigs['ADL-P'].aesBypassDelay = 1
# fastAddBypassDelay applies to all inputs of the consumer (perf, Core i7-12650H P-core: a chain of eight mulps, maxps or shufps whose second
# operand was written once by an addps, up to 200 instructions earlier or before the loop, takes one cycle more per link: 40.0 instead of 32.0)
MicroArchConfigs['ADL-P'].fastAddDelaysAllInputs = True
# A shift of a renamer-computed value keeps its port busy for two cycles (perf, Core i7-12650H P-core: K pairs of lea or add with an immediate and
# shr or shrx of the result, with the loop branch: K + 0.5 cycles per iteration for K = 1 to 6; one uop per shift)
MicroArchConfigs['ADL-P'].foldedShiftPortCycles = 2
# An unlaminated uop is one of the first three queue entries of its issue group (perf, Core i7-12650H P-core: loops of nops with one to four
# 'cmp byte ptr [rdi+r13], 1' or 'vpaddb xmm, xmm, [rdi+r13]' at regular and random positions, 58 of 62 within 3 %; counting slots: 54)
MicroArchConfigs['ADL-P'].unlaminatedStartEntries = 3
# 1-cycle 256-bit operations, loads and stores together reach about 3.27 per cycle (perf, Core i7-12650H P-core: K independent vpaddq ymm and L
# loads of 32 bytes: 6.05 cycles for K = 12, L = 8, 7.35 for L = 12; the ports would allow 4.0; 256-bit loads and stores alone: L + 1.2 S per
# 3.27). Multiplies, FP additions, conversions, xmm operations and general-purpose instructions do not take part; loads narrower than 32 bytes
# weigh about half. Not reproduced: 3-cycle operations in the mix relax the limit, some shuffles count. uops.info's ADL-P has a weaker limit
# (vpaddb ymm, ymm, m256: 0.40 cycles; here 0.61), so it may depend on the processor or its microcode.
MicroArchConfigs['ADL-P'].vecMemBudget = 327
MicroArchConfigs['ADL-P'].vecMemBudgetCap = 500
MicroArchConfigs['ADL-P'].vecMemWeights = (100, 50, 65, 40)
MicroArchConfigs['ADL-P'].memBudgetWeights = (100, 120)
# Two taken loop branches per cycle, on ports 6 and 0 (perf, Core i7-12650H P-core: a loop of 3 fused uops 0.56 cycles per iteration, model without
# this 1.00; one of 2 fused uops 0.50, model with this 0.67); the loop buffer holds 9 copies of a loop of up to 8 uops
MicroArchConfigs['ADL-P'].secondTakenBranchPort = '0'
MicroArchConfigs['ADL-P'].LSDUnrolling = {**MicroArchConfigs['ADL-P'].LSDUnrolling, **{n: 9 for n in range(1, 9)}}
# Stores of consecutive iterations through a folded index or pointer pair on ports 4 and 9 (perf, Core i7-12650H P-core: one load and store
# of 32 bytes per iteration with 'add rax, 32' 0.67 to 0.74 cycles, 1.00 without this; three stores of 8 bytes 1.63, 2.00 without, 1.50 with)
MicroArchConfigs['ADL-P'].storePairFoldedOffsets = True
# Loops that do not fit in the uop cache (perf, Core i7-12650H P-core). The decoders get 32-byte blocks, 8 instructions per cycle: bodies of NOPs of 2
# to 8 bytes that run from the decoders within 7 % (a width of 6: up to 83 % too slow); any instruction queue of 35 or more entries gives the same.
# Capacity: the rule of the Ice Lake work with 7 entries (of 6 uops) per set and 1 that stays, chosen on 64 random bodies of 1.5 to 20 KiB; on 64 new
# ones 56 within 5 % (36 without). Not modeled: bodies of about 20 instructions per 64 bytes partly use the decoders from 1.5 KiB on; bodies of 800 to
# 2,000 uops can run in either state, which differs between processes.
MicroArchConfigs['ADL-P'].preDecodeBlockSize = 32
MicroArchConfigs['ADL-P'].preDecodeWidth = 8
MicroArchConfigs['ADL-P'].IQWidth = 70
MicroArchConfigs['ADL-P'].DSBSets = 64
MicroArchConfigs['ADL-P'].DSBSetWays = 7
MicroArchConfigs['ADL-P'].DSBSetRetain = 1
# Port of a uop with several possible ports (perf, Core i7-12650H P-core and Xeon Gold 6314U, round 17: port counters after LFENCE and a chain that
# keeps all uops waiting; exact port counts of 956 of 956 and 914 of 936 loops, before 364 and 412): the rule of the last two slots of the issue group
# had to be replaced. A window of 1 or 3 slots, or uops with overlapping ports, fit at most 40 % of the loops. Eliminated instructions count on both
# CPUs in every loop where it matters (41 of 41, 34 of 34); for ICX see below.
MicroArchConfigs['ICX'].portRankWindow = 2
MicroArchConfigs['ADL-P'].portRankWindow = 2
MicroArchConfigs['ADL-P'].portRankEliminated = True
# Every issued uop that produces a vector value takes a vector register, whether the program sees the value or not (perf, round 17: two divider chains
# with K uops between them stop overlapping at K = 86 (ICX) and 142 (ADL-P) for AESENC from memory, 160 to 180 and 260 to 300 for the register form;
# 45 other forms: within 5 % 22 -> 106 of 197 loops on ADL-P, 5 -> 212 of 305 on ICX). The loads of split load-ops on both; the uops between the
# operations of an instruction on ICX (register forms, blind: 8 -> 75 of 117); on ADL-P they fit only with a larger register file.
MicroArchConfigs['ICX'].splitLoadAllocatesReg = True
MicroArchConfigs['ICX'].internalUopAllocatesReg = True
MicroArchConfigs['ADL-P'].splitLoadAllocatesReg = True
# Load buffer and store buffer (perf, round 17: two divider chains with loads or stores between them, 9 load forms and 10 store forms; the step is
# between 128 and 129 loads and 72 and 73 stores on ICX, 192 and 193, 112 and 113 on ADL-P in every form; Intel documents the same sizes). A store
# really holds its entry until it is written to the cache; not modeled.
MicroArchConfigs['ICX'].loadBufferSize = 128
MicroArchConfigs['ICX'].storeBufferSize = 72
MicroArchConfigs['ADL-P'].loadBufferSize = 192
MicroArchConfigs['ADL-P'].storeBufferSize = 112
# Write-back conflicts on ports 0 and 1 (perf, Xeon Gold 6314U, round 17: an older 1-cycle uop on port 0 or 1 waits for every younger 3-cycle uop of the
# port with a general-purpose register or flag result, one cycle each, up to the 48 tried; 311 random loops within 5 %: 139 -> 159, window of
# 5,000 cycles: 137 -> 176). Vector and mask results do not take part. No limit on the overtaking.
MicroArchConfigs['ICX'].wbConflictPorts = '01'
MicroArchConfigs['ICX'].wbGprOnly = True
MicroArchConfigs['ICX'].wbFlags = True
MicroArchConfigs['ICX'].wbFirstResult = True
# Delays between the vector units (perf, Xeon Gold 6314U, round 17: about 2,100 loops that differ in one instruction, then 350 random loops measured
# after the rule was fixed: within 5 % 136 -> 306). Rows: integer, logic and shuffle uops on port 5, tests, moves to general-purpose registers; the same
# on port 0 or 1 if they may use port 0; shuffles on port 1; FP add, multiply, FMA; other FP; integer multiplies; AES rounds. It replaces aesBypassDelay.
MicroArchConfigs['ICX'].vecBypassCosts = ((0, 0, 0, 1, 2, 3), (0, 0, 0, 2, 2, 3), (0, 0, 0, 1, 2, 0), (0, 0, 1, 1, 2, 1), (0, 0, 1, 1, 2, 2),
                                          (0, 0, 0, 1, 1, 0), (1, 1, 1, 3, 1, 4))
MicroArchConfigs['ICX'].aesBypassDelay = 0
# An assumption about programs, not about the CPU: these instructions widen or sum bytes with a register that was zeroed before the loop (all of the
# 243 such operands in the programs of the development loops but one)
MicroArchConfigs['ICX'].zeroLiveInOperands = ('PUNPCKLBW', 'PUNPCKHBW', 'PUNPCKLWD', 'PUNPCKHWD', 'PUNPCKLDQ', 'PUNPCKHDQ', 'PSADBW')
# Moves and immediates that the renamer does not handle, and one that it does (perf, Core i7-12650H P-core, round 17: all 16 sources of MOVZX; MOV r32 and
# MOVZX after ADD or LEA with an immediate; indexed CMP and TEST with a branch, 8 to 64 bits; the limits of the immediate are -1024 and 1023)
MicroArchConfigs['ADL-P'].movzxLow4NotEliminated = True
MicroArchConfigs['ADL-P'].foldedNarrowMoveExecutes = True
MicroArchConfigs['ADL-P'].fusedCompareNotUnlaminated = True
MicroArchConfigs['ADL-P'].renamerImmediateLimit = 1024
# Three loads per cycle need three banks, not two lines (perf, Core i7-12650H P-core, round 17: six loads at offset 0 of six lines 3.02 cycles, at offsets
# 0, 8, 16, ... 2.00, 0 and 4 alternating 2.00, 0 and 2 3.02; loops where the old and the new rule disagree within 5 %: 1 -> 44 of 57)
MicroArchConfigs['ADL-P'].loadBanks = 1
# Failed store forwarding (perf, round 17): 2, 4, 8 and 16 stores to one line and a wider load take 16, 17, 19 and 23 cycles on a Core i7-12650H P-core, 17,
# 18, 20 and 24 on a Xeon Gold 6314U: pairs of stores, on Golden Cove after the first one alone. Two loads that wait for the same stores overlap. Loads
# with a narrower store at their first byte ('mov [m], r14d; mov r9, [m]': 1.00 cycles, no blocked loads) do not wait on Golden Cove, on Ice Lake they do.
# Fresh probes within 5 %: ADL-P 32 -> 244 of 356, ICX 37 -> 219 of 340.
MicroArchConfigs['ADL-P'].storeForwardFailCommit = (7, 14, 7)
MicroArchConfigs['ADL-P'].firstStoreWrittenAlone = True
MicroArchConfigs['ADL-P'].storeForwardFailLoads = 2
MicroArchConfigs['ADL-P'].storeForwardPartialDelay = 14
MicroArchConfigs['ADL-P'].storeForwardFailDelay = 13
# DIV and IDIV have a divider behind port 1 (perf, Core i7-12650H P-core, round 17: with 3 to 11 POPCNT, IMUL, PDEP or BSR beside a divide, 32- and 64-bit
# divides keep port 1 busy for two cycles, 8- and 16-bit ones for one; FP divides in parallel are not slower. Within 5 %: 0 -> 52 of 73)
MicroArchConfigs['ADL-P'].intDividerPort = '1'
MicroArchConfigs['ADL-P'].intDividerPortCycles = 2
# At most two unlaminated uops are issued per cycle (perf, Core i7-12650H P-core, round 17; loops where the rule matters within 5 %: 5 -> 44 of 48)
MicroArchConfigs['ADL-P'].unlaminatedPerCycle = 2
# 128-bit operations, loads and stores together (perf, Core i7-12650H P-core, round 17: four loads, five stores or six operations cost about one cycle;
# a fit without a known mechanism; loops where the rule matters within 5 %: 304 -> 450 of 646)
MicroArchConfigs['ADL-P'].vecStoreBudget = (1030, 20000, 229, 175, 149, 171, 183, 1000000, 90, 167)
# One cycle between multipliers and 1-cycle units (perf, Core i7-12650H P-core, round 17: per round 'mul, shift, mul' +2 cycles, 'mul, paddd' +1.4;
# fresh chains within 5 %: 2 -> 89 of 89)
MicroArchConfigs['ADL-P'].clusterBypassDelay = 1
# Loops that append with a data-dependent step read what they wrote last (perf, Core i7-12650H P-core, round 17; mean error of 52 loops 76 -> 14 %)
MicroArchConfigs['ADL-P'].storeForwardAppend = True
# AESKEYGENASSIST: 13 cycles, and the front end waits (perf, Core i7-12650H P-core, round 17)
MicroArchConfigs['ADL-P'].dsbTakenBranchEndsCycle = True
# LSD.UOPS counts all uops of loops with PUSH, POP or a write of AH or DH
MicroArchConfigs['ADL-P'].lsdStackAndHigh8 = True
MicroArchConfigs['ADL-P'].microcodeExtraCycles = (('AESKEYGENASSIST', 8, 7), ('VAESKEYGENASSIST', 8, 7))
# SHA256RNDS2 and SHA1RNDS4 share one resource
MicroArchConfigs['ADL-P'].sharedThroughputKeys = (('SHA rounds', ('SHA256RNDS2 ', 'SHA1RNDS4 ')),)
# MOVSS and MOVSD between two registers read the old value of their destination
MicroArchConfigs['ADL-P'].movssMergeLatency = 1
# Uops between the operations of an instruction take a vector register, too; the places of the steps for forms with 1, 2 and 3 registers (286, 142 and 93
# fillers) give the size
MicroArchConfigs['ADL-P'].internalUopAllocatesReg = True
MicroArchConfigs['ADL-P'].vecRegFileSize = 292
# Port 1 writes the first of two results (MUL, MULX) at its own time
MicroArchConfigs['ADL-P'].wbFirstResult = True
# storeForwardFailCommit has taken the place of the interval between failing loads
MicroArchConfigs['ADL-P'].storeForwardFailInterval = 0
# Loads that a store of a vector register serves are forwarded, not renamed (perf, Core i7-12650H P-core, round 17)
MicroArchConfigs['ADL-P'].memRenamingNotFromVector = True
# These instructions get no loaded value at rename (perf, Core i7-12650H P-core, round 17: ADC, ADCX, ADOX, CMOVC, ANDN, BEXTR, BLSI, BLSR, BZHI, PDEP,
# PEXT, RORX, SARX, SHLX; the others are assumed)
MicroArchConfigs['ADL-P'].memRenamingExcluded = ('MOVSX', 'MOVSXD', 'ADC', 'ADCX', 'ADOX', 'SBB', 'CMOVB', 'CMOVBE', 'CMOVL', 'CMOVLE', 'CMOVNB', 'CMOVNBE',
   'CMOVNL', 'CMOVNLE', 'CMOVNO', 'CMOVNP', 'CMOVNS', 'CMOVNZ', 'CMOVO', 'CMOVP', 'CMOVS', 'CMOVZ', 'ANDN', 'BEXTR', 'BLSI', 'BLSMSK', 'BLSR', 'BZHI', 'MULX',
   'PDEP', 'PEXT', 'RORX', 'SARX', 'SHLX', 'SHRX')
# Memory renaming needs an address without an index register, also if load and store are written alike; a displacement alone is served, too (perf, Core
# i7-12650H P-core, round 17)
MicroArchConfigs['ADL-P'].memRenamingAddressForms = 'noIndex'
MicroArchConfigs['ADL-P'].memRenamingRulesForAll = True
# Store to load: 5 cycles into general-purpose registers and from these to a plain XMM load, 6 for everything else (perf, Core i7-12650H P-core, round 17)
MicroArchConfigs['ADL-P'].storeForwardEarly = True
# A narrow store does not hide the other bytes of a wider one before it at the same address (perf, Core i7-12650H P-core, round 17)
MicroArchConfigs['ADL-P'].storeForwardHiddenStores = True
# (perf, Core i7-12650H P-core, round 17; 2 bytes at offset 7 do forward)
MicroArchConfigs['ADL-P'].storeForwardWideCross = True
# Only some units take a register and the immediate that the renamer still has to add to it (perf, Core i7-12650H P-core, round 17: 'add r11, 8' or
# 'lea r11, [r11+8]' before the reader)
MicroArchConfigs['ADL-P'].foldedStoreDataDelay = 1
MicroArchConfigs['ADL-P'].foldedFlagDelay = 1
MicroArchConfigs['ADL-P'].foldedDelayInstrs = ('BSWAP', 'BT', 'BZHI', 'BEXTR', 'CQO', 'MOVBE', 'MOVD', 'MOVQ', 'PINSR', 'CVTSI2S')
MicroArchConfigs['ADL-P'].memRenamingFoldedOnlyMov = True
# (perf, Core i7-12650H P-core, round 17: 57 of 58 loops within 5 %, 21 before)
MicroArchConfigs['ADL-P'].idiomWritesFlags = True
MicroArchConfigs['ICX'].storeForwardFailCommit = (7, 16, 7)
MicroArchConfigs['ICX'].storeForwardFailDelay = 13

# Round 17, third part (perf, Xeon Gold 6314U). SHA256RNDS2 and SHA1RNDS4 share one unit: one of them every 3 cycles
MicroArchConfigs['ICX'].sharedThroughputKeys = (('SHA rounds', ('SHA256RNDS2 ', 'SHA1RNDS4 ')),)

# A fused uop leaves the reorder buffer (and the load and store buffer) 7 cycles after its result (probes of the three buffers). Its vector registers are
# free 7 cycles after that, of 192: a fit to step probes of the register file.
MicroArchConfigs['ICX'].retireDelay = 7
MicroArchConfigs['ICX'].vecRegFileSize = 192
MicroArchConfigs['ICX'].vecRegFreeDelay = 7

# Write-back conflicts: a uop is overtaken in at most 71 cycles (measured); port 5 takes part (the high half of a 64-bit multiply is written there). That
# the loop branch does not take part is a fit: it stands in for the choice of the branch's port.
MicroArchConfigs['ICX'].wbConflictPorts = '015'
MicroArchConfigs['ICX'].wbMaxOvertakes = 71
MicroArchConfigs['ICX'].wbNoLoopBranch = True

# Loads, stores and uops of the multiply-add unit: at most 4.5 per cycle in the long run. A fit; the mechanism is not known.
MicroArchConfigs['ICX'].fmaUnitBudget = (9, 300, 2)

# Loads and stores by their width (weights measured): about 5 accesses of up to 8 bytes per cycle, 4.4 of 16, 3.2 of 32, 1.1 of 64
MicroArchConfigs['ICX'].accessBudget = (1000, 5000)
MicroArchConfigs['ICX'].accessWeights = ((200, 200, 225, 313, 870), (336, 372, 444, 588, 876))

# DIV and IDIV have a divider behind port 1; a 64-bit divide keeps the port busy for one more cycle (measured)
MicroArchConfigs['ICX'].intDividerPort = '1'
MicroArchConfigs['ICX'].intDividerPortCyclesBySize = (0, 0, 1)

# ADC and SBB to memory read the carry late: chains through the carry flag take one cycle per instruction
MicroArchConfigs['ICX'].adcMemLateCarry = True

# The uop of a 64-bit MUL or MULX on port 5 writes the high half
MicroArchConfigs['ICX'].mulHighSecondUop = True

# Microcode: cycles in which the front end delivers nothing before some SHA and AES instructions (measured, cause not known), and one that depends on the
# pairs of cycles in which the uop cache is read (73 of 76 fresh probes within 5 %, 55 without this)
MicroArchConfigs['ICX'].microcodeExtraCycles = (('SHA256MSG1 (XMM, XMM', 2, 1), ('SHA256MSG1 (XMM, M128', 3, 2), ('SHA256MSG2 (XMM, M128', 2, 2),
                                                ('SHA1MSG2 (XMM, M128', 2, 1), ('AESKEYGENASSIST', 7, 6), ('VAESKEYGENASSIST', 7, 6))
MicroArchConfigs['ICX'].microcodeAfterOddCycles = True

# {'01': 1, '5': 1} becomes {'0': 1, '5': 1} in code with ZMM registers, not {'5': 1, '0': 1} (the uop on port 5 is the last one)
MicroArchConfigs['ICX'].zmmPortsKeepOrder = True

# Zero idioms write the flags without a uop ('xor eax, eax; adc rbx, rcx' does not continue a carry chain: 4.00 cycles, 8.00 without this)
MicroArchConfigs['ICX'].idiomWritesFlags = True

# Eliminated moves and zero idioms count for the port rank (port counters behind LFENCE: 232 of 251 groups in which it matters; NOPs do not count)
MicroArchConfigs['ICX'].portRankEliminated = True

# A narrow store does not hide an older wide one to the same address from loads of other bytes ('mov [rsi], rax; mov byte ptr [rsi], cl; mov eax, [rsi+4]':
# 5 cycles, 1 without this; 30 of 33 random loops that change within 5 %, 0 before)
MicroArchConfigs['ICX'].storeForwardHiddenStores = True
