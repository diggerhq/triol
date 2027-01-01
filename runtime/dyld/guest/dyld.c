/* L02 guest dyld (/usr/lib/dyld, also serving /usr/lib/system/libdyld.dylib).
 * Original code, Apache-2.0. Written from public Mach-O format facts (see PROVENANCE.json).
 *
 * Runs at EL0. The kernel maps only this image, the read-only guest store (TST0, the C05
 * format), the stack and the handoff page (TDH0, README). Everything else happens here:
 * the main executable and its dependency closure are mapped from the store with
 * mmap/mprotect, fixed up (chained fixups or classic opcodes), interposed, announced to
 * notifiers, initialized bottom-up, and then main runs and its result goes to exit().
 * After launch the same code serves dlopen/dlsym/dlclose and the _dyld_* queries.
 *
 * Built with -mgeneral-regs-only -ffixed-x18 and no libc. The image holds no pointer in
 * initialized data, so it needs no fixups at any slide (build.sh rejects one that does).
 * Single-threaded: Tirol has one task thread until F03/K01 land (README "Limits").
 *
 * Failures follow dyld's classes: a missing library or symbol prints the
 * "dyld[pid]: Library not loaded / Symbol not found" message on stderr and ends the process
 * with abort_with_payload(OS_REASON_DYLD, code), i.e. SIGABRT, before any user code runs.
 * Mechanisms Tirol does not implement end with the same call and code DYLD_UNSUPPORTED,
 * which the kernel reports as `T0 UNSUPPORTED <launch> dyld_<what>`. */

typedef unsigned long u64;
typedef long i64;
typedef unsigned int u32;
typedef int i32;
typedef unsigned short u16;
typedef unsigned char u8;

/* ---- limits ---------------------------------------------------------------------- */
#define MAX_IMAGES 48u
#define MAX_SEGS 16u
#define MAX_DEPS 32u
#define MAX_RPATHS 8u
#define MAX_PATH 512u
#define MAX_NOTIFY 16u
#define MAX_INTERPOSE 64u
#define MAX_DEPTH 16u

/* ---- syscalls (dyld.S) --------------------------------------------------------- */
i64 dyld_sys(i64 nr, i64 a, i64 b, i64 c, i64 d, i64 e, i64 f);
int dyld_call_main(int, char **, char **, char **, u64 pc);
u64 dyld_call_resolver(u64 pc);

#define SYS_EXIT 1
#define SYS_WRITE 4
#define SYS_GETPID 20
#define SYS_MUNMAP 73
#define SYS_MPROTECT 74
#define SYS_MMAP 197
#define SYS_ABORT_WITH_PAYLOAD 521

#define PROT_R 1
#define PROT_W 2
#define PROT_X 4
#define MAP_PRIVATE 0x2
#define MAP_FIXED 0x10
#define MAP_ANON 0x1000

/* abort_with_payload: reason namespace and codes (xnu's OS_REASON_DYLD and dyld's codes;
 * DYLD_UNSUPPORTED is Tirol's own, outside dyld's range). */
#define OS_REASON_DYLD 6
#define DYLD_LIBRARY_MISSING 1
#define DYLD_SYMBOL_MISSING 4
#define DYLD_MALFORMED 7
#define DYLD_UNSUPPORTED 0x7f

/* ---- Mach-O constants ------------------------------------------------------------ */
#define MH_MAGIC_64 0xfeedfacfu
#define CPU_ARM64 0x0100000cu
#define MH_EXECUTE 2u
#define MH_DYLIB 6u
#define MH_BUNDLE 8u
#define MH_NOUNDEFS 0x1u
#define MH_DYLDLINK 0x4u
#define MH_TWOLEVEL 0x80u
#define MH_WEAK_DEFINES 0x8000u
#define MH_BINDS_TO_WEAK 0x10000u
#define MH_PIE 0x200000u
#define MH_HAS_TLV_DESCRIPTORS 0x800000u

#define LC_REQ_DYLD 0x80000000u
#define LC_SEGMENT_64 0x19u
#define LC_SYMTAB 0x2u
#define LC_UNIXTHREAD 0x5u
#define LC_DYSYMTAB 0xbu
#define LC_LOAD_DYLIB 0xcu
#define LC_ID_DYLIB 0xdu
#define LC_LOAD_DYLINKER 0xeu
#define LC_SUB_FRAMEWORK 0x12u
#define LC_SUB_UMBRELLA 0x13u
#define LC_SUB_CLIENT 0x14u
#define LC_SUB_LIBRARY 0x15u
#define LC_LOAD_WEAK_DYLIB (0x18u | LC_REQ_DYLD)
#define LC_UUID 0x1bu
#define LC_RPATH (0x1cu | LC_REQ_DYLD)
#define LC_CODE_SIGNATURE 0x1du
#define LC_SEGMENT_SPLIT_INFO 0x1eu
#define LC_REEXPORT_DYLIB (0x1fu | LC_REQ_DYLD)
#define LC_LAZY_LOAD_DYLIB 0x20u
#define LC_ENCRYPTION_INFO_64 0x2cu
#define LC_DYLD_INFO 0x22u
#define LC_DYLD_INFO_ONLY (0x22u | LC_REQ_DYLD)
#define LC_LOAD_UPWARD_DYLIB (0x23u | LC_REQ_DYLD)
#define LC_VERSION_MIN_MACOSX 0x24u
#define LC_FUNCTION_STARTS 0x26u
#define LC_DYLD_ENVIRONMENT 0x27u
#define LC_MAIN (0x28u | LC_REQ_DYLD)
#define LC_DATA_IN_CODE 0x29u
#define LC_SOURCE_VERSION 0x2au
#define LC_LINKER_OPTIMIZATION_HINT 0x2eu
#define LC_BUILD_VERSION 0x32u
#define LC_DYLD_EXPORTS_TRIE (0x33u | LC_REQ_DYLD)
#define LC_DYLD_CHAINED_FIXUPS (0x34u | LC_REQ_DYLD)

#define SG_READ_ONLY 0x10u
#define SECTION_TYPE 0xffu
#define S_ZEROFILL 0x1u
#define S_MOD_INIT_FUNC_POINTERS 0x9u
#define S_INTERPOSING 0xdu
#define S_THREAD_LOCAL_REGULAR 0x11u
#define S_THREAD_LOCAL_ZEROFILL 0x12u
#define S_THREAD_LOCAL_VARIABLES 0x13u
#define S_INIT_FUNC_OFFSETS 0x16u

#define DEP_LOAD 0
#define DEP_WEAK 1
#define DEP_REEXPORT 2
#define DEP_UPWARD 3

#define EXPORT_KIND_MASK 0x3u
#define EXPORT_KIND_REGULAR 0x0u
#define EXPORT_KIND_TLV 0x1u
#define EXPORT_KIND_ABSOLUTE 0x2u
#define EXPORT_WEAK_DEF 0x4u
#define EXPORT_REEXPORT 0x8u
#define EXPORT_STUB_AND_RESOLVER 0x10u

#define ORD_SELF 0
#define ORD_MAIN (-1)
#define ORD_FLAT (-2)
#define ORD_WEAK (-3)

/* dlopen modes and special handles (public <dlfcn.h> values on Darwin). */
#define RTLD_LAZY 0x1
#define RTLD_NOW 0x2
#define RTLD_LOCAL 0x4
#define RTLD_GLOBAL 0x8
#define RTLD_NOLOAD 0x10
#define RTLD_NODELETE 0x80
#define RTLD_FIRST 0x100
#define RTLD_NEXT ((void *)-1l)
#define RTLD_DEFAULT ((void *)-2l)
#define RTLD_SELF ((void *)-3l)
#define RTLD_MAIN_ONLY ((void *)-5l)

/* ---- handoff and store (README) ---------------------------------------------------- */
#define H_MAGIC 0x30484454u /* "TDH0" */
#define H_SIZE 72u
#define H_FLAG_LAZY 1u
#define S_MAGIC 0x30545354u /* "TST0" */
#define MAX_STORE 32u

/* ---- small helpers ------------------------------------------------------------- */
static u32 rd32(const u8 *p) { return (u32)p[0] | (u32)p[1] << 8 | (u32)p[2] << 16 | (u32)p[3] << 24; }
static u16 rd16(const u8 *p) { return (u16)(p[0] | p[1] << 8); }
static u64 rd64(const u8 *p) { return (u64)rd32(p) | (u64)rd32(p + 4) << 32; }
static int inside(u64 off, u64 len, u64 size) { return off <= size && len <= size - off; }

void *memset(void *d, int c, u64 n);
void *memcpy(void *d, const void *s, u64 n);
void bzero(void *d, u64 n);
__attribute__((visibility("hidden"))) void *memset(void *d, int c, u64 n) {
  volatile u8 *p = (volatile u8 *)d;
  for (u64 i = 0; i < n; i++) p[i] = (u8)c;
  return d;
}
__attribute__((visibility("hidden"))) void bzero(void *d, u64 n) { memset(d, 0, n); }
__attribute__((visibility("hidden"))) void *memcpy(void *d, const void *s, u64 n) {
  volatile u8 *p = (volatile u8 *)d;
  const u8 *q = (const u8 *)s;
  for (u64 i = 0; i < n; i++) p[i] = q[i];
  return d;
}

static u64 slen(const char *s) {
  u64 n = 0;
  while (s[n]) n++;
  return n;
}
static int seq(const char *a, const char *b) {
  u64 i = 0;
  for (; a[i] && a[i] == b[i]; i++) {
  }
  return a[i] == b[i];
}
static int starts(const char *s, const char *p) {
  for (u64 i = 0; p[i]; i++)
    if (s[i] != p[i]) return 0;
  return 1;
}
/* Bounded C string inside [base, base+size): length, or -1 if unterminated. */
static i64 cstr_in(const u8 *base, u64 size, u64 off) {
  if (off >= size) return -1;
  for (u64 i = off; i < size; i++)
    if (base[i] == 0) return (i64)(i - off);
  return -1;
}

/* ---- output -------------------------------------------------------------------- */
static char obuf[1024];
static u32 olen;
static void oflush(void) {
  if (olen) dyld_sys(SYS_WRITE, 2, (i64)obuf, olen, 0, 0, 0);
  olen = 0;
}
static void oc(char c) {
  if (olen == sizeof obuf) oflush();
  obuf[olen++] = c;
}
static void os_(const char *s) {
  while (*s) oc(*s++);
}
static void odec(u64 v) {
  char b[21];
  int i = 20;
  b[i] = 0;
  do {
    b[--i] = (char)('0' + v % 10);
    v /= 10;
  } while (v);
  os_(b + i);
}
static void ohex2(u8 v) {
  oc("0123456789ABCDEF"[v >> 4]);
  oc("0123456789ABCDEF"[v & 15]);
}

/* ---- state --------------------------------------------------------------------- */
struct seg {
  u64 vmaddr, vmsize, fileoff, filesize;
  u32 maxprot, initprot, flags, nsects;
  u64 sects_off; /* offset of the first section_64 in the load commands */
  u8 name[16];
};

struct dep {
  u32 kind;
  const char *name; /* in the image's load commands */
  i32 img;          /* image index, or -1 for a missing weak dylib */
};

struct image {
  u8 used, is_main, from_dlopen, global, nodelete, inited, fixed, objc, dyld_self, mapped;
  i32 refs;     /* dlopen references + references from dlopen'ed dependents */
  u32 seq;      /* load order */
  i32 parent;   /* image whose load command brought this one in, -1 for roots */
  const u8 *file;
  u64 file_size;
  char path[MAX_PATH];
  const char *install_name;
  const u8 *uuid;
  u64 mh, slide, map_lo, map_len;
  u32 filetype, flags, ncmds, sizeofcmds;
  u32 nsegs;
  struct seg segs[MAX_SEGS];
  u32 ndeps;
  struct dep deps[MAX_DEPS];
  u32 nrpaths;
  const char *rpaths[MAX_RPATHS];
  u64 trie_off, trie_size;
  u32 info_present, chained_present;
  u32 rebase_off, rebase_size, bind_off, bind_size, weak_off, weak_size, lazy_off, lazy_size;
  u32 chained_off, chained_size;
  u32 symoff, nsyms, stroff, strsize;
  u64 entryoff;
  u32 has_main;
};

static struct image imgs[MAX_IMAGES];
static u32 order[MAX_IMAGES]; /* load order, the _dyld_* index space (dyld itself excluded) */
static u32 norder;
static u32 seqno;
static i32 self_img = -1;

static const u8 *store;
static u64 store_size;
static u64 arena_next, arena_end, page_size;
static u32 hflags;
static i64 pid;
static int in_launch;

static int g_argc;
static char **g_argv, **g_envp, **g_apple;
static const char *g_progname;
struct program_vars {
  const void *mh;
  int *argc;
  char ***argv;
  char ***envp;
  const char **progname;
};
static struct program_vars g_vars;

typedef void (*add_fn)(const void *mh, i64 slide);
typedef void (*objc_mapped_fn)(u32 count, const char *const paths[], const void *const mhs[]);
typedef void (*objc_init_fn)(const char *path, const void *mh);
static u64 add_cbs[MAX_NOTIFY], rem_cbs[MAX_NOTIFY];
static u32 nadd, nrem;
static u64 objc_mapped, objc_init, objc_unmapped;

static u64 ip_replacee[MAX_INTERPOSE], ip_replacement[MAX_INTERPOSE];
static i32 ip_owner[MAX_INTERPOSE];
static u32 nip;

static char dlerr[768];
static int dlerr_set;

/* ---- fatal paths --------------------------------------------------------------- */
static void die_reason(u64 code, const char *payload) __attribute__((noreturn));
static void die_reason(u64 code, const char *payload) {
  oflush();
  dyld_sys(SYS_ABORT_WITH_PAYLOAD, OS_REASON_DYLD, (i64)code, (i64)payload,
           payload ? (i64)slen(payload) : 0, (i64)"dyld", 0);
  for (;;) dyld_sys(SYS_EXIT, 134, 0, 0, 0, 0, 0);
}
static void prefix(void) {
  os_("dyld[");
  odec((u64)pid);
  os_("]: ");
}
static void unsupported(const char *what, const struct image *im) __attribute__((noreturn));
static void unsupported(const char *what, const struct image *im) {
  prefix();
  os_("unsupported: ");
  os_(what);
  if (im) {
    os_(" in '");
    os_(im->path);
    os_("'");
  }
  os_("\n");
  die_reason(DYLD_UNSUPPORTED, what);
}
static void malformed(const char *what, const struct image *im) __attribute__((noreturn));
static void malformed(const char *what, const struct image *im) {
  prefix();
  os_("malformed mach-o image: ");
  os_(what);
  if (im) {
    os_(" in '");
    os_(im->path);
    os_("'");
  }
  os_("\n");
  die_reason(DYLD_MALFORMED, what);
}

/* dlopen turns load errors into dlerror() text instead of aborting. */
static int soft;            /* nonzero while dlopen is loading */
static int soft_failed;
static u64 soft_code;
static void err_begin(void) { olen = 0; }
static void err_end(u64 code, const char *payload) {
  if (!soft) {
    oc('\n');
    die_reason(code, payload);
  }
  u32 n = olen < sizeof dlerr - 1 ? olen : (u32)sizeof dlerr - 1;
  for (u32 i = 0; i < n; i++) dlerr[i] = obuf[i];
  dlerr[n] = 0;
  dlerr_set = 1;
  olen = 0;
  soft_failed = 1;
  soft_code = code;
}
static void o_uuid_path(const struct image *im) {
  if (im->uuid) {
    oc('<');
    for (u32 i = 0; i < 16; i++) {
      ohex2(im->uuid[i]);
      if (i == 3 || i == 5 || i == 7 || i == 9) oc('-');
    }
    os_("> ");
  }
  os_(im->path);
}

/* ---- memory -------------------------------------------------------------------- */
static u64 round_up(u64 v, u64 a) { return (v + a - 1) & ~(a - 1); }
static int dmmap(u64 va, u64 len, int prot) {
  i64 r = dyld_sys(SYS_MMAP, (i64)va, (i64)len, prot, MAP_PRIVATE | MAP_FIXED | MAP_ANON, -1, 0);
  return r == (i64)va;
}
static int dprotect(u64 va, u64 len, int prot) { return dyld_sys(SYS_MPROTECT, (i64)va, (i64)len, prot, 0, 0, 0) == 0; }
static void dunmap(u64 va, u64 len) { dyld_sys(SYS_MUNMAP, (i64)va, (i64)len, 0, 0, 0, 0); }

/* ---- store --------------------------------------------------------------------- */
static int store_find(const char *path, const u8 **data, u64 *dlen, u32 *kind) {
  if (store_size < 16 || rd32(store) != S_MAGIC || rd32(store + 4) != 0) return 0;
  u32 n = rd32(store + 8);
  u64 total = rd32(store + 12);
  if (n > MAX_STORE || total > store_size || !inside(16, (u64)n * 32, total)) return 0;
  u64 plen = slen(path);
  for (u32 i = 0; i < n; i++) {
    const u8 *e = store + 16 + (u64)i * 32;
    u64 po = rd32(e), pl = rd32(e + 4), dof = rd64(e + 16), dl = rd64(e + 24);
    if (!inside(po, pl, total) || !inside(dof, dl, total)) return 0;
    if (pl != plen) continue;
    u64 j = 0;
    while (j < pl && store[po + j] == (u8)path[j]) j++;
    if (j == pl) {
      *data = store + dof;
      *dlen = dl;
      *kind = rd32(e + 8);
      return 1;
    }
  }
  return 0;
}

/* ---- paths --------------------------------------------------------------------- */
/* Lexically normalize an absolute path into out (drops ".", "//", resolves ".."). */
static int normalize(const char *in, char *out) {
  if (in[0] != '/') return 0;
  u64 o = 0;
  u64 i = 0;
  while (in[i]) {
    while (in[i] == '/') i++;
    if (!in[i]) break;
    u64 s = i;
    while (in[i] && in[i] != '/') i++;
    u64 n = i - s;
    if (n == 1 && in[s] == '.') continue;
    if (n == 2 && in[s] == '.' && in[s + 1] == '.') {
      while (o > 0 && out[o - 1] != '/') o--;
      if (o > 0) o--;
      continue;
    }
    if (o + 1 + n + 1 > MAX_PATH) return 0;
    out[o++] = '/';
    for (u64 k = 0; k < n; k++) out[o++] = in[s + k];
  }
  if (o == 0) out[o++] = '/';
  out[o] = 0;
  return 1;
}
/* out = dirname(path) + rest (rest begins after the "@..._path" token, with its '/'). */
static int join_dir(const char *path, const char *rest, char *out) {
  char tmp[MAX_PATH * 2];
  u64 d = slen(path);
  while (d > 0 && path[d - 1] != '/') d--;
  if (d == 0) return 0;
  d--; /* drop the slash; rest supplies its own */
  u64 r = slen(rest);
  if (d + r + 1 > sizeof tmp) return 0;
  for (u64 k = 0; k < d; k++) tmp[k] = path[k];
  for (u64 k = 0; k < r; k++) tmp[d + k] = rest[k];
  tmp[d + r] = 0;
  return normalize(tmp, out);
}

/* Tried paths, for the "Reason: tried:" line. */
static char tried[1024];
static u32 ntried;
static void tried_add(const char *p) {
  const char *pre = ntried ? ", '" : "'";
  const char *post = "' (no such file)";
  u64 need = slen(pre) + slen(p) + slen(post);
  if (ntried + need + 1 >= sizeof tried) return;
  for (const char *s = pre; *s; s++) tried[ntried++] = *s;
  for (const char *s = p; *s; s++) tried[ntried++] = *s;
  for (const char *s = post; *s; s++) tried[ntried++] = *s;
  tried[ntried] = 0;
}

static const char *main_path(void);
static i32 find_loaded_path(const char *p);

/* Expand one @-path candidate. anchor = image whose rpath or load command this is. */
static int expand(const char *name, const struct image *anchor, char *out) {
  /* The bare forms ("-rpath @loader_path") name the directory itself. */
  if (starts(name, "@executable_path/") || seq(name, "@executable_path")) return join_dir(main_path(), name + 16, out);
  if (starts(name, "@loader_path/") || seq(name, "@loader_path")) return anchor ? join_dir(anchor->path, name + 12, out) : 0;
  if (name[0] == '/') return normalize(name, out);
  return 0;
}

static int try_path(const char *cand, char *out, const u8 **data, u64 *dlen) {
  u32 kind;
  if (find_loaded_path(cand) >= 0 || store_find(cand, data, dlen, &kind)) {
    u64 n = slen(cand);
    for (u64 k = 0; k <= n; k++) out[k] = cand[k];
    if (find_loaded_path(cand) >= 0) *data = 0;
    return 1;
  }
  tried_add(cand);
  return 0;
}

/* Resolve a load-command or dlopen name for `from` (may be null for dlopen of absolute
 * paths). @rpath searches the LC_RPATHs of `from`, then of each image up its load chain,
 * then of the main executable. Returns 1 with out set; data set unless already loaded. */
static int resolve(const char *name, i32 from, char *out, const u8 **data, u64 *dlen) {
  char cand[MAX_PATH];
  ntried = 0;
  tried[0] = 0;
  *data = 0;
  if (starts(name, "@rpath/")) {
    i32 chain[MAX_IMAGES + 1];
    u32 nc = 0;
    for (i32 a = from; a >= 0 && nc < MAX_IMAGES; a = imgs[a].parent) chain[nc++] = a;
    i32 mi = norder ? (i32)order[0] : -1;
    int has_main = 0;
    for (u32 k = 0; k < nc; k++)
      if (chain[k] == mi) has_main = 1;
    if (!has_main && mi >= 0) chain[nc++] = mi;
    for (u32 ci = 0; ci < nc; ci++) {
      const struct image *im = &imgs[chain[ci]];
      for (u32 r = 0; r < im->nrpaths; r++) {
        char base[MAX_PATH];
        if (!expand(im->rpaths[r], im, base)) continue;
        u64 bl = slen(base), rl = slen(name + 6);
        if (bl + rl + 1 > MAX_PATH) continue;
        char joined[MAX_PATH];
        for (u64 k = 0; k < bl; k++) joined[k] = base[k];
        for (u64 k = 0; k <= rl; k++) joined[bl + k] = name[6 + k];
        if (normalize(joined, cand) && try_path(cand, out, data, dlen)) return 1;
      }
    }
    return 0;
  }
  if (!expand(name, from >= 0 ? &imgs[from] : 0, cand)) {
    tried_add(name);
    return 0;
  }
  return try_path(cand, out, data, dlen);
}

/* ---- image parsing ------------------------------------------------------------- */
static i32 find_loaded_path(const char *p) {
  for (u32 i = 0; i < MAX_IMAGES; i++)
    if (imgs[i].used && (seq(imgs[i].path, p) || (imgs[i].install_name && seq(imgs[i].install_name, p))))
      return (i32)i;
  return -1;
}

static i32 new_image(void) {
  for (u32 i = 0; i < MAX_IMAGES; i++)
    if (!imgs[i].used) {
      memset(&imgs[i], 0, sizeof imgs[i]);
      imgs[i].used = 1;
      imgs[i].parent = -1;
      imgs[i].seq = seqno++;
      return (i32)i;
    }
  return -1;
}

/* Name field of a dylib_command / rpath_command / dylinker_command, bounded by cmdsize. */
static const char *lc_str(struct image *im, const u8 *lc, u32 cmdsize, u32 at) {
  if (at + 4 > cmdsize) malformed("load command string offset", im);
  u32 off = rd32(lc + at);
  if (off >= cmdsize || cstr_in(lc, cmdsize, off) < 0) malformed("load command string", im);
  return (const char *)(lc + off);
}

static void linkedit_range(struct image *im, u32 off, u32 size, const char *what) {
  if (!inside(off, size, im->file_size)) malformed(what, im);
}

static void parse(struct image *im) {
  const u8 *f = im->file;
  if (im->file_size < 32 || rd32(f) != MH_MAGIC_64) malformed("not a 64-bit mach-o", im);
  u32 cpu = rd32(f + 4), sub = rd32(f + 8) & 0x00ffffffu;
  if (cpu != CPU_ARM64) malformed("not arm64", im);
  if (sub == 2) unsupported("arm64e", im);
  if (sub != 0 && sub != 1) unsupported("cpu_subtype", im);
  im->filetype = rd32(f + 12);
  im->ncmds = rd32(f + 16);
  im->sizeofcmds = rd32(f + 20);
  im->flags = rd32(f + 24);
  if (im->filetype != MH_EXECUTE && im->filetype != MH_DYLIB && im->filetype != MH_BUNDLE)
    unsupported("filetype", im);
  if (!inside(32, im->sizeofcmds, im->file_size)) malformed("load commands", im);
  const u8 *lc = f + 32;
  u64 left = im->sizeofcmds;
  for (u32 i = 0; i < im->ncmds; i++) {
    if (left < 8) malformed("load command header", im);
    u32 cmd = rd32(lc), sz = rd32(lc + 4);
    if (sz < 8 || sz > left || (sz & 7)) malformed("load command size", im);
    switch (cmd) {
      case LC_SEGMENT_64: {
        if (sz < 72) malformed("segment command", im);
        if (im->nsegs >= MAX_SEGS) unsupported("too_many_segments", im);
        struct seg *s = &im->segs[im->nsegs++];
        for (u32 k = 0; k < 16; k++) s->name[k] = lc[8 + k];
        s->vmaddr = rd64(lc + 24);
        s->vmsize = rd64(lc + 32);
        s->fileoff = rd64(lc + 40);
        s->filesize = rd64(lc + 48);
        s->maxprot = rd32(lc + 56);
        s->initprot = rd32(lc + 60);
        s->nsects = rd32(lc + 64);
        s->flags = rd32(lc + 68);
        s->sects_off = (u64)(lc - f) + 72;
        if ((u64)s->nsects * 80 + 72 > sz) malformed("section count", im);
        if (!inside(s->fileoff, s->filesize, im->file_size)) malformed("segment file range", im);
        if (s->vmsize && s->filesize > s->vmsize) malformed("segment filesize", im);
        if (s->vmaddr + s->vmsize < s->vmaddr) malformed("segment wraps", im);
        break;
      }
      case LC_LOAD_DYLIB:
      case LC_LOAD_WEAK_DYLIB:
      case LC_REEXPORT_DYLIB:
      case LC_LOAD_UPWARD_DYLIB: {
        if (im->ndeps >= MAX_DEPS) unsupported("too_many_dylibs", im);
        struct dep *d = &im->deps[im->ndeps++];
        d->kind = cmd == LC_LOAD_DYLIB ? DEP_LOAD
                  : cmd == LC_LOAD_WEAK_DYLIB ? DEP_WEAK
                  : cmd == LC_REEXPORT_DYLIB ? DEP_REEXPORT
                                             : DEP_UPWARD;
        d->name = lc_str(im, lc, sz, 8);
        d->img = -1;
        break;
      }
      case LC_LAZY_LOAD_DYLIB:
        unsupported("lazy_load_dylib", im);
      case LC_ID_DYLIB:
        im->install_name = lc_str(im, lc, sz, 8);
        break;
      case LC_RPATH:
        if (im->nrpaths >= MAX_RPATHS) unsupported("too_many_rpaths", im);
        im->rpaths[im->nrpaths++] = lc_str(im, lc, sz, 8);
        break;
      case LC_UUID:
        if (sz != 24) malformed("uuid", im);
        im->uuid = lc + 8;
        break;
      case LC_MAIN:
        if (sz < 24) malformed("main", im);
        im->entryoff = rd64(lc + 8);
        im->has_main = 1;
        break;
      case LC_UNIXTHREAD:
        unsupported("unixthread", im);
      case LC_DYLD_INFO:
      case LC_DYLD_INFO_ONLY:
        if (sz < 48) malformed("dyld info", im);
        im->info_present = 1;
        im->rebase_off = rd32(lc + 8), im->rebase_size = rd32(lc + 12);
        im->bind_off = rd32(lc + 16), im->bind_size = rd32(lc + 20);
        im->weak_off = rd32(lc + 24), im->weak_size = rd32(lc + 28);
        im->lazy_off = rd32(lc + 32), im->lazy_size = rd32(lc + 36);
        if (!im->trie_size) im->trie_off = rd32(lc + 40), im->trie_size = rd32(lc + 44);
        linkedit_range(im, im->rebase_off, im->rebase_size, "rebase info");
        linkedit_range(im, im->bind_off, im->bind_size, "bind info");
        linkedit_range(im, im->weak_off, im->weak_size, "weak bind info");
        linkedit_range(im, im->lazy_off, im->lazy_size, "lazy bind info");
        break;
      case LC_DYLD_EXPORTS_TRIE:
        im->trie_off = rd32(lc + 8), im->trie_size = rd32(lc + 12);
        break;
      case LC_DYLD_CHAINED_FIXUPS:
        im->chained_present = 1;
        im->chained_off = rd32(lc + 8), im->chained_size = rd32(lc + 12);
        linkedit_range(im, im->chained_off, im->chained_size, "chained fixups");
        break;
      case LC_SYMTAB:
        if (sz < 24) malformed("symtab", im);
        im->symoff = rd32(lc + 8), im->nsyms = rd32(lc + 12);
        im->stroff = rd32(lc + 16), im->strsize = rd32(lc + 20);
        if (!inside(im->symoff, (u64)im->nsyms * 16, im->file_size) ||
            !inside(im->stroff, im->strsize, im->file_size))
          malformed("symbol table", im);
        break;
      case LC_ENCRYPTION_INFO_64:
        if (sz >= 20 && rd32(lc + 16) != 0) unsupported("encrypted", im);
        break;
      /* Measured and harmless for loading: metadata dyld does not act on here. */
      case LC_DYSYMTAB:
      case LC_LOAD_DYLINKER:
      case LC_SUB_FRAMEWORK:
      case LC_SUB_UMBRELLA:
      case LC_SUB_CLIENT:
      case LC_SUB_LIBRARY:
      case LC_CODE_SIGNATURE: /* verification is K08's */
      case LC_SEGMENT_SPLIT_INFO:
      case LC_VERSION_MIN_MACOSX:
      case LC_FUNCTION_STARTS:
      case LC_DATA_IN_CODE:
      case LC_SOURCE_VERSION:
      case LC_LINKER_OPTIMIZATION_HINT:
      case LC_BUILD_VERSION:
        break;
      case LC_DYLD_ENVIRONMENT:
        unsupported("dyld_environment", im);
      default:
        unsupported("load_command", im);
    }
    lc += sz;
    left -= sz;
  }
  if (im->trie_size) linkedit_range(im, (u32)im->trie_off, (u32)im->trie_size, "export trie");
  if (im->info_present && im->chained_present) malformed("both dyld info and chained fixups", im);
  if (im->filetype == MH_EXECUTE && !im->has_main) unsupported("no_lc_main", im);
  if (!(im->flags & MH_DYLDLINK)) unsupported("not_dyldlink", im);
  if (im->filetype == MH_DYLIB && !im->install_name) malformed("dylib without LC_ID_DYLIB", im);
  u32 nmapped = 0;
  for (u32 i = 0; i < im->nsegs; i++) {
    struct seg *s = &im->segs[i];
    if (s->vmsize == 0) continue; /* file-only (Go's __DWARF): validated, never mapped */
    if (s->initprot == 0 && s->fileoff == 0 && s->filesize == 0) continue; /* __PAGEZERO */
    if ((s->vmaddr | s->fileoff) & (page_size - 1)) unsupported("segment_alignment", im);
    if ((s->initprot & (PROT_W | PROT_X)) == (PROT_W | PROT_X)) unsupported("wx_segment", im);
    nmapped++;
  }
  if (!nmapped) malformed("no segments", im);
}

static int seg_mapped(const struct seg *s) {
  return s->vmsize && !(s->initprot == 0 && s->fileoff == 0 && s->filesize == 0);
}

/* Map every segment into fresh anonymous memory at a page-aligned base and copy the file
 * bytes in. Protections are applied later, after fixups. */
static void map_image(struct image *im) {
  u64 lo = ~0ul, hi = 0;
  for (u32 i = 0; i < im->nsegs; i++) {
    struct seg *s = &im->segs[i];
    if (!seg_mapped(s)) continue;
    if (s->vmaddr < lo) lo = s->vmaddr;
    if (s->vmaddr + s->vmsize > hi) hi = s->vmaddr + s->vmsize;
  }
  u64 len = round_up(hi - lo, page_size);
  u64 base;
  if (im->filetype == MH_EXECUTE && !(im->flags & MH_PIE)) {
    base = lo; /* fixed address, no slide */
  } else {
    base = arena_next;
    if (len > arena_end - base) unsupported("address_space", im);
    arena_next = base + len + page_size; /* one unmapped guard page between images */
  }
  if (!dmmap(base, len, PROT_R | PROT_W)) unsupported("mmap", im);
  im->slide = base - lo;
  im->map_lo = base;
  im->map_len = len;
  im->mapped = 1;
  int have_mh = 0;
  for (u32 i = 0; i < im->nsegs; i++) {
    struct seg *s = &im->segs[i];
    if (!seg_mapped(s)) continue;
    memcpy((void *)(s->vmaddr + im->slide), im->file + s->fileoff, s->filesize);
    if (s->fileoff == 0 && s->filesize) {
      im->mh = s->vmaddr + im->slide;
      have_mh = 1;
    }
  }
  if (!have_mh) malformed("no segment maps the mach header", im);
}

static void protect_image(struct image *im) {
  for (u32 i = 0; i < im->nsegs; i++) {
    struct seg *s = &im->segs[i];
    if (!seg_mapped(s)) continue;
    int prot = (int)(s->initprot & 7);
    if (s->flags & SG_READ_ONLY) prot &= ~PROT_W;
    u64 va = s->vmaddr + im->slide;
    if (!dprotect(va, round_up(s->vmsize, page_size), prot)) unsupported("mprotect", im);
  }
}

/* ---- ULEB/SLEB --------------------------------------------------------------------- */
struct rd {
  const u8 *p, *end;
  struct image *im;
};
static u64 uleb(struct rd *r) {
  u64 v = 0;
  u32 sh = 0;
  for (;;) {
    if (r->p >= r->end) malformed("uleb past end", r->im);
    u8 b = *r->p++;
    if (sh < 64) v |= (u64)(b & 0x7f) << sh;
    else if (b & 0x7f) malformed("uleb overflow", r->im);
    sh += 7;
    if (!(b & 0x80)) return v;
  }
}
static i64 sleb(struct rd *r) {
  i64 v = 0;
  u32 sh = 0;
  u8 b;
  do {
    if (r->p >= r->end) malformed("sleb past end", r->im);
    b = *r->p++;
    if (sh < 64) v |= (i64)((u64)(b & 0x7f) << sh);
    sh += 7;
  } while (b & 0x80);
  if (sh < 64 && (b & 0x40)) v |= (i64)(~0ul << sh);
  return v;
}

/* ---- export tries and lookup --------------------------------------------------- */
struct exp {
  u64 flags, value, other;
  const char *import_name;
};

/* Walk the trie of im for an exact symbol name. */
static int trie_find(struct image *im, const char *name, struct exp *e) {
  if (!im->trie_size) return 0;
  const u8 *t = im->file + im->trie_off;
  u64 size = im->trie_size;
  u64 node = 0;
  const char *s = name;
  for (u32 guard = 0; guard < 4096; guard++) {
    if (node >= size) malformed("export trie node", im);
    struct rd r = {t + node, t + size, im};
    u64 term = uleb(&r);
    const u8 *children = r.p + term;
    if (term > (u64)(r.end - r.p)) malformed("export trie terminal", im);
    if (*s == 0) {
      if (!term) return 0;
      e->flags = uleb(&r);
      e->import_name = 0;
      e->other = 0;
      if (e->flags & EXPORT_REEXPORT) {
        e->value = uleb(&r); /* dylib ordinal */
        i64 n = cstr_in(t, size, (u64)(r.p - t));
        if (n < 0) malformed("export trie re-export name", im);
        e->import_name = (const char *)r.p;
      } else if (e->flags & EXPORT_STUB_AND_RESOLVER) {
        e->value = uleb(&r);
        e->other = uleb(&r);
      } else {
        e->value = uleb(&r);
      }
      return 1;
    }
    r.p = children;
    if (r.p >= r.end) malformed("export trie children", im);
    u32 nchild = *r.p++;
    u64 next = 0;
    for (u32 c = 0; c < nchild; c++) {
      const char *edge = (const char *)r.p;
      i64 el = cstr_in(t, size, (u64)(r.p - t));
      if (el < 0) malformed("export trie edge", im);
      r.p += el + 1;
      u64 off = uleb(&r);
      if (!next) {
        i64 k = 0;
        while (k < el && s[k] == edge[k]) k++;
        if (k == el) {
          if (off == 0 || off >= size) malformed("export trie child offset", im);
          next = off;
          s += el;
        }
      }
    }
    if (!next) return 0;
    node = next;
  }
  malformed("export trie loop", im);
}

struct sym {
  u64 addr;
  i32 img;
  u32 weak;
};

static int find_in_image(i32 ii, const char *name, struct sym *out, u32 depth);

static i32 dep_image(struct image *im, u64 ordinal) {
  if (ordinal == 0 || ordinal > im->ndeps) malformed("dylib ordinal", im);
  return im->deps[ordinal - 1].img;
}

static int find_in_image(i32 ii, const char *name, struct sym *out, u32 depth) {
  if (ii < 0 || depth > MAX_DEPTH) return 0;
  struct image *im = &imgs[ii];
  struct exp e;
  if (trie_find(im, name, &e)) {
    if (e.flags & EXPORT_REEXPORT) {
      i32 t = dep_image(im, e.value);
      const char *n = e.import_name && e.import_name[0] ? e.import_name : name;
      return find_in_image(t, n, out, depth + 1);
    }
    u64 kind = e.flags & EXPORT_KIND_MASK;
    if (kind == EXPORT_KIND_TLV) unsupported("tlv_export", im);
    out->img = ii;
    out->weak = (e.flags & EXPORT_WEAK_DEF) != 0;
    if (kind == EXPORT_KIND_ABSOLUTE) {
      out->addr = e.value;
    } else if (e.flags & EXPORT_STUB_AND_RESOLVER) {
      if (e.other >= im->map_len) malformed("resolver offset", im);
      out->addr = dyld_call_resolver(im->mh + e.other);
    } else {
      if (e.value >= im->map_len) malformed("export offset", im);
      out->addr = im->mh + e.value;
    }
    return 1;
  }
  /* Umbrellas: symbols of re-exported dylibs are this image's symbols. */
  for (u32 d = 0; d < im->ndeps; d++)
    if (im->deps[d].kind == DEP_REEXPORT && find_in_image(im->deps[d].img, name, out, depth + 1)) return 1;
  return 0;
}

static i32 main_img(void) { return norder ? (i32)order[0] : -1; }

/* Flat lookup: every global image in load order. */
static int find_flat(const char *name, struct sym *out, i32 skip_through) {
  int passed = skip_through < 0;
  for (u32 k = 0; k < norder; k++) {
    i32 ii = (i32)order[k];
    if (!passed) {
      if (ii == skip_through) passed = 1;
      continue;
    }
    if (!imgs[ii].global) continue;
    if (find_in_image(ii, name, out, 0)) return 1;
  }
  if (self_img >= 0 && skip_through < 0 && find_in_image(self_img, name, out, 0)) return 1;
  return 0;
}

/* Weak coalescing: the first non-weak definition in load order wins, else the first weak. */
static int find_weak(const char *name, struct sym *out) {
  struct sym first = {0, -1, 0};
  for (u32 k = 0; k < norder; k++) {
    struct sym s;
    if (!find_in_image((i32)order[k], name, &s, 0)) continue;
    if (!s.weak) {
      *out = s;
      return 1;
    }
    if (first.img < 0) first = s;
  }
  if (first.img < 0) return 0;
  *out = first;
  return 1;
}

static u64 interpose(u64 addr, i32 user) {
  for (u32 i = 0; i < nip; i++)
    if (ip_replacee[i] == addr && ip_owner[i] != user) return ip_replacement[i];
  return addr;
}

/* Resolve one import of image ii. Returns 1 with *val, 0 on a missing weak import
 * (val = 0), and reports a missing strong symbol (dyld's "Symbol not found"). */
static int bind_lookup(i32 ii, i64 ordinal, const char *name, int weak_import, u64 *val) {
  struct image *im = &imgs[ii];
  struct sym s;
  int found = 0;
  i32 expected = -1;
  if (!(im->flags & MH_TWOLEVEL) && ordinal != ORD_WEAK) ordinal = ORD_FLAT;
  if (ordinal == ORD_SELF) {
    expected = ii;
    found = find_in_image(ii, name, &s, 0);
  } else if (ordinal == ORD_MAIN) {
    expected = main_img();
    found = find_in_image(expected, name, &s, 0);
  } else if (ordinal == ORD_FLAT) {
    found = find_flat(name, &s, -1);
  } else if (ordinal == ORD_WEAK) {
    found = find_weak(name, &s);
  } else if (ordinal > 0 && (u64)ordinal <= im->ndeps) {
    expected = im->deps[ordinal - 1].img;
    if (expected < 0) { /* weak dylib that is not present */
      if (im->deps[ordinal - 1].kind != DEP_WEAK) malformed("unresolved dylib", im);
      found = 0;
    } else {
      found = find_in_image(expected, name, &s, 0);
    }
  } else {
    malformed("bind ordinal", im);
  }
  if (found) {
    *val = interpose(s.addr, ii);
    return 1;
  }
  *val = 0;
  if (weak_import) return 0;
  err_begin();
  prefix();
  os_("Symbol not found: ");
  os_(name);
  os_("\n  Referenced from: ");
  o_uuid_path(im);
  os_("\n  Expected in:     ");
  if (expected >= 0) o_uuid_path(&imgs[expected]);
  else if (ordinal > 0) os_(im->deps[ordinal - 1].name);
  else os_("flat namespace");
  err_end(DYLD_SYMBOL_MISSING, name);
  return -1;
}

/* ---- fixups -------------------------------------------------------------------- */
/* A fixup location: segment index + offset, inside a writable mapped segment. */
static u64 *fix_loc(struct image *im, u64 segi, u64 off) {
  if (segi >= im->nsegs) malformed("fixup segment index", im);
  struct seg *s = &im->segs[segi];
  if (!seg_mapped(s) || !(s->initprot & PROT_W)) malformed("fixup outside a writable segment", im);
  if (off > s->vmsize - 8 || s->vmsize < 8 || (off & 7)) malformed("fixup bounds", im);
  return (u64 *)(s->vmaddr + im->slide + off);
}

static void do_rebase(struct image *im) {
  if (!im->rebase_size) return;
  struct rd r = {im->file + im->rebase_off, im->file + im->rebase_off + im->rebase_size, im};
  u64 segi = 0, off = 0;
  int have_seg = 0;
  while (r.p < r.end) {
    u8 b = *r.p++;
    u8 op = b & 0xf0, imm = b & 0x0f;
    u64 count, skip;
    switch (op) {
      case 0x00: return; /* DONE */
      case 0x10:         /* SET_TYPE_IMM */
        if (imm != 1) unsupported("rebase_type", im);
        break;
      case 0x20: /* SET_SEGMENT_AND_OFFSET_ULEB */
        segi = imm, off = uleb(&r), have_seg = 1;
        break;
      case 0x30: off += uleb(&r); break;
      case 0x40: off += (u64)imm * 8; break;
      case 0x50:
      case 0x60:
      case 0x70:
      case 0x80:
        if (!have_seg) malformed("rebase without segment", im);
        count = op == 0x50 ? imm : op == 0x70 ? 1 : uleb(&r);
        skip = op == 0x80 ? uleb(&r) : 0;
        for (u64 k = 0; k < count; k++) {
          u64 *p = fix_loc(im, segi, off);
          *p += im->slide;
          off += 8 + skip;
          if (op == 0x70) off += uleb(&r);
        }
        break;
      default:
        malformed("rebase opcode", im);
    }
  }
}

/* Classic bind streams. kind: 0 regular, 1 lazy, 2 weak, 3 lazy checked but left unbound
 * (lazy mode: a missing symbol still fails at launch, as on macOS, not at the first call).
 * Returns nonzero on a soft error. */
static int do_bind_stream(i32 ii, u32 off, u32 size, int kind, u64 only_at) {
  struct image *im = &imgs[ii];
  if (!size) return 0;
  struct rd r = {im->file + off, im->file + off + size, im};
  const u8 *start = r.p;
  if (only_at != ~0ul) {
    if (only_at >= size) malformed("lazy bind offset", im);
    r.p += only_at;
  }
  u64 segi = 0, soff = 0;
  i64 ordinal = 0, addend = 0;
  const char *name = 0;
  u32 symflags = 0;
  int have_seg = 0;
  while (r.p < r.end) {
    u8 b = *r.p++;
    u8 op = b & 0xf0, imm = b & 0x0f;
    u64 count = 1, skip = 0;
    switch (op) {
      case 0x00: /* DONE: lazy streams keep going past it */
        if ((kind == 1 || kind == 3) && only_at == ~0ul) break;
        return 0;
      case 0x10: ordinal = imm; break;
      case 0x20: ordinal = (i64)uleb(&r); break;
      case 0x30: ordinal = imm ? (i64)((u64)imm | ~0xful) : 0; break; /* sign-extended 4 bits */
      case 0x40: {
        i64 n = cstr_in(start, size, (u64)(r.p - start));
        if (n < 0) malformed("bind symbol name", im);
        name = (const char *)r.p;
        r.p += n + 1;
        symflags = imm;
        break;
      }
      case 0x50:
        if (imm != 1) unsupported("bind_type", im);
        break;
      case 0x60: addend = sleb(&r); break;
      case 0x70: segi = imm, soff = uleb(&r), have_seg = 1; break;
      case 0x80: soff += uleb(&r); break;
      case 0x90:
      case 0xa0:
      case 0xb0:
      case 0xc0: {
        if (!have_seg || !name) malformed("bind without segment or symbol", im);
        if (op == 0xc0) count = uleb(&r), skip = uleb(&r);
        for (u64 k = 0; k < count; k++) {
          u64 *p = fix_loc(im, segi, soff);
          u64 v;
          if (kind == 2) {
            /* Weak definition coalescing; strong definitions only mark themselves. */
            if (!(symflags & 0x8)) {
              struct sym s;
              if (find_weak(name, &s)) *p = interpose(s.addr, ii) + (u64)addend;
            }
          } else {
            int rc = bind_lookup(ii, ordinal, name, symflags & 0x1, &v);
            if (rc < 0) return 1;
            if (kind != 3) *p = rc ? v + (u64)addend : 0;
          }
          soff += 8 + skip;
        }
        if (op == 0xa0) soff += uleb(&r);
        if (op == 0xb0) soff += (u64)imm * 8;
        if (kind == 1 && only_at != ~0ul) return 0;
        break;
      }
      case 0xd0:
        unsupported("threaded_bind", im);
      default:
        malformed("bind opcode", im);
    }
  }
  return 0;
}

/* Chained fixups (LC_DYLD_CHAINED_FIXUPS): DYLD_CHAINED_PTR_64 and _64_OFFSET, imports
 * formats 1-3, uncompressed symbol names. Other pointer formats (arm64e) are unsupported. */
static int do_chained(i32 ii) {
  struct image *im = &imgs[ii];
  const u8 *c = im->file + im->chained_off;
  u64 cs = im->chained_size;
  if (cs < 28) malformed("chained fixups header", im);
  u32 version = rd32(c), starts_off = rd32(c + 4), imports_off = rd32(c + 8), symbols_off = rd32(c + 12);
  u32 nimports = rd32(c + 16), ifmt = rd32(c + 20), sfmt = rd32(c + 24);
  if (version != 0) unsupported("chained_fixups_version", im);
  if (sfmt != 0) unsupported("chained_compressed_symbols", im);
  if (ifmt < 1 || ifmt > 3) unsupported("chained_imports_format", im);
  u64 isz = ifmt == 1 ? 4 : ifmt == 2 ? 8 : 16;
  if (!inside(imports_off, (u64)nimports * isz, cs) || symbols_off > cs || !inside(starts_off, 4, cs))
    malformed("chained fixups tables", im);
  u32 segc = rd32(c + starts_off);
  if (!inside(starts_off + 4, (u64)segc * 4, cs) || segc > im->nsegs) malformed("chained starts", im);

  /* Resolve every import once. 0 = missing weak import. */
  static u64 ivals[4096];
  if (nimports > 4096) unsupported("too_many_imports", im);
  for (u32 i = 0; i < nimports; i++) {
    const u8 *e = c + imports_off + (u64)i * isz;
    i64 ord;
    u32 weak;
    u64 noff;
    i64 add = 0;
    if (ifmt == 3) {
      u64 w = rd64(e);
      u32 o = (u32)(w & 0xffff);
      ord = o > 0xfff0 ? (i64)(i32)(o | 0xffff0000u) : (i64)o;
      weak = (u32)(w >> 16) & 1;
      noff = w >> 32;
      add = (i64)rd64(e + 8);
    } else {
      u32 w = rd32(e);
      u32 o = w & 0xff;
      ord = o > 0xf0 ? (i64)(i32)(o | 0xffffff00u) : (i64)o;
      weak = (w >> 8) & 1;
      noff = w >> 9;
      if (ifmt == 2) add = (i32)rd32(e + 4);
    }
    u64 at = (u64)symbols_off + noff;
    if (at >= cs || cstr_in(c, cs, at) < 0) malformed("chained import name", im);
    u64 v;
    int rc = bind_lookup(ii, ord, (const char *)(c + at), (int)weak, &v);
    if (rc < 0) return 1;
    ivals[i] = rc ? v + (u64)add : 0;
  }

  for (u32 si = 0; si < segc; si++) {
    u32 so = rd32(c + starts_off + 4 + (u64)si * 4);
    if (!so) continue;
    u64 sb = (u64)starts_off + so;
    if (!inside(sb, 22, cs)) malformed("chained segment starts", im);
    const u8 *ss = c + sb;
    u32 ssize = rd32(ss);
    u16 psize = rd16(ss + 4), pfmt = rd16(ss + 6);
    u64 segoff = rd64(ss + 8);
    u16 npages = rd16(ss + 20);
    if (!inside(sb, ssize, cs) || ssize < 22 + (u32)npages * 2) malformed("chained segment starts size", im);
    if (pfmt != 2 && pfmt != 6) unsupported("chained_pointer_format", im);
    if (psize != 0x4000 && psize != 0x1000) malformed("chained page size", im);
    if (si >= im->nsegs) malformed("chained segment index", im);
    struct seg *s = &im->segs[si];
    if (segoff != s->vmaddr - (im->mh - im->slide)) malformed("chained segment offset", im);
    for (u32 pg = 0; pg < npages; pg++) {
      u16 start = rd16(ss + 22 + (u64)pg * 2);
      if (start == 0xffff) continue;
      if (start & 0x8000) unsupported("chained_multi_start", im);
      u64 off = (u64)pg * psize + start;
      for (u32 guard = 0; guard < 0x10000; guard++) {
        u64 *p = fix_loc(im, si, off);
        u64 raw = *p;
        u64 next = (raw >> 51) & 0xfff;
        if (raw >> 63) { /* bind */
          u64 ord = raw & 0xffffff, add = (raw >> 24) & 0xff;
          if (ord >= nimports) malformed("chained bind ordinal", im);
          *p = ivals[ord] ? ivals[ord] + add : 0;
        } else { /* rebase */
          u64 target = raw & 0xfffffffffull, high8 = (raw >> 36) & 0xff;
          u64 v = pfmt == 2 ? target + im->slide : im->mh + target;
          *p = v | high8 << 56;
        }
        if (!next) break;
        off += next * 4;
        if (off / psize != pg) malformed("chain leaves its page", im);
      }
    }
  }
  return 0;
}

/* Sections of the image with a given type; calls fn for each. */
struct sect {
  u64 addr, size;
  u32 type, align;
  u8 seg[16], name[16];
};
static int get_sect(struct image *im, u32 segi, u32 k, struct sect *out) {
  struct seg *s = &im->segs[segi];
  const u8 *p = im->file + s->sects_off + (u64)k * 80;
  for (u32 j = 0; j < 16; j++) out->name[j] = p[j], out->seg[j] = p[16 + j];
  out->addr = rd64(p + 32) + im->slide;
  out->size = rd64(p + 40);
  out->align = rd32(p + 52);
  out->type = rd32(p + 64) & SECTION_TYPE;
  if (out->size && (rd64(p + 32) < s->vmaddr || rd64(p + 32) + out->size > s->vmaddr + s->vmsize))
    malformed("section outside its segment", im);
  return 1;
}
static int name16(const u8 *n, const char *want) {
  for (u32 i = 0; i < 16; i++) {
    if (n[i] != (u8)want[i]) return 0;
    if (!want[i]) return 1;
  }
  return 1;
}

static void collect_interpose(i32 ii) {
  struct image *im = &imgs[ii];
  for (u32 si = 0; si < im->nsegs; si++)
    for (u32 k = 0; k < im->segs[si].nsects; k++) {
      struct sect s;
      get_sect(im, si, k, &s);
      if (s.type != S_INTERPOSING && !name16(s.name, "__interpose")) continue;
      if (s.size % 16) malformed("interpose section size", im);
      const u64 *t = (const u64 *)s.addr;
      for (u64 j = 0; j < s.size / 16; j++) {
        if (nip >= MAX_INTERPOSE) unsupported("too_many_interposes", im);
        ip_replacement[nip] = t[2 * j];
        ip_replacee[nip] = t[2 * j + 1];
        ip_owner[nip] = ii;
        nip++;
      }
    }
}

static int has_interpose(struct image *im) {
  for (u32 si = 0; si < im->nsegs; si++)
    for (u32 k = 0; k < im->segs[si].nsects; k++) {
      struct sect s;
      get_sect(im, si, k, &s);
      if (s.type == S_INTERPOSING || name16(s.name, "__interpose")) return 1;
    }
  return 0;
}

static int has_objc(struct image *im) {
  for (u32 si = 0; si < im->nsegs; si++)
    for (u32 k = 0; k < im->segs[si].nsects; k++) {
      struct sect s;
      get_sect(im, si, k, &s);
      if (name16(s.name, "__objc_imageinfo")) return 1;
    }
  return 0;
}

/* TLV: hand the image's template and descriptors to L01's runtime (runtime/tlv). */
static void register_tlv(i32 ii) {
  struct image *im = &imgs[ii];
  if (!(im->flags & MH_HAS_TLV_DESCRIPTORS)) return;
  u64 tlo = ~0ul, thi = 0, init_end = 0, descs = 0, ndesc = 0, align = 0;
  for (u32 si = 0; si < im->nsegs; si++)
    for (u32 k = 0; k < im->segs[si].nsects; k++) {
      struct sect s;
      get_sect(im, si, k, &s);
      if (s.type == S_THREAD_LOCAL_REGULAR || s.type == S_THREAD_LOCAL_ZEROFILL) {
        if (s.addr < tlo) tlo = s.addr;
        if (s.addr + s.size > thi) thi = s.addr + s.size;
        if (s.type == S_THREAD_LOCAL_REGULAR && s.addr + s.size > init_end) init_end = s.addr + s.size;
        if (s.align > align) align = s.align;
      } else if (s.type == S_THREAD_LOCAL_VARIABLES) {
        if (s.size % 24) malformed("tlv descriptors", im);
        descs = s.addr, ndesc = s.size / 24;
      }
    }
  if (!ndesc) return;
  struct sym r;
  if (!find_flat("_tirol_tlv_register", &r, -1)) unsupported("tlv", im);
  typedef i64 (*reg_fn)(const void *, u64, u64, u64, void *, u64);
  u64 init_size = init_end > tlo ? init_end - tlo : 0;
  if (tlo == ~0ul) tlo = 0, thi = 0;
  if (((reg_fn)r.addr)((const void *)tlo, init_size, thi - tlo, align, (void *)descs, ndesc) < 0)
    unsupported("tlv_register", im);
}

/* ---- loading ------------------------------------------------------------------- */
static i32 load_one(const char *name, i32 from, int *missing);

/* Load ii's dependency closure (breadth first). Returns nonzero on a soft failure. */
static int load_deps(i32 root) {
  i32 queue[MAX_IMAGES];
  u32 qh = 0, qt = 0;
  queue[qt++] = root;
  while (qh < qt) {
    i32 ii = queue[qh++];
    struct image *im = &imgs[ii];
    for (u32 d = 0; d < im->ndeps; d++) {
      int missing = 0;
      i32 t = load_one(im->deps[d].name, ii, &missing);
      if (t < 0) {
        if (im->deps[d].kind == DEP_WEAK && missing) continue;
        err_begin();
        prefix();
        os_("Library not loaded: ");
        os_(im->deps[d].name);
        os_("\n  Referenced from: ");
        o_uuid_path(im);
        os_("\n  Reason: tried: ");
        os_(tried);
        err_end(DYLD_LIBRARY_MISSING, im->deps[d].name);
        return 1;
      }
      im->deps[d].img = t;
      if (imgs[t].fixed || imgs[t].dyld_self) continue;
      int queued = 0;
      for (u32 q = 0; q < qt; q++)
        if (queue[q] == t) queued = 1;
      if (!queued) {
        if (qt >= MAX_IMAGES) unsupported("too_many_images", im);
        queue[qt++] = t;
      }
    }
  }
  return 0;
}

static const char *LIBDYLD = "/usr/lib/system/libdyld.dylib";

/* Find or load one image by load-command name. -1 on failure (*missing = not found). */
static i32 load_one(const char *name, i32 from, int *missing) {
  if (seq(name, LIBDYLD) || seq(name, "/usr/lib/dyld")) return self_img;
  char path[MAX_PATH];
  const u8 *data;
  u64 dlen;
  i32 have = find_loaded_path(name);
  if (have >= 0) return have;
  if (!resolve(name, from, path, &data, &dlen)) {
    *missing = 1;
    return -1;
  }
  have = find_loaded_path(path);
  if (have >= 0) return have;
  i32 ii = new_image();
  if (ii < 0) unsupported("too_many_images", 0);
  struct image *im = &imgs[ii];
  u64 n = slen(path);
  for (u64 k = 0; k <= n; k++) im->path[k] = path[k];
  im->file = data;
  im->file_size = dlen;
  im->parent = from;
  parse(im);
  if (im->filetype == MH_EXECUTE) malformed("cannot link against an executable", im);
  if (im->install_name) {
    i32 dup = -1;
    for (u32 k = 0; k < MAX_IMAGES; k++)
      if ((i32)k != ii && imgs[k].used && imgs[k].install_name && seq(imgs[k].install_name, im->install_name))
        dup = (i32)k;
    if (dup >= 0) {
      im->used = 0;
      return dup;
    }
  }
  map_image(im);
  order[norder++] = (u32)ii;
  im->global = 1;
  return ii;
}

static int fixup_one(i32 ii) {
  struct image *im = &imgs[ii];
  if (im->fixed) return 0;
  if (im->chained_present) {
    if (do_chained(ii)) return 1;
  } else if (im->info_present) {
    do_rebase(im);
    if (do_bind_stream(ii, im->bind_off, im->bind_size, 0, ~0ul)) return 1;
    int lazy = (hflags & H_FLAG_LAZY) && in_launch;
    if (do_bind_stream(ii, im->lazy_off, im->lazy_size, lazy ? 3 : 1, ~0ul)) return 1;
  } else if (!(im->flags & MH_NOUNDEFS) && im->nsyms) {
    unsupported("relocations_only_image", im);
  }
  im->fixed = 1;
  return 0;
}

static int weak_pass(i32 ii) {
  struct image *im = &imgs[ii];
  if (im->info_present && im->weak_size) return do_bind_stream(ii, im->weak_off, im->weak_size, 2, ~0ul);
  return 0;
}

/* Fix up every image in order[from..]: interposers first, so everyone else binds through
 * their tuples; then weak coalescing; then protections. */
static int link_new(u32 from) {
  for (u32 k = from; k < norder; k++) {
    i32 ii = (i32)order[k];
    if (!imgs[ii].fixed && has_interpose(&imgs[ii])) {
      if (fixup_one(ii)) return 1;
      collect_interpose(ii);
    }
  }
  for (u32 k = from; k < norder; k++)
    if (fixup_one((i32)order[k])) return 1;
  for (u32 k = from; k < norder; k++)
    if (weak_pass((i32)order[k])) return 1;
  for (u32 k = from; k < norder; k++) {
    struct image *im = &imgs[order[k]];
    im->objc = (u8)has_objc(im);
    protect_image(im);
  }
  return 0;
}

static void notify_added(u32 from) {
  for (u32 k = from; k < norder; k++) {
    struct image *im = &imgs[order[k]];
    for (u32 c = 0; c < nadd; c++) ((add_fn)add_cbs[c])((const void *)im->mh, (i64)im->slide);
  }
  if (objc_mapped) {
    const char *paths[MAX_IMAGES];
    const void *mhs[MAX_IMAGES];
    u32 n = 0;
    for (u32 k = from; k < norder; k++)
      if (imgs[order[k]].objc) paths[n] = imgs[order[k]].path, mhs[n] = (const void *)imgs[order[k]].mh, n++;
    if (n) ((objc_mapped_fn)objc_mapped)(n, paths, mhs);
  }
}

typedef void (*init_fn)(int, char **, char **, char **, const struct program_vars *);

static void run_inits_of(struct image *im) {
  if (objc_init && im->objc) ((objc_init_fn)objc_init)(im->path, (const void *)im->mh);
  for (u32 si = 0; si < im->nsegs; si++)
    for (u32 k = 0; k < im->segs[si].nsects; k++) {
      struct sect s;
      get_sect(im, si, k, &s);
      if (s.type == S_MOD_INIT_FUNC_POINTERS) {
        if (s.size % 8) malformed("initializer section", im);
        for (u64 j = 0; j < s.size / 8; j++) {
          u64 pc = ((const u64 *)s.addr)[j];
          if (pc < im->map_lo || pc >= im->map_lo + im->map_len) malformed("initializer outside image", im);
          ((init_fn)pc)(g_argc, g_argv, g_envp, g_apple, &g_vars);
        }
      } else if (s.type == S_INIT_FUNC_OFFSETS) {
        if (s.size % 4) malformed("initializer offsets", im);
        for (u64 j = 0; j < s.size / 4; j++) {
          u64 off = ((const u32 *)s.addr)[j];
          if (off >= im->map_len) malformed("initializer offset", im);
          ((init_fn)(im->mh + off))(g_argc, g_argv, g_envp, g_apple, &g_vars);
        }
      }
    }
}

/* Bottom-up: dependencies (not upward ones) before the image itself. */
static void init_tree(i32 ii, u32 depth) {
  if (ii < 0 || depth > MAX_IMAGES) return;
  struct image *im = &imgs[ii];
  if (im->inited || im->dyld_self) return;
  im->inited = 1; /* cycles: mark first, as dyld does */
  for (u32 d = 0; d < im->ndeps; d++)
    if (im->deps[d].kind != DEP_UPWARD) init_tree(im->deps[d].img, depth + 1);
  register_tlv(ii);
  run_inits_of(im);
}

/* ---- self image --------------------------------------------------------------- */
static void setup_self(u64 mh) {
  i32 ii = new_image();
  struct image *im = &imgs[ii];
  const char *p = "/usr/lib/dyld";
  for (u64 k = 0; k <= slen(p); k++) im->path[k] = p[k];
  /* The kernel mapped dyld; its file bytes (for the export trie) come from the store. */
  const u8 *data;
  u64 dlen;
  u32 kind;
  if (!store_find(p, &data, &dlen, &kind) || kind != 3 || dlen < 32) malformed("dyld is not in the store", 0);
  im->file = data;
  im->file_size = dlen;
  parse(im);
  u64 lo = ~0ul, hi = 0;
  for (u32 i = 0; i < im->nsegs; i++) {
    struct seg *s = &im->segs[i];
    if (!seg_mapped(s)) continue;
    if (s->fileoff == 0 && s->filesize) im->slide = mh - s->vmaddr;
    if (s->vmaddr < lo) lo = s->vmaddr;
    if (s->vmaddr + s->vmsize > hi) hi = s->vmaddr + s->vmsize;
  }
  for (u32 i = 0; i < 32; i++)
    if (((const u8 *)mh)[i] != data[i]) malformed("mapped dyld differs from the store", im);
  im->mh = mh;
  im->map_lo = lo + im->slide;
  im->map_len = hi - lo;
  im->dyld_self = 1;
  im->fixed = 1;
  im->inited = 1;
  im->global = 0;
  self_img = ii;
}

static const char *main_path(void) { return norder ? imgs[order[0]].path : "/"; }

/* ---- launch -------------------------------------------------------------------- */
void dyld_main(const u8 *h, u64 *block) __attribute__((noreturn));
void dyld_main(const u8 *h, u64 *block) {
  pid = dyld_sys(SYS_GETPID, 0, 0, 0, 0, 0, 0);
  if (rd32(h) != H_MAGIC || rd16(h + 4) != 0 || rd16(h + 6) != H_SIZE) malformed("handoff", 0);
  u32 total = rd32(h + 8);
  hflags = rd32(h + 12);
  page_size = rd64(h + 16);
  store = (const u8 *)rd64(h + 24);
  store_size = rd64(h + 32);
  arena_next = rd64(h + 40);
  arena_end = arena_next + rd64(h + 48);
  u32 mpo = rd32(h + 56), mpl = rd32(h + 60);
  u64 self_mh = rd64(h + 64);
  if (total < H_SIZE || total > 0x4000 || (hflags & ~H_FLAG_LAZY) || page_size != 0x4000 ||
      !inside(mpo, mpl, total) || mpl == 0 || mpl >= MAX_PATH || (arena_next & (page_size - 1)))
    malformed("handoff fields", 0);

  g_argc = (int)block[0];
  g_argv = (char **)(block + 1);
  g_envp = g_argv + g_argc + 1;
  char **e = g_envp;
  while (*e) e++;
  g_apple = e + 1;
  g_progname = g_argc ? g_argv[0] : "";

  setup_self(self_mh);

  char mp[MAX_PATH];
  for (u32 k = 0; k < mpl; k++) mp[k] = (char)h[mpo + k];
  mp[mpl] = 0;
  const u8 *data;
  u64 dlen;
  u32 kind;
  in_launch = 1;
  if (!store_find(mp, &data, &dlen, &kind) || kind != 1) {
    prefix();
    os_("main executable not found: ");
    os_(mp);
    oc('\n');
    die_reason(DYLD_LIBRARY_MISSING, mp);
  }
  i32 mi = new_image();
  struct image *m = &imgs[mi];
  for (u32 k = 0; k <= mpl; k++) m->path[k] = mp[k];
  m->file = data;
  m->file_size = dlen;
  m->is_main = 1;
  parse(m);
  if (m->filetype != MH_EXECUTE) malformed("main image is not an executable", m);
  map_image(m);
  order[norder++] = (u32)mi;
  m->global = 1;

  load_deps(mi);
  link_new(0);
  g_vars.mh = (const void *)m->mh;
  g_vars.argc = &g_argc;
  g_vars.argv = &g_argv;
  g_vars.envp = &g_envp;
  g_vars.progname = &g_progname;
  notify_added(0);
  init_tree(mi, 0);
  in_launch = 0;

  int r = dyld_call_main(g_argc, g_argv, g_envp, g_apple, m->mh + m->entryoff);
  struct sym ex;
  if (find_flat("_exit", &ex, -1)) ((void (*)(int))ex.addr)(r);
  dyld_sys(SYS_EXIT, r, 0, 0, 0, 0, 0);
  for (;;) {
  }
}

/* Lazy binding entry (dyld_stub_binder in dyld.S). cache = &__dyld_private of the caller. */
u64 dyld_lazy_bind(u64 cache, u64 off);
__attribute__((visibility("hidden"))) u64 dyld_lazy_bind(u64 cache, u64 off) {
  for (u32 k = 0; k < norder; k++) {
    struct image *im = &imgs[order[k]];
    if (cache < im->map_lo || cache >= im->map_lo + im->map_len) continue;
    /* Find which lazy pointer the entry names, bind it, and return its new value. */
    struct rd r = {im->file + im->lazy_off, im->file + im->lazy_off + im->lazy_size, im};
    if (off >= im->lazy_size) malformed("lazy bind offset", im);
    /* Decode the segment/offset of this entry to read the pointer back after binding. */
    r.p += off;
    u64 segi = ~0ul, soff = 0;
    while (r.p < r.end) {
      u8 b = *r.p++;
      u8 op = b & 0xf0, imm = b & 0x0f;
      if (op == 0x70) {
        segi = imm, soff = uleb(&r);
        break;
      }
      if (op == 0x20 || op == 0x80) uleb(&r);
      else if (op == 0x60) sleb(&r);
      else if (op == 0x40) {
        while (r.p < r.end && *r.p) r.p++;
        r.p++;
      } else if (op == 0x00 || op == 0x90) break;
    }
    if (segi == ~0ul) malformed("lazy bind entry", im);
    if (do_bind_stream((i32)order[k], im->lazy_off, im->lazy_size, 1, off)) die_reason(soft_code, 0);
    /* The lazy pointer lives in a writable segment: binding wrote it directly. */
    return *fix_loc(im, segi, soff);
  }
  unsupported("lazy_bind_unknown_image", 0);
}

/* ---- dlfcn --------------------------------------------------------------------- */
static i32 image_at(u64 addr) {
  for (u32 k = 0; k < norder; k++) {
    struct image *im = &imgs[order[k]];
    if (addr >= im->map_lo && addr < im->map_lo + im->map_len) return (i32)order[k];
  }
  if (self_img >= 0 && addr >= imgs[self_img].map_lo && addr < imgs[self_img].map_lo + imgs[self_img].map_len)
    return self_img;
  return -1;
}
static void set_dlerror(const char *a, const char *b) {
  u32 n = 0;
  for (const char *s = a; *s && n < sizeof dlerr - 1; s++) dlerr[n++] = *s;
  for (const char *s = b; s && *s && n < sizeof dlerr - 1; s++) dlerr[n++] = *s;
  dlerr[n] = 0;
  dlerr_set = 1;
}
static void dlerr_cat(const char *t) {
  u64 n = slen(dlerr);
  while (*t && n < sizeof dlerr - 1) dlerr[n++] = *t++;
  dlerr[n] = 0;
}
static void dlerr_hex(u64 v) {
  char b[19];
  int i = 18;
  b[i] = 0;
  do {
    b[--i] = "0123456789abcdef"[v & 15];
    v >>= 4;
  } while (v);
  b[--i] = 'x';
  b[--i] = '0';
  dlerr_cat(b + i);
}
/* dyld's forms: "dlsym(0x..., name): symbol not found", "dlclose(0x...): invalid handle". */
static void dlerr_handle(const char *fn, void *h, const char *sym, const char *what) {
  set_dlerror(fn, "(");
  dlerr_hex((u64)h);
  if (sym) {
    dlerr_cat(", ");
    dlerr_cat(sym);
  }
  dlerr_cat("): ");
  dlerr_cat(what);
}
static void *handle_of(i32 ii) { return (void *)&imgs[ii]; }
static i32 image_of_handle(void *h) {
  u64 a = (u64)h, b = (u64)&imgs[0];
  if (a < b || a >= b + sizeof imgs || (a - b) % sizeof imgs[0]) return -1;
  i32 ii = (i32)((a - b) / sizeof imgs[0]);
  return imgs[ii].used ? ii : -1;
}

static void unref_tree(i32 ii, u32 depth);

void *dlopen(const char *path, int mode);
void *dlopen(const char *path, int mode) {
  dlerr_set = 0;
  if (!path) return handle_of(main_img());
  i32 caller = image_at((u64)__builtin_return_address(0));
  char full[MAX_PATH];
  const u8 *data;
  u64 dlen;
  i32 have = find_loaded_path(path);
  if (have < 0 && resolve(path, caller, full, &data, &dlen)) have = find_loaded_path(full);
  if (have == self_img && have >= 0) return handle_of(have);
  if (have >= 0) {
    imgs[have].refs++; /* RTLD_NOLOAD handles are counted too; dlclose them */
    if (mode & RTLD_GLOBAL) imgs[have].global = 1;
    if (mode & RTLD_NODELETE) imgs[have].nodelete = 1;
    return handle_of(have);
  }
  if (mode & RTLD_NOLOAD) return 0;
  u32 from = norder;
  u32 seq0 = seqno;
  soft = 1;
  soft_failed = 0;
  int missing = 0;
  i32 ii = load_one(path, caller, &missing);
  /* dyld's form: dlopen(path, 0x0001): <reason> */
  char num[7] = {'0', 'x', 0, 0, 0, 0, 0};
  for (u32 q = 0; q < 4; q++) num[2 + q] = "0123456789ABCDEF"[((u32)mode >> (12 - 4 * q)) & 15];
  if (ii < 0) {
    set_dlerror("dlopen(", path);
    dlerr_cat(", ");
    dlerr_cat(num);
    dlerr_cat("): tried: ");
    dlerr_cat(tried);
    soft = 0;
    return 0;
  }
  int bad = load_deps(ii) || link_new(from);
  soft = 0;
  if (bad || soft_failed) {
    /* The load error was written as "dyld[pid]: <reason>"; dlerror says whose dlopen. */
    char why[sizeof dlerr];
    const char *r = dlerr;
    while (*r && !(r[0] == ']' && r[1] == ':' && r[2] == ' ')) r++;
    r = *r ? r + 3 : dlerr;
    u32 n = 0;
    while (r[n] && n < sizeof why - 1) why[n] = r[n], n++;
    why[n] = 0;
    set_dlerror("dlopen(", path);
    dlerr_cat(", ");
    dlerr_cat(num);
    dlerr_cat("): ");
    dlerr_cat(why);
    /* Roll back everything this call mapped. */
    for (u32 k = from; k < norder; k++) {
      struct image *im = &imgs[order[k]];
      if (im->mapped) dunmap(im->map_lo, im->map_len);
      im->used = 0;
    }
    for (u32 k = 0; k < nip; k++)
      if (ip_owner[k] >= 0 && !imgs[ip_owner[k]].used) ip_owner[k] = -1, ip_replacee[k] = 0;
    norder = from;
    (void)seq0;
    return 0;
  }
  for (u32 k = from; k < norder; k++) {
    imgs[order[k]].from_dlopen = 1;
    imgs[order[k]].global = !(mode & RTLD_LOCAL); /* Darwin's default is RTLD_GLOBAL */
  }
  /* Every dlopen'ed dependency is held once by each new image that links it. */
  for (u32 k = from; k < norder; k++) {
    struct image *im = &imgs[order[k]];
    for (u32 d = 0; d < im->ndeps; d++) {
      i32 t = im->deps[d].img;
      if (t >= 0 && t != self_img && imgs[t].from_dlopen) imgs[t].refs++;
    }
  }
  imgs[ii].refs++;
  if (mode & RTLD_NODELETE) imgs[ii].nodelete = 1;
  notify_added(from);
  init_tree(ii, 0);
  return handle_of(ii);
}

static int dlsym_in_tree(i32 ii, const char *name, struct sym *out) {
  /* The image, then its dependencies breadth first (dlsym on a handle). */
  i32 q[MAX_IMAGES];
  u32 h = 0, t = 0;
  q[t++] = ii;
  while (h < t) {
    i32 c = q[h++];
    if (find_in_image(c, name, out, 0)) return 1;
    for (u32 d = 0; d < imgs[c].ndeps; d++) {
      i32 x = imgs[c].deps[d].img;
      if (x < 0) continue;
      int seen = 0;
      for (u32 k = 0; k < t; k++)
        if (q[k] == x) seen = 1;
      if (!seen && t < MAX_IMAGES) q[t++] = x;
    }
  }
  return 0;
}

void *dlsym(void *handle, const char *symbol);
void *dlsym(void *handle, const char *symbol) {
  char name[MAX_PATH];
  u64 n = slen(symbol);
  if (n + 2 > sizeof name) {
    set_dlerror("dlsym: symbol name too long", 0);
    return 0;
  }
  name[0] = '_';
  for (u64 k = 0; k <= n; k++) name[k + 1] = symbol[k];
  i32 caller = image_at((u64)__builtin_return_address(0));
  struct sym s;
  int ok = 0;
  if (handle == RTLD_DEFAULT) ok = find_flat(name, &s, -1);
  else if (handle == RTLD_NEXT) ok = caller >= 0 && find_flat(name, &s, caller);
  else if (handle == RTLD_SELF) ok = caller >= 0 && (find_in_image(caller, name, &s, 0) || find_flat(name, &s, caller));
  else if (handle == RTLD_MAIN_ONLY) ok = find_in_image(main_img(), name, &s, 0);
  else {
    i32 ii = image_of_handle(handle);
    if (ii < 0) {
      dlerr_handle("dlsym", handle, symbol, "invalid handle");
      return 0;
    }
    ok = dlsym_in_tree(ii, name, &s);
  }
  if (!ok) {
    dlerr_handle("dlsym", handle, symbol, "symbol not found");
    return 0;
  }
  return (void *)interpose(s.addr, caller);
}

static void unload(i32 ii) {
  struct image *im = &imgs[ii];
  for (u32 c = 0; c < nrem; c++) ((add_fn)rem_cbs[c])((const void *)im->mh, (i64)im->slide);
  if (objc_unmapped && im->objc) ((objc_init_fn)objc_unmapped)(im->path, (const void *)im->mh);
  dunmap(im->map_lo, im->map_len);
  u32 k = 0;
  while (k < norder && order[k] != (u32)ii) k++;
  for (; k + 1 < norder; k++) order[k] = order[k + 1];
  if (norder) norder--;
  for (u32 j = 0; j < nip; j++)
    if (ip_owner[j] == ii) ip_owner[j] = -1, ip_replacee[j] = 0;
  im->used = 0;
  im->mapped = 0;
}

static void unref_tree(i32 ii, u32 depth) {
  if (ii < 0 || ii == self_img || depth > MAX_IMAGES) return;
  struct image *im = &imgs[ii];
  if (!im->from_dlopen || im->nodelete) return;
  if (--im->refs > 0) return;
  /* Unload the image, then release what it held. Objective-C images stay, as on macOS. */
  if (im->objc) {
    im->refs = 1;
    return;
  }
  i32 deps[MAX_DEPS];
  u32 nd = im->ndeps;
  for (u32 d = 0; d < nd; d++) deps[d] = im->deps[d].img;
  unload(ii);
  for (u32 d = 0; d < nd; d++) unref_tree(deps[d], depth + 1);
}

int dlclose(void *handle);
int dlclose(void *handle) {
  i32 ii = image_of_handle(handle);
  if (ii < 0) {
    dlerr_handle("dlclose", handle, 0, "invalid handle");
    return -1;
  }
  if (ii == self_img || !imgs[ii].from_dlopen) return 0;
  if (imgs[ii].refs <= 0) {
    dlerr_handle("dlclose", handle, 0, "invalid handle");
    return -1;
  }
  unref_tree(ii, 0);
  return 0;
}

char *dlerror(void);
char *dlerror(void) {
  if (!dlerr_set) return 0;
  dlerr_set = 0;
  return dlerr;
}

struct dl_info {
  const char *dli_fname;
  void *dli_fbase;
  const char *dli_sname;
  void *dli_saddr;
};
int dladdr(const void *addr, struct dl_info *info);
int dladdr(const void *addr, struct dl_info *info) {
  i32 ii = image_at((u64)addr);
  if (ii < 0) return 0;
  struct image *im = &imgs[ii];
  info->dli_fname = im->path;
  info->dli_fbase = (void *)im->mh;
  info->dli_sname = 0;
  info->dli_saddr = 0;
  /* Nearest external defined symbol at or below addr, from the symbol table. */
  u64 best = 0;
  for (u32 i = 0; i < im->nsyms; i++) {
    const u8 *nl = im->file + im->symoff + (u64)i * 16;
    u8 type = nl[4];
    if ((type & 0xe) != 0xe || !(type & 1) || (type & 0xe0)) continue; /* N_SECT|N_EXT, no stab */
    u64 v = rd64(nl + 8) + im->slide, so = rd32(nl);
    if (v > (u64)addr || v < best || so >= im->strsize) continue;
    if (cstr_in(im->file + im->stroff, im->strsize, so) < 0) continue;
    best = v;
    const char *nm = (const char *)(im->file + im->stroff + so);
    info->dli_sname = nm[0] == '_' ? nm + 1 : nm;
    info->dli_saddr = (void *)v;
  }
  return 1;
}

/* ---- _dyld_* --------------------------------------------------------------------- */
u32 _dyld_image_count(void);
u32 _dyld_image_count(void) { return norder; }
const void *_dyld_get_image_header(u32 i);
const void *_dyld_get_image_header(u32 i) { return i < norder ? (const void *)imgs[order[i]].mh : 0; }
i64 _dyld_get_image_vmaddr_slide(u32 i);
i64 _dyld_get_image_vmaddr_slide(u32 i) { return i < norder ? (i64)imgs[order[i]].slide : 0; }
const char *_dyld_get_image_name(u32 i);
const char *_dyld_get_image_name(u32 i) { return i < norder ? imgs[order[i]].path : 0; }
const void *_dyld_get_prog_image_header(void);
const void *_dyld_get_prog_image_header(void) { return norder ? (const void *)imgs[order[0]].mh : 0; }
const void *dyld_image_header_containing_address(const void *a);
const void *dyld_image_header_containing_address(const void *a) {
  i32 ii = image_at((u64)a);
  return ii >= 0 ? (const void *)imgs[ii].mh : 0;
}
const char *dyld_image_path_containing_address(const void *a);
const char *dyld_image_path_containing_address(const void *a) {
  i32 ii = image_at((u64)a);
  return ii >= 0 ? imgs[ii].path : 0;
}

void _dyld_register_func_for_add_image(add_fn f);
void _dyld_register_func_for_add_image(add_fn f) {
  if (nadd >= MAX_NOTIFY) unsupported("too_many_notifiers", 0);
  add_cbs[nadd++] = (u64)f;
  for (u32 k = 0; k < norder; k++) f((const void *)imgs[order[k]].mh, (i64)imgs[order[k]].slide);
}
void _dyld_register_func_for_remove_image(add_fn f);
void _dyld_register_func_for_remove_image(add_fn f) {
  if (nrem >= MAX_NOTIFY) unsupported("too_many_notifiers", 0);
  rem_cbs[nrem++] = (u64)f;
}

void _dyld_objc_notify_register(objc_mapped_fn mapped, objc_init_fn init, objc_init_fn unmapped);
void _dyld_objc_notify_register(objc_mapped_fn mapped, objc_init_fn init, objc_init_fn unmapped) {
  if (objc_mapped) unsupported("objc_notify_twice", 0);
  objc_mapped = (u64)mapped;
  objc_init = (u64)init;
  objc_unmapped = (u64)unmapped;
  /* Images already mapped: one batch, then init for those whose initializers have run. */
  const char *paths[MAX_IMAGES];
  const void *mhs[MAX_IMAGES];
  u32 n = 0;
  for (u32 k = 0; k < norder; k++)
    if (imgs[order[k]].objc) paths[n] = imgs[order[k]].path, mhs[n] = (const void *)imgs[order[k]].mh, n++;
  if (n) mapped(n, paths, mhs);
  for (u32 k = 0; k < norder; k++)
    if (imgs[order[k]].objc && imgs[order[k]].inited) init(imgs[order[k]].path, (const void *)imgs[order[k]].mh);
}

int _NSGetExecutablePath(char *buf, u32 *size);
int _NSGetExecutablePath(char *buf, u32 *size) {
  const char *p = main_path();
  u32 n = (u32)slen(p) + 1;
  if (*size < n) {
    *size = n;
    return -1;
  }
  for (u32 k = 0; k < n; k++) buf[k] = p[k];
  return 0;
}
