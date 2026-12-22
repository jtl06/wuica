# model round 17: stores next to the code, at an absolute address and to the stack: their blocks follow from the address (storeCommitRule)
.intel_syntax noprefix
l:
  mov byte ptr [rip+0x101], al
  mov byte ptr [rip+0x11f], al
  mov word ptr [rip+0x100], ax
  mov byte ptr [0x1003], al
  mov byte ptr [0x1023], al
  push rax
  mov byte ptr [rsp+3], bl
  pop rdx
  mov byte ptr [rsp-40], bl
  dec r15
  jne l
