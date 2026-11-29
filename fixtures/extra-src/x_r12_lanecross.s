.intel_syntax noprefix
l:
vextracti128 xmm0, ymm13, 1
vextracti128 xmm1, ymm13, 1
vinserti128 ymm2, ymm13, xmm14, 1
vinserti128 ymm3, ymm13, xmm14, 1
vpmovzxbw ymm4, xmm13
vpmovzxbw ymm5, xmm13
vpermq ymm6, ymm13, 0xd8
vpermq ymm7, ymm13, 0xd8
vperm2i128 ymm8, ymm13, ymm14, 0x31
vperm2i128 ymm9, ymm13, ymm14, 0x31
vpmovzxbw xmm10, xmm13
vpaddw ymm11, ymm13, ymm14
dec rcx
jne l
