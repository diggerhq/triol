/* Original C05 fixed-closure library handles. The single launch thread
 * can borrow an already mapped dylib without running its initializers again. */
static u32 opens[MAX_IMAGES];

static void *open_bound(const char *path, int mode, void *caller) {
  (void)caller;
  // Darwin LAZY or NOW, optionally GLOBAL and/or NOLOAD. All binds are eager.
  if (!path || (mode & ~0x1b) || ((mode & 3) != 1 && (mode & 3) != 2))
    return 0;
  for (u32 i = 1; i < bound_count; ++i) {
    if (matches(path, image_files[i].path) && opens[i] != ~0u) {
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
  if (!i) return -1;
  --opens[i];
  return 0;
}

// Read one bounded Mach-O ULEB. Refuse overflow and unterminated values.
static int export_number(const u8 *data, u64 end, u64 *pos, u64 *out) {
  *out = 0;
  for (u32 shift = 0; shift < 64 && *pos < end; shift += 7) {
    u8 b = data[(*pos)++];
    if (shift == 63 && b > 1) return 0;
    *out |= (u64)(b & 127) << shift;
    if (!(b & 128)) return 1;
  }
  return 0;
}

// The planner validated the whole trie. Follow just the exact C spelling
// (one implicit Mach-O underscore), consuming a nonempty edge each step.
static void *direct_export(u32 i, const u8 *trie, u64 size, const char *name) {
  u64 pos = 0;
  u32 used = 0;
  while (pos < size) {
    u64 terminal;
    if (!export_number(trie, size, &pos, &terminal) || !inside(pos, terminal, size))
      return 0;
    if (used && !name[used - 1]) {
      u64 flags, offset, end = pos + terminal;
      if (!export_number(trie, end, &pos, &flags) || flags != 0 ||
          !export_number(trie, end, &pos, &offset) || pos != end)
        return 0;
      u64 header = rd64(bound_images + 16 * i);
      if (offset > ~0ul - header) return 0;
      void *address = (void *)(header + offset);
      return segment_path(address, 1, 0) == image_files[i].path ? address : 0;
    }
    pos += terminal;
    if (pos >= size) return 0;
    u8 children = trie[pos++];
    int found = 0;
    for (u32 child = 0; child < children; ++child) {
      u32 cursor = used;
      int match = 1;
      if (pos >= size || !trie[pos]) return 0;
      while (pos < size && trie[pos]) {
        if (match) {
          u8 c = cursor ? (u8)name[cursor - 1] : '_';
          if (trie[pos] != c) match = 0;
          if (++cursor > 1024) return 0;
        }
        ++pos;
      }
      if (pos >= size) return 0;
      ++pos;
      u64 next;
      if (!export_number(trie, size, &pos, &next) || next >= size) return 0;
      if (match) {
        pos = next;
        used = cursor;
        found = 1;
        break;
      }
    }
    if (!found) return 0;
  }
  return 0;
}

static void *symbol_bound(void *handle, const char *name, void *caller) {
  (void)caller;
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
