# model round 16: a stack frame that moves: push, pop, call, ret and rsp arithmetic between a store and its load
.intel_syntax noprefix
l:
  mov [rsp+8], rax
  push rbx
  sub rsp, 32
  mov rax, [rsp+48]
  call f
f:
  mov rdx, [rsp]
  lea rbx, [rsp+8]
  add [rbx+8], rdx
  ret
  add rax, [rsp+8]
  add rsp, 32
  pop rbx
  dec r15
  jne l
