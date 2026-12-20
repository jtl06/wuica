# a counter kept in memory: each iteration loads it, adds one, stores it back (store forwarding between iterations)
loop:
  mov rax, [rsp+8]
  add rax, 1
  mov [rsp+8], rax
  dec rcx
  jnz loop
