/* Original, fixed-closure EL0 implementation of the legacy lookup interface.
 * LP64 dyld_all_image_infos v16 offsets. No shared cache or dynamic loading. */
#define TIROL_DYLD_NAMES_ONLY
#include "../../objc/port/include/mach-o/dyld_priv.h"
#undef TIROL_DYLD_NAMES_ONLY

struct image_info {
  const void *header;
  const char *path;
  u64 modified;
};
struct image_list {
  u32 version, count;
  const struct image_info *images;
  void *notify;
  u8 detached, initialized;
  const void *interpreter;
  void *jit;
  const char *version_string;
  u64 reserved_a[6];
  const struct image_list *self;
  u64 initial_count;
  u64 reserved_b[9];
  const char *interpreter_path;
  u64 reserved_c[15];
  u32 platform;
};
_Static_assert(__builtin_offsetof(struct image_list, platform) == 320, "platform offset");
static struct image_info records[MAX_IMAGES];
_Static_assert(sizeof(struct image_list) == 328, "TASK_DYLD_INFO size");
extern struct image_list list __attribute__((visibility("hidden")));
__asm__(".zerofill __DATA,__all_image_info,_list,328,3");

static const struct image_list *all_images(void) { return &list; }

/* The store-only resolver never permits DYLD_* path overrides. Publish
 * this policy only after verifying the entire launch list against TST0. */
static _Bool store_only;
static _Bool process_is_restricted(void) { return store_only; }

/* All planned images are already bound. No later loads occur in this
 * profile. Iterate the read-only handoff with a cursor per registration
 * so a callback can synchronously register another observer. */
static const u8 *bound_images;
static u32 bound_count;
static struct {
  const u8 *data;
  u64 length;
  const char *path;
} image_files[MAX_IMAGES];

// Enumerate only the validated program closure, in handoff order.
static u32 image_count(void) { return bound_count; }

static const char *image_name(u32 index) {
  return index < bound_count ? image_files[index].path : 0;
}

// Every program image stays loaded. C05 never grants write access to
// originally read-only pages. Consult the immutable TST0 load commands,
// not the caller's pointer or the public image list.
static const char *segment_path(const void *address, u64 length, _Bool immutable_only) {
  u64 start = (u64)address;
  if (!start || !length || length > ~0ul - start)
    return 0;
  for (u32 i = 0; i < bound_count; ++i) {
    u64 slide = rd64(bound_images + 16 * i + 8);
    if (start < slide) continue;
    u64 va = start - slide;
    const u8 *file = image_files[i].data;
    // install_lookup already verified the 32-byte Mach-O header.
    u64 end = 32ul + rd32(file + 20);
    if (end > image_files[i].length) return 0;
    u64 at = 32;
    for (u32 n = rd32(file + 16); n; --n) {
      if (!inside(at, 8, end)) return 0;
      const u8 *cmd = file + at;
      u32 size = rd32(cmd + 4);
      if (size < 8 || !inside(at, size, end)) return 0;
      if (rd32(cmd) == 0x19) { // LC_SEGMENT_64
        if (size < 72) return 0;
        u64 base = rd64(cmd + 24);
        u32 prot = rd32(cmd + 60);
        if (prot && va >= base && inside(va - base, length, rd64(cmd + 32))) {
          if (immutable_only && (prot & 3) != 1) return 0;
          return image_files[i].path;
        }
      }
      at += size;
    }
  }
  return 0;
}

static _Bool memory_immutable(const void *address, u64 length) {
  return segment_path(address, length, 1) != 0;
}

static const char *image_path_containing_address(const void *address) {
  return segment_path(address, 1, 0);
}

// Keep the original read-only launch path separate from the public image
// records and writable argument vector. The handoff size is a u32.
static const char *executable_path;
static u32 executable_size;

static int get_executable_path(char *buffer, u32 *capacity) {
  if (!capacity) return -1;
  if (!buffer || *capacity < executable_size) {
    *capacity = executable_size;
    return -1;
  }
  for (u32 i = 0; i < executable_size; ++i)
    buffer[i] = executable_path[i];
  return 0;
}

// LP64 Dl_info for the exact Mach header case. No symbol search or
// dereference of the caller's candidate address is needed.
struct address_info {
  const char *path;
  const void *base;
  const char *symbol;
  const void *address;
};
_Static_assert(sizeof(struct address_info) == 32, "Dl_info size");

static int header_address(const void *address, struct address_info *out) {
  if (!out || !address)
    return 0;
  for (unsigned i = 0; i < bound_count; ++i) {
    if ((u64)address != rd64(bound_images + i * 16))
      continue;
    out->path = records[i].path;
    out->base = address;
    out->symbol = "__dso_handle";
    out->address = address;
    return 1;
  }
  return 0;
}

typedef void (*image_observer)(const void *, long);
enum image_event { IMAGE_ADDED, IMAGE_REMOVED };

static void register_observer(enum image_event event, image_observer notify) {
  // Only a verified, immutable launch can discard the subscription after
  // replay. Removal is prospective only. The interpreter has no dlclose.
  if (!store_only || !bound_images || !bound_count)
    fail(1);
  const u8 *table = bound_images;
  u32 count = event == IMAGE_ADDED ? bound_count : 0;
  for (u32 i = 0; i < count; ++i) {
    const u8 *image = table + 16 * i;
    notify((const void *)rd64(image), (long)rd64(image + 8));
  }
}

static void register_add_image(image_observer notify) {
  register_observer(IMAGE_ADDED, notify);
}

static void register_remove_image(image_observer notify) {
  register_observer(IMAGE_REMOVED, notify);
}

/* TST0 maps individual files. Without a cache the ABI leaves length untouched. */
static const void *shared_cache_range(__SIZE_TYPE__ *length) {
  (void)length;
  return 0;
}

// An override replaces an image present in a shared cache. TST0 has no
// such images, even when the environment names alternate library paths.
static _Bool shared_cache_overridden(void) { return 0; }

typedef void (*objc_event)(const char *, const void *);
static objc_event objc_init;
static const u8 *events;
static unsigned event_count, ready_count, completed_constructors;

#ifdef C05_WIDE
#define EVENT_SIZE 5u
#define previous_end(i) event_end((i) - 1)
static unsigned event_start(unsigned i) { return rd16(events + EVENT_SIZE * i + 1); }
static unsigned event_end(unsigned i) { return rd16(events + EVENT_SIZE * i + 3); }
#else
#define EVENT_SIZE 3
#define previous_end(i) events[3 * (i) - 1]
#define event_start(i) events[3 * (i) + 1]
#define event_end(i) events[3 * (i) + 2]
#endif

static void notify_init(unsigned i) {
  const struct image_info *image = &records[events[EVENT_SIZE * i]];
  objc_init(image->path, image->header);
}

static void before_constructor(unsigned index) {
  completed_constructors = index;
  while (ready_count < event_count && event_start(ready_count) == index) {
    unsigned i = ready_count++;
    if (objc_init)
      notify_init(i);
  }
}

static void objc_register(void (*mapped)(unsigned, const char **, const void **),
                          objc_event init, objc_event unmapped) {
  (void)unmapped; // No image can leave this fixed closure.
  objc_init = init;
  if (mapped && event_count) {
    const char *paths[MAX_IMAGES];
    const void *headers[MAX_IMAGES];
    for (unsigned i = 0; i < event_count; ++i) {
      const struct image_info *image = &records[events[EVENT_SIZE * i]];
      paths[i] = image->path;
      headers[i] = image->header;
    }
    mapped(event_count, paths, headers);
  }
  if (init)
    for (unsigned i = 0; i < ready_count; ++i) {
      // Registration from an active constructor cannot replay its own image.
      if (event_end(i) <= completed_constructors)
        notify_init(i);
    }
}

static int matches(const char *name, const char *key) {
  while (*key && *key == *name) {
    key++;
    name++;
  }
  return !*key && !*name;
}

/* The fixed image set has no per-image locks. Remember only the name
 * of the thread entering fork, without retaining extra send rights. */
static volatile u32 forking_thread;

static u32 port_trap(long selector, u32 task, u32 name) {
  register u64 x0 __asm__("x0") = task;
  register u64 x1 __asm__("x1") = name;
  register long x16 __asm__("x16") = selector;
  __asm__ volatile("svc #0x80" : "+r"(x0), "+r"(x1) : "r"(x16) : "cc", "memory");
  return (u32)x0;
}

static void fork_prepare(void) {
  u32 task = port_trap(-28, 0, 0);
  if (!task) fail(8);
  u32 thread = port_trap(-27, 0, 0);
  u32 error = thread ? port_trap(-18, task, thread) : 1;
  if (port_trap(-18, task, task) || error) fail(8);
  forking_thread = thread;
}

/* This fixed closure has no loader locks or cached task right. Only
 * the inherited pre-fork thread name needs to be discarded. */
static void fork_child(void) {
  forking_thread = 0;
}

#include "bound.h"

static int lookup(const char *name, void **result) {
  if (!result)
    return 0;
  *result = 0;
  if (!name)
    return 0;
  if (matches(name, "__dyld_get_all_image_infos"))
    *result = (void *)all_images;
  else if (matches(name, "__dyld_image_count"))
    *result = (void *)image_count;
  else if (matches(name, "__dyld_get_image_name"))
    *result = (void *)image_name;
  else if (matches(name, "__dyld_darling_fork_prepare"))
    *result = (void *)fork_prepare;
  else if (matches(name, "__dyld_fork_child"))
    *result = (void *)fork_child;
  else if (matches(name, "__dyld__NSGetExecutablePath"))
    *result = (void *)get_executable_path;
  else if (matches(name, "__dyld_is_memory_immutable"))
    *result = (void *)memory_immutable;
  else if (matches(name, "__dyld_image_path_containing_address"))
    *result = (void *)image_path_containing_address;
  else if (matches(name, "__dyld_dlopen_internal"))
    *result = (void *)open_bound;
  else if (matches(name, "__dyld_dlsym_internal"))
    *result = (void *)symbol_bound;
  else if (matches(name, "__dyld_dlerror"))
    *result = (void *)take_bound_error;
  else if (matches(name, "__dyld_dlclose"))
    *result = (void *)close_bound;
  else if (matches(name, "__dyld_dladdr"))
    *result = (void *)header_address;
  else if (matches(name, "__dyld_process_is_restricted"))
    *result = (void *)process_is_restricted;
  else if (matches(name, "__dyld_register_func_for_add_image"))
    *result = (void *)register_add_image;
  else if (matches(name, "__dyld_register_func_for_remove_image"))
    *result = (void *)register_remove_image;
  else if (matches(name, "__dyld_get_shared_cache_range"))
    *result = (void *)shared_cache_range;
  else if (matches(name, TIROL_DYLD_CACHE_OVERRIDE_LOOKUP))
    *result = (void *)shared_cache_overridden;
  else if (matches(name, "__dyld_objc_notify_register"))
    *result = (void *)objc_register;
  return *result != 0;
}

static void install_lookup(const u8 *h, u64 end, u64 at, u64 img_off, u32 count, struct tvars *vars) {
  if (!inside(at, 13, end) || h[at] != 0)
    fail(1);
  u64 slot = rd64(h + at + 1);
  list.platform = rd32(h + at + 9);
  at += 13;
  const u8 *globals = 0;
  if (rd32(h + 12) & FLAG_VARS) {
    if (!inside(at, 32, end)) fail(1);
    globals = h + at;
    at += 32;
    for (unsigned i = 0; i < 4; i++) {
      u64 va = rd64(globals + 8*i);
      if (!va || (va & (i ? 7 : 3))) fail(1);
    }
  }
  if (at >= end || h[at] > count)
    fail(1);
  event_count = h[at++];
  if (!inside(at, EVENT_SIZE * event_count, end))
    fail(1);
  events = h + at;
  // Image indices can exceed the width of a single machine word.
  u8 seen[MAX_IMAGES] = {0};
  for (unsigned i = 0; i < event_count; ++i) {
    unsigned image = events[EVENT_SIZE * i], pos = event_start(i);
    if (image >= count || seen[image] || pos > event_end(i) ||
        event_end(i) > rd32(h + 80) ||
        (i && pos < previous_end(i)))
      fail(1);
    seen[image] = 1;
  }
  at += EVENT_SIZE * event_count;
  if (!slot || (slot & 7) || !list.platform)
    fail(1);
  list.version = 16;
  list.count = count;
  list.initial_count = count;
  list.images = records;
  list.detached = 1;
  list.self = &list;
  list.interpreter = (const void *)rd64(h + 40);
  list.interpreter_path = (const char *)(h + rd32(h + 96));
  list.version_string = "Tirol C05";
  for (u32 i = 0; i < count; ++i) {
    if (at >= end || h[at] != '/')
      fail(1);
    u64 start = at;
    records[i].header = (const void *)rd64(h + img_off + i * 16);
    records[i].path = (const char *)(h + at);
    while (at < end && h[at])
      at++;
    if (at == end)
      fail(1);
    u32 kind;
    const u8 *data;
    u64 len;
    if (!store_find((const u8 *)rd64(h + 56), rd64(h + 64), h + start, at - start,
                    &kind, &data, &len) || kind != (i ? KIND_DYLIB : KIND_EXEC) ||
        len < 32 || !same(data, records[i].header, 32))
      fail(3);
    image_files[i].data = data;
    image_files[i].length = len;
    image_files[i].path = records[i].path;
    if (i == 0) {
      executable_path = records[i].path;
      executable_size = (u32)(at - start + 1);
    }
    at++;
  }
  if (at != end || *(volatile u64 *)slot)
    fail(1);
  bound_images = h + img_off;
  bound_count = count;
  store_only = 1;
  if (globals) {
    struct tvars live = {vars->mh, (int *)rd64(globals), (char ***)rd64(globals + 8),
                         (char ***)rd64(globals + 16), (const char **)rd64(globals + 24)};
    const char *name = *vars->progname;
    for (const char *p = name; *p; p++)
      if (*p == '/') name = p + 1;
    *live.argc = *vars->argc;
    *live.argv = *vars->argv;
    *live.envp = *vars->envp;
    *live.progname = name;
    *vars = live;
  }
  *(volatile u64 *)slot = (u64)lookup;
}
