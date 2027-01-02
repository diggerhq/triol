// SPDX-License-Identifier: Apache-2.0
/* Test link adapter. Keep L06's private registry in this translation unit
 * so validation and name copying are atomic with respect to unlist/unmap.
 * The linker hides and dead-strips the displaced definitions. */
#define pthread_rwlock_init old_init
#define pthread_rwlock_destroy old_destroy
#define pthread_rwlock_rdlock old_rdlock
#define pthread_rwlock_wrlock old_wrlock
#define pthread_rwlock_tryrdlock old_tryrdlock
#define pthread_rwlock_trywrlock old_trywrlock
#define pthread_rwlock_unlock old_unlock
#define pthread_setname_np old_setname
#define pthread_getname_np old_getname
#include "pthread.c"
#undef pthread_setname_np
#undef pthread_getname_np

#define NAME_BYTES 64
#define ERANGE 34
_Static_assert(sizeof(main_thread.pad) >= NAME_BYTES, "space before TSD");

EXPORT int pthread_setname_np(const char *name) {
  if (!name) return EINVAL;
  unsigned n = 0;
  while (n < NAME_BYTES && name[n]) ++n;
  if (n == NAME_BYTES) return ERANGE;
  l06_lock(&list_lock);
  struct l06_thread *t = me();
  for (unsigned i = 0; i <= n; ++i) t->pad[i] = name[i];
  l06_unlock(&list_lock);
  return 0;
}

EXPORT int pthread_getname_np(pthread_t th, char *buf, l06_size_t len) {
  if (!buf && len) return EINVAL;
  l06_lock(&list_lock);
  struct l06_thread *t = all_threads;
  while (t && (pthread_t)t != th) t = t->next;
  if (t && len) {
    unsigned i = 0;
    while (i + 1 < len && i + 1 < NAME_BYTES && t->pad[i]) {
      buf[i] = t->pad[i];
      ++i;
    }
    buf[i] = 0;
  }
  l06_unlock(&list_lock);
  return t ? 0 : ESRCH;
}
