#include <assert.h>
#include "surface.h"

int main(void) {
    struct pixels p = {0};
    assert(!allocate_pixels(&p, 0, 1, 4, 0, 0, 0));
    assert(!allocate_pixels(&p, 1, 0, 4, 0, 0, 0));
    assert(!allocate_pixels(&p, 1, 1, 0, 0, 0, 0));
    assert(!allocate_pixels(&p, SIZE_MAX, 1, 4, 0, 0, 0));
    assert(!allocate_pixels(&p, 2, SIZE_MAX, 4, 0, 0, 0));
    assert(!allocate_pixels(&p, 2, 2, 4, 7, 0, 0));
    assert(!allocate_pixels(&p, 2, 2, 4, 256, 511, 0));
    assert(!allocate_pixels(&p, 2, 2, 4, 256, 0, UINT64_MAX));
    assert(!p.data);
    assert(allocate_pixels(&p, 2, 2, 4, 256, 0, 0x42475241));
    assert(p.stride == 256 && p.size == 512 && p.format == 0x42475241);
    unsigned char *data = p.data;
    uint32_t seed = 99, old = 99;
    assert(!access_pixels(&p, 0, 0, &seed) && seed == 99);
    assert(!access_pixels(&p, 1, 4, &seed));
    assert(access_pixels(&p, 1, 0, &seed) && !seed);
    assert(!access_pixels(&p, 1, 3, NULL));
    assert(!purge_pixels(&p, 2, &old) && old == 99);
    assert(data[256] == 0);
    data[256] = 23;
    assert(!access_pixels(&p, 0, 1, &seed));
    assert(access_pixels(&p, 0, 0, &seed) && seed == 1);
    assert(access_pixels(&p, 1, 3, &seed) && data[256] == 23);
    assert(access_pixels(&p, 0, 1, &seed) && seed == 1);
    p.users = 1;
    assert(!purge_pixels(&p, 2, NULL));
    p.users = 0;
    assert(!purge_pixels(&p, 4, &old));
    assert(purge_pixels(&p, 1, &old) && !old);
    assert(purge_pixels(&p, 3, &old) && old == 1 && p.purge == 1);
    assert(purge_pixels(&p, 2, &old) && old == 1 && p.seed == 2 && !data[256]);
    assert(purge_pixels(&p, 0, &old) && old == 2 && !p.purge);
    free(p.data);
    assert(allocate_pixels(&p, 7, 9, 4, 0, 0, 0));
    assert(p.size == 252 && p.stride == 28);
    free(p.data);
}
