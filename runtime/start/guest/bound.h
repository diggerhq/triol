/* Original C05 fixed-closure library handles. Threads borrow mapped
 * dylibs without running their initializers again. */
static u32 opens[MAX_IMAGES];

// C05 runs the launch thread and at most one cooperative peer. Identify
// main without a trap (plain startup has no worker syscalls). A detached
// peer may reuse a predecessor's TSD address, but has a fresh F03 tid.
static u64 launch_tsd, peer_tid;
static const char *launch_error, *peer_error;

static u64 current_tsd(void) {
  u64 tsd;
  __asm__ volatile("mrs %0, tpidrro_el0" : "=r"(tsd));
  return tsd;
}

static const char **error_slot(void) {
  if (current_tsd() == launch_tsd) return &launch_error;
  register u64 tid __asm__("x0");
  register u64 nr __asm__("x16") = 372; // thread_selfid
  __asm__ volatile("svc #0x80" : "=r"(tid) : "r"(nr) : "x1", "cc", "memory");
  if (tid != peer_tid) {
    peer_tid = tid;
    peer_error = 0;
  }
  return &peer_error;
}

static const char *take_bound_error(void) {
  const char **error = error_slot();
  const char *message = *error;
  *error = 0;
  return message;
}

static void *open_bound(const char *path, int mode, void *caller) {
  const char **error = error_slot();
  (void)caller;
  *error = "dlopen: image unavailable or invalid mode";
  // Darwin LAZY or NOW, optionally GLOBAL and/or NOLOAD. All binds are eager.
  if (!path || (mode & ~0x1b) || ((mode & 3) != 1 && (mode & 3) != 2))
    return 0;
  for (u32 i = 1; i < bound_count; ++i) {
    if (matches(path, image_files[i].path) && opens[i] != ~0u) {
      *error = 0;
      ++opens[i];
      return &opens[i];
    }
  }
  return 0;
}

static u32 handle_index(void *handle) {
  for (u32 i = 1; i < bound_count; ++i)
    if (handle == &opens[i] && opens[i]) return i;
  return 0;
}

static int close_bound(void *handle) {
  const char **error = error_slot();
  u32 i = handle_index(handle);
  if (!i) {
    *error = "dlclose: invalid handle";
    return -1;
  }
  *error = 0;
  --opens[i];
  return 0;
}

#include "export.h"

static void *direct_export(u32 i, const u8 *trie, u64 size, const char *name) {
  u64 offset;
  if (!export_offset(trie, size, name, &offset)) return 0;
  u64 header = rd64(bound_images + 16 * i);
  if (offset > ~0ul - header) return 0;
  void *address = (void *)(header + offset);
  return segment_path(address, 1, 0) == image_files[i].path ? address : 0;
}

static void *find_bound_symbol(void *handle, const char *name) {
  u32 i = handle_index(handle);
  if (!i || !name || !*name) return 0;
  const u8 *file = image_files[i].data;
  u64 length = image_files[i].length;
  u64 end = 32ul + rd32(file + 20), at = 32;
  if (end > length) return 0;
  for (u32 n = rd32(file + 16); n; --n) {
    if (!inside(at, 8, end)) return 0;
    const u8 *cmd = file + at;
    u32 kind = rd32(cmd), size = rd32(cmd + 4);
    if (size < 8 || !inside(at, size, end)) return 0;
    // LC_DYLD_EXPORTS_TRIE or the export pair in LC_DYLD_INFO[_ONLY].
    u32 pair = kind == 0x80000033u ? 8 : (kind == 0x22 || kind == 0x80000022u) ? 40 : 0;
    if (pair && size >= pair + 8) {
      u64 off = rd32(cmd + pair), bytes = rd32(cmd + pair + 4);
      if (!inside(off, bytes, length)) return 0;
      if (bytes) return direct_export(i, file + off, bytes, name);
    }
    at += size;
  }
  return 0;
}

static void *symbol_bound(void *handle, const char *name, void *caller) {
  const char **error = error_slot();
  (void)caller;
  void *address = find_bound_symbol(handle, name);
  *error = address ? 0 : "dlsym: symbol unavailable or invalid handle";
  return address;
}
