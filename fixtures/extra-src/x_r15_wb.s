.intel_syntax noprefix
l:
vfmadd231ps ymm0, ymm1, ymm2
vaddps ymm3, ymm3, ymm4
vmulps ymm5, ymm5, ymm6
vandps ymm7, ymm7, ymm8
vpaddd ymm9, ymm9, ymm10
vfnmadd213ps xmm11, xmm12, xmm13
vaddps xmm14, xmm14, xmm15
vfmadd231ps ymm0, ymm1, ymm2
vpaddd ymm9, ymm9, ymm10
vmaxps ymm3, ymm3, ymm4
vcvtdq2ps ymm7, ymm7
vpmulld xmm8, xmm8, xmm9
vdivps xmm1, xmm1, xmm2
vfmadd132pd ymm5, ymm6, ymmword ptr [rdi]
dec rcx
jne l
