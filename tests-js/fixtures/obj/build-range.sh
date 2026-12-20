#!/usr/bin/env bash
# The files of the address-range tests (objfile.test.mjs, -range) made on Linux (the committed files: Ubuntu, gcc 15.2.0,
# GNU ld 2.46), from kernels.c and range_main.c:
#   range.elf.exe                   a static executable without a C library (-nostdlib), with its unwind tables (.eh_frame)
#   range.elf.stripped              the same, stripped: no symbols, so a range is decoded from .eh_frame's function starts
#   range.elf.range.objdump.txt     GNU objdump -d --start-address --stop-address of dot's vector loop in it
# (build.sh makes the llvm-objdump listings of ranges of the other files.)
set -euo pipefail
cd "$(dirname "$0")"
CC=${CC:-gcc-15}
$CC -O3 -march=haswell -fno-stack-protector -fcf-protection=none -static -nostdlib -Wl,--build-id=none kernels.c range_main.c -o range.elf.exe
strip -o range.elf.stripped range.elf.exe
# dot's loop: from the target of the backward jne to the instruction after it
read -r start stop < <(objdump -d range.elf.exe | awk '/<dot>:/ { f = 1 } f && /\tjne / && $NF ~ /<dot\+/ { print "0x" $(NF-1), "0x" sprintf("%x", strtonum("0x" substr($1, 1, length($1) - 1)) + 2); exit }')
objdump -d --start-address="$start" --stop-address="$stop" range.elf.exe > range.elf.range.objdump.txt
echo "dot's loop: $start:$stop"
ls -l range.elf.*
