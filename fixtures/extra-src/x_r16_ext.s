# model round 16: addresses through lea, 32-bit arithmetic, extensions, partial register writes and a spilled pointer
.intel_syntax noprefix
l:
  lea rdx, [rsi+rcx*8]
  mov [rsi+rcx*8+8], rax
  mov rax, [rdx+8]
  movsxd rbx, r9d
  add rax, [rdi+rbx*4]
  mov [rdi+rbx*4+4], eax
  add r9d, 1
  mov r10b, 7
  mov r11, [r12+r10]
  add r11, 1
  mov [r12+r10], r11
  mov [rsp+16], r13
  mov r14, [rsp+16]
  mov [r14+8], r11
  add r11, [r13+8]
  dec r15
  jne l
