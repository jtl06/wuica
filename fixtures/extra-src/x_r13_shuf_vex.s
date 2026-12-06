.intel_syntax noprefix
l:
vshufps ymm0, ymm0, ymm14, 0x4e
vaddps ymm0, ymm0, ymm15
vunpcklpd ymm0, ymm0, [rsi]
vaddpd ymm0, ymm0, ymm15
vmovshdup ymm0, ymm0
vaddps ymm0, ymm0, ymm15
vblendps ymm0, ymm0, [rsi+32], 0x55
vaddps ymm0, ymm0, ymm15
vinsertps xmm0, xmm0, [rsi+64], 0x10
vaddps xmm0, xmm0, xmm15
vshufpd xmm1, xmm1, xmm14, 1
vpaddq xmm1, xmm1, xmm13
vunpckhps xmm1, xmm1, [rsi+96]
vpaddd xmm1, xmm1, xmm13
vblendvps xmm1, xmm1, xmm14, xmm12
vpaddd xmm1, xmm1, xmm13
dec rcx
jne l
