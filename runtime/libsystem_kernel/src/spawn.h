/* LP64 spawn_internal.h wire layout. Only handles allocated by this library
 * are supported. Anonymous mappings avoid a dependency on libsystem_malloc. */
extern int *__error(void);
extern void *__mmap(void *, u64, int, int, int, u64);
extern int __munmap(void *, u64);
extern int __posix_spawn(int *, const char *, const void *, char **, char **);

typedef struct {
  u16 flags, padding;
  u32 defaults, mask;
  u8 prefix[44];
  u64 reserved;
  u32 jetsam;
  int priority, active, inactive;
  u64 qos;
  u8 role_and_limits[24];
  int subtypes[4];
  u8 other[64];
  void *extensions[7];
} spawn_attr;

typedef struct {
  int kind, fd, target;
  u8 rest[1028];
} spawn_action;

typedef struct {
  u32 capacity, count;
  spawn_action items[];
} actions;

_Static_assert(sizeof(spawn_attr) == 248 && __builtin_offsetof(spawn_attr, qos) == 80,
               "arm64 spawn attributes");
_Static_assert(sizeof(spawn_action) == 1040, "arm64 file action");

static int allocate_spawn(void **out, u64 size) {
  if (!out) return 22;
  int *err = __error(), saved = *err;
  void *p = __mmap(0, size, 3, 0x41002, -1, 0);
  int result = p == (void *)-1 ? *err : 0;
  *err = saved;
  if (!result) *out = p;
  return result;
}

static int free_spawn(void **handle, u64 size) {
  if (!handle || !*handle) return 22;
  int *err = __error(), saved = *err;
  int result = __munmap(*handle, size) ? *err : 0;
  *err = saved;
  if (!result) *handle = 0;
  return result;
}

int posix_spawnattr_init(void **handle) {
  int result = allocate_spawn(handle, sizeof(spawn_attr));
  if (result) return result;
  spawn_attr *a = *handle;
  a->reserved = 1;
  a->priority = a->active = a->inactive = -1;
  for (int i = 0; i < 4; i++) a->subtypes[i] = -1;
  return 0;
}

int posix_spawnattr_destroy(void **handle) {
  return free_spawn(handle, sizeof(spawn_attr));
}

int posix_spawnattr_setflags(void **h, u16 flags) {
  if (!h || !*h) return 22;
  ((spawn_attr *)*h)->flags = flags;
  return 0;
}

int posix_spawnattr_setsigdefault(void **h, const u32 *set) {
  if (!h || !*h || !set) return 22;
  ((spawn_attr *)*h)->defaults = *set;
  return 0;
}

int posix_spawnattr_setsigmask(void **h, const u32 *set) {
  if (!h || !*h || !set) return 22;
  ((spawn_attr *)*h)->mask = *set;
  return 0;
}

int posix_spawnattr_set_qos_clamp_np(void **h, u64 qos) {
  if (!h || !*h || qos >= 4) return 22;
  ((spawn_attr *)*h)->qos = qos;
  return 0;
}

int posix_spawnattr_get_qos_clamp_np(void **h, u64 *qos) {
  if (!h || !*h || !qos) return 22;
  *qos = ((spawn_attr *)*h)->qos;
  return 0;
}

static u64 action_size(u32 count) {
  return sizeof(actions) + count * sizeof(spawn_action);
}

int posix_spawn_file_actions_init(void **h) {
  int result = allocate_spawn(h, action_size(8));
  if (!result) ((actions *)*h)->capacity = 8;
  return result;
}

int posix_spawn_file_actions_destroy(void **h) {
  if (!h || !*h) return 22;
  return free_spawn(h, action_size(((actions *)*h)->capacity));
}

static int append_action(void **h, int kind, int fd, int target) {
  if (!h || !*h) return 22;
  if (fd < 0 || target < 0) return 9;
  actions *a = *h;
  if (a->count == a->capacity) {
    if (a->capacity >= 65536) return 12;
    void *next;
    int result = allocate_spawn(&next, action_size(2 * a->capacity));
    if (result) return result;
    cpy(next, a, action_size(a->capacity));
    actions *grown = next;
    grown->capacity *= 2;
    result = posix_spawn_file_actions_destroy(h);
    if (result) {
      posix_spawn_file_actions_destroy(&next);
      return result;
    }
    *h = a = grown;
  }
  spawn_action *item = &a->items[a->count++];
  item->kind = kind;
  item->fd = fd;
  item->target = target;
  return 0;
}

int posix_spawn_file_actions_addclose(void **h, int fd) { return append_action(h, 1, fd, 0); }
int posix_spawn_file_actions_adddup2(void **h, int fd, int to) { return append_action(h, 2, fd, to); }
int posix_spawn_file_actions_addinherit_np(void **h, int fd) { return append_action(h, 3, fd, 0); }

int posix_spawn(int *pid, const char *path, void *const *files, void *const *attr,
                char **argv, char **envp) {
  u64 desc[18];
  for (int i = 0; i < 18; ++i) desc[i] = 0;
  if (attr && *attr) {
    desc[0] = sizeof(spawn_attr);
    desc[1] = (u64)*attr;
  }
  if (files && *files && ((actions *)*files)->count) {
    desc[2] = action_size(((actions *)*files)->count);
    desc[3] = (u64)*files;
  }
  int *err = __error(), saved = *err;
  int result = __posix_spawn(pid, path, (attr || files) ? desc : 0, argv, envp);
  if (result == -1) result = *err;
  *err = saved;
  return result;
}
