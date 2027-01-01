/* R01 port tests (original, Apache-2.0). Links port/src/{dyld_glue,lock,
   platform}.c with the L02/L06 test stubs, for aarch64-linux, run under
   qemu-aarch64. The images under test (IMG0..IMG2, embedded with .incbin)
   are mapped segment by segment into an arena, as dyld lays them out, and
   the port answers are printed for tests/port/run.py to check against its
   own reading of the same files.
     test sections | sdk | callbacks | lock          positive scenarios
     test callbacks_v3 | lock_foreign_unlock          negative: must trap
     test retain_release RETAIN RELEASE TEXTSIZE      objc_retain/objc_release fast
                                                      paths, run from a copy of libobjc __TEXT
     test trampoline IMPL START LAST TEXTSIZE         a block trampoline laid out from
                                                      port/src/trampolines.c's answers
     test trampoline_whole_text ...                   same, laid out from the whole
                                                      __TEXT (upstream's answer): must fail
   Offsets are hex, relative to the start of libobjc's __TEXT (file offset 0). */
#include <stdint.h>
#include <stdbool.h>
#include <string.h>
#include <mach-o/loader.h>
#include <mach-o/dyld_priv.h>
#include <os/lock_private.h>

/* ---- freestanding runtime ------------------------------------------------ */
static long sys3(long n, long a, long b, long c) {
    register long x0 __asm__("x0") = a, x1 __asm__("x1") = b, x2 __asm__("x2") = c,
                  x8 __asm__("x8") = n;
    __asm__ volatile("svc #0" : "+r"(x0) : "r"(x1), "r"(x2), "r"(x8) : "memory");
    return x0;
}
static long sys6(long n, long a, long b, long c, long d, long e, long f) {
    register long x0 __asm__("x0") = a, x1 __asm__("x1") = b, x2 __asm__("x2") = c,
                  x3 __asm__("x3") = d, x4 __asm__("x4") = e, x5 __asm__("x5") = f,
                  x8 __asm__("x8") = n;
    __asm__ volatile("svc #0" : "+r"(x0) : "r"(x1), "r"(x2), "r"(x3), "r"(x4), "r"(x5), "r"(x8)
                     : "memory");
    return x0;
}
/* Anonymous RWX mapping aligned to 16 KiB, the Darwin arm64 page (qemu-user
   honours PROT_EXEC; its host pages may be 4 KiB). */
static uint8_t *map_rwx(unsigned long len) {
    long r = sys6(222, 0, (long)(len + 16384), 7, 0x22, -1, 0);
    if (r < 0 && r > -4096) return 0;
    return (uint8_t *)(((unsigned long)r + 16383) & ~16383UL);
}
static char obuf[1 << 16];
static unsigned long opos;
static void out(const char *s) { while (*s) obuf[opos++] = *s++; }
static void outhex(uint64_t v) {
    out("0x");
    char t[17]; for (int i = 0; i < 16; i++) t[i] = "0123456789abcdef"[(v >> (60 - 4 * i)) & 15];
    t[16] = 0; out(t);
}
static void outdec(long v) {
    char t[24]; int n = 0; if (v < 0) { out("-"); v = -v; }
    do t[n++] = (char)('0' + v % 10), v /= 10; while (v);
    while (n) { char c[2] = {t[--n], 0}; out(c); }
}
static __attribute__((noreturn)) void finish(int code) {
    sys3(64, 1, (long)obuf, (long)opos);
    sys3(93, code, 0, 0);
    __builtin_unreachable();
}
void test_fail(const char *what) { out("FAIL "); out(what); out("\n"); finish(1); }
void tirol_objc_unsupported(const char *what) { out("trap "); out(what); out("\n"); finish(3); }

void *memcpy(void *d, const void *s, size_t n) { char *a = d; const char *b = s; while (n--) *a++ = *b++; return d; }
void *memset(void *d, int c, size_t n) { char *a = d; while (n--) *a++ = (char)c; return d; }
int strncmp(const char *a, const char *b, size_t n) {
    for (; n; n--, a++, b++) { if (*a != *b) return (unsigned char)*a - (unsigned char)*b; if (!*a) return 0; }
    return 0;
}
int strcmp(const char *a, const char *b) {
    for (; *a && *a == *b; a++, b++) {}
    return (unsigned char)*a - (unsigned char)*b;
}
size_t strlen(const char *s) { size_t n = 0; while (s[n]) n++; return n; }
void *_NSConcreteGlobalBlock[32];
void *_NSConcreteStackBlock[32];

/* ---- images ---------------------------------------------------------------- */
#define INCBIN(sym, path) __asm__(".section .rodata\n.balign 16\n" #sym ":\n.incbin \"" path "\"\n" #sym "_end:\n.previous\n"); \
    extern const uint8_t sym[], sym##_end[];
INCBIN(img0, IMG0)
INCBIN(img1, IMG1)
INCBIN(img2, IMG2)
static const char *const paths[3] = {"/usr/lib/libobjc.A.dylib", "/tirol/fixture14.dylib", "/tirol/fixture1012.dylib"};
static uint8_t arena[3][4 << 20] __attribute__((aligned(16384)));
static const struct mach_header *mh[3];

static const struct mach_header *map(int i, const uint8_t *file, const uint8_t *end) {
    const struct mach_header_64 *h = (const void *)file;
    const uint8_t *lc = file + sizeof *h;
    uint64_t base = ~0ull;
    for (uint32_t k = 0; k < h->ncmds; k++, lc += ((const struct load_command *)lc)->cmdsize) {
        const struct segment_command_64 *sg = (const void *)lc;
        if (sg->cmd == LC_SEGMENT_64 && sg->fileoff == 0 && sg->filesize) base = sg->vmaddr;
    }
    lc = file + sizeof *h;
    for (uint32_t k = 0; k < h->ncmds; k++, lc += ((const struct load_command *)lc)->cmdsize) {
        const struct segment_command_64 *sg = (const void *)lc;
        if (sg->cmd != LC_SEGMENT_64 || !sg->filesize) continue;
        if (sg->vmaddr - base + sg->vmsize > sizeof arena[i] || file + sg->fileoff + sg->filesize > end)
            test_fail("image_too_big");
        memcpy(arena[i] + (sg->vmaddr - base), file + sg->fileoff, sg->filesize);
    }
    return (const struct mach_header *)arena[i];
}

/* ---- stubs' test hooks ----------------------------------------------------- */
extern const struct mach_header *stub_prog_header;
int stub_dyld_registrations(void);
void stub_dyld_map(unsigned, const char *const[], const struct mach_header *const[]);
void stub_dyld_init(const char *, const struct mach_header *);
void stub_dyld_unmap(const char *, const struct mach_header *);
void stub_set_self_port(uint32_t);

/* ---- scenarios -------------------------------------------------------------- */
static void sections(void) {
    for (int i = 0; i < 3; i++) {
        for (int k = 0; k < _dyld_section_location_count; k++) {
            struct _dyld_section_info_result r = _dyld_lookup_section_info(mh[i], NULL, k);
            out("sect "); outdec(i); out(" "); outdec(k); out(" ");
            outdec(r.buffer ? (long)((const uint8_t *)r.buffer - (const uint8_t *)mh[i]) : -1);
            out(" "); outdec((long)r.bufferSize); out("\n");
        }
        uuid_t u;
        out("uuid "); outdec(i); out(" ");
        if (_dyld_get_image_uuid(mh[i], u)) for (int b = 0; b < 16; b++) { char c[3] = {"0123456789abcdef"[u[b] >> 4], "0123456789abcdef"[u[b] & 15], 0}; out(c); }
        else out("none");
        out("\n");
    }
}

static void sdk(void) {
    static const struct { const char *name; dyld_build_version_t v; } q[] = {
        {"macOS_10_11", dyld_platform_version_macOS_10_11},
        {"macOS_10_13", dyld_platform_version_macOS_10_13},
        {"fall_2018", dyld_fall_2018_os_versions},
        {"fall_2020", dyld_fall_2020_os_versions},
        {"iOS_10_0", dyld_platform_version_iOS_10_0},
        {"macOS_14_0", {1, 0x000e0000}},
        {"macOS_15_0", {1, 0x000f0000}},
    };
    for (int i = 1; i < 3; i++) {
        stub_prog_header = mh[i];
        out("platform "); outdec(i); out(" "); outdec(dyld_get_active_platform()); out("\n");
        for (unsigned k = 0; k < sizeof q / sizeof q[0]; k++) {
            out("sdk "); outdec(i); out(" "); out(q[k].name); out(" ");
            outdec(dyld_program_sdk_at_least(q[k].v)); out(" ");
            outdec(dyld_program_minos_at_least(q[k].v)); out("\n");
        }
    }
}

static unsigned seen_mapped, seen_init, seen_unmapped;
static void cb_mapped(unsigned n, const struct _dyld_objc_notify_mapped_info infos[],
                      _dyld_objc_mark_image_mutable mark) {
    for (unsigned i = 0; i < n; i++) {
        out("mapped "); outdec(seen_mapped); out(" "); out(infos[i].path);
        out(infos[i].mh == mh[seen_mapped] ? " mh=ok" : " mh=BAD");
        out(infos[i].sectionLocationMetadata == NULL ? " meta=null" : " meta=BAD");
        out(infos[i].dyldObjCRefsOptimized == 0 ? " optimized=0\n" : " optimized=BAD\n");
        mark(i);
        seen_mapped++;
    }
}
static void cb_init(const struct _dyld_objc_notify_mapped_info *info) {
    out("init "); out(info->path); out(info->mh == mh[seen_init] ? " mh=ok\n" : " mh=BAD\n");
    seen_init++;
}
static void cb_unmapped(const char *path, const struct mach_header *m) {
    out("unmapped "); out(path); out(m == mh[2] ? " mh=ok\n" : " mh=BAD\n");
    seen_unmapped++;
}
static void cb_patch(const struct mach_header *a, void *b, const struct mach_header *c, const void *d) {
    (void)a; (void)b; (void)c; (void)d; test_fail("patch_called");
}

/* objc4 registers from a stack frame that is gone by the time dyld calls
   back (objc-os.mm _objc_init); do the same, then overwrite that stack. */
__attribute__((noinline)) static void register_from_stack(uintptr_t version) {
    _dyld_objc_callbacks_v4 cbs = {version, cb_mapped, cb_init, cb_unmapped, cb_patch};
    _dyld_objc_register_callbacks((_dyld_objc_callbacks *)&cbs);
}
__attribute__((noinline)) static void clobber_stack(void) {
    volatile uint8_t junk[512];
    for (unsigned i = 0; i < sizeof junk; i++) junk[i] = 0xa5;
}

static void callbacks(uintptr_t version) {
    register_from_stack(version);
    clobber_stack();
    out("registrations "); outdec(stub_dyld_registrations()); out("\n");
    stub_dyld_map(3, paths, mh);
    for (int i = 0; i < 3; i++) stub_dyld_init(paths[i], mh[i]);
    stub_dyld_unmap(paths[2], mh[2]);
    out("counts "); outdec(seen_mapped); out(" "); outdec(seen_init); out(" "); outdec(seen_unmapped); out("\n");
}

static void lock(bool foreign_unlock) {
    os_unfair_recursive_lock l = OS_UNFAIR_RECURSIVE_LOCK_INIT;
    stub_set_self_port(0x103);
    os_unfair_recursive_lock_lock(&l);
    os_unfair_recursive_lock_lock(&l);
    out("depth_after_two_locks "); outdec(l.ourl_count); out("\n");
    out("owned_by_a "); outdec(os_unfair_recursive_lock_owned(&l)); out("\n");
    stub_set_self_port(0x207);
    out("owned_by_b "); outdec(os_unfair_recursive_lock_owned(&l)); out("\n");
    out("trylock_b "); outdec(os_unfair_recursive_lock_trylock(&l)); out("\n");
    out("tryunlock4objc_b "); outdec(os_unfair_recursive_lock_tryunlock4objc(&l)); out("\n");
    if (foreign_unlock) os_unfair_recursive_lock_unlock(&l); /* must trap */
    stub_set_self_port(0x103);
    os_unfair_recursive_lock_unlock(&l);
    out("word_after_one_unlock "); outhex(l.ourl_lock._os_unfair_lock_opaque); out("\n");
    out("tryunlock4objc_a "); outdec(os_unfair_recursive_lock_tryunlock4objc(&l)); out("\n");
    out("word_after_release "); outhex(l.ourl_lock._os_unfair_lock_opaque); out("\n");
    stub_set_self_port(0x207);
    out("trylock_b_after "); outdec(os_unfair_recursive_lock_trylock(&l)); out("\n");
    os_unfair_lock_assert_owner(&l.ourl_lock);
    os_unfair_recursive_lock_unlock(&l);
    os_unfair_lock_assert_not_owner(&l.ourl_lock);
    out("lock done\n");
}

/* ---- retain/release fast paths ------------------------------------------ */
/* Packed arm64 isa (upstream isa.h, non-ptrauth): class in bits 3..35, magic
   0x1a in 36..41, has_sidetable_rc bit 44, extra_rc from bit 45. The class's
   `bits` word (4th pointer) has FAST_HAS_DEFAULT_RR (bit 2). */
#define T_MAGIC 0x000001a000000001ULL
#define T_RC_ONE (1ULL << 45)
static uint64_t fake_class[8] __attribute__((aligned(16)));
static uint64_t fake_object[2] __attribute__((aligned(16)));
static uint8_t *text_copy(unsigned long size) {
    uint8_t *t = map_rwx(size);
    if (!t) test_fail("mmap_text");
    memcpy(t, img0, size);
    return t;
}
static void retain_release(unsigned long retain, unsigned long release, unsigned long size) {
    uint8_t *t = text_copy(size);
    if ((uint64_t)fake_class & ~0x0000000ffffffff8ULL) test_fail("class_above_isa_mask");
    fake_class[4] = 1u << 2;
    fake_object[0] = (uint64_t)fake_class | T_MAGIC | T_RC_ONE;   /* extra_rc 1 */
    void *(*rt)(void *) = (void *(*)(void *))(t + retain);
    void (*rl)(void *) = (void (*)(void *))(t + release);
    void *r = rt(fake_object);
    out("retain "); out(r == fake_object ? "self" : "other"); out(" rc ");
    outdec((long)(fake_object[0] >> 45)); out(" class ");
    out((fake_object[0] & 0x0000000ffffffff8ULL) == (uint64_t)fake_class ? "ok" : "bad"); out("\n");
    rl(fake_object);
    out("release rc "); outdec((long)(fake_object[0] >> 45)); out("\n");
}

/* ---- block trampolines --------------------------------------------------- */
const char *tirol_test_tramp_impl, *tirol_test_tramp_start, *tirol_test_tramp_last;
void *tirol_tramp_dlopen(const char *, int);
void *tirol_tramp_dlsym(void *, const char *);
const struct mach_header *tirol_tramp_image(const void *);
uint8_t *tirol_tramp_segment(const struct mach_header_64 *, const char *, unsigned long *);
#define T_PAGE 16384UL
struct fake_block { void *isa; int flags, reserved; void *(*invoke)(void *, void *); };
static void *seen_block, *seen_self;
static void *invoke(void *block, void *self) { seen_block = block; seen_self = self; return (void *)0x5a; }
static void trampoline(unsigned long impl, unsigned long start, unsigned long last,
                       unsigned long size, bool whole_text) {
    uint8_t *t = text_copy(size);
    tirol_test_tramp_impl = (const char *)t + impl;
    tirol_test_tramp_start = (const char *)t + start;
    tirol_test_tramp_last = (const char *)t + last;
    /* objc-block-trampolines.mm's lookups, in its order */
    void *h = tirol_tramp_dlopen("/usr/lib/libobjc-trampolines.dylib", 0);
    const char *im = tirol_tramp_dlsym(h, "_objc_blockTrampolineImpl");
    const char *st = tirol_tramp_dlsym(h, "_objc_blockTrampolineStart");
    const char *la = tirol_tramp_dlsym(h, "_objc_blockTrampolineLast");
    unsigned long segsize = 0;
    uint8_t *seg = tirol_tramp_segment((const struct mach_header_64 *)tirol_tramp_image(im), "__TEXT", &segsize);
    if (whole_text) { seg = t; segsize = size; }   /* what dlopen of a whole image gives */
    out("segment "); outhex((uint64_t)(im - (const char *)seg)); out(" "); outhex(segsize); out("\n");
    if (la + 8 != im + T_PAGE) test_fail("last_not_page_end");
    /* _allocateTrampolinesAndData: data page, then the segment remapped */
    uint8_t *d = map_rwx(T_PAGE + segsize);
    if (!d) test_fail("mmap_group");
    memcpy(d + T_PAGE, seg, segsize);
    unsigned long first = (unsigned long)(st - im) / 8, end = T_PAGE / 8;
    struct fake_block b = {0, 0, 0, invoke};
    unsigned long idx[3] = {first, first + 1, end - 1};
    for (int i = 0; i < 3; i++) {
        seen_block = seen_self = 0;
        ((void **)d)[idx[i]] = &b;                        /* payload(index) */
        void *(*imp)(void *) = (void *(*)(void *))(d + 2 * T_PAGE + idx[i] * 8);  /* trampoline(0, index) */
        void *r = imp((void *)0x1234);
        out("tramp "); outdec((long)(idx[i] - first)); out(" ");
        out(r == (void *)0x5a && seen_block == &b && seen_self == (void *)0x1234 ? "ok" : "bad"); out("\n");
    }
}

static unsigned long hexarg(const char *s) {
    unsigned long v = 0;
    if (s[0] == '0' && s[1] == 'x') s += 2;
    for (; *s; s++) v = v * 16 + (unsigned long)(*s <= '9' ? *s - '0' : (*s | 32) - 'a' + 10);
    return v;
}

static bool eq(const char *a, const char *b) { return strlen(a) == strlen(b) && !strncmp(a, b, strlen(a)); }

int main(int argc, char **argv) {
    if (argc < 2) test_fail("usage");
    mh[0] = map(0, img0, img0_end);
    mh[1] = map(1, img1, img1_end);
    mh[2] = map(2, img2, img2_end);
    const char *s = argv[1];
    if (eq(s, "sections")) sections();
    else if (eq(s, "sdk")) sdk();
    else if (eq(s, "callbacks")) callbacks(4);
    else if (eq(s, "callbacks_v3")) callbacks(3);
    else if (eq(s, "lock")) lock(false);
    else if (eq(s, "lock_foreign_unlock")) lock(true);
    else if (eq(s, "retain_release") && argc == 5)
        retain_release(hexarg(argv[2]), hexarg(argv[3]), hexarg(argv[4]));
    else if ((eq(s, "trampoline") || eq(s, "trampoline_whole_text")) && argc == 6)
        trampoline(hexarg(argv[2]), hexarg(argv[3]), hexarg(argv[4]), hexarg(argv[5]),
                   eq(s, "trampoline_whole_text"));
    else test_fail("unknown_scenario");
    out("end\n");
    finish(0);
}
__asm__(".globl _start\n_start:\n  ldr x0, [sp]\n  add x1, sp, #8\n  bl main\n  mov x8, #93\n  svc #0\n");
