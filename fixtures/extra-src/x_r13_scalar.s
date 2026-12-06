.intel_syntax noprefix
l:
paddd xmm0, xmm12
movss xmm1, xmm0
paddd xmm1, xmm12
movsd xmm0, xmm1
vpaddd xmm2, xmm2, xmm12
vmovss xmm2, xmm2, xmm2
vpaddq xmm2, xmm2, xmm12
vmovsd xmm2, xmm11, xmm2
movss xmm3, dword ptr [rsi]
paddd xmm3, xmm12
movss dword ptr [rdi], xmm3
dec rcx
jne l
