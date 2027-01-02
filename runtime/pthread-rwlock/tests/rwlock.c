// SPDX-License-Identifier: Apache-2.0
#include "../rwlock.h"

long write(int, const void *, unsigned long);
#define SAY(msg) write(1, msg "\n", sizeof(msg))
#define CHECK(expr, msg) do { if (!(expr)) { SAY("FAIL " msg); return 1; } } while (0)
#define EBUSY 16
#define EINVAL 22
#define EDEADLK 11
#define ROUNDS 20
#define READERS 4
#define THREADS (READERS + 2)

static pthread_rwlock_t initial = PTHREAD_RWLOCK_INITIALIZER, dynamic;
static pthread_rwlock_t *lock;
static int ready, readers, writing, count, reads;
#define LOAD(v) __atomic_load_n(&(v), __ATOMIC_SEQ_CST)
#define ADD(v, n) __atomic_add_fetch(&(v), n, __ATOMIC_SEQ_CST)

static void *worker(void *arg) {
  int writer = (unsigned long)arg >= READERS;
  char name[8];
  int bad = pthread_setname_np(writer ? "writer" : "reader") ||
            pthread_getname_np(pthread_self(), name, sizeof name) ||
            name[0] != (writer ? 'w' : 'r') || name[6] ||
            pthread_rwlock_tryrdlock(lock) != EBUSY || pthread_rwlock_trywrlock(lock) != EBUSY;
  ADD(ready, 1);
  if (bad) return (void *)1;
  for (int i = 0; i < ROUNDS; ++i) {
    if (writer) {
      if (pthread_rwlock_wrlock(lock)) return (void *)1;
      if (ADD(writing, 1) != 1 || LOAD(readers)) {
        SAY("FAIL writer-exclusion");
        return (void *)1;
      }
      int before = count;
      sched_yield();
      count = before + 1;
      ADD(writing, -1);
    } else {
      if (pthread_rwlock_rdlock(lock)) return (void *)1;
      ADD(readers, 1);
      if (LOAD(writing)) {
        SAY("FAIL reader-exclusion");
        ADD(readers, -1);
        return (void *)1;
      }
      int before = count;
      sched_yield();
      if (LOAD(writing) || count != before) {
        SAY("FAIL reader-exclusion");
        ADD(readers, -1);
        return (void *)1;
      }
      ADD(reads, 1);
      ADD(readers, -1);
    }
    if (pthread_rwlock_unlock(lock)) return (void *)1;
    sched_yield();
  }
  return 0;
}

static int exercise(pthread_rwlock_t *l) {
  pthread_t threads[THREADS];
  lock = l;
  ready = writing = readers = count = reads = 0;
  CHECK(!pthread_rwlock_tryrdlock(l) && !pthread_rwlock_rdlock(l), "shared-read");
  CHECK(pthread_rwlock_trywrlock(l) == EBUSY, "try-write");
  CHECK(!pthread_rwlock_unlock(l) && pthread_rwlock_trywrlock(l) == EBUSY, "reader-count");
  CHECK(!pthread_rwlock_unlock(l) && !pthread_rwlock_trywrlock(l), "try-acquire");
  CHECK(pthread_rwlock_wrlock(l) == EDEADLK, "recursive-write");
  CHECK(pthread_rwlock_destroy(l) == EBUSY, "busy-destroy");

  // Keep a writer active until every contender has tried both forms.
  ADD(writing, 1);
  for (unsigned long i = 0; i < THREADS; ++i)
    CHECK(!pthread_create(&threads[i], 0, worker, (void *)i), "create");
  while (LOAD(ready) != THREADS) sched_yield();
  char buf[8];
  CHECK(!pthread_getname_np(threads[0], buf, sizeof buf) && buf[0] == 'r' && !buf[6],
        "peer-name");
  ADD(writing, -1);
  CHECK(!pthread_rwlock_unlock(l), "release-start");
  int failed = 0;
  for (int i = 0; i < THREADS; ++i) {
    void *result;
    CHECK(!pthread_join(threads[i], &result), "join");
    failed |= result != 0;
  }
  CHECK(!failed, "worker");
  CHECK(count == 2 * ROUNDS && reads == READERS * ROUNDS && !readers && !writing, "counts");
  CHECK(!pthread_rwlock_destroy(l) && pthread_rwlock_rdlock(l) == EINVAL, "destroy");
  return 0;
}

int main(void) {
  pthread_rwlock_t bad = {0};
  CHECK(pthread_rwlock_destroy(&bad) == EINVAL && pthread_rwlock_unlock(&bad) == EINVAL &&
        pthread_rwlock_trywrlock(&bad) == EINVAL && pthread_rwlock_wrlock(&bad) == EINVAL &&
        pthread_rwlock_tryrdlock(&bad) == EINVAL && pthread_rwlock_rdlock(&bad) == EINVAL,
        "invalid-signature");
  int rc = pthread_rwlock_tryrdlock(&initial);
  CHECK(rc != EINVAL, "static-signature EINVAL");
  CHECK(!rc && initial.__sig == 0x52574C4B && !pthread_rwlock_unlock(&initial), "static-init");
  pthread_rwlockattr_t a;
  int v;
  CHECK(!pthread_rwlockattr_init(&a) && !pthread_rwlockattr_getpshared(&a, &v) &&
        v == PTHREAD_PROCESS_PRIVATE, "attribute-default");
  CHECK(pthread_rwlockattr_setpshared(&a, 99) == EINVAL &&
        !pthread_rwlockattr_setpshared(&a, PTHREAD_PROCESS_SHARED) &&
        !pthread_rwlockattr_getpshared(&a, &v) && v == PTHREAD_PROCESS_SHARED &&
        pthread_rwlock_init(&dynamic, &a) == 45, "attribute-shared");
  CHECK(!pthread_rwlockattr_setpshared(&a, PTHREAD_PROCESS_PRIVATE) &&
        !pthread_rwlock_init(&dynamic, &a) && !pthread_rwlockattr_destroy(&a) &&
        pthread_rwlockattr_getpshared(&a, &v) == EINVAL, "attribute-private");
  char name[65], copy[64];
  for (int i = 0; i < 64; ++i) name[i] = 'a' + i % 26;
  name[64] = 0;
  CHECK(pthread_setname_np(name) == 34, "name-limit");
  name[63] = 0;
  CHECK(!pthread_setname_np(name), "setname");
  if (exercise(&initial)) return 1;
  SAY("static reads=80 writes=40");
  if (exercise(&dynamic)) return 1;
  SAY("dynamic reads=80 writes=40");
  CHECK(!pthread_getname_np(pthread_self(), copy, sizeof copy), "getname");
  for (int i = 0; i < 64; ++i) CHECK(copy[i] == name[i], "name-isolation");
  SAY("names ok");
  return 0;
}
