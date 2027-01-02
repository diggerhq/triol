/* L06-1 libsystem_platform: _os_alloc_once. Apache-2.0, original code, from the
 * interface in libplatform's private os/alloc_once_impl.h (slot = {once, ptr}; the
 * inline fast path returns slot->ptr once slot->once is ~0; the region is zero-filled
 * before init sees it). Memory comes from anonymous mmap (zeroed by the kernel) and is
 * never freed. A failed mmap traps: callers cannot handle NULL. */
#include "platform.h"

#define ALLOC_ONCE_KEY_MAX 100

struct alloc_once_slot {
  long once;
  void *ptr;
};

EXPORT struct alloc_once_slot _os_alloc_once_table[ALLOC_ONCE_KEY_MAX];

struct alloc_ctx {
  struct alloc_once_slot *slot;
  size_t size;
  void (*init)(void *);
};

static void alloc_now(void *p) {
  struct alloc_ctx *c = p;
  void *mem = __mmap(0, c->size ? c->size : 1, PROT_RW, MAP_PRIVATE_ANON, -1, 0);
  if (mem == MAP_FAILED || !mem) l06_1_trap(TRAP_NO_MEMORY);
  c->slot->ptr = mem;
  if (c->init) c->init(mem);
}

void _os_once(long *pred, void *ctxt, void (*fn)(void *));

EXPORT void *_os_alloc_once(struct alloc_once_slot *slot, size_t size, void (*init)(void *)) {
  struct alloc_ctx c;
  c.slot = slot;
  c.size = size;
  c.init = init;
  /* slot->once is an os_once predicate: ~0 when done, so the header's inline check
   * and _os_once agree. ptr is written before the release store of ~0. */
  _os_once(&slot->once, &c, alloc_now);
  return slot->ptr;
}
