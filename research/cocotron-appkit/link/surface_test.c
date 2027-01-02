#include <assert.h>
#include "surface.h"

typedef struct pixels *IOSurfaceRef;
typedef void (*callback)(IOSurfaceRef);
typedef struct { unsigned version; callback writeback, forget, finish; } _IOSurfaceGPUCallbacks;
#include "surface_sync.h"

static unsigned calls;
static void legacy(IOSurfaceRef p) { calls = calls * 10 + 1; }
static void copy_back(IOSurfaceRef p) {
    calls = calls * 10 + 2;
    if (!p->pending) return;
    assert(access_pixels(p, 1, 0, NULL));
    *(unsigned char *)p->data = 45;
    assert(access_pixels(p, 0, 0, NULL));
}
static void finish(IOSurfaceRef p) { calls = calls * 10 + 3; }
static void forget(IOSurfaceRef p) { calls = calls * 10 + 4; }

static void check_sync(void) {
    struct listeners list = {0};
    struct pixels p = {0};
    assert(allocate_pixels(&p, 1, 1, 4, 0, 0, 0));
    _IOSurfaceGPUCallbacks old = {1, legacy, NULL, NULL};
    _IOSurfaceGPUCallbacks api = {2, copy_back, forget, finish};
    subscribe(&list, NULL);
    subscribe(&list, &(_IOSurfaceGPUCallbacks){.version=3});
    assert(!list.count);
    subscribe(&list, &old);
    subscribe(&list, &api);
    subscribe(&list, &api);
    api.writeback = NULL;
    assert(list.count == 2);
    synchronize_copies(&list, &p, 1);
    assert(calls == 13);
    gpu_write(&p, 0);
    assert(p.pending && !p.seed && !access_pixels(&p, 1, 3, NULL));
    synchronize_copies(&list, &p, 0);
    assert(calls == 1312 && !p.pending && p.seed == 1 && *(unsigned char *)p.data == 45);
    assert(access_pixels(&p, 1, 0, NULL));
    gpu_write(&p, 0);
    assert(access_pixels(&p, 0, 0, NULL) && !p.pending && p.seed == 2);
    gpu_write(&p, 1);
    assert(!p.pending && p.seed == 3);
    forget_copies(&list, &p);
    assert(calls == 13124);

    // Only the legacy observer remains. It declines to copy anything.
    struct listeners observers = {0};
    subscribe(&observers, &old);
    gpu_write(&p, 0);
    uint64_t observed = p.reported;
    synchronize_copies(&observers, &p, 0);
    assert(calls == 131241 && p.pending);
    assert(complete_sync(&p, observed, 1, NULL) && !p.pending);
    assert(access_pixels(&p, 0, 1, NULL));
    assert(access_pixels(&p, 1, 3, NULL) && p.seed == 3);
    assert(access_pixels(&p, 0, 1, NULL));

    // A report during synchronization survives an ordinary read lock.
    observed = p.reported;
    gpu_write(&p, 0);
    assert(complete_sync(&p, observed, 1, NULL) && p.pending);
    assert(access_pixels(&p, 0, 1, NULL) && p.pending);
    assert(!access_pixels(&p, 1, 3, NULL));
    assert(complete_sync(&p, p.reported, 1, NULL) && !p.pending);
    assert(access_pixels(&p, 0, 1, NULL));
    free(p.data);
}

static void check_geometry(const struct pixels *p, size_t i, size_t w, size_t h, size_t e) {
    struct geometry g = plane_geometry(p, i);
    assert(g.width == w && g.height == h && g.element == e);
}

int main(void) {
    check_sync();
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
    assert(access_pixels(&p, 1, 0, &seed) && seed == 1);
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
    assert(!plane_base(&p, 1) && !plane_stride(&p, 1));
    assert(plane_count(&p) == 0);
    check_geometry(&p, 0, 7, 9, 4);
    check_geometry(&p, 1, 0, 0, 0);
    assert(p.size == 252 && p.stride == 28);
    free(p.data);

    struct plane planes[2] = {{5, 3, 1, 64, 0, 192}, {3, 2, 2, 64, 192, 128}};
    for (unsigned full = 0; full < 2; ++full) {
        assert(allocate_420(&p, 5, 3, 4096, full ? 0x34323066 : 0x34323076, planes));
        assert(plane_base(&p, 0) == p.data && plane_stride(&p, 0) == 64);
        assert(plane_count(&p) == 2);
        check_geometry(&p, 0, 5, 3, 1);
        check_geometry(&p, 1, 3, 2, 2);
        check_geometry(&p, 2, 0, 0, 0);
        check_geometry(&p, SIZE_MAX, 0, 0, 0);
        unsigned char *uv = plane_base(&p, 1);
        assert(uv == (unsigned char *)p.data + 192 && plane_stride(&p, 1) == 64);
        assert(!plane_base(&p, 2) && !plane_stride(&p, SIZE_MAX));
        uv[127] = 45;
        assert(purge_pixels(&p, 2, NULL) && !uv[127]);
        free(p.data);
    }
    const struct plane even[] = {{6, 4, 1, 6, 0, 24}, {3, 2, 2, 6, 24, 12}};
    assert(allocate_420(&p, 6, 4, 36, 0x34323076, even));
    check_geometry(&p, 1, 3, 2, 2);
    free(p.data);
    assert(!allocate_420(&p, 5, 3, 319, 0x34323076, planes));
    assert(!allocate_420(&p, 5, 3, 320, 0, planes));
    assert(!allocate_420(&p, SIZE_MAX, 3, 320, 0x34323076, planes));
    const struct plane bad[] = {
        {2, 2, 2, 64, 192, 128}, {3, 1, 2, 64, 192, 128},
        {3, 2, 1, 64, 192, 128}, {3, 2, 2, 5, 192, 128},
        {3, 2, 2, 64, 191, 128}, {3, 2, 2, 64, 192, 127},
        {3, 2, 2, 64, SIZE_MAX, 128}, {3, 2, 2, 64, 192, SIZE_MAX},
        {3, 2, 2, SIZE_MAX, 192, 128}
    };
    for (size_t i = 0; i < sizeof(bad) / sizeof(*bad); ++i) {
        planes[1] = bad[i];
        assert(!allocate_420(&p, 5, 3, 4096, 0x34323076, planes));
    }
}
