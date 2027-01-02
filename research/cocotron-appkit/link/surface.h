// Single-plane CPU storage shared by the host tests and ARM64 probe.
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

struct pixels {
    size_t width, height, element, stride, size;
    uint32_t format, seed, purge;
    int32_t users;
    unsigned lock;
    void *data;
};

static int allocate_pixels(struct pixels *p, size_t width, size_t height,
                           size_t element, size_t stride, size_t size, uint64_t format) {
    if (!width || !height || !element || format > UINT32_MAX ||
        width > INT64_MAX / element) return 0;
    if (!stride) stride = width * element;
    if (stride < width * element || height > INT64_MAX / stride) return 0;
    if (!size) size = height * stride;
    if (size < height * stride || size > INT64_MAX) return 0;
    void *data = calloc(1, size);
    if (!data) return 0;
    *p = (struct pixels){.width = width, .height = height, .element = element,
                         .stride = stride, .size = size, .format = format, .data = data};
    return 1;
}

static int access_pixels(struct pixels *p, int begin, uint32_t flags, uint32_t *seed) {
    if (flags & ~3u) return 0;
    unsigned mode = 1 + (flags & 1u);
    if (begin) {
        if (p->lock) return 0;
        p->lock = mode;
    } else {
        if (p->lock != mode) return 0;
        p->lock = 0;
        if (mode == 1) ++p->seed;
    }
    if (seed) *seed = p->seed;
    return 1;
}

static int purge_pixels(struct pixels *p, uint32_t next, uint32_t *old) {
    if (next > 3 || (next == 2 && (p->lock || p->users))) return 0;
    if (old) *old = p->purge;
    if (next == 2) {
        memset(p->data, 0, p->size);
        ++p->seed;
    }
    if (next != 3) p->purge = next;
    return 1;
}
