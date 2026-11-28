.intel_syntax noprefix
l:
vpbroadcastd ymm0, xmm13
vpbroadcastd ymm1, dword ptr [rdi+rax*4]
vbroadcasti128 ymm2, xmmword ptr [rdi+32]
vpmovzxbw ymm3, xmmword ptr [rdi+rax*2+16]
vinserti128 ymm4, ymm13, xmmword ptr [rdi+64], 1
vextractf128 xmm5, ymm13, 1
vextracti128 xmmword ptr [rsi], ymm13, 1
vpermd ymm6, ymm14, ymm13
vpermpd ymm7, ymm13, 0x1b
vpmovsxwd ymm8, xmm13
vpshufb ymm9, ymm13, ymm14
add rax, 1
and eax, 0xfff
dec rcx
jne l
