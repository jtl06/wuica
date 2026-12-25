import re
from collections import Counter, namedtuple
from functools import lru_cache
from itertools import count
from typing import Dict, Optional

from microArchConfigs import MicroArchConfig
from instructions import Instr, accessWidth, memWidth
from x64_lib import *


@lru_cache(maxsize=None)
def movWidth(instrStr, pattern):
   # width of a same-size MOV between a register and memory ('MOV (M64, R64)' etc.); None otherwise
   m = re.match(pattern, instrStr)
   return int(m.group(1)) if (m and m.group(1) == m.group(2)) else None

MOV_STORE = r'MOV \(M(32|64), R(32|64)\)'
MOV_LOAD = r'MOV \(R(32|64), M(32|64)\)'

AbstractValue = namedtuple('AbstractValue', ['base', 'offset'])
class AbstractValueGenerator:
   def __init__(self, initPolicy, loadValueNumbering=False):
      self.initPolicy = initPolicy
      # loadValueNumbering: a MOV load from an abstract address gets the abstract value that was last stored there with a MOV, or that the
      # last load from there got (e.g., 'mov rdi, [r12]' in every iteration of a loop yields the same pointer; see MicroArchConfig)
      self.loadValueNumbering = loadValueNumbering
      self.memValueDict = {} # abstract address -> (width, abstract value)
      self.abstractValueBaseGenerator = count(0)
      self.initValue = self.__generateFreshAbstractValue()
      self.abstractValueDict = {}
      if initPolicy == 'stack':
         self.abstractValueDict['RSP'] = self.__generateFreshAbstractValue()
         self.abstractValueDict['RBP'] = self.__generateFreshAbstractValue()
      self.curInstrRndAbstractValueDict = {}

   def getAbstractValueForReg(self, reg):
      if reg is None:
         return None
      key = getCanonicalReg(reg)
      if not key in self.abstractValueDict:
         if self.initPolicy == 'diff':
            self.abstractValueDict[key] = self.__generateFreshAbstractValue()
         else:
            self.abstractValueDict[key] = self.initValue
      return self.abstractValueDict[key]

   def getAddressKey(self, memAddr, instr: Instr):
      # RIP-relative: relative to the start of the block, not to the end of the instruction. A displacement of 0 is a relocation that was not applied (object files)
      disp = memAddr.get('disp')
      if disp and (memAddr.get('base') == 'RIP'):
         disp += instr.endOffset
      return (self.getAbstractValueForReg(memAddr.get('base')), self.getAbstractValueForReg(memAddr.get('index')), memAddr.get('scale'), disp)

   def recordStore(self, key, instr: Instr):
      # called for each store (in program order); key: as returned by getAddressKey
      if not self.loadValueNumbering:
         return
      width = movWidth(instr.instrStr, MOV_STORE)
      if width and instr.inputRegOperands:
         self.memValueDict[key] = (width, self.getAbstractValueForReg(instr.inputRegOperands[0].reg))
      else:
         self.memValueDict.pop(key, None)

   def setAbstractValueForCurInstr(self, key, instr: Instr):
      self.curInstrRndAbstractValueDict[key] = self.__computeAbstractValue(instr)

   def setValueOfRegForCurInstr(self, key, reg):
      # the instruction gives the register the value that another one had before it
      self.curInstrRndAbstractValueDict[key] = self.getAbstractValueForReg(reg)

   def finishCurInstr(self):
      self.abstractValueDict.update(self.curInstrRndAbstractValueDict)
      self.curInstrRndAbstractValueDict.clear()

   def __generateFreshAbstractValue(self):
      return AbstractValue(next(self.abstractValueBaseGenerator), 0)

   def __computeAbstractValue(self, instr: Instr):
      if self.loadValueNumbering and instr.inputMemOperands and (not instr.outputMemOperands):
         width = movWidth(instr.instrStr, MOV_LOAD)
         if width:
            key = self.getAddressKey(instr.inputMemOperands[0].memAddr, instr)
            if self.memValueDict.get(key, (None,))[0] != width:
               self.memValueDict[key] = (width, self.__generateFreshAbstractValue())
            return self.memValueDict[key][1]
      if instr.inputRegOperands:
         absVal = self.getAbstractValueForReg(instr.inputRegOperands[0].reg)
         if 'MOV' in instr.instrStr and not 'CMOV' in instr.instrStr:
            return absVal
         elif ('ADD' in instr.instrStr) and (instr.immediate is not None):
            return AbstractValue(absVal.base, absVal.offset + instr.immediate)
         elif ('SUB' in instr.instrStr) and (instr.immediate is not None):
            return AbstractValue(absVal.base, absVal.offset - instr.immediate)
         elif ('INC' in instr.instrStr):
            return AbstractValue(absVal.base, absVal.offset + 1)
         elif ('DEC' in instr.instrStr):
            return AbstractValue(absVal.base, absVal.offset - 1)
         else:
            return self.__generateFreshAbstractValue()
      else:
         return self.__generateFreshAbstractValue()


class CanonicalAddresses:
   """Addresses as sums (see MicroArchConfig.canonicalAddresses). The value of a register is a linear form (terms, offset): the terms are sorted
   (symbol, coefficient) pairs, a symbol stands for an unknown value, e.g., the value of a register before the loop or a loaded value. Two memory
   operands have the same address if their linear forms (base + scale * index + displacement) are equal; if only the offsets differ, the distance
   is known; otherwise the addresses are treated as different.
   Followed are MOV, LEA, ADD, SUB, INC, DEC, zero idioms, sign and zero extensions (32 and 64 bits; by exact mnemonic), and the implicit changes of
   RSP; every other instruction gives its destination a new symbol (also 8- and 16-bit writes, except MOV of an immediate, see
   __insertBytes). A 32-bit result is a truncated value with its own symbol: it is not
   related to the 64-bit value, but constants added to it are followed as if it never wrapped around (a loop counter in a 32-bit register).
   RIP-relative operands are resolved with the position of the instruction. A displacement of 0 is a relocation that was not applied (object
   files): such operands have the same address if they are written alike, as in the operand-by-operand comparison."""
   M64 = 2**64

   def __init__(self, initPolicy, loadValueNumbering=False):
      self.initPolicy = initPolicy
      self.loadValueNumbering = loadValueNumbering
      self.symbols = count(0)
      self.derivedSymbols = {} # (operation, operands) -> symbol, so that the same operation on the same value gives the same symbol
      self.partialWrites = {} # symbol -> (value below the write, bytes 0 and 1 where known) (see __insertBytes)
      self.symbols32 = set() # symbols of values that are known to fit into 32 bits
      self.regs = {} # canonical register -> (terms, offset)
      self.memValues = {} # address -> (width, value) (loadValueNumbering)
      self.initValue = self.__fresh()
      if initPolicy == 'stack':
         self.regs['RSP'] = self.__fresh()
         self.regs['RBP'] = self.__fresh()

   def getAddress(self, memAddr, instr: Instr, isStore):
      # (terms, offset) of a memory operand, before the instruction changes its registers
      terms, offset = self.__evaluate(memAddr, instr)
      if isStore and instr.implicitRSPChange and (memAddr.get('base') == 'RSP'):
         offset += instr.implicitRSPChange # e.g., PUSH writes below the old RSP
      return (terms, offset % self.M64)

   def recordStore(self, address, instr: Instr):
      # called for each store (in program order); address: as returned by getAddress
      if not self.loadValueNumbering:
         return
      terms, offset = address
      for o in range(offset - 7, offset + max(1, (accessWidth(instr) or 64) // 8)):
         self.memValues.pop((terms, o % self.M64), None)
      width = movWidth(instr.instrStr, MOV_STORE)
      if width and instr.inputRegOperands:
         value = self.__getReg(instr.inputRegOperands[0].reg)
         self.memValues[address] = (width, value if width == 64 else self.__truncate(value))

   def finishInstr(self, instr: Instr):
      # called for each instruction (in program order), after getAddress and recordStore
      if not (instr.outputRegOperands or instr.implicitRSPChange):
         return
      newValues = {}
      if instr.implicitRSPChange:
         terms, offset = self.__getReg('RSP')
         newValues['RSP'] = self.__fresh() if (self.__mnemonic(instr) in ('ENTER', 'LEAVE')) else (terms, offset + instr.implicitRSPChange)
      value = self.__compute(instr) if (len(instr.outputRegOperands) == 1) else None
      for op in instr.outputRegOperands:
         newValues[getCanonicalReg(op.reg)] = value or self.__fresh()
      self.regs.update(newValues)

   @staticmethod
   def __mnemonic(instr):
      return instr.instrStr.split(' ')[0].split('_')[0]

   def __fresh(self, is32Bit=False):
      symbol = next(self.symbols)
      if is32Bit:
         self.symbols32.add(symbol)
      return (((symbol, 1),), 0)

   def __derived(self, key, is32Bit=False):
      if key not in self.derivedSymbols:
         self.derivedSymbols[key] = self.__fresh(is32Bit)
      return self.derivedSymbols[key]

   def __getReg(self, reg):
      key = getCanonicalReg(reg)
      if key not in self.regs:
         self.regs[key] = self.__fresh() if (self.initPolicy == 'diff') else self.initValue
      return self.regs[key]

   def __add(self, v1, v2, factor=1):
      # v1 + factor * v2
      if not v2[0]:
         return (v1[0], v1[1] + factor * v2[1])
      coeffs = dict(v1[0])
      for symbol, c in v2[0]:
         coeffs[symbol] = (coeffs.get(symbol, 0) + factor * c) % self.M64
      return (tuple(sorted((s, c) for s, c in coeffs.items() if c)), v1[1] + factor * v2[1])

   def __truncate(self, value):
      # the low 32 bits, zero-extended
      terms, offset = value
      if not terms:
         return (terms, offset % 2**32)
      if (len(terms) == 1) and (terms[0][1] == 1) and (terms[0][0] in self.symbols32):
         return value
      return (self.__derived(('zext32', terms), True)[0], offset)

   def __signExtend(self, value):
      # the low 32 bits, sign-extended
      terms, offset = self.__truncate(value)
      if not terms:
         return (terms, offset - 2**32 if (offset >= 2**31) else offset)
      return (self.__derived(('sext32', terms))[0], offset)

   def __insertBytes(self, value, reg, immediate):
      # an immediate written to an 8- or 16-bit register: a symbol for the value below the write and the constants in its two low bytes, so that
      # the same write in each iteration ('mov cl, 3') leaves the same value
      low = high = None
      terms, offset = value
      if (offset == 0) and (len(terms) == 1) and (terms[0][1] == 1) and (terms[0][0] in self.partialWrites):
         (terms, offset), low, high = self.partialWrites[terms[0][0]]
      if reg in High8Regs:
         high = immediate & 0xFF
      else:
         low = immediate & 0xFF
         if getRegSize(reg) == 16:
            high = (immediate >> 8) & 0xFF
      result = self.__derived(('bytes', terms, offset, low, high))
      self.partialWrites[result[0][0][0]] = ((terms, offset), low, high)
      return result

   def __evaluate(self, memAddr, instr):
      base, index = memAddr.get('base'), memAddr.get('index')
      value = ((), memAddr.get('disp') or 0)
      if base == 'RIP':
         if value[1]:
            value = self.__add(self.__derived('code'), ((), instr.endAddress + value[1]))
         else:
            value = self.__derived('relocation')
      elif base:
         value = self.__add(value, self.__getReg(base))
      if index:
         value = self.__add(value, self.__getReg(index), memAddr.get('scale') or 1)
      if any((r in GPRegs) and (getRegSize(r) == 32) for r in (base, index)):
         value = self.__truncate(value) # 32-bit address size
      return value

   def __compute(self, instr: Instr):
      # the value that the instruction writes to its (only) output register; None if unknown
      outReg = instr.outputRegOperands[0].reg
      size = getRegSize(outReg)
      mnemonic = self.__mnemonic(instr)
      inputs = [op.reg for op in instr.inputRegOperands]
      if (outReg in GPRegs) and (size in (8, 16)) and (mnemonic == 'MOV') and (instr.immediate is not None) and (inputs == [outReg]):
         return self.__insertBytes(self.__getReg(outReg), outReg, instr.immediate)
      if (outReg not in GPRegs) or (size not in (32, 64)):
         return None
      value = None
      if instr.inputMemOperands or instr.outputMemOperands:
         width = movWidth(instr.instrStr, MOV_LOAD)
         if self.loadValueNumbering and width and instr.inputMemOperands:
            address = self.getAddress(instr.inputMemOperands[0].memAddr, instr, False)
            if self.memValues.get(address, (None,))[0] != width:
               self.memValues[address] = (width, self.__fresh(width == 32))
            return self.memValues[address][1]
         return self.__fresh(size == 32)
      if mnemonic == 'LEA':
         if instr.agenOperands:
            memAddr = instr.agenOperands[0].memAddr
            if (memAddr.get('base') == 'RIP') and not memAddr.get('disp'):
               value = self.__derived(('relocation', instr.endAddress))
            else:
               value = self.__evaluate(memAddr, instr)
      elif mnemonic in ('XOR', 'SUB') and (instr.immediate is None) and ((not inputs) or ((len(inputs) == 2) and (inputs[0] == inputs[1]))):
         value = ((), 0)
      elif mnemonic == 'MOV':
         if inputs:
            value = self.__getReg(inputs[0])
         elif instr.immediate is not None:
            value = ((), instr.immediate)
      elif mnemonic in ('ADD', 'SUB') and inputs:
         sign = 1 if (mnemonic == 'ADD') else -1
         if instr.immediate is not None:
            value = self.__add(self.__getReg(inputs[0]), ((), instr.immediate), sign)
         elif len(inputs) == 2:
            value = self.__add(self.__getReg(inputs[0]), self.__getReg(inputs[1]), sign)
      elif mnemonic in ('INC', 'DEC') and inputs:
         value = self.__add(self.__getReg(inputs[0]), ((), 1 if (mnemonic == 'INC') else -1))
      elif mnemonic in ('MOVSXD', 'CDQE') and inputs and (size == 64):
         return self.__signExtend(self.__getReg(inputs[0]))
      elif mnemonic in ('MOVZX', 'MOVSX') and inputs:
         terms, offset = self.__getReg(inputs[0])
         isHigh8 = inputs[0] in High8Regs
         return self.__derived((mnemonic, size, getRegSize(inputs[0]), isHigh8, terms, offset), size == 32 or mnemonic == 'MOVZX')
      if value is None:
         return self.__fresh(size == 32)
      return self.__truncate(value) if (size == 32) else value


def addressStreams(instructions):
   # The stream of each memory operand (by its id): the registers at the start of an iteration on which its address depends through registers, without
   # a load in between, in this or a later iteration (with 'add rsi, rcx' in the loop, [rsi] and [rsi+rcx] are the same stream).
   def names(ops):
      regs = [op.reg for op in ops if hasattr(op, 'reg')]
      for op in ops:
         if hasattr(op, 'memAddr'): # the address of LEA
            regs += [r for r in (op.memAddr.get('base'), op.memAddr.get('index')) if r]
      return [getCanonicalReg(r) for r in regs]
   def get(regs):
      return frozenset().union(*[state.get(r, frozenset((r,))) for r in regs])
   state = {} # register -> registers at the start of an iteration
   while True:
      start = dict(state)
      streams = {}
      for instr in instructions:
         for memOp in instr.inputMemOperands + instr.outputMemOperands:
            streams[id(memOp)] = get(names([memOp]))
         value = get(names(instr.inputRegOperands + instr.agenOperands))
         for r in names(instr.outputRegOperands):
            state[r] = value
      state = {r: v | start.get(r, frozenset((r,))) for r, v in state.items()}
      if state == start:
         return streams


class AppendRule:
   """The loads and stores of a loop that append to a stream (see MicroArchConfig.storeForwardAppend). Operands are identified by the id of their memAddr.
   - A register is a position if its value at the start of an iteration depends, through registers without a load in between, on its own value at the
     start of an earlier one, and a loaded value goes into it. The stream of an operand is the set of the
     registers at the start of the iteration on which its address depends in this way.
   - A stream has no appending stores if a value loaded from it goes through registers into the address of a load from it (records with lengths).
   - A load and a later store of the iteration are a possible pair if the stream contains a position, they are in the same stream, the store is wider, the
     loaded value goes through registers into the stored value in the same iteration, and the address does not move in steps of at least the width of the store (scale of the
     index, with a base that is not a position). The simulator (Renamer.recordAppendStore) follows whether they have the same address."""
   def __init__(self, instructions):
      self.streams = {} # of loads and stores
      self.loadsOfStore = {} # store -> loads of its possible pairs
      if not any(instr.inputMemOperands for instr in instructions):
         return
      def names(ops):
         return [getCanonicalReg(op.reg) for op in ops if hasattr(op, 'reg')]
      def addressRegs(memAddr):
         return [getCanonicalReg(r) for r in (memAddr.get('base'), memAddr.get('index')) if r]

      # follow the registers until nothing changes: register -> (registers at the start of an iteration, loads) that its value depends on
      def get(regs):
         values = [state.get(r, (frozenset((r,)), frozenset())) for r in regs]
         return (frozenset().union(*[v[0] for v in values]), frozenset().union(*[v[1] for v in values]))
      state = {}
      afterOne = None # after one iteration
      while True:
         start = dict(state)
         addresses = {} # operand -> list with the dependences of its address registers
         storedValues = {}
         for instr in instructions:
            for memOp in instr.inputMemOperands + instr.outputMemOperands:
               addresses[id(memOp.memAddr)] = [get([r]) for r in addressRegs(memOp.memAddr)]
            regs, loads = get(names(instr.inputRegOperands) + [r for memOp in instr.agenOperands for r in addressRegs(memOp.memAddr)])
            value = (regs, loads | frozenset(id(memOp.memAddr) for memOp in instr.inputMemOperands))
            for memOp in instr.outputMemOperands:
               storedValues[id(memOp.memAddr)] = value
            for r in names(instr.outputRegOperands):
               state[r] = value
         if afterOne is None:
            afterOne = dict(state)
            startRegs = {a: [regs for regs, _ in d] for a, d in addresses.items()}
            self.streams = {a: frozenset().union(*regs) for a, regs in startRegs.items()}
            merged = {a: value[1] for a, value in storedValues.items()} # store -> loads of the same iteration that its value depends on
         for r, v in state.items():
            v0 = start.get(r, (frozenset((r,)), frozenset()))
            state[r] = (v[0] | v0[0], v[1] | v0[1])
         if state == start:
            break

      # registers that depend on their own value of an earlier iteration
      carried = set()
      for r in afterOne:
         reached, new = set(), {r}
         while new:
            new = set(q for p in new for q in (afterOne[p][0] if p in afterOne else (p,))) - reached
            reached |= new
         if r in reached:
            carried.add(r)
      positions = set(r for r in carried if state[r][1])
      def isPosition(regs):
         return not positions.isdisjoint(regs)

      loads = [(id(memOp.memAddr), instr) for instr in instructions for memOp in instr.inputMemOperands]
      records = set()
      for a, _ in loads:
         for _, fromLoads in addresses[a]:
            if any(self.streams[b] == self.streams[a] for b in fromLoads):
               records.add(self.streams[a])

      for instr in instructions:
         for memOp in instr.outputMemOperands:
            a, m = id(memOp.memAddr), memOp.memAddr
            width = (accessWidth(instr) or 0) // 8
            movesByWidth = m.get('index') and ((m.get('scale') or 1) >= width) and not (m.get('base') and isPosition(startRegs[a][0]))
            if (self.streams[a] in records) or (not isPosition(self.streams[a])) or movesByWidth:
               continue
            pairs = set(b for b, load in loads if (self.streams[a] == self.streams[b]) and ((accessWidth(load) or 0) // 8 < width) and (b in merged[a]))
            if pairs:
               self.loadsOfStore[a] = pairs


def storeCommitCycles(instructions, rule, blocksLoads=False):
   # MicroArchConfig.storeCommitRule = (block size, unit, window, delay): the cycles per iteration that the stores of a loop need to leave the
   # store queue. Stores leave it in program order, one run per cycle; a run is a sequence of consecutive stores to one aligned block. A
   # store that crosses into the next block takes part in two runs; a store as wide as a block is a run of its own. A run that writes only a part
   # of an aligned unit that another run (except the one before it) wrote less than 'window' cycles ago leaves 'delay' cycles after the run
   # before it, instead of one.
   # The addresses are those of CanonicalAddresses, followed over several iterations (also through pointers that are kept in memory); addresses
   # with different terms are different blocks. The unknown terms are assumed to be multiples of 8 (or to align the widest store with these
   # terms in the first iteration, if its offset is not), with the alignment to the block for which the stores take the fewest cycles.
   # blocksLoads (MicroArchConfig.storeCommitBlocksLoads): a run is partial if it writes some, but not all bytes of an aligned unit. No load starts in the cycles from the run before a partial run up to the
   # partial run, so the loads (3 per cycle) need the remaining cycles. A partial run through a pointer that advances by an unknown amount may be
   # in the same block as the run before it, if that one is from the same stream (see addressStreams); it then blocks no loads.
   from math import gcd
   block, unit, window, delay = rule
   streams = addressStreams(instructions)

   def follow(nIterations):
      canonical = CanonicalAddresses('diff', True)
      iterations = []
      for _ in range(nIterations):
         stores = [] # (terms, offset, size, stream)
         for instr in instructions:
            for memOp in instr.outputMemOperands:
               size = (accessWidth(instr) or 0) // 8
               address = canonical.getAddress(memOp.memAddr, instr, True)
               canonical.recordStore(address, instr)
               if size:
                  offset = address[1] - (canonical.M64 if address[1] >= canonical.M64 // 2 else 0)
                  stores.append((address[0], offset, size, streams[id(memOp)]))
            canonical.finishInstr(instr)
         iterations.append(stores)
      return iterations

   iterations = follow(3)
   if not iterations[0]:
      return 0
   # the number of iterations after which the alignments repeat
   step = block
   for s1, s2 in zip(iterations[1], iterations[2]):
      if s1[0] == s2[0]:
         step = gcd(step, s2[1] - s1[1])
   period = max(block // step, 2)
   iterations = follow(2 * period + 2)
   warmup = period + 2
   repeated = set(s[0] for s in iterations[0]) & set(s[0] for s in iterations[1])
   # the terms of pointers that advance by a known amount: they occur in two successive iterations
   known = set(s[0] for s1, s2 in zip(iterations, iterations[1:]) for s in s1 if any(s[0] == t[0] for t in s2))

   def cycles(start):
      # cycles per iteration for the stores, and those in which no load starts
      time = begin = 0
      blocked = blockedBegin = 0
      written = {} # (terms, unit) -> cycle
      key = previousKey = None
      stream = previousStream = None
      runBytes = set()
      wide = False
      for it, stores in enumerate(iterations):
         if it == warmup:
            begin, blockedBegin = time, blocked
         for terms, offset, size, storeStream in stores:
            address = start.get(terms, 0) + offset
            end = address + size
            while address < end:
               newKey = (terms, address // block)
               partEnd = min(end, (newKey[1] + 1) * block)
               if newKey != key or wide or size >= block:
                  if key is not None:
                     units = {}
                     for b in runBytes:
                        units[b // unit] = units.get(b // unit, 0) + 1
                     nextTime = time + 1
                     if key != previousKey and any(n < unit and nextTime - written.get((key[0], u), -window) < window for u, n in units.items()):
                        nextTime = time + delay
                     if any(n < unit for n in units.values()) and ((key[0] in known) or (stream != previousStream)):
                        blocked += nextTime - time
                     time = nextTime
                     for u in units:
                        written[(key[0], u)] = time
                     previousKey, previousStream = key, stream
                  key, stream = newKey, storeStream
                  runBytes = set()
                  wide = (size >= block)
               runBytes.update(range(address, partEnd))
               address = partEnd
      n = float(len(iterations) - warmup)
      return (time - begin) / n, (blocked - blockedBegin) / n

   nStores = len(iterations[0])
   start = {}
   best, blocked = cycles(start)
   for terms in dict.fromkeys(s[0] for s in iterations[0] if s[0] in repeated):
      widest = max((s for s in iterations[0] if s[0] == terms), key=lambda s: s[2])
      for r in range(-widest[1] % min(widest[2], 8), block, 8):
         if best <= nStores / 2.0:
            break
         c, b = cycles({**start, terms: r})
         if c < best:
            best, blocked = c, b
            start[terms] = r
   nLoads = sum(len(instr.inputMemOperands) for instr in instructions)
   return max(best, blocked + nLoads / 3.0) if (blocksLoads and blocked) else best


def mayBeMemRenamed(uArchConfig: MicroArchConfig, load: Instr, loadAddr: Dict, storeAddr: Dict, isLatestStore, nStoresBetween):
   # The conditions of MicroArchConfig.memRenamingAddressForms, memRenamingLatestStore and memRenamingMaxStores for a load of an instruction with
   # Instr.memRenaming. isLatestStore: the store instruction was not executed again between the store and the load; nStoresBetween: the number of
   # stores between them
   forms = uArchConfig.memRenamingAddressForms
   if (forms == 'baseDisp') and any(m.get('index') or (m.get('base') in (None, 'RIP')) for m in (loadAddr, storeAddr)):
      return False
   if (forms == 'noIndex') and any(m.get('index') or (m.get('base') == 'RIP') for m in (loadAddr, storeAddr)):
      return False
   if (forms == 'noIndexedRMW') and load.outputMemOperands and loadAddr.get('index'):
      return False
   if uArchConfig.memRenamingLatestStore and (not isLatestStore):
      return False
   return (uArchConfig.memRenamingMaxStores is None) or (nStoresBetween <= uArchConfig.memRenamingMaxStores)


def latReducedDueToFastPtrChasing(uArchConfig: MicroArchConfig, memAddr: Dict, lastWriteBase: Optional[Instr], lastWriteIndex: Optional[Instr],
                                  baseRenamedByElim32BitMove: bool):
   return (uArchConfig.fastPointerChasing and (0 <= memAddr.get('disp', 0) < 2048) and (not baseRenamedByElim32BitMove) and (lastWriteBase is not None)
          and (lastWriteBase.instrStr in ['MOV (R64, M64)', 'MOV (RAX, M64)', 'MOV (R32, M32)', 'MOV (EAX, M32)', 'MOVSXD (R64, M32)', 'POP (R64)'])
          and (('index' not in memAddr) or ((lastWriteIndex is not None) and (lastWriteIndex.uops == 0))))