/* Original L04-2 freestanding helpers, compiled after the generated MIG routines.
 * Interface sources and supported subsets are in README.md. */
#include "spawn.h"

extern u32 task_self_trap(void);
extern int mach_port_deallocate(u32, u32);
extern int mach_port_destruct(u32, u32, int, u64);

u32 mach_task_self_, bootstrap_port;
u64 vm_page_size = 16384, vm_page_mask = 16383;
u32 vm_page_shift = 14;
u64 vm_kernel_page_size = 16384, vm_kernel_page_mask = 16383;
u32 vm_kernel_page_shift = 14;
u8 NDR_record[8] = {0, 0, 0, 0, 1, 0, 0, 0};
void (*__syscall_logger)(u32, u64, u64, u64, u64, u32);

int mach_init(void) {
  mach_task_self_ = task_self_trap();
  bootstrap_port = 0;
  return task_get_special_port(mach_task_self_, 4, &bootstrap_port);
}

u64 mach_boottime_usec(void) {
  return *(volatile const u64 *)0xfffffc0a0ul;
}

int thread_destruct_special_reply_port(u32 name, u32 rights) {
  if (rights == 2) return mach_port_deallocate(mach_task_self_, name);
  if (rights > 2) return 4; /* KERN_INVALID_ARGUMENT */
  return mach_port_destruct(mach_task_self_, name, rights ? 0 : -1, 0);
}

/* Port subsystem requests with a name and a right. The two response layouts
 * differ: simple NDR + status + count, or one polymorphic port descriptor. */
static int port_query(u32 id, u32 task, u32 name, u32 right, u32 *out, u32 *type) {
  u8 m[128] __attribute__((aligned(8)));
  u32 reply = mig_get_reply_port();
  p32(m, 0, 0x1513);
  p32(m, 4, 40);
  p32(m, 8, task);
  p32(m, 12, reply);
  p32(m, 16, 0);
  p32(m, 20, id);
  cpy(m + 24, NDR_record, 8);
  p32(m, 32, name);
  p32(m, 36, right);
  int kr = mach_msg((mach_msg_header_t *)m, 3, 40, sizeof(m), reply, 0, 0);
  if (kr) {
    if ((kr & 0xffffc000u) == 0x10004000u) mig_dealloc_reply_port(reply);
    return kr;
  }
  if (g32(m, 20) != id + 100) return g32(m, 20) == 71 ? -308 : -301;
  u32 size = g32(m, 4);
  if (g32(m, 0) >> 31) {
    if (!type || size != 40 || g32(m, 24) != 1 || m[39]) return -300;
    *type = m[38];
    *out = g32(m, 28);
  } else {
    if (size == 36 && g32(m, 32)) return (int)g32(m, 32);
    if (type || size != 40 || g32(m, 32)) return -300;
    *out = g32(m, 36);
  }
  return 0;
}

int mach_port_get_refs(u32 task, u32 name, u32 right, u32 *out) {
  return port_query(3207, task, name, right, out, 0);
}

int mach_port_extract_right(u32 task, u32 name, u32 right, u32 *out, u32 *type) {
  return port_query(3215, task, name, right, out, type);
}

/* Received messages own the remote and voucher rights, not the local name.
 * Stop on unsupported descriptor types instead of silently leaking rights. */
static void release_right(u32 name, u32 disposition) {
  if (!name || name == ~0u || !disposition) return;
  switch (disposition) {
    case 16: mach_port_destruct(mach_task_self_, name, 0, 0); break;
    case 17: case 18: mach_port_deallocate(mach_task_self_, name); break;
    default: __asm__ volatile("brk #0x4c05");
  }
}

void mach_msg_destroy(mach_msg_header_t *msg) {
  u8 *m = (u8 *)msg;
  u32 bits = g32(m, 0), size = g32(m, 4);
  release_right(g32(m, 8), bits & 255);
  release_right(g32(m, 16), (bits >> 16) & 255);
  if (!(bits >> 31)) return;
  if (size < 28 || g32(m, 24) > (size - 28) / 12) {
    __asm__ volatile("brk #0x4c05");
    return;
  }
  for (u32 i = 0; i < g32(m, 24); ++i) {
    u8 *d = m + 28 + i * 12;
    if (d[11]) {
      __asm__ volatile("brk #0x4c05");
      return;
    }
    release_right(g32(d, 0), d[10]);
  }
}

#include "process.h"

struct { long once; void *value; } _os_alloc_once_table[100];
_Bool _os_xbs_chrooted;
static const void *volatile platform_functions;

int __libkernel_platform_init(const void *table) {
  platform_functions = table;
  return 0;
}

u64 _get_cpu_capabilities(void) {
  return *(volatile const u64 *)0xfffffc010ul;
}

int _mach_fork_child(void) { return mach_init(); }

extern u64 mach_absolute_time(void);
extern int l04_wall_time(void *, void *, u64 *) L04_HIDDEN;

/* Use the XNU slow path for an atomic wall/absolute pair. Retry across sleep. */
int mach_get_times(u64 *absolute, u64 *continuous, long *ts) {
  volatile const u64 *base = (volatile const u64 *)0xfffffc098ul;
  u64 before, ticks;
  struct { long seconds; int micros; } tv;
  do {
    before = *base;
    if (ts) {
      if (l04_wall_time(&tv, 0, &ticks)) return 5;
    } else {
      ticks = mach_absolute_time();
    }
  } while (before != *base);
  if (absolute) *absolute = ticks;
  if (continuous) *continuous = ticks + before;
  if (ts) {
    ts[0] = tv.seconds;
    ts[1] = 1000L * tv.micros;
  }
  return 0;
}

#include "eventlink.h"

typedef struct {
  u64 version;
  void (*earlier[11])(void);
  int (*on_stack)(const void *, u64);
} kernel_callbacks;
static const kernel_callbacks *callbacks;

void __libkernel_init(const kernel_callbacks *fns, const char **env, const char **apple,
                      void *vars) {
  callbacks = fns;
  mach_init();
}

int __darwin_check_fd_set_overflow(int fd, const void *set, int unlimited) {
  if (fd < 0) return 0;
  if (fd < 1024 || unlimited) return 1;
  /* Without a pthread stack query conservatively bound the set. */
  return callbacks && callbacks->version >= 4 && callbacks->on_stack &&
         !callbacks->on_stack(set, 128);
}

typedef struct { u64 version; int (*set)(mach_msg_header_t *); } voucher_callbacks;
static const voucher_callbacks *vouchers;

int __libkernel_voucher_init(const voucher_callbacks *fns) {
  vouchers = fns;
  return 0;
}

int voucher_mach_msg_set(mach_msg_header_t *msg) {
  return vouchers && vouchers->version && vouchers->set ? vouchers->set(msg) : 0;
}

typedef struct { u64 version; u8 mac_compat, ios_compat, filter; } late_config;
void __libkernel_init_late(const late_config *cfg) {
  if ((cfg->version >= 1 && cfg->mac_compat) || (cfg->version >= 2 && cfg->ios_compat) ||
      (cfg->version >= 3 && cfg->filter))
    __asm__ volatile("brk #0x4c04");
}

char *mach_error_string(int code) {
  switch (code) {
    case 0: return "success";
    case 1: return "invalid address";
    case 2: return "protection failure";
    case 3: return "no space";
    case 4: return "invalid argument";
    case 5: return "kernel failure";
    case 6: return "resource shortage";
    case 15: return "invalid name";
    case 17: return "invalid right";
    case 46: return "operation not supported";
    case 0x10000003: return "invalid destination port";
    case 0x10004003: return "receive timed out";
    default: return "unknown Mach error";
  }
}
