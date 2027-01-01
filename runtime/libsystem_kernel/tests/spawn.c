/* Host-only wire checks. Never linked into the guest. */
#include <assert.h>
#include <stdlib.h>
#include <string.h>
#include "mig_support.h"
#include "spawn.h"

static int err, fail_alloc, live, calls;

int *__error(void) { return &err; }
void cpy(void *out, const void *in, u32 n) { memcpy(out, in, n); }

void *__mmap(void *addr, u64 size, int prot, int flags, int fd, u64 offset) {
  assert(!addr && prot == 3 && flags == 0x41002 && fd == -1 && !offset);
  if (fail_alloc) {
    err = 12;
    return (void *)-1;
  }
  ++live;
  return calloc(1, size);
}

int __munmap(void *addr, u64 size) {
  assert(addr && size && live);
  --live;
  free(addr);
  return 0;
}

int __posix_spawn(int *pid, const char *path, const void *desc, char **argv, char **envp) {
  assert(!strcmp(path, "/probe") && !pid && !argv && !envp);
  ++calls;
  if (!desc) return 0;
  const u64 *d = desc;
  assert(d[0] == 248 && d[2] == 8 + 9 * 1040);
  for (int i = 4; i < 18; ++i) assert(!d[i]);
  const u8 *a = (const u8 *)d[1], *f = (const u8 *)d[3];
  assert(g16(a, 0) == 12 && g32(a, 4) == 7 && g32(a, 8) == 9);
  assert(g64(a, 56) == 1 && g64(a, 80) == 3 && g32(a, 112) == ~0u);
  assert(g32(f, 0) == 16 && g32(f, 4) == 9);
  assert(g32(f, 8) == 2 && g32(f, 12) == 5 && g32(f, 16) == 7);
  assert(g32(f, 1048) == 1 && g32(f, 8 + 8 * 1040) == 3);
  err = 13;
  return -1;
}

int main(void) {
  void *a = 0, *f = 0;
  u32 mask = 9, defaults = 7;
  u64 qos;
  err = 41;
  assert(!posix_spawn(0, "/probe", 0, 0, 0, 0));
  assert(!posix_spawnattr_init(&a) && !posix_spawn_file_actions_init(&f));
  assert(!posix_spawnattr_setflags(&a, 12));
  assert(!posix_spawnattr_setsigdefault(&a, &defaults));
  assert(!posix_spawnattr_setsigmask(&a, &mask));
  assert(!posix_spawnattr_set_qos_clamp_np(&a, 3));
  assert(posix_spawnattr_set_qos_clamp_np(&a, 4) == 22);
  assert(!posix_spawnattr_get_qos_clamp_np(&a, &qos) && qos == 3);
  assert(posix_spawn_file_actions_adddup2(&f, -1, 7) == 9);
  assert(!posix_spawn_file_actions_adddup2(&f, 5, 7));
  for (int i = 1; i < 8; ++i) assert(!posix_spawn_file_actions_addclose(&f, i));
  fail_alloc = 1;
  assert(posix_spawn_file_actions_addinherit_np(&f, 6) == 12 && err == 41);
  fail_alloc = 0;
  assert(!posix_spawn_file_actions_addinherit_np(&f, 6));
  assert(posix_spawn(0, "/probe", &f, &a, 0, 0) == 13 && err == 41);
  assert(!posix_spawnattr_destroy(&a) && !posix_spawn_file_actions_destroy(&f));
  assert(!live && !a && !f && calls == 2);
}
