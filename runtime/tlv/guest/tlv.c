/* L01 guest TLV runtime: registration, per-thread blocks, teardown. Original code,
 * Apache-2.0. Freestanding: no libc, no heap; a fixed arena guarded by a spinlock.
 * Build with -ffreestanding -fno-builtin -mgeneral-regs-only -ffixed-x18
 * -mno-outline-atomics (the thunk relies on the first three; see tlv_thunk.S). */
#include "tlv.h"

typedef unsigned long u64;
typedef unsigned char u8;

/* ---- lock ---------------------------------------------------------------------- */
static volatile unsigned lock_word;
static void lock(void) {
  while (__atomic_exchange_n(&lock_word, 1u, __ATOMIC_ACQUIRE)) {
    while (__atomic_load_n(&lock_word, __ATOMIC_RELAXED)) {
    }
  }
}
static void unlock(void) { __atomic_store_n(&lock_word, 0u, __ATOMIC_RELEASE); }

__attribute__((noreturn)) static void trap(int code) {
  switch (code) {
  case TLV_BRK_NOMEM: __asm__ volatile("brk %0" ::"i"(TLV_BRK_NOMEM)); break;
  case TLV_BRK_BADKEY: __asm__ volatile("brk %0" ::"i"(TLV_BRK_BADKEY)); break;
  default: __asm__ volatile("brk %0" ::"i"(TLV_BRK_ATEXIT)); break;
  }
  for (;;) {
  }
}

/* ---- arena: first-fit free list, address-ordered, coalescing --------------------- */
struct chunk {
  u64 size; /* bytes including this 16-byte header */
  struct chunk *next;
};
static u8 arena[TLV_ARENA_SIZE] __attribute__((aligned(4096)));
static struct chunk *free_list;
static int arena_ready;
static u64 in_use;

static u64 round16(u64 n) { return (n + 15) & ~15ul; }

static void *arena_alloc(u64 n) {
  if (!arena_ready) {
    free_list = (struct chunk *)arena;
    free_list->size = TLV_ARENA_SIZE;
    free_list->next = 0;
    arena_ready = 1;
  }
  if (n > TLV_ARENA_SIZE) return 0;
  n = round16(n) + 16;
  struct chunk **pp = &free_list;
  for (struct chunk *c = *pp; c; pp = &c->next, c = *pp) {
    if (c->size < n) continue;
    if (c->size - n >= 32) {
      struct chunk *rest = (struct chunk *)((u8 *)c + n);
      rest->size = c->size - n;
      rest->next = c->next;
      *pp = rest;
      c->size = n;
    } else {
      *pp = c->next;
    }
    in_use += c->size;
    return (u8 *)c + 16;
  }
  return 0;
}

static void arena_free(void *p) {
  struct chunk *c = (struct chunk *)((u8 *)p - 16);
  in_use -= c->size;
  struct chunk *prev = 0, *cur = free_list;
  while (cur && cur < c) {
    prev = cur;
    cur = cur->next;
  }
  c->next = cur;
  if (cur && (u8 *)c + c->size == (u8 *)cur) {
    c->size += cur->size;
    c->next = cur->next;
  }
  if (prev) {
    prev->next = c;
    if ((u8 *)prev + prev->size == (u8 *)c) {
      prev->size += c->size;
      prev->next = c->next;
    }
  } else {
    free_list = c;
  }
}

/* Aligned block: over-allocate and keep the raw pointer just below the block. */
static void *block_alloc(u64 size, u64 align_log2) {
  u64 align = 1ul << align_log2;
  if (align < 16) align = 16;
  lock();
  u8 *raw = arena_alloc(size + align + 8);
  unlock();
  if (!raw) return 0;
  u64 b = ((u64)raw + 8 + align - 1) & ~(align - 1);
  ((u64 *)b)[-1] = (u64)raw;
  return (void *)b;
}
static void block_free(void *b) {
  lock();
  arena_free((void *)((u64 *)b)[-1]);
  unlock();
}

u64 tirol_tlv_arena_in_use(void) {
  lock();
  u64 v = in_use;
  unlock();
  return v;
}

/* ---- images and TSD -------------------------------------------------------------- */
struct image {
  const u8 *init;
  u64 init_size, size, align_log2;
};
static struct image images[TLV_MAX_IMAGES];
static u64 nimages;

/* Slots for the initial thread (TPIDRRO_EL0 == 0). Referenced by tlv_thunk.S. */
u64 tlv_initial_tsd[TLV_TSD_SLOTS_MIN];

static u64 *tsd(void) {
  u64 t;
  __asm__ volatile("mrs %0, TPIDRRO_EL0" : "=r"(t));
  return t ? (u64 *)t : tlv_initial_tsd;
}

long tirol_tlv_register(const void *init, u64 init_size, u64 size, u64 align_log2,
                        struct tlv_descriptor *d, u64 count) {
  if (size == 0 || init_size > size || align_log2 > TLV_MAX_ALIGN_LOG2) return TLV_EINVAL;
  if (init_size && !init) return TLV_EINVAL;
  if (!d && count) return TLV_EINVAL;
  for (u64 i = 0; i < count; i++) {
    void *(*t)(struct tlv_descriptor *) = __atomic_load_n(&d[i].thunk, __ATOMIC_RELAXED);
    if ((void *)t != (void *)_tlv_bootstrap || d[i].key != 0 || d[i].offset >= size)
      return TLV_EINVAL;
  }
  lock();
  if (nimages == TLV_MAX_IMAGES) {
    unlock();
    return TLV_EFULL;
  }
  u64 idx = nimages++;
  images[idx].init = init;
  images[idx].init_size = init_size;
  images[idx].size = size;
  images[idx].align_log2 = align_log2;
  unlock();
  u64 key = TLV_KEY_FIRST + idx;
  for (u64 i = 0; i < count; i++) {
    d[i].key = key;
    __atomic_store_n(&d[i].thunk, tlv_get_addr, __ATOMIC_RELEASE);
  }
  return (long)key;
}

static const struct image *image_of(u64 key) {
  u64 idx = key - TLV_KEY_FIRST;
  if (key < TLV_KEY_FIRST || idx >= __atomic_load_n(&nimages, __ATOMIC_ACQUIRE)) return 0;
  return &images[idx];
}

/* Slow path of tlv_get_addr: this thread has no block for the key yet. */
void *tlv_slow(struct tlv_descriptor *d) {
  u64 key = d->key;
  const struct image *im = image_of(key);
  if (!im || d->offset >= im->size) trap(TLV_BRK_BADKEY);
  u64 *t = tsd();
  u8 *b = (u8 *)t[key];
  if (!b) {
    b = block_alloc(im->size, im->align_log2);
    if (!b) trap(TLV_BRK_NOMEM);
    u64 i = 0;
    for (; i < im->init_size; i++) b[i] = im->init[i];
    for (; i < im->size; i++) b[i] = 0;
    t[key] = (u64)b;
  }
  return b + d->offset;
}

/* ---- teardown ---------------------------------------------------------------------- */
struct dtor {
  void (*fn)(void *);
  void *obj;
  struct dtor *next;
};

void _tlv_atexit(void (*fn)(void *), void *obj) {
  lock();
  struct dtor *e = arena_alloc(sizeof *e);
  unlock();
  if (!e) trap(TLV_BRK_NOMEM);
  u64 *t = tsd();
  e->fn = fn;
  e->obj = obj;
  e->next = (struct dtor *)t[TLV_KEY_ATEXIT];
  t[TLV_KEY_ATEXIT] = (u64)e; /* newest first: runs in reverse registration order */
}

void _tlv_exit(void) {
  u64 *t = tsd();
  int rounds = 0;
  while (t[TLV_KEY_ATEXIT]) {
    if (rounds++ == TLV_ATEXIT_ROUNDS) trap(TLV_BRK_ATEXIT);
    struct dtor *e = (struct dtor *)t[TLV_KEY_ATEXIT];
    t[TLV_KEY_ATEXIT] = 0; /* destructors may register more: next round */
    while (e) {
      struct dtor *next = e->next;
      e->fn(e->obj);
      lock();
      arena_free(e);
      unlock();
      e = next;
    }
  }
  u64 n = __atomic_load_n(&nimages, __ATOMIC_ACQUIRE);
  for (u64 i = 0; i < n; i++) {
    u64 key = TLV_KEY_FIRST + i;
    if (t[key]) {
      block_free((void *)t[key]);
      t[key] = 0;
    }
  }
}
