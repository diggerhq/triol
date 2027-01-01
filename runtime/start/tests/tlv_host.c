/* Run the guest dispatch loop on the actual C05 handoff, substituting native
 * callbacks for guest code addresses. Original test, Apache-2.0. */
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "../guest/start.c"

static unsigned calls, inits;
static u64 expected[2][2];

long tirol_tlv_register(const void *init, u64 bytes, u64 size, u64 align,
                        struct tlv_descriptor *descs, u64 count) {
  assert(!inits && calls < 2);
  assert((u64)init == expected[calls][0] && bytes == 4 && size == 8 && align == 2);
  assert((u64)descs == expected[calls][1] && count == 2);
  return TLV_KEY_FIRST + calls++;
}

static void constructor(int argc, char **argv, char **env, char **apple, const struct tvars *v) {
  assert(calls == 2);
  inits++;
}

void tstart_raw_exit(u64 status) { abort(); }
void tstart_unregistered(void) { abort(); }
int tstart_call_main(int argc, char **argv, char **env, char **apple, u64 pc) { abort(); }

int main(int argc, char **argv) {
  u8 h[16384];
  assert(argc == 6 && fread(h, 1, sizeof h, stdin) == sizeof h);
  assert(rd32(h + 80) == 2 && rd64(h + 120) <= sizeof h - 120);
  u8 *table = h + rd64(h + 120);
  assert(rd64(table) == 2 && rd64(h + 104) <= sizeof h - 16);
  for (unsigned i = 0; i < 2; i++) {
    expected[i][0] = strtoul(argv[2 + 2*i], NULL, 0);
    expected[i][1] = strtoul(argv[3 + 2*i], NULL, 0);
    u8 *pc = table + 8 + i * 56;
    assert(rd64(pc) == strtoul(argv[1], NULL, 0));
    u64 reg = (u64)tirol_tlv_register, ctor = (u64)constructor;
    memcpy(pc, &reg, 8);
    memcpy(h + rd64(h + 104) + i * 8, &ctor, 8);
  }
  char **env = NULL;
  struct tvars vars = {NULL, &argc, &argv, &env, NULL};
  initialize(h, NULL, &vars);
  assert(calls == 2 && inits == 2);
}
