.intel_syntax noprefix
l:
mulps xmm0, xmm1
pand xmm0, xmm2
andps xmm0, xmm3
paddd xmm0, xmm4
addps xmm0, xmm5
por xmm0, xmm6
orps xmm0, xmm7
pxor xmm0, xmm8
xorpd xmm0, xmm9
psubd xmm0, xmm10
vmovss xmm1, xmm1, xmm0
vpaddd xmm1, xmm1, xmm2
movss xmm11, xmm0
paddq xmm11, xmm1
mulsd xmm12, xmm11
pshufd xmm12, xmm12, 0x1b
movd eax, xmm1
add eax, 1
movd xmm0, eax
cvtsi2ss xmm3, eax
pinsrd xmm4, eax, 1
pextrd ebx, xmm4, 2
vmovq rdx, xmm0
vmovq xmm13, rdx
movaps xmmword ptr [rsi], xmm0
vperm2i128 ymm14, ymm14, ymm15, 1
vaddps ymm14, ymm14, ymm15
dec rcx
jne l
