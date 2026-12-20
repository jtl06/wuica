// The entry of range.elf.exe (build-range.sh): Linux without a C library (-nostdlib: _start, and exit with the system
// call), and the step that walk in kernels.c calls.
#include <stdint.h>

int64_t step(int64_t x) { return x * 3; }

void _start(void) {
	__asm__ volatile("syscall" : : "a"(60L), "D"(0L));
	for (;;) __asm__ volatile("");
}
