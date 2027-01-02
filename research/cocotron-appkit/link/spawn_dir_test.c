/* Use the allocation and error controls from the pinned L04 host test. */
#include "spawn_dir.h"

int main(void) {
    void *h = NULL;
    char path[1025];
    memset(path, 'd', 1024);
    path[1024] = 0;
    err = 41;
    assert(posix_spawn_file_actions_addchdir_np(NULL, path) == 22);
    assert(posix_spawn_file_actions_addchdir_np(&h, path) == 22);
    assert(!posix_spawn_file_actions_init(&h));
    for (int i = 0; i < 8; ++i)
        assert(!posix_spawn_file_actions_addclose(&h, i));
    void *old = h;
    assert(posix_spawn_file_actions_addchdir_np(&h, NULL) == 22);
    assert(posix_spawn_file_actions_addchdir_np(&h, path) == 63);
    path[1023] = 0;
    fail_alloc = 1;
    assert(posix_spawn_file_actions_addchdir_np(&h, path) == 12);
    assert(h == old && ((actions *)h)->count == 8 && err == 41);
    fail_alloc = 0;
    assert(!posix_spawn_file_actions_addchdir_np(&h, path));
    const u8 *wire = h;
    assert(g32(wire, 0) == 16 && g32(wire, 4) == 9);
    assert(g32(wire, 12 + 7 * 1040) == 7);
    const u8 *item = wire + 8 + 8 * 1040;
    assert(g32(item, 0) == 5 && !memcmp(item + 8, path, 1024));
    path[0] = 0;
    assert(item[8] == 'd');
    assert(!posix_spawn_file_actions_destroy(&h) && !live && err == 41);
}
