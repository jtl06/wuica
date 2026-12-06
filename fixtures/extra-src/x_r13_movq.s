.intel_syntax noprefix
l:
movq xmm0, xmm0
addps xmm0, xmm15
vmovq xmm1, xmm1
vaddpd xmm1, xmm1, xmm14
.byte 0x66, 0x0f, 0xd6, 0xd2
addps xmm2, xmm15
.byte 0xc5, 0xf9, 0xd6, 0xdb
vaddps xmm3, xmm3, xmm15
movq xmm4, xmm4
paddd xmm4, xmm13
dec rcx
jne l
