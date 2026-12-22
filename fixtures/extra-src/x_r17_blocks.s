# model round 17: stores that cross a block of 32 bytes, stores as wide as a block, and half of an XMM register (storeCommitRule)
.intel_syntax noprefix
l:
  vmovups ymmword ptr [rdi+8], ymm0
  vmovups xmmword ptr [rdi+40], xmm1
  mov qword ptr [rdi+60], rax
  mov dword ptr [rsi+30], eax
  mov dword ptr [rsi+34], eax
  movhps qword ptr [rdx+28], xmm2
  add rdi, 48
  dec r15
  jne l
