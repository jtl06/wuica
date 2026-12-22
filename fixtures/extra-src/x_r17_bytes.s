# model round 17: narrow stores to two blocks of 32 bytes in turn, also through an index and by read-modify-write (storeCommitRule)
.intel_syntax noprefix
l:
  mov byte ptr [rdi], al
  mov byte ptr [rsi], al
  mov byte ptr [rdi+1], bl
  mov word ptr [rsi+2], bx
  add byte ptr [rdi+rcx+40], 1
  mov dword ptr [rdi+rcx*4+80], ebx
  add rdi, 1
  add rsi, 2
  dec r15
  jne l
