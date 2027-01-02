// Exercise the planner's ld64 prefix vector independently of the host linker's encoding.
typedef unsigned long long u64;
typedef unsigned int u32;
typedef unsigned char u8;
#include "../guest/export.h"

int main(void) {
  u8 t[] = {0, 1, '_', 'a', 0, 6, 0, 2, 'b', 0, 13, 0, 17, 2, 0, 2, 0, 2, 0, 1, 0};
  u64 off;
  if (!export_offset(t, sizeof t, "ab", &off) || off != 2) return 1;
  if (!export_offset(t, sizeof t, "a", &off) || off != 1) return 2;
  if (export_offset(t, sizeof t, "ac", &off)) return 3;
  if (export_offset(t, 19, "a", &off)) return 4;
  t[18] = 4; // weak definition
  if (export_offset(t, sizeof t, "a", &off)) return 5;
  t[18] = 0;
  t[12] = 6; // empty edge back to a nonterminal
  if (export_offset(t, sizeof t, "a", &off)) return 6;
  t[12] = 17;
  t[8] = 0; // empty edge before the final child
  if (export_offset(t, sizeof t, "a", &off)) return 7;
  return 0;
}
