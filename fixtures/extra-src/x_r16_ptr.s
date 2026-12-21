# model round 16: pointers that move in the loop (canonicalAddresses): the load reads what an earlier iteration stored
.intel_syntax noprefix
l:
  movd xmm0, dword ptr [rdi-4]
  movd xmm1, dword ptr [rsi]
  paddb xmm0, xmm1
  movd dword ptr [rdi], xmm0
  mov rax, [r8]
  add rax, 1
  mov [r8+16], rax
  add [r9+rcx*8+8], rax
  mov rdx, [r9+rcx*8]
  inc rcx
  add r8, 8
  add rdi, 4
  add rsi, 4
  cmp rdi, r10
  jne l
