.intel_syntax noprefix
l:
inc rax
adc rbx, rax
dec rdx
cmovs rsi, rdx
rol r8, 3
setc r9b
ror r8, cl
bt r10, rax
cmc
adcx r11, rbx
adox r12, rbx
clc
mov ah, 0x41
sahf
stc
adc r13, r12
inc qword ptr [rdi]
dec dword ptr [rdi+8]
bt qword ptr [rdi], 5
inc r14d
jz l
dec rcx
jne l
