// SPDX-License-Identifier: Apache-2.0
#include "l06_pthread.h"

long write(int, const void *, unsigned long);
#define SAY(msg) write(1, msg "\n", sizeof(msg))

static int ready, done;

static void *worker(void *unused) {
  (void)unused;
  int rc = pthread_setname_np("peer");
  __atomic_store_n(&ready, 1, __ATOMIC_RELEASE);
  while (!__atomic_load_n(&done, __ATOMIC_ACQUIRE)) sched_yield();
  return (void *)(long)rc;
}

int main(void) {
  pthread_t peer;
  if (pthread_create(&peer, 0, worker, 0)) return 1;
  while (!__atomic_load_n(&ready, __ATOMIC_ACQUIRE)) sched_yield();
  // Keep the peer alive and force the caller to be the last writer.
  char buf[5];
  int bad = pthread_setname_np("main") || pthread_getname_np(peer, buf, sizeof buf) ||
            buf[0] != 'p' || buf[1] != 'e' || buf[2] != 'e' || buf[3] != 'r' || buf[4] ||
            pthread_getname_np(peer, buf, 2) || buf[0] != 'p' || buf[1];
  __atomic_store_n(&done, 1, __ATOMIC_RELEASE);
  void *result;
  if (pthread_join(peer, &result) || result) return 1;
  if (bad) {
    SAY("FAIL peer-name");
    return 1;
  }
  if (pthread_getname_np(peer, buf, sizeof buf) != 3) return 1; // ESRCH after unlist
  SAY("peer name ok");
  return 0;
}
