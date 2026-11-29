.intel_syntax noprefix
l:
mov rax, qword ptr [rdi+rax*8]
mov rax, qword ptr [rdi+rax+0x40]
xor rax, qword ptr [rdi+rax*4]
movsxd rax, dword ptr [rdi+rax*2+8]
movzx eax, byte ptr [rdi+rax+5]
vmovdqu xmm0, xmmword ptr [rdi+rax*8]
vpaddd xmm0, xmm0, xmmword ptr [rsi+rax*4+16]
vpaddd ymm1, ymm1, ymmword ptr [rdi+rax*2+32]
vmovq rdx, xmm0
add rax, rdx
add qword ptr [rsi+rax*8+64], rdx
mov rdx, qword ptr [rax*4+0x1000]
add rax, rdx
dec rcx
jne l
