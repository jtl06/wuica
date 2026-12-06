.intel_syntax noprefix
l:
aesenc xmm0, xmm15
aesenc xmm0, xmm15
pxor xmm0, xmm14
aesdec xmm0, xmm15
aesenclast xmm1, xmm15
xorps xmm1, xmm13
aesdeclast xmm1, xmm15
paddq xmm1, xmm12
aesenc xmm2, xmmword ptr [rdi]
pshufb xmm2, xmm11
movdqa xmmword ptr [rsi], xmm2
aesimc xmm3, xmm0
aesenc xmm3, xmm15
movq rax, xmm3
movq xmm4, rax
aesdec xmm4, xmm3
dec rcx
jne l
