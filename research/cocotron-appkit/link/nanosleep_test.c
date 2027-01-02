// SPDX-License-Identifier: Apache-2.0
#include <assert.h>
#include "nanosleep.c"

int main(void) {
    const struct ratio slow = {16, 1};
    uint64_t d;
    assert(!sleep_deadline(77, 0, 10000000, (struct ratio){1, 1}, &d) && d == 10000077);
    assert(!sleep_deadline(77, 0, 10000000, slow, &d) && d == 625077);
    assert(!sleep_deadline(77, 0, 1, slow, &d) && d == 78);
    assert(!sleep_deadline(0, 1, 1, (struct ratio){125, 3}, &d) && d == 24000001);
    assert(!sleep_deadline(0, 0, 999999999, slow, &d) && d == 62500000);
    assert(sleep_deadline(0, -1, 0, slow, &d) == 22);
    assert(sleep_deadline(0, 0, -1, slow, &d) == 22);
    assert(sleep_deadline(0, 0, 1000000000, slow, &d) == 22);
    assert(sleep_deadline(UINT64_MAX, 0, 1, slow, &d) == 22);
    assert(sleep_deadline(0, INT64_MAX, 0, slow, &d) == 22);
    assert(sleep_deadline(0, 1, 0, (struct ratio){0, 1}, &d) == 22);
    assert(sleep_deadline(0, 1, 0, (struct ratio){1, 0}, &d) == 22);
    assert(!sleep_error(0) && sleep_error(14) == 4);
    assert(sleep_error(4) == 22 && sleep_error(5) == 5);
}
