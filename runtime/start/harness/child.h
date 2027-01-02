/* Opt-in, child-first C05 scheduling. One EL0 task runs per turn.
 * Save private writable frames in EL1 memory, including protected pages.
 * Read-only images remain shared. No host process or host syscalls. */
extern u32 c05_suspend(struct files *, struct ports *);
extern void c05_resume(struct files *, struct ports *);

static struct {
  u64 frame[34], tid, parent_pid, next_pid, child_group;
  u32 on_stack, parent_version;
  struct tirol_fp_state fp;
  u64 image[MAX_PAGES], arena[ENT];
  u64 pages[MAX_PAGES + ENT][2048];
} suspended;

static void copy_words(void *dst, const void *src, u64 bytes) {
  volatile u64 *to = dst;
  const volatile u64 *from = src;
  for (u64 i = 0; i < bytes / 8; i++) to[i] = from[i];
}

static void checkpoint_page(u64 *leaf, u64 *saved, u64 *data, int restore) {
  if (!restore) {
    *saved = *leaf;
    if (*saved & ORIGINAL_RW)
      copy_words(data, (const void *)(*saved & OA_MASK), 16384);
    return;
  }
  if (*saved & ORIGINAL_RW)
    copy_words((void *)(*saved & OA_MASK), data, 16384);
  if (!*saved && (*leaf & ORIGINAL_RW)) {
    // A child-only arena allocation must not leak into the next allocation.
    volatile u64 *p = (volatile u64 *)(*leaf & OA_MASK);
    for (unsigned i = 0; i < 2048; i++) p[i] = 0;
  }
  *leaf = *saved;
}

static void checkpoint_memory(int restore) {
  const u64 *d = (const u64 *)DESC_PA;
  for (u64 i = 0; i < d[5]; i++) {
    if (d[18 + 3*i] != 3) continue;
    u64 *leaf = user_leaf(d[16 + 3*i]);
    if (!leaf || !(*leaf & ORIGINAL_RW)) die("missing private image page");
    checkpoint_page(leaf, &suspended.image[i], suspended.pages[i], restore);
  }
  for (u32 i = 0; i < ENT; i++)
    checkpoint_page(arena_entries+i, &suspended.arena[i], suspended.pages[MAX_PAGES+i], restore);
  if (restore)
    __asm__ volatile("dsb ishst; tlbi vmalle1; dsb ish; isb" ::: "memory");
}

/* Only the shell can fork. Keep completed stages in exit order until
 * wait4 selects them. No image frames or file slots survive here. */
#define MAX_EXITED 8
static struct exited_child { u64 id, group; u32 status; } exited[MAX_EXITED];
static unsigned nexited;

static struct context {
  u64 id, parent, group, tid, tsd, frame[34], *arena, deadline;
  u32 bank, tables, signing, alt, version, deferred, signal_wait;
  struct tirol_fp_state fp;
} parked, second;
static u64 stream_ino, receive_deadline;

static int has_group(int group) {
  if (second.id && group == (int)second.group) return 1;
  if (parked.id && group == (int)parked.group) return 1;
  for (unsigned i = 0; i < nexited; ++i)
    if (group == (int)exited[i].group) return 1;
  return 0;
}

static u32 reap_child(u64 *f) {
  if (suspended.parent_pid) return 10; /* siblings are not children */
  int target = (int)f[0];
  for (unsigned i = 0; i < nexited; ++i) {
    const struct exited_child *z = &exited[i];
    int match = target == -1 || target == (int)z->id ||
                (target == 0 && z->group == pid) ||
                (target < -1 && target == -(int)z->group);
    if (!match) continue;
    if (f[3] || ((u32)f[2] & ~0x13u)) return 78;
    if (f[1] && c05_copyout(f[1], (const u8 *)&z->status, 4)) return 14;
    f[0] = z->id;
    f[1] = z->status;
    --nexited;
    for (; i < nexited; ++i) exited[i] = exited[i+1];
    return 0;
  }
  return 10;
}

static u32 start_child(u64 *f) {
  if (second.id || (parked.id && parked.bank == 2)) return 35; /* no spare exec bank */
  if (suspended.parent_pid || nexited + !!parked.id >= MAX_EXITED) return 35; /* EAGAIN */
  if (!pid || pid >= 0x7ffffffful || suspended.next_pid >= 0x7ffffffful) return 35;
  if (last_version == ~0u) return 35;
  u32 err = c05_suspend(&C05_FILES, &C05_PORTS);
  if (err) return err;
  checkpoint_memory(0);
  suspended.child_group = pid;
  suspended.parent_pid = pid;
  suspended.tid = SYSREG_R(TPIDR_EL0);
  suspended.on_stack = on_alt_stack;
  copy_words(&suspended.fp, &task_fp, sizeof task_fp);
  copy_words(suspended.frame, f, sizeof suspended.frame);
  if (!suspended.next_pid) suspended.next_pid = pid;
  suspended.parent_version = pidversion;
  pidversion = ++last_version;
  pid = ++suspended.next_pid;
  f[0] = suspended.parent_pid;
  f[1] = 1;
  return 0;
}

#include "exec.h"

/* One live exec producer may outlast its fork. Bank 0 remains the shell
 * (or its unexeced child), bank 1 the producer, bank 2 an exec reader.
 * A reader only yields on the corresponding empty pipe. Both retry SVC
 * from EL0, so no guest pointers or partial copyouts span a switch. */
extern u64 c05_blocking_pipe(struct files *, int);
extern void c05_park(struct files *, struct ports *);
extern void c05_exchange(struct files *, struct ports *, u32);

/* The two saved frames and their IPC/VFS state always move together.
 * No new mapping is needed. Each exec child keeps its own bank. */
extern void c05_rotate_parked(void);
static void rotate_parked(void) {
  struct context tmp;
  copy_words(&tmp, &parked, sizeof tmp);
  copy_words(&parked, &second, sizeof tmp);
  copy_words(&second, &tmp, sizeof tmp);
  c05_rotate_parked();
}

static void capture(struct context *c, u64 *f) {
  c->signal_wait = c->deferred = 0;
  c->id = pid;
  c->deadline = receive_deadline;
  c->version = pidversion;
  c->parent = suspended.parent_pid;
  c->group = suspended.child_group;
  c->tid = SYSREG_R(TPIDR_EL0);
  c->tsd = SYSREG_R(TPIDRRO_EL0);
  c->alt = on_alt_stack;
  c->signing = signing_status;
  c->bank = replaced;
  c->tables = ntab;
  c->arena = arena_entries;
  copy_words(c->frame, f, sizeof c->frame);
  copy_words(&c->fp, &task_fp, sizeof task_fp);
}

static void exchange(u64 *f, int exiting) {
  struct context next;
  copy_words(&next, &parked, sizeof next);
  if (exiting) parked.id = 0;
  else capture(&parked, f);
  c05_exchange(&C05_FILES, &C05_PORTS, exiting);
  pid = next.id;
  receive_deadline = next.deadline;
  pidversion = next.version;
  suspended.parent_pid = next.parent;
  suspended.child_group = next.group;
  SYSREG_W(TPIDR_EL0, next.tid);
  SYSREG_W(TPIDRRO_EL0, next.tsd);
  on_alt_stack = next.alt;
  signing_status = next.signing;
  replaced = next.bank;
  ntab = next.tables;
  arena_entries = next.arena;
  copy_words(f, next.frame, sizeof next.frame);
  copy_words(&task_fp, &next.fp, sizeof task_fp);
  switch_space();
}

static void return_to_shell(u64 *f) {
  receive_deadline = 0;
  if (replaced) restore_space();
  checkpoint_memory(1);
  SYSREG_W(TPIDR_EL0, suspended.tid);
  on_alt_stack = suspended.on_stack;
  copy_words(&task_fp, &suspended.fp, sizeof task_fp);
  copy_words(f, suspended.frame, sizeof suspended.frame);
  f[0] = pid;
  pid = suspended.parent_pid;
  pidversion = suspended.parent_version;
  suspended.parent_pid = 0;
  f[1] = 0;
}

/* Empty timed receive. Retry SVC in the receiving task, with a single
 * absolute deadline across all switches. Only an exec image has private
 * page tables and can detach from the suspended fork parent. */
#ifdef C05_CHILD_WORKER
// The active receive deadline follows the current frame. The inactive
// thread's deadline is saved with its F03 registers, including on rotation.
u64 c05_swap_receive(u64 next) {
  u64 old = receive_deadline;
  receive_deadline = next;
  return old;
}
#endif
#ifdef C05_CHILD_WORKER
extern u32 c05_defer_retry(struct files *);
// Rust has restored the waiting pthread. Only now may we move the
// task's worker table, IPC space and descriptors to a parked slot.
static void yield_deferred(u64 *f, int signal_wait) {
  // A second fork/exec may be waiting alongside an earlier listener.
  // Both need private banks before returning to the suspended launcher.
  if (replaced == 2 && parked.id && parked.bank == 1 && !second.id &&
      (parked.deferred || parked.deadline || parked.signal_wait)) rotate_parked();
  if (replaced && suspended.parent_pid && !parked.id) {
    if (!signal_wait) f[31] -= 4;
    capture(&parked, f);
    parked.deferred = !signal_wait;
    parked.signal_wait = signal_wait;
    c05_park(&C05_FILES, &C05_PORTS);
    if (second.id) rotate_parked();
    return_to_shell(f);
    return;
  }
  // A signal waiter can also return control to its launcher. Two indefinite
  // receivers or a parent blocked in wait4 cannot wake one another.
  if (second.id && second.deadline && !parked.deadline) rotate_parked();
  if (parked.id && (parked.deadline || (signal_wait && !parked.bank))) {
    if (!signal_wait) f[31] -= 4;
    exchange(f, 0);
    parked.deferred = !signal_wait;
    parked.signal_wait = signal_wait;
    if (second.id) rotate_parked();
    return;
  }
  if (signal_wait) die("signal wait without runnable task");
#ifdef C05_CHILD_KQUEUE
  if (f[16] == 374) {
    // No runnable peer remains. Retry the saved K04 call only on a
    // deadline watched by this queue, with the original changelist spent.
    extern u64 c05_event_timer(struct files *, struct ports *);
    u64 due = c05_event_timer(&C05_FILES, &C05_PORTS);
    u64 now = ticks_now();
    if (due && (due <= now || due - now <= hz)) {
      while (ticks_now() < due) __asm__ volatile("yield");
      f[31] -= 4;
      return;
    }
    extern void c05_cancel_event(struct files *);
    c05_cancel_event(&C05_FILES);
  }
#endif
  f[0] = 35; // EAGAIN, with PC still after the original SVC
  f[32] |= 1ul << 29;
}
#endif

static int yield_receive(u64 *f, u32 ms, u64 timer) {
  if (!hz || hz > 0xfffffffful || (!replaced && suspended.parent_pid)) {
    f[0] = 0x10000010;
    return 1;
  }
  u64 now = ticks_now();
  // The caller deadline travels with the frame. A timer may be cancelled
  // or rearmed by another thread, so compute a fresh wake on each retry.
  if (!receive_deadline) {
    receive_deadline = ms ? now + (hz * ms + 999) / 1000 : ~0ul;
#ifdef C05_CHILD_KQUEUE
    // A spawn writer yielded at close. Let the other child's deferred
    // kevent recheck its queue before post-close work consumes the parent's
    // receive budget. Only on entry: an empty queue hands back to this same
    // deadline, then the writer gets its usual turn. Neither child owns a
    // suspended fork checkpoint here.
    if (ms && !suspended.parent_pid && parked.id && parked.bank &&
        (parked.frame[16] == 6 || parked.frame[16] == 399) &&
        second.id && second.deferred && second.frame[16] == 374) {
      rotate_parked();
      f[31] -= 4;
      exchange(f, 0);
      return 1;
    }
#endif
  }
  u64 wake = timer && timer < receive_deadline ? timer : receive_deadline;
  if (now >= receive_deadline) return 0;
#ifdef C05_CHILD_WORKER
  extern u32 c05_retry_peer(struct files *, u64);
  if (replaced && c05_retry_peer(&C05_FILES, wake)) {
    f[31] -= 4;
    return 1; // c05_reschedule hands the CPU to the other local thread.
  }
#endif
  /* With a waiting listener in bank 1, detach the client in bank 2
   * from the fork snapshot too. Resume the parent once, as fork requires. */
  if (replaced == 2 && parked.id && parked.bank == 1 && !second.id &&
      (parked.deferred || parked.deadline || parked.signal_wait)) rotate_parked();
  if (!parked.id && replaced && suspended.parent_pid) {
    f[31] -= 4;
    stream_ino = 0;
    capture(&parked, f);
    c05_park(&C05_FILES, &C05_PORTS);
    if (second.id) rotate_parked();
    return_to_shell(f);
    return 1;
  }
  if (second.id && !parked.deadline && !parked.deferred) rotate_parked();
  if (parked.id && (parked.deferred || (parked.frame[16] == (u64)-31 && parked.deadline))) {
    f[31] -= 4;
    exchange(f, 0);
    if (second.id) rotate_parked();
    return 1;
  }
  /* With no other Mach waiter, this single thread cannot receive
   * asynchronously. Do not convert an unrelated pipe wait to a wakeup. */
  if (parked.id && !parked.signal_wait && parked.frame[16] != 7 && parked.frame[16] != 400) {
    receive_deadline = 0;
    f[0] = 0x10000010;
    return 1;
  }
  // Bound synchronous EL1 work when no other task can run.
  if (!ms && (!timer || (wake > now && wake - now > hz))) {
    receive_deadline = 0;
    f[0] = 0x10000010;
    return 1;
  }
  while (ticks_now() < wake) __asm__ volatile("yield");
  if (timer && timer <= receive_deadline) {
    f[31] -= 4;
    return 1;
  }
  return 0;
}

static int yield_pipe(u64 nr, u64 *f) {
  int writing = nr == 4 || nr == 397;
  if (!writing && nr != 3 && nr != 396) return 0;
  u64 ino = c05_blocking_pipe(&C05_FILES, (int)f[0]);
  if (!ino) return 0;
#ifdef C05_CHILD_WORKER
  if (!writing && replaced && c05_defer_retry(&C05_FILES)) return 1;
#endif
  if (parked.id) {
    if (parked.signal_wait || ino != stream_ino || writing != (replaced == 1)) return 0;
    if (writing && (parked.frame[16] == 7 || parked.frame[16] == 400)) {
      /* A blocking wait with no running reader cannot make progress. */
      parked.frame[31] += 4;
      parked.frame[0] = 35;
      parked.frame[32] |= 1ul << 29;
    }
    f[31] -= 4;
    exchange(f, 0);
    return 1;
  }
  if (!writing || replaced != 1) return 0;
  f[31] -= 4;
  stream_ino = ino;
  capture(&parked, f);
  c05_park(&C05_FILES, &C05_PORTS);
  return_to_shell(f);
  return 1;
}

static void finish_child(u64 *f, u32 status) {
  exited[nexited++] = (struct exited_child){pid, suspended.child_group, status};
  if (second.id) {
    // Prefer a parent blocked in wait4 so it can reap this exit.
    if (!second.bank || parked.signal_wait) rotate_parked();
    exchange(f, 1);
    rotate_parked();
    return;
  }
  if (parked.id && !parked.signal_wait && (replaced == 1 || (replaced == 2 && !parked.bank))) {
    exchange(f, 1);
    return;
  }
  c05_resume(&C05_FILES, &C05_PORTS);
  return_to_shell(f);
}

static int child_call(u64 nr, u64 *f) {
  u32 err = 0;
#ifdef C05_CHILD_WORKER
  // Bounded parent kill of an exec child stopped in sigsuspend. The
  // wait status contains the signal number, not an exit code shifted by 8.
  if (nr == 37 && !suspended.parent_pid && (int)f[0] > 0 && (int)f[1] == 9) {
    extern u32 c05_kill_waiter(struct files *, struct ports *, int);
    int target = (int)f[0];
    if (second.id == (u64)target && second.signal_wait) rotate_parked();
    if (parked.id != (u64)target) err = 78;
    else if (!parked.signal_wait || !c05_kill_waiter(&C05_FILES, &C05_PORTS, target)) err = 78;
    else {
#ifdef C05_CHILD_KQUEUE
      extern void c05_reap_kqueues(struct files *);
      c05_reap_kqueues(&C05_FILES);
#endif
      exited[nexited++] = (struct exited_child){parked.id, parked.group, 9};
      parked.id = parked.signal_wait = 0;
      if (second.id) rotate_parked();
      f[0] = 0;
    }
  } else
#endif
  if (nr == 2) {
    err = start_child(f);
  } else if (nr == 59 && suspended.parent_pid) {
    err = replace_child(f);
  } else if (nr == 372) {
    /* One thread per process, with monotonically allocated PIDs per boot.
     * Use a separate 64-bit namespace, independent of TLS and port names. */
    f[0] = (1ul << 32) | pid;
  } else if (nr == 1 && suspended.parent_pid) {
    finish_child(f, (f[0] & 255) << 8);
  } else if ((nr == 39 || nr == 81) && suspended.parent_pid) {
    f[0] = nr == 39 ? suspended.parent_pid : suspended.child_group;
  } else if (nr == 82) {
    /* The parent is the session leader. Only its running child can
     * join an existing pipeline group or start a group of its own. */
    int target = (int)f[0], group = (int)f[1];
    if (target && target != (int)pid) err = 3; /* ESRCH */
    else if (!suspended.parent_pid) err = 1; /* EPERM */
    else if (group < 0) err = 22;
    else if (group && group != (int)pid && group != (int)suspended.parent_pid &&
             group != (int)suspended.child_group && !has_group(group)) err = 1;
    else {
      suspended.child_group = group ? (u64)group : pid;
      f[0] = 0;
    }
  } else if (nr == 7 || nr == 400) {
    err = reap_child(f);
    int target = (int)f[0];
    if (err == 10 && !suspended.parent_pid && second.id &&
        (target == (int)second.id || (target < -1 && target == -(int)second.group)))
      rotate_parked();
    if (err == 10 && !suspended.parent_pid && parked.id &&
        (target == -1 || target == (int)parked.id ||
         (!target && parked.group == pid) || target == -(int)parked.group)) {
      if (f[3] || ((u32)f[2] & ~0x13u)) err = 78;
      else if (f[2] & 1) { f[0] = f[1] = 0; err = 0; }
      else if (parked.signal_wait) err = 35; // no runnable sender
      else {
        f[31] -= 4;
        exchange(f, 0);
        return 1;
      }
    }
  } else return 0;
  if (err) {
    f[0] = err;
    f[1] = 0;
    f[32] |= 1ul << 29;
  }
  return 1;
}
