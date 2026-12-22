# model round 17: stores through pointers that are loaded, one from memory that the loop writes (storeCommitRule, storeCommitCycles)
.intel_syntax noprefix
l:
  mov rax, [rsi]
  mov byte ptr [rax], cl
  mov byte ptr [rax+33], cl
  mov byte ptr [rax+1], cl
  add rax, 1
  mov [rsi], rax
  mov rdx, [r8]
  mov byte ptr [rdx], cl
  add r8, 8
  dec r15
  jne l
