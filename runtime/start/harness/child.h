/* Opt-in, child-first C05 scheduling. Only one EL0 task runs at a time.
 * Save private writable frames in EL1 memory, including protected pages.
 * Read-only images remain shared. No host process or host syscalls. */
extern u32 c05_suspend(struct files *, struct ports *);
extern void c05_resume(struct files *, struct ports *);

static struct {
  u64 frame[34], tid, parent_pid, next_pid, child_group;
  u32 on_stack;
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

static int has_group(int group) {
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
  if (suspended.parent_pid || nexited == MAX_EXITED) return 35; /* EAGAIN */
  if (!pid || pid >= 0x7ffffffful || suspended.next_pid >= 0x7ffffffful) return 35;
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
  pid = ++suspended.next_pid;
  f[0] = suspended.parent_pid;
  f[1] = 1;
  return 0;
}

#include "exec.h"

static void finish_child(u64 *f, u32 status) {
  if (replaced) restore_space();
  checkpoint_memory(1);
  c05_resume(&C05_FILES, &C05_PORTS);
  SYSREG_W(TPIDR_EL0, suspended.tid);
  on_alt_stack = suspended.on_stack;
  copy_words(&task_fp, &suspended.fp, sizeof task_fp);
  copy_words(f, suspended.frame, sizeof suspended.frame);
  exited[nexited++] = (struct exited_child){pid, suspended.child_group, status};
  f[0] = pid;
  pid = suspended.parent_pid;
  suspended.parent_pid = 0;
  f[1] = 0;
}

static int child_call(u64 nr, u64 *f) {
  u32 err = 0;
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
  } else return 0;
  if (err) {
    f[0] = err;
    f[1] = 0;
    f[32] |= 1ul << 29;
  }
  return 1;
}
