/* R02 stand-in for libsystem_malloc (L07 is not merged): power-of-two size classes
 * over a static pool, one ulock mutex. Apache-2.0, original code. */
#include "stubs.h"

#define POOL (4u << 20)
#define MINSHIFT 4
#define NCLASS 12 /* 16 B .. 32 KiB */

static unsigned char pool[POOL] __attribute__((aligned(16)));
static u64 brk_off;
static void *freelist[NCLASS];
static u32 lock;
u64 stub_live_allocs;

struct hdr {
  u64 cls;
  u64 pad;
};

void *malloc(unsigned long n) {
  unsigned c = 0;
  while ((1ul << (c + MINSHIFT)) < n + sizeof(struct hdr)) c++;
  if (c >= NCLASS) return 0;
  stub_lock(&lock);
  struct hdr *h = freelist[c];
  if (h) {
    freelist[c] = *(void **)(h + 1);
  } else {
    u64 sz = 1ul << (c + MINSHIFT);
    if (brk_off + sz > POOL) {
      stub_unlock(&lock);
      return 0;
    }
    h = (struct hdr *)(pool + brk_off);
    brk_off += sz;
  }
  h->cls = c;
  stub_live_allocs++;
  stub_unlock(&lock);
  return h + 1;
}

void *calloc(unsigned long count, unsigned long n) {
  unsigned long t = count * n;
  if (n && t / n != count) return 0;
  unsigned char *p = malloc(t);
  if (p)
    for (unsigned long i = 0; i < t; i++) ((volatile unsigned char *)p)[i] = 0;
  return p;
}

void free(void *p) {
  if (!p) return;
  struct hdr *h = (struct hdr *)p - 1;
  if (h->cls >= NCLASS) stub_unsupported(2); /* corrupt or foreign pointer */
  stub_lock(&lock);
  *(void **)p = freelist[h->cls];
  freelist[h->cls] = h;
  stub_live_allocs--;
  stub_unlock(&lock);
}
