.intel_syntax noprefix
l:
imul rax, rbx
lea rdx, [rdx+rax]
popcnt rsi, rdx
xor r8, rsi
pext r9, r8, r10
and r9, rdx
add r8, r9
imul r11, r11, 7
or r11, r8
mul r12
push rax
pop rbx
cmp rbx, r8
adc r13, r14
shl r13, cl
imul r10d, dword ptr [rdi]
add r10, r13
lzcnt r15, r10
sub r15, rax
dec rcx
jne l
