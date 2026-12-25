import re
from functools import lru_cache
from typing import List

import xed
from microArchConfigs import MicroArchConfig
from x64_lib import *

@lru_cache(maxsize=None)
def memWidth(instrStr):
   # width (in bits) of the memory operand of an instruction, from its uops.info string (e.g., 'MOVZX (R32, M8)'); None if it has none
   if instrStr.startswith(('PUSH', 'POP')) and not instrStr.startswith('POPCNT'): return 64
   m = re.search(r'\bM(\d+)\b', instrStr)
   return int(m.group(1)) if m else None

def accessWidth(instr):
   # width (in bits) with which an instruction accesses memory: as memWidth, but CALL stores 64 bits, and a PUSH or POP that moves RSP by 2 accesses 16
   if instr.instrStr.startswith('CALL'): return 64
   width = memWidth(instr.instrStr)
   return 16 if (width and (instr.implicitRSPChange in (-2, 2))) else width

def fusibleMemForm(prevInstr, branch, uArchConfig):
   # MicroArchConfig.amdBranchFusionRules (other microarchitectures: the instruction data decides)
   if not uArchConfig.isAMD:
      return True
   mem = prevInstr.inputMemOperands or prevInstr.outputMemOperands
   rules = uArchConfig.isAMD and uArchConfig.amdBranchFusionRules
   if rules and prevInstr.instrStr.startswith(('INC ', 'DEC ')) and branch.instrStr.split(' ')[0] in ('JB', 'JNB', 'JBE', 'JNBE'):
      return False
   if not mem:
      return True
   if not rules:
      return False
   for m in mem:
      a = m.memAddr or {}
      if a.get('base') == 'RIP' or ((prevInstr.immediate is not None) and a.get('disp')):
         return False
   return (len(prevInstr.opcode) + len(branch.opcode)) // 2 <= 15


# uops.info strings of forms that merge into a vector destination under a mask (they read the destination, whatever its latency in the data); the
# mask blends (VBLENDMPS, VPBLENDMD etc.) take the masked elements from a source instead
MERGE_MASKED_RE = re.compile(r'(?!VP?BLENDM)\S+ \([XYZ]MM, K, ')


class Instr:
   nFusedBranchBytes = 0 # length of the branch that is macro-fused with this instruction
   opCacheFields = 0 # number of immediate and displacement fields (see MicroArchConfig.opCacheEntryFields)
   extraUops = None # 'mul', 'move': AMD instructions with uops that only occupy ports; see AMD_WIDENING_MUL_ALU_UOPS and AMD_V2G_ALU_UOPS in convertXML.py
   endAddress = 0 # address of the next instruction, relative to an arbitrary origin
   endOffset = 0 # the same, relative to the start of the block
   storeCommitCycles = 0 # first store of a loop: cycles per iteration that all its stores need (see MicroArchConfig.storeCommitRule)
   uopGrouping = None # set by the simulator (see computeUopGrouping in uiCA.py)
   isGPRToVec = False # AMD: set by the simulator (see MicroArchConfig.queueBinding)
   nInternalVecRegs = None # AMD: set by the simulator (see MicroArchConfig.vecRegMap)
   isRenamedZeroIdiom = False # AMD: see MicroArchConfig.gmZeroIdiomNoPort
   nExtraIssueSlots = 0 # see MicroArchConfig.twoSlotIndexedMem
   microcodeDispatch = None # (D, S), see MicroArchConfig.microcodeDispatch
   eliminatedPorts = None # zero idioms, additions computed by the renamer, and moves for which the instruction data has no ports: the ports that they
                          # would have (see MicroArchConfig.portRankEliminated)
   def __init__(self, asm, opcode, posNominalOpcode, instrStr, portData, uops, retireSlots, uopsMITE, uopsMS, divCycles, inputRegOperands, inputFlagOperands,
                inputMemOperands, outputRegOperands, outputFlagOperands, outputMemOperands, memAddrOperands, agenOperands, latencies, TP, immediate,
                lcpStall, implicitRSPChange, mayBeEliminated, complexDecoder, nAvailableSimpleDecoders, hasLockPrefix, isBranchInstr, isSerializingInstr,
                isLoadSerializing, isStoreSerializing, macroFusibleWith, macroFusedWithPrevInstr=False, macroFusedWithNextInstr=False):
      self.asm = asm
      self.opcode = opcode
      self.posNominalOpcode = posNominalOpcode
      self.instrStr = instrStr
      self.portData = portData
      self.uops = uops
      self.retireSlots = retireSlots
      self.uopsMITE = uopsMITE
      self.uopsMS = uopsMS
      self.divCycles = divCycles
      self.inputRegOperands = inputRegOperands
      self.inputFlagOperands = inputFlagOperands
      self.inputMemOperands = inputMemOperands
      self.outputRegOperands = outputRegOperands
      self.outputFlagOperands = outputFlagOperands
      self.outputMemOperands = outputMemOperands
      self.memAddrOperands = memAddrOperands
      self.agenOperands = agenOperands
      self.latencies = latencies # latencies[(inOp,outOp)] = l
      self.TP = TP
      self.immediate = immediate # signed immediate
      self.lcpStall = lcpStall
      self.implicitRSPChange = implicitRSPChange
      self.mayBeEliminated = mayBeEliminated # a move instruction that may be eliminated
      self.complexDecoder = complexDecoder # requires the complex decoder
      # no. of instr. that can be decoded with simple decoders in the same cycle; only applicable for instr. with complexDecoder == True
      self.nAvailableSimpleDecoders = nAvailableSimpleDecoders
      self.hasLockPrefix = hasLockPrefix
      self.isBranchInstr = isBranchInstr
      self.isSerializingInstr = isSerializingInstr
      self.isLoadSerializing = isLoadSerializing
      self.isStoreSerializing = isStoreSerializing
      self.macroFusibleWith = macroFusibleWith
      self.macroFusedWithPrevInstr = macroFusedWithPrevInstr
      self.macroFusedWithNextInstr = macroFusedWithNextInstr
      self.cannotBeInDSBDueToJCCErratum = False
      self.foldedInputReg = None # canonical register; see MicroArchConfig.renameImmediateFolding
      self.memRenaming = False # see MicroArchConfig.memoryRenaming
      self.TPKey = instrStr # instructions with the same key share the throughput limit TP
      self.splitLoadPattern = None # see splitLoadPatterns
      self.UopPropertiesList = [] # list with UopProperties for each (unfused domain) uop
      self.regMergeUopPropertiesList = []
      self.isNextToLastInstr = False
      self.isLastInstr = False

   def __repr__(self):
       return "Instr: " + str(self.__dict__)

   def canBeUsedByLSD(self, uArchConfig):
      if uArchConfig.lsdStackAndHigh8:
         return not self.uopsMS
      return not (self.uopsMS or self.implicitRSPChange or any((op.reg in High8Regs) for op in self.outputRegOperands))

   def isLastDecodedInstr(self):
      return (self.isNextToLastInstr and self.macroFusedWithNextInstr) or self.isLastInstr

# MicroArchConfig.divCarriedRemainder: whether RDX before instructions[i] is the remainder of a division by one of the forms
def isCarriedRemainder(instructions, i, forms):
   reg = 'RDX'
   for _ in range(len(GPRegs)): # each copy leads to another register
      for d in range(1, len(instructions) + 1):
         writer = instructions[i - d]
         if any(getCanonicalReg(op.reg) == reg for op in writer.outputRegOperands):
            break
      else:
         return False
      if writer.instrStr.startswith(forms):
         return reg == 'RDX'
      if not re.match(r'MOV_8[9B] \((R64, R64|R32, R32)\)', writer.instrStr):
         return False
      i = (i - d) % len(instructions)
      reg = getCanonicalReg(writer.inputRegOperands[0].reg)
   return False

# MicroArchConfig.twoSlotIndexedMem: instructions of one macro-op with a memory operand and without a vector register that take two issue slots:
# read-modify-writes and CMOV from memory with any address; others if the address has a base and an index, except MOVZX and 32- and 64-bit MOV from
# memory, NOP and prefetches
def hasTwoIssueSlots(instr):
   mem = instr.inputMemOperands + instr.outputMemOperands
   if (not mem) or (instr.retireSlots > 1) or any('MM' in op.reg for op in instr.inputRegOperands + instr.outputRegOperands):
      return False
   mnemonic = instr.instrStr.split(' ')[0]
   if (instr.inputMemOperands and instr.outputMemOperands) or mnemonic.startswith('CMOV'):
      return True
   if not any(m.memAddr.get('base') and m.memAddr.get('index') for m in mem):
      return False
   if mnemonic.startswith(('NOP', 'PREFETCH')) or (mnemonic == 'MOVZX'):
      return False
   return not (instr.inputMemOperands and (mnemonic == 'MOV') and (memWidth(instr.instrStr) in (32, 64)))

class UnknownInstr(Instr):
   def __init__(self, asm, opcode, posNominalOpcode):
      Instr.__init__(self, asm, opcode, posNominalOpcode, instrStr='', portData={}, uops=0, retireSlots=1, uopsMITE=1, uopsMS=0, divCycles=0,
                     inputRegOperands=[], inputFlagOperands=[], inputMemOperands=[], outputRegOperands=[], outputFlagOperands = [], outputMemOperands=[],
                     memAddrOperands=[], agenOperands=[], latencies={}, TP=None, immediate=0, lcpStall=False, implicitRSPChange=0, mayBeEliminated=False,
                     complexDecoder=False, nAvailableSimpleDecoders=None, hasLockPrefix=False, isBranchInstr=False, isSerializingInstr=False,
                     isLoadSerializing=False, isStoreSerializing=False, macroFusibleWith=set())


class RegOperand:
   def __init__(self, reg, isImplicitStackOperand=False):
      self.reg = reg
      self.isImplicitStackOperand = isImplicitStackOperand

class FlagOperand:
   def __init__(self, flags):
      self.flags = flags

class MemOperand:
   def __init__(self, memAddr):
      self.memAddr = memAddr

# used for non-architectural operands between the uops of an instructions
class PseudoOperand:
   def __init__(self):
      pass


def affineDelta(instr, reg):
   # the constant that the instruction adds to the 32- or 64-bit register reg (canonical name), or None if it changes it otherwise
   mnemonic = instr.instrStr.split(' ')[0]
   if not any(getCanonicalReg(op.reg) == reg and getRegSize(op.reg) in (32, 64) for op in instr.outputRegOperands):
      return None
   if mnemonic in ('ADD', 'SUB') and (instr.immediate is not None) and instr.inputRegOperands \
         and getCanonicalReg(instr.inputRegOperands[0].reg) == reg and not instr.inputMemOperands:
      return instr.immediate if mnemonic == 'ADD' else -instr.immediate
   if mnemonic in ('INC', 'DEC') and not instr.inputMemOperands and not instr.outputMemOperands:
      return 1 if mnemonic == 'INC' else -1
   return None

def registerVersions(instructions):
   # The values of the general-purpose registers in one iteration, relative to their values at its start, as (version, offset): adding an
   # immediate (ADD, SUB, INC, DEC; RSP: also PUSH, POP, CALL, RET) changes the offset, any other write gives a new version (an unknown value). Returns the state before each
   # instruction (dicts: canonical register -> (version, offset); missing: (0, 0)) and the state at the end of the iteration.
   state = {}
   before = []
   nVersions = 0
   for instr in instructions:
      before.append(dict(state))
      for op in instr.outputRegOperands:
         reg = getCanonicalReg(op.reg)
         if reg not in GPRegs:
            continue
         v, o = state.get(reg, (0, 0))
         d = affineDelta(instr, reg)
         if d is not None:
            state[reg] = (v, o + d)
         else:
            nVersions += 1
            state[reg] = (nVersions, 0)
      if instr.implicitRSPChange:
         v, o = state.get('RSP', (0, 0))
         state['RSP'] = (v, o + instr.implicitRSPChange)
   return before, state

def addressLineKey(memAddr, regState):
   # (registers with their versions, scale, cache line of the offset) of an address, given the register state before the instruction
   base, index, scale = memAddr.get('base'), memAddr.get('index'), memAddr.get('scale')
   vb, ob = regState.get(getCanonicalReg(base), (0, 0)) if base else (None, 0)
   vi, oi = regState.get(getCanonicalReg(index), (0, 0)) if index else (None, 0)
   return (base and getCanonicalReg(base), vb, index and getCanonicalReg(index), vi, scale, (ob + (scale or 0) * oi + (memAddr.get('disp') or 0)) // 64)

def bankLimitedLoads(instructions, uArchConfig):
   # MicroArchConfig.loadBanks: the instructions with a load whose bank is read by more than two thirds of the loads of the loop. A load has a fixed bank
   # if its address registers are only changed by adding immediates (also LEA with the register as base) and its address moves by a multiple of 64 per
   # iteration. The vector index of a gather, which is one load, counts as 0. The store of a PUSH, CALL or POP has the address after the change of RSP.
   # Prefetches count as loads, but read no bank, and so do loads that memory renaming serves: without an index register, and with a store of a
   # general-purpose register to the same registers and offset that is at least as wide, earlier in the iteration or, if the address does not change,
   # anywhere in the loop.
   def delta(instr, reg):
      if instr.instrStr.startswith('LEA') and instr.agenOperands:
         a = instr.agenOperands[0].memAddr
         if a.get('base') and (getCanonicalReg(a['base']) == reg) and (not a.get('index')) and (getRegSize(instr.outputRegOperands[0].reg) in (32, 64)):
            return a.get('disp') or 0
         return None
      return affineDelta(instr, reg)
   offsets = {} # register -> sum of the immediates added so far in the iteration, None if it is changed otherwise
   before = []
   for instr in instructions:
      before.append(dict(offsets))
      for op in instr.outputRegOperands:
         reg = getCanonicalReg(op.reg)
         if reg in GPRegs:
            d, o = delta(instr, reg), offsets.get(reg, 0)
            offsets[reg] = o + d if (d is not None and o is not None) else None
      if instr.implicitRSPChange and (offsets.get('RSP', 0) is not None):
         offsets['RSP'] = offsets.get('RSP', 0) + instr.implicitRSPChange

   def position(n, memAddr, isStore=False):
      # (offset, change per iteration), None if unknown
      offset, step = memAddr.get('disp') or 0, 0
      if isStore and (memAddr.get('base') == 'RSP'):
         offset += instructions[n].implicitRSPChange
      if memAddr.get('base') == 'RIP':
         return offset + instructions[n].endAddress, 0
      for r, scale in ((memAddr.get('base'), 1), (memAddr.get('index'), memAddr.get('scale') or 1)):
         if r and ('MM' not in r):
            if (getCanonicalReg(r) not in GPRegs) or (offsets.get(getCanonicalReg(r), 0) is None):
               return None
            offset += scale * (before[n].get(getCanonicalReg(r)) or 0)
            step += scale * offsets.get(getCanonicalReg(r), 0)
      return offset, step

   stores = [(n, instr, memOp.memAddr, position(n, memOp.memAddr, True)) for n, instr in enumerate(instructions) for memOp in instr.outputMemOperands]
   def isRenamed(n, instr, memAddr, pos):
      if memAddr.get('index') or (not instr.memRenaming):
         return False
      return any((storePos is not None) and (not storeAddr.get('index')) and (storeAddr.get('base') == memAddr.get('base')) and (storePos[0] == pos[0])
                 and ((ns < n) or (pos[1] == 0)) and ((accessWidth(instr) or 32) <= (accessWidth(store) or 0))
                 and (not any(('MM' in op.reg) for op in store.inputRegOperands)) and (not store.instrStr.startswith('CALL'))
                 and not (store.instrStr.startswith('MOV') and (store.immediate is not None))
                 for ns, store, storeAddr, storePos in stores)

   nLoads = 0
   banks = {} # bank -> loads that always read it
   for n, instr in enumerate(instructions):
      if instr.instrStr.startswith('NOP'):
         continue
      for memOp in instr.inputMemOperands:
         nLoads += 1
         pos = position(n, memOp.memAddr)
         if (pos is None) or (pos[1] % 64) or instr.instrStr.startswith('PREFETCH') or isRenamed(n, instr, memOp.memAddr, pos):
            continue
         size = (accessWidth(instr) or 32) // 8
         regs = (memOp.memAddr.get('base'), memOp.memAddr.get('index')) if (uArchConfig.loadBanks == 2) else None
         for bank in set(b % 16 for b in range(pos[0] // 4, (pos[0] + size - 1) // 4 + 1)):
            banks.setdefault((regs, bank), []).append(instr)
   limited = []
   for loads in banks.values():
      if 3 * len(loads) > 2 * nLoads:
         limited.extend(instr for instr in loads if instr not in limited)
   return limited

def splitLoadPatterns(instructions, regBefore, regEnd):
   # Sets instr.splitLoadPattern (a tuple of bools, one per iteration of a period) for the loads that cross a 64-byte line in some iterations.
   # Loads are grouped by their address registers; a group's registers must be changed only by adding immediates (registerVersions), which
   # gives the offset of each load from the group's (unknown) start address and the stride per iteration. The start address is assumed to
   # have the alignment (mod 64) with the fewest crossing loads, so only crossings that this alignment cannot avoid are modeled (e.g., 32-byte
   # loads at 4-byte offsets from a pointer that advances by 32: half of them cross a line).
   from math import gcd
   groups = {}
   for i, instr in enumerate(instructions):
      for memOp in instr.inputMemOperands:
         m = memOp.memAddr
         size = (memWidth(instr.instrStr) or 0) // 8
         if size < 2 or (instr.instrStr.startswith(('PUSH', 'POP', 'LEA', 'PREFETCH', 'NOP')) and not instr.instrStr.startswith('POPCNT')):
            continue
         regs = []
         if m.get('base'): regs.append((getCanonicalReg(m['base']), 1))
         if m.get('index'): regs.append((getCanonicalReg(m['index']), m.get('scale') or 1))
         if any(r not in GPRegs for r, _ in regs) or any(regBefore[i].get(r, (0, 0))[0] != 0 or regEnd.get(r, (0, 0))[0] != 0 for r, _ in regs):
            continue
         offset = (m.get('disp') or 0) + sum(c * regBefore[i].get(r, (0, 0))[1] for r, c in regs)
         stride = sum(c * regEnd.get(r, (0, 0))[1] for r, c in regs)
         groups.setdefault(tuple(sorted(regs)), []).append((instr, offset, size, stride))
   for loads in groups.values():
      stride = loads[0][3] % 64
      period = 64 // gcd(stride, 64)
      def crossings(r):
         return [tuple((r + off + stride * k) % 64 + size > 64 for k in range(period)) for _, off, size, _ in loads]
      best = min(range(64), key=lambda r: sum(sum(p) for p in crossings(r)))
      for (instr, _, _, _), pattern in zip(loads, crossings(best)):
         if any(pattern):
            old = instr.splitLoadPattern
            instr.splitLoadPattern = pattern if old is None else tuple(a or b for a, b in zip(old, pattern))

def getInstructions(disas, uArchConfig: MicroArchConfig, archData, alignmentOffset, noMicroFusion=False, noMacroFusion=False):
   instructions: List[Instr] = []
   zmmRegistersInUse = any(('ZMM' in reg) for instrD in disas for reg in instrD['regOperands'].values())
   nextAddr = alignmentOffset
   for instrD in disas:
      addr = nextAddr
      nextAddr = nextAddr + (len(instrD['opcode']) // 2)
      usedRegs = [getCanonicalReg(r) for _, r in instrD['regOperands'].items() if r in GPRegs or 'MM' in r]
      sameReg = (len(usedRegs) > 1 and len(set(usedRegs)) == 1)
      usesIndexedAddr = any((memOp.get('index') is not None) for memOp in instrD['memOperands'].values())
      posNominalOpcode = instrD['pos_nominal_opcode']
      immediateWidth = instrD.get('IMM_WIDTH', 0)
      lcpStall = int(instrD['prefix66']) and (immediateWidth == 16)
      immediate = instrD['IMM0'] if ('IMM0' in instrD) else None
      implicitRSPChange = 0
      if any(('STACKPOP' in r) for r in instrD['regOperands'].values()):
         implicitRSPChange = pow(2, int(instrD['eosz']))
      if any(('STACKPUSH' in r) for r in instrD['regOperands'].values()):
         implicitRSPChange = -pow(2, int(instrD['eosz']))
      isBranchInstr = any(True for n, r in instrD['regOperands'].items() if ('IP' in r) and ('W' in instrD['rw'][n]))
      isSerializingInstr = (instrD['iform'] in ['LFENCE', 'CPUID', 'IRET', 'IRETD', 'RSM', 'INVD', 'INVEPT_GPR64_MEMdq', 'INVLPG_MEMb', 'INVVPID_GPR64_MEMdq',
                                             'LGDT_MEMs64', 'LIDT_MEMs64', 'LLDT_MEMw', 'LLDT_GPR16', 'LTR_MEMw', 'LTR_GPR16', 'MOV_CR_CR_GPR64',
                                             'MOV_DR_DR_GPR64', 'WBINVD', 'WRMSR'])
      isLoadSerializing = (instrD['iform'] in ['MFENCE', 'LFENCE'])
      isStoreSerializing = (instrD['iform'] in ['MFENCE', 'SFENCE'])

      instruction = None
      for instrData in archData.instrData.get(instrD['iform'], []):
         if xed.matchXMLAttributes(instrD, archData.attrData[instrData['attr']]):
            perfData = archData.perfData[instrData['perfData']]
            uops = perfData.get('uops', 0)
            retireSlots = perfData.get('retSlots', 1)
            uopsMITE = perfData.get('uopsMITE', 1)
            uopsMS = perfData.get('uopsMS', 0)
            latData = perfData.get('lat', dict())
            portData = perfData.get('ports', {})
            divCycles = perfData.get('divC', 0)
            complexDecoder = perfData.get('complDec', False)
            nAvailableSimpleDecoders = perfData.get('sDec', uArchConfig.nDecoders)
            hasLockPrefix = ('locked' in instrData)
            TP = perfData.get('TP')
            if uArchConfig.experimental and perfData.get('TP_MS'):
               TP = max(TP or 0, perfData['TP_MS'])
            if instrData['string'] in dict(uArchConfig.regLatencyOverrides):
               # MicroArchConfig.regLatencyOverrides: every register-to-register latency of the form
               v = dict(uArchConfig.regLatencyOverrides)[instrData['string']]
               latData = {k: (v if len(k) == 2 else l) for k, l in latData.items()}
            if instrData['string'] in dict(uArchConfig.gprVecLatencyOverrides):
               # MicroArchConfig.gprVecLatencyOverrides: latencies between a GPR and a vector register operand (operand i = 'REGi')
               v = dict(uArchConfig.gprVecLatencyOverrides)[instrData['string']]
               ops = [o.strip() for o in instrData['string'][instrData['string'].index('(') + 1:-1].split(',')]
               gpr = lambda k: ops[int(k[3:])].startswith('R')
               latData = {k: (v if (len(k) == 2 and k[0].startswith('REG') and k[1].startswith('REG') and gpr(k[0]) != gpr(k[1])) else l)
                          for k, l in latData.items()}
            if sameReg and (not uArchConfig.isAMD) and (instrData['string'].split(' ')[0] in uArchConfig.gmZeroIdiomNoPort):
               uops = 0; portData = {} # MicroArchConfig.gmZeroIdiomNoPort
            if sameReg:
               uops = perfData.get('uops_SR', uops)
               retireSlots = perfData.get('retSlots_SR', retireSlots)
               uopsMITE = perfData.get('uopsMITE_SR', uopsMITE)
               uopsMS = perfData.get('uopsMS_SR', uopsMS)
               latData = perfData.get('lat_SR', latData)
               portData = perfData.get('ports_SR', portData)
               divCycles = perfData.get('divC_SR',divCycles)
               complexDecoder = perfData.get('complDec_SR', complexDecoder)
               nAvailableSimpleDecoders = perfData.get('sDec_SR', nAvailableSimpleDecoders)
               TP = perfData.get('TP_SR', TP)
            if usesIndexedAddr:
               uops = perfData.get('uops_I', uops)
               retireSlots = perfData.get('retSlots_I', retireSlots)
               uopsMITE = perfData.get('uopsMITE_I', uopsMITE)
               uopsMS = perfData.get('uopsMS_I', uopsMS)
               portData = perfData.get('ports_I', portData)
               divCycles = perfData.get('divC_I',divCycles)
               complexDecoder = perfData.get('complDec_I', complexDecoder)
               nAvailableSimpleDecoders = perfData.get('sDec_I', nAvailableSimpleDecoders)
               TP = perfData.get('TP_I', TP)
            # MicroArchConfig.gmZeroIdiomNoPort on AMD: all vector sources are the same register, the destination may be another one
            vecSources = [r for n, r in instrD['regOperands'].items() if ('MM' in r) and ('R' in instrD['rw'][n])]
            isRenamedZeroIdiom = bool(uArchConfig.isAMD and (instrData['string'].split(' ')[0] in uArchConfig.gmZeroIdiomNoPort)
                                      and (not instrD['memOperands']) and (len(vecSources) > 1) and (len(set(vecSources)) == 1))
            if isRenamedZeroIdiom:
               uops = 0; portData = {}

            mnem = instrData['string'].split(' ')[0].split('_')[0]
            movssDest = None
            # MicroArchConfig.movssMergeLatency: legacy MOVSS/MOVSD between two vector registers read their destination
            if (uArchConfig.movssMergeLatency and (not sameReg) and (mnem in ('MOVSS', 'MOVSD')) and instrData['string'].endswith('(XMM, XMM)')
                  and not instrD['memOperands']):
               dest = [n for n, r in instrD['regOperands'].items() if ('W' in instrD['rw'][n]) and ('XMM' in r)]
               if len(dest) == 1:
                  movssDest = dest[0]
                  latData = dict(latData)
                  latData[(movssDest, movssDest)] = uArchConfig.movssMergeLatency
            instrInputRegOperands = [(n,r) for n, r in instrD['regOperands'].items() if (not 'IP' in r)
                                        and (not 'STACK' in r)
                                        and (not 'RFLAGS' in r)
                                        and ((r != 'K0') or ('k0' in instrD['asm'])) # otherwise, K0 indicates unmasked operations
                                        and (('R' in instrD['rw'][n]) or any(n==k[0] for k in latData.keys()))]
            if movssDest is not None:
               # the merged destination goes last: code that takes a move's input from inputRegOperands[0] keeps the source
               instrInputRegOperands = [x for x in instrInputRegOperands if x[0] != movssDest] + [x for x in instrInputRegOperands if x[0] == movssDest]
            instrInputMemOperands = [(n,m) for n, m in instrD['memOperands'].items() if ('R' in instrD['rw'][n]) or ('CW' in instrD['rw'][n])]

            instrOutputRegOperands = [(n, r) for n, r in instrD['regOperands'].items() if (not 'IP' in r) and (not 'STACK' in r) and (not 'RFLAGS' in r)
                                                                                          and ('W' in instrD['rw'][n])]
            instrOutputMemOperands = [(n, m) for n, m in instrD['memOperands'].items() if 'W' in instrD['rw'][n]]

            instrFlagOperands = [n for n, r in instrD['regOperands'].items() if r == 'RFLAGS']
            instrFlagOperand = instrFlagOperands[0] if instrFlagOperands else None

            movzxSpecialCase = ((not uArchConfig.movzxHigh8AliasCanBeEliminated) and (instrData['string'] in ['MOVZX (R64, R8l)', 'MOVZX (R32, R8l)'])
                                   and (instrInputRegOperands[0][1] in ['SPL', 'BPL', 'SIL', 'DIL', 'R12B', 'R13B', 'R14B', 'R15B']))
            mayBeEliminated = (('MOV' in instrData['string']) and (not movzxSpecialCase) and (not uops) and (len(instrInputRegOperands) == 1)
                                                                                                        and (len(instrOutputRegOperands) == 1))
            if mayBeEliminated or movzxSpecialCase:
               uops = perfData.get('uops_SR', uops)
               portData = perfData.get('ports_SR', portData)
               latData = perfData.get('lat_SR', latData)

            isRegMove = (('MOV' in instrData['string']) and (len(instrInputRegOperands) == 1) and (len(instrOutputRegOperands) == 1)
                         and (not instrD['memOperands']))
            if uArchConfig.experimental and isRegMove and (not sameReg) and uops and (latData.get((instrInputRegOperands[0][0], instrOutputRegOperands[0][0]), 1) == 0):
               # e.g., movzx on Golden Cove: uops.info measured a latency of 0, i.e., the instruction is eliminated at rename (perf, Core i7-12650H:
               # 'movzx r9d, bl; movzx ebx, r9b; or rbx, r8' runs at 1 cycle per iteration)
               mayBeEliminated = not (uArchConfig.movzxLow4NotEliminated and (instrData['string'] in ['MOVZX (R64, R8l)', 'MOVZX (R32, R8l)'])
                                         and (instrInputRegOperands[0][1] in ['SPL', 'BPL', 'SIL', 'DIL', 'R12B', 'R13B', 'R14B', 'R15B']))
               if (not mayBeEliminated) or uArchConfig.foldedNarrowMoveExecutes:
                  # the latency if it is executed
                  latData = dict(latData)
                  latData[(instrInputRegOperands[0][0], instrOutputRegOperands[0][0])] = 1
            movePortsNotInTable = mayBeEliminated and (not portData)
            if uArchConfig.foldedNarrowMoveExecutes and movePortsNotInTable and (getRegSize(instrOutputRegOperands[0][1]) == 32):
               from instrData.uArchInfo import ALUPorts
               portData = {''.join(ALUPorts[uArchConfig.name]): 1}
            if (uArchConfig.renamerImmediateLimit and instrD['iform'].startswith('MOV_GPRv_IMMz') and (immediate is not None)
                  and (getRegSize(instrOutputRegOperands[0][1]) == 64) and (-uArchConfig.renamerImmediateLimit <= immediate < uArchConfig.renamerImmediateLimit)):
               uops = 0
               portData = {}
            if (uArchConfig.renamerImmediateLimit and (instrD['iform'] in ('ADD_GPRv_IMMz', 'ADD_OrAX_IMMz', 'SUB_GPRv_IMMz', 'SUB_OrAX_IMMz'))
                  and (getRegSize(instrOutputRegOperands[0][1]) == 64) and (-uArchConfig.renamerImmediateLimit <= immediate < uArchConfig.renamerImmediateLimit)):
               # as with an 8-bit immediate
               uops = 0
               portData = {}
               latData = {k: (0 if (k == (instrInputRegOperands[0][0], instrOutputRegOperands[0][0])) else l) for k, l in latData.items()}
            if (uArchConfig.renamerImmediateLimit and (instrData['string'] == 'LEA_B_D32 (R64)')
                  and not any(-uArchConfig.renamerImmediateLimit <= (m.get('disp') or 0) < uArchConfig.renamerImmediateLimit for m in instrD['memOperands'].values())):
               from instrData.uArchInfo import ALUPorts
               uops = 1
               portData = {''.join(ALUPorts[uArchConfig.name]): 1}
               latData = {k: 1 for k in latData}
            if (uArchConfig.experimental and isRegMove and sameReg and uArchConfig.sameRegMoveEliminated
                  and instrD['iform'].split('_')[0] == 'MOV'):
               # e.g., 'mov eax, eax' on Zen 3
               mayBeEliminated = True
               uops = 0
               portData = {}
               latData = {}
            elif uArchConfig.experimental and isRegMove and sameReg:
               # A move whose source and destination are the same register (e.g., 'mov eax, eax', 'movzx ebx, bl') is not eliminated; for the
               # experimental configurations, the instruction data does not always contain its same-register variant.
               from instrData.uArchInfo import ALUPorts
               mayBeEliminated = False
               uops = max(uops, 1)
               if not portData:
                  portData = {''.join(ALUPorts[uArchConfig.name]): 1}
               latData = dict(latData)
               latData[(instrInputRegOperands[0][0], instrOutputRegOperands[0][0])] = max(1, latData.get((instrInputRegOperands[0][0], instrOutputRegOperands[0][0]), 1))

            inputRegOperands = []
            inputFlagOperands = []
            inputMemOperands = []
            outputRegOperands = []
            outputFlagOperands = []
            outputMemOperands = []
            memAddrOperands = []
            agenOperands = []

            outputOperandsDict = dict()
            for n, r in instrOutputRegOperands:
               regOp = RegOperand(r)
               outputRegOperands.append(regOp)
               outputOperandsDict[n] = [regOp]
            if instrFlagOperand is not None:
               flagsW = instrData.get('flagsW', '')
               if 'C' in flagsW:
                  flagOp = FlagOperand('C')
                  outputFlagOperands.append(flagOp)
               if any((flag in flagsW) for flag in 'SPAZO'):
                  flagOp = FlagOperand('SPAZO')
                  outputFlagOperands.append(flagOp)
               if outputFlagOperands:
                  outputOperandsDict[instrFlagOperand] = outputFlagOperands
            for n, m in instrOutputMemOperands:
               memOp = MemOperand(m)
               outputMemOperands.append(memOp)
               outputOperandsDict[n] = [memOp]

            latencies = dict()
            for inpN, inpR in instrInputRegOperands:
               # e.g., zero idioms; for the experimental configurations, only for instructions whose operands are the same register (with
               # different registers, a latency of 0 means that the output is available as soon as the input is, e.g., an eliminated movzx)
               if ((not mayBeEliminated) and (sameReg or not uArchConfig.experimental)
                     and all(latData.get((inpN, o), 1) == 0 for o in outputOperandsDict.keys())):
                  continue
               if (uArchConfig.zeroLatencyDestNotRead and ('R' not in instrD['rw'][inpN]) and outputOperandsDict
                     and (not MERGE_MASKED_RE.match(instrData['string']))
                     and all(latData.get((inpN, o), 1) == 0 for o in outputOperandsDict.keys())):
                  continue
               regOp = RegOperand(inpR)
               inputRegOperands.append(regOp)
               for outN, outOps in outputOperandsDict.items():
                  for outOp in outOps:
                     latencies[(regOp, outOp)] = latData.get((inpN, outN), 1)

            # MicroArchConfig.gmDestFalseDep: the register destination is also read (the old value), with the instruction's latency
            if instrOutputRegOperands and ((instrData['string'].split(' ')[0] in uArchConfig.gmDestFalseDep)
                                            or (instrData['string'] in uArchConfig.gmDestFalseDep)):
               destOp = outputOperandsDict[instrOutputRegOperands[0][0]][0]
               if not any(getCanonicalReg(op.reg) == getCanonicalReg(destOp.reg) for op in inputRegOperands):
                  depLat = max([l for (i, o), l in latencies.items() if o is destOp] or [1])
                  regOp = RegOperand(destOp.reg)
                  inputRegOperands.append(regOp)
                  latencies[(regOp, destOp)] = depLat

            # experimental configurations: if uops.info measured a latency of 0 from the flags to all register outputs (shifts and rotates by CL:
            # the flags are only read for the case CL = 0, in which the register does not change either), the flags are not an input
            # (perf, Ryzen 7 7735U: 'shl rdx, cl; or rbx, rdx' runs at 1 cycle per iteration, while a flags dependency would give 2 cycles)
            if (instrFlagOperand is not None) and uArchConfig.experimental and instrOutputRegOperands and all(
                  latData.get((instrFlagOperand, outN), 1) == 0 for outN, _ in instrOutputRegOperands):
               instrFlagOperand = None
            if instrFlagOperand is not None:
               flagsR = instrData.get('flagsR', '')
               if 'C' in flagsR:
                  flagOp = FlagOperand('C')
                  inputFlagOperands.append(flagOp)
               if any((flag in flagsR) for flag in 'SPAZO'):
                  flagOp = FlagOperand('SPAZO')
                  inputFlagOperands.append(flagOp)
               for flagOp in inputFlagOperands:
                  for outN, outOps in outputOperandsDict.items():
                     for outOp in outOps:
                        latencies[(flagOp, outOp)] = latData.get((instrFlagOperand, outN), 1)
            # MicroArchConfig.gmFlagMerge: the flags are renamed as one unit, so a partial writer waits for the old flags (1 cycle) and
            # passes them on; the register and memory outputs do not wait for them
            if (instrFlagOperand is not None) and (instrData['string'].split(' ')[0] in uArchConfig.gmFlagMerge):
               flagsW = instrData.get('flagsW', '')
               regFlagLat = max([latData.get((n, instrFlagOperand), 1) for n, _ in instrInputRegOperands] or [1])
               missing = ([] if 'C' in flagsW else ['C']) + ([] if all(f in flagsW for f in 'SPZO') else ['SPAZO'])
               if missing:
                  outFlags = outputOperandsDict.setdefault(instrFlagOperand, outputFlagOperands)
                  if outFlags is not outputFlagOperands:
                     outputFlagOperands.extend(op for op in outFlags if op not in outputFlagOperands)
                  newIns = []
                  for g in missing:
                     if not any(op.flags == g for op in inputFlagOperands):
                        op = FlagOperand(g); inputFlagOperands.append(op); newIns.append(op)
                     if not any(op.flags == g for op in outputFlagOperands):
                        op = FlagOperand(g); outputFlagOperands.append(op)
                        if outputOperandsDict[instrFlagOperand] is not outputFlagOperands:
                           outputOperandsDict[instrFlagOperand].append(op)
                        for inOp in inputRegOperands:
                           latencies[(inOp, op)] = regFlagLat
                  for inOp in inputFlagOperands:
                     for outOps in outputOperandsDict.values():
                        for outOp in outOps:
                           if isinstance(outOp, FlagOperand):
                              latencies[(inOp, outOp)] = 1
                           elif inOp in newIns:
                              latencies[(inOp, outOp)] = 0

            for inpN, inpM in instrInputMemOperands:
               memOp = MemOperand(inpM)
               if 'AGEN' in inpN:
                  agenOperands.append(memOp)
               else:
                  inputMemOperands.append(memOp)
                  for outN, outOps in outputOperandsDict.items():
                     for outOp in outOps:
                        latencies[(memOp, outOp)] = latData.get((inpN, outN, 'mem'), 1)

            allMemOperands = instrD['memOperands'].items()
            for inpN, inpM in allMemOperands:
               for reg, addrType in [(inpM.get('base'), 'addr'), (inpM.get('index'), 'addrI')]:
                  if (reg is None): continue
                  regOp = RegOperand(reg)
                  if (reg == 'RSP') and implicitRSPChange and (len(allMemOperands) == 1 or inpN == 'MEM1'):
                     regOp.isImplicitStackOperand = True
                  if 'AGEN' in inpN:
                     inputRegOperands.append(regOp)
                  else:
                     memAddrOperands.append(regOp)
                  for outN, outOps in outputOperandsDict.items():
                     for outOp in outOps:
                        latencies[(regOp, outOp)] = latData.get((inpN, outN, addrType), 1)

            if (not complexDecoder) and (uopsMS or (uopsMITE + uopsMS > 1)):
               complexDecoder = True

            if instrData['string'] in ['POP (R16)', 'POP (R64)'] and instrD['opcode'].endswith('5C'):
               complexDecoder |= uArchConfig.pop5CRequiresComplexDecoder
               if uArchConfig.pop5CEndsDecodeGroup:
                  nAvailableSimpleDecoders = 0

            if zmmRegistersInUse and any(('MM' in reg) for reg in instrD['regOperands'].values()):
               # if an instruction uses zmm registers, port 1 is not available for other vector instructions
               allPortData = portData
               portData = {} if uArchConfig.zmmPortsKeepOrder else dict(portData) # a copy: the table's own entry must not change for later simulations in this process
               for p, u in (allPortData.items() if uArchConfig.zmmPortsKeepOrder else ()):
                  newP = p.replace('1', '') or p # MicroArchConfig.zmmPortsKeepOrder
                  portData[newP] = portData.get(newP, 0) + u
               for p, u in list(portData.items()):
                  if ('1' in p) and (p != '1'):
                     del portData[p]
                     newP = p.replace('1', '')
                     portData[newP] = portData.get(newP, 0) + u

            if noMicroFusion:
               retireSlots = max(uops, uopsMITE + uopsMS)
               uopsMITE = retireSlots - uopsMS
               if uopsMITE > 4:
                  uopsMS += uopsMITE - 4
                  uopsMITE = 4
               if uopsMITE > 1:
                  complexDecoder = True
                  nAvailableSimpleDecoders = min([5-uopsMITE, nAvailableSimpleDecoders, 0 if uopsMS else 3])

            macroFusibleWith = instrData.get('macroFusible', set())
            if noMacroFusion:
               macroFusibleWith = set()

            instruction = Instr(instrD['asm'], instrD['opcode'], posNominalOpcode, instrData['string'], portData, uops, retireSlots, uopsMITE, uopsMS,
                                divCycles, inputRegOperands, inputFlagOperands, inputMemOperands, outputRegOperands, outputFlagOperands, outputMemOperands,
                                memAddrOperands, agenOperands, latencies, TP, immediate, lcpStall, implicitRSPChange, mayBeEliminated, complexDecoder,
                                nAvailableSimpleDecoders, hasLockPrefix, isBranchInstr, isSerializingInstr, isLoadSerializing, isStoreSerializing,
                                macroFusibleWith)
            instruction.extraUops = perfData.get('extraUops')
            instruction.isRenamedZeroIdiom = isRenamedZeroIdiom
            if uArchConfig.branchPorts and instrD['category'] in ('COND_BR', 'UNCOND_BR') and portData:
               memPorts = uArchConfig.loadPorts + uArchConfig.storeAddrPorts + uArchConfig.storeDataPorts
               newPortData = {}
               for p, u in portData.items():
                  k = p if any((x in memPorts) for x in p) else uArchConfig.branchPorts
                  newPortData[k] = newPortData.get(k, 0) + u
               instruction.portData = newPortData
            if uArchConfig.renameImmediateFolding and (not uops) and (not mayBeEliminated) and (not sameReg) and instrOutputRegOperands:
               iclass = instrD['iform'].split('_')[0]
               if iclass in ['ADD', 'SUB', 'INC', 'DEC']:
                  instruction.foldedInputReg = getCanonicalReg(instrOutputRegOperands[0][1])
               elif iclass == 'LEA':
                  baseRegs = [m.get('base') for m in instrD['memOperands'].values() if m.get('base')]
                  if baseRegs:
                     instruction.foldedInputReg = getCanonicalReg(baseRegs[0])
            if uArchConfig.portRankEliminated and movePortsNotInTable:
               from instrData.uArchInfo import ALUPorts
               instruction.eliminatedPorts = ['0', '1', '5'] if ('MM' in instrOutputRegOperands[0][1]) else ALUPorts[uArchConfig.name]
            if uArchConfig.portRankEliminated and (not uops) and (not mayBeEliminated):
               if instruction.foldedInputReg is not None:
                  from instrData.uArchInfo import ALUPorts
                  instruction.eliminatedPorts = ALUPorts[uArchConfig.name]
               elif sameReg and (sum(perfData.get('ports', {}).values()) == 1):
                  instruction.eliminatedPorts = list(next(iter(perfData['ports'])))
            if uArchConfig.memoryRenaming == 'data':
               instruction.memRenaming = bool(perfData.get('memRename'))
            elif uArchConfig.memoryRenaming == 'latency':
               memLat = [l for k, l in latData.items() if len(k) == 3 and k[2] == 'mem' and k[0] == k[1]]
               # loads into general-purpose registers are renamed as well (perf, Core i7-12650H: 'mov [rsi], rax; mov rax, [rsi]; add rax, 1'
               # runs at 1 cycle per iteration)
               isGPRLoad = (bool(instrInputMemOperands) and (not instrOutputMemOperands) and bool(instrOutputRegOperands)
                            and all(getCanonicalReg(r) in GPRegs for _, r in instrOutputRegOperands))
               instruction.memRenaming = (bool(memLat) and (min(memLat) <= 1)) or isGPRLoad
            if instruction.memRenaming and instrInputMemOperands and (not instrOutputMemOperands):
               if ((uArchConfig.memRenamingWidths and (accessWidth(instruction) not in uArchConfig.memRenamingWidths))
                     or (instrD['iform'].split('_')[0] in uArchConfig.memRenamingExcluded)):
                  instruction.memRenaming = False
            break

      if instruction is None:
         instruction = UnknownInstr(instrD['asm'], instrD['opcode'], posNominalOpcode)
      for key, prefixes in uArchConfig.sharedThroughputKeys:
         if instruction.instrStr.startswith(tuple(prefixes)):
            instruction.TPKey = key

      instruction.endAddress = nextAddr
      instruction.endOffset = nextAddr - alignmentOffset

      # Macro-fusion
      if instructions:
         prevInstr = instructions[-1]
         # Macrofusion does not happen when the jump is at the beginning of a 64 byte cache line
         if instruction.instrStr in prevInstr.macroFusibleWith and (addr % 64) != 0 and fusibleMemForm(prevInstr, instruction, uArchConfig):
            instruction.macroFusedWithPrevInstr = True
            prevInstr.macroFusedWithNextInstr = True
            prevInstr.nFusedBranchBytes = len(instruction.opcode) // 2
            if uArchConfig.fusedCompareNotUnlaminated and (not prevInstr.uopsMS):
               prevInstr.retireSlots = min(prevInstr.retireSlots, prevInstr.uopsMITE)
            instrPorts = list(instruction.portData.keys())[0]
            if prevInstr.uops == 0: #ToDo: is this necessary?
               prevInstr.uops = instruction.uops
               prevInstr.portData = instruction.portData
            elif uArchConfig.isAMD:
               # the fused uop is executed by a branch unit
               if uArchConfig.fusedALUBranchPorts and any(getCanonicalReg(op.reg) in GPRegs for op in prevInstr.outputRegOperands):
                  instrPorts = uArchConfig.fusedALUBranchPorts
               prevInstr.portData = dict(prevInstr.portData)
               for p, u in list(prevInstr.portData.items()):
                  if not any((port in uArchConfig.loadPorts + uArchConfig.storeDataPorts) for port in p):
                     del prevInstr.portData[p]
                     if u > 1:
                        prevInstr.portData[p] = u - 1
                     prevInstr.portData[instrPorts] = prevInstr.portData.get(instrPorts, 0) + 1
                     break
            else:
               prevInstr.portData = dict(prevInstr.portData) # create copy so that the port usage of other instructions of the same type is not modified
               for p, u in list(prevInstr.portData.items()):
                  if set(instrPorts).issubset(set(p)):
                     del prevInstr.portData[p]
                     prevInstr.portData[instrPorts] = u
                     break

      # JCC erratum
      if not uArchConfig.branchCanBeLastInstrInCachedBlock:
         if instruction.isBranchInstr and (addr // 32) != (nextAddr // 32):
            instruction.cannotBeInDSBDueToJCCErratum = True
         if instruction.macroFusedWithPrevInstr:
            prevInstr = instructions[-1]
            prevAddr = addr - (len(prevInstr.opcode) // 2)
            if (prevAddr // 32) != (nextAddr // 32):
               prevInstr.cannotBeInDSBDueToJCCErratum = True

      # immediate and displacement fields (zero displacements are not encoded, except with RBP/R13 as base)
      instruction.opCacheFields = (1 if immediateWidth else 0) + sum(1 for m in instrD['memOperands'].values()
                                                                   if (m.get('disp') or 0) != 0 or m.get('base') in ('RBP', 'R13'))
      instructions.append(instruction)

   if uArchConfig.loadLineSlots:
      def lineAndOffset(memAddr):
         disp = memAddr.get('disp') or 0
         return (memAddr.get('base'), memAddr.get('index'), memAddr.get('scale'), disp // 64), disp
      loads = [(instr, lineAndOffset(memOp.memAddr)) for instr in instructions for memOp in instr.inputMemOperands]
      restrictedPorts = uArchConfig.loadPorts[uArchConfig.loadLineSlots:]
      limited = bankLimitedLoads(instructions, uArchConfig) if uArchConfig.loadBanks else None
      for instr, (line, offset) in loads:
         if limited is not None:
            if instr not in limited:
               continue
         elif any((l == line) and (o != offset) for i2, (l, o) in loads if i2 is not instr):
            continue
         instr.portData = dict(instr.portData)
         for pc, n in list(instr.portData.items()):
            if all(p in pc for p in uArchConfig.loadPorts):
               del instr.portData[pc]
               newPc = ''.join(p for p in pc if p not in restrictedPorts)
               instr.portData[newPc] = instr.portData.get(newPc, 0) + n

   regBefore = None
   if uArchConfig.storeLineRestrictedPorts:
      # two stores of an iteration write the same line if their address registers hold the same values (register versions, see
      # registerVersions; e.g., 'inc [rsp+rdx*4]' twice with 'movzx edx, al' between them: different lines)
      regBefore, _ = registerVersions(instructions)
      stores = [(instr, addressLineKey(memOp.memAddr, regBefore[i])) for i, instr in enumerate(instructions) for memOp in instr.outputMemOperands]
      for instr, line in stores:
         if any((l == line) for i2, l in stores if i2 is not instr):
            continue
         instr.portData = dict(instr.portData)
         for pc, n in list(instr.portData.items()):
            if all(p in uArchConfig.storeDataPorts for p in pc):
               # also vector stores (perf, Ryzen 7 7735U: 'mov [rsi+1024], rax; movups [rsi+2048], xmm8': 2 cycles per iteration;
               # [rsi+2048] and [rsi+2064]: 1 cycle; one more integer store to another line: 3 cycles)
               del instr.portData[pc]
               newPc = ''.join(p for p in uArchConfig.storeDataPorts if p not in uArchConfig.storeLineRestrictedPorts and p not in uArchConfig.vectorStoreDataPorts)
               instr.portData[newPc] = instr.portData.get(newPc, 0) + n

   if uArchConfig.isAMD:
      if uArchConfig.aluSlotMicrocodeCovers:
         # MicroArchConfig.aluSlotMicrocodeCovers
         nCycles = [next((d for forms, d, _ in uArchConfig.microcodeDispatch if instr.instrStr.startswith(forms)), 0) for instr in instructions]
         for instr in [instr for instr in instructions if instr.extraUops in ('mul', 'move')][:sum(d for d in nCycles if d > 1)]:
            if instr.extraUops == 'mul':
               instr.portData = {pc: (1 if (pc == 'abcd') else n) for pc, n in instr.portData.items() if pc != 'ad'}
            else:
               instr.portData = {pc: n for pc, n in instr.portData.items() if not set(pc) <= set('abcd')}
      # The ALU slots that a move from a vector to a general-purpose register loses (AMD_V2G_ALU_UOPS in convertXML.py) coincide with those of a
      # widening multiply (n pairs of 'movq rax, xmm14' and 'mul r15' next to k LEA: (k + 1 + 5 n) / 4 cycles, as without the moves)
      nMuls = sum(instr.extraUops == 'mul' for instr in instructions)
      for instr in [instr for instr in instructions if instr.extraUops == 'move'][:nMuls]:
         instr.portData = {pc: n for pc, n in instr.portData.items() if not set(pc) <= set('abcd')}

   for instr in instructions:
      instr.microcodeDispatch = next(((nCycles, nSlots) for forms, nCycles, nSlots in uArchConfig.microcodeDispatch if instr.instrStr.startswith(forms)), None)
      if uArchConfig.microcodeAlone and (instr.microcodeDispatch is None) and (instr.retireSlots > uArchConfig.microcodeOps):
         instr.microcodeDispatch = (-(-instr.retireSlots // uArchConfig.microcodeWidth), 0)

   for forms, latency, divCycles in uArchConfig.divCarriedRemainder:
      for i, instr in enumerate(instructions):
         if instr.instrStr.startswith(forms) and isCarriedRemainder(instructions, i, forms):
            instr.latencies = {k: l + latency for k, l in instr.latencies.items()}
            instr.divCycles = divCycles

   if uArchConfig.twoSlotIndexedMem:
      for instr in instructions:
         instr.nExtraIssueSlots = int(hasTwoIssueSlots(instr))

   if uArchConfig.storeCommitRule:
      from utils import storeCommitCycles
      stores = [instr for instr in instructions if instr.outputMemOperands]
      if stores:
         stores[0].storeCommitCycles = storeCommitCycles(instructions, uArchConfig.storeCommitRule, uArchConfig.storeCommitBlocksLoads)

   if uArchConfig.splitLoadCycles:
      if regBefore is None:
         regBefore, _ = registerVersions(instructions)
      splitLoadPatterns(instructions, regBefore, registerVersions(instructions)[1])

   if uArchConfig.narrowStorePenalty:
      def line(memAddr):
         return (memAddr.get('base'), memAddr.get('index'), memAddr.get('scale'), (memAddr.get('disp') or 0) // 64)
      lines = set(line(memOp.memAddr) for instr in instructions for memOp in instr.outputMemOperands)
      narrow = [instr for instr in instructions if instr.outputMemOperands and re.search(r'\(M(8|16)\b', instr.instrStr)]
      if narrow and len(lines) >= 2:
         # modeled as a throughput limit for one of the narrow stores (with its own key, see Scheduler)
         narrow[0].TP = max(narrow[0].TP or 0, len(lines) + uArchConfig.narrowStorePenalty)
         narrow[0].TPKey = ('narrowStore', id(narrow[0]))

   if len(instructions) > 0:
      instructions[-1].isLastInstr = True
      if uArchConfig.secondTakenBranchPort and instructions[-1].isBranchInstr:
         # the uop of a macro-fused branch belongs to the previous instruction
         (instructions[-2] if (instructions[-1].macroFusedWithPrevInstr and len(instructions) > 1) else instructions[-1]).isTakenBranchUopInstr = True
      if uArchConfig.takenBranchPort and instructions[-1].isBranchInstr:
         # the uop of a macro-fused branch belongs to the previous instruction
         branchUopInstr = instructions[-2] if (instructions[-1].macroFusedWithPrevInstr and len(instructions) > 1) else instructions[-1]
         branchUopInstr.portData = dict(branchUopInstr.portData)
         for p, u in list(branchUopInstr.portData.items()):
            if (uArchConfig.takenBranchPort in p) and (p == ''.join(list(instructions[-1].portData.keys())[:1]) or branchUopInstr is instructions[-1]):
               del branchUopInstr.portData[p]
               if u > 1:
                  branchUopInstr.portData[p] = u - 1
               branchUopInstr.portData[uArchConfig.takenBranchPort] = branchUopInstr.portData.get(uArchConfig.takenBranchPort, 0) + 1
               break
   if len(instructions) > 1:
      instructions[-2].isNextToLastInstr = True

   return instructions