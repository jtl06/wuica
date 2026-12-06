.intel_syntax noprefix
l:
shufps xmm0, xmm0, 0x4e
addps xmm0, xmm15
shufpd xmm0, xmm0, 1
addpd xmm0, xmm15
unpcklps xmm0, xmm14
addps xmm0, xmm15
unpckhps xmm0, xmm14
addps xmm0, xmm15
unpcklpd xmm0, xmm14
addpd xmm0, xmm15
unpckhpd xmm0, xmm14
addpd xmm0, xmm15
blendps xmm0, xmm14, 5
addps xmm0, xmm15
movlhps xmm0, xmm14
addps xmm0, xmm15
movhlps xmm0, xmm14
addps xmm0, xmm15
movshdup xmm0, xmm0
addps xmm0, xmm15
movsldup xmm0, xmm0
addps xmm0, xmm15
movddup xmm0, xmm0
addpd xmm0, xmm15
insertps xmm0, xmm14, 0x10
addps xmm0, xmm15
blendpd xmm0, xmm14, 1
addpd xmm0, xmm15
dec rcx
jne l
