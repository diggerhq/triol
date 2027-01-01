/* L06-1 libsystem_platform: __platform_sigaction. Apache-2.0, original code, from
 * the public struct sigaction / struct __sigaction layouts in <sys/signal.h> and the
 * L04 sigaction fact (BSD 46: signum, struct __sigaction *nsa, struct sigaction *osa).
 * The kernel sees the caller's handler, mask and flags plus this image's trampoline
 * (_sigtramp in sigtramp.S), which it enters to run a handler. */
#include "platform.h"

#define NSIG 32
#define SIGKILL 9
#define SIGSTOP 17
#define EINVAL 22

struct user_sigaction { /* struct sigaction, 16 bytes */
  void *handler;
  u32 mask;
  int flags;
};

struct kernel_sigaction { /* struct __sigaction, 24 bytes */
  void *handler;
  void (*tramp)(void *, int, int, void *, void *, u64);
  u32 mask;
  int flags;
};

_Static_assert(sizeof(struct user_sigaction) == 16, "struct sigaction");
_Static_assert(sizeof(struct kernel_sigaction) == 24, "struct __sigaction");

int __sigaction(int sig, struct kernel_sigaction *nsa, struct user_sigaction *osa);
HIDDEN void l06_1_sigtramp(void *, int, int, void *, void *, u64);

EXPORT int __platform_sigaction(int sig, const struct user_sigaction *nsa,
                                struct user_sigaction *osa) {
  if (sig <= 0 || sig >= NSIG || ((sig == SIGKILL || sig == SIGSTOP) && nsa)) {
    *__error() = EINVAL;
    return -1;
  }
  struct kernel_sigaction k;
  struct kernel_sigaction *kp = 0;
  if (nsa) {
    k.handler = nsa->handler;
    k.tramp = l06_1_sigtramp;
    k.mask = nsa->mask;
    k.flags = nsa->flags;
    kp = &k;
  }
  return __sigaction(sig, kp, osa);
}
