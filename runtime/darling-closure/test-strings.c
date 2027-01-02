// SPDX-License-Identifier: Apache-2.0
int mig_strncpy(char *, const char *, int);
int mig_strncpy_zerofill(char *, const char *, int);

static int check(void) {
    const char input[] = "abc";
    for (int pad = 0; pad < 2; ++pad) {
        for (int size = -1; size < 9; ++size) {
            char buf[10];
            for (int i = 0; i < 10; ++i) buf[i] = '#';
            int count = (pad ? mig_strncpy_zerofill : mig_strncpy)(buf + 1, input, size);
            int expected = size <= 0 ? 0 : size < 4 ? size : 4;
            if (count != expected || buf[0] != '#') return 1;
            for (int i = 0; i < 9; ++i) {
                char want = i + 1 < expected ? input[i] :
                    i < expected || (pad && i < size) ? 0 : '#';
                if (buf[1+i] != want) return 2;
            }
        }
    }
    return 0;
}

// Freestanding arm64 test runner only. No Darwin runtime or host calls.
void _start(void) {
    register long status __asm__("x0") = check();
    __asm__ volatile("mov x8, #93\nsvc #0" :: "r"(status) : "x8", "memory");
    __builtin_unreachable();
}
