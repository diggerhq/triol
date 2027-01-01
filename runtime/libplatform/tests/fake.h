/* L06-1 host vectors: state of the recording fake (tests/sys_fake.c). Apache-2.0. */
#ifndef L06_1_FAKE_H
#define L06_1_FAKE_H
#include "../src/platform.h"

struct mask_call {
  int how;
  const u32 *set;
  u32 *old;
  u32 set_value;
};

struct fake {
  u64 tsd;
  u32 current_mask;
  u32 nmask;
  struct mask_call mask[8];
  u32 nwait, nwake, nyield;
  u32 wait_op, wait_word, wait_timeout, wake_op;
  u64 wait_value, wake_value;
  void *wait_addr, *wake_addr;
  int release_on_wait;
  volatile i32 *release_on_yield;
};

extern struct fake fake;

/* Fakes of the libsystem_kernel imports (ext part). */
struct kfake {
  int err;
  u32 nmap, nunmap, nwrite, nsigaction, nsigreturn;
  long last_map_flags;
  char out[8192]; /* everything written, with the fd of the last write */
  size_t outlen;
  int out_fd;
  size_t write_sizes[16];
  int sig;
  u64 nsa[3]; /* struct __sigaction as passed: handler, tramp, mask|flags<<32 */
  int nsa_null;
  void *osa;
  void *sr_uctx;
  int sr_style;
  u64 sr_token;
  void *sr_jmp; /* if set, __sigreturn _longjmps here with 1 */
  int fail_mmap;
};
extern struct kfake kf;
#endif
