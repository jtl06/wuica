# model round 16: many stores between a store and its load, stores that overlap, and read-modify-write with an index
.intel_syntax noprefix
l:
  movups [rdi], xmm0
  mov [rdi+8], ax
  mov ebx, [rdi+4]
  mov rdx, [rdi+8]
  lea r8, [rdi+16]
  mov [r8], rax
  mov [r8+8], rax
  mov [r8+16], rax
  mov [r8+24], rax
  mov [r8+32], rax
  mov [r8+40], rax
  mov [r8+48], rax
  mov [r8+56], rax
  mov [r8+64], rax
  mov [r8+72], rax
  mov [r8+80], rax
  mov [r8+88], rax
  mov [r8+96], rax
  mov [r8+104], rax
  mov [r8+112], rax
  mov rax, [rdi+16]
  add rax, [rdi+24]
  add [r9+rcx*4], eax
  add [r9+rcx*4], ebx
  dec r15
  jne l
