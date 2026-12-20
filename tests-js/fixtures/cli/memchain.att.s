# a separator writer with a counter at 0x20(%rbp): the store-to-load chain through it sets the throughput
l: mov 0x8(%rbp),%rcx
cmp %rcx,%rax
je l
mov 0x0(%rbp),%rdx
movb $0x2c,(%rdx,%rax,1)
mov 0x20(%rbp),%rax
inc %rax
mov %rax,0x20(%rbp)
dec %r15
jnz l
