/* R02 stand-in for libsystem_blocks (L09, not on main). Apache-2.0, original code,
 * written from the clang Blocks ABI document (clang/docs/Block-ABI-Apple.rst): block
 * and __block byref layouts, flag bits and the helper entry points. */
#include "stubs.h"

extern void *malloc(unsigned long);
extern void free(void *);
extern void *memcpy(void *, const void *, unsigned long);

void *_NSConcreteStackBlock[32];
void *_NSConcreteGlobalBlock[32];
void *_NSConcreteMallocBlock[32];

enum {
  BLOCK_REFCOUNT_MASK = 0xfffe,
  BLOCK_NEEDS_FREE = 1 << 24,
  BLOCK_HAS_COPY_DISPOSE = 1 << 25,
  BLOCK_IS_GLOBAL = 1 << 28,
};
enum {
  FIELD_IS_OBJECT = 3,
  FIELD_IS_BLOCK = 7,
  FIELD_IS_BYREF = 8,
  FIELD_IS_WEAK = 16,
  BYREF_CALLER = 128,
};

struct desc {
  unsigned long reserved, size;
  void (*copy)(void *dst, const void *src);
  void (*dispose)(const void *);
};
struct block {
  void *isa;
  volatile int flags;
  int reserved;
  void (*invoke)(void *, ...);
  struct desc *d;
};
struct byref {
  void *isa;
  struct byref *forwarding;
  volatile int flags;
  int size;
  void (*keep)(struct byref *dst, struct byref *src);
  void (*destroy)(struct byref *);
};

static int inc(volatile int *f) {
  int o = __atomic_load_n(f, __ATOMIC_SEQ_CST);
  for (;;) {
    if ((o & BLOCK_REFCOUNT_MASK) == BLOCK_REFCOUNT_MASK) return o;
    if (__atomic_compare_exchange_n(f, &o, o + 2, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST)) return o + 2;
  }
}
/* Returns 1 when the count reached zero. */
static int dec(volatile int *f) {
  int o = __atomic_load_n(f, __ATOMIC_SEQ_CST);
  for (;;) {
    if ((o & BLOCK_REFCOUNT_MASK) == BLOCK_REFCOUNT_MASK) return 0;
    if ((o & BLOCK_REFCOUNT_MASK) == 0) stub_unsupported(6); /* over-release */
    if (__atomic_compare_exchange_n(f, &o, o - 2, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST))
      return ((o - 2) & BLOCK_REFCOUNT_MASK) == 0;
  }
}

void *_Block_copy(const void *arg) {
  struct block *b = (struct block *)arg;
  if (!b) return 0;
  if (b->flags & BLOCK_NEEDS_FREE) {
    inc(&b->flags);
    return b;
  }
  if (b->flags & BLOCK_IS_GLOBAL) return b;
  struct block *n = malloc(b->d->size);
  if (!n) return 0;
  memcpy(n, b, b->d->size);
  n->flags = (n->flags & ~(BLOCK_REFCOUNT_MASK | BLOCK_NEEDS_FREE)) | BLOCK_NEEDS_FREE | 2;
  n->isa = _NSConcreteMallocBlock;
  if (b->flags & BLOCK_HAS_COPY_DISPOSE) b->d->copy(n, b);
  return n;
}

void _Block_release(const void *arg) {
  struct block *b = (struct block *)arg;
  if (!b || !(b->flags & BLOCK_NEEDS_FREE)) return;
  if (dec(&b->flags)) {
    if (b->flags & BLOCK_HAS_COPY_DISPOSE) b->d->dispose(b);
    free(b);
  }
}

static struct byref *byref_copy(struct byref *src) {
  src = src->forwarding;
  if ((src->flags & BLOCK_REFCOUNT_MASK) == 0) {
    /* Still on the stack: move it to the heap, and forward both copies there. */
    struct byref *n = malloc((unsigned long)src->size);
    if (!n) stub_unsupported(7);
    memcpy(n, src, (unsigned long)src->size);
    n->isa = 0;
    n->flags = (src->flags & ~BLOCK_REFCOUNT_MASK) | BLOCK_NEEDS_FREE | 4; /* stack + heap */
    n->forwarding = n;
    src->forwarding = n;
    if (src->flags & BLOCK_HAS_COPY_DISPOSE) src->keep(n, src);
    return n;
  }
  if (src->flags & BLOCK_NEEDS_FREE) inc(&src->flags);
  return src;
}

static void byref_release(struct byref *b) {
  b = b->forwarding;
  if (!(b->flags & BLOCK_NEEDS_FREE)) return;
  if (dec(&b->flags)) {
    if (b->flags & BLOCK_HAS_COPY_DISPOSE) b->destroy(b);
    free(b);
  }
}

void _Block_object_assign(void *dst, const void *obj, const int flags) {
  switch (flags & (FIELD_IS_OBJECT | FIELD_IS_BLOCK | FIELD_IS_BYREF | FIELD_IS_WEAK | BYREF_CALLER)) {
  case FIELD_IS_BLOCK: *(void **)dst = _Block_copy(obj); break;
  case FIELD_IS_BYREF:
  case FIELD_IS_BYREF | FIELD_IS_WEAK: *(void **)dst = byref_copy((struct byref *)obj); break;
  case FIELD_IS_OBJECT: /* no Objective-C objects here: plain pointer copy */
  case BYREF_CALLER | FIELD_IS_OBJECT:
  case BYREF_CALLER | FIELD_IS_BLOCK:
  case BYREF_CALLER | FIELD_IS_OBJECT | FIELD_IS_WEAK:
  case BYREF_CALLER | FIELD_IS_BLOCK | FIELD_IS_WEAK:
    if ((flags & FIELD_IS_BLOCK) == FIELD_IS_BLOCK && !(flags & FIELD_IS_WEAK))
      *(void **)dst = _Block_copy(obj);
    else
      *(const void **)dst = obj;
    break;
  default: stub_unsupported(8);
  }
}

void _Block_object_dispose(const void *obj, const int flags) {
  switch (flags & (FIELD_IS_OBJECT | FIELD_IS_BLOCK | FIELD_IS_BYREF | FIELD_IS_WEAK | BYREF_CALLER)) {
  case FIELD_IS_BYREF:
  case FIELD_IS_BYREF | FIELD_IS_WEAK: byref_release((struct byref *)obj); break;
  case FIELD_IS_BLOCK: _Block_release(obj); break;
  case FIELD_IS_OBJECT:
  case BYREF_CALLER | FIELD_IS_OBJECT:
  case BYREF_CALLER | FIELD_IS_OBJECT | FIELD_IS_WEAK:
  case BYREF_CALLER | FIELD_IS_BLOCK | FIELD_IS_WEAK: break;
  case BYREF_CALLER | FIELD_IS_BLOCK: _Block_release(obj); break;
  default: stub_unsupported(8);
  }
}
