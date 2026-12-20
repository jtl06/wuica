	.intel_syntax noprefix
	.text
	.globl	first
	.type	first,@function
first:
	lea	eax, [rdi + 2*rsi]
	imul	eax, edx
	ret
	.size	first, .-first
	# data between the functions: movabs rax, imm64's prefix and opcode, so a decode from first takes second's first 8
	# bytes as its immediate (the -range tests: second's boundaries come from its own start)
	.byte	0x48, 0xb8
	.globl	second
	.type	second,@function
second:
	mov	ecx, 100
	xor	eax, eax
1:	add	rax, qword ptr [rdi]
	add	rdi, 8
	dec	ecx
	jne	1b
	ret
	.size	second, .-second
