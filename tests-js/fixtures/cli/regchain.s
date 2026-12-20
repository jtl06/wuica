# a register chain (no store to load): nothing to name through memory
l: cmp %rdx,%r8
je l
movb $0x2c,(%rdx)
inc %rdx
dec %r15
jnz l
