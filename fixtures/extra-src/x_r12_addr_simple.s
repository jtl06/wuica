.intel_syntax noprefix
l:
mov rax, qword ptr [rdi+rax]
mov rax, qword ptr [rax+0x40]
xor rax, qword ptr [rdi+rax]
movsxd rax, dword ptr [rax+8]
movzx eax, byte ptr [rdi+rax]
vmovdqu xmm0, xmmword ptr [rdi+rax]
vpaddd xmm0, xmm0, xmmword ptr [rax+16]
vpaddd ymm1, ymm1, ymmword ptr [rdi+rax]
vmovq rdx, xmm0
add rax, rdx
add qword ptr [rsi+rax], rdx
mov rdx, qword ptr [rax*1+0x1000]
add rax, rdx
mov rdx, qword ptr [rip+0x100]
dec rcx
jne l
