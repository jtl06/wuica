"""The blocks of model round 16 (canonicalAddresses and the conditions of memory renaming), used by gen_model_r16_cases.py and
gen_address_cases.py: (name, code) with ';' between the instructions; the loop branch is added (r15 is its counter)."""
import random

CHAIN = 'mov [%s], rax; mov rax, [%s]; add rax, 1'
OTHERS = lambda n: ''.join('mov [rbx+%d], rdx; ' % (8 * i) for i in range(n))

BLOCKS = [
   # the same address, written in different ways
   ('same', CHAIN % ('rsi+8', 'rsi+8')),
   ('other_disp', CHAIN % ('rsi+8', 'rsi+16')),
   ('other_ptr', CHAIN % ('rsi', 'rdi')),
   ('swapped', CHAIN % ('rsi+rcx', 'rcx+rsi')),
   ('swapped2', CHAIN % ('rsi+rcx*2', 'rcx+rsi*2')),
   ('twice', CHAIN % ('rsi*2', 'rsi+rsi')),
   ('scale8', 'lea rdx, [rcx+rcx]; lea rdx, [rdx+rdx]; ' + CHAIN % ('rsi+rcx*4+8', 'rsi+rdx+8')),
   # a stack frame that moves
   ('frame', 'mov [rsp+8], rax; sub rsp, 32; mov rax, [rsp+40]; add rax, 1; add rsp, 32'),
   ('frame_twin', 'mov [rsp+8], rax; sub rsp, 32; mov rax, [rsp+48]; add rax, 1; add rsp, 32'),
   ('frame_old_view', 'mov [rsp+8], rax; sub rsp, 32; mov rax, [rsp+8]; add rax, 1; add rsp, 32'),
   ('push_pop', 'mov [rsp-8], rax; push rbx; mov rax, [rsp]; add rax, 1; pop rcx'),
   ('push_pop2', 'push rax; push rbx; pop rcx; pop rax'),
   ('push_below', 'mov [rsp+8], rax; push rbx; mov rax, [rsp+16]; pop rcx'),
   ('push_mem', 'push qword ptr [rsi]; pop rax; push qword ptr [rsi]; pop rbx'),
   ('pop_mem', 'push rax; pop qword ptr [rsi+8]; lea rdi, [rsi+8]; mov rax, [rdi]; add rax, 1'),
   ('push_rsp', 'push rsp; mov rax, [rsp]; mov [rax], rbx; pop rcx; mov rbx, [rcx]; add rbx, 1'),
   ('push16', 'push ax; push bx; pop cx; pop dx; mov ax, [rsp-2]'),
   ('call_ret', 'call 1f; 1: mov rax, [rsp]; add rax, 1; mov [rsp+8], rax; ret; mov rbx, [rsp]'),
   ('leave', 'push rbp; mov rbp, rsp; sub rsp, 64; mov [rbp-8], rax; mov rax, [rsp+56]; add rax, 1; leave; pop rbp'),
   ('enter', 'enter 32, 0; mov [rsp+8], rax; mov rax, [rsp+8]; add rax, 1; leave'),
   ('leave_load', 'mov [rsp+8], rax; leave; mov rax, [rsp]; add rax, 1; lea rbp, [rsp-64]'),
   ('enter_load', 'mov [rsp-8], rax; enter 32, 0; mov rax, [rsp]; add rax, 1; leave'),
   ('rbp_frame', 'mov rbp, rsp; mov [rsp+16], rax; mov rax, [rbp+16]; add rax, 1'),
   ('rsp_rbp_same', 'mov [rsp+8], rax; mov rax, [rbp+8]; add rax, 1'),
   ('rsi_rdi_same', 'mov [rsi+8], rax; mov rax, [rdi+8]; add rax, 1; mov rbx, [rsp+8]'),
   # a pointer that moves: the distance in iterations
   ('step1', 'mov rax, [rdi]; add rax, 1; mov [rdi+8], rax; add rdi, 8'),
   ('step2', 'mov rax, [rdi]; add rax, 1; mov [rdi+16], rax; add rdi, 8'),
   ('step3', 'mov rax, [rdi]; add rax, 1; mov [rdi+24], rax; add rdi, 8'),
   ('step8', 'mov rax, [rdi]; add rax, 1; mov [rdi+64], rax; add rdi, 8'),
   ('step9', 'mov rax, [rdi]; add rax, 1; mov [rdi+72], rax; add rdi, 8'),
   ('step40', 'mov rax, [rdi]; add rax, 1; mov [rdi+320], rax; add rdi, 8'),
   ('step_away', 'mov rax, [rdi+8]; add rax, 1; mov [rdi], rax; add rdi, 8'),
   ('step_half', 'mov eax, [rdi]; add eax, 1; mov [rdi+12], eax; add rdi, 8'),
   ('step_down', 'mov rax, [rdi]; add rax, 1; mov [rdi-8], rax; sub rdi, 8'),
   ('step_lea', 'mov rax, [rdi]; add rax, 1; mov [rdi+8], rax; lea rdi, [rdi+8]'),
   ('step_reg', 'mov rax, [rdi]; add rax, 1; mov [rdi+rdx], rax; add rdi, rdx'),
   ('step_sub_reg', 'mov rax, [rdi+rdx]; add rax, 1; mov [rdi], rax; sub rdi, rdx'),
   ('step_index', 'mov rax, [rdi+rcx*8]; add rax, 1; mov [rdi+rcx*8+8], rax; inc rcx'),
   ('step_index32', 'mov rax, [rdi+rcx*8]; add rax, 1; mov [rdi+rcx*8+8], rax; add ecx, 1'),
   ('step_dec32', 'mov rax, [rdi+rcx*8]; add rax, 1; mov [rdi+rcx*8-8], rax; dec ecx'),
   ('step_movsxd', 'movsxd rdx, ecx; mov rax, [rdi+rdx*8]; add rax, 1; mov [rdi+rdx*8+8], rax; add ecx, 1'),
   ('step_cdqe', 'cdqe; mov rdx, [rdi+rax*8]; add rdx, 1; mov [rdi+rax*8+8], rdx; add eax, 1'),
   ('step_vec', 'movups xmm0, [rdi]; paddd xmm0, xmm1; movups [rdi+16], xmm0; add rdi, 16'),
   ('step_ymm_half', 'vmovups ymm0, [rdi]; vpaddd ymm0, ymm0, ymm1; vmovups [rdi+16], ymm0; add rdi, 16'),
   ('step_rmw', 'add [rdi], rax; add rax, [rdi-8]; add rdi, 8'),
   ('step_loaded', 'mov rax, [rdi]; add rax, 1; mov [rdi+rdx+8], rax; add rdi, rdx; mov rdx, [rsi]; add rdi, 8'),
   ('step_loaded4', 'mov rax, [rdi+rcx*4]; add rax, 1; mov [rdi+rcx*4+8], rax; add rcx, rdx; mov rdx, [rsi+rcx]'),
   ('double', 'mov [rsi+rcx], rax; mov rax, [rsi+rcx]; add rax, 1; add rcx, rcx'),
   ('double_const', 'mov [rsi+rcx], rax; mov rax, [rsi+rcx]; add rax, 1; lea rcx, [rcx+rcx+1]; movzx edx, cl; mov rbx, [rsi+rdx]'),
   ('triple', 'lea rcx, [rcx+rcx*2+4]; mov [rsi+rcx], rax; lea rdx, [rcx+8]; mov rax, [rsi+rdx-8]; add rax, 1'),
   # lea
   ('lea_disp', 'lea rdi, [rsi+8]; mov [rsi+8], rax; mov rax, [rdi]; add rax, 1'),
   ('lea_disp_twin', 'lea rdi, [rsi+16]; mov [rsi+8], rax; mov rax, [rdi]; add rax, 1'),
   ('lea_index', 'lea rdi, [rsi+rcx*8]; mov [rsi+rcx*8+8], rax; mov rax, [rdi+8]; add rax, 1'),
   ('lea_index_only', 'lea rdi, [rcx*8+16]; mov [rsi+rcx*8+24], rax; mov rax, [rsi+rdi+8]; add rax, 1'),
   ('lea_equal', 'lea rdi, [rsi+rcx*8]; lea rdx, [rsi+rcx*8]; mov [rdi], rax; mov rax, [rdx]; add rax, 1'),
   ('lea_different', 'lea rdi, [rsi+rcx*8]; lea rdx, [rsi+rcx*4]; mov [rdi], rax; mov rax, [rdx]; add rax, 1'),
   ('lea_mov_add', 'lea rdi, [rsi+rcx]; mov rdx, rsi; add rdx, rcx; mov [rdi], rax; mov rax, [rdx]; add rax, 1'),
   ('lea32', 'lea edx, [rcx+1]; mov [rsi+rcx+1], rax; mov rax, [rsi+rdx]; add rcx, rbx'),
   ('lea32_both', 'mov ecx, ebx; lea edx, [rcx+1]; mov [rsi+rcx+1], rax; mov rax, [rsi+rdx]; add rbx, rbp'),
   ('lea64_of_32', 'lea rdx, [ecx+8]; mov [rsi+rdx], rax; mov ebx, ecx; mov rax, [rsi+rbx+8]; add rax, 1'),
   ('lea16', 'lea cx, [rsi+8]; mov [rcx], rax; mov rax, [rcx]; add rax, 1'),
   # RIP-relative and absolute addresses; a displacement of 0 is a relocation of object code
   ('rip', 'mov [rip+0x1000], rax; mov rax, [rip+0xff9]; add rax, 1'),
   ('rip_same_disp', 'mov [rip+0x1000], rax; nop; mov rax, [rip+0x1000]; add rax, 1'),
   ('rip_zero', 'mov [rip+0], rax; mov rax, [rip+0]; add rax, 1'),
   ('rip_lea', 'lea rdi, [rip+0x1007]; mov [rip+0x1000], rax; mov rax, [rdi]; add rax, 1'),
   ('rip_lea_zero', 'lea rdi, [rip+0]; lea rdx, [rip+0]; mov [rdi], rax; mov rax, [rdx]; add rax, 1'),
   ('rip_lea_zero2', 'lea rdi, [rip+0]; mov [rdi], rax; mov rax, [rdi]; add rax, 1; mov rbx, [rip+0]'),
   ('rip_back', 'mov [rip-0x7], rax; mov rax, [rip-0xe]; add rax, 1'),
   ('rip_index', 'lea rdi, [rip+0x1000]; mov [rdi+rcx*8], rax; lea rdx, [rdi+rcx*8]; mov rax, [rdx]; add rax, 1'),
   ('absolute', 'mov [0x1000], rax; mov ecx, 0x1000; mov rax, [rcx]; add rax, 1'),
   ('absolute2', 'mov [0x1000], rax; mov rax, [0x1000]; add rax, 1'),
   ('absolute_index', 'mov [rcx*8+0x1000], rax; mov rax, [rcx*8+0x1000]; add rax, 1'),
   # what is not followed
   ('changed', 'mov [rsi], rax; mov rsi, [rbx]; mov rax, [rsi]; add rax, 1; mov rsi, rdx'),
   ('imul', 'mov [rsi+rcx], rax; imul rcx, rdx; mov rax, [rsi+rcx]; add rax, 1'),
   ('adc', 'mov [rsi+8], rax; adc rsi, 8; mov rax, [rsi]'),
   ('sbb', 'mov [rsi], rax; sbb rsi, 8; mov rax, [rsi+8]'),
   ('xadd', 'mov [rsi], rax; xadd rsi, rdx; mov rax, [rsi]'),
   ('xchg', 'mov [rsi], rax; xchg rsi, rdi; mov rax, [rsi]; add rax, 1'),
   ('cmov', 'mov [rsi], rax; cmovz rsi, rdi; mov rax, [rsi]; add rax, 1'),
   ('shl', 'mov [rsi+rcx*4], rax; mov rdx, rcx; shl rdx, 2; mov rax, [rsi+rdx]; add rax, 1'),
   ('add_mem', 'add rsi, [rbx]; mov [rsi], rax; mov rax, [rsi]; add rax, 1'),
   ('add8', 'mov [rsi+rcx+1], rax; add cl, 1; mov rax, [rsi+rcx]; add rax, 1'),
   ('add32', 'mov [rsi+rcx+1], rax; mov rdx, rcx; add edx, 1; mov rax, [rsi+rdx]; add rcx, rbx'),
   ('inc8', 'inc cl; mov [rsi+rcx], rax; mov rax, [rsi+rcx]; add rax, 1'),
   # extensions
   ('movzx', 'movzx edx, cl; mov [rsi+rcx], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('movzx_twice', 'movzx edx, cl; movzx ebx, cl; mov [rsi+rbx], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('movzx_counter', 'movzx edx, cl; mov rax, [rsi+rdx*8]; add rax, 1; mov [rsi+rdx*8+8], rax; add ecx, 1'),
   ('movzx_ah_al', 'movzx edx, ch; movzx ebx, cl; mov [rsi+rbx], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('movzx_ah_ah', 'movzx edx, ch; movzx ebx, ch; mov [rsi+rbx], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('movzx_16_8', 'movzx edx, cx; movzx ebx, cl; mov [rsi+rbx], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('movzx_32_64', 'movzx edx, cl; movzx rbx, cl; mov [rsi+rbx], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('movsx_movzx', 'movsx edx, cl; movzx ebx, cl; mov [rsi+rbx], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('movsx_twice', 'movsx rdx, cx; movsx rbx, cx; mov [rsi+rbx], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('movzx64_trunc', 'movzx rdx, cl; mov ebx, edx; mov [rsi+rbx], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('movsx64_trunc', 'movsx rdx, cl; mov ebx, edx; mov [rsi+rbx], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('mov32', 'mov edx, ecx; mov [rsi+rcx], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('mov32_twice', 'mov edx, ecx; mov ebx, ecx; mov [rsi+rbx], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('mov32_disp', 'lea rdx, [rcx+8]; mov edx, edx; mov ebx, ecx; mov [rsi+rbx+8], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('movsxd_mov32', 'movsxd rdx, ecx; mov ebx, ecx; mov [rsi+rbx], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('movsxd_twice', 'movsxd rdx, ecx; lea rbx, [rcx+4]; movsxd rbx, ebx; mov [rsi+rbx], rax; mov rax, [rsi+rdx+4]; add rax, 1'),
   ('addr32', 'mov [edi+8], rax; mov ebx, edi; mov rax, [rbx+8]; add rax, 1'),
   ('addr32_both', 'mov [edi+ecx*4+8], rax; mov rax, [edi+ecx*4+8]; add rax, 1; add edi, 4'),
   # constants: 32-bit results wrap around, addresses are modulo 2^64, register values are not
   ('wrap32', 'mov ecx, 0xffffffff; add ecx, 9; mov [rsi+8], rax; mov rax, [rsi+rcx]; add rax, 1'),
   ('wrap32_sub', 'xor ecx, ecx; sub ecx, 8; mov rdx, 0xfffffff8; mov [rsi+rdx], rax; mov rax, [rsi+rcx]; add rax, 1'),
   ('wrap32_sym', 'mov ecx, ecx; mov edx, ecx; add edx, 0x7fffffff; add edx, 0x7fffffff; add edx, 2; mov [rsi+rcx], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('sext_const', 'mov ecx, 0xfffffff0; movsxd rdx, ecx; mov [rsi-16], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('sext_const_pos', 'mov ecx, 0x7ffffff0; movsxd rdx, ecx; mov [rsi+0x7ffffff0], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('wrap64', 'movabs rcx, 0x7fffffffffffffff; lea rcx, [rcx+rcx+10]; mov [rsi+8], rax; mov rax, [rsi+rcx]; add rax, 1'),
   ('unreduced', 'movabs rcx, 0x7fffffffffffffff; add rcx, rcx; mov rdx, -2; movzx ecx, cl; movzx edx, dl; mov [rsi+rcx], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('unreduced_twin', 'movabs rcx, 0x7fffffffffffffff; add rcx, -1; movabs rdx, 0x7ffffffffffffffe; movzx ecx, cl; movzx edx, dl; mov [rsi+rcx], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('unreduced_bytes', 'movabs rcx, 0x7fffffffffffffff; lea rcx, [rcx+rcx+2]; mov cl, 1; xor edx, edx; mov dl, 1; mov [rsi+rcx], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('unreduced_reg', 'mov rdx, rbx; mov rcx, rbx; mov dl, 1; mov cl, 1; movabs r8, 0x7fffffffffffffff; add rcx, r8; add rcx, r8; add rcx, 2; mov cl, 2; mov dl, 2; '
                     'mov [rsi+rcx], rax; mov rax, [rsi+rdx]; add rax, 1'),
   ('zero', 'mov [rsi+rcx], rax; xor ecx, ecx; mov rax, [rsi+rcx]; mov rcx, [rbx]'),
   ('zero_index', 'xor ecx, ecx; mov [rsi+rcx*8+8], rax; mov rax, [rsi+8]; add rax, 1'),
   ('zero_sub', 'sub rcx, rcx; mov [rsi+rcx*8+8], rax; mov rax, [rsi+8]; add rax, 1'),
   ('xor_other', 'xor rcx, rdx; mov [rsi+rcx], rax; mov rax, [rsi+rcx]; add rax, 1'),
   ('cancel', 'mov rcx, rsi; add rcx, rdx; sub rcx, rsi; mov [rbx+rcx], rax; mov rax, [rbx+rdx]; add rax, 1'),
   ('cancel64', 'mov rcx, rdx; ' + 'add rcx, rcx; ' * 64 + 'mov [rsi+rcx], rax; mov rax, [rsi]; add rax, 1'),
   ('neg_scale', 'mov rcx, rsi; sub rcx, rdx; sub rcx, rdx; lea rdi, [rcx+rdx*2+8]; mov [rsi+8], rax; mov rax, [rdi]; add rax, 1'),
   # 8- and 16-bit writes of an immediate
   ('cl', 'mov cl, 3; mov rax, [rsi+rcx*8]; add rax, 1; mov [rsi+rcx*8], rax'),
   ('r8b', 'mov r8b, 0xa; mov rax, [rsi+r8*8]; add rax, 1; mov [rsi+r8*8], rax'),
   ('cx', 'mov cx, 0x1234; mov rax, [rsi+rcx*8]; add rax, 1; mov [rsi+rcx*8], rax'),
   ('ch', 'mov ch, 3; mov rax, [rsi+rcx*8]; add rax, 1; mov [rsi+rcx*8], rax'),
   ('cl_ch', 'mov cl, 3; mov ch, 4; mov rax, [rsi+rcx*8]; add rax, 1; mov [rsi+rcx*8], rax'),
   ('cl_twice', 'mov cl, 3; mov [rsi+rcx], rax; mov cl, 3; mov rax, [rsi+rcx]; add rax, 1'),
   ('cl_other', 'mov cl, 3; mov [rsi+rcx], rax; mov cl, 4; mov rax, [rsi+rcx]; add rax, 1'),
   ('cl_back', 'mov cl, 3; mov [rsi+rcx], rax; mov cl, 4; mov rbx, [rsi+rcx]; mov cl, 3; mov rax, [rsi+rcx]; add rax, 1'),
   ('ch_not_cl', 'mov cl, 3; mov [rsi+rcx], rax; mov rcx, rbx; mov ch, 3; mov rax, [rsi+rcx]; mov rcx, rbx'),
   ('cx_is_cl_ch', 'mov rcx, rbx; mov cx, 0x403; mov [rsi+rcx], rax; mov rcx, rbx; mov cl, 3; mov ch, 4; mov rax, [rsi+rcx]'),
   ('cx_neg', 'mov rcx, rbx; mov cx, -2; mov [rsi+rcx], rax; mov rcx, rbx; mov cl, 0xfe; mov ch, 0xff; mov rax, [rsi+rcx]'),
   ('cl_below', 'mov cl, 3; mov [rsi+rcx], rax; mov rcx, rbx; mov cl, 3; mov rax, [rsi+rcx]; imul rbx, rbx'),
   ('cl_changed', 'mov cl, 3; mov [rsi+rcx], rax; add rcx, 256; mov cl, 3; mov rax, [rsi+rcx]'),
   ('cl_add_back', 'mov cl, 3; mov [rsi+rcx], rax; add rcx, 5; sub rcx, 5; mov ch, 1; mov cl, 3; mov rax, [rsi+rcx]'),
   ('cl_dl', 'mov [rsi+rcx], rax; mov cl, dl; mov rax, [rsi+rcx]; add rax, 1'),
   ('cl_mem', 'mov cl, [rbx]; mov [rsi+rcx], rax; mov rax, [rsi+rcx]; add rax, 1'),
   ('ecx_after_cl', 'mov cl, 3; mov ecx, ecx; mov [rsi+rcx], rax; mov cl, 3; mov rax, [rsi+rcx]; add rax, 1'),
   # loaded values (loadValueNumbering)
   ('spill', 'mov [rsp+8], rdi; mov rdx, [rsp+8]; mov [rdx+8], rax; mov rax, [rdi+8]; add rax, 1'),
   ('spill_moving', 'mov [rsp+8], rdi; add rdi, 8; mov rdx, [rsp+8]; mov [rdx+8], rax; mov rax, [rdi]; add rax, 1'),
   ('spill_frame', 'mov [rsp+8], rdi; sub rsp, 16; mov rdx, [rsp+24]; mov [rdx+8], rax; mov rax, [rdi+8]; add rax, 1; add rsp, 16'),
   ('spill32', 'mov [rsp+8], edi; mov edx, [rsp+8]; mov ebx, edi; mov [rdx+8], rax; mov rax, [rbx+8]; add rax, 1'),
   ('spill_width', 'mov [rsp+8], rdi; mov edx, [rsp+8]; mov ebx, [rsp+8]; mov [rdx+8], rax; mov rax, [rbx+8]; add rax, 1'),
   ('spill_overwritten', 'mov [rsp+8], rdi; mov [rsp+15], al; mov rdx, [rsp+8]; mov [rdx+8], rax; mov rax, [rdi+8]; add rax, 1'),
   ('spill_beside', 'mov [rsp+8], rdi; mov [rsp+16], al; mov rdx, [rsp+8]; mov [rdx+8], rax; mov rax, [rdi+8]; add rax, 1'),
   ('spill_below', 'mov [rsp+8], rdi; mov [rsp+1], rax; mov rdx, [rsp+8]; mov [rdx+8], rax; mov rax, [rdi+8]; add rax, 1'),
   ('spill_below_beside', 'mov [rsp+8], rdi; mov [rsp], rax; mov rdx, [rsp+8]; mov [rdx+8], rax; mov rax, [rdi+8]; add rax, 1'),
   ('spill_vec', 'mov [rsp+24], rdi; movups [rsp+10], xmm0; mov rdx, [rsp+24]; mov [rdx+8], rax; mov rax, [rdi+8]; add rax, 1'),
   ('spill_slots', 'mov [rsp+8], rdi; mov [rsp+16], rsi; mov rdx, [rsp+8]; mov rbx, [rsp+16]; mov [rdx+8], rax; mov rax, [rdi+8]; add rax, 1; mov [rbx+8], rcx; mov rcx, [rsi+8]'),
   ('spill_chain', 'mov [rsp+8], rdi; mov rdx, [rsp+8]; mov [rsp+16], rdx; mov rbx, [rsp+16]; mov [rbx], rax; mov rax, [rdi]; add rax, 1'),
   ('spill_later', 'mov rdx, [rsp+8]; mov [rdx+8], rax; mov rax, [rdi+8]; add rax, 1; mov [rsp+8], rdi'),
   ('spill_lea_load', 'mov [rsp+8], rdi; lea rcx, [rsp+8]; mov rdx, [rcx]; mov [rdx+8], rax; mov rax, [rdi+8]; add rax, 1'),
   ('spill_lea_store', 'lea rcx, [rsp+8]; mov [rcx], rdi; mov rdx, [rsp+8]; mov [rdx+8], rax; mov rax, [rdi+8]; add rax, 1'),
   ('spill_other_base', 'mov [rsi], rdi; mov rdx, [rcx]; mov [rdx+8], rax; mov rax, [rdi+8]; add rax, 1'),
   ('spill_other_slot', 'mov [rsi], rdi; mov rdx, [rcx+8]; mov [rdx+8], rax; mov rax, [rdi+8]; add rax, 1'),
   ('spill_frame_base', 'mov [rsp+8], rdi; mov rdx, [rbp+8]; mov [rdx+8], rax; mov rax, [rdi+8]; add rax, 1'),
   ('spill_width2', 'mov [rsp+8], edi; mov [rsp+16], rsi; mov edx, [rsp+8]; mov ecx, [rsp+16]; mov rbx, [rsp+16]; mov [rbx+rdx], rax; mov rax, [rsi+rdx]; add rax, 1'),
   # the operand-by-operand comparison finds the same store with another distance (it does not follow the change of RSP by push)
   ('spill_wrong_operands', 'mov rcx, rdi; add rcx, 8; mov [rsp], rdi; push rdx; mov [rsp], rcx; mov rax, [rsp]; pop rdx; mov rbx, [rsp]; movups [rbx], xmm0; '
                            'movups xmm1, [rax]; paddd xmm0, xmm1'),
   ('spill_wrong_operands2', 'mov rcx, rdi; add rcx, 8; mov [rsp], rdi; push rdx; mov [rsp], rcx; mov rax, [rsp]; pop rdx; mov rbx, [rsp]; mov [rbx+8], rdx; '
                             'mov edx, [rax]'),
   ('spill_push', 'mov [rsp+8], rdi; push rbx; mov rdx, [rsp+16]; mov [rdx+8], rax; mov rax, [rdi+8]; add rax, 1; pop rcx'),
   ('spill_load32', 'mov [rsp+8], rdi; mov edx, [rsp+8]; mov [rdx+8], rax; mov rax, [rdi+8]; add rax, 1'),
   ('spill_load64', 'mov [rsp+8], edi; mov rdx, [rsp+8]; mov ebx, edi; mov [rdx+8], rax; mov rax, [rbx+8]; add rax, 1'),
   ('spill_both32', 'mov [rsp+8], rdi; mov edx, [rsp+8]; mov rcx, [rsp+8]; mov [rdx+8], rax; mov rax, [rdi+8]; add rax, 1; mov rbx, [rcx+64]'),
   ('spill_both64', 'mov [rsp+8], edi; mov rdx, [rsp+8]; mov ecx, [rsp+8]; mov ebx, edi; mov [rdx+8], rax; mov rax, [rbx+8]; add rax, 1; mov r9, [rcx+64]'),
   ('load_twice', 'mov rdx, [rbx+8]; lea rcx, [rbx+8]; mov rdi, [rcx]; mov [rdx], rax; mov rax, [rdi]; add rax, 1'),
   ('load_twice_store', 'mov rdx, [rbx]; mov [rdx+8], rax; mov rdi, [rbx]; mov rax, [rdi+8]; add rax, 1'),
   ('list', 'mov rdi, [rdi+8]; add qword ptr [rdi+16], 1; mov rax, [rdi+16]'),
   ('hist', 'mov eax, [rdi]; add dword ptr [rsi+rax*4], 1; mov ebx, [rdi]; add dword ptr [rsi+rbx*4], 1; add rdi, 4'),
   ('tensorflow_s1_2385', 'mov rdx, [r13+rcx*8+0x18]; add qword ptr [rdx], 1; mov [rax+rcx*8+0x18], rdx; mov cl, 3; cmp rcx, r12'),
   ('tensorflow_s3_2306', 'mov r11, [rdi+r8*8]; add qword ptr [r11], 1; mov [rsi+r8*8], r11; mov r8b, 0xa; mov rdx, [rbp+0x10]; cmp rdx, 0xa'),
   # partial overlap: the load starts inside a wider store
   ('inside', 'movups [rsi], xmm0; lea rdi, [rsi+8]; mov eax, [rdi]'),
   ('inside_last', 'movups [rsi], xmm0; lea rdi, [rsi+15]; mov al, [rdi]; add rsi, rax'),
   ('inside_end', 'movups [rsi], xmm0; lea rdi, [rsi+16]; mov al, [rdi]; add rsi, rax'),
   ('inside_partly', 'movups [rsi], xmm0; lea rdi, [rsi+12]; mov rax, [rdi]; movq xmm0, rax'),
   ('inside_newer', 'movups [rsi], xmm0; lea rdi, [rsi+6]; mov [rdi], ax; mov eax, [rsi+7]; mov ebx, [rsi+8]; mov edx, [rsi+4]'),
   ('inside_older', 'mov [rsi+8], rax; lea rdi, [rsi+4]; movups [rdi], xmm0; mov rax, [rsi+8]; add rax, 1'),
   ('inside_equal', 'movups [rsi], xmm0; mov [rsi+8], rax; mov rax, [rsi+8]; mov rbx, [rsi]'),
   ('inside_ymm', 'vmovups [rsi], ymm0; lea rdi, [rsi+31]; mov al, [rdi]; mov bl, [rdi+1]; vpinsrb xmm0, xmm0, eax, 1'),
   ('inside_line', 'lea rdi, [rsi+rcx+56]; movups [rdi], xmm0; mov rax, [rsi+rcx+64]; movq xmm0, rax'),
   ('inside_moving', 'movups [rdi], xmm0; mov rax, [rdi-8]; movq xmm0, rax; add rdi, 16'),
   ('narrower', 'mov [rsi], eax; lea rdi, [rsi]; mov rax, [rdi]; add rax, 1'),
   ('wider', 'mov [rsi], rax; lea rdi, [rsi]; mov eax, [rdi]; add eax, 1'),
   ('bytes', 'mov [rsi], al; lea rdi, [rsi]; movzx eax, byte ptr [rdi]; add eax, 1'),
   ('words', 'mov [rsi], ax; lea rdi, [rsi]; movzx eax, word ptr [rdi]; add eax, 1'),
   # read-modify-write
   ('rmw_index', 'add [rdi+rcx*8], rax; add rcx, 1; add [rdi+rcx*8-8], rax'),
   ('rmw_index_same', 'add [rdi+rcx*8], rax; add [rdi+rcx*8], rdx'),
   ('rmw_disp', 'add [rdi+8], rax; lea rsi, [rdi]; add [rsi+8], rdx'),
   ('rmw_after_store', 'mov [rdi+rcx*8], rax; lea rsi, [rdi+rcx*8]; add [rsi], rdx; mov rax, [rdi+rcx*8]'),
   ('rmw_index_after_store', 'lea rsi, [rdi+rcx*8]; mov [rsi], rax; add [rdi+rcx*8], rdx; mov rax, [rsi]'),
   ('load_index', 'lea rsi, [rdi+rcx*8]; mov [rsi], rax; mov rax, [rdi+rcx*8]; add rax, 1'),
   ('store_index', 'lea rsi, [rdi+rcx*8]; mov [rdi+rcx*8], rax; mov rax, [rsi]; add rax, 1'),
   ('cmp_mem', 'lea rsi, [rdi+rcx*8]; mov [rsi], rax; cmp [rdi+rcx*8], rdx; adc rax, 1'),
   ('add_load', 'lea rsi, [rdi+8]; mov [rsi], rax; add rax, [rdi+8]'),
   ('gather', 'vpcmpeqd ymm2, ymm2, ymm2; vmovups [rsi], ymm0; vpgatherdd ymm0, [rsi+ymm1*4], ymm2; mov eax, [rsi+4]'),
   ('rep', 'mov [rdi], al; rep stosb; mov al, [rdi]'),
   # the number of stores between a store and its load; the same store instruction again
   ('spng_sub2', 'movd xmm0, [rdi-4]; movd xmm1, [rsi]; paddb xmm0, xmm1; movd [rdi], xmm0; add rdi, 4; add rsi, 4'),
   ('spng_sub2_unrolled', 'movd xmm1, [rsi]; paddb xmm0, xmm1; movd [rdi], xmm0; movd xmm0, [rdi]; movd xmm1, [rsi+4]; paddb xmm0, xmm1; movd [rdi+4], xmm0; add rdi, 8; '
                          'movd xmm0, [rdi-4]; add rsi, 8'),
]
for n in (0, 1, 14, 15, 16, 17):
   BLOCKS.append(('between_%d' % n, 'mov [rsi+8], rax; ' + OTHERS(n) + 'mov rax, [rsi+8]; add rax, 1'))
   BLOCKS.append(('between_lea_%d' % n, 'lea rdi, [rsi+8]; mov [rsi+8], rax; ' + OTHERS(n) + 'mov rax, [rdi]; add rax, 1'))
   BLOCKS.append(('between_iter_%d' % n, 'mov rax, [rdi]; add rax, 1; ' + OTHERS(n) + 'mov [rdi+8], rax; add rdi, 8'))
NAMES = [n for n, _ in BLOCKS]
assert len(set(NAMES)) == len(NAMES)


def random_block(seed):
   """a random block of loads, stores and the instructions whose results are followed, on few registers, so that addresses meet often"""
   r = random.Random(seed)
   ptrs = r.sample(['rdi', 'rsi', 'rbx', 'rsp', 'rbp', 'r8'], r.randint(1, 3))
   idx = r.sample(['rcx', 'rdx', 'r9'], r.randint(1, 2))
   low = {'rcx': ('ecx', 'cx', 'cl'), 'rdx': ('edx', 'dx', 'dl'), 'r9': ('r9d', 'r9w', 'r9b'), 'rdi': ('edi', 'di', 'dil'), 'rsi': ('esi', 'si', 'sil'),
          'rbx': ('ebx', 'bx', 'bl'), 'rbp': ('ebp', 'bp', 'bpl'), 'r8': ('r8d', 'r8w', 'r8b')}
   high = {'rcx': 'ch', 'rdx': 'dh', 'rbx': 'bh'}
   step = r.choice([4, 8, 16])

   def mem():
      base = r.choice(ptrs); disp = r.choice([-16, -8, -4, 0, 0, 4, 8, 8, 12, 16, 24, 32])
      if r.random() < 0.08:
         return '[rip+%d]' % r.choice([0, 0x1000, 0x1007])
      if r.random() < 0.35:
         return '[%s+%s*%d%+d]' % (base, r.choice(idx), r.choice([1, 2, 4, 8]), disp)
      if r.random() < 0.05 and base != 'rsp':
         return '[%s%+d]' % (low[base][0], disp)
      return '[%s%+d]' % (base, disp)

   def one():
      k = r.random()
      if k < 0.22:
         return r.choice(['mov %s, rax', 'mov %s, eax', 'mov %s, al', 'movups %s, xmm0', 'mov %s, r10', 'mov %s, ' + r.choice(ptrs)]) % mem()
      if k < 0.44:
         return r.choice(['mov rax, %s', 'mov eax, %s', 'movzx eax, byte ptr %s', 'movups xmm0, %s', 'add rax, %s', 'mov r10, %s', 'mov ' + r.choice(ptrs + idx) + ', %s']) % mem()
      if k < 0.50:
         return r.choice(['add %s, rax', 'add dword ptr %s, 1', 'xor %s, al']) % mem()
      if k < 0.56:
         return r.choice(['push rax', 'pop rax', 'push r10', 'pop r10', 'push ' + r.choice(ptrs), 'pop ' + r.choice(idx)])
      p, i = r.choice(ptrs), r.choice(idx)
      if k < 0.70:
         return r.choice(['add %s, %d' % (p, step), 'sub %s, %d' % (p, step), 'inc %s' % i, 'dec %s' % i, 'add %s, 1' % low[i][0], 'sub %s, %d' % (i, step),
                          'add %s, %s' % (p, i), 'sub %s, %s' % (p, i), 'add %s, %s' % (i, i)])
      if k < 0.82:
         q = r.choice(ptrs + idx)
         return r.choice(['lea %s, [%s%+d]' % (q, p, r.choice([-8, 8, 16])), 'lea %s, [%s+%s*%d]' % (q, p, i, r.choice([1, 2, 4, 8])), 'mov %s, %s' % (q, p),
                          'lea %s, [%s%+d]' % (low[i][0], i, r.choice([-1, 1, 4]))])
      if k < 0.92:
         j = r.choice(idx)
         return r.choice(['mov %s, %s' % (low[i][0], low[j][0]), 'movsxd %s, %s' % (i, low[j][0]), 'movzx %s, %s' % (low[i][0], low[j][2]),
                          'movsx %s, %s' % (i, low[j][1]), 'xor %s, %s' % (low[i][0], low[i][0]), 'mov %s, %d' % (low[i][0], r.choice([0, 1, 8, 0x7fffffff, -1]))])
      if k < 0.98:
         return r.choice(['mov %s, 3' % low[i][2], 'mov %s, 4' % low[i][2], 'mov %s, 0x304' % low[i][1], 'mov %s, 3' % high.get(i, low[i][2])])
      return r.choice(['imul %s, %s' % (i, i), 'xchg %s, rax' % i, 'neg %s' % i, 'bswap %s' % i])

   return '; '.join(one() for _ in range(r.randint(4, 14)))
