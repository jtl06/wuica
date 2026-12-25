#!/usr/bin/env python3

import argparse
import gc
import importlib
import os
import re
import sys
from collections import Counter, deque, namedtuple, OrderedDict
from concurrent import futures
from functools import lru_cache
from heapq import heappop, heappush, heapify
from itertools import count, repeat, islice
from operator import attrgetter
from typing import List, Dict, NamedTuple, Optional

import random
random.seed(0)

import xed

from facile import *
from instrData.uArchInfo import allPorts, ALUPorts
from instructions import *
from microArchConfigs import MicroArchConfig, MicroArchConfigs
from utils import *
from x64_lib import *

class UopProperties:
   __slots__ = ('instr', 'possiblePorts', 'inputOperands', 'outputOperands', 'latencies', 'divCycles', 'isLoadUop', 'forwardDelay', 'forwardFailDelay', 'failCommit', 'wideForwardDelay',
                'isStoreAddressUop', 'memAddr', 'isStoreDataUop', 'isFirstUopOfInstr', 'isLastUopOfInstr', 'isRegMergeUop', 'renameKeys',
                'isUnqueued', 'isTransferUop')

   def __init__(self, instr, possiblePorts, inputOperands, outputOperands, latencies, divCycles=0, isLoadUop=False, isStoreAddressUop=False, memAddr=None,
                isStoreDataUop=False, isFirstUopOfInstr=False, isLastUopOfInstr=False, isRegMergeUop=False):
      self.instr = instr
      self.possiblePorts = possiblePorts
      self.inputOperands = inputOperands
      self.outputOperands = outputOperands
      self.latencies = latencies # latencies[outOp] = x
      self.divCycles = divCycles
      self.isLoadUop = isLoadUop
      self.forwardDelay = 0 # store-forwarding delay for load uops, set in computeUopProperties
      self.forwardFailDelay = 0 # additional delay if the load is wider than the store (MicroArchConfig.storeForwardFailDelay)
      self.failCommit = None # MicroArchConfig.storeForwardFailCommit, storeForwardFailLoads, storeForwardPartialDelay
      self.wideForwardDelay = 0 # additional delay if the store has 256 bits (MicroArchConfig.wideStoreForwardDelay)
      self.isStoreAddressUop = isStoreAddressUop
      self.memAddr = memAddr
      self.isStoreDataUop = isStoreDataUop
      self.isFirstUopOfInstr = isFirstUopOfInstr
      self.isLastUopOfInstr = isLastUopOfInstr
      self.isRegMergeUop = isRegMergeUop
      self.renameKeys = None # set by the renamer
      self.isUnqueued = False # see MicroArchConfig.queueBinding
      self.isTransferUop = False # see MicroArchConfig.gprToVecNoFpEntry

   def __str__(self):
      return 'UopProperties(ports: {}, in: {}, out: {}, lat: {})'.format(self.possiblePorts, self.inputOperands, self.outputOperands, self.latencies)

# Shuffles, unpacks and immediate blends of floating-point vectors that are integer-domain operations on Zen 3 (mnemonics without a leading V).
# BLENDPD and the variable blends are floating-point operations.
INT_DOMAIN_FP_SHUFFLES = frozenset(('SHUFPS', 'SHUFPD', 'UNPCKLPS', 'UNPCKHPS', 'UNPCKLPD', 'UNPCKHPD', 'BLENDPS', 'MOVLHPS', 'MOVHLPS',
                                    'MOVSHDUP', 'MOVSLDUP', 'MOVDDUP', 'INSERTPS'))

@lru_cache(maxsize=None)
def isScalarVecMove(instrStr):
   # MOVSS/MOVSD (legacy or VEX) between vector registers
   m = instrStr.split(' ')[0]
   if m.startswith('V'): m = m[1:]
   return m.split('_')[0] in ('MOVSS', 'MOVSD') and not ('(M' in instrStr or ', M' in instrStr)

@lru_cache(maxsize=None)
def vectorDomain(instrStr):
   # 'int' for vector integer instructions (P..., VP...), MOVQ between vector registers and the shuffles in INT_DOMAIN_FP_SHUFFLES, 'fp' for
   # floating-point operations (..PS/PD/SS/SD, FMA) and MOVSS/MOVSD between vector registers, None otherwise (other moves, loads, stores,
   # conversions between register files; see MicroArchConfig.domainBypassDelay)
   m = instrStr.split(' ')[0]
   if not ('XMM' in instrStr or 'YMM' in instrStr): return None
   if m.startswith('V'): m = m[1:]
   if m.startswith('MOVQ') and instrStr.endswith('(XMM, XMM)'): return 'int' # MOVQ between two vector registers is an integer operation
   if m.split('_')[0] in INT_DOMAIN_FP_SHUFFLES: return 'int'
   if m.split('_')[0] in ('MOVSS', 'MOVSD') and not ('(M' in instrStr or ', M' in instrStr): return 'fp' # a merge into the destination register
   if m.startswith('MOV') or m.startswith('BROADCAST') or m.startswith('EXTRACT') or m.startswith('INSERT') or m.startswith('CVT'): return None
   if m.startswith('PERM2'): return 'xlane'
   if m.startswith('P'): return 'int'
   if m.endswith(('PS', 'PD', 'SS', 'SD')) or m.startswith(('FMADD', 'FMSUB', 'FNMADD', 'FNMSUB')): return 'fp'
   return None

# MicroArchConfig.vecBypassCosts: classes of vector instructions, by the first word of the uops.info string without a leading V and a suffix
VEC_FP_ADD_MUL_RE = re.compile(r'(ADD|SUB|MUL|HADD|HSUB)\w*(PS|PD|SS|SD)$|FN?M(ADD|SUB)')
VEC_FP_OTHER_RE = re.compile(r'(DIV|SQRT|MIN|MAX|CMP|ROUND|RNDSCALE|RCP|RSQRT|DP|GET|SCALEF|FIXUPIMM|RANGE|REDUCE)\w*(PS|PD|SS|SD)$|U?COMI|CVT|PLZCNT|PHMINPOS')
VEC_INT_MUL_RE = re.compile(r'PMUL(?!TISHIFT)|PMADD|PDP')
VEC_INT_RE = re.compile(r'(PADD|PSUB|PAND|POR|PXOR|PMIN|PMAX|PABS|PAVG|PSIGN|PSAD|PCLMUL|PHADD|PHSUB|PTERNLOG|PROL|PROR|PSHLD|PSHRD|MOVDQ|PCMPEQ|PCMPGT(?!Q))|PS(LL|RL|RA)(?!DQ)')
VEC_AES_RE = re.compile(r'AES(ENC|DEC)|GF2P8')

@lru_cache(maxsize=None)
def vecInstrName(instrStr):
   # None: no vector register operand
   if not isVecOp(instrStr): return None
   name = instrStr.split(' ')[0].split('_')[0]
   return name[1:] if name.startswith('V') else name

@lru_cache(maxsize=None)
def vecInstrClass(instrStr):
   name = vecInstrName(instrStr)
   if name is None: return None
   for cls, regEx in (('fpAddMul', VEC_FP_ADD_MUL_RE), ('fpOther', VEC_FP_OTHER_RE), ('intMul', VEC_INT_MUL_RE), ('aes', VEC_AES_RE), ('int', VEC_INT_RE)):
      if regEx.match(name): return cls
   return 'int' if (name == 'MOVQ' and ('R64' not in instrStr)) else 'other'

def vecValueClass(renOp):
   # column of MicroArchConfig.vecBypassCosts
   uop = renOp.uop
   cls = vecInstrClass(uop.prop.instr.instrStr) if (uop is not None) else None
   if (cls is None) or uop.prop.isLoadUop:
      return 0 # memory, not written in the loop, or integer code
   if not uop.prop.instr.uops:
      return 5 # zero idiom
   if cls == 'aes':
      return 4
   mayUsePort0 = '0' in uop.prop.possiblePorts
   if cls in ('fpAddMul', 'fpOther', 'intMul'):
      return 3 if mayUsePort0 else 1
   return 2 if ((cls == 'int') or (mayUsePort0 and (uop.actualPort in ('0', '1')))) else 1

def vecReaderRow(uop):
   # row of MicroArchConfig.vecBypassCosts
   instr = uop.prop.instr
   cls = vecInstrClass(instr.instrStr)
   mayUsePort0 = '0' in uop.prop.possiblePorts
   if cls == 'aes':
      return 6
   if (cls in ('fpAddMul', 'fpOther', 'intMul')) and mayUsePort0:
      return {'fpAddMul': 3, 'fpOther': 4, 'intMul': 5}[cls]
   if mayUsePort0:
      # row 0 also for tests and moves to general-purpose, mask registers or memory, i.e., if the first operand is no vector register
      m, _, ops = instr.instrStr.partition(' (')
      return 1 if ((uop.actualPort in ('0', '1')) and ops.startswith(('X', 'Y', 'Z')) and ('TEST' not in m)) else 0
   return 2 if (uop.actualPort == '1') else 0

# The classes for uops and instruction instances use __slots__: there are many of them (all are kept until the end of the simulation),
# and objects without a __dict__ are smaller and have faster attribute access.
class Uop:
   __slots__ = ('idx', 'prop', 'instrI', 'fusedUop', 'actualPort', 'eliminated', 'renamedInputOperands', 'renamedOutputOperands', 'storeBufferEntry',
                'memRenamingBlocked', 'foldedInputs', 'forwardFails', 'latReducedDueToFastPtrChasing', 'readyForDispatch', 'dispatched', 'executed',
                 'failSerial', 'oldDests', 'waitStore', 'partialStore', 'waitExtra', 'forwardsEarly', 'blockingStore', 'byteStores', 'blockedLoadFinished')
   idx_iter = count()

   def __init__(self, prop, instrI):
      self.idx = next(self.idx_iter)
      self.prop: UopProperties = prop
      self.instrI: InstrInstance = instrI
      self.fusedUop: Optional[FusedUop] = None # fused-domain uop that contains this uop
      self.actualPort = None
      self.eliminated = False
      self.renamedInputOperands: List[RenamedOperand] = []
      self.renamedOutputOperands: List[RenamedOperand] = []
      self.storeBufferEntry = None
      self.memRenamingBlocked = False # see MicroArchConfig.memRenamingWidths
      self.foldedInputs = None # renamed input operands that the instruction gets later (MicroArchConfig.foldedShiftDelay)
      self.forwardFails = False # the load is wider than the store it reads from
      self.failSerial = None # MicroArchConfig.storeForwardFailInterval: [ready cycle of the previous failing load, interval]
      self.latReducedDueToFastPtrChasing = False
      self.oldDests = () # renamed operands with the old values of the vector registers that the uop writes (MicroArchConfig.vecBypassCosts)
      # MicroArchConfig.storeForwardFailCommit: the store that the load waits for, the store that has its first bytes (storeForwardPartialDelay), and the
      # additional cycles because of other loads that waited for the store (None: not known yet)
      self.waitStore = None
      self.partialStore = None
      self.waitExtra = None
      self.forwardsEarly = False # MicroArchConfig.storeForwardEarly
      # MicroArchConfig.storeWriteBuffer: the store that the load waits for, for each byte of the load the youngest store that wrote it (or None), and the
      # cycle in which the load is finished
      self.blockingStore = None
      self.byteStores = None
      self.blockedLoadFinished = None
      self.readyForDispatch = None
      self.dispatched = None
      self.executed = None

   def getUnfusedUops(self):
      return [self]

   def __str__(self):
      return 'Uop(idx: {}, rnd: {}, p: {})'.format(self.idx, self.instrI.rnd, self.actualPort)


class FusedUop:
   __slots__ = ('__uops', 'laminatedUop', 'issued', 'retired', 'retireIdx')

   def __init__(self, uops: List[Uop]):
      self.__uops = uops
      for uop in uops:
         uop.fusedUop = self
      self.laminatedUop: Optional[LaminatedUop] = None # laminated-domain uop that contains this
      self.issued = None # cycle in which this uop was issued
      self.retired = None # cycle in which this uop was retired
      self.retireIdx = None # how many other uops were already retired in the same cycle

   def getUnfusedUops(self):
      return self.__uops


class LaminatedUop:
   __slots__ = ('__fusedUops', '__unfusedUops', 'addedToIDQ', 'uopSource')

   def __init__(self, fusedUops: List[FusedUop]):
      self.__fusedUops = fusedUops
      for fUop in fusedUops:
         fUop.laminatedUop = self
      self.__unfusedUops = [uop for fusedUop in fusedUops for uop in fusedUop.getUnfusedUops()] # the lists are not changed later
      self.addedToIDQ = None # cycle in which this uop was added to the IDQ
      self.uopSource = None # MITE, DSB, MS, LSD, or SE

   def getFusedUops(self):
      return self.__fusedUops

   def getUnfusedUops(self):
      return self.__unfusedUops


class StackSyncUop(Uop):
   __slots__ = ()

   def __init__(self, instrI, uArchConfig):
      inOp = RegOperand('RSP')
      outOp = RegOperand('RSP')
      prop = UopProperties(instrI.instr, ALUPorts[uArchConfig.name], [inOp], [outOp], {outOp: 1}, isFirstUopOfInstr=True)
      Uop.__init__(self, prop, instrI)


class StoreBufferEntry:
   __slots__ = ('abstractAddress', 'uops', 'addressReadyCycle', 'dataReadyCycle', 'width', 'renamable', 'seq', 'offset', 'replaced',
                 'written', 'nWaitingLoads', 'foldedData', 'entered', 'left', 'run')

   def __init__(self, abstractAddress):
      self.abstractAddress = abstractAddress # (base, index, scale, disp)
      self.uops = [] # uops that write to this entry
      self.addressReadyCycle = None
      self.dataReadyCycle = None
      self.width = None # width of the store (bits)
      self.renamable = True # see MicroArchConfig.memRenamingWidths
      self.seq = 0 # order of the stores (MicroArchConfig.storeForwardOverlap)
      # MicroArchConfig.storeForwardFailCommit
      self.offset = None # canonical address: offset
      self.replaced = None # the previous wider store to the same canonical address
      self.written = None # cycle in which the store is written to the cache
      self.nWaitingLoads = 0
      self.foldedData = False # MicroArchConfig.memRenamingFoldedOnlyMov: the renamer computed the value
      # MicroArchConfig.storeWriteBuffer (see WriteBuffer)
      self.entered = None # cycle in which the store enters the write buffer
      self.left = None # cycle in which it leaves
      self.run = None

class WriteBufferRun:
   __slots__ = ('idx', 'terms', 'low', 'high', 'bytes', 'start', 'wasPartial')

   def __init__(self, idx, terms, start):
      self.idx = idx
      self.terms = terms
      self.low = self.high = None # first byte, and the one after the last (known offsets of the address)
      self.bytes = set()
      self.start = start # cycle in which its first store leaves
      self.wasPartial = False # whether it was partial when a later store entered as the first one of its cycle

   def isPartial(self, unit):
      # whether the run has written some, but not all bytes of a unit
      return any(n < unit for n in Counter(b // unit for b in self.bytes).values())


class WriteBuffer:
   """The way of the stores into the cache after they have retired (see MicroArchConfig.storeWriteBuffer): stores enter in program order, at most two per
   cycle; consecutive stores to one block form a run, and one run, or two stores of a run, leave per cycle. The cycles are known when a store retires."""
   def __init__(self, params):
      self.block, self.unit, self.nEntries, self.latency, self.repeat, self.partial, self.visible, self.linger = params
      self.last = None # the last store
      self.mayEnterWithLast = False # whether the last one is the first store of its cycle, did not wait for an entry, and is not as wide as a block
      self.leftAlone = False # whether the last one leaves without another store
      self.leaving = deque(maxlen=self.nEntries) # cycles in which the last stores leave
      self.runs = []

   @staticmethod
   def getAddress(store):
      # (address without the known offsets, or None; sum of the offsets), from the operand-by-operand comparison
      if store.abstractAddress is None:
         return None, 0
      base, index, scale, disp = store.abstractAddress
      return ((base.base if (base is not None) else None, index.base if (index is not None) else None, scale or None),
              (disp or 0) + (base.offset if (base is not None) else 0) + (index.offset * (scale or 1) if (index is not None) else 0))

   def distanceInBlock(self, run, store):
      # the store's offset (as those of the run), or None if the run and the store together do not fit in one block
      terms, offset = self.getAddress(store)
      if (terms is None) or (run.terms != terms):
         return None
      return offset if (max(run.high, offset + (store.width or 0) // 8) - min(run.low, offset) <= self.block) else None

   def enter(self, store, clock):
      isWide = (store.width or 0) >= 8 * self.block
      isFirst = True
      waits = False
      if (self.last is None) or (clock > self.last.entered):
         entered = clock
      elif self.mayEnterWithLast and (not isWide):
         entered = self.last.entered
         isFirst = False
      else:
         entered = self.last.entered + 1
      if isFirst and (len(self.leaving) == self.nEntries) and (entered <= self.leaving[0]):
         entered = self.leaving[0] + 1
         waits = True
      store.entered = entered
      self.mayEnterWithLast = isFirst and (not waits) and (not isWide)

      written = False # whether no store can join the last run any more
      if self.runs:
         run = self.runs[-1]
         run.wasPartial = run.wasPartial or (isFirst and run.isPartial(self.unit))
         written = run.wasPartial and (entered >= run.start + 2)

      last = self.last
      run = offset = None
      if (last is not None) and (not isWide) and (last.left >= entered - 1) and (not written):
         offset = self.distanceInBlock(self.runs[-1], store)
         if offset is not None:
            run = self.runs[-1]
      if (run is not None) and self.leftAlone and (last.left >= entered):
         store.left = last.left
         self.leftAlone = False
      else:
         store.left = entered if (last is None) else max(entered, last.left + 1)
         self.leftAlone = True
      if run is None:
         run = WriteBufferRun(len(self.runs), self.getAddress(store)[0], store.left)
         if (not isWide) and self.runs:
            oldRun = self.runs[-1]
            if written and (entered < oldRun.start + self.linger):
               offset = self.distanceInBlock(oldRun, store)
               if offset is not None:
                  run.low, run.high, run.bytes = oldRun.low, oldRun.high, set(oldRun.bytes)
         if offset is None:
            offset = self.getAddress(store)[1]
         self.runs.append(run)
      end = offset + (store.width or 0) // 8
      run.low = offset if (run.low is None) else min(run.low, offset)
      run.high = end if (run.high is None) else max(run.high, end)
      run.bytes.update(range(offset, end))
      store.run = run
      self.last = store
      self.leaving.append(store.left)

   def getCycleInCache(self, run, left):
      # the cycle in which the stores of a run that leave up to the given cycle are in the cache: after those of partial runs, which take longer
      return max([left] + [r.start + self.partial + run.idx - r.idx for r in self.runs[max(0, run.idx - 10):run.idx + 1] if r.isPartial(self.unit)])

   def getReadyCycle(self, uop, lat):
      # when the value of a blocked load with this latency is ready, without the time for other loads (None: the store has not entered yet), and whether
      # the load waited
      entered = uop.blockingStore.entered
      if uop.dispatched >= entered + self.visible:
         return uop.dispatched + lat, False
      ready = max(entered + self.latency, uop.dispatched + lat + self.repeat)
      read = entered + 1
      left = {} # run -> the cycle in which the last store that the load needs leaves
      stores = [s if ((s is not None) and (s.entered is not None) and (s.entered >= uop.fusedUop.issued - 32)) else None for s in uop.byteStores]
      for s in stores:
         if s is not None:
            left[s.run] = max(left.get(s.run, 0), s.left)
      inCache = {run: self.getCycleInCache(run, l) for run, l in left.items()}
      for _ in range(8):
         inBuffer = [(s is not None) and (inCache[s.run] > read) for s in stores]
         if all(inBuffer) or (not any(inBuffer)):
            break
         read += self.repeat
         ready += self.repeat
      return ready, True


class RenamedOperand:
   __slots__ = ('nonRenamedOperand', 'uop', '__ready')

   def __init__(self, nonRenamedOperand=None, uop=None, ready=None):
      self.nonRenamedOperand = nonRenamedOperand
      self.uop = uop # uop that writes this operand
      self.__ready = ready # cycle in which operand becomes ready

   def getReadyCycle(self):
      if self.__ready is not None:
         return self.__ready

      if self.uop.prop.isLoadUop and (self.uop.storeBufferEntry is not None) and self.uop.prop.instr.memRenaming and (not self.uop.memRenamingBlocked):
         # Memory renaming (see MicroArchConfig.memoryRenaming): a load from an address that was just written with the same addressing
         # expression gets its value directly from the register that was stored.
         readyCycles = [op.getReadyCycle() for u in self.uop.storeBufferEntry.uops if u.prop.isStoreDataUop for op in u.renamedInputOperands]
         if any((r is None) for r in readyCycles):
            return None
         self.__ready = max(readyCycles + [self.uop.fusedUop.issued or 0])
         return self.__ready

      if (self.uop.dispatched is None) or (self.uop.blockingStore is not None):
         return None # (for a blocked load, see Scheduler.finishBlockedLoad)

      lat = self.uop.prop.latencies.get(self.nonRenamedOperand, 1)
      if self.uop.latReducedDueToFastPtrChasing:
         lat -= 1

      if (self.uop.waitStore is not None) or (self.uop.partialStore is not None):
         self.__ready = self.__getReadyCycleOfBlockedLoad(lat)
      elif self.uop.prop.isLoadUop and (self.uop.storeBufferEntry is not None):
         sb = self.uop.storeBufferEntry
         if (sb.addressReadyCycle is None) or (sb.dataReadyCycle is None):
            return None
         memReady = max(sb.addressReadyCycle, sb.dataReadyCycle) + self.uop.prop.forwardDelay # ToDo
         if self.uop.forwardFails:
            memReady += self.uop.prop.forwardFailDelay
         elif self.uop.forwardsEarly:
            memReady -= 1
         if sb.width == 256:
            memReady += self.uop.prop.wideForwardDelay
         self.__ready = max(self.uop.dispatched + lat, memReady)
         fs = self.uop.failSerial
         if fs is not None:
            if fs[0] is not None:
               self.__ready = max(self.__ready, fs[0] + fs[1])
            fs[0] = self.__ready
      else:
         self.__ready = self.uop.dispatched + lat

      return self.__ready

   def setReadyCycle(self, ready):
      self.__ready = ready

   def __getReadyCycleOfBlockedLoad(self, lat):
      # MicroArchConfig.storeForwardFailCommit
      uop = self.uop
      visible, latency, repeat, maxLoads, partialDelay = uop.prop.failCommit
      ready = uop.dispatched + lat
      if uop.partialStore is not None:
         sb = uop.partialStore
         if (sb.addressReadyCycle is None) or (sb.dataReadyCycle is None):
            return None
         ready = max(ready, max(sb.addressReadyCycle, sb.dataReadyCycle) + uop.prop.forwardDelay + partialDelay)
      sb = uop.waitStore
      if sb is not None:
         if (sb.written is None) or (sb.dataReadyCycle is None):
            return None
         if uop.dispatched < sb.written + visible:
            if uop.waitExtra is None:
               uop.waitExtra = repeat if (maxLoads and sb.nWaitingLoads >= maxLoads) else 0
               sb.nWaitingLoads += 1
            ready = uop.waitExtra + max(ready, sb.written + latency, uop.dispatched + lat + repeat,
                                        sb.dataReadyCycle + uop.prop.forwardDelay + uop.prop.forwardFailDelay)
      return ready


class DelayedOperand:
   # the value of another renamed operand, some cycles later (MicroArchConfig.foldedFlagDelay)
   __slots__ = ('nonRenamedOperand', 'uop', 'source', 'delay')

   def __init__(self, nonRenamedOperand, source, delay):
      self.nonRenamedOperand = nonRenamedOperand
      self.uop = source.uop # the uop that has to be executed first
      self.source = source
      self.delay = delay

   def getReadyCycle(self):
      ready = self.source.getReadyCycle()
      return None if (ready is None) else (ready + self.delay)


RenameDictEntry = namedtuple('RenameDictEntry', ['renamedOp', 'renamedByElim32BitMove'])
FP_PORTS = 'klmnop' # AMD: the ports of the vector units (vecRegMap, queueBinding)
GPR_TO_VEC_RE = re.compile(r'^V?(MOVD|MOVQ|PINSR[BWDQ]|CVTSI2S[SD])[ _]') # see MicroArchConfig.queueBinding
ROTATE_CARRY_RMW_RE = re.compile(r'^(RCL|RCR)[ _]') # see MicroArchConfig.rotateCarryRMWForwardDelay
FOLDED_SHIFT_RE = re.compile(r'^(SHL|SHR|SAR|SAL|ROL|ROR|SHLX|SHRX|SARX|RORX)[ _]')

# the additional latency of an instruction for a register whose value was computed by the renamer (MicroArchConfig.foldedShiftDelay)
FAST_ADD_RE = re.compile(r'^V?(ADD|SUB)(PS|PD|SS|SD)[ _]') # see MicroArchConfig.fastAddBypassDelay

AES_RE = re.compile(r'^V?AES(ENC|DEC)(LAST)?[ _]') # see MicroArchConfig.aesBypassDelay

def isAES(instrStr):
   return AES_RE.match(instrStr) is not None

BLENDV_RE = re.compile(r'^V(BLENDVP[SD]|PBLENDVB)[ _]') # see MicroArchConfig.vecBypassCosts

def isVecOp(instrStr):
   return ('XMM' in instrStr) or ('YMM' in instrStr) or ('ZMM' in instrStr)

def swapsRegisters(instr):
   # XCHG of two registers without uops: done by the renamer
   return (not instr.uops) and instr.instrStr.startswith('XCHG') and (len(instr.outputRegOperands) == 2)

ROUND_RE = re.compile(r'^V?ROUND')
BYPASS_CLASSES = ( # the first match decides; see MicroArchConfig.clusterBypassDelay
   (re.compile(r'V?(PMUL|PMADD)'), 'IMUL'),
   (re.compile(r'V?(FN?MADD|FN?MSUB|CVTDQ2PS|CVTT?PS2DQ)'), 'FMUL'),
   (re.compile(r'V?(MUL|MAX|MIN|CMP|DIV|R?SQRT|RCP|ROUND)[^ _]*[PS][SD][ _]'), 'FMUL'),
   (re.compile(r'VP?BLENDV'), 'INT'),
   (re.compile(r'V?((AND|OR|XOR|BLEND)[^ _]*[PS][SD]|PBLENDD|PBLENDVB)[ _]'), 'LOGIC'),
   (re.compile(r'V?MOVS[SD]_?[^ ]* \(XMM, XMM(, XMM)?\)'), 'LOGIC'),
   (re.compile(r'V?(PSLLDQ|PSRLDQ|PCMPGTQ)[ _]'), None),
   (re.compile(r'V?(PAND|POR|PXOR|PADD|PSUB|PCMPEQ|PCMPGT|PMIN|PMAX|PAVG|PABS|PSLL|PSRL|PSRA|PSIGN|PSADBW)'), 'INT'),
   (re.compile(r'V?MOVQ_?[^ ]* \(XMM, XMM\)'), 'INT'))
bypassClasses = {}

def bypassClass(instrStr):
   if instrStr not in bypassClasses:
      cls = None
      if ('XMM' in instrStr) or ('YMM' in instrStr):
         cls = 'AES' if isAES(instrStr) else next((c for r, c in BYPASS_CLASSES if r.match(instrStr)), None)
      bypassClasses[instrStr] = cls
   return bypassClasses[instrStr]

def crossesClusters(producer, reader):
   # MicroArchConfig.clusterBypassDelay
   p = bypassClass(producer.prop.instr.instrStr)
   r = bypassClass(reader.prop.instr.instrStr)
   if p in ('IMUL', 'FMUL'):
      return (r in ('INT', 'LOGIC', 'AES')) and (reader.actualPort in ('0', '1'))
   return (r == 'FMUL') and ((p == 'INT') or ((p == 'LOGIC') and (producer.actualPort in ('0', '1'))))

def isFastAdd(instrStr):
   return FAST_ADD_RE.match(instrStr) is not None

def getFoldedInputDelay(prop: UopProperties, uArchConfig: MicroArchConfig):
   if prop.isStoreDataUop:
      return uArchConfig.foldedStoreDataDelay
   if prop.isLoadUop or prop.isStoreAddressUop:
      return 0 # an address is never late
   instrStr = prop.instr.instrStr
   if FOLDED_SHIFT_RE.match(instrStr) or (uArchConfig.foldedDelayInstrs and instrStr[instrStr.startswith('V'):].startswith(uArchConfig.foldedDelayInstrs)):
      return uArchConfig.foldedShiftDelay
   return 0

PARTIAL_FORWARD_EXCLUDED_RE = re.compile(r'^(MOVSX|F|K)') # see takesFirstBytesFromStore

def takesFirstBytesFromStore(instrStr, storeWidth):
   # MicroArchConfig.storeForwardPartialDelay
   width = memWidth(instrStr)
   if 'MM' in instrStr:
      return (width == 128) and (storeWidth >= 32) and ('YMM' not in instrStr) and ('ZMM' not in instrStr) and isVecOp(instrStr)
   return (width in (16, 32, 64)) and (PARTIAL_FORWARD_EXCLUDED_RE.match(instrStr) is None)

def forwardsEarly(load, store):
   # MicroArchConfig.storeForwardEarly
   if load.outputMemOperands:
      return False
   if not isVecOp(load.instrStr):
      return not load.instrStr.startswith('MOVSX')
   return ('YMM' not in load.instrStr) and ('ZMM' not in load.instrStr) and (load.uops == 1) and (not isVecOp(store.instrStr))

FOLDED_STORE_RE = re.compile(r'^(MOV|PUSH)[ _]') # see MicroArchConfig.memRenamingFoldedOnlyMov
FOLDED_LOAD_RE = re.compile(r'^(MOV|MOVBE|POP)[ _]')

class Renamer:
   def __init__(self, IDQ, reorderBuffer, uArchConfig: MicroArchConfig, initPolicy, instructions):
      self.IDQ = IDQ
      self.reorderBuffer = reorderBuffer
      self.uArchConfig = uArchConfig
      self.absValGen = AbstractValueGenerator(initPolicy, uArchConfig.loadValueNumbering)
      # MicroArchConfig.canonicalAddresses
      self.canonicalAddr = CanonicalAddresses(initPolicy, uArchConfig.loadValueNumbering) if uArchConfig.canonicalAddresses else None
      self.canonicalStores = {} # terms of the address -> {offset: most recent store there}
      # MicroArchConfig.storeForwardAppend
      self.append = AppendRule(instructions) if (uArchConfig.storeForwardAppend and self.canonicalAddr) else None
      self.appendAddresses = {} # load -> its latest address; removed when a store of a pair writes there
      self.appendLoads = set() # loads with which a store has completed a pair
      self.streamStores = {} # stream -> (whether it counts as completing a pair, address, entry) of its last store
      self.latestStores = {} # properties of a store-address uop -> its latest store (MicroArchConfig.memRenamingLatestStore)

      self.renameDict = {}
      self.issueSlots = []
      self.microcodeInstrI = None # the last microcoded instruction
      self.microcodeCycles = 0 # remaining cycles of the last microcoded instruction (MicroArchConfig.microcodeDispatch)
      self.microcodeSlots = 0 # slots that it takes in the next group that is not empty

      # renamed operands written by current instr.
      self.curInstrRndRenameDict = {}
      self.curInstrPseudoOpDict = {}

      self.nGPRMoveElimInCycle = {}
      self.multiUseGPRDict = {}
      self.multiUseGPRDictUseInCycle = {}

      self.nSIMDMoveElimInCycle = {}
      self.multiUseSIMDDict = {}
      self.multiUseSIMDDictUseInCycle = {}

      self.renamerActiveCycle = 0

      self.curStoreBufferEntry = None
      self.storeBufferEntryDict = {}
      self.storeBufferByBase = {} # (base, index, scale) -> {displacement: entry} (MicroArchConfig.storeForwardOverlap)
      self.storeSeq = 0
      self.failSerial = [None, uArchConfig.storeForwardFailInterval]
      self.foldedWidth = {} # register -> width of the operation if its value was computed by the renamer (renameImmediateFolding)
      self.curInstrFoldedWidth = {}

      self.lastRegMergeIssued = None # last uop for which register merge uops were issued

   def cycle(self, freeLoadQueueEntries=None):
      self.issueSlots = [] # for each of renamerUops: its slot in the dispatch group
      self.renamerActiveCycle += 1

      renamerUops = []
      nEntries = 0 # entries of the IDQ that are issued in this cycle
      nUnlaminated = 0 # those with several fused uops
      nMemOps = 0 # MicroArchConfig.memOpsPerGroup
      nExtraSlots = self.microcodeSlots # MicroArchConfig.twoSlotIndexedMem
      microcoded = None # MicroArchConfig.microcodeDispatch: the microcoded instruction that starts in this cycle
      hasMicrocode = False # whether the group has uops of a microcoded instruction
      for lamUop in self.IDQ:
         firstUnfusedUop = lamUop.getUnfusedUops()[0]
         regMergeProps = firstUnfusedUop.prop.instr.regMergeUopPropertiesList
         if firstUnfusedUop.prop.isFirstUopOfInstr and regMergeProps:
            if renamerUops:
               break
            if self.lastRegMergeIssued != firstUnfusedUop:
               for mergeProp in regMergeProps:
                  mergeUop = FusedUop([Uop(mergeProp, firstUnfusedUop.instrI)])
                  renamerUops.append(mergeUop)
                  firstUnfusedUop.instrI.regMergeUops.append(LaminatedUop([mergeUop]))
               self.lastRegMergeIssued = firstUnfusedUop
               break

         if firstUnfusedUop.prop.isFirstUopOfInstr and firstUnfusedUop.prop.instr.isSerializingInstr and not self.reorderBuffer.allUopsCompleted():
            break
         fusedUops = lamUop.getFusedUops()
         extraSlots = 0
         if (firstUnfusedUop.instrI is not self.microcodeInstrI) and (firstUnfusedUop.instrI is not microcoded):
            if self.microcodeCycles or hasMicrocode:
               break
            if firstUnfusedUop.prop.instr.microcodeDispatch and not isinstance(firstUnfusedUop, StackSyncUop):
               if renamerUops:
                  break
               microcoded = firstUnfusedUop.instrI
               nExtraSlots = 0
         if firstUnfusedUop.prop.isFirstUopOfInstr and not isinstance(firstUnfusedUop, StackSyncUop):
            extraSlots = firstUnfusedUop.prop.instr.nExtraIssueSlots
         if len(renamerUops) + nExtraSlots + len(fusedUops) + extraSlots > self.uArchConfig.issueWidth:
            break
         if len(fusedUops) > 1:
            if self.uArchConfig.unlaminatedPerCycle and (nUnlaminated >= self.uArchConfig.unlaminatedPerCycle):
               break # MicroArchConfig.unlaminatedPerCycle
            nUnlaminated += 1
         if self.uArchConfig.unlaminatedStartEntries and (len(fusedUops) > 1) and (nEntries >= self.uArchConfig.unlaminatedStartEntries):
            break # MicroArchConfig.unlaminatedStartEntries
         if self.uArchConfig.memOpsPerGroup:
            n = sum(any((p in self.uArchConfig.loadPorts) for p in (uop.prop.possiblePorts or ())) for uop in lamUop.getUnfusedUops())
            if n and nMemOps and (nMemOps + n > self.uArchConfig.memOpsPerGroup):
               break
            nMemOps += n
         nEntries += 1
         hasMicrocode = hasMicrocode or bool(firstUnfusedUop.prop.instr.microcodeDispatch and not isinstance(firstUnfusedUop, StackSyncUop))
         self.issueSlots.extend(range(len(renamerUops) + nExtraSlots, len(renamerUops) + nExtraSlots + len(fusedUops)))
         nExtraSlots += extraSlots
         renamerUops.extend(fusedUops)
      nLoads = sum(uop.prop.isLoadUop for fusedUop in renamerUops for uop in fusedUop.getUnfusedUops())
      if (freeLoadQueueEntries is not None) and nLoads and (freeLoadQueueEntries < nLoads):
         self.renamerActiveCycle -= 1
         return [] # MicroArchConfig.loadQueueSize
      if microcoded and hasMicrocode:
         self.microcodeInstrI = microcoded
         self.microcodeCycles, self.microcodeSlots = microcoded.instr.microcodeDispatch
      if self.microcodeCycles:
         self.microcodeCycles -= 1
      elif renamerUops:
         self.microcodeSlots = 0
      for _ in range(nEntries):
         self.IDQ.popleft()

      nGPRMoveElim = 0
      nSIMDMoveElim = 0

      notEliminated = self.narrowMovesOfFoldedValues(renamerUops) if self.uArchConfig.foldedNarrowMoveExecutes else ()

      for slot, fusedUop in enumerate(renamerUops):
         if slot in self.uArchConfig.moveElimBlockedSlots:
            continue # MicroArchConfig.moveElimBlockedSlots
         for uop in fusedUop.getUnfusedUops():
            if uop in notEliminated:
               continue
            if uop.prop.instr.mayBeEliminated and (not uop.prop.isRegMergeUop) and (not isinstance(uop, StackSyncUop)):
               canonicalInpReg = getCanonicalReg(uop.prop.instr.inputRegOperands[0].reg)

               if (canonicalInpReg in GPRegs):
                  if self.uArchConfig.moveEliminationGPRSlots == 'unlimited':
                     nGPRMoveElimPossible = 1
                  else:
                     nGPRMoveElimPossible = (self.uArchConfig.moveEliminationGPRSlots - nGPRMoveElim
                           - sum(self.nGPRMoveElimInCycle.get(self.renamerActiveCycle - i, 0) for i in range(1, self.uArchConfig.moveEliminationPipelineLength))
                           - self.multiUseGPRDictUseInCycle.get(self.renamerActiveCycle - self.uArchConfig.moveEliminationPipelineLength, 0))
                  if nGPRMoveElimPossible > 0:
                     uop.eliminated = True
                     nGPRMoveElim += 1
               elif ('MM' in canonicalInpReg):
                  if self.uArchConfig.moveEliminationSIMDSlots == 'unlimited':
                     nSIMDMoveElimPossible = 1
                  else:
                     nSIMDMoveElimPossible = (self.uArchConfig.moveEliminationSIMDSlots - nSIMDMoveElim
                           - sum(self.nSIMDMoveElimInCycle.get(self.renamerActiveCycle - i, 0) for i in range(1, self.uArchConfig.moveEliminationPipelineLength))
                           - self.multiUseSIMDDictUseInCycle.get(self.renamerActiveCycle - self.uArchConfig.moveEliminationPipelineLength, 0))
                  if nSIMDMoveElimPossible > 0:
                     uop.eliminated = True
                     nSIMDMoveElim += 1

      if (nGPRMoveElim == 0) and (not self.uArchConfig.moveEliminationGPRAllAliasesMustBeOverwritten):
         for k, v in list(self.multiUseGPRDict.items()):
            if len(v) <= 1:
               del self.multiUseGPRDict[k]
      if nSIMDMoveElim == 0:
         for k, v in list(self.multiUseSIMDDict.items()):
            if len(v) <= 1:
               del self.multiUseSIMDDict[k]

      for fusedUop in renamerUops:
         for uop in fusedUop.getUnfusedUops():
            if uop.eliminated:
               is32BitMove = (getRegSize(uop.prop.instr.outputRegOperands[0].reg) == 32)
               canonicalInpReg = getCanonicalReg(uop.prop.instr.inputRegOperands[0].reg)
               canonicalOutReg = getCanonicalReg(uop.prop.instr.outputRegOperands[0].reg)

               if (canonicalInpReg in GPRegs):
                  curMultiUseDict = self.multiUseGPRDict
               else:
                  curMultiUseDict = self.multiUseSIMDDict

               entry = self.renameDict.setdefault(canonicalInpReg, RenameDictEntry(RenamedOperand(ready=-1), False))
               self.curInstrRndRenameDict[canonicalOutReg] = RenameDictEntry(entry.renamedOp, is32BitMove)
               if canonicalInpReg in self.foldedWidth:
                  self.curInstrFoldedWidth[canonicalOutReg] = self.foldedWidth[canonicalInpReg]
               if not entry.renamedOp in curMultiUseDict:
                  curMultiUseDict[entry.renamedOp] = set()
               curMultiUseDict[entry.renamedOp].update([canonicalInpReg, canonicalOutReg])

               key = self.getRenameDictKey(uop.prop.instr.outputRegOperands[0])
               self.absValGen.setAbstractValueForCurInstr(key, uop.prop.instr)
            else:
               if uop.prop.instr.uops or isinstance(uop, StackSyncUop):
                  if uop.prop.isStoreAddressUop:
                     key = self.getStoreBufferKey(uop.prop.memAddr, uop.prop.instr)
                     self.curStoreBufferEntry = StoreBufferEntry(key)
                     self.storeBufferEntryDict[key] = self.curStoreBufferEntry
                     sbe = self.curStoreBufferEntry
                     if (self.uArchConfig.storeForwardOverlap or self.canonicalAddr or self.uArchConfig.memRenamingRulesForAll) and key is not None:
                        self.storeSeq += 1
                        sbe.seq = self.storeSeq
                        self.latestStores[uop.prop] = sbe
                     if self.uArchConfig.storeForwardOverlap and key is not None:
                        self.storeBufferByBase.setdefault(key[:3], {})[key[3] or 0] = sbe
                     sbe.width = accessWidth(uop.prop.instr)
                     self.absValGen.recordStore(key, uop.prop.instr)
                     if self.canonicalAddr and key is not None:
                        address = self.canonicalAddr.getAddress(uop.prop.memAddr, uop.prop.instr, True)
                        stores = self.canonicalStores.setdefault(address[0], {})
                        sbe.offset = address[1]
                        sbe.replaced = stores.get(address[1])
                        while (sbe.replaced is not None) and ((sbe.replaced.width or 0) <= (sbe.width or 0)):
                           sbe.replaced = sbe.replaced.replaced # (this store wrote all bytes of that one)
                        stores[address[1]] = sbe
                        self.canonicalAddr.recordStore(address, uop.prop.instr)
                        if self.append and self.append.loadsOfStore:
                           self.recordAppendStore(id(uop.prop.memAddr), address, sbe)
                     if self.uArchConfig.memRenamingWidths and ((sbe.width not in self.uArchConfig.memRenamingWidths) or uop.prop.instr.instrStr.startswith('CALL')):
                        sbe.renamable = False
                     if self.uArchConfig.memRenamingFoldedOnlyMov and FOLDED_STORE_RE.match(uop.prop.instr.instrStr):
                        sbe.foldedData = any((getCanonicalReg(op.reg) in self.foldedWidth) for op in uop.prop.instr.inputRegOperands)
                     if self.uArchConfig.memRenamingNotFromVector and isVecOp(uop.prop.instr.instrStr):
                        sbe.renamable = False
                     if self.uArchConfig.memRenamingFoldedCheck and sbe.width:
                        if any(self.foldedWidth.get(getCanonicalReg(op.reg), 0) > sbe.width for op in uop.prop.instr.inputRegOperands):
                           sbe.renamable = False
                  if uop.prop.isStoreAddressUop or uop.prop.isStoreDataUop:
                     uop.storeBufferEntry = self.curStoreBufferEntry
                     self.curStoreBufferEntry.uops.append(uop)
                  # A load uop can have no address: the port data of some instructions without a memory input operand has a load port
                  # (e.g., PCMPESTRI with register operands on SNB/IVB, OUT, INS). Such a uop reads no store and gets no fast pointer
                  # chasing (it keeps the defaults of Uop).
                  if uop.prop.isLoadUop and (uop.prop.memAddr is not None):
                     key = self.getStoreBufferKey(uop.prop.memAddr, uop.prop.instr)
                     baseReg = uop.prop.memAddr.get('base')
                     baseEntry = self.renameDict.get(getCanonicalReg(baseReg)) if baseReg else None
                     baseInstr = baseEntry.renamedOp.uop.prop.instr if (baseEntry and baseEntry.renamedOp.uop) else None
                     indexReg = uop.prop.memAddr.get('index')
                     indexEntry = self.renameDict.get(getCanonicalReg(indexReg)) if indexReg else None
                     indexInstr = indexEntry.renamedOp.uop.prop.instr if (indexEntry and indexEntry.renamedOp.uop) else None
                     uop.latReducedDueToFastPtrChasing = latReducedDueToFastPtrChasing(self.uArchConfig, uop.prop.memAddr, baseInstr, indexInstr,
                                                                                       (baseEntry and baseEntry.renamedByElim32BitMove))
                     uop.storeBufferEntry = self.storeBufferEntryDict.get(key, None)
                     sbe = uop.storeBufferEntry
                     overlapOffset = 0
                     if self.uArchConfig.storeForwardOverlap and key is not None:
                        # the most recent store whose bytes contain the load's first byte (MicroArchConfig.storeForwardOverlap)
                        d = key[3] or 0
                        for ds, e in self.storeBufferByBase.get(key[:3], {}).items():
                           if e.width and ds < d < ds + e.width // 8 and (sbe is None or e.seq > sbe.seq):
                              sbe, overlapOffset = e, d - ds
                        uop.storeBufferEntry = sbe
                     canonicalOnly = False
                     if self.canonicalAddr and key is not None:
                        sbe, overlapOffset, canonicalOnly = self.findCanonicalStore(uop, sbe, overlapOffset)
                        uop.storeBufferEntry = sbe
                     isAppend = False
                     if self.append and self.append.loadsOfStore and (key is not None):
                        self.appendAddresses[id(uop.prop.memAddr)] = self.canonicalAddr.getAddress(uop.prop.memAddr, uop.prop.instr, False)
                     if (sbe is None) and (key is not None) and (id(uop.prop.memAddr) in self.appendLoads):
                        # MicroArchConfig.storeForwardAppend
                        store = self.streamStores.get(self.append.streams[id(uop.prop.memAddr)])
                        if store and store[0] and (store[1][0] != self.appendAddresses[id(uop.prop.memAddr)][0]):
                           sbe, isAppend, overlapOffset = store[2], True, 1 # the distance is unknown, but not 0: a load as wide as the store reaches past it
                           uop.storeBufferEntry = sbe
                     if (sbe is not None) and sbe.width and (accessWidth(uop.prop.instr) or 0) > sbe.width - 8 * overlapOffset:
                        uop.forwardFails = True
                     if uop.forwardFails and self.uArchConfig.storeForwardFailInterval and not self.uArchConfig.storeForwardFailCommit:
                        uop.failSerial = self.failSerial
                     if (sbe is not None) and self.uArchConfig.memRenamingWidths:
                        uop.memRenamingBlocked = (not sbe.renamable) or ((accessWidth(uop.prop.instr) or 0) > (sbe.width or 0)) or (overlapOffset > 0)
                     if (sbe is not None) and sbe.foldedData and not (FOLDED_LOAD_RE.match(uop.prop.instr.instrStr) and (accessWidth(uop.prop.instr) == 64)):
                        uop.memRenamingBlocked = True
                     if isAppend:
                        uop.memRenamingBlocked = True
                     elif (sbe is not None) and uop.prop.instr.memRenaming and (canonicalOnly or self.uArchConfig.memRenamingRulesForAll):
                        storeProp = sbe.uops[0].prop
                        if ((canonicalOnly and not self.uArchConfig.canonicalMatchRenamed)
                              or not mayBeMemRenamed(self.uArchConfig, uop.prop.instr, uop.prop.memAddr, storeProp.memAddr,
                                                     self.latestStores.get(storeProp) is sbe, self.storeSeq - sbe.seq)):
                           uop.memRenamingBlocked = True
                     if self.uArchConfig.storeForwardFailCommit and self.canonicalAddr and key is not None:
                        self.findBlockingStore(uop, sbe)
                        if self.uArchConfig.storeForwardWideCross and (not uop.forwardFails):
                           self.checkPiecesOfWideStore(uop, overlapOffset if (uop.storeBufferEntry is sbe) else None)
                        if isAppend and uop.forwardFails and (uop.storeBufferEntry is sbe):
                           uop.waitStore = sbe
                           uop.failSerial = None
                     if self.uArchConfig.storeForwardEarly and (uop.storeBufferEntry is not None) and (not isAppend):
                        uop.forwardsEarly = forwardsEarly(uop.prop.instr, uop.storeBufferEntry.uops[0].prop.instr)
                     if self.uArchConfig.storeWriteBuffer and self.canonicalAddr and key is not None:
                        self.findStoresOfBytes(uop, sbe, isAppend)

                  prop = uop.prop
                  if prop.renameKeys is None:
                     # computed once per UopProperties (the operand lists do not change during the simulation)
                     prop.renameKeys = ([(op, isinstance(op, PseudoOperand), self.getRenameDictKey(op)) for op in prop.inputOperands],
                                        [(op, isinstance(op, PseudoOperand), self.getRenameDictKey(op), isinstance(op, RegOperand))
                                         for op in prop.outputOperands])
                  inKeys, outKeys = prop.renameKeys
                  renameDict = self.renameDict
                  foldedDelay = getFoldedInputDelay(prop, self.uArchConfig) if (self.uArchConfig.renameImmediateFolding and not isinstance(uop, StackSyncUop)) else 0
                  for inpOp, isPseudo, key in inKeys:
                     if isPseudo:
                        renOp = self.curInstrPseudoOpDict[inpOp]
                     else:
                        entry = renameDict.get(key)
                        if entry is None:
                           entry = renameDict[key] = RenameDictEntry(RenamedOperand(ready=-1), False)
                        renOp = entry.renamedOp
                        if foldedDelay and (key in self.foldedWidth):
                           if uop.foldedInputs is None: uop.foldedInputs = []
                           uop.foldedInputs.append(renOp)
                     uop.renamedInputOperands.append(renOp)
                  for outOp, isPseudo, key, isReg in outKeys:
                     renOp = RenamedOperand(outOp, uop)
                     uop.renamedOutputOperands.append(renOp)
                     if self.uArchConfig.vecBypassCosts and isReg and (key in renameDict) and ('MM' in key):
                        uop.oldDests += (renameDict[key].renamedOp,)
                     if isPseudo:
                        self.curInstrPseudoOpDict[outOp] = renOp
                     else:
                        self.curInstrRndRenameDict[key] = RenameDictEntry(renOp, False)
                        if isReg:
                           self.absValGen.setAbstractValueForCurInstr(key, prop.instr)
               else:
                  # e.g., xor rax, rax
                  for op in uop.prop.instr.outputRegOperands:
                     foldedInputReg = uop.prop.instr.foldedInputReg
                     if foldedInputReg is not None:
                        # e.g., add rax, 1 on Golden Cove: the result is available as soon as the input is
                        entry = self.renameDict.setdefault(foldedInputReg, RenameDictEntry(RenamedOperand(ready=-1), False))
                        self.curInstrRndRenameDict[getCanonicalReg(op.reg)] = RenameDictEntry(entry.renamedOp, False)
                        self.curInstrFoldedWidth[getCanonicalReg(op.reg)] = getRegSize(op.reg)
                        # the register has a new value (e.g., add r9, 1 changes the address of [rax+r9*4])
                        self.absValGen.setAbstractValueForCurInstr(getCanonicalReg(op.reg), uop.prop.instr)
                        if self.uArchConfig.foldedFlagDelay:
                           for flagOp in uop.prop.instr.outputFlagOperands:
                              self.curInstrRndRenameDict[flagOp.flags] = RenameDictEntry(DelayedOperand(flagOp, entry.renamedOp, self.uArchConfig.foldedFlagDelay), False)
                        continue
                     if swapsRegisters(uop.prop.instr):
                        # XCHG on Zen 3: each register is ready when the other one was
                        other = next((o.reg for o in uop.prop.instr.outputRegOperands if getCanonicalReg(o.reg) != getCanonicalReg(op.reg)), op.reg)
                        entry = self.renameDict.setdefault(getCanonicalReg(other), RenameDictEntry(RenamedOperand(ready=-1), False))
                        self.curInstrRndRenameDict[getCanonicalReg(op.reg)] = RenameDictEntry(entry.renamedOp, False)
                        # (also for addresses: the value of the other one)
                        self.absValGen.setValueOfRegForCurInstr(getCanonicalReg(op.reg), other)
                        continue
                     self.curInstrRndRenameDict[getCanonicalReg(op.reg)] = RenameDictEntry(RenamedOperand(uop=uop, ready=-1), False)
                  if self.uArchConfig.idiomWritesFlags and (uop.prop.instr.foldedInputReg is None):
                     for op in uop.prop.instr.outputFlagOperands:
                        self.curInstrRndRenameDict[op.flags] = RenameDictEntry(RenamedOperand(uop=uop, ready=-1), False)

            if uop.prop.isLastUopOfInstr or uop.prop.isRegMergeUop or isinstance(uop, StackSyncUop):
               for key in self.curInstrRndRenameDict:
                  if key in self.renameDict:
                     prevRenOp = self.renameDict[key].renamedOp
                     if (not uop.eliminated) or (prevRenOp != self.curInstrRndRenameDict[key].renamedOp):
                        if (key in GPRegs) and (prevRenOp in self.multiUseGPRDict):
                           # discard: a register whose value was computed by the renamer (MicroArchConfig.renameImmediateFolding) shares the
                           # renamed operand of its input without being an alias created by move elimination
                           self.multiUseGPRDict[prevRenOp].discard(key)
                        elif (type(key) == str) and ('MM' in key) and (prevRenOp in self.multiUseSIMDDict):
                           if self.multiUseSIMDDict[prevRenOp]:
                              self.multiUseSIMDDict[prevRenOp].remove(key)

               for key in self.curInstrRndRenameDict:
                  if key in self.curInstrFoldedWidth:
                     self.foldedWidth[key] = self.curInstrFoldedWidth[key]
                  else:
                     self.foldedWidth.pop(key, None)
               self.curInstrFoldedWidth.clear()
               self.renameDict.update(self.curInstrRndRenameDict)
               self.absValGen.finishCurInstr()
               if self.canonicalAddr and uop.prop.isLastUopOfInstr and not (uop.prop.isRegMergeUop or isinstance(uop, StackSyncUop)):
                  self.canonicalAddr.finishInstr(uop.prop.instr)
               self.curInstrRndRenameDict.clear()
               self.curInstrPseudoOpDict.clear()

      self.nGPRMoveElimInCycle[self.renamerActiveCycle] = nGPRMoveElim
      self.nSIMDMoveElimInCycle[self.renamerActiveCycle] = nSIMDMoveElim

      for k, v in list(self.multiUseGPRDict.items()):
         if len(v) == 0:
            del self.multiUseGPRDict[k]
      if self.multiUseGPRDict:
         self.multiUseGPRDictUseInCycle[self.renamerActiveCycle] = len(self.multiUseGPRDict)

      for k, v in list(self.multiUseSIMDDict.items()):
         if len(v) == 0:
            del self.multiUseSIMDDict[k]
      if self.multiUseSIMDDict:
         self.multiUseSIMDDictUseInCycle[self.renamerActiveCycle] = len(self.multiUseSIMDDict)

      return renamerUops

   def narrowMovesOfFoldedValues(self, renamerUops):
      # MicroArchConfig.foldedNarrowMoveExecutes: the moves with a 32-bit destination among the uops of this cycle whose source the renamer computed
      moves = set()
      folded = set(self.foldedWidth)
      for fusedUop in renamerUops:
         for uop in fusedUop.getUnfusedUops():
            instr = uop.prop.instr
            if isinstance(uop, StackSyncUop):
               folded.discard('RSP') # the value comes from this uop
               continue
            if uop.prop.isRegMergeUop or (not uop.prop.isLastUopOfInstr):
               continue
            src = None if instr.macroFusedWithNextInstr else instr.foldedInputReg # (add + jnz is executed)
            if instr.mayBeEliminated:
               src = getCanonicalReg(instr.inputRegOperands[0].reg)
               if (src in folded) and (getRegSize(instr.outputRegOperands[0].reg) == 32):
                  moves.add(uop)
                  src = None
               elif src not in folded:
                  src = None
            for op in instr.outputRegOperands:
               if src is not None: folded.add(getCanonicalReg(op.reg))
               else: folded.discard(getCanonicalReg(op.reg))
      return moves

   def getRenameDictKey(self, op):
      if isinstance(op, RegOperand):
         return getCanonicalReg(op.reg)
      elif isinstance(op, FlagOperand):
         return op.flags
      else:
         return None

   def checkPiecesOfWideStore(self, uop, distance):
      # MicroArchConfig.storeForwardWideCross. distance: of the load from the first byte of its store (None: from the canonical addresses)
      store = uop.storeBufferEntry
      nBytes = (accessWidth(uop.prop.instr) or 0) // 8
      if (store is None) or (not nBytes) or ((store.width or 0) <= 64):
         return
      if distance is None:
         distance = (self.canonicalAddr.getAddress(uop.prop.memAddr, uop.prop.instr, False)[1] - store.offset) % CanonicalAddresses.M64
      piece = max(8, nBytes)
      if distance // piece != (distance + nBytes - 1) // piece:
         uop.waitStore = store
         uop.forwardFails = True
         uop.failSerial = None
         uop.memRenamingBlocked = True

   def recordAppendStore(self, operand, address, sbe):
      # MicroArchConfig.storeForwardAppend. A store completes the possible pairs whose load read last from its address; any other store leaves these
      # loads as they are. It does not count if the store before it in the stream does not count either and is at another offset of the same position.
      loads = set(b for b in self.append.loadsOfStore.get(operand, ()) if self.appendAddresses.get(b) == address)
      for b in loads:
         del self.appendAddresses[b]
      self.appendLoads |= loads
      stream = self.append.streams[operand]
      last = self.streamStores.get(stream)
      completes = bool(loads) and not (last and (not last[0]) and (last[1][0] == address[0]) and (last[1][1] != address[1]))
      self.streamStores[stream] = (completes, address, sbe)

   def findCanonicalStore(self, uop, sbe, overlapOffset):
      # MicroArchConfig.canonicalAddresses: the most recent store to the address of a load uop, however the two write it. sbe, overlapOffset:
      # the store that the operand-by-operand comparison found. Returns the store, the distance of the load from its first byte, and whether only the
      # canonical address finds it
      terms, offset = self.canonicalAddr.getAddress(uop.prop.memAddr, uop.prop.instr, False)
      stores = self.canonicalStores.get(terms, {})
      found, foundOffset = stores.get(offset), 0
      if self.uArchConfig.storeForwardOverlap and stores:
         for d in range(1, 64):
            e = stores.get((offset - d) % CanonicalAddresses.M64)
            if (e is not None) and e.width and (d < e.width // 8) and ((found is None) or (e.seq > found.seq)):
               found, foundOffset = e, d
      if found is sbe:
         # (its distance counts, not overlapOffset: the abstract values of the operands do not follow PUSH and POP)
         return sbe, foundOffset, False
      return found, foundOffset, (found is not None)

   def findBlockingStore(self, uop, sbe):
      # MicroArchConfig.storeForwardFailCommit: sets uop.waitStore, uop.partialStore if the youngest store that wrote a byte of the load does not have all
      # of them. sbe: the store that has the load's first byte. MicroArchConfig.storeForwardHiddenStores: also finds a store with all bytes that is hidden
      # behind a narrower one
      instr = uop.prop.instr
      terms, offset = self.canonicalAddr.getAddress(uop.prop.memAddr, instr, False)
      stores = self.canonicalStores.get(terms)
      nBytes = max((accessWidth(instr) or 0) // 8, 1) # (LODS, CMPS: at least the first one)
      if not stores:
         return
      M64 = CanonicalAddresses.M64
      def distance(store): # of the store's first byte from the load's
         d = (store.offset - offset) % M64
         return d if d < M64 // 2 else d - M64
      nearby = [stores[o] for o in ((offset + d) % M64 for d in range(-63, nBytes)) if o in stores]
      hiddenStores = self.uArchConfig.storeForwardHiddenStores
      def isInCache(store):
         return (store.written is not None) and (store.written + self.uArchConfig.storeForwardFailCommit[0] <= self.reorderBuffer.clock)
      def youngest(first, before=None):
         # the youngest store (older than the store before) that wrote a byte of the load from byte first on
         best = None
         for latest in nearby:
            store = latest
            while (store is not None) and (before is not None) and (store.seq >= before.seq):
               store = store.replaced
            while (store is not None) and ((best is None) or (store.seq > best.seq)):
               d = distance(store)
               if (d < nBytes) and (d + (store.width or 0) // 8 > first): # (one of unknown width has a byte if it begins behind the first one)
                  if not (hiddenStores and (store is not latest) and isInCache(store)):
                     best = store
                  break
               store = store.replaced
         return best
      store = youngest(0)
      if store is None:
         return
      d = distance(store)
      if (d <= 0) and (d + store.width // 8 >= nBytes):
         if hiddenStores and (store is not stores[store.offset]) and ((sbe is None) or (store.seq > sbe.seq)):
            uop.storeBufferEntry = store
            uop.forwardFails = False
            uop.memRenamingBlocked = True
         return
      if (sbe is not None) and (sbe.seq > store.seq):
         return # (a store of unknown width to the same address)
      uop.storeBufferEntry = store
      uop.forwardFails = True
      uop.failSerial = None
      uop.memRenamingBlocked = True
      if (self.uArchConfig.storeForwardPartialDelay is not None) and (d == 0) and takesFirstBytesFromStore(instr.instrStr, store.width):
         uop.partialStore = store
         uop.waitStore = youngest(store.width // 8, store)
      else:
         uop.waitStore = store

   def findStoresOfBytes(self, uop, sbe, isAppend):
      # MicroArchConfig.storeWriteBuffer: sets uop.blockingStore and uop.byteStores if the youngest store that wrote a byte of the load does not have all of
      # them. If it has all, and a younger store to the same address hides it, the load reads from it (measured). sbe: the store that the load would read from (isAppend: at an unknown distance, so it is not in byteStores)
      nBytes = max((accessWidth(uop.prop.instr) or 0) // 8, 1) # (LODS, CMPS: at least the first one)
      if not uop.prop.outputOperands: # (a prefetch does not wait for a value)
         return
      if isAppend and uop.forwardFails:
         uop.blockingStore = sbe
         uop.byteStores = [None] * nBytes
      terms, offset = self.canonicalAddr.getAddress(uop.prop.memAddr, uop.prop.instr, False)
      stores = self.canonicalStores.get(terms)
      if not stores:
         return
      byteStores = [None] * nBytes
      inside = [] # stores without a width in their names (MOVS, STOS) that begin inside the load: they have a byte of it, it is not known how many
      for d in range(-63, nBytes):
         store = stores.get((offset + d) % CanonicalAddresses.M64)
         if (store is not None) and (d > 0) and (not store.width):
            inside.append(store)
         while store is not None: # (then the wider ones before it that begin at the same byte)
            for b in range(max(d, 0), min(d + (store.width or 0) // 8, nBytes)):
               if (byteStores[b] is None) or (byteStores[b].seq < store.seq):
                  byteStores[b] = store
            store = store.replaced
      youngest = max(inside + [s for s in byteStores if s is not None], key=lambda s: s.seq, default=None)
      if (youngest is not None) and (uop.blockingStore is not None):
         uop.byteStores = byteStores
      if (youngest is None) or ((sbe is not None) and (sbe.seq > youngest.seq)): # (the latter: isAppend, or a store of unknown width)
         return
      d = (youngest.offset - offset + CanonicalAddresses.M64 // 2) % CanonicalAddresses.M64 - CanonicalAddresses.M64 // 2
      if (d <= 0) and (d + (youngest.width or 0) // 8 >= nBytes):
         if youngest is not sbe: # it is behind a younger, narrower store to the same address
            uop.storeBufferEntry = youngest
            uop.forwardFails = False
            uop.memRenamingBlocked = True
         return
      uop.storeBufferEntry = uop.blockingStore = youngest
      uop.forwardFails = True # (as on the other CPUs; the cycles of a blocked load do not depend on it)
      uop.byteStores = byteStores
      uop.memRenamingBlocked = True

   def getStoreBufferKey(self, memAddr, instr):
      return None if (memAddr is None) else self.absValGen.getAddressKey(memAddr, instr)


class FrontEnd:
   def __init__(self, instructions: List[Instr], reorderBuffer, scheduler, uArchConfig: MicroArchConfig,
                unroll, alignmentOffset, initPolicy, perfEvents, simpleFrontEnd=False):
      self.IDQ = deque()
      self.renamer = Renamer(self.IDQ, reorderBuffer, uArchConfig, initPolicy, instructions)
      self.reorderBuffer = reorderBuffer
      self.scheduler = scheduler
      self.uArchConfig = uArchConfig
      self.unroll = unroll
      self.alignmentOffset = alignmentOffset
      self.perfEvents = perfEvents

      self.MS = MicrocodeSequencer(self.uArchConfig)

      self.instructionQueue = deque()
      self.instructions = instructions
      self.opCacheRound = deque() # remaining instruction instances of the current round (see MicroArchConfig.opCacheEntryOps)
      self.opCacheRnd = 0
      self.microcodeBusyCycles = 0 # cycles in which the microcode sequencer still delivers an instruction (see MicroArchConfig.microcodeOps)
      self.preDecoder = PreDecoder(self.instructionQueue, self.uArchConfig)
      self.decoder = Decoder(self.instructionQueue, self.MS, self.uArchConfig)

      self.RSPOffset = 0

      self.allGeneratedInstrInstances: List[InstrInstance] = []

      self.DSB = DSB(self.MS, self.uArchConfig)
      self.addressesInDSB = set()

      self.LSDUnrollCount = 1
      self.nextLSDDelivery = 0 # MicroArchConfig.lsdLineDelivery

      # loops that do not fit in the op cache (see MicroArchConfig.opCacheSets): where each iteration switches to the decoders; empty: never
      self.opCacheMissPoints = []
      self.opCacheHits = None # number of instructions before the switch that are still to be delivered in this iteration (None: no switch)
      self.fetchedBytes = 0 # code bytes that the decoders have available
      self.lastDecodeClock = 0
      if uArchConfig.opCacheSets and (not unroll):
         self.opCacheRound = deque(self.newRound())
         self.opCacheMissPoints = opCacheMissPoints(self.opCacheRound, uArchConfig)
         if self.opCacheMissPoints:
            self.opCacheHits = self.opCacheMissPoints[0]

      if simpleFrontEnd:
         self.uopSource = None
      else:
         self.uopSource = 'MITE'

      if unroll or simpleFrontEnd:
         self.cacheBlockGenerator = CacheBlockGenerator(instructions, True, self.alignmentOffset)
      else:
         self.cacheBlocksForNextRoundGenerator = CacheBlocksForNextRoundGenerator(instructions, self.alignmentOffset)
         cacheBlocksForFirstRound = next(self.cacheBlocksForNextRoundGenerator)

         if self.uArchConfig.DSBBlockSize == 32:
            allBlocksCanBeCached = all(canBeInDSB(block, uArchConfig.DSBBlockSize) for cb in cacheBlocksForFirstRound
                                       for block in split64ByteBlockTo32ByteBlocks(cb) if block)
         else:
            allBlocksCanBeCached = all(canBeInDSB(block, uArchConfig.DSBBlockSize) for block in cacheBlocksForFirstRound)

         allInstrsCanBeUsedByLSD = all(instrI.instr.canBeUsedByLSD(self.uArchConfig) for cb in cacheBlocksForFirstRound for instrI in cb)
         nUops = sum(len(instrI.uops) for cb in cacheBlocksForFirstRound for instrI in cb)
         if allBlocksCanBeCached and self.uArchConfig.LSDEnabled and allInstrsCanBeUsedByLSD and (nUops <= self.uArchConfig.IDQWidth):
            self.uopSource = 'LSD'
            self.LSDUnrollCount = self.uArchConfig.LSDUnrolling.get(nUops, 1)
            for cacheBlock in cacheBlocksForFirstRound + [cb for _ in range(0, self.LSDUnrollCount-1) for cb in next(self.cacheBlocksForNextRoundGenerator)]:
               self.addNewCacheBlock(cacheBlock)
         else:
            self.findCacheableAddresses(cacheBlocksForFirstRound)
            # per-set uop-cache capacity (MicroArchConfig.DSBSets): a 64-byte block of the body goes to the set its block index selects
            # (counted from the body start; for a loop body without inner jumps this equals the address bits), its 6-uop entries count
            # against DSBSetWays; in a set that needs more, only its first blocks (body order) up to DSBSetRetain entries stay cached
            if self.uArchConfig.DSBSets is not None:
               S, K = self.uArchConfig.DSBSets, self.uArchConfig.DSBSetWays
               base = cacheBlocksForFirstRound[0][0].address // 64
               demand, members = {}, {}
               for cb in cacheBlocksForFirstRound:
                  st = (cb[-1].address // 64 - base) % S
                  demand[st] = demand.get(st, 0) + len(getDSBBlocks(cb))
                  members.setdefault(st, []).append(cb)
               missing = set()
               for st, d in demand.items():
                  if d <= K:
                     continue
                  used = 0
                  for cb in members[st]:
                     w = len(getDSBBlocks(cb))
                     if used + w <= self.uArchConfig.DSBSetRetain:
                        used += w
                        continue
                     missing.add(id(cb))
               # the front end leaves the uop cache at the first missing block and returns only at the loop branch (as the model
               # switches), so every block after the first missing one in body order is decoded too
               hole = False
               for cb in cacheBlocksForFirstRound:
                  hole = hole or id(cb) in missing
                  if hole:
                     self.addressesInDSB -= {instrI.address for instrI in cb}
            for cacheBlock in cacheBlocksForFirstRound:
               self.addNewCacheBlock(cacheBlock)
            if self.alignmentOffset in self.addressesInDSB:
               self.uopSource = 'DSB'

   def cycle(self, clock):
      issueUops = []
      if not self.reorderBuffer.isFull() and not self.scheduler.isFull() and self.reorderBuffer.memOpsFit(self.IDQ) and self.reorderBuffer.vecRegsFit(self.IDQ): # len(self.IDQ) >= uArchConfig.issueWidth and the first check seems to be wrong, but leads to better results
         issueUops = self.renamer.cycle(self.scheduler.getFreeLoadQueueEntries(clock))

      for fusedUop in issueUops:
         fusedUop.issued = clock

      self.reorderBuffer.cycle(clock, issueUops)
      self.scheduler.cycle(clock, issueUops, self.renamer.issueSlots)

      if self.reorderBuffer.isFull():
         self.perfEvents.setdefault(clock, {})['RBFull'] = 1
      if self.scheduler.isFull():
         self.perfEvents.setdefault(clock, {})['RSFull'] = 1
      if len(self.instructionQueue) + self.uArchConfig.preDecodeWidth > self.uArchConfig.IQWidth:
         self.perfEvents.setdefault(clock, {})['IQFull'] = 1

      if len(self.IDQ) + self.uArchConfig.DSBWidth > self.uArchConfig.IDQWidth:
         self.perfEvents.setdefault(clock, {})['IDQFull'] = 1
         return

      if (self.uopSource is None) and self.uArchConfig.opCacheEntryOps and self.microcodeBusyCycles:
         self.microcodeBusyCycles -= 1
      elif (self.uopSource is None) and self.uArchConfig.opCacheEntryOps:
         # one op cache entry per cycle (see MicroArchConfig.opCacheEntryOps); an instruction's macro-ops are not split between entries
         if self.opCacheMissPoints and (self.startOpCacheRound() == 0):
            self.decodeOpCacheMiss(clock)
         elif len(self.IDQ) + self.uArchConfig.opCacheEntryOps <= self.uArchConfig.IDQWidth:
            nOps = 0
            nFields = 0
            entryWindow = None
            entryOps = self.uArchConfig.opCacheEntryOps
            while True:
               if not self.opCacheRound:
                  self.opCacheRound = deque(self.newRound())
               instrI = self.opCacheRound[0]
               # a 64-bit immediate uses two slots; an entry only contains instructions that end in the same 64-byte block (an instruction that
               # crosses a boundary belongs to the next block)
               slots = 1 if instrI.instr.microcodeDispatch else len(instrI.uops) + (1 if 'I64' in instrI.instr.instrStr else 0)
               window = (instrI.address + len(instrI.instr.opcode) // 2 - 1) // 64
               fields = instrI.instr.opCacheFields
               if (entryWindow is not None) and ((nOps + slots > entryOps) or (window != entryWindow)
                                                 or (self.uArchConfig.opCacheEntryFields and (nFields + fields > self.opCacheFieldCapacity(nOps + slots)))):
                  break
               if entryWindow is None:
                  entryWindow = window
               self.opCacheRound.popleft()
               if self.opCacheHits is not None:
                  self.opCacheHits -= 1
                  self.fetchedBytes = 0
                  self.lastDecodeClock = clock
               self.allGeneratedInstrInstances.append(instrI)
               for lamUop in instrI.uops:
                  self.addStackSyncUop(clock, lamUop.getUnfusedUops()[0])
                  self.IDQ.append(lamUop)
                  lamUop.addedToIDQ = clock
               nOps += slots
               nFields += fields
               if instrI.instr.microcodeDispatch:
                  break
               if self.uArchConfig.microcodeOps and (len(instrI.uops) > self.uArchConfig.microcodeOps):
                  # a microcoded instruction ends the entry; the microcode sequencer delivers its macro-ops (microcodeWidth per cycle)
                  self.microcodeBusyCycles = -(-len(instrI.uops) // self.uArchConfig.microcodeWidth) - 1
                  break
               if (not self.opCacheRound) or (self.opCacheHits == 0):
                  break # the entry ends at the end of the loop and where the front end switches to the decoders
      elif self.uopSource is None:
         while len(self.IDQ) < self.uArchConfig.issueWidth:
            for instrI in next(self.cacheBlockGenerator):
               self.allGeneratedInstrInstances.append(instrI)
               for lamUop in instrI.uops:
                  self.addStackSyncUop(clock, lamUop.getUnfusedUops()[0])
                  if self.uArchConfig.isAMD:
                     # the dispatch width is in macro-ops
                     self.IDQ.append(lamUop)
                     lamUop.addedToIDQ = clock
                     continue
                  for uop in lamUop.getUnfusedUops():
                     self.IDQ.append(LaminatedUop([FusedUop([uop])]))
      elif self.uopSource == 'LSD':
         if (not self.IDQ) and ((not self.uArchConfig.lsdLineDelivery) or (clock >= self.nextLSDDelivery)):
            nLines = 0
            for _ in range(0, self.LSDUnrollCount):
               lines = set() # the 64-byte lines that the bytes of the loop body touch
               for cacheBlock in next(self.cacheBlocksForNextRoundGenerator):
                  self.addNewCacheBlock(cacheBlock)
                  for instrI in cacheBlock:
                     lines.update(range(instrI.address // 64, (instrI.address + len(instrI.instr.opcode) // 2 - 1) // 64 + 1))
               nLines += len(lines)
            self.nextLSDDelivery = clock + nLines
      else:
         # add new cache blocks
         while len(self.DSB.DSBBlockQueue) < 2 and len(self.preDecoder.B16BlockQueue) < 4:
            if self.unroll:
               self.addNewCacheBlock(next(self.cacheBlockGenerator))
            else:
               for cacheBlock in next(self.cacheBlocksForNextRoundGenerator):
                  self.addNewCacheBlock(cacheBlock)

         # add new uops to IDQ
         newUops = []
         if self.MS.isBusy():
            newUops = self.MS.cycle()
         elif self.uopSource == 'MITE':
            self.preDecoder.cycle(clock)
            newInstrIUops = self.decoder.cycle(clock)
            newUops = [u for _, u in newInstrIUops if u is not None]
            if not self.unroll and newInstrIUops:
               curInstrI = newInstrIUops[-1][0]
               if curInstrI.instr.isLastDecodedInstr() and (curInstrI.instr.isBranchInstr or curInstrI.instr.macroFusedWithNextInstr):
                  if self.alignmentOffset in self.addressesInDSB:
                     self.uopSource = 'DSB'
         elif self.uopSource == 'DSB':
            newInstrIUops = self.DSB.cycle()
            newUops = [u for _, u in newInstrIUops if u is not None]
            if not self.DSB.lastEntry.MSUops:
               self.MS.countDSBRead(len(newUops), self.DSB.readPastLoopBranch)
            # the check uses the last entry read from the DSB in this cycle (not the last uop: an entry can have no uop of its own, e.g.
            # a microcoded instruction, whose uops come from the MS, or an instruction without uops)
            entry = self.DSB.lastEntry
            if (entry is not None) and ((entry.uop is None) or entry.MSUops or entry.uop.getUnfusedUops()[-1].prop.isLastUopOfInstr):
               curInstrI = entry.instrI
               if curInstrI.instr.isLastDecodedInstr():
                  nextAddr = self.alignmentOffset
               else:
                  nextAddr = curInstrI.address + (len(curInstrI.instr.opcode) // 2)
                  if curInstrI.instr.macroFusedWithNextInstr:
                     # the branch that is fused with this instruction has no entry of its own
                     nextAddr += len(self.instructions[self.instructions.index(curInstrI.instr) + 1].opcode) // 2
               if nextAddr not in self.addressesInDSB:
                  self.uopSource = 'MITE'

         for lamUop in newUops:
            self.addStackSyncUop(clock, lamUop.getUnfusedUops()[0])
            self.IDQ.append(lamUop)
            lamUop.addedToIDQ = clock

   def opCacheFieldCapacity(self, nOps):
      # see MicroArchConfig.opCacheEntryFields: fields in an entry with nOps macro-ops; each unused op slot holds two more fields
      c = self.uArchConfig
      return min(c.opCacheMaxFields, c.opCacheEntryFields + 2 * (c.opCacheEntryOps - nOps))

   # For loops that do not fit in the op cache. Starts the next iteration if the current one is complete, and returns the number of instructions
   # that are still to be delivered from the op cache (None: all).
   def startOpCacheRound(self):
      if not self.opCacheRound:
         self.opCacheHits = self.opCacheMissPoints[self.opCacheRnd % len(self.opCacheMissPoints)]
         self.opCacheRound = deque(self.newRound())
      return self.opCacheHits

   # Delivers the next instructions of a loop that does not fit in the op cache from the decoders (see MicroArchConfig.decodeInstrs).
   def decodeOpCacheMiss(self, clock):
      c = self.uArchConfig
      self.fetchedBytes = min(2 * c.decodeBytes, self.fetchedBytes + c.decodeBytes * (clock - self.lastDecodeClock))
      self.lastDecodeClock = clock
      for n in range(c.decodeInstrs):
         instrI = self.opCacheRound[0]
         nBytes = len(instrI.instr.opcode) // 2
         if (nBytes > self.fetchedBytes) or (n and (nBytes > c.decodeLongInstrBytes)):
            return
         self.fetchedBytes -= nBytes
         self.opCacheRound.popleft()
         self.allGeneratedInstrInstances.append(instrI)
         for lamUop in instrI.uops:
            self.addStackSyncUop(clock, lamUop.getUnfusedUops()[0])
            self.IDQ.append(lamUop)
            lamUop.addedToIDQ = clock
         if c.microcodeOps and (len(instrI.uops) > c.microcodeOps) and (not instrI.instr.microcodeDispatch):
            self.microcodeBusyCycles = -(-len(instrI.uops) // c.microcodeWidth) - 1
            return
         if not self.opCacheRound:
            return

   def newRound(self):
      instrIs = []
      addr = self.alignmentOffset
      for instr in self.instructions:
         instrIs.append(InstrInstance(instr, addr, self.opCacheRnd))
         addr += len(instr.opcode) // 2
      self.opCacheRnd += 1
      return instrIs

   def findCacheableAddresses(self, cacheBlocksForFirstRound):
      for cacheBlock in cacheBlocksForFirstRound:
         if self.uArchConfig.DSBBlockSize == 32:
            splitCacheBlocks = [block for block in split64ByteBlockTo32ByteBlocks(cacheBlock) if block]
            if self.uArchConfig.both32ByteBlocksMustBeCacheable and any((not canBeInDSB(block, self.uArchConfig.DSBBlockSize)) for block in splitCacheBlocks):
               return
         else:
            splitCacheBlocks = [cacheBlock]

         for block in splitCacheBlocks:
            if canBeInDSB(block, self.uArchConfig.DSBBlockSize):
               for instrI in block:
                  self.addressesInDSB.add(instrI.address)
            else:
               return

   def addNewCacheBlock(self, cacheBlock):
      self.allGeneratedInstrInstances.extend(cacheBlock)
      if self.uopSource == 'LSD':
         for instrI in cacheBlock:
            self.IDQ.extend(instrI.uops)
            instrI.source = 'LSD'
            for uop in instrI.uops:
               uop.uopSource = 'LSD'
      else:
         if self.uArchConfig.DSBBlockSize == 32:
            blocks = split64ByteBlockTo32ByteBlocks(cacheBlock)
         else:
            blocks = [cacheBlock]
         for block in blocks:
            if not block: continue
            if block[0].address in self.addressesInDSB:
               for instrI in block:
                  instrI.source = 'DSB'
               self.DSB.DSBBlockQueue += getDSBBlocks(block)
            else:
               for instrI in block:
                  instrI.source = 'MITE'
               if self.uArchConfig.DSBBlockSize == 32:
                  B16Blocks = split32ByteBlockTo16ByteBlocks(block)
               elif self.uArchConfig.preDecodeBlockSize == 32:
                  B16Blocks = split64ByteBlockTo32ByteBlocks(block) # the predecoder gets 32-byte blocks
               else:
                  B16Blocks = split64ByteBlockTo16ByteBlocks(block)
               for B16Block in B16Blocks:
                  if not B16Block: continue
                  self.preDecoder.B16BlockQueue.append(deque(B16Block))
                  lastInstrI = B16Block[-1]
                  if lastInstrI.instr.isBranchInstr and instrInstanceCrossesPredecBlockBoundary(lastInstrI, self.uArchConfig.preDecodeBlockSize):
                     # branch instr. ends in next block
                     self.preDecoder.B16BlockQueue.append(deque())

   def addStackSyncUop(self, clock, uop):
      if (not uop.prop.isFirstUopOfInstr) or self.uArchConfig.noStackSyncUops:
         return

      instr = uop.prop.instr
      requiresSyncUop = False

      if self.RSPOffset and any((getCanonicalReg(op.reg) == 'RSP') for op in instr.inputRegOperands+instr.memAddrOperands if not op.isImplicitStackOperand):
         requiresSyncUop = True
         self.RSPOffset = 0

      self.RSPOffset += instr.implicitRSPChange
      if self.RSPOffset > 192:
         requiresSyncUop = True
         self.RSPOffset = 0

      if any((getCanonicalReg(op.reg) == 'RSP') for op in instr.outputRegOperands):
         self.RSPOffset = 0

      if requiresSyncUop:
         stackSyncUop = StackSyncUop(uop.instrI, self.uArchConfig)
         lamUop = LaminatedUop([FusedUop([stackSyncUop])])
         self.IDQ.append(lamUop)
         lamUop.addedToIDQ = clock
         lamUop.uopSource = 'SE'
         uop.instrI.stackSyncUops.append(lamUop)


DSBEntry = namedtuple('DSBEntry', ['slot', 'instrI', 'uop', 'MSUops', 'requiresExtraEntry'])

class DSB:
   def __init__(self, MS, uArchConfig: MicroArchConfig):
      self.MS = MS
      self.DSBBlockQueue = deque()
      self.uArchConfig = uArchConfig
      self.lastEntry = None # the last entry read in the current cycle
      self.readPastLoopBranch = False # whether the current cycle continued after the branch that closes the loop
      self.delayInPrevCycle = False

   def cycle(self):
      retList = []
      self.lastEntry = None
      self.readPastLoopBranch = False
      DSBBlock = self.DSBBlockQueue[0]
      newDSBBlockStarted = (DSBBlock[0].slot == 0)
      secondDSBBlockLoaded = False
      remainingSlots = self.uArchConfig.DSBWidth
      delayInPrevCycle = self.delayInPrevCycle
      self.delayInPrevCycle = False
      while remainingSlots > 0:
         if not DSBBlock:
            if self.uArchConfig.dsbTakenBranchEndsCycle and self.MS.hasDelivered and self.lastEntry and self.lastEntry.instrI.instr.isLastDecodedInstr():
               return retList
            if (not secondDSBBlockLoaded) and self.DSBBlockQueue and (not self.DSBBlockQueue[0][-1].MSUops):
               secondDSBBlockLoaded = True
               DSBBlock = self.DSBBlockQueue[0]
               prevInstrI = retList[-1][0]
               if ((prevInstrI.address + len(prevInstrI.instr.opcode)/2 != DSBBlock[0].instrI.address) and
                     not prevInstrI.instr.isLastDecodedInstr()):
                  # next instr not in DSB
                  return retList
            else:
               return retList

         entry = DSBBlock[0]

         if entry.requiresExtraEntry and (remainingSlots < 2):
            return retList

         if (self.lastEntry is not None) and (self.lastEntry.instrI is not entry.instrI):
            prevInstr = self.lastEntry.instrI.instr
            if prevInstr.isLastDecodedInstr() and (prevInstr.isBranchInstr or prevInstr.macroFusedWithNextInstr):
               self.readPastLoopBranch = True

         if entry.uop:
            retList.append((entry.instrI, entry.uop))
            entry.uop.uopSource = 'DSB'
            if entry.requiresExtraEntry:
               remainingSlots = 0
               self.delayInPrevCycle = True
            else:
               remainingSlots -= 1
         if entry.MSUops:
            self.MS.addUops(entry.MSUops, 'DSB')
            remainingSlots = 0

         DSBBlock.popleft()
         self.lastEntry = entry
         if not DSBBlock:
            self.DSBBlockQueue.popleft()
            if remainingSlots and self.DSBBlockQueue and (self.uArchConfig.DSBWidth == 6):
               nextInstrAddr = self.DSBBlockQueue[0][0].instrI.address
               nextInstrInSameMemoryBlock = (nextInstrAddr//self.uArchConfig.DSBBlockSize == entry.instrI.address//self.uArchConfig.DSBBlockSize)
               if (self.uArchConfig.DSBBlockSize == 32) and nextInstrInSameMemoryBlock and entry.instrI.instr.isLastDecodedInstr() and (not delayInPrevCycle):
                  remainingSlots = 0
               elif not nextInstrInSameMemoryBlock:
                  if newDSBBlockStarted:
                     if len(retList) in [1, 2]:
                        remainingSlots = 4
                     elif len(retList) in [3, 4]:
                        remainingSlots = 2
                     elif len(retList) == 5:
                        remainingSlots = 1
                  elif entry.instrI.instr.isLastDecodedInstr():
                     if (len(retList) == 1) or ((len(retList) == 2) and (entry.slot >= 4)):
                        remainingSlots = 4
                     else:
                        remainingSlots = min(remainingSlots, 2)

      return retList


class MicrocodeSequencer:
   def __init__(self, uArchConfig: MicroArchConfig):
      self.uArchConfig = uArchConfig
      self.uopQueue = deque()
      self.stalled = 0
      self.postStall = 0
      self.hasDelivered = False
      self.isAfterMicrocode = False # whether there was a microcoded instruction before
      # MicroArchConfig.microcodeAfterOddCycles: cycles since then in which the DSB was read, whether one of them continued after the loop branch, and
      # number of uops in the last one
      self.nDSBReads = 0
      self.readPastLoopBranch = False
      self.nUopsInLastRead = 0

   def cycle(self):
      uops = []
      if self.stalled:
         self.stalled -= 1
      elif self.uopQueue:
         while self.uopQueue and len(uops) < 4:
            uops.append(self.uopQueue.popleft())
         self.hasDelivered = True
         if not self.uopQueue:
            self.stalled = self.postStall
      return uops

   def addUops(self, uops, prevUopSource):
      self.uopQueue.extend(uops)
      for lamUop in uops:
         lamUop.uopSource = 'MS'
      if prevUopSource == 'MITE':
         self.stalled = 1
         self.postStall = 1
      elif prevUopSource == 'DSB':
         self.stalled = self.uArchConfig.DSB_MS_Stall
         self.postStall = 0
      if uops: # (RET on SKL has none)
         self.stalled += self.getExtraCycles(uops[0].getUnfusedUops()[0].instrI, prevUopSource)

   def getExtraCycles(self, instrI, prevUopSource):
      # MicroArchConfig.microcodeExtraCycles, microcodeAfterOddCycles
      n = 0
      for prefix, afterDSB, afterMITE in self.uArchConfig.microcodeExtraCycles:
         if instrI.instr.instrStr.startswith(prefix):
            n = afterDSB if (prevUopSource == 'DSB') else afterMITE
            break
      if (self.uArchConfig.microcodeAfterOddCycles and (prevUopSource == 'DSB') and self.isAfterMicrocode and (self.nDSBReads % 2 == 1)
            and self.readPastLoopBranch and (self.nUopsInLastRead > 1)):
         n += 1
      self.isAfterMicrocode = True
      self.nDSBReads = 0
      self.readPastLoopBranch = False
      return n

   def countDSBRead(self, nUops, pastLoopBranch):
      self.nDSBReads += 1
      self.readPastLoopBranch |= pastLoopBranch
      self.nUopsInLastRead = nUops

   def isBusy(self):
      return (len(self.uopQueue) > 0) or self.stalled


class Decoder:
   def __init__(self, instructionQueue, MS: MicrocodeSequencer, uArchConfig: MicroArchConfig):
      self.instructionQueue = instructionQueue
      self.MS = MS
      self.uArchConfig = uArchConfig

   def cycle(self, clock):
      uopsList = []
      nDecodedInstrs = 0
      remainingDecoderSlots = self.uArchConfig.nDecoders
      while self.instructionQueue:
         instrI: InstrInstance = self.instructionQueue[0]
         if instrI.instr.macroFusedWithPrevInstr:
            self.instructionQueue.popleft()
            instrI.removedFromIQ = clock
            continue
         if instrI.predecoded + self.uArchConfig.predecodeDecodeDelay > clock:
            break
         if uopsList and instrI.instr.complexDecoder:
            break
         if instrI.instr.macroFusibleWith:
            if (not self.uArchConfig.macroFusibleInstrCanBeDecodedAsLastInstr) and (nDecodedInstrs == self.uArchConfig.nDecoders-1):
               break
            if (len(self.instructionQueue) <= 1) or (self.instructionQueue[1].predecoded + self.uArchConfig.predecodeDecodeDelay > clock):
               break
         self.instructionQueue.popleft()
         instrI.removedFromIQ = clock

         if instrI.instr.uopsMITE:
            for lamUop in instrI.uops[:instrI.instr.uopsMITE]:
               uopsList.append((instrI, lamUop))
               lamUop.uopSource = 'MITE'
         else:
            uopsList.append((instrI, None))

         if instrI.instr.uopsMS:
            self.MS.addUops(instrI.uops[instrI.instr.uopsMITE:], 'MITE')
            break

         if instrI.instr.complexDecoder:
            remainingDecoderSlots = min(remainingDecoderSlots - 1, instrI.instr.nAvailableSimpleDecoders)
         else:
            remainingDecoderSlots -= 1
         nDecodedInstrs += 1
         if remainingDecoderSlots <= 0:
            break
         if instrI.instr.isBranchInstr or instrI.instr.macroFusedWithNextInstr:
            break

      return uopsList

   def isEmpty(self):
      return (not self.instructionQueue)


class PreDecoder:
   def __init__(self, instructionQueue, uArchConfig: MicroArchConfig):
      self.uArchConfig = uArchConfig
      self.B16BlockQueue = deque() # a deque of 16 Byte blocks (i.e., deques of InstrInstances)
      self.instructionQueue = instructionQueue
      self.curBlock = None
      self.nonStalledPredecCyclesForCurBlock = 0
      self.preDecQueue = deque() # instructions are queued here before they are added to the instruction queue after all stalls have been resolved
      self.stalled = 0
      self.partialInstrI = None

   def cycle(self, clock):
      if not self.stalled:
         if ((not self.preDecQueue) and (self.B16BlockQueue or self.partialInstrI)
                                       and len(self.instructionQueue) + self.uArchConfig.preDecodeWidth <= self.uArchConfig.IQWidth):
            if self.partialInstrI is not None:
               self.preDecQueue.append(self.partialInstrI)
               self.partialInstrI = None

            if not self.curBlock:
               if not self.B16BlockQueue:
                  return
               self.curBlock = self.B16BlockQueue.popleft()
               self.stalled = max(0, sum(3 for ii in self.curBlock if ii.instr.lcpStall) - max(0, self.nonStalledPredecCyclesForCurBlock - 1))
               self.nonStalledPredecCyclesForCurBlock = 0

            while self.curBlock and len(self.preDecQueue) < self.uArchConfig.preDecodeWidth:
               if instrInstanceCrossesPredecBlockBoundary(self.curBlock[0], self.uArchConfig.preDecodeBlockSize):
                  break
               self.preDecQueue.append(self.curBlock.popleft())

            if len(self.curBlock) == 1:
               instrI = self.curBlock[0]
               if instrInstanceCrossesPredecBlockBoundary(instrI, self.uArchConfig.preDecodeBlockSize):
                  offsetOfNominalOpcode = (instrI.address % self.uArchConfig.preDecodeBlockSize) + instrI.instr.posNominalOpcode
                  if (len(self.preDecQueue) < self.uArchConfig.preDecodeWidth) or (offsetOfNominalOpcode >= self.uArchConfig.preDecodeBlockSize):
                     self.partialInstrI = instrI
                     self.curBlock.popleft()

            self.nonStalledPredecCyclesForCurBlock += 1

         if not self.stalled:
            for instrI in self.preDecQueue:
               instrI.predecoded = clock
               self.instructionQueue.append(instrI)
            self.preDecQueue.clear()

      self.stalled = max(0, self.stalled-1)

   def isEmpty(self):
      return (not self.B16BlockQueue) and (not self.preDecQueue) and (not self.partialInstrI)


class ReorderBuffer:
   def __init__(self, retireQueue, uArchConfig: MicroArchConfig):
      self.uops = deque()
      self.retireQueue = retireQueue
      self.uArchConfig = uArchConfig
      self.writeBuffer = WriteBuffer(uArchConfig.storeWriteBuffer) if uArchConfig.storeWriteBuffer else None
      self.lastWrittenStore = (None, False) # and whether the next one may be written in the same cycle (MicroArchConfig.storeForwardFailCommit)
      # register files (MicroArchConfig.vecRegFileSize, gprRegFileSize): registers allocated, and registers freed at a later cycle
      self.regFiles = (uArchConfig.vecRegFileSize is not None) or (uArchConfig.gprRegFileSize is not None)
      self.nVecRegs = 0
      self.nGPRRegs = 0
      self.pendingFrees = [] # heap of (cycle from which the registers can be allocated, vector registers, general-purpose registers)
      self.regKinds = {} # fused uop -> (vector registers, general-purpose registers)
      # MicroArchConfig.vecRegMap: name -> [number of names of its physical register] (None: zero, which needs no register), and the registers that lose a
      # name when a fused uop retires
      self.vecRegOfName = {'XMM%d' % i: [1] for i in range(16)}
      self.releasedVecRegs = {}
      if uArchConfig.vecRegMap:
         self.nVecRegs = len(self.vecRegOfName)
      # MicroArchConfig.loadBufferSize, storeBufferSize: entries in use
      self.memBuffers = (uArchConfig.loadBufferSize is not None) or (uArchConfig.storeBufferSize is not None)
      self.nLoads = 0
      self.nStores = 0
      self.clock = -1

   def isEmpty(self):
      return not self.uops

   def allUopsCompleted(self):
      # whether a serializing instruction can be issued (called before the retirement of the cycle, i.e., self.clock is the previous cycle)
      if not self.uArchConfig.retireDelay:
         return self.isEmpty()
      return all((u.executed is not None and u.executed < self.clock) for fusedUop in self.uops for u in fusedUop.getUnfusedUops())

   def isFull(self):
      w = self.uArchConfig.issueWidth
      if len(self.uops) + w > self.uArchConfig.RBWidth:
         return True
      if self.regFiles:
         c = self.clock + 1 # the cycle in which the next uops would be issued
         while self.pendingFrees and self.pendingFrees[0][0] <= c:
            _, v, g = heappop(self.pendingFrees)
            self.nVecRegs -= v
            self.nGPRRegs -= g
         if (self.uArchConfig.vecRegFileSize is not None) and (self.nVecRegs + w > self.uArchConfig.vecRegFileSize) and (not self.uArchConfig.vecRegMap):
            return True
         if (self.uArchConfig.gprRegFileSize is not None) and (self.nGPRRegs + w > self.uArchConfig.gprRegFileSize):
            return True
      return False

   def vecRegsFit(self, IDQ):
      # MicroArchConfig.vecRegMap: whether the vector registers suffice for the next issueWidth uops (must be called after isFull)
      w = self.uArchConfig.issueWidth
      if (not self.uArchConfig.vecRegMap) or (self.nVecRegs + w <= self.uArchConfig.vecRegFileSize):
         return True
      return not any(self.takesVecReg(uop) for lamUop in islice(IDQ, w) for uop in lamUop.getUnfusedUops())

   def nInternalVecRegs(self, uop):
      # MicroArchConfig.vecRegMap: registers for values inside of an instruction (they belong to its first uop)
      if (not uop.prop.isFirstUopOfInstr) or isinstance(uop, StackSyncUop) or uop.prop.isRegMergeUop:
         return 0
      instr = uop.prop.instr
      if instr.nInternalVecRegs is None:
         n = sum(any((p in FP_PORTS) for p in (prop.possiblePorts or ())) for prop in instr.UopPropertiesList
                 if not (prop.isLoadUop or prop.isStoreAddressUop or prop.isStoreDataUop))
         instr.nInternalVecRegs = max(0, n - bool(instr.outputRegOperands or instr.outputFlagOperands))
      return instr.nInternalVecRegs

   def getWrittenVecRegs(self, uop):
      # the name of the vector register that a uop writes (at most one: the uop of a gather that also clears the mask takes one register)
      instr = uop.prop.instr
      noUop = (instr.isRenamedZeroIdiom or uop.eliminated) and uop.prop.isFirstUopOfInstr # (such a uop has no operands)
      return [getCanonicalReg(op.reg) for op in (instr.outputRegOperands if noUop else uop.prop.outputOperands)
              if isinstance(op, RegOperand) and ('MM' in op.reg)][:1]

   def takesVecReg(self, uop):
      instr = uop.prop.instr
      return bool(self.nInternalVecRegs(uop) or ((not instr.isRenamedZeroIdiom) and (not instr.mayBeEliminated) and self.getWrittenVecRegs(uop)))

   def renameVecRegs(self, fusedUop):
      # MicroArchConfig.vecRegMap: takes the registers of a fused uop
      released = []
      for uop in fusedUop.getUnfusedUops():
         instr = uop.prop.instr
         for _ in range(self.nInternalVecRegs(uop)):
            released.append([1])
            self.nVecRegs += 1
         for name in self.getWrittenVecRegs(uop):
            if uop.eliminated:
               source = next(getCanonicalReg(op.reg) for op in instr.inputRegOperands if 'MM' in op.reg)
               reg = self.vecRegOfName.get(source)
               if reg is not None:
                  reg[0] += 1
            elif instr.isRenamedZeroIdiom:
               reg = None
            else:
               reg = [1]
               self.nVecRegs += 1
            if self.vecRegOfName.get(name) is not None:
               released.append(self.vecRegOfName[name])
            self.vecRegOfName[name] = reg
      if released:
         self.releasedVecRegs[fusedUop] = released

   def releaseVecRegs(self, fusedUop, clock):
      n = 0
      for reg in self.releasedVecRegs.pop(fusedUop, ()):
         reg[0] -= 1
         n += (reg[0] == 0)
      if n:
         heappush(self.pendingFrees, (clock + 1 + self.uArchConfig.vecRegFreeDelay, n, 0))

   def memOpsFit(self, IDQ):
      # MicroArchConfig.loadBufferSize, storeBufferSize: whether the loads and stores of the next issueWidth uops fit
      if not self.memBuffers:
         return True
      nLoads, nStores = self.nLoads, self.nStores
      for lamUop in islice(IDQ, self.uArchConfig.issueWidth): # an entry of the queue counts as one uop, also if it is unlaminated
         for fusedUop in lamUop.getFusedUops():
            l, s = countLoadsAndStores(fusedUop)
            nLoads += l
            nStores += s
      return (((self.uArchConfig.loadBufferSize is None) or (nLoads <= self.uArchConfig.loadBufferSize))
              and ((self.uArchConfig.storeBufferSize is None) or (nStores <= self.uArchConfig.storeBufferSize)))

   def cycle(self, clock, newUops):
      self.clock = clock
      self.retireUops(clock)
      self.addUops(clock, newUops)

   def retireUops(self, clock):
      nRetiredInSameCycle = 0
      completedBefore = clock - self.uArchConfig.retireDelay
      for _ in range(0, self.uArchConfig.retireWidth):
         if not self.uops: break
         fusedUop = self.uops[0]
         unfusedUops = fusedUop.getUnfusedUops()
         if all((u.executed is not None and u.executed < completedBefore) for u in unfusedUops):
            self.uops.popleft()
            self.retireQueue.append(fusedUop)
            fusedUop.retired = clock
            fusedUop.retireIdx = nRetiredInSameCycle
            nRetiredInSameCycle += 1
            if self.uArchConfig.storeForwardFailCommit:
               for uop in unfusedUops:
                  if uop.prop.isStoreDataUop and (uop.storeBufferEntry is not None):
                     self.writeStore(uop.storeBufferEntry, completedBefore)
            if self.writeBuffer:
               for uop in unfusedUops:
                  if uop.prop.isStoreDataUop and (uop.storeBufferEntry is not None):
                     self.writeBuffer.enter(uop.storeBufferEntry, clock)
            if self.memBuffers:
               l, s = countLoadsAndStores(fusedUop)
               self.nLoads -= l
               self.nStores -= s
            if self.uArchConfig.vecRegMap:
               self.releaseVecRegs(fusedUop, clock)
            if self.regFiles:
               v, g = self.regKinds.pop(fusedUop, (0, 0))
               if v:
                  heappush(self.pendingFrees, (clock + 1 + self.uArchConfig.vecRegFreeDelay, v, 0))
               if g:
                  heappush(self.pendingFrees, (clock + 1 + self.uArchConfig.gprRegFreeDelay, 0, g))
         else:
            break

   def writeStore(self, store, clock):
      # MicroArchConfig.storeForwardFailCommit: the cycle in which a store that retires now is written to the cache
      last, mayPair = self.lastWrittenStore
      if (last is None) or (clock > last.written):
         store.written = clock
         mayPair = not self.uArchConfig.firstStoreWrittenAlone
      elif (mayPair and (last.abstractAddress is not None) and (store.abstractAddress is not None) # (SFENCE, ENTER and OUT have a store uop without an address)
            and (not areInDifferentLines(last.abstractAddress, store.abstractAddress, self.uArchConfig))):
         store.written = last.written
         mayPair = False
      else:
         store.written = last.written + 1
         mayPair = True
      self.lastWrittenStore = (store, mayPair)

   def addUops(self, clock, newUops):
      for fusedUop in newUops:
         self.uops.append(fusedUop)
         if self.memBuffers:
            l, s = countLoadsAndStores(fusedUop)
            self.nLoads += l
            self.nStores += s
         if self.uArchConfig.vecRegMap:
            self.renameVecRegs(fusedUop)
         if self.regFiles:
            v = g = 0
            for uop in fusedUop.getUnfusedUops():
               if uop.eliminated:
                  continue
               for op in uop.prop.outputOperands:
                  r = getattr(op, 'reg', None)
                  if r is None:
                     continue
                  if 'MM' in r:
                     v = 1
                  elif not r.startswith(('K', 'ST', 'TMM')) and r not in ('RFLAGS', 'RIP', 'MXCSR', 'X87CONTROL', 'X87STATUS', 'X87TAG'):
                     g = 1
            if (not v) and self.takesInternalVecReg(fusedUop):
               v = 1
            if self.uArchConfig.vecRegMap:
               v = 0
            if v or g:
               self.regKinds[fusedUop] = (v, g)
               self.nVecRegs += v
               self.nGPRRegs += g
         for uop in fusedUop.getUnfusedUops():
            if (not uop.prop.possiblePorts) or uop.eliminated:
               uop.executed = clock

   def takesInternalVecReg(self, fusedUop):
      # MicroArchConfig.splitLoadAllocatesReg, internalUopAllocatesReg: a vector register for a value that only other uops of the instruction read
      uops = fusedUop.getUnfusedUops()
      if (self.uArchConfig.splitLoadAllocatesReg and (len(uops) == 1) and uops[0].prop.isLoadUop
            and all(isinstance(op, PseudoOperand) for op in uops[0].prop.outputOperands) and hasVecRegOperand(uops[0].prop.instr)):
         return True
      return self.uArchConfig.internalUopAllocatesReg and any(
         u.prop.possiblePorts and (not u.eliminated) and not (u.prop.isLoadUop or u.prop.isStoreAddressUop or u.prop.isStoreDataUop)
         and all(isinstance(op, PseudoOperand) for op in u.prop.outputOperands)
         and hasVecRegOperand(u.prop.instr) for u in uops)


def countLoadsAndStores(fusedUop):
   uops = fusedUop.getUnfusedUops()
   return sum(1 for u in uops if u.prop.isLoadUop), sum(1 for u in uops if u.prop.isStoreDataUop)


def hasVecRegOperand(instr):
   return any(('MM' in op.reg) for op in instr.inputRegOperands + instr.outputRegOperands + instr.memAddrOperands)


def areInDifferentLines(addr1, addr2, uArchConfig):
   # two stores (StoreBufferEntry.abstractAddress), for the ports 4 and 9
   # (an address without a displacement, e.g. the stack slot of PUSH m, has the displacement None: 0)
   if uArchConfig.storePairFoldedOffsets:
      return addr1 and addr2 and (not sameLineFoldedOffsets(addr1, addr2))
   return addr1 and addr2 and ((addr1[0] != addr2[0]) or (addr1[1] != addr2[1]) or (addr1[2] != addr2[2])
                               or (abs((addr1[3] or 0) - (addr2[3] or 0)) >= 64))

def sameLineFoldedOffsets(addr1, addr2):
   # MicroArchConfig.storePairFoldedOffsets: addresses (base, index, scale, disp) with abstract register values (base, offset)
   if ((addr1[0] is None) != (addr2[0] is None)) or ((addr1[1] is None) != (addr2[1] is None)) or (addr1[2] != addr2[2]):
      return False
   if (addr1[0] is not None) and (addr1[0].base != addr2[0].base):
      return False
   if (addr1[1] is not None) and (addr1[1].base != addr2[1].base):
      return False
   def eff(a):
      return (a[3] or 0) + (a[0].offset if a[0] is not None else 0) + (a[1].offset * (a[2] or 1) if a[1] is not None else 0)
   return abs(eff(addr1) - eff(addr2)) < 64


# 256-bit operations that take part in MicroArchConfig.vecMemBudget: uops on ports 0, 1 and 5 with a latency of 1; tests and moves of masks to
# general-purpose registers; and single-source operations with a latency of 1 whose memory form has only an upper bound in the data
BUDGET_OP_RE = re.compile(r'V(PABS[BWD]|PSHUF(D|HW|LW)|PERMILP[SD]|MOVS[HL]DUP|MOVDDUP|PTEST|TESTP[SD]|PMOVMSKB|MOVMSKP[SD])[ _]')

def isBudgetVecOp(prop):
   if prop.isLoadUop or prop.isStoreAddressUop or prop.isStoreDataUop or prop.divCycles or ('YMM' not in prop.instr.instrStr):
      return False
   if (not prop.possiblePorts) or any((p not in ('0', '1', '5')) for p in prop.possiblePorts):
      return False
   return (max(prop.latencies.values(), default=1) <= 1) or (BUDGET_OP_RE.match(prop.instr.instrStr) is not None)


STORE_BUDGET_EXCLUDED_RE = re.compile(r'^V?(PMULL|PMULH|PMADD)') # see getStoreBudgetCost

def getStoreBudgetCost(prop, weights):
   # MicroArchConfig.vecStoreBudget: the weight of a uop, and whether it waits for the account
   if prop.isLoadUop:
      return (weights[2], False)
   if prop.isStoreDataUop:
      return (weights[3], False)
   instrStr = prop.instr.instrStr
   if (prop.isStoreAddressUop or prop.divCycles or (('XMM' not in instrStr) and ('YMM' not in instrStr)) or (not prop.possiblePorts)
         or any((p not in ('0', '1', '5')) for p in prop.possiblePorts) or STORE_BUDGET_EXCLUDED_RE.match(instrStr)):
      return (0, False)
   lat = max(prop.latencies.values(), default=1)
   if 'YMM' in instrStr:
      return (0, False) if (lat <= 1) else (weights[8 if (lat <= 3) else 9], True)
   return (weights[4 if (lat <= 1) else 5 if (lat <= 3) else 6], True)

def isFMAUnitUop(prop):
   # MicroArchConfig.fmaUnitBudget
   if prop.isLoadUop or prop.isStoreAddressUop or prop.isStoreDataUop or prop.divCycles or (not prop.possiblePorts):
      return False
   name = vecInstrName(prop.instr.instrStr)
   if (name is None) or name.startswith(('UCOMIS', 'COMIS')):
      return False
   return name.startswith('PCLMUL') or (('0' in prop.possiblePorts) and (vecInstrClass(prop.instr.instrStr) in ('fpAddMul', 'fpOther', 'intMul', 'aes')))

def getAccessWeight(prop, weights):
   # MicroArchConfig.accessWeights: weight of a load or store-data uop, None for other uops. A load counts with the widest vector register that the
   # instruction names, if this is wider than its memory operand; a store with what it writes (a store of a scatter: one element)
   if not (prop.isLoadUop or prop.isStoreDataUop):
      return None
   instrStr = prop.instr.instrStr
   if instrStr.startswith('PREFETCH'):
      return min(weights)
   nBytes = (accessWidth(prop.instr) or 0) // 8
   scatter = re.match(r'VP?SCATTER[DQ](D|PS|Q|PD) ', instrStr)
   if scatter and prop.isStoreDataUop:
      nBytes = 4 if scatter.group(1) in ('D', 'PS') else 8
   elif prop.isLoadUop or (not nBytes):
      nBytes = max([nBytes] + [n for reg, n in (('XMM', 16), ('YMM', 32), ('ZMM', 64)) if reg in instrStr])
   nBytes = nBytes or 8
   return next((w for n, w in zip((4, 8, 16, 32), weights) if nBytes <= n), weights[4])

def isLoopBranchUop(prop):
   # MicroArchConfig.wbNoLoopBranch: the uops of the instruction that closes the loop: a branch, possibly fused with a compare or an ALU operation, or LOOP
   # (not the stack-synchronization uop before it)
   instr = prop.instr
   return (instr.isLastDecodedInstr() and (instr.isBranchInstr or instr.macroFusedWithNextInstr) and any((p is prop) for p in instr.UopPropertiesList))

INT_DIVIDE_RE = re.compile(r'^I?DIV[ _]') # see MicroArchConfig.intDividerPort
INT_DIVIDE_NARROW_RE = re.compile(r'[(, ](R8[lh]|[RM](8|16))[,)]')
INT_DIVIDE_WIDTH_RE = re.compile(r'\([RM](8|16|32|64)')

class Scheduler:
   def __init__(self, uArchConfig: MicroArchConfig):
      self.uArchConfig = uArchConfig
      self.uops = set()
      self.portUsage = {p:0  for p in allPorts[self.uArchConfig.name]}
      self.portUsageAtStartOfCycle = {}
      self.nextP23Port = '2'
      self.nextP49Port = '4'
      self.nextP78Port = '7'
      self.uopsDispatchedInPrevCycle = [] # the port usage counter is decreased one cycle after uops are dispatched
      self.readyQueue = {p:[] for p in allPorts[self.uArchConfig.name]}
      self.readyDivUops = []
      self.portLastAssigned = {p:-1 for p in allPorts[self.uArchConfig.name]} # used as a tie-breaker on AMD CPUs
      self.nPortsAssigned = 0
      self.uopsReadyInCycle = {}
      self.nonReadyUops = [] # uops not yet added to uopsReadyInCycle (in order)
      self.pendingUops = set() # dispatched, but not finished uops
      self.nFPUopsInScheduler = 0 # see MicroArchConfig.fpSchedulerSize
      self.fpNonSchedulingQueue = deque()
      self.fpSchedulerOfPort = {p: s for s, (ports, _) in enumerate(uArchConfig.fpSchedulers) for p in ports} # MicroArchConfig.fpSchedulers
      self.nFPSchedulerUops = [0, 0] # waiting uops per scheduler
      self.fpPortUops = {p: 0 for p in self.fpSchedulerOfPort} # waiting uops per port
      self.fpNextPort = [0, 0]
      self.nLoadQueueEntries = 0 # MicroArchConfig.loadQueueSize
      self.loadQueueReleases = [] # heap of the cycles in which entries become free
      self.pendingStoreFenceUops = deque()
      self.storeUopsSinceLastStoreFence = []
      self.pendingLoadFenceUops = deque()
      self.loadUopsSinceLastLoadFence = []
      self.blockedResources = dict() # for how many remaining cycle a resource will be blocked
      self.blockedResources['div'] = 0
      self.readyIntDivUops = [] # MicroArchConfig.intDividerPort
      self.blockedResources['intDiv'] = 0
      self.dependentUops = dict() # uops that have an operand that is written by a non-executed uop
      self.allPortsList = list(allPorts[self.uArchConfig.name])
      self.hasPorts4And9 = ('4' in self.allPortsList) and ('9' in self.allPortsList)
      self.queueOfPort = {p: i for i, (ports, _) in reversed(list(enumerate(uArchConfig.schedulerQueues))) for p in ports} # MicroArchConfig.schedulerQueues
      self.queueCount = [0] * len(uArchConfig.schedulerQueues)
      self.wbTaken = {p: dict() for p in uArchConfig.wbConflictPorts} # MicroArchConfig.wbConflictPorts: result cycles taken per port
      self.wbFmaOnly = uArchConfig.wbFmaOnly # MicroArchConfig.wbFmaOnly: only results of FMA and non-FMA uops conflict
      self.wbLatClasses = uArchConfig.wbLatClasses
      self.wbWaits = {} # MicroArchConfig.wbMaxOvertakes: ready uop -> number of cycles in which its result cycle was taken
      self.wbGprOnly = uArchConfig.wbGprOnly # MicroArchConfig.wbGprOnly: only uops with a general-purpose register result conflict
      # MicroArchConfig.queueBinding
      self.binding = bool(uArchConfig.queueBinding)
      self.waitingItems = [] # those that still wait for a queue
      self.queueOfUop = {} # uops that have an entry in a queue
      self.queueHistory = deque(maxlen=(uArchConfig.queueBinding[0] if self.binding else 1)) # queueCount at the end of the last cycles
      self.budgets = [0, 0] # MicroArchConfig.vecMemBudget: the two accounts
      self.storeBudget = 0 # MicroArchConfig.vecStoreBudget: the account
      self.useStoreBudget = False # set in runSimulation if the loop has a store
      self.fmaBudget = 0 # MicroArchConfig.fmaUnitBudget: the account
      self.fmaUnitUops = {} # properties of a uop -> isFMAUnitUop
      self.accessAccount = 0 # MicroArchConfig.accessBudget
      self.codeUsesZMM = False # set in runSimulation
      self.accessWeights = {} # properties of a uop -> getAccessWeight
      self.writeBuffer = None # MicroArchConfig.storeWriteBuffer: that of the reorder buffer, set in runSimulation
      self.storeBudgetCosts = {} # properties of a uop -> getStoreBudgetCost
      self.budgetCosts = {} # properties of a uop -> what it takes from the two accounts, and the account it waits for (None: it does not wait)

   def isFull(self):
      if len(self.uops) + self.uArchConfig.issueWidth > self.uArchConfig.RSWidth:
         return True
      if self.binding:
         _, maxWaiting, size = self.uArchConfig.queueBinding
         return (len(self.waitingItems) > maxWaiting) or (sum(max(0, size - n) for n in self.queueCount[:3]) < self.uArchConfig.issueWidth)
      for c, (_, size) in zip(self.queueCount, self.uArchConfig.schedulerQueues):
         if c + self.uArchConfig.issueWidth > size:
            return True
      return False

   def getFreeLoadQueueEntries(self, clock):
      # MicroArchConfig.loadQueueSize
      if not self.uArchConfig.loadQueueSize:
         return None
      while self.loadQueueReleases and (self.loadQueueReleases[0] <= clock):
         heappop(self.loadQueueReleases)
         self.nLoadQueueEntries -= 1
      return self.uArchConfig.loadQueueSize - self.nLoadQueueEntries

   def cycle(self, clock, newUops, issueSlots):
      if clock in self.uopsReadyInCycle:
         for uop in self.uopsReadyInCycle[clock]:
            if self.isIntDivide(uop.prop):
               heappush(self.readyIntDivUops, (uop.idx, uop))
            elif uop.prop.divCycles:
               heappush(self.readyDivUops, (uop.idx, uop))
            else:
               heappush(self.readyQueue[uop.actualPort], (uop.idx, uop))
         del self.uopsReadyInCycle[clock]

      self.addNewUops(clock, newUops, issueSlots)
      self.dispatchUops(clock)
      if self.uArchConfig.fpSchedulers:
         self.moveUopsToFPSchedulers(clock)
      else:
         while self.fpNonSchedulingQueue and (self.nFPUopsInScheduler < self.uArchConfig.fpSchedulerSize):
            self.nFPUopsInScheduler += 1
            self.checkDependingUopsExecuted(self.fpNonSchedulingQueue.popleft())
      self.processPendingUops(clock)
      self.processNonReadyUops(clock)
      self.processPendingFences(clock)
      self.updateBlockedResources()

   def isIntDivide(self, prop):
      return bool(self.uArchConfig.intDividerPort and prop.divCycles and INT_DIVIDE_RE.match(prop.instr.instrStr))

   # MicroArchConfig.fpSchedulers
   def getFPPorts(self, s, uop):
      return [p for p in uop.prop.possiblePorts if p in self.uArchConfig.fpSchedulers[s][0]]

   def addToFPScheduler(self, s, uop):
      ports = self.getFPPorts(s, uop)
      nWaiting = [self.fpPortUops[p] for p in ports]
      port = ports[nWaiting.index(min(nWaiting))]
      if nWaiting.count(min(nWaiting)) > 1:
         port = ports[self.fpNextPort[s]]
         self.fpNextPort[s] ^= 1
      uop.actualPort = port
      self.portUsage[port] += 1
      self.fpPortUops[port] += 1
      self.nFPSchedulerUops[s] += 1
      self.checkDependingUopsExecuted(uop)

   def addFPUop(self, slot, uop):
      if uop.prop.isTransferUop:
         # MicroArchConfig.gprToVecNoFpEntry
         uop.actualPort = uop.prop.possiblePorts[0]
         self.portUsage[uop.actualPort] += 1
         self.checkDependingUopsExecuted(uop)
         return
      s = slot % 2
      if not self.getFPPorts(s, uop):
         s = 1 - s
      if (not self.fpNonSchedulingQueue) and (self.nFPSchedulerUops[s] < self.uArchConfig.fpSchedulers[s][1] - self.uArchConfig.issueWidth):
         self.addToFPScheduler(s, uop)
      else:
         self.fpNonSchedulingQueue.append(uop)

   def moveUopsToFPSchedulers(self, clock):
      nMoved = [0, 0]
      for i in range(4):
         if not self.fpNonSchedulingQueue:
            return
         uop = self.fpNonSchedulingQueue[0]
         n = self.nFPSchedulerUops
         first = ((i + clock) % 2) if (n[0] == n[1]) else int(n[1] < n[0])
         for s in (first, 1 - first):
            if (n[s] < self.uArchConfig.fpSchedulers[s][1]) and (nMoved[s] < 2) and self.getFPPorts(s, uop):
               break
         else:
            return
         self.fpNonSchedulingQueue.popleft()
         nMoved[s] += 1
         self.addToFPScheduler(s, uop)

   def nGPRReads(self, uop, clock):
      # MicroArchConfig.gprReadPorts: the general-purpose registers that a uop reads from the register file if it is dispatched in this cycle; the
      # same renamed operand counts once. Not read: a value from a zero idiom (except by a store-data uop), and, by a uop that is not a load,
      # store-address or store-data uop, a value that becomes ready in this cycle (bypass).
      prop = uop.prop
      isALUUop = not (prop.isLoadUop or prop.isStoreAddressUop or prop.isStoreDataUop)
      seen = []
      n = 0
      for op, renOp in zip(prop.inputOperands, uop.renamedInputOperands):
         if (not isinstance(op, RegOperand)) or (getCanonicalReg(op.reg) not in GPRegs) or any(renOp is s for s in seen):
            continue
         seen.append(renOp)
         if renOp.uop is not None:
            ready = renOp.getReadyCycle()
            if (ready is not None) and (((ready < 0) and not prop.isStoreDataUop) or (isALUUop and (ready >= clock))):
               continue
         n += 1
      return n

   def getBudgetCosts(self, prop):
      # MicroArchConfig.vecMemBudget
      costs = self.budgetCosts.get(prop)
      if costs is None:
         w = self.uArchConfig.vecMemWeights
         wide = 'M256' in prop.instr.instrStr
         if prop.isLoadUop:
            costs = (w[0], self.uArchConfig.memBudgetWeights[0], 1) if wide else (w[1], 0, None)
         elif prop.isStoreDataUop:
            costs = (w[2], self.uArchConfig.memBudgetWeights[1], 1) if wide else (w[3], 0, None)
         elif isBudgetVecOp(prop):
            costs = (100, 0, 0)
         else:
            costs = (0, 0, None)
         self.budgetCosts[prop] = costs
      return costs

   def getStoreBudgetCost(self, prop):
      cost = self.storeBudgetCosts.get(prop)
      if cost is None:
         cost = self.storeBudgetCosts[prop] = getStoreBudgetCost(prop, self.uArchConfig.vecStoreBudget)
      return cost

   def getAccessWeight(self, prop):
      if prop not in self.accessWeights:
         self.accessWeights[prop] = getAccessWeight(prop, self.uArchConfig.accessWeights[1 if self.codeUsesZMM else 0])
      return self.accessWeights[prop]

   def usesFMAUnit(self, prop):
      res = self.fmaUnitUops.get(prop)
      if res is None:
         res = self.fmaUnitUops[prop] = isFMAUnitUop(prop)
      return res

   def mayDispatch(self, uop):
      if self.useStoreBudget and (self.storeBudget <= 0) and self.getStoreBudgetCost(uop.prop)[1]:
         return False
      if not self.uArchConfig.vecMemBudget:
         return True
      account = self.getBudgetCosts(uop.prop)[2]
      return (account is None) or (self.budgets[account] > 0)

   def dispatchUops(self, clock):
      applicablePorts = self.allPortsList[:]

      if self.hasPorts4And9 and self.readyQueue['4'] and self.readyQueue['9']:
         # two stores can be executed in the same cycle if they access the same cache line; see 'Paired Stores' in the optimization manual
         uop4 = self.readyQueue['4'][0][1]
         uop9 = self.readyQueue['9'][0][1]
         addr4 = uop4.storeBufferEntry.abstractAddress
         addr9 = uop9.storeBufferEntry.abstractAddress
         if areInDifferentLines(addr4, addr9, self.uArchConfig):
            if uop4.idx <= uop9.idx:
               applicablePorts.remove('9')
            else:
               applicablePorts.remove('4')

      if self.uArchConfig.slow256BitMemAcc and self.readyQueue['2'] and self.readyQueue['3']:
         uop2 = self.readyQueue['2'][0][1]
         uop3 = self.readyQueue['3'][0][1]
         if uop2.prop.isLoadUop and uop3.prop.isLoadUop and (('M256' in uop2.instrI.instr.instrStr) or ('M256' in uop3.instrI.instr.instrStr)):
            applicablePorts.remove('3' if uop2.idx < uop3.idx else '2')

      vecMemBudget = self.uArchConfig.vecMemBudget
      if self.useStoreBudget:
         self.storeBudget = min(self.storeBudget + self.uArchConfig.vecStoreBudget[0], self.uArchConfig.vecStoreBudget[1])
      if vecMemBudget:
         self.budgets = [min(b + vecMemBudget, self.uArchConfig.vecMemBudgetCap) for b in self.budgets]
         # loads and stores before the operations (which wait for what is left), each by the age of the oldest ready uop
         applicablePorts.sort(key=lambda p: (p in ('0', '1', '5'), self.readyQueue[p][0][0] if self.readyQueue[p] else 0))

      fmaUnitBudget = self.uArchConfig.fmaUnitBudget
      if fmaUnitBudget:
         self.fmaBudget = min(self.fmaBudget + fmaUnitBudget[0], fmaUnitBudget[1])

      accessBudget = self.uArchConfig.accessBudget
      if accessBudget:
         self.accessAccount = min(self.accessAccount + accessBudget[0], accessBudget[1])

      gprReadsLeft = self.uArchConfig.gprReadPorts
      if gprReadsLeft and not vecMemBudget:
         # MicroArchConfig.gprReadPorts: ALU ports first, then load, store-data and store-address ports (with vecMemBudget: in its order)
         cfg = self.uArchConfig
         applicablePorts.sort(key=lambda p: 3 if p in cfg.storeAddrPorts else 2 if p in cfg.storeDataPorts else 1 if p in cfg.loadPorts else 0)

      uopsDispatched = []
      for port in applicablePorts:
         queue = self.readyQueue[port]
         if (port == self.uArchConfig.dividerPort and (not self.blockedResources['div']) and self.readyDivUops
               and ((not self.readyQueue[port]) or self.readyDivUops[0][0] < self.readyQueue[port][0][0])):
            queue = self.readyDivUops
         if (port == self.uArchConfig.intDividerPort and (not self.blockedResources['intDiv']) and self.readyIntDivUops
               and ((not queue) or self.readyIntDivUops[0][0] < queue[0][0])):
            queue = self.readyIntDivUops
         if self.blockedResources.get('port' + port):
            continue
         if self.binding and (port == 'q') and any(((u.actualPort == 'd') and not (u.prop.isUnqueued or ({'b', 'c'} & set(u.prop.possiblePorts))))
                                                   for u in uopsDispatched):
            continue # MicroArchConfig.queueBinding
         if not queue:
            continue
         if accessBudget and (self.accessAccount <= 0) and (self.getAccessWeight(queue[0][1].prop) is not None):
            continue # MicroArchConfig.accessBudget
         if self.uArchConfig.gprReadPorts:
            # MicroArchConfig.gprReadPorts: the oldest ready uop decides, also if a younger one is dispatched, or none
            nReads = self.nGPRReads(queue[0][1], clock)
            if nReads > gprReadsLeft:
               continue
            gprReadsLeft -= nReads

         if port in self.wbTaken:
            # MicroArchConfig.wbConflictPorts: the oldest ready uop whose result cycle is free on this port
            taken = self.wbTaken[port]
            uop = None
            for e in sorted(queue):
               if (vecMemBudget or self.useStoreBudget) and not self.mayDispatch(e[1]):
                  continue
               if fmaUnitBudget and (self.fmaBudget < fmaUnitBudget[2]) and self.usesFMAUnit(e[1].prop):
                  continue
               lats = e[1].prop.latencies
               # MicroArchConfig.wbFirstResult: the first result (only latencies of 0, e.g., LEA of a register alone: the cycle of the dispatch)
               l = min((l for l in lats.values() if l), default=0) if self.uArchConfig.wbFirstResult else max(lats.values(), default=0)
               wbCycle = (clock + l) if lats else None
               if self.binding and e[1].prop.isUnqueued: # AMD: no result of uops that only stand for lost cycles
                  wbCycle = None
               if self.wbGprOnly: # MicroArchConfig.wbGprOnly: the cycle in which the general-purpose register result is written
                  gl = [l for o, l in lats.items() if isinstance(o, RegOperand) and getCanonicalReg(o.reg) in GPRegs]
                  if self.uArchConfig.wbFlags and not gl: # MicroArchConfig.wbFlags
                     gl = [l for o, l in lats.items() if isinstance(o, FlagOperand)]
                  wbCycle = (clock + (min(gl) if self.uArchConfig.wbFirstResult else max(gl))) if gl else None
               if self.uArchConfig.wbNoLoopBranch and isLoopBranchUop(e[1].prop): # MicroArchConfig.wbNoLoopBranch
                  wbCycle = None
               cls = e[1].prop.instr.instrStr.upper().startswith(('VFM', 'VFNM')) if self.wbFmaOnly else 0
               if self.wbLatClasses and not cls and wbCycle is not None and wbCycle > clock + 1: cls = 2 # MicroArchConfig.wbLatClasses
               if (wbCycle is None) or not (taken.get(wbCycle, set()) - ({cls} if self.wbFmaOnly else set())):
                  uop = e[1]
                  queue.remove(e); heapify(queue)
                  if wbCycle is not None:
                     taken.setdefault(wbCycle, set()).add(cls)
                  break
               if self.uArchConfig.wbMaxOvertakes is not None:
                  # MicroArchConfig.wbMaxOvertakes: cycles in which the uop waited for a free result cycle
                  self.wbWaits[e[1]] = self.wbWaits.get(e[1], 0) + 1
                  if self.wbWaits[e[1]] > self.uArchConfig.wbMaxOvertakes:
                     break
            if clock % 64 == 0:
               for c in [c for c in taken if c < clock]: del taken[c]
            if uop is None:
               continue
            self.wbWaits.pop(uop, None)
         elif (vecMemBudget or self.useStoreBudget) and not self.mayDispatch(queue[0][1]):
            # the oldest ready uop that does not wait for the account
            e = min((e for e in queue if self.mayDispatch(e[1])), default=None)
            if e is None:
               continue
            uop = e[1]
            queue.remove(e); heapify(queue)
         else:
            uop = heappop(queue)[1]

         if vecMemBudget:
            c0, c1, _ = self.getBudgetCosts(uop.prop)
            self.budgets[0] -= c0
            self.budgets[1] -= c1
         if self.useStoreBudget:
            self.storeBudget -= self.getStoreBudgetCost(uop.prop)[0]

         if fmaUnitBudget and (uop.prop.isLoadUop or uop.prop.isStoreDataUop or self.usesFMAUnit(uop.prop)):
            self.fmaBudget -= fmaUnitBudget[2]

         if accessBudget:
            self.accessAccount -= self.getAccessWeight(uop.prop) or 0

         uop.dispatched = clock
         self.uops.remove(uop)
         q = self.queueOfPort.get(port)
         if (q is not None) and (not self.binding):
            self.queueCount[q] -= 1
         if uop.prop.isTransferUop:
            pass
         elif port in self.fpSchedulerOfPort:
            self.nFPSchedulerUops[self.fpSchedulerOfPort[port]] -= 1
            self.fpPortUops[port] -= 1
         elif self.uArchConfig.fpSchedulerSize and (port in self.uArchConfig.fpSchedulerPorts):
            self.nFPUopsInScheduler -= 1
         uopsDispatched.append(uop)
         self.pendingUops.add(uop)
         if uop.prop.isLoadUop and self.uArchConfig.loadQueueSize:
            heappush(self.loadQueueReleases, clock + self.uArchConfig.loadQueueHold +
                     (self.uArchConfig.complexAddressLoadDelay if hasDelayedAddress(uop.prop.memAddr, self.uArchConfig) else 0))

         if self.isIntDivide(uop.prop):
            self.blockedResources['intDiv'] += uop.prop.divCycles
            if self.uArchConfig.intDividerPortCyclesBySize:
               width = INT_DIVIDE_WIDTH_RE.search(uop.prop.instr.instrStr).group(1)
               self.blockedResources['port' + port] = 1 + self.uArchConfig.intDividerPortCyclesBySize[{'32': 1, '64': 2}.get(width, 0)]
            else:
               narrow = INT_DIVIDE_NARROW_RE.search(uop.prop.instr.instrStr)
               self.blockedResources['port' + port] = 1 if narrow else self.uArchConfig.intDividerPortCycles
         else:
            self.blockedResources['div'] += uop.prop.divCycles
         splitPattern = uop.prop.instr.splitLoadPattern
         if uop.prop.isLoadUop and splitPattern and splitPattern[uop.instrI.rnd % len(splitPattern)]:
            # a load that crosses a 64-byte line (see MicroArchConfig.splitLoadCycles)
            self.blockedResources['port' + port] = self.uArchConfig.splitLoadCycles
         if self.uArchConfig.foldedShiftPortCycles and uop.foldedInputs and FOLDED_SHIFT_RE.match(uop.prop.instr.instrStr):
            self.blockedResources['port' + port] = self.uArchConfig.foldedShiftPortCycles
         if self.uArchConfig.slow256BitMemAcc and (port == '4') and ('M256' in uop.instrI.instr.instrStr):
            self.blockedResources['port' + port] = 2

      for uop in self.uopsDispatchedInPrevCycle:
         self.portUsage[uop.actualPort] -= 1
         if uop in self.queueOfUop:
            self.queueCount[self.queueOfUop.pop(uop)] -= 1
      self.uopsDispatchedInPrevCycle = uopsDispatched
      if self.binding:
         self.queueHistory.append(list(self.queueCount))


   def finishBlockedLoad(self, clock, uop):
      # MicroArchConfig.storeWriteBuffer: computes when the value of a blocked load is ready, once the store that it waits for has entered the write buffer
      # (before: returns False)
      store = uop.blockingStore
      if (store.entered is None) or (clock < store.entered + 1):
         return False
      extra = store.nWaitingLoads // 2 - 1 # because of the other loads that waited for the store
      hasWaited = False
      for renOp in uop.renamedOutputOperands:
         ready, waited = self.writeBuffer.getReadyCycle(uop, uop.prop.latencies.get(renOp.nonRenamedOperand, 1))
         if waited:
            ready += extra
            hasWaited = True
            uop.blockedLoadFinished = max(uop.blockedLoadFinished or 0, ready + 1)
            if uop.prop.forwardDelay > 6:
               ready += 2
         renOp.setReadyCycle(ready)
      store.nWaitingLoads += hasWaited
      return True

   def processPendingUops(self, clock):
      for uop in sorted(self.pendingUops, key=attrgetter('idx')): # program order (iterating over the set itself would make the result depend on memory addresses)
         finishTime = uop.dispatched + ((self.uArchConfig.storeDataFinish if uop.prop.isStoreDataUop else None) or 2)
         if uop.prop.isFirstUopOfInstr and (uop.prop.instr.TP is not None):
            finishTime = max(finishTime, uop.dispatched + uop.prop.instr.TP)

         if (uop.blockingStore is not None) and (not self.finishBlockedLoad(clock, uop)):
            continue
         notFinished = False
         for renOutOp in uop.renamedOutputOperands:
            readyCycle = renOutOp.getReadyCycle()
            if readyCycle is None:
               notFinished = True
               break
            finishTime = max(finishTime, readyCycle)
         if notFinished:
            continue
         if uop.blockedLoadFinished is not None:
            finishTime = uop.blockedLoadFinished
            if uop.prop.isFirstUopOfInstr and (uop.prop.instr.TP is not None): # (as for every other uop: XSAVE, XRSTOR)
               finishTime = max(finishTime, uop.dispatched + uop.prop.instr.TP)

         if uop.prop.isStoreAddressUop:
            addrReady = uop.dispatched + 5 # ToDo
            uop.storeBufferEntry.addressReadyCycle = addrReady
            finishTime = max(finishTime, addrReady)
         if uop.prop.isStoreDataUop:
            dataReady = uop.dispatched + 1 # ToDo
            uop.storeBufferEntry.dataReadyCycle = dataReady
            finishTime = max(finishTime, dataReady)

         for depUop in self.dependentUops.pop(uop, []):
            self.checkDependingUopsExecuted(depUop)

         self.pendingUops.remove(uop)
         uop.executed = finishTime

   def processPendingFences(self, clock):
      for queue, uopsSinceLastFence in [(self.pendingLoadFenceUops, self.loadUopsSinceLastLoadFence),
                                        (self.pendingStoreFenceUops, self.storeUopsSinceLastStoreFence)]:
         if queue:
            executedCycle = queue[0].executed
            if (executedCycle is not None) and executedCycle <= clock:
               queue.popleft()
               del uopsSinceLastFence[:]


   def processNonReadyUops(self, clock):
      newReadyUops = set()
      for uop in self.nonReadyUops:
         if self.checkUopReady(clock, uop):
            newReadyUops.add(uop)
      self.nonReadyUops = [u for u in self.nonReadyUops if (u not in newReadyUops)]


   def updateBlockedResources(self):
      for r in self.blockedResources.keys():
         self.blockedResources[r] = max(0, self.blockedResources[r] - 1)

   # adds ready uops to self.uopsReadyInCycle
   def checkUopReady(self, clock, uop):
      if uop.readyForDispatch is not None:
         return True

      if uop.prop.instr.isLoadSerializing:
         if uop.prop.isFirstUopOfInstr and (self.pendingLoadFenceUops[0] != uop or
                                               any((uop2.executed is None) or (uop2.executed > clock) for uop2 in self.loadUopsSinceLastLoadFence)):
            return False
      elif uop.prop.instr.isStoreSerializing:
         if uop.prop.isFirstUopOfInstr and (self.pendingStoreFenceUops[0] != uop or
                                               any((uop2.executed is None) or (uop2.executed > clock) for uop2 in self.storeUopsSinceLastStoreFence)):
            return False
      else:
         if uop.prop.isLoadUop and self.pendingLoadFenceUops and self.pendingLoadFenceUops[0].idx < uop.idx:
            return False
         if (uop.prop.isStoreDataUop or uop.prop.isStoreAddressUop) and self.pendingStoreFenceUops and self.pendingStoreFenceUops[0].idx < uop.idx:
            return False

      # the limit may be a fraction of a cycle; for integers, this is the same as checking for '> 0'
      if uop.prop.isFirstUopOfInstr and self.blockedResources.get(uop.prop.instr.TPKey, 0) >= 1:
         return False
      if uop.prop.isFirstUopOfInstr and uop.prop.instr.storeCommitCycles and self.blockedResources.get('storeCommit', 0) >= 1:
         return False

      readyForDispatchCycle = self.getReadyForDispatchCycle(clock, uop)
      if readyForDispatchCycle is None:
         return False

      uop.readyForDispatch = readyForDispatchCycle
      self.uopsReadyInCycle.setdefault(readyForDispatchCycle, []).append(uop)

      if uop.prop.isFirstUopOfInstr and (uop.prop.instr.TP is not None):
         self.blockedResources[uop.prop.instr.TPKey] = self.blockedResources.get(uop.prop.instr.TPKey, 0) + uop.prop.instr.TP
      if uop.prop.isFirstUopOfInstr and uop.prop.instr.storeCommitCycles:
         # unlike TP, this does not delay the retirement of the instruction (stores leave the store queue after they retire)
         self.blockedResources['storeCommit'] = self.blockedResources.get('storeCommit', 0) + uop.prop.instr.storeCommitCycles

      if uop.prop.isLoadUop:
         self.loadUopsSinceLastLoadFence.append(uop)
      if uop.prop.isStoreDataUop or uop.prop.isStoreAddressUop:
         self.storeUopsSinceLastStoreFence.append(uop)

      return True

   def getPortsForRank(self, uop):
      # MicroArchConfig.portRankWindow, portRankEliminated: the ports with which a uop counts for the uops after it (None: it does not count)
      if not self.uArchConfig.portRankEliminated:
         return None if uop.eliminated else uop.prop.possiblePorts
      return uop.prop.possiblePorts or uop.prop.instr.eliminatedPorts

   # MicroArchConfig.queueBinding: the (fused) uops of the new group and those that wait, in program order, that get their queues and ports in this cycle
   def bindToQueues(self, clock, newUops, issueSlots):
      size = self.uArchConfig.queueBinding[2]
      old = self.queueHistory[0] if (len(self.queueHistory) == self.queueHistory.maxlen) else [0] * len(self.queueCount)
      newItems = []
      for issueSlot, fusedUop in zip(issueSlots, newUops):
         item = self.getQueueItem(fusedUop, issueSlot)
         prev = newItems[-1] if newItems else None
         if item.isStore and (prev is not None) and prev.queues and (prev.fusedUop.getUnfusedUops()[0].instrI is fusedUop.getUnfusedUops()[0].instrI):
            item.follows = prev # a read-modify-write
            item.isStore = False
            item.queues = set()
            prev.queues = (prev.queues & {0, 1, 2}) or prev.queues
         newItems.append(item)

      # items without a class: the queues of their addresses (a read-modify-write counts once: its store address has other ports)
      memItems = [item for item in newItems if item.usesLoadPort or (item.hasStoreAddr and (item.follows is None))]
      candidates = sorted(sorted(range(3), key=lambda q: (old[q], q))[:max(1, len(memItems))])
      items = self.waitingItems + newItems
      withClass = [item for item in items if item.queues]
      for n in range(len(withClass), -1, -1):
         queues = self.assignQueues(withClass[:n], old, size)
         if queues is not None:
            break
      for item, queue in zip(withClass, queues):
         item.queue = queue
      waiting = set(withClass[n:])
      self.waitingItems = [item for item in items if (item in waiting) or (item.follows in waiting)]
      # (those that wait are not counted here)
      for k, item in enumerate(item for item in memItems if item not in self.waitingItems):
         if not item.queues:
            item.queue = candidates[k % len(candidates)]
      return [item for item in items if not ((item in waiting) or (item.follows in waiting))]

   def getQueueItem(self, fusedUop, issueSlot):
      item = QueueItem()
      item.fusedUop = fusedUop
      item.issueSlot = issueSlot
      item.uops = [u for u in fusedUop.getUnfusedUops() if u.prop.possiblePorts and (not u.eliminated) and (not u.prop.isUnqueued)]
      item.aluUop = None
      item.usesLoadPort = item.hasStoreAddr = False
      hasStoreData = False
      for uop in item.uops:
         ports = uop.prop.possiblePorts
         item.usesLoadPort = item.usesLoadPort or any((p in self.uArchConfig.loadPorts) for p in ports)
         item.hasStoreAddr = item.hasStoreAddr or uop.prop.isStoreAddressUop
         if (not any((p in self.uArchConfig.loadPorts) for p in ports)) and any((p in 'abcdq') for p in ports):
            item.aluUop = uop
         if uop.prop.isStoreDataUop and any((p in 'st') for p in ports):
            hasStoreData = True
      item.follows = item.queue = None
      item.isBranch = item.isALUBranch = item.isStore = False
      item.queues = set()
      if item.aluUop is not None:
         ports = item.aluUop.prop.possiblePorts
         item.queues = {self.queueOfPort[p] for p in ports if p in 'abcdq'}
         item.isBranch = ('q' in ports) and ('d' not in ports)
         item.isALUBranch = ('d' in ports) and (('q' in ports) or (('b' not in ports) and ('c' not in ports)))
      elif hasStoreData:
         item.isStore = True
         item.queues = {0, 1, 2}
      return item

   def assignQueues(self, run, old, size):
      # the queues of the items, or None if they do not all get one in this cycle
      openQueues = [{q for q in item.queues if self.queueCount[q] < size} for item in run]
      if not all(openQueues):
         return None
      if self.uArchConfig.gprToVecOnePerCycle and (sum(item.fusedUop.getUnfusedUops()[0].prop.instr.isGPRToVec for item in run) > 1):
         return None
      result = [None] * len(run)
      used = []
      free = []
      for i, item in enumerate(run):
         if len(item.queues) == 1:
            result[i] = next(iter(item.queues))
            used.append(result[i])
         else:
            free.append(i)
      if any((used.count(q) > 2) for q in used):
         return None
      nPlaces = len(self.queueCount) - len(set(used))
      if len(free) > nPlaces:
         i = next((i for i in free if run[i].isBranch and (3 in openQueues[i])), None)
         if i is not None:
            result[i] = 3
            free.remove(i)
            for j in free:
               if run[j].isBranch or run[j].isALUBranch:
                  openQueues[j].discard(3)
      for _ in range(2):
         if len(free) > nPlaces:
            i = next((i for i in free if run[i].isStore), None)
            if i is not None:
               result[i] = min(openQueues[i], key=lambda q: (old[q], q))
               free.remove(i)
      if len(free) > nPlaces:
         return None
      taken = set()
      for i in sorted(free, key=lambda i: len(openQueues[i])):
         candidates = openQueues[i] - set(used) - taken
         if not candidates:
            return None
         taken.add(min(candidates, key=lambda q: (old[q], q)))

      def deal(k, left):
         # the lowest-numbered queue for each item with which the later ones can still be served
         if k == len(free):
            return []
         for q in sorted(left & openQueues[free[k]]):
            rest = deal(k + 1, left - {q})
            if rest is not None:
               return [q] + rest
         return None

      for i, q in zip(free, deal(0, taken)):
         result[i] = q
      return result

   def addEntries(self, clock, item):
      # MicroArchConfig.queueBinding: the entries of an item in its queue
      if item.queues or (item.follows is not None):
         queue = item.queue if (item.follows is None) else item.follows.queue
         for uop in item.uops:
            if any((p in FP_PORTS) for p in uop.prop.possiblePorts):
               continue
            if uop.prop.isLoadUop or uop.prop.isStoreAddressUop:
               ready = [op.getReadyCycle() for op in uop.renamedInputOperands]
               if all(((r is not None) and (r <= clock + self.uArchConfig.issueDispatchDelay)) for r in ready):
                  continue
            self.queueOfUop[uop] = queue
            self.queueCount[queue] += 1
      elif item.queue is not None:
         uop = next((u for u in item.uops if any((p in self.uArchConfig.loadPorts) for p in u.prop.possiblePorts)), None)
         if uop is not None:
            self.queueOfUop[uop] = item.queue
            self.queueCount[item.queue] += 1

   def addNewUops(self, clock, newUops, issueSlots):
      boundPorts = {} # MicroArchConfig.queueBinding: ALU part -> port
      if self.binding:
         items = self.bindToQueues(clock, newUops, issueSlots)
         newUops = [item.fusedUop for item in items]
         issueSlots = [item.issueSlot for item in items]
         for item in items:
            self.addEntries(clock, item)
            if item.aluUop is not None:
               boundPorts[item.aluUop] = next(p for p in 'abcdq' if (p in item.aluUop.prop.possiblePorts) and (self.queueOfPort[p] == item.queue))
      self.portUsageAtStartOfCycle[clock] = dict(self.portUsage)
      portCombinationsInCurCycle = {}
      groupPortUsage = {} # MicroArchConfig.aguGroupPort: uops of this group per port
      rankWindow = self.uArchConfig.portRankWindow
      if rankWindow:
         # MicroArchConfig.portRankWindow: the possible ports of the uops in each slot
         portsInSlot = [[frozenset(ports) for uop in fusedUop.getUnfusedUops() for ports in [self.getPortsForRank(uop)] if ports] for fusedUop in newUops]
      nTakenBranches = 0
      for issueSlot, fusedUop in enumerate(newUops):
         for uop in fusedUop.getUnfusedUops():
            if (not uop.prop.possiblePorts) or uop.eliminated:
               continue
            if any((p in self.fpSchedulerOfPort) for p in uop.prop.possiblePorts):
               self.uops.add(uop)
               self.addFPUop(issueSlots[issueSlot], uop)
               continue
            if uop in boundPorts:
               port = boundPorts[uop]
            elif len(uop.prop.possiblePorts) == 1:
               port = uop.prop.possiblePorts[0]
               if self.uArchConfig.secondTakenBranchPort and getattr(uop.prop.instr, 'isTakenBranchUopInstr', False):
                  if (nTakenBranches % 2 == 1) and (self.portUsage[self.uArchConfig.secondTakenBranchPort] < self.portUsage[port]):
                     port = self.uArchConfig.secondTakenBranchPort # MicroArchConfig.secondTakenBranchPort
                  nTakenBranches += 1
            elif self.uArchConfig.simplePortAssignment:
               port = random.choice(uop.prop.possiblePorts)
            elif self.uArchConfig.isAMD or (self.uArchConfig.portAssignment == 'leastLoaded'):
               # least-loaded applicable port; ties are broken in favor of the port that was not used for the longest time
               if self.uArchConfig.aguGroupPort and all((p in self.uArchConfig.loadPorts) for p in uop.prop.possiblePorts):
                  port = min(uop.prop.possiblePorts, key=lambda p: (groupPortUsage.get(p, 0), p != self.uArchConfig.aguGroupPort, self.portLastAssigned[p]))
               else:
                  port = min(uop.prop.possiblePorts, key=lambda p: (self.portUsage[p], self.portLastAssigned[p]))
               self.nPortsAssigned += 1
               self.portLastAssigned[port] = self.nPortsAssigned
            elif (self.uArchConfig.portAssignment == 'ICL') or ((self.uArchConfig.portAssignment is None) and len(allPorts[self.uArchConfig.name]) == 10):
               applicablePortUsages = [(p,u) for p, u in self.portUsageAtStartOfCycle.get(clock-1, self.portUsageAtStartOfCycle[clock]).items()
                                       if p in uop.prop.possiblePorts]
               sortedPortUsages = sorted(applicablePortUsages, key=lambda x: (x[1], -int(x[0], 16)))
               minPortUsage = sortedPortUsages[0][1]
               sortedPorts = [p for p, u in sortedPortUsages if u < minPortUsage + 5]

               PC = frozenset(uop.prop.possiblePorts)
               nPC = portCombinationsInCurCycle.get(PC, 0)
               portCombinationsInCurCycle[PC] = nPC + 1

               if uop.prop.possiblePorts == ['2', '3']:
                  port = self.nextP23Port
                  self.nextP23Port = '3' if (self.nextP23Port == '2') else '2'
               elif uop.prop.possiblePorts == ['4', '9']:
                  port = self.nextP49Port
                  self.nextP49Port = '9' if (self.nextP49Port == '4') else '4'
               elif uop.prop.possiblePorts == ['7', '8']:
                  port = self.nextP78Port
                  self.nextP78Port = '8' if (self.nextP78Port == '7') else '7'
               elif rankWindow:
                  firstSlot = max(0, issueSlot - rankWindow)
                  port = sortedPorts[(firstSlot + sum(slotPorts.count(PC) for slotPorts in portsInSlot[firstSlot:issueSlot])) % len(sortedPorts)]
               elif issueSlot == 4:
                  port = sortedPorts[0]
               elif (issueSlot == 3) and (nPC == 0) and (len(sortedPorts) > 1):
                  port = sortedPorts[1]
               else:
                  port = sortedPorts[nPC % len(sortedPorts)]
            elif len(allPorts[self.uArchConfig.name]) == 8:
               applicablePortUsages = [(p,u) for p, u in self.portUsageAtStartOfCycle[clock].items() if p in uop.prop.possiblePorts]
               minPort, minPortUsage = min(applicablePortUsages, key=lambda x: (x[1], -int(x[0], 16))) # port with minimum usage so far

               if uop.prop.possiblePorts == ['2', '3']:
                  port = self.nextP23Port
                  self.nextP23Port = '3' if (self.nextP23Port == '2') else '2'
               elif issueSlot % 2 == 0:
                  port = minPort
               else:
                  remApplicablePortUsages = [(p, u) for p, u in applicablePortUsages if p != minPort]
                  min2Port, min2PortUsage = min(remApplicablePortUsages, key=lambda x: (x[1], -int(x[0], 16))) # port with second smallest usage so far
                  if min2PortUsage >= minPortUsage + 3:
                     port = minPort
                  else:
                     port = min2Port
            else:
               applicablePortUsages = [(p,u) for p, u in self.portUsageAtStartOfCycle[clock].items() if p in uop.prop.possiblePorts]
               minPort, minPortUsage = min(applicablePortUsages, key=lambda x: (x[1], int(x[0], 16)))

               if uop.prop.possiblePorts == ['2', '3']:
                  port = self.nextP23Port
                  self.nextP23Port = '3' if (self.nextP23Port == '2') else '2'
               elif any((abs(u1-u2) >= 3) for _, u1 in applicablePortUsages for _, u2 in applicablePortUsages):
                  port = minPort
               elif uop.prop.possiblePorts == ['0', '1', '5']:
                  if minPort == '0':
                     port = ['0', '5', '1', '0'][issueSlot]
                  elif minPort == '1':
                     port = ['1', '5', '0', '1'][issueSlot]
                  elif minPort == '5':
                     port = ['5', '1', '0', '5'][issueSlot]
               else:
                  if issueSlot % 2 == 0:
                     port = minPort
                  else:
                     maxPort, _ = max(applicablePortUsages, key=lambda x: (x[1], int(x[0], 16)))
                     port = maxPort

            uop.actualPort = port
            groupPortUsage[port] = groupPortUsage.get(port, 0) + 1
            self.portUsage[port] += 1
            self.uops.add(uop)
            self.nLoadQueueEntries += uop.prop.isLoadUop
            q = self.queueOfPort.get(port)
            if (q is not None) and (not self.binding):
               self.queueCount[q] += 1

            if self.uArchConfig.fpSchedulerSize and (port in self.uArchConfig.fpSchedulerPorts):
               if self.fpNonSchedulingQueue or (self.nFPUopsInScheduler >= self.uArchConfig.fpSchedulerSize):
                  self.fpNonSchedulingQueue.append(uop)
               else:
                  self.nFPUopsInScheduler += 1
                  self.checkDependingUopsExecuted(uop)
            else:
               self.checkDependingUopsExecuted(uop)

            if uop.prop.isFirstUopOfInstr:
               if uop.prop.instr.isStoreSerializing:
                  self.pendingStoreFenceUops.append(uop)
               if uop.prop.instr.isLoadSerializing:
                  self.pendingLoadFenceUops.append(uop)

   # checks if uop depends on a uop for which the finish time has not been determined yet;
   # in this case, it is added to self.dependentUops for this uop;
   # otherwise, it is added to self.nonReadyUops
   def checkDependingUopsExecuted(self, uop):
      for renInpOp in uop.renamedInputOperands:
         if (renInpOp.getReadyCycle() is None) and renInpOp.uop and (renInpOp.uop.executed is None):
            self.dependentUops.setdefault(renInpOp.uop, []).append(uop)
            return
      self.nonReadyUops.append(uop)

   def getReadyForDispatchCycle(self, clock, uop):
      opReadyCycle = -1
      fastAddInput = False # MicroArchConfig.fastAddDelaysAllInputs
      clusterDelay = 0 # MicroArchConfig.clusterBypassDelay
      # MicroArchConfig.vecBypassCosts: the largest cost of a value, and the last operand from memory
      vecCosts = None
      vecCost = 0
      memReadyCycle = -1
      if self.uArchConfig.vecBypassCosts and isVecOp(uop.prop.instr.instrStr) and not (uop.prop.isLoadUop or uop.prop.isStoreAddressUop
                                                                                        or uop.prop.isStoreDataUop):
         vecCosts = self.uArchConfig.vecBypassCosts[vecReaderRow(uop)]
         if BLENDV_RE.match(uop.prop.instr.instrStr) is None:
            vecCost = max([vecCosts[vecValueClass(o)] for o in uop.oldDests], default=0)
      for inpIdx, renInpOp in enumerate(uop.renamedInputOperands):
         r = renInpOp.getReadyCycle()
         if r is None:
            return None
         if (self.uArchConfig.shaSrcBypassDelay and (renInpOp.uop is not None) and (not renInpOp.uop.prop.isLoadUop)
               and uop.prop.instr.instrStr.startswith('SHA1RNDS4') and not renInpOp.uop.prop.instr.instrStr.startswith('SHA1RNDS4')):
            inp = uop.prop.inputOperands[inpIdx]
            if isinstance(inp, RegOperand) and all(getattr(o, 'reg', None) != inp.reg for o in uop.prop.outputOperands):
               r += self.uArchConfig.shaSrcBypassDelay
         if (uop.foldedInputs is not None) and any(o is renInpOp for o in uop.foldedInputs):
            r += getFoldedInputDelay(uop.prop, self.uArchConfig)
         if self.uArchConfig.domainBypassDelay and (renInpOp.uop is not None) and (not renInpOp.uop.prop.isLoadUop) and (not uop.prop.isStoreDataUop):
            dp = vectorDomain(renInpOp.uop.prop.instr.instrStr)
            dc = vectorDomain(uop.prop.instr.instrStr)
            if dp and dc and (dp != dc):
               r += self.uArchConfig.domainBypassDelay
         if self.uArchConfig.domainBypassDelayMap and (renInpOp.uop is not None) and (not renInpOp.uop.prop.isLoadUop) and (not uop.prop.isStoreDataUop):
            pStr = renInpOp.uop.prop.instr.instrStr
            dp = vectorDomain(pStr)
            dc = vectorDomain(uop.prop.instr.instrStr)
            if self.uArchConfig.scalarMoveIntDomain:
               if dp and isScalarVecMove(pStr): dp = 'int'
               if dc and isScalarVecMove(uop.prop.instr.instrStr): dc = 'int'
            if dp and dc and (dp != dc):
               pm = pStr.split(' ')[0]
               if pm.startswith('V'): pm = pm[1:]
               for a, b, pre, d in self.uArchConfig.domainBypassDelayMap:
                  if a == dp and b == dc and pm.startswith(pre):
                     r += d
                     break
         if (self.uArchConfig.aesBypassDelay and (renInpOp.uop is not None) and (not renInpOp.uop.prop.isLoadUop) and (not uop.prop.isStoreDataUop)
               and isVecOp(renInpOp.uop.prop.instr.instrStr) and isVecOp(uop.prop.instr.instrStr)
               and (isAES(renInpOp.uop.prop.instr.instrStr) != isAES(uop.prop.instr.instrStr))):
            r += self.uArchConfig.aesBypassDelay
         if (self.uArchConfig.fastAddBypassDelay and (renInpOp.uop is not None) and (not renInpOp.uop.prop.isLoadUop)
               and (not uop.prop.isStoreDataUop) and isFastAdd(renInpOp.uop.prop.instr.instrStr) and not isFastAdd(uop.prop.instr.instrStr)
               and not isinstance(renInpOp.uop, StackSyncUop)):
            if self.uArchConfig.fastAddDelaysAllInputs:
               fastAddInput = True
            else:
               r += self.uArchConfig.fastAddBypassDelay
         if (self.uArchConfig.clusterBypassDelay and (renInpOp.uop is not None) and (not renInpOp.uop.prop.isLoadUop)
               and (not uop.prop.isLoadUop) and (not uop.prop.isStoreDataUop) and crossesClusters(renInpOp.uop, uop)):
            clusterDelay = self.uArchConfig.clusterBypassDelay * (2 if ROUND_RE.match(uop.prop.instr.instrStr) else 1)
         if vecCosts:
            cls = vecValueClass(renInpOp)
            if (renInpOp.uop is None) and (vecInstrName(uop.prop.instr.instrStr) in self.uArchConfig.zeroLiveInOperands):
               cls = 5
            if cls == 0:
               memReadyCycle = max(memReadyCycle, r)
               continue
            inp = uop.prop.inputOperands[inpIdx]
            if not (isinstance(inp, RegOperand) and (getCanonicalReg(inp.reg) in GPRegs)): # (also the values between the uops of an instruction)
               vecCost = max(vecCost, vecCosts[cls])
               if cls in (3, 4): # the latency in the data contains one cycle to another unit
                  r -= 1
         if r > opReadyCycle:
            opReadyCycle = r
      if vecCosts:
         opReadyCycle = max(opReadyCycle + vecCost, memReadyCycle + vecCosts[0])
      if fastAddInput and clusterDelay: # (not both)
         opReadyCycle += max(self.uArchConfig.fastAddBypassDelay, clusterDelay)
      elif fastAddInput or clusterDelay: # (fastAddBypassDelay may be negative)
         opReadyCycle += clusterDelay or self.uArchConfig.fastAddBypassDelay

      readyCycle = opReadyCycle
      if opReadyCycle < uop.fusedUop.issued + self.uArchConfig.issueDispatchDelay:
         readyCycle = uop.fusedUop.issued + self.uArchConfig.issueDispatchDelay
      elif (opReadyCycle == uop.fusedUop.issued + self.uArchConfig.issueDispatchDelay) or (opReadyCycle == uop.fusedUop.issued + self.uArchConfig.issueDispatchDelay + 1): # ToDo: is second condition correct on HSW (ex: dec r10; add r11,0x8; test r10,r10)?
         readyCycle = opReadyCycle + 1

      return max(clock + 1, readyCycle)


# must only be called once for a given list of instructions
def adjustLatenciesAndAddMergeUops(instructions: List[Instr], uArchConfig: MicroArchConfig):
   if uArchConfig.high8RenamedSeparately:
      high8RegClean = {'RAX': True, 'RBX': True, 'RCX': True, 'RDX': True}

      def processInstrRegOutputs(instr):
         for op in instr.inputRegOperands + instr.memAddrOperands + instr.outputRegOperands:
            canonicalReg = getCanonicalReg(op.reg)
            if (canonicalReg in ['RAX', 'RBX', 'RCX', 'RDX']) and (getRegSize(op.reg) > 8):
               high8RegClean[canonicalReg] = True
            elif (op.reg in High8Regs) and (op in instr.outputRegOperands):
               high8RegClean[canonicalReg] = False

      for instr in instructions:
         processInstrRegOutputs(instr)
      for instr in instructions:
         for (inOp, outOp) in instr.latencies:
            if isinstance(inOp, RegOperand) and (inOp.reg in High8Regs) and high8RegClean[getCanonicalReg(inOp.reg)]:
               instr.latencies[(inOp, outOp)] += 1

         for inOp in instr.inputRegOperands + instr.memAddrOperands:
            canonicalInReg = getCanonicalReg(inOp.reg)
            if (canonicalInReg in ['RAX', 'RBX', 'RCX', 'RDX']) and (getRegSize(inOp.reg) > 8) and (not high8RegClean[canonicalInReg]):
               canonicalInOp = RegOperand(canonicalInReg)
               canonicalOutOp = RegOperand(canonicalInReg)
               regMergeUopProp = UopProperties(instr, ['1', '5'], [canonicalInOp], [canonicalOutOp], {canonicalOutOp: 1}, isRegMergeUop=True)
               instr.regMergeUopPropertiesList.append(regMergeUopProp)

         processInstrRegOutputs(instr)


# MicroArchConfig.complexAddressLoadDelay
def hasDelayedAddress(memAddr, uArchConfig: MicroArchConfig):
   return bool(uArchConfig.complexAddressLoadDelay and memAddr and memAddr.get('index')
               and (((memAddr.get('scale') or 1) > 1) or (memAddr.get('base') and memAddr.get('disp'))))


def computeUopProperties(instructions: List[Instr], uArchConfig: MicroArchConfig):
   for instr in instructions:
      if instr.macroFusedWithPrevInstr:
         continue

      loadPcs = []
      storeAddressPcs = []
      storeDataPcs = []
      nonMemPcs = []
      for pc, n in instr.portData.items():
         ports = list(pc)
         if any ((p in ports) for p in uArchConfig.storeAddrPorts):
            storeAddressPcs.extend([ports]*n)
         elif any((p in ports) for p in uArchConfig.loadPorts):
            loadPcs.extend([ports]*n)
         elif any((p in ports) for p in uArchConfig.storeDataPorts):
            storeDataPcs.extend([ports]*n)
         else:
            nonMemPcs.extend([ports]*n)

      if uArchConfig.intDividerPortCyclesBySize and instr.divCycles and INT_DIVIDE_RE.match(instr.instrStr) and ([uArchConfig.intDividerPort] in nonMemPcs):
         # MicroArchConfig.intDividerPortCyclesBySize: the first uop gets the divider cycles
         nonMemPcs.remove([uArchConfig.intDividerPort])
         nonMemPcs.insert(0, [uArchConfig.intDividerPort])

      while len(storeDataPcs) > len(storeAddressPcs):
         if loadPcs:
            storeAddressPcs.append(loadPcs.pop())
         else:
            storeDataPcs.pop()

      instr.UopPropertiesList = []

      loadUopProps = []
      storeUopProps = []
      nonMemUopProps = deque()
      loadPseudoOps = []
      storePseudoOps = []

      for i, pc in enumerate(loadPcs):
         inputOperands = instr.memAddrOperands
         if len(nonMemPcs) > 0:
            outOp = PseudoOperand()
            outputOperands = [outOp]
            loadPseudoOps.append(outOp)
         else:
            outputOperands = instr.outputRegOperands
         memAddr = None
         if instr.inputMemOperands:
            memAddr = instr.inputMemOperands[min(i, len(instr.inputMemOperands) - 1)].memAddr
         uopLatencies = {outOp: uArchConfig.loadLatency for outOp in outputOperands} # ToDo: actual latencies
         if uArchConfig.isAMD and (not nonMemPcs):
            # e.g., vector loads have a higher latency than integer loads
            for outOp in outputOperands:
               uopLatencies[outOp] = max([instr.latencies[(a, outOp)] for a in instr.memAddrOperands if (a, outOp) in instr.latencies]
                                         or [uArchConfig.loadLatency])
         if hasDelayedAddress(memAddr, uArchConfig):
            # MicroArchConfig.complexAddressLoadDelay
            for outOp in outputOperands:
               uopLatencies[outOp] += uArchConfig.complexAddressLoadDelay
         loadUopProps.append(UopProperties(instr, pc, inputOperands, outputOperands, uopLatencies, isLoadUop=True, memAddr=memAddr))
         loadUopProps[-1].forwardDelay = uArchConfig.storeForwardDelay
         if uArchConfig.vectorStoreForwardDelay:
            vecOut = [op.reg for op in instr.outputRegOperands if 'MM' in op.reg]
            if vecOut:
               wide = any(r.startswith(('YMM', 'ZMM')) for r in vecOut) and (not uArchConfig.wideStoreForwardDelay)
               loadUopProps[-1].forwardDelay += uArchConfig.vectorStoreForwardDelay[1 if wide else 0]
         loadUopProps[-1].wideForwardDelay = uArchConfig.wideStoreForwardDelay
         loadUopProps[-1].forwardFailDelay = uArchConfig.storeForwardFailDelay
         if uArchConfig.storeForwardFailCommit:
            loadUopProps[-1].failCommit = (*uArchConfig.storeForwardFailCommit, uArchConfig.storeForwardFailLoads, uArchConfig.storeForwardPartialDelay)
         if (uArchConfig.loadOpForwardDelay is not None) and nonMemPcs and (not instr.outputMemOperands):
            loadUopProps[-1].forwardDelay = uArchConfig.loadOpForwardDelay
         if instr.outputMemOperands:
            loadUopProps[-1].forwardDelay = uArchConfig.rmwForwardDelay
            if (len(nonMemPcs) == 1) and (not instr.memRenaming):
               loadUopProps[-1].forwardDelay += uArchConfig.simpleRMWForwardDelay
            if (uArchConfig.rotateCarryRMWForwardDelay is not None) and ROTATE_CARRY_RMW_RE.match(instr.instrStr):
               loadUopProps[-1].forwardDelay = uArchConfig.rotateCarryRMWForwardDelay

      for i, (stAPc, stDPc) in enumerate(zip(storeAddressPcs, storeDataPcs)):
         stAInputOperands = instr.memAddrOperands
         memAddr = None
         if instr.outputMemOperands:
            memAddr = instr.outputMemOperands[min(i, len(instr.outputMemOperands) - 1)].memAddr
         # storeAddress uop needs to be added before storeData uop (the order is important for the renamer)
         storeUopProps.append(UopProperties(instr, stAPc, stAInputOperands, [], {}, isStoreAddressUop=True, memAddr=memAddr))

         if len(nonMemPcs) > 0:
            inputOperand = PseudoOperand()
            storePseudoOps.append(inputOperand)
            staDInputOperands = [inputOperand]
         else:
            staDInputOperands = instr.inputRegOperands + instr.inputFlagOperands
         storeUopProps.append(UopProperties(instr, stDPc, staDInputOperands, [], {}, isStoreDataUop=True))

      if nonMemPcs and (not instr.memAddrOperands) and (len(nonMemPcs) == 2) and (instr.instrStr.split(' ')[0] in uArchConfig.gmFlagMerge) \
            and instr.inputRegOperands and instr.outputRegOperands and instr.outputFlagOperands and instr.inputFlagOperands:
         # MicroArchConfig.gmFlagMerge, two-uop register forms (inc, dec): one uop computes the register, the other the flags from the
         # registers and the old flags
         nonMemUopProps.append(UopProperties(instr, nonMemPcs[0], instr.inputRegOperands, instr.outputRegOperands, {op: 1 for op in instr.outputRegOperands}))
         nonMemUopProps.append(UopProperties(instr, nonMemPcs[1], instr.inputRegOperands + instr.inputFlagOperands, instr.outputFlagOperands,
                                             {op: 1 for op in instr.outputFlagOperands}))
      elif nonMemPcs:
         if ((not instr.memAddrOperands) and (len(nonMemPcs) == 3)
                and instr.inputRegOperands and instr.outputRegOperands and instr.inputFlagOperands and instr.outputFlagOperands
                and all(instr.latencies.get((i,o)) == 1 for i in instr.inputRegOperands for o in instr.outputRegOperands)
                and all(instr.latencies.get((i,o)) == 2 for i in instr.inputRegOperands for o in instr.outputFlagOperands)
                and all(instr.latencies.get((i,o)) == 0 for i in instr.inputFlagOperands for o in instr.outputRegOperands)
                and all(instr.latencies.get((i,o)) == 2 for i in instr.inputFlagOperands for o in instr.outputFlagOperands)):
            # special case for, e.g., SHL (R64, CL)
            rPseudoOp = PseudoOperand()
            rOutputOperands = instr.outputRegOperands + [rPseudoOp]
            rLat = {op: 1 for op in rOutputOperands}
            nonMemUopProps.append(UopProperties(instr, nonMemPcs[0], instr.inputRegOperands, rOutputOperands, rLat))
            fPseudoOp = PseudoOperand()
            nonMemUopProps.append(UopProperties(instr, nonMemPcs[1], instr.inputFlagOperands, [fPseudoOp], {fPseudoOp: 1}))
            fLat = {op: 1 for op in instr.outputFlagOperands}
            nonMemUopProps.append(UopProperties(instr, nonMemPcs[2], [rPseudoOp, fPseudoOp], instr.outputFlagOperands, fLat))
         else:
            nonMemInputOperands = instr.inputRegOperands + instr.inputFlagOperands + (instr.memAddrOperands if instr.agenOperands else []) + loadPseudoOps
            nonMemOutputOperands = instr.outputRegOperands + instr.outputFlagOperands + storePseudoOps

            adjustedLatencies = {} # latencies between nonMemInputOperands and nonMemOutputOperands
            for inOp in instr.inputRegOperands + instr.inputFlagOperands + (instr.memAddrOperands if instr.agenOperands else []):
               for outOp in instr.outputRegOperands + instr.outputFlagOperands:
                  adjustedLatencies[(inOp, outOp)] = instr.latencies.get((inOp, outOp), 1)
               for storePseudoOp in storePseudoOps:
                  adjustedLatencies[(inOp, storePseudoOp)] = max([max(1, instr.latencies.get((inOp, outMemOp), 1) - 4)
                                                                    for outMemOp in instr.outputMemOperands] or [1]) # ToDo
            for inMemAddrOp in (instr.memAddrOperands if (not instr.agenOperands) else []):
               for loadPseudoOp in loadPseudoOps:
                  for outOp in instr.outputRegOperands + instr.outputFlagOperands:
                     adjustedLatencies[(loadPseudoOp, outOp)] = max(1, instr.latencies.get((inMemAddrOp, outOp), 1) - uArchConfig.loadLatency) #ToDo
            for inMemOp in instr.inputMemOperands:
               for loadPseudoOp in loadPseudoOps:
                  for storePseudoOp in storePseudoOps:
                     adjustedLatencies[(loadPseudoOp, storePseudoOp)] = max([max(1, instr.latencies.get((inMemOp, outMemOp), 1) - uArchConfig.loadLatency)
                                                                              for outMemOp in instr.outputMemOperands] or [1]) # ToDo
                     if instr.memRenaming:
                        # with memory renaming, only the latency of the operation itself remains on the path through memory
                        adjustedLatencies[(loadPseudoOp, storePseudoOp)] = 1

            latClasses = {} # maps latencies to inputs with these latencies
            for inOp in nonMemInputOperands:
               latValues = set(adjustedLatencies.get((inOp, outOp), 1) for outOp in nonMemOutputOperands)
               minLat = max(latValues or [1])
               latClasses.setdefault(minLat, []).append(inOp)

            baseUopLatencies = {}
            remainingLatClassLevels = deque(sorted(latClasses.keys()))
            minLatLevel = remainingLatClassLevels.popleft() if remainingLatClassLevels else 1
            minLatClass = latClasses.get(minLatLevel, [])
            for outOp in nonMemOutputOperands:
               if minLatClass:
                  baseUopLatencies[outOp] = max(adjustedLatencies.get((inOp, outOp), 1) for inOp in minLatClass)
               else:
                  baseUopLatencies[outOp] = 1

            baseUopProp = UopProperties(instr, nonMemPcs[0], minLatClass, nonMemOutputOperands, baseUopLatencies, instr.divCycles)
            nonMemUopProps.append(baseUopProp)

            for i, pc in enumerate(nonMemPcs[1:]):
               if remainingLatClassLevels:
                  latLevel = remainingLatClassLevels.popleft()
                  latClass = latClasses[latLevel]
                  pseudoOp = PseudoOperand()
                  baseUopProp.inputOperands.append(pseudoOp)
                  latDict = {pseudoOp: (latLevel - minLatLevel)}
                  nonMemUopProps.appendleft(UopProperties(instr, pc, latClass, [pseudoOp], latDict))
               else:
                  nonMemUopProps.append(UopProperties(instr, pc, [] if instr.extraUops == 'mul' else nonMemInputOperands, [], {}))

            for latLevel in remainingLatClassLevels:
               nonMemUopProps[-1].inputOperands.extend(latClasses[latLevel])

            if (uArchConfig.mulHighSecondUop and re.match(r'(MUL|MULX|IMUL) ', instr.instrStr) and (len(instr.outputRegOperands) == 2)
                  and (len(nonMemPcs) == 2) and (nonMemUopProps[0] is baseUopProp) and (len(nonMemPcs[1]) == 1)):
               # MicroArchConfig.mulHighSecondUop
               low, high = sorted(instr.outputRegOperands, key=lambda op: baseUopLatencies[op])
               if baseUopLatencies[low] != baseUopLatencies[high]:
                  baseUopProp.outputOperands = [op for op in baseUopProp.outputOperands if op is not high]
                  baseUopProp.latencies = {op: l for op, l in baseUopLatencies.items() if op is not high}
                  nonMemUopProps[1].inputOperands = baseUopProp.inputOperands
                  nonMemUopProps[1].outputOperands = [high]
                  nonMemUopProps[1].latencies = {high: baseUopLatencies[high]}

      if (uArchConfig.adcMemLateCarry and re.match(r'(ADC|SBB)[ _]', instr.instrStr) and instr.outputMemOperands and instr.inputRegOperands
            and (len(nonMemPcs) == 3) and (len(loadPseudoOps) == 1) and (len(storePseudoOps) == 1)):
         # MicroArchConfig.adcMemLateCarry
         pcs = sorted(nonMemPcs, key=len, reverse=True) # (stable)
         sumOp = PseudoOperand()
         sumLat = 2 if any((op.reg in High8Regs) for op in instr.inputRegOperands) else 1
         outOps = instr.outputFlagOperands + instr.outputRegOperands
         instr.UopPropertiesList = (loadUopProps + [UopProperties(instr, pcs[0], instr.inputRegOperands + loadPseudoOps, [sumOp], {sumOp: sumLat}),
                                                    UopProperties(instr, pcs[1], instr.inputFlagOperands + [sumOp], storePseudoOps, {storePseudoOps[0]: 1})]
                                    + storeUopProps
                                    + [UopProperties(instr, pcs[2], instr.inputFlagOperands + [sumOp], outOps, {op: 1 for op in outOps})])
      else:
         instr.UopPropertiesList = None

      # nonMemUopProps need to come after loadUopProps, and storeUopProps after nonMemUopProps because of PseudoOps and micro-fusion
      if instr.UopPropertiesList is None:
         instr.UopPropertiesList = loadUopProps + list(nonMemUopProps) + storeUopProps

      for _ in range(0, instr.retireSlots - len(instr.UopPropertiesList)):
         uopProp = UopProperties(instr, None, [], [], {})
         instr.UopPropertiesList.append(uopProp)

      if uArchConfig.queueBinding or uArchConfig.gprToVecNoFpEntry:
         setQueueProperties(instr, uArchConfig)

      instr.UopPropertiesList[0].isFirstUopOfInstr = True
      instr.UopPropertiesList[-1].isLastUopOfInstr = True


def setQueueProperties(instr, uArchConfig):
   # MicroArchConfig.queueBinding: the uops that have no place in a queue (they only stand for lost cycles or result slots), and those that move a value
   # to the vector registers
   props = [prop for prop in instr.UopPropertiesList if prop.possiblePorts]
   nALUUops = sum((set(prop.possiblePorts) <= set('abcd')) for prop in props)
   hasFPUop = any((p in FP_PORTS) for prop in props for p in prop.possiblePorts)
   readsGPR = any((getCanonicalReg(op.reg) in GPRegs) for op in instr.inputRegOperands)
   writesGPR = any((getCanonicalReg(op.reg) in GPRegs) for op in instr.outputRegOperands)
   if (nALUUops > instr.retireSlots) or (instr.extraUops in ('mul', 'move')) or (hasFPUop and (not readsGPR)):
      for prop in props:
         prop.isUnqueued = (list(prop.possiblePorts) != ['b']) and (not any((p in uArchConfig.loadPorts) for p in prop.possiblePorts))
   instr.isGPRToVec = (GPR_TO_VEC_RE.match(instr.instrStr) is not None) and readsGPR and (not writesGPR) and (not instr.memAddrOperands)
   for prop in props:
      prop.isTransferUop = uArchConfig.gprToVecNoFpEntry and instr.isGPRToVec and (list(prop.possiblePorts) == ['m'])


class QueueItem:
   # MicroArchConfig.queueBinding: a fused uop on its way to the queues
   __slots__ = ('fusedUop', 'issueSlot', 'uops', 'aluUop', 'queues', 'isBranch', 'isALUBranch', 'isStore', 'follows', 'queue', 'usesLoadPort', 'hasStoreAddr')


class InstrInstance:
   __slots__ = ('instr', 'address', 'rnd', 'uops', 'regMergeUops', 'stackSyncUops', 'source', 'predecoded', 'removedFromIQ')
   uArchConfig: Optional[MicroArchConfig] = None # set by runSimulation

   def __init__(self, instr, address, rnd):
      self.instr = instr
      self.address = address
      self.rnd = rnd
      self.uops: List[LaminatedUop] = self.__generateUops()
      self.regMergeUops: List[LaminatedUop] = []
      self.stackSyncUops: List[LaminatedUop] = []
      self.source = None # MITE, DSB, or LSD
      self.predecoded = None # cycle in which the instruction instance was predecoded
      self.removedFromIQ = None # cycle in which the instruction instance was removed from the IQ

   def __generateUops(self):
      instr = self.instr
      if not instr.UopPropertiesList:
         return []
      if instr.uopGrouping is None:
         instr.uopGrouping = computeUopGrouping(instr, self.uArchConfig)
      uops = [Uop(prop, self) for prop in instr.UopPropertiesList]
      return [LaminatedUop([FusedUop([uops[i] for i in fusedGroup]) for fusedGroup in lamGroup]) for lamGroup in instr.uopGrouping]


# How the (unfused-domain) uops of an instruction are combined into fused-domain and laminated-domain uops; the same for each instance
# of the instruction. Returns a list (laminated-domain uops) of lists (fused-domain uops) of lists of indices into instr.UopPropertiesList.
def computeUopGrouping(instr, uArchConfig: MicroArchConfig):
   props = instr.UopPropertiesList
   def isFusible(prop):
      return prop.possiblePorts and any(p in uArchConfig.fusiblePorts for p in prop.possiblePorts)

   unfusedDomainUops = deque(range(len(props)))
   fusedDomainUops = deque()
   for i in range(0, instr.retireSlots-1):
      uop = unfusedDomainUops.popleft()
      if isFusible(props[uop]) and len(unfusedDomainUops) >= instr.retireSlots - i:
         fusedDomainUops.append([uop, unfusedDomainUops.popleft()])
      else:
         fusedDomainUops.append([uop])
   fusedDomainUops.append(list(unfusedDomainUops)) # add remaining uops

   laminatedDomainUops = []
   nLaminatedDomainUops = min(instr.uopsMITE + instr.uopsMS, len(fusedDomainUops))
   for i in range(0, nLaminatedDomainUops - 1):
      fusedUop = fusedDomainUops.popleft()
      if (len(fusedUop) == 1) and isFusible(props[fusedUop[0]]) and len(fusedDomainUops) >= nLaminatedDomainUops - i:
         laminatedDomainUops.append([fusedUop, fusedDomainUops.popleft()])
      else:
         laminatedDomainUops.append([fusedUop])
   laminatedDomainUops.append(list(fusedDomainUops)) # add remaining uops
   return laminatedDomainUops


# AMD: the points at which the front end leaves the op cache, for a loop that does not fit (see MicroArchConfig.opCacheSets). Returns a list
# with one element per iteration of the steady state's repeating pattern: the index (in instrInstances, those of one iteration) of the first
# instruction that comes from the decoders, or None if the whole iteration hits. An empty list means that the loop fits.
def opCacheMissPoints(instrInstances, uArchConfig: MicroArchConfig):
   entries = [] # (set, index of the first instruction)
   curSlots = curFields = 0
   for i, instrI in enumerate(instrInstances):
      slots, fields = opCacheSlotsAndFields(instrI)
      if (not entries) or (curSlots + slots + max(0, -(-(curFields + fields - 4) // 2)) > uArchConfig.opCacheEntryOps):
         entries.append(((instrI.address // 64) % uArchConfig.opCacheSets, i))
         curSlots = curFields = 0
      curSlots += slots
      curFields += fields

   if max(Counter(s for s, _ in entries).values()) <= uArchConfig.opCacheWays:
      return []

   cache = {s: [] for s, _ in entries} # for each set: the entries that it holds, least recently used first
   missPoints = []
   seen = {}
   while True:
      state = tuple(tuple(c) for c in cache.values())
      if state in seen:
         return missPoints[seen[state]:]
      seen[state] = len(missPoints)
      missPoint = None
      nFills = 0
      for s, i in entries:
         hit = (i in cache[s])
         if (not hit) and (missPoint is None):
            missPoint = i
         if missPoint is not None:
            if nFills == uArchConfig.opCacheFillEntries:
               break
            nFills += 1
         if hit:
            cache[s].remove(i)
         elif len(cache[s]) == uArchConfig.opCacheWays:
            cache[s].pop(0)
         cache[s].append(i)
      missPoints.append(missPoint)


# op slots and 32-bit fields that an instruction takes in an op-cache entry (see MicroArchConfig.opCacheSets)
def opCacheSlotsAndFields(instrI):
   instr = instrI.instr
   if instr.macroFusedWithPrevInstr:
      return 0, 1
   is64BitImm = ('I64' in instr.instrStr)
   isRMW = bool(instr.inputMemOperands and instr.outputMemOperands)
   isIndexedGPRStore = (any(op.memAddr.get('index') for op in instr.outputMemOperands)
                        and all(getCanonicalReg(op.reg) in GPRegs for op in instr.inputRegOperands))
   slots = 2 if (isRMW or isIndexedGPRStore) else min(2, len(instrI.uops))
   fields = 0 if instr.instrStr.startswith('NOP') else instr.opCacheFields + is64BitImm + instr.isBranchInstr
   return slots, fields


def split64ByteBlockTo16ByteBlocks(cacheBlock):
   return [[ii for ii in cacheBlock if b*16 <= ii.address % 64 < (b+1)*16 ] for b in range(0,4)]

def split32ByteBlockTo16ByteBlocks(B32Block):
   return [[ii for ii in B32Block if b*16 <= ii.address % 32 < (b+1)*16 ] for b in range(0,2)]

def split64ByteBlockTo32ByteBlocks(cacheBlock):
   return [[ii for ii in cacheBlock if b*32 <= ii.address % 64 < (b+1)*32 ] for b in range(0,2)]

def instrInstanceCrossesPredecBlockBoundary(instrI, blockSize):
   instrLen = len(instrI.instr.opcode)/2
   return (instrI.address % blockSize) + instrLen > blockSize

# returns list of instrInstances corresponding to the next 64-Byte cache block
def CacheBlockGenerator(instructions, unroll, alignmentOffset):
   cacheBlock = []
   nextAddr = alignmentOffset
   for rnd in count():
      for instr in instructions:
         cacheBlock.append(InstrInstance(instr, nextAddr, rnd))

         if (not unroll) and instr == instructions[-1]:
            yield cacheBlock
            cacheBlock = []
            nextAddr = alignmentOffset
            continue

         prevAddr = nextAddr
         nextAddr = prevAddr + (len(instr.opcode) // 2)
         if prevAddr // 64 != nextAddr // 64:
            yield cacheBlock
            cacheBlock = []


# returns cache blocks for one round (without unrolling)
def CacheBlocksForNextRoundGenerator(instructions, alignmentOffset):
   cacheBlocks = []
   prevRnd = 0
   for cacheBlock in CacheBlockGenerator(instructions, False, alignmentOffset):
      curRnd = cacheBlock[-1].rnd
      if prevRnd != curRnd:
         yield cacheBlocks
         cacheBlocks = []
         prevRnd = curRnd
      cacheBlocks.append(cacheBlock)


def getDSBBlocks(cacheBlock):
   # see https://www.agner.org/optimize/microarchitecture.pdf, Section 9.3
   remainingEntriesInCurBlock = 0
   DSBBlocks = []
   for instrI in cacheBlock:
      instr = instrI.instr
      if instr.macroFusedWithPrevInstr:
         continue

      nRequiredEntries = max(1, instr.uopsMITE)
      requiresExtraEntry = False
      if (instr.immediate is not None):
         if not (-2**31 <= instr.immediate < 2**31):
            requiresExtraEntry = True
         elif (not (-2**15 <= instr.immediate < 2**15) and len(instr.memAddrOperands) > 0):
            requiresExtraEntry = True

      if instr.uopsMS or (nRequiredEntries + int(requiresExtraEntry) > remainingEntriesInCurBlock):
         curBlock = deque()
         remainingEntriesInCurBlock = 6
         DSBBlocks.append(curBlock)

      if instr.uopsMITE:
         for i, lamUop in enumerate(instrI.uops[:instr.uopsMITE]):
            if i == instr.uopsMITE - 1:
               curBlock.append(DSBEntry(len(curBlock), instrI, lamUop, instrI.uops[instr.uopsMITE:], requiresExtraEntry))
            else:
               curBlock.append(DSBEntry(len(curBlock), instrI, lamUop, [], False))
            remainingEntriesInCurBlock -= 1
      elif instr.uopsMS:
         curBlock.append(DSBEntry(len(curBlock), instrI, None, list(instrI.uops), False))
      else:
         curBlock.append(DSBEntry(len(curBlock), instrI, None, [], False))
         remainingEntriesInCurBlock -= 1

      if requiresExtraEntry:
         remainingEntriesInCurBlock -= 1
      if instr.uopsMS:
         remainingEntriesInCurBlock = 0

   return DSBBlocks


def canBeInDSB(block, DSBBlockSize):
   if (DSBBlockSize == 32) and len(getDSBBlocks(block)) > 3:
      return False
   if (DSBBlockSize == 64) and len(getDSBBlocks(block)) > 6:
      return False

   if block[-1].instr.cannotBeInDSBDueToJCCErratum:
      return False

   if DSBBlockSize == 32:
      B32Blocks = [block]
   else:
      B32Blocks = split64ByteBlockTo32ByteBlocks(block)
   for B32Block in B32Blocks:
      B16_1, B16_2 = split32ByteBlockTo16ByteBlocks(B32Block)
      if B16_1 and B16_2 and ((B16_1[-1].address % 16) + B16_1[-1].instr.posNominalOpcode >= 16):
         B16_2.insert(0, B16_1.pop())
      if (B16_1 and B16_1[-1].instr.lcpStall and B16_1[-1].instr.macroFusibleWith and
            (len([instrI for instrI in B16_2 if instrI.instr.lcpStall and instrI.instr.macroFusibleWith]) >= 2)):
         # if there are too many instructions with an lcpStall, the block cannot be cached
         # ToDo: find out why this is and if the check above is always correct
         return False

   return True


TableLineData = NamedTuple('TableLineData', [('string', str), ('instr', Optional[Instr]), ('url', Optional[str]), ('uopsForRnd', List[List[LaminatedUop]])])

def getPortColumnName(port, uArchConfig: MicroArchConfig):
   return uArchConfig.portNames.get(port, 'Port ' + port)

def getUopsTableColumns(tableLineData: List[TableLineData], uArchConfig: MicroArchConfig):
   columnKeys = ['MITE', 'MS', 'DSB', 'LSD', 'Issued', 'Exec.']
   columnKeys.extend(getPortColumnName(p, uArchConfig) for p in allPorts[uArchConfig.name])
   if any(uop.prop.divCycles for tld in tableLineData for lamUop in tld.uopsForRnd[0] for uop in lamUop.getUnfusedUops()):
      columnKeys.append('Div')
   columnKeys.append('Notes')
   columns = OrderedDict([(k, []) for k in columnKeys])

   for tld in tableLineData:
      for c in columns.values():
         c.append(0.0)
      if isinstance(tld.instr, UnknownInstr):
         columns['Notes'][-1] = 'X'
      elif tld.instr and tld.instr.macroFusedWithPrevInstr:
         columns['Notes'][-1] = 'M'
         continue
      elif tld.instr and tld.instr.cannotBeInDSBDueToJCCErratum:
         columns['Notes'][-1] = 'J'
      for lamUops in tld.uopsForRnd:
         for lamUop in lamUops:
            if lamUop.uopSource in ['MITE', 'MS', 'DSB', 'LSD']:
               columns[lamUop.uopSource][-1] += 1
            for fusedUop in lamUop.getFusedUops():
               columns['Issued'][-1] += 1
               for uop in fusedUop.getUnfusedUops():
                  if uop.actualPort is not None:
                     columns['Exec.'][-1] += 1
                     columns[getPortColumnName(uop.actualPort, uArchConfig)][-1] += 1
                  if uop.prop.divCycles:
                     columns['Div'][-1] += uop.prop.divCycles

      for k, c in columns.items():
         if k != 'Notes':
            c[-1] = c[-1] / len(tld.uopsForRnd)

   if not any(v for v in columns['Notes']):
      del columns['Notes']
   return columns


def formatTableValue(val):
   if isinstance(val, float):
      val = '{:.2f}'.format(val).rstrip('0').rstrip('.')
   return val if (val != '0') else ''


def getTerminalHyperlink(url, text):
   # see https://stackoverflow.com/a/46289463/10461973
   return '\x1b]8;;{}\a{}\x1b]8;;\a'.format(url, text)

def printUopsTable(tableLineData, uArchConfig: MicroArchConfig, addHyperlink=True):
   columns = getUopsTableColumns(tableLineData, uArchConfig)
   firstPortColumn = getPortColumnName(allPorts[uArchConfig.name][0], uArchConfig)

   if 'Notes' in columns:
      if 'J' in columns['Notes']:
         jccURL = 'https://www.intel.com/content/dam/support/us/en/documents/processors/mitigations-jump-conditional-code-erratum.pdf'
         print('J - Block not in DSB due to ' + getTerminalHyperlink(jccURL, 'JCC erratum'))
      if 'M' in columns['Notes']: print('M - Macro-fused with previous instruction')
      if 'X' in columns['Notes']: print('X - Instruction not supported')
      print('')

   columnWidthList = [2 + max(len(k), max(len(formatTableValue(l)) for l in lines)) for k, lines in columns.items()]

   def getTableBorderLine(firstC, middleC, lastC):
      line = ''
      for h, w in zip(columns.keys(), columnWidthList):
         if h == 'MITE':
            line += firstC
         elif h in ['Issued', 'Exec.', firstPortColumn, 'Notes']:
            line += middleC
         else:
            line += u'\u2500'
         line += u'\u2500' * w
      line += lastC
      return line

   def getTableLine(columnValues):
      line = ''
      for h, w, val in zip(columns.keys(), columnWidthList, columnValues):
         if h in ['MITE', 'Issued', 'Exec.', firstPortColumn, 'Notes']:
            line += u'\u2502'
         else:
            line += ' '
         formatStr = '{:^' + str(w) + '}'
         line += formatStr.format(val)
      line += u'\u2502'
      return line

   print(getTableBorderLine(u'\u250c', u'\u252c', u'\u2510'))
   print(getTableLine(columns.keys()))
   print(getTableBorderLine(u'\u251c', u'\u253c', u'\u2524'))

   for i, tld in enumerate(tableLineData):
      line = getTableLine([formatTableValue(v[i]) for v in columns.values()]) + ' '
      if addHyperlink and (tld.url is not None):
         line += getTerminalHyperlink(tld.url, tld.string)
      else:
         line += tld.string
      print(line)

   print(getTableBorderLine(u'\u251c', u'\u253c', u'\u2524'))
   sumLine = getTableLine([formatTableValue(sum(v) if k != 'Notes' else '') for k, v in columns.items()])
   sumLine += ' Total'
   print(sumLine)
   print(getTableBorderLine(u'\u2514', u'\u2534', u'\u2518'))


def printBottlenecks(TP, instructions, instrInstancesForInstr, disas, alignmentOffset, loop, depLimit, uArchConfig: MicroArchConfig, nRounds):
   allLamUops = [lamUop for iiList in instrInstancesForInstr.values() for ii in iiList for lamUop in ii.uops + ii.regMergeUops + ii.stackSyncUops]
   allUnfusedUops = [uop for lUop in allLamUops for uop in lUop.getUnfusedUops()]

   output = []
   bottlenecks = []

   # Front End
   miteInstrs = [i for i in instructions if instrInstancesForInstr[i] and (instrInstancesForInstr[i][0].source == 'MITE')]
   dsbInstrs = [i for i in instructions if instrInstancesForInstr[i] and (instrInstancesForInstr[i][0].source == 'DSB')]
   lsdInstrs = [i for i in instructions if instrInstancesForInstr[i] and (instrInstancesForInstr[i][0].source == 'LSD')]

   if miteInstrs:
      if (not dsbInstrs) and (not lsdInstrs):
         predecLimit = round(computePredecLimit(disas, loop, alignmentOffset), 2)
         if predecLimit:
            output.append('  - Predecoder: {:.2f}'.format(predecLimit))
            if predecLimit >= .98 * TP:
               bottlenecks.append('Predecoder')
      decLimit = round(computeDecLimit(instructions, uArchConfig), 2)
      if decLimit:
         output.append('  - Decoder: {:.2f}'.format(decLimit))
         if decLimit >= .98 * TP:
            bottlenecks.append('Decoder')

   if dsbInstrs:
      dsbLimit = round(computeDSBLimit(instructions, alignmentOffset), 2)
      if dsbLimit:
         output.append('  - DSB: {:.2f}'.format(dsbLimit))
         if dsbLimit >= .98 * TP:
            bottlenecks.append('DSB')

   if lsdInstrs:
      lsdLimit = round(computeLSDLimit(instructions, uArchConfig), 2)
      if lsdLimit:
         output.append('  - LSD: {:.2f}'.format(lsdLimit))
         if lsdLimit >= .98 * TP:
            bottlenecks.append('LSD')

   issueLimit = round(computeIssueLimit(instructions, uArchConfig), 2)
   if issueLimit:
      output.append('  - Issue: {:.2f}'.format(issueLimit))
      if issueLimit >= .98 * TP:
         bottlenecks.append('Issue')

   # Port Usage
   portUsageLimit = round(computePortUsageLimit(instructions, instrInstancesForInstr), 2)
   if portUsageLimit:
      output.append('  - Ports: {:.2f}'.format(portUsageLimit))
      if portUsageLimit >= .98 * TP:
         bottlenecks.append('Ports')
      else:
         portUsageC = Counter(uop.actualPort for uop in allUnfusedUops if uop.actualPort)
         maxPortUsage = max(portUsageC.values())
         if maxPortUsage/nRounds >= .98 * TP:
            bottlenecks.append('Scheduling')

   # Divider
   divUsage = sum(uop.prop.divCycles for uop in allUnfusedUops if uop.prop.divCycles)
   if divUsage / nRounds >= .99 * TP:
      bottlenecks.append('Divider')

   # Dependencies
   if depLimit:
      output.append('  - Dependencies: {:.2f}'.format(depLimit))
      if depLimit >= .98 * TP:
         bottlenecks.append('Dependencies')

   print('Bottleneck' + ('s' if len(bottlenecks) > 1 else '') + ': ' + (', '.join(sorted(bottlenecks)) if bottlenecks else 'unknown'))
   if output:
      print('')
      print('The following throughputs could be achieved if the given property were the only bottleneck:')
      print('')
      print('\n'.join(output))


def writeHtmlFile(filename, title, head, body, includeDOCTYPE=True):
   with open(filename, 'w') as f:
      if includeDOCTYPE:
         f.write('<!DOCTYPE html>\n')
      f.write('<html>\n'
              '<head>\n'
              '<meta charset="utf-8"/>'
              '<title>' + title + '</title>\n'
              + head +
              '</head>\n'
              '<body>\n'
              + body +
              '</body>\n'
              '</html>\n')


def generateHTMLTraceTable(filename, instructions, instrInstances, lastRelevantRound, maxCycle):
   import json

   tableDataForRnd = []
   prevRnd = -1
   prevInstrI = None
   for instrI in instrInstances:
      if prevRnd != instrI.rnd:
         prevRnd = instrI.rnd
         if instrI.rnd > lastRelevantRound:
            break
         tableDataForRnd.append([])

      subInstrs = []
      if instrI.regMergeUops:
         subInstrs += [('&lt;Register Merge Uop&gt;', True, [uop for lamUop in instrI.regMergeUops for uop in lamUop.getUnfusedUops()])]
      if instrI.stackSyncUops:
         subInstrs += [('&lt;Stack Sync Uop&gt;', True, [uop for lamUop in instrI.stackSyncUops for uop in lamUop.getUnfusedUops()])]
      if instrI.rnd == 0 and (not isinstance(instrI.instr, UnknownInstr)):
         string = '<a href="{}" target="_blank">{}</a>'.format(getURL(instrI.instr.instrStr), instrI.instr.asm)
      else:
         string = instrI.instr.asm
      subInstrs += [(string, False, [uop for lamUop in instrI.uops for uop in lamUop.getUnfusedUops()])]

      for string, isPseudoInstr, uops in subInstrs:
         tableDataForRnd[-1].append({'str': string, 'uops': []})

         preDec = None
         if (not isPseudoInstr):
            preDec = instrI.predecoded if not instrI.instr.macroFusedWithPrevInstr else prevInstrI.predecoded

         if not uops:
            uopData = {}
            tableDataForRnd[-1][-1]['uops'].append(uopData)
            uopData['possiblePorts'] = '-'
            uopData['actualPort'] = '-'
            uopData['events'] = {}
            if preDec:
               uopData['events'][preDec] = 'P'
         else:
            for uopI, uop in enumerate(uops):
               uopData = {}
               tableDataForRnd[-1][-1]['uops'].append(uopData)

               uopData['possiblePorts'] = ('{' + ','.join(uop.prop.possiblePorts) + '}') if uop.prop.possiblePorts else '-'
               uopData['actualPort'] = uop.actualPort if uop.actualPort else '-'
               uopData['events'] = {}

               for evCycle, ev in [(preDec, 'P'), (uop.fusedUop.laminatedUop.addedToIDQ, 'Q'), (uop.fusedUop.issued, 'I'), (uop.readyForDispatch, 'r'),
                                   (uop.dispatched, 'D'), (uop.executed, 'E'), (uop.fusedUop.retired, 'R'),
                                   #(max(op.getReadyCycle() for op in uop.renamedInputOperands) if uop.renamedInputOperands else 0, 'i'),
                                   #(max(op.getReadyCycle() for op in uop.renamedOutputOperands) if uop.renamedOutputOperands else None, 'o'),
                                   ]:
                  if (evCycle is not None) and (evCycle >= 0) and (evCycle <= maxCycle):
                     uopData['events'][evCycle] = ev
      prevInstrI = instrI

   with open(os.path.join(os.path.dirname(os.path.realpath(__file__)), 'traceTemplate.html'), 'r') as t:
      html = t.read()
      html = html.replace('var tableData = {}', 'var tableData = ' + json.dumps(tableDataForRnd))

      with open(filename, 'w') as f:
         f.write(html)


def generateHTMLGraph(filename, instructions, instrInstances: List[InstrInstance], uArchConfig: MicroArchConfig, maxCycle):
   from plotly.offline import plot
   import plotly.graph_objects as go

   head = ''

   fig = go.Figure()
   fig.update_xaxes(title_text='Cycle')

   eventsDict = OrderedDict()

   def addEvent(evtName, cycle, val=1):
      if (cycle is not None) and (cycle <= maxCycle):
         eventsDict[evtName][cycle] += val

   for evtName in ['IQ', 'IDQ', 'Scheduler', 'Reorder buffer']:
      eventsDict[evtName] = [0 for _ in range(0,maxCycle+1)]
   for instrI in instrInstances:
      addEvent('IQ', instrI.predecoded)
      addEvent('IQ', instrI.removedFromIQ, -1)
      for lamUop in instrI.uops:
         addEvent('IDQ', lamUop.addedToIDQ)
         for fI, fusedUop in enumerate(lamUop.getFusedUops()):
            if (fI == 0) and (lamUop.addedToIDQ is not None):
               addEvent('IDQ', fusedUop.issued, -1)
            addEvent('Reorder buffer', fusedUop.issued)
            addEvent('Reorder buffer', fusedUop.retired, -1)
            for uop in fusedUop.getUnfusedUops():
               if fusedUop.issued != uop.executed:
                  addEvent('Scheduler', fusedUop.issued)
                  addEvent('Scheduler', uop.dispatched, -1)

   for evtName, evtAttrName in [('Instr. predecoded', 'predecoded')]:
      eventsDict[evtName] = [0 for _ in range(0,maxCycle+1)]
      for instrI in instrInstances:
         cycle = getattr(instrI, evtAttrName)
         addEvent(evtName, cycle)

   for evtName, evtAttrName in [('&mu;ops added to IDQ', 'addedToIDQ')]:
      eventsDict[evtName] = [0 for _ in range(0,maxCycle+1)]
      for instrI in instrInstances:
         for lamUop in instrI.uops:
            cycle = getattr(lamUop, evtAttrName)
            addEvent(evtName, cycle)

   for evtName, evtAttrName in [('&mu;ops issued', 'issued'), ('&mu;ops retired', 'retired')]:
      eventsDict[evtName] = [0 for _ in range(0,maxCycle+1)]
      for instrI in instrInstances:
         for lamUop in instrI.uops:
            for fusedUop in lamUop.getFusedUops():
               cycle = getattr(fusedUop, evtAttrName)
               addEvent(evtName, cycle)

   for evtName, evtAttrName in [('&mu;ops dispatched', 'dispatched'), ('&mu;ops executed', 'executed')]:
      eventsDict[evtName] = [0 for _ in range(0,maxCycle+1)]
      for instrI in instrInstances:
         for lamUop in instrI.uops:
            for uop in lamUop.getUnfusedUops():
               cycle = getattr(uop, evtAttrName)
               addEvent(evtName, cycle)

   for port in allPorts[uArchConfig.name]:
      eventsDict['&mu;ops port ' + port] = [0 for _ in range(0,maxCycle+1)]
   for instrI in instrInstances:
      for lamUop in instrI.uops:
         for uop in lamUop.getUnfusedUops():
            if uop.actualPort is not None:
               evtName = '&mu;ops port ' + uop.actualPort
               cycle = uop.dispatched
               addEvent(evtName, cycle)

   for evtName, events in eventsDict.items():
      cumulativeEvents = list(events)
      for i in range(1,maxCycle+1):
         cumulativeEvents[i] += cumulativeEvents[i-1]
      fig.add_trace(go.Scatter(y=cumulativeEvents, mode='lines+markers', line_shape='hv', name=evtName))

   config={'displayModeBar': True,
           'modeBarButtonsToRemove': ['autoScale2d', 'select2d', 'lasso2d'],
           'modeBarButtonsToAdd': [{'name': 'Toggle interpolation mode', 'icon': 'iconJS', 'click': 'interpolationJS'}]}
   body = plot(fig, include_plotlyjs='cdn', output_type='div', config=config)

   body = body.replace('"iconJS"', 'Plotly.Icons.drawline')
   body = body.replace('"interpolationJS"', 'function (gd) {Plotly.restyle(gd, "line.shape", gd.data[0].line.shape == "hv" ? "linear" : "hv")}')

   writeHtmlFile(filename, 'Graph', head, body, includeDOCTYPE=False) # if DOCTYPE is included, scaling doesn't work properly


def generateJSONOutput(filename, instructions: List[Instr], frontEnd: FrontEnd, uArchConfig: MicroArchConfig, maxCycle):
   parameters = {
      'uArchName': uArchConfig.name,
      'IQWidth': uArchConfig.IQWidth,
      'IDQWidth': uArchConfig.IDQWidth,
      'issueWidth': uArchConfig.issueWidth,
      'RBWidth': uArchConfig.RBWidth,
      'RSWidth': uArchConfig.RSWidth,
      'allPorts': allPorts[uArchConfig.name],
      'nDecoders': uArchConfig.nDecoders,
      'DSBBlockSize': uArchConfig.DSBBlockSize,
      'LSD': (frontEnd.uopSource == 'LSD'),
      'LSDUnrollCount': frontEnd.LSDUnrollCount,
      'mode': 'unroll' if frontEnd.unroll else 'loop'
   }

   instrList = []
   instrToID = {}
   for instr in instructions:
      instrDict = {}
      instrDict['asm'] = instr.asm
      instrDict['opcode'] = instr.opcode
      instrDict['url'] = getURL(instr.instrStr)
      ID = len(instrToID.keys())
      instrDict['instrID'] = ID
      instrToID[instr] = ID
      if instr.macroFusedWithNextInstr:
         instrDict['macroFusedWithNextInstr'] = True
      for instrI in frontEnd.allGeneratedInstrInstances:
         if instrI.instr == instr:
            instrDict['source'] = instrI.source
            break
      instrList.append(instrDict)

   unfusedUopToDict = {}
   cycles = [{'cycle': i} for i in range(0, maxCycle+1)]
   for instrI in frontEnd.allGeneratedInstrInstances:
      instrID = instrToID[instrI.instr]
      rnd = instrI.rnd
      if (instrI.predecoded is not None) and (instrI.predecoded <= maxCycle):
         cycles[instrI.predecoded].setdefault('addedToIQ', []).append({'rnd': rnd, 'instr': instrID})
      if (instrI.removedFromIQ is not None) and (instrI.removedFromIQ <= maxCycle):
         cycles[instrI.removedFromIQ].setdefault('removedFromIQ', []).append({'rnd': rnd, 'instr': instrID})

      for lamUopI, lamUop in enumerate(instrI.regMergeUops + instrI.stackSyncUops + instrI.uops):
         baseUopDict = {
            'rnd': rnd,
            'instrID': instrID,
            'lamUopID': lamUopI,
         }
         if lamUop in instrI.regMergeUops:
             baseUopDict['regMergeUop'] = True
         if lamUop in instrI.stackSyncUops:
             baseUopDict['stackSyncUop'] = True

         if (lamUop.addedToIDQ is not None) and (lamUop.addedToIDQ <= maxCycle):
            lamUopDict = baseUopDict.copy()
            lamUopDict['source'] = lamUop.uopSource
            cycles[lamUop.addedToIDQ].setdefault('addedToIDQ', []).append(lamUopDict)

         for fUopI, fUop in enumerate(lamUop.getFusedUops()):
            fUopDict = baseUopDict.copy()
            fUopDict['fUopID'] = fUopI

            if (fUop.issued is not None) and (fUop.issued <= maxCycle):
               if (lamUop.addedToIDQ is not None) and (fUopI == 0):
                  cycles[fUop.issued].setdefault('removedFromIDQ', []).append(fUopDict)
               cycles[fUop.issued].setdefault('addedToRB', []).append(fUopDict)

            if (fUop.retired is not None) and (fUop.retired <= maxCycle):
               cycles[fUop.retired].setdefault('removedFromRB', []).append(fUopDict)

            for uopI, uop in enumerate(fUop.getUnfusedUops()):
               unfusedUopDict = fUopDict.copy()
               unfusedUopDict['uopID'] = uopI
               unfusedUopToDict[uop] = unfusedUopDict

               if (fUop.issued is not None) and (fUop.issued <= maxCycle) and (fUop.issued != uop.executed):
                  rsDict = unfusedUopDict.copy()
                  rsDict['dependsOn'] = []
                  for renOp in uop.renamedInputOperands:
                     if renOp.uop in unfusedUopToDict:
                        rsDict['dependsOn'].append(unfusedUopToDict[renOp.uop])
                  cycles[fUop.issued].setdefault('addedToRS', []).append(rsDict)
               if (uop.readyForDispatch is not None) and (uop.readyForDispatch <= maxCycle):
                  cycles[uop.readyForDispatch].setdefault('readyForDispatch', []).append(unfusedUopDict)
               if (uop.dispatched is not None) and (uop.dispatched <= maxCycle):
                  cycles[uop.dispatched].setdefault('dispatched', {})['Port' + uop.actualPort] = unfusedUopDict
               if (uop.executed is not None) and (uop.executed <= maxCycle):
                  # executed is a float if the instruction has a fractional throughput limit (instr.TP, see processPendingUops); the
                  # event goes to the cycle in which it lies
                  cycles[int(uop.executed)].setdefault('executed', []).append(unfusedUopDict)

   import json
   jsonStr = json.dumps({'parameters': parameters, 'instructions': instrList, 'cycles': cycles}, sort_keys=True)

   with open(filename, 'w') as f:
      f.write(jsonStr)


def canonicalizeInstrString(instrString):
   return re.sub('[(){}, ]+', '_', instrString).strip('_')

def getURL(instrStr):
   return 'https://www.uops.info/html-instr/' + canonicalizeInstrString(instrStr) + '.html'


# Returns the throughput
class InputError(Exception):
   # an input (code or options) that cannot be analyzed; the message says why
   pass


def runSimulation(*args, **kwargs):
   # Each simulation starts from the same state, as in a fresh process (so that results do not depend on earlier simulations in the same
   # process, e.g., with -arch all or when uiCA is used as a library). The cyclic garbage collector is paused during the simulation: it
   # creates many objects that stay alive until the end, and repeatedly scanning them took about 30% of the time for large blocks.
   random.seed(0)
   Uop.idx_iter = count()
   gcWasEnabled = gc.isenabled()
   gc.disable()
   try:
      return _runSimulation(*args, **kwargs)
   finally:
      if gcWasEnabled:
         gc.enable()


def _runSimulation(disas, uArchConfig: MicroArchConfig, alignmentOffset, initPolicy, noMicroFusion, noMacroFusion, simpleFrontEnd, minIterations, minCycles,
                   printDetails=False, traceFile=None, graphFile=None, depGraphFile=None, jsonFile=None):
   instructions = getInstructions(disas, uArchConfig, importlib.import_module('instrData.'+uArchConfig.name+'_data'),
                                  alignmentOffset, noMicroFusion, noMacroFusion)
   if not instructions:
      print('no instructions found')
      exit(1)

   if uArchConfig.isAMD:
      simpleFrontEnd = True # there is no front-end model for AMD CPUs
      unknownInstrs = [instr.asm for instr in instructions if isinstance(instr, UnknownInstr)]
      if unknownInstrs:
         print('Warning: no data for: ' + '; '.join(unknownInstrs) + ' (treated as free; the prediction will be too low)', file=sys.stderr)

   InstrInstance.uArchConfig = uArchConfig
   adjustLatenciesAndAddMergeUops(instructions, uArchConfig)
   computeUopProperties(instructions, uArchConfig)

   retireQueue = deque()
   rb = ReorderBuffer(retireQueue, uArchConfig)
   scheduler = Scheduler(uArchConfig)
   scheduler.writeBuffer = rb.writeBuffer
   scheduler.useStoreBudget = bool(uArchConfig.vecStoreBudget) and any(p.isStoreDataUop for instr in instructions for lamUop in instr.UopPropertiesList
                                                                       for p in (lamUop if isinstance(lamUop, (list, tuple)) else (lamUop,)))

   scheduler.codeUsesZMM = any(('ZMM' in instr.instrStr) for instr in instructions)

   perfEvents: Dict[int, Dict[str, int]] = {}
   unroll = (not instructions[-1].isBranchInstr)
   frontEnd = FrontEnd(instructions, rb, scheduler, uArchConfig, unroll, alignmentOffset, initPolicy, perfEvents, simpleFrontEnd)
   # a loop that does not fit in the op cache repeats every opCachePeriod iterations; the throughput is measured over a multiple of it
   opCachePeriod = len(frontEnd.opCacheMissPoints)
   if opCachePeriod:
      minIterations = max(minIterations, 2 * opCachePeriod + 4)

   clock = 0
   rnd = 0
   uopsForRound = []
   while True:
      frontEnd.cycle(clock)
      while retireQueue:
         fusedUop = retireQueue.popleft()
         for uop in fusedUop.getUnfusedUops():
            instr = uop.prop.instr
            rnd = uop.instrI.rnd
            if rnd >= len(uopsForRound):
               uopsForRound.append({instr: [] for instr in instructions})
            uopsForRound[rnd][instr].append(fusedUop)
            break
      if rnd >= minIterations and clock > minCycles:
         break
      clock += 1

   lastApplicableInstr = next(instr for instr in instructions if instr.isLastDecodedInstr()) # ignore macro-fused instr.
   lastRelevantRound = max(0, len(uopsForRound) - 2) # last round may be incomplete, thus -2
   firstRelevantRound = min(lastRelevantRound, len(uopsForRound) // 2)
   if (not uopsForRound) or (not uopsForRound[firstRelevantRound][lastApplicableInstr]):
      # only possible with minIterations < 1: the simulation stopped before the first iteration was complete
      raise InputError('no iteration was completed (minIterations must be at least 1, or minCycles larger)')
   if lastRelevantRound - firstRelevantRound > 10:
      for rnd in range(lastRelevantRound, lastRelevantRound - 5, -1):
         if uopsForRound[firstRelevantRound][lastApplicableInstr][-1].retireIdx == uopsForRound[rnd][lastApplicableInstr][-1].retireIdx:
            lastRelevantRound = rnd
            break

   if opCachePeriod and (lastRelevantRound - firstRelevantRound >= opCachePeriod):
      lastRelevantRound -= (lastRelevantRound - firstRelevantRound) % opCachePeriod

   uopsForRelRound = uopsForRound[firstRelevantRound:(lastRelevantRound+1)]

   if firstRelevantRound == lastRelevantRound:
      TP = uopsForRelRound[0][lastApplicableInstr][-1].retired
   else:
      TP = round((uopsForRelRound[-1][lastApplicableInstr][-1].retired - uopsForRelRound[0][lastApplicableInstr][-1].retired) / (len(uopsForRelRound)-1), 2)

   if printDetails or (depGraphFile is not None):
      nodesForInstr, edgesForNode = generateLatencyGraph(instructions, uArchConfig, initPolicy)
      maxCycleRatio, edgesOnMaxCycle, comp = computeMaximumLatencyForGraph(instructions, nodesForInstr, edgesForNode)

   if printDetails:
      print('Throughput (in cycles per iteration): {:.2f}'.format(TP))

      relevantInstrInstances = []
      relevantInstrInstancesForInstr = {instr: [] for instr in instructions}
      for instrI in frontEnd.allGeneratedInstrInstances:
         if firstRelevantRound <= instrI.rnd <= lastRelevantRound:
            relevantInstrInstances.append(instrI)
            relevantInstrInstancesForInstr[instrI.instr].append(instrI)

      tableLineData = []
      for instr in instructions:
         instrInstances = relevantInstrInstancesForInstr[instr]
         if any(instrI.regMergeUops for instrI in instrInstances):
            uops = [instrI.regMergeUops for instrI in instrInstances]
            tableLineData.append(TableLineData('<Register Merge Uop>', None, None, uops))
         if any(instrI.stackSyncUops for instrI in instrInstances):
            uops = [instrI.stackSyncUops for instrI in instrInstances]
            tableLineData.append(TableLineData('<Stack Sync Uop>', None, None, uops))

         uops = [instrI.uops for instrI in instrInstances]
         url = None
         if not isinstance(instr, UnknownInstr):
            url = getURL(instr.instrStr)
         tableLineData.append(TableLineData(instr.asm, instr, url, uops))

      printBottlenecks(TP, instructions, relevantInstrInstancesForInstr, disas, alignmentOffset, (not frontEnd.unroll), maxCycleRatio, uArchConfig,
                       lastRelevantRound - firstRelevantRound + 1)

      print('')
      printUopsTable(tableLineData, uArchConfig)
      print('')


   if traceFile is not None:
      #ToDo: use TableLineData instead
      generateHTMLTraceTable(traceFile, instructions, frontEnd.allGeneratedInstrInstances, lastRelevantRound, clock-1)

   if graphFile is not None:
      generateHTMLGraph(graphFile, instructions, frontEnd.allGeneratedInstrInstances, uArchConfig, clock-1)

   if depGraphFile is not None:
      generateGraphvizOutputForLatencyGraph(instructions, nodesForInstr, edgesForNode, edgesOnMaxCycle, comp, depGraphFile)

   if jsonFile is not None:
      generateJSONOutput(jsonFile, instructions, frontEnd, uArchConfig, clock-1)

   return TP


# Disassembles a binary and finds for each instruction the corresponding entry in the XML file.
# With the -iacaMarkers option, only the parts of the code that are between the IACA markers are considered.
def main():
   allMicroArchs = sorted(m for m in MicroArchConfigs if (not '_' in m) and (not MicroArchConfigs[m].experimental))

   parser = argparse.ArgumentParser(description='Disassembler')
   parser.add_argument('filename', help='File to be disassembled')
   parser.add_argument('-iacaMarkers', help='Use IACA markers', action='store_true')
   parser.add_argument('-raw', help='raw file', action='store_true')
   parser.add_argument('-arch', help='Microarchitecture; Possible values: all, ' + ', '.join(allMicroArchs), default='all')
   parser.add_argument('-trace', help='HTML trace', nargs='?', const='trace.html')
   parser.add_argument('-graph', help='HTML graph', nargs='?', const='graph.html')
   parser.add_argument('-TPonly', help='Output only the TP prediction', action='store_true')
   parser.add_argument('-simpleFrontEnd', help='Simulate a simple front end that is only limited by the issue width', action='store_true')
   parser.add_argument('-noMicroFusion', help='Variant that does not support micro-fusion', action='store_true')
   parser.add_argument('-noMacroFusion', help='Variant that does not support macro-fusion', action='store_true')
   parser.add_argument('-alignmentOffset', help='Alignment offset (relative to a 64-Byte cache line), or "all"; default: 0', default='0')
   parser.add_argument('-minIterations', help='Simulate at least this many iterations; default: 10', type=int, default=10)
   parser.add_argument('-minCycles', help='Simulate at least this many cycles; default: 500', type=int, default=500)
   parser.add_argument('-json', help='JSON output', nargs='?', const='result.json')
   parser.add_argument('-depGraph', help='Output the dependency graph; the format is determined by the filename extension', nargs='?', const='dep.svg')
   parser.add_argument('-initPolicy', help='Initial register state; '
                                           'options: "diff" (all registers initially have different values), '
                                           '"same" (they all have the same value), '
                                           '"stack" (they all have the same value, except for the stack and base pointers); '
                                           'default: "diff"', default='diff')
   args = parser.parse_args()

   if not args.arch in list(MicroArchConfigs) + ['all']:
      print('Unsupported microarchitecture')
      exit(1)
   if not args.initPolicy in ['diff', 'same', 'stack']:
      print('Unsupported -initPolicy')
      exit(1)

   if args.arch == 'all':
      if args.TPonly or args.trace or args.graph or args.depGraph or args.json or (args.alignmentOffset == 'all'):
         print('Unsupported parameter combination')
         exit(1)
      disasList = [xed.disasFile(args.filename, chip=MicroArchConfigs[uArch].XEDName, raw=args.raw, useIACAMarkers=args.iacaMarkers) for uArch in allMicroArchs]
      uArchConfigsList = [MicroArchConfigs[uArch] for uArch in allMicroArchs]
      with futures.ProcessPoolExecutor() as executor:
         TPList = list(executor.map(runSimulation, disasList, uArchConfigsList, repeat(int(args.alignmentOffset)), repeat(args.initPolicy),
                                                   repeat(args.noMicroFusion), repeat(args.noMacroFusion), repeat(args.simpleFrontEnd),
                                                   repeat(args.minIterations), repeat(args.minCycles)))
      TPDict = {}
      for uArch, TP in zip(allMicroArchs, TPList):
         TPDict.setdefault(TP, []).append(str(uArch))
      if len(TPDict.keys()) == 1:
         print('Throughput (in cycles per iteration): {:.2f}'.format(next(iter(TPDict))))
      else:
         print('Throughput (in cycles per iteration): {:.2f} - {:.2f}\n'.format(min(TPDict), max(TPDict)))
         for TP, alList in sorted(TPDict.items()):
            print('    - {:.2f} on {}'.format(TP, ', '.join(alList)))
         print()
      exit(0)

   uArchConfig = MicroArchConfigs[args.arch]
   disas = xed.disasFile(args.filename, chip=uArchConfig.XEDName, raw=args.raw, useIACAMarkers=args.iacaMarkers)
   if args.alignmentOffset == 'all':
      if args.TPonly or args.trace or args.graph or args.depGraph or args.json:
         print('Unsupported parameter combination')
         exit(1)
      with futures.ProcessPoolExecutor() as executor:
         TPList = list(executor.map(runSimulation, repeat(disas), repeat(uArchConfig), range(0,64), repeat(args.initPolicy), repeat(args.noMicroFusion),
                                                   repeat(args.noMacroFusion), repeat(args.simpleFrontEnd), repeat(args.minIterations), repeat(args.minCycles)))
      TPDict = {}
      for al, TP in enumerate(TPList):
         TPDict.setdefault(TP, []).append(str(al))
      if len(TPDict.keys()) == 1:
         print('Throughput (in cycles per iteration): {:.2f}'.format(next(iter(TPDict))))
      else:
         print('Throughput (in cycles per iteration): {:.2f} - {:.2f}\n'.format(min(TPDict), max(TPDict)))
         sortedTP = sorted(TPDict.items(), key=lambda x: len(x[1]))
         for TP, alList in sortedTP[:-1]:
            print('    - {:.2f} for alignment offsets in {{{}}}'.format(TP, ', '.join(alList)))
         print('    - {:.2f} otherwise\n'.format(sortedTP[-1][0], sortedTP[-1][1]))
   else:
      TP = runSimulation(disas, uArchConfig, int(args.alignmentOffset), args.initPolicy, args.noMicroFusion, args.noMacroFusion, args.simpleFrontEnd,
                         args.minIterations, args.minCycles, not args.TPonly, args.trace, args.graph, args.depGraph, args.json)
      if args.TPonly:
         print('{:.2f}'.format(TP))


if __name__ == "__main__":
    main()
