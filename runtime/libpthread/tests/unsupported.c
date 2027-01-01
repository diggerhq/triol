/* L06 unsupported probe. Apache-2.0, original code.
 * pthread_kill needs signals (K01 leaves the call unsupported): the guest must
 * report T0 UNSUPPORTED libpthread:pthread_kill and end the run there. */
#ifdef __APPLE__
#include <pthread.h>
#include <signal.h>
#include <unistd.h>
#else
#include "l06_pthread.h"
long write(int, const void *, unsigned long);
#endif

int main(void) {
  write(1, "L06 unsupported probe\n", 22);
  pthread_kill(pthread_self(), 0);
  write(1, "after pthread_kill\n", 19);
  return 0;
}
