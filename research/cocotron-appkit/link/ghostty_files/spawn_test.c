// SPDX-License-Identifier: Apache-2.0
// Uses the #806 build's pinned L04 host allocator and failure injection.
#include "fchdir.h"
int main(void) {
    void *h = NULL;
    err = 41;
    assert(posix_spawn_file_actions_addfchdir_np(NULL, 0) == 22);
    assert(posix_spawn_file_actions_addfchdir_np(&h, 0) == 22);
    assert(!posix_spawn_file_actions_init(&h));
    for (int i = 0; i < 8; ++i) assert(!posix_spawn_file_actions_addclose(&h, i));
    void *old = h;
    assert(posix_spawn_file_actions_addfchdir_np(&h, -1) == 9);
    assert(posix_spawn_file_actions_addfchdir_np(&h, 10240) == 9);
    fail_alloc = 1;
    assert(posix_spawn_file_actions_addfchdir_np(&h, 97) == 12);
    assert(h == old && ((actions *)h)->count == 8 && err == 41);
    fail_alloc = 0;
    assert(!posix_spawn_file_actions_addfchdir_np(&h, 97));
    const u8 *wire = h;
    assert(g32(wire, 0) == 16 && g32(wire, 4) == 9);
    assert(g32(wire, 12 + 7 * 1040) == 7);
    const u8 *item = wire + 8 + 8 * 1040;
    assert(g32(item, 0) == 6 && g32(item, 4) == 97 && g32(item, 8) == 0);
    assert(!posix_spawn_file_actions_destroy(&h) && !live && err == 41);
}
