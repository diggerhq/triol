// Packed and bi-planar CPU storage shared by the host tests and ARM64 probe.
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

struct pixels {
    size_t width, height, element, stride, size;
    uint32_t format, seed, purge;
    int32_t users;
    unsigned lock, pending;
    uint64_t reported;
    size_t chroma_offset, chroma_stride;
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

struct plane {
    size_t width, height, element, stride, offset, size;
};

// The display stream supplies a full-resolution Y plane followed by
// interleaved CbCr at half resolution, rounded up on both axes.
static int allocate_420(struct pixels *p, size_t width, size_t height,
                        size_t size, uint64_t format, const struct plane planes[2]) {
    if (format != 0x34323076 && format != 0x34323066) return 0; // 420v, 420f
    if (!width || !height || !size || size > INT64_MAX || width > size || height > size)
        return 0;
    for (unsigned i = 0; i < 2; ++i) {
        const struct plane *q = &planes[i];
        if (q->width != (width + i) / (1 + i) || q->height != (height + i) / (1 + i) ||
            q->element != 1 + i || q->stride < q->width * q->element ||
            q->offset > size || q->size > size - q->offset ||
            q->height > q->size / q->stride) return 0;
    }
    if (planes[0].offset || planes[1].offset < planes[0].size) return 0;
    if (!allocate_pixels(p, width, height, 1, planes[0].stride, size, format)) return 0;
    p->chroma_offset = planes[1].offset;
    p->chroma_stride = planes[1].stride;
    return 1;
}

static size_t plane_count(const struct pixels *p) {
    return p->chroma_stride ? 2 : 0;
}

struct geometry { size_t width, height, element; };

static struct geometry plane_geometry(const struct pixels *p, size_t i) {
    // Packed surfaces allow index zero despite reporting zero explicit planes.
    if (!i) return (struct geometry){p->width, p->height, p->element};
    if (i == 1 && p->chroma_stride)
        return (struct geometry){(p->width + 1) / 2, (p->height + 1) / 2, 2};
    return (struct geometry){0};
}

static void *plane_base(const struct pixels *p, size_t i) {
    if (!i) return p->data;
    if (i != 1 || !p->chroma_stride) return NULL;
    return (unsigned char *)p->data + p->chroma_offset;
}

static size_t plane_stride(const struct pixels *p, size_t i) {
    return !i ? p->stride : i == 1 ? p->chroma_stride : 0;
}

static int access_pixels(struct pixels *p, int begin, uint32_t flags, uint32_t *seed) {
    if (flags & ~3u) return 0;
    unsigned mode = 1 + (flags & 1u);
    if (begin) {
        if (p->lock) return 0;
        if (p->pending && (flags & 2u)) return 0;
        p->lock = mode;
        if (mode == 1) ++p->seed;
    } else {
        if (p->lock != mode) return 0;
        p->lock = 0;
        if (mode == 1) p->pending = 0;
    }
    if (seed) *seed = p->seed;
    return 1;
}

// A client may have destroyed its texture or chosen to keep CPU contents.
// A later GPU report still needs its own synchronization.
static int complete_sync(struct pixels *p, uint64_t observed, uint32_t flags, uint32_t *seed) {
    if (p->reported == observed) p->pending = 0;
    return access_pixels(p, 1, flags, seed);
}

static int purge_pixels(struct pixels *p, uint32_t next, uint32_t *old) {
    if (next > 3 || (next == 2 && (p->lock || p->users))) return 0;
    if (old) *old = p->purge;
    if (next == 2) {
        p->pending = 0;
        memset(p->data, 0, p->size);
        ++p->seed;
    }
    if (next != 3) p->purge = next;
    return 1;
}

static void gpu_write(struct pixels *p, int direct) {
    ++p->reported;
    p->pending = !direct;
    if (direct) ++p->seed;
}
