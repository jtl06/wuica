.intel_syntax noprefix
l:
sha1rnds4 xmm0, xmm1, 0
paddd xmm1, xmm15
sha1rnds4 xmm0, xmm1, 1
sha1nexte xmm2, xmm0
sha1rnds4 xmm3, xmm2, 2
movdqa xmm4, xmm3
sha1rnds4 xmm5, xmm4, 3
sha1rnds4 xmm5, xmm5, 0
sha1rnds4 xmm6, xmmword ptr [rdi], 1
pxor xmm6, xmm14
sha1rnds4 xmm6, xmm3, 2
sha1msg1 xmm7, xmm6
sha1msg2 xmm7, xmm5
dec rcx
jne l
