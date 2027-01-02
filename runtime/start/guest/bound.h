/* Original C05 fixed-closure library handles. The single launch thread
 * can borrow an already mapped dylib without running its initializers again. */
static u32 opens[MAX_IMAGES];

// C05 has one startup thread. Keep only static messages, never pointers
// into caller-owned paths, symbol names or transient stack storage.
static const char *pending_error;

static const char *take_bound_error(void) {
  const char *message = pending_error;
  pending_error = 0;
  return message;
}

static void *open_bound(const char *path, int mode, void *caller) {
  (void)caller;
  pending_error = "dlopen: image unavailable or invalid mode";
  // Darwin LAZY or NOW, optionally GLOBAL and/or NOLOAD. All binds are eager.
  if (!path || (mode & ~0x1b) || ((mode & 3) != 1 && (mode & 3) != 2))
    return 0;
  for (u32 i = 1; i < bound_count; ++i) {
    if (matches(path, image_files[i].path) && opens[i] != ~0u) {
      pending_error = 0;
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
  u32 i = handle_index(handle);
  if (!i) {
    pending_error = "dlclose: invalid handle";
    return -1;
  }
  pending_error = 0;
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

static void *image_symbol(u32 i, const char *name) {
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

static void *find_bound_symbol(void *handle, const char *name) {
  if (!name || !*name) return 0;
  if (handle == (void *)-2) {
    // Darwin RTLD_DEFAULT. The sealed closure contains the main program
    // first, followed by its launch dylibs. Borrow counts never unload them.
    for (u32 i = 0; i < bound_count; ++i) {
      void *address = image_symbol(i, name);
      if (address) return address;
    }
    return 0;
  }
  u32 i = handle_index(handle);
  return i ? image_symbol(i, name) : 0;
}

static void *symbol_bound(void *handle, const char *name, void *caller) {
  (void)caller;
  void *address = find_bound_symbol(handle, name);
  pending_error = address ? 0 : "dlsym: symbol unavailable or invalid handle";
  return address;
}
