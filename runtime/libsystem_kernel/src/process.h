/* Process info wire fields, legacy importance assertions and interval handles.
 * XNU bsd/sys/{proc_info,proc_info_private,process_policy,work_interval}.h */
extern int __proc_info(int, int, u32, u64, void *, int);
extern int __process_policy(int, int, int, int, void *, int, u64);
extern int getpid(void);
extern int __work_interval_ctl(u32, u64, void *, u64);
extern int mach_port_mod_refs(u32, u32, u32, int);

static int proc_string(int pid, u64 addr, u32 flavor, char *out, u32 capacity) {
  u8 data[1040];
  int size = flavor == 3 ? 136 : 1040;
  if (capacity < (flavor == 3 ? 32u : 1024u)) {
    *__error() = 12;
    return 0;
  }
  if (__proc_info(2, pid, flavor, addr, data, size) != size) return 0;
  int start = flavor == 31 ? 16 : data[64] ? 64 : 48;
  int limit = flavor == 31 ? 1024 : start == 64 ? 32 : 16;
  int i = 0;
  while (i < limit - 1 && data[start + i]) {
    out[i] = data[start + i];
    ++i;
  }
  out[i] = 0;
  return i;
}

int proc_name(int pid, char *out, u32 size) {
  return proc_string(pid, 0, 3, out, size);
}

int proc_regionfilename(int pid, u64 address, char *out, u32 size) {
  return proc_string(pid, address, 31, out, size);
}

static char boost;
static int change_boost(int action) {
  return __process_policy(1, action, 7, 1, 0, getpid(), 0) ? *__error() : 0;
}

int proc_importance_assertion_begin_with_msg(u32 *bits, void *trailer, u64 *token) {
  (void)trailer;
  if (!token || !bits) return 22;
  if ((*bits & 0x201f0000) != 0x20000000) return 5;
  if (*bits & 0x10000000) {
    int err = change_boost(14);
    if (err) return err;
  }
  *bits |= 0x10000000;
  *token = (u64)&boost;
  return 0;
}

int proc_importance_assertion_complete(u64 token) {
  if (!token) return 0;
  return token == (u64)&boost ? change_boost(15) : 22;
}

typedef struct { u64 id; u32 port, flags; } interval;
static int invalid_interval(void) {
  *__error() = 22;
  return -1;
}

int work_interval_create(interval **out, u32 flags) {
  if (!out) return invalid_interval();
  interval *p = __mmap(0, sizeof(*p), 3, 0x41002, -1, 0);
  if (p == (void *)-1) return -1;
  p->flags = flags;
  if (__work_interval_ctl(4, 0, p, sizeof(*p))) {
    int saved = *__error();
    __munmap(p, sizeof(*p));
    *__error() = saved;
    return -1;
  }
  *out = p;
  return 0;
}

int work_interval_destroy(interval *p) {
  if (!p) return invalid_interval();
  if (p->flags & 1) {
    if (mach_port_deallocate(mach_task_self_, p->port)) return invalid_interval();
  } else if (__work_interval_ctl(2, p->id, 0, 0)) return -1;
  return __munmap(p, sizeof(*p));
}

int work_interval_copy_port(interval *p, u32 *port) {
  if (!p || !port || !(p->flags & 1) || mach_port_mod_refs(mach_task_self_, p->port, 0, 1))
    return invalid_interval();
  *port = p->port;
  return 0;
}

int work_interval_get_flags_from_port(u32 port, u32 *flags) {
  interval query = {0, 0, 0};
  if (!port || port == ~0u || !flags) return invalid_interval();
  if (__work_interval_ctl(9, port, &query, sizeof(query))) return -1;
  *flags = query.flags;
  return 0;
}

int work_interval_join_port(u32 port) {
  return port ? __work_interval_ctl(5, port, 0, 0) : invalid_interval();
}

int work_interval_join(interval *p) {
  return p && (p->flags & 1) ? work_interval_join_port(p->port) : invalid_interval();
}

int work_interval_leave(void) { return __work_interval_ctl(5, 0, 0, 0); }
