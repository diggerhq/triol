/* Tirol libsystem_blocks runtime. Original, Apache-2.0.
 *
 * Written from the Block ABI (clang's Block Implementation Specification): block and
 * __block layouts, flag values and the copy/dispose helper protocol. Not derived from
 * Apple's libclosure or LLVM compiler-rt's BlocksRuntime.
 *
 * Reference counts live in flags bits 1..15 (BLOCK_REFCOUNT_MASK) in units of two; bit 0
 * marks a block whose last reference is gone. A count that reaches the mask latches: it
 * is never incremented or decremented again (the object becomes immortal rather than
 * freed early). All updates are compare-and-swap loops, so concurrent copy/release of one
 * heap block or __block variable is safe; the stack originals are owned by one thread.
 * Imports: malloc and free (libsystem_malloc). */
#include "Block_private.h"

void *malloc(size_t);
void free(void *);

void *_NSConcreteStackBlock[32];
void *_NSConcreteMallocBlock[32];
void *_NSConcreteAutoBlock[32];
void *_NSConcreteFinalizingBlock[32];
void *_NSConcreteGlobalBlock[32];
void *_NSConcreteWeakBlockVariable[32];

/* ---------------------------------------------------------------- ARC interaction hooks */

static void rr_none(const void *p) { (void)p; }
static void (*retain_object)(const void *) = rr_none;
static void (*release_object)(const void *) = rr_none;
static void (*destruct_instance)(const void *) = rr_none;

void _Block_use_RR2(const Block_callbacks_RR *cb) {
    /* Fields beyond cb->size are absent: keep the defaults for them. */
    if (!cb)
        return;
    if (cb->size > __builtin_offsetof(Block_callbacks_RR, retain) && cb->retain)
        retain_object = cb->retain;
    if (cb->size > __builtin_offsetof(Block_callbacks_RR, release) && cb->release)
        release_object = cb->release;
    if (cb->size > __builtin_offsetof(Block_callbacks_RR, destructInstance) && cb->destructInstance)
        destruct_instance = cb->destructInstance;
}

/* ---------------------------------------------------------------- helpers */

static void copy_bytes(void *dst, const void *src, size_t n) {
    unsigned char *d = dst;
    const unsigned char *s = src;
    while (n--)
        *d++ = *s++;
}

static struct tirol_block_desc_helpers *helpers(struct tirol_block *b) {
    if (!(b->flags & BLOCK_HAS_COPY_DISPOSE))
        return 0;
    return (struct tirol_block_desc_helpers *)(b->descriptor + 1);
}

static struct tirol_block_desc_sig *sig(struct tirol_block *b) {
    if (!(b->flags & BLOCK_HAS_SIGNATURE))
        return 0;
    char *p = (char *)(b->descriptor + 1);
    if (b->flags & BLOCK_HAS_COPY_DISPOSE)
        p += sizeof(struct tirol_block_desc_helpers);
    return (struct tirol_block_desc_sig *)p;
}

/* Add one reference unless latched. */
static void ref_up(volatile int32_t *flags) {
    int32_t old = __atomic_load_n(flags, __ATOMIC_RELAXED);
    for (;;) {
        if ((old & BLOCK_REFCOUNT_MASK) == BLOCK_REFCOUNT_MASK)
            return;
#ifdef L09_MUTANT_NO_REFCOUNT
        return;
#endif
        if (__atomic_compare_exchange_n(flags, &old, old + BLOCK_REFCOUNT_ONE, 1, __ATOMIC_RELAXED,
                                        __ATOMIC_RELAXED))
            return;
    }
}

/* Drop one reference; returns 1 when that was the last (DEALLOCATING is then set).
 * Latched or already-zero counts are left alone and return 0. */
static int ref_down(volatile int32_t *flags) {
    int32_t old = __atomic_load_n(flags, __ATOMIC_RELAXED);
    for (;;) {
        int32_t n = old & BLOCK_REFCOUNT_MASK;
        if (n == BLOCK_REFCOUNT_MASK || n == 0)
            return 0;
        int32_t want = old - BLOCK_REFCOUNT_ONE;
        if (n == BLOCK_REFCOUNT_ONE)
            want |= BLOCK_DEALLOCATING;
        if (__atomic_compare_exchange_n(flags, &old, want, 1, __ATOMIC_RELEASE, __ATOMIC_RELAXED)) {
            if (n == BLOCK_REFCOUNT_ONE) {
                __atomic_thread_fence(__ATOMIC_ACQUIRE);
                return 1;
            }
            return 0;
        }
    }
}

/* ---------------------------------------------------------------- blocks */

void *_Block_copy(const void *arg) {
    struct tirol_block *b = (struct tirol_block *)arg;
    if (!b)
        return 0;
    if (b->flags & BLOCK_NEEDS_FREE) { /* already on the heap: share it */
        ref_up(&b->flags);
        return b;
    }
    if (b->flags & BLOCK_IS_GLOBAL) /* static storage: copies are the block itself */
        return b;
    /* A stack block: move it to the heap with one reference. */
    unsigned long size = b->descriptor->size;
    struct tirol_block *h = malloc(size);
    if (!h)
        return 0;
    copy_bytes(h, b, size);
    h->flags &= ~(BLOCK_REFCOUNT_MASK | BLOCK_DEALLOCATING);
    h->flags |= BLOCK_NEEDS_FREE | BLOCK_REFCOUNT_ONE;
    h->isa = _NSConcreteMallocBlock;
    struct tirol_block_desc_helpers *hp = helpers(b);
#ifndef L09_MUTANT_NO_COPY_HELPER
    if (hp)
        hp->copy(h, b);
#else
    (void)hp;
#endif
    return h;
}

void _Block_release(const void *arg) {
    struct tirol_block *b = (struct tirol_block *)arg;
    if (!b || !(b->flags & BLOCK_NEEDS_FREE))
        return; /* stack and global blocks are not reference counted */
    if (!ref_down(&b->flags))
        return;
    struct tirol_block_desc_helpers *hp = helpers(b);
    if (hp)
        hp->dispose(b);
    destruct_instance(b);
    free(b);
}

int _Block_tryRetain(const void *arg) {
    struct tirol_block *b = (struct tirol_block *)arg;
    int32_t old = __atomic_load_n(&b->flags, __ATOMIC_RELAXED);
    for (;;) {
        if (old & BLOCK_DEALLOCATING)
            return 0;
        if (!(old & BLOCK_NEEDS_FREE) || (old & BLOCK_REFCOUNT_MASK) == BLOCK_REFCOUNT_MASK)
            return 1;
        if (__atomic_compare_exchange_n(&b->flags, &old, old + BLOCK_REFCOUNT_ONE, 1,
                                        __ATOMIC_RELAXED, __ATOMIC_RELAXED))
            return 1;
    }
}

int _Block_isDeallocating(const void *arg) {
    return (((const struct tirol_block *)arg)->flags & BLOCK_DEALLOCATING) != 0;
}

size_t Block_size(void *arg) { return ((struct tirol_block *)arg)->descriptor->size; }

int _Block_has_signature(void *arg) { return sig((struct tirol_block *)arg) != 0; }

const char *_Block_signature(void *arg) {
    struct tirol_block_desc_sig *s = sig((struct tirol_block *)arg);
    return s ? s->signature : 0;
}

int _Block_use_stret(void *arg) {
    int32_t f = ((struct tirol_block *)arg)->flags;
    return (f & (BLOCK_HAS_SIGNATURE | BLOCK_USE_STRET)) == (BLOCK_HAS_SIGNATURE | BLOCK_USE_STRET);
}

/* GC-era layout string: only when the compiler did not emit an extended layout. */
const char *_Block_layout(void *arg) {
    struct tirol_block *b = arg;
    struct tirol_block_desc_sig *s = sig(b);
    if (!s || ((uint32_t)b->flags & BLOCK_HAS_EXTENDED_LAYOUT))
        return 0;
    return s->layout;
}

/* Extended (ARC) layout: NULL when absent; "" when present but with no entries. */
const char *_Block_extended_layout(void *arg) {
    struct tirol_block *b = arg;
    struct tirol_block_desc_sig *s = sig(b);
    if (!s || !((uint32_t)b->flags & BLOCK_HAS_EXTENDED_LAYOUT))
        return 0;
    return s->layout ? s->layout : "";
}

/* ---------------------------------------------------------------- __block variables */

/* Move a __block variable to the heap on first capture by a heap block; later captures
 * share it. Returns the heap (or only) copy. */
static struct tirol_byref *byref_copy(struct tirol_byref *src) {
    struct tirol_byref *fwd = src->forwarding;
    if ((fwd->flags & BLOCK_REFCOUNT_MASK) == 0) {
        /* Still on the stack. The heap copy starts with two references: the heap block
         * being built, and the stack frame (released by its _Block_object_dispose at
         * scope exit). */
        struct tirol_byref *h = malloc(src->size);
        if (!h)
            return 0;
        h->isa = 0;
        h->flags = src->flags | BLOCK_BYREF_NEEDS_FREE | 2 * BLOCK_REFCOUNT_ONE;
        h->forwarding = h;
#ifndef L09_MUTANT_NO_FORWARDING
        src->forwarding = h; /* the stack variable now reads and writes the heap copy */
#endif
        h->size = src->size;
        unsigned long hdr = sizeof(struct tirol_byref);
        if (src->flags & BLOCK_BYREF_HAS_COPY_DISPOSE) {
            copy_bytes(h + 1, src + 1, sizeof(struct tirol_byref_helpers));
            hdr += sizeof(struct tirol_byref_helpers);
            if ((src->flags & BLOCK_BYREF_LAYOUT_MASK) == BLOCK_BYREF_LAYOUT_EXTENDED) {
                copy_bytes((char *)h + hdr, (char *)src + hdr, sizeof(void *));
                hdr += sizeof(void *);
            }
            /* The variable's own copy helper initialises it in place (C++ copy
             * constructors, retained objects, nested blocks). */
            ((struct tirol_byref_helpers *)(src + 1))->keep(h, src);
        } else {
            /* Plain data, including an extended layout word when present. */
            copy_bytes(h + 1, src + 1, src->size - hdr);
        }
        return h;
    }
    if (fwd->flags & BLOCK_BYREF_NEEDS_FREE)
        ref_up(&fwd->flags);
    return fwd;
}

static void byref_release(struct tirol_byref *arg) {
    struct tirol_byref *b = arg->forwarding;
    if (!(b->flags & BLOCK_BYREF_NEEDS_FREE))
        return; /* never moved: the stack frame owns it */
#ifdef L09_MUTANT_BYREF_LEAK
    return;
#endif
    if (!ref_down(&b->flags))
        return;
    if (b->flags & BLOCK_BYREF_HAS_COPY_DISPOSE)
        ((struct tirol_byref_helpers *)(b + 1))->destroy(b);
    free(b);
}

/* ---------------------------------------------------------------- helper entry points */

void _Block_object_assign(void *dest, const void *object, const int flags) {
    const void **d = (const void **)dest;
    switch (flags & BLOCK_FIELD_ALL) {
    case BLOCK_FIELD_IS_OBJECT:
#ifndef L09_MUTANT_NO_RETAIN
        retain_object(object);
#endif
        *d = object;
        return;
    case BLOCK_FIELD_IS_BLOCK:
        *d = _Block_copy(object);
        return;
    case BLOCK_FIELD_IS_BYREF:
    case BLOCK_FIELD_IS_BYREF | BLOCK_FIELD_IS_WEAK:
        *d = byref_copy((struct tirol_byref *)object);
        return;
    case BLOCK_BYREF_CALLER | BLOCK_FIELD_IS_OBJECT:
    case BLOCK_BYREF_CALLER | BLOCK_FIELD_IS_BLOCK:
    case BLOCK_BYREF_CALLER | BLOCK_FIELD_IS_OBJECT | BLOCK_FIELD_IS_WEAK:
    case BLOCK_BYREF_CALLER | BLOCK_FIELD_IS_BLOCK | BLOCK_FIELD_IS_WEAK:
        /* A __block variable's own copy helper moving its value (non-ARC): plain store. */
        *d = object;
        return;
    default:
        return;
    }
}

void _Block_object_dispose(const void *object, const int flags) {
    switch (flags & BLOCK_FIELD_ALL) {
    case BLOCK_FIELD_IS_BYREF:
    case BLOCK_FIELD_IS_BYREF | BLOCK_FIELD_IS_WEAK:
        byref_release((struct tirol_byref *)object);
        return;
    case BLOCK_FIELD_IS_BLOCK:
        _Block_release(object);
        return;
    case BLOCK_FIELD_IS_OBJECT:
        release_object(object);
        return;
    default:
        return; /* BLOCK_BYREF_CALLER variants: the caller owns the value */
    }
}
