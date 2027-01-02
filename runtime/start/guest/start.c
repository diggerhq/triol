/* C05 user-mode startup (guest interpreter). Original code, Apache-2.0.
 *
 * Reads the v0 loader handoff (README "Handoff v0"), checks the argument block and the
 * read-only guest image store, runs initializers in plan order with
 * (argc, argv, envp, apple, vars), calls main(argc, argv, envp, apple) and passes its
 * return value to exit. Runs at EL0 only and makes no call to the kernel other than exit.
 * Built with -mgeneral-regs-only -ffixed-x18: it never touches FP/SIMD state or x18.
 * It holds no pointer in data, so the image needs no fixups at any slide. */
typedef unsigned long u64;
typedef unsigned int u32;
typedef unsigned short u16;
typedef unsigned char u8;

#define H_MAGIC 0x30485354u /* "TSH0" */
#define S_MAGIC 0x30545354u /* "TST0" */
#ifdef C05_WIDE
#define MAX_INIT 320u
#define FLAG_WIDE 16u
#else
#define MAX_INIT 64u
#define FLAG_WIDE 0u
#endif
#define MAX_IMAGES 160u
#define MAX_ARGS 256u
#define MAX_ENV 256u
#define MAX_APPLE 16u
#define MAX_STORE (MAX_IMAGES + 1u)
#define KIND_EXEC 1u
#define KIND_DYLIB 2u
#define KIND_INTERP 3u
#define FLAG_EXIT_PC 1u
#define FLAG_TLV 2u
#include "../../tlv/guest/tlv.h"

void tstart_raw_exit(u64 status) __attribute__((noreturn));
int tstart_call_main(int, char **, char **, char **, u64 main_pc);

static u32 rd32(const u8 *p) { return (u32)p[0] | (u32)p[1] << 8 | (u32)p[2] << 16 | (u32)p[3] << 24; }
static u16 rd16(const u8 *p) { return (u16)(p[0] | p[1] << 8); }
static u64 rd64(const u8 *p) { return (u64)rd32(p) | (u64)rd32(p + 4) << 32; }

static void fail(u64 why) __attribute__((noreturn));
static void fail(u64 why) { tstart_raw_exit(100 + why); }

/* Offset and length inside a region of `size` bytes, with no wrap. */
static int inside(u64 off, u64 len, u64 size) { return off <= size && len <= size - off; }

static int same(const u8 *a, const u8 *b, u64 n) {
  for (u64 i = 0; i < n; i++)
    if (a[i] != b[i]) return 0;
  return 1;
}

/* Exact-path lookup in the read-only store. Returns the entry or 0. */
static const u8 *store_find(const u8 *st, u64 st_size, const u8 *path, u64 plen, u32 *kind,
                            const u8 **data, u64 *dlen) {
  if (st_size < 16 || rd32(st) != S_MAGIC || rd32(st + 4) != 0) return 0;
  u32 n = rd32(st + 8);
  u64 total = rd32(st + 12);
  if (n > MAX_STORE || total > st_size || !inside(16, (u64)n * 32, total)) return 0;
  for (u32 i = 0; i < n; i++) {
    const u8 *e = st + 16 + (u64)i * 32;
    u64 po = rd32(e), pl = rd32(e + 4), dof = rd64(e + 16), dl = rd64(e + 24);
    if (!inside(po, pl, total) || !inside(dof, dl, total)) return 0;
    if (pl == plen && same(st + po, path, plen)) {
      *kind = rd32(e + 8);
      *data = st + dof;
      *dlen = dl;
      return e;
    }
  }
  return 0;
}

/* Tirol v0 program variables, passed to initializers as the fifth argument. */
struct tvars {
  const void *mh;
  int *argc;
  char ***argv;
  char ***envp;
  const char **progname;
};

typedef void (*init_fn)(int, char **, char **, char **, const struct tvars *);
typedef void (*exit_fn)(int);

void tstart_unregistered(void) __attribute__((noreturn));

static void register_images(const u8 *h, u64 total, u32 nimg) {
  u64 off = rd64(h + 120);
  if (off < 128 || !inside(off, 8, total)) fail(1);
  u64 n = rd64(h + off);
  if (!n || n > nimg || !inside(off + 8, n * 56, total)) fail(1);
  for (u64 i = 0; i < n; i++) {
    const u8 *p = h + off + 8 + i * 56;
    __typeof__(&tirol_tlv_register) reg = (__typeof__(&tirol_tlv_register))rd64(p);
    if (!reg || reg((const void *)rd64(p + 8), rd64(p + 16), rd64(p + 24),
                    rd64(p + 32), (struct tlv_descriptor *)rd64(p + 40), rd64(p + 48)) < 0)
      tstart_unregistered();
  }
}

#ifdef C05_LOOKUP
#define FLAG_LOOKUP 4u
#define FLAG_VARS 8u
#include "lookup.h"
#else
#define FLAG_LOOKUP 0u
#define FLAG_VARS 0u
#endif

/* Called only after validating the header, initializer range and image count. */
static void initialize(const u8 *h, char **apple, const struct tvars *vars) {
  u64 init_off = rd64(h + 104);
  u32 flags = rd32(h + 12), ninit = rd32(h + 80);
  char **argv = *vars->argv, **envp = *vars->envp;
  if (flags & FLAG_TLV) register_images(h, rd32(h + 8), rd32(h + 84));
  for (u32 i = 0; i < ninit; i++) {
#ifdef C05_LOOKUP
    if (flags & FLAG_LOOKUP) before_constructor(i);
#endif
    init_fn f = (init_fn)rd64(h + init_off + (u64)i * 8);
    f(*vars->argc, argv, envp, apple, vars);
  }
}

void tstart_c(const u8 *h, u64 *block) __attribute__((noreturn));
void tstart_c(const u8 *h, u64 *block) {
  /* 1. Handoff header. */
  if (rd32(h) != H_MAGIC) fail(1);
  if (rd16(h + 4) != 0 || rd16(h + 6) != 128) fail(1);
  u64 total = rd32(h + 8);
  u64 page = rd64(h + 16);
  if (total < 128 || page == 0 || total > page) fail(1);
  u32 flags = rd32(h + 12);
  u64 main_mh = rd64(h + 24), entry = rd64(h + 32), interp_mh = rd64(h + 40);
  u64 exit_pc = rd64(h + 48), store_va = rd64(h + 56), store_size = rd64(h + 64);
  u64 sp_block = rd64(h + 72);
  u32 ninit = rd32(h + 80), nimg = rd32(h + 84);
  u64 mpo = rd32(h + 88), mpl = rd32(h + 92), ipo = rd32(h + 96), ipl = rd32(h + 100);
  u64 init_off = rd64(h + 104), img_off = rd64(h + 112);
  if (flags & ~(FLAG_EXIT_PC | FLAG_TLV | FLAG_LOOKUP | FLAG_VARS | FLAG_WIDE)) fail(1);
#ifdef C05_WIDE
  if (!(flags & FLAG_WIDE) || page != 16384 || total > page - 8) fail(1);
#endif
  if ((flags & FLAG_VARS) && !(flags & FLAG_LOOKUP)) fail(1);
  if ((flags & FLAG_EXIT_PC) != (exit_pc != 0)) fail(1);
  if (ninit > MAX_INIT || nimg == 0 || nimg > MAX_IMAGES) fail(1);
  if (!inside(init_off, (u64)ninit * 8, total) || !inside(img_off, (u64)nimg * 16, total)) fail(1);
  if (!inside(mpo, mpl, total) || !inside(ipo, ipl, total)) fail(1);
  if (sp_block != (u64)block || (sp_block & 15)) fail(1);
  if (rd64(h + img_off) != main_mh) fail(1);

  /* 2. Argument block: argc, argv[argc] == 0, envp terminated, apple terminated. */
  u64 argc = block[0];
  if (argc == 0 || argc > MAX_ARGS) fail(2);
  char **argv = (char **)(block + 1);
  if (argv[argc] != 0) fail(2);
  char **envp = argv + argc + 1;
  u64 ne = 0;
  while (envp[ne] != 0)
    if (++ne > MAX_ENV) fail(2);
  char **apple = envp + ne + 1;
  u64 na = 0;
  while (apple[na] != 0)
    if (++na > MAX_APPLE) fail(2);

  /* 3. Read-only store: the main image and this interpreter must be the store's bytes. */
  const u8 *st = (const u8 *)store_va;
  u32 kind;
  const u8 *data;
  u64 dlen;
  if (!store_find(st, store_size, h + mpo, mpl, &kind, &data, &dlen)) fail(3);
  if (kind != KIND_EXEC || dlen < 32 || !same(data, (const u8 *)main_mh, 32)) fail(3);
  if (!store_find(st, store_size, h + ipo, ipl, &kind, &data, &dlen)) fail(4);
  if (kind != KIND_INTERP || dlen < 32 || !same(data, (const u8 *)interp_mh, 32)) fail(4);

  /* 4. Runtime initialization, dependencies first (plan order), then main, then exit. */
  int iargc = (int)argc;
  char **iargv = argv, **ienvp = envp;
  const char *prog = argv[0];
  struct tvars vars = {(const void *)main_mh, &iargc, &iargv, &ienvp, &prog};
#ifdef C05_LOOKUP
  if (flags & FLAG_LOOKUP) install_lookup(h, total, ipo + ipl, img_off, nimg, &vars);
#endif
  initialize(h, apple, &vars);
#ifdef C05_LOOKUP
  if (flags & FLAG_LOOKUP) {
    before_constructor(rd32(h + 80));
    list.initialized = 1;
  }
#endif
  int r = tstart_call_main(iargc, argv, envp, apple, entry);
  if (exit_pc) ((exit_fn)exit_pc)(r);
  tstart_raw_exit((u64)(unsigned)r);
}
