.intel_syntax noprefix
l:
vaesenc xmm0, xmm0, xmm15
vpaddq xmm0, xmm0, xmm14
vaesdeclast xmm0, xmm0, xmm15
vpxor xmm1, xmm1, xmm13
vaesenc xmm1, xmm15, xmm1
vaesdec xmm1, xmm1, xmm15
vxorps xmm2, xmm2, xmm12
vaesenclast xmm2, xmm2, xmmword ptr [rdi]
vpunpcklqdq xmm2, xmm2, xmm11
vaesenc xmm3, xmm3, xmm0
vmovdqu xmmword ptr [rsi], xmm3
vpextrq rax, xmm3, 1
vpinsrq xmm4, xmm4, rax, 0
vaesenc xmm4, xmm4, xmm15
dec rcx
jne l
