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
// (one implicit Mach-O underscore), allowing one final empty edge for ld64.
static int export_offset(const u8 *trie, u64 size, const char *name, u64 *result) {
  u64 pos = 0;
  u32 used = 0;
  while (pos < size) {
    u64 terminal;
    if (!export_number(trie, size, &pos, &terminal) || terminal > size - pos)
      return 0;
    int complete = used && !name[used - 1];
    if (complete && terminal) {
      u64 flags, offset, end = pos + terminal;
      if (!export_number(trie, end, &pos, &flags) || flags != 0 ||
          !export_number(trie, end, &pos, &offset) || pos != end)
        return 0;
      *result = offset;
      return 1;
    }
    pos += terminal;
    if (pos >= size) return 0;
    u8 children = trie[pos++];
    int found = 0;
    for (u32 child = 0; child < children; ++child) {
      u32 cursor = used;
      int match = 1;
      if (pos >= size) return 0;
      int empty = !trie[pos];
      if (empty && (!complete || children < 2 || child + 1 != children)) return 0;
      while (pos < size && trie[pos]) {
        if (match) {
          u8 c = cursor ? (u8)name[cursor - 1] : '_';
          if (trie[pos] != c) match = 0;
          else if (++cursor > 1024) return 0;
        }
        ++pos;
      }
      if (pos >= size) return 0;
      ++pos;
      u64 next;
      if (!export_number(trie, size, &pos, &next) || !next || next >= size) return 0;
      if (match) {
        if (empty) {
          // A12 allows the prefix to end at a terminal child only.
          u64 at = next, bytes;
          if (!export_number(trie, size, &at, &bytes) || !bytes) return 0;
        }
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
