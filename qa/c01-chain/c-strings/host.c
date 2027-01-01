// SPDX-License-Identifier: Apache-2.0
#include <setjmp.h>
#include <stdint.h>

// Single-threaded QA process. A trap unwinds only the current conversion.
static int error_slot;
static jmp_buf trap;
static int *host_error(void) { return &error_slot; }
#define __error host_error
#define strlen subject_len
#define strcmp subject_cmp
#define strtol subject_signed
#define strtoul subject_unsigned
#define strerror subject_message
#include "subject.c"

int convert(char *input, int base, int uns, int initial, uint64_t *out) {
    char *end = 0;
    error_slot = initial;
    if (setjmp(trap)) return 0;
    out[0] = uns ? strtoul(input, &end, base) : (uint64_t)strtol(input, &end, base);
    out[1] = (uintptr_t)end - (uintptr_t)input;
    out[2] = error_slot;
    return 1;
}
