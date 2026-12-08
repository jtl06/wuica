**trace** · 9 uops

| iteration | instruction                      | port   | predecoded | IDQ | issued | ready | dispatched | executed | retired | waited for                                |
|----------:|----------------------------------|--------|-----------:|----:|-------:|------:|-----------:|---------:|--------:|-------------------------------------------|
|       248 | add rax, 0x1                     | Port 5 |            | 374 |    414 |   503 |        503 |      505 |     506 | add rax, 0x1 [it 247]                     |
|       248 | add rax, 0x1                     | Port 0 |            | 374 |    414 |   504 |        504 |      506 |     507 | add rax, 0x1 [it 248]                     |
|       248 | dec r15 + jnz 0xfffffffffffffff5 | Port 6 |            | 374 |    414 |   421 |        421 |      423 |     507 | dec r15 + jnz 0xfffffffffffffff5 [it 247] |
|       249 | add rax, 0x1                     | Port 0 |            | 376 |    414 |   505 |        505 |      507 |     508 | add rax, 0x1 [it 248]                     |
|       249 | add rax, 0x1                     | Port 5 |            | 376 |    416 |   506 |        506 |      508 |     509 | add rax, 0x1 [it 249]                     |
|       249 | dec r15 + jnz 0xfffffffffffffff5 | Port 6 |            | 376 |    416 |   423 |        423 |      425 |     509 | dec r15 + jnz 0xfffffffffffffff5 [it 248] |
|       250 | add rax, 0x1                     | Port 5 |            | 377 |    416 |   507 |        507 |      509 |     510 | add rax, 0x1 [it 249]                     |
|       250 | add rax, 0x1                     | Port 6 |            | 377 |    416 |   508 |        508 |      510 |     511 | add rax, 0x1 [it 250]                     |
|       250 | dec r15 + jnz 0xfffffffffffffff5 | Port 6 |            | 377 |    419 |   425 |        425 |      427 |     511 | dec r15 + jnz 0xfffffffffffffff5 [it 249] |
