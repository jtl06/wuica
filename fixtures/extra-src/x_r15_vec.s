.intel_syntax noprefix
l:
xorps xmm0, xmm0
addps xmm0, xmm1
pxor xmm2, xmm2
paddd xmm2, xmm0
psubd xmm3, xmm3
psubb xmm3, xmm2
vpxor ymm4, ymm4, ymm4
vxorpd xmm5, xmm5, xmm5
xorps xmm6, xmm1
movss xmm5, xmm0
mulss xmm5, xmm6
movsd xmm7, xmm5
movss xmm8, dword ptr [rdi]
movss xmm8, xmm8
roundps xmm8, xmm7, 1
roundps xmm9, xmm9, 1
vroundpd ymm9, ymm8, 2
roundpd xmm10, xmmword ptr [rdi], 3
vpermq ymm10, ymm9, 0x1b
vpermpd ymm11, ymm10, 0x4e
vpermq ymm12, ymmword ptr [rdi], 0x1b
vpermd ymm13, ymm12, ymm11
dec rcx
jne l
