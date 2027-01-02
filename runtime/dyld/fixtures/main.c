/* L02 fixtures: the app, /Applications/Demo.app/Contents/MacOS/Demo. Original code,
 * Apache-2.0. Links Umbrella.framework through @rpath (Inner comes in as Umbrella's
 * re-export), the interposer, the test libSystem and a weak library that is absent.
 * Every line it prints is part of the graded transcript (vectors/), so nothing printed
 * depends on where images land: addresses are only ever compared, never printed. */
#include "t.h"

typedef unsigned int u32;
typedef unsigned long u64;

/* <dlfcn.h>, <mach-o/dyld.h> facts (public headers, written out here). */
#define RTLD_LAZY 0x1
#define RTLD_NOW 0x2
#define RTLD_LOCAL 0x4
#define RTLD_GLOBAL 0x8
#define RTLD_NOLOAD 0x10
#define RTLD_DEFAULT ((void *)-2l)
struct dl_info {
  const char *dli_fname;
  void *dli_fbase;
  const char *dli_sname;
  void *dli_saddr;
};
void *dlopen(const char *, int);
void *dlsym(void *, const char *);
int dlclose(void *);
char *dlerror(void);
int dladdr(const void *, struct dl_info *);
u32 _dyld_image_count(void);
const void *_dyld_get_image_header(u32);
long _dyld_get_image_vmaddr_slide(u32);
const char *_dyld_get_image_name(u32);
const void *_dyld_get_prog_image_header(void);
void _dyld_register_func_for_add_image(void (*)(const void *, long));
void _dyld_register_func_for_remove_image(void (*)(const void *, long));
void _dyld_objc_notify_register(void (*)(u32, const char *const[], const void *const[]),
                                void (*)(const char *, const void *),
                                void (*)(const char *, const void *));
const char *dyld_image_path_containing_address(const void *);
int _NSGetExecutablePath(char *, u32 *);

int umbrella_fn(void);
int inner_value(void);
const char *inner_name(void);
int *inner_coalesced_addr(void);
int *inner_wk_later_addr(void);
int interposer_original(void);
int gone_fn(void) __attribute__((weak_import));

__attribute__((weak)) int coalesced = 1;
__attribute__((weak)) int wk_later = 1;
static int local_target = 9;
static int *volatile rebased_ptr = &local_target; /* a rebase in the program itself */
__thread int tls_counter = 5;
static int registered; /* add-image callbacks for already loaded images come first */

int host_cb(int x) { return x * 10; }

static const char *leaf(const char *p) {
  const char *l = p;
  for (; *p; p++)
    if (*p == '/') l = p + 1;
  return l;
}
static void on_add(const void *mh, long slide) {
  (void)slide;
  const char *p = dyld_image_path_containing_address(mh);
  t_line(registered ? "added" : "added-at-register", p ? leaf(p) : "?");
}
static void on_remove(const void *mh, long slide) {
  (void)slide;
  const char *p = dyld_image_path_containing_address(mh);
  t_line("removed", p ? leaf(p) : "?");
}
static void objc_mapped(u32 n, const char *const paths[], const void *const mhs[]) {
  (void)mhs;
  for (u32 i = 0; i < n; i++) t_line("objc-mapped", leaf(paths[i]));
}
static void objc_init(const char *path, const void *mh) {
  (void)mh;
  t_line("objc-init", leaf(path));
}
static void objc_unmapped(const char *path, const void *mh) {
  (void)mh;
  t_line("objc-unmapped", leaf(path));
}

/* Lazy pointers of this image still aimed at __stub_helper (classic lazy binding only). */
struct lc { u32 cmd, size; };
struct seg64 { u32 cmd, size; char name[16]; u64 vmaddr, vmsize, fileoff, filesize; u32 maxp, initp, nsects, flags; };
struct sect64 { char sect[16], seg[16]; u64 addr, size; u32 off, align, reloff, nreloc, flags, r1, r2, r3; };
static int name_is(const char *a, const char *b) {
  for (int i = 0; i < 16; i++) {
    if (a[i] != b[i]) return 0;
    if (!a[i]) return 1;
  }
  return 1;
}
static void lazy_state(const char *when) {
  const unsigned char *mh = _dyld_get_prog_image_header();
  long slide = _dyld_get_image_vmaddr_slide(0);
  u32 ncmds = *(const u32 *)(mh + 16);
  const unsigned char *p = mh + 32;
  u64 la = 0, la_n = 0, sh_lo = 0, sh_hi = 0;
  for (u32 i = 0; i < ncmds; i++) {
    const struct lc *c = (const struct lc *)p;
    if (c->cmd == 0x19) {
      const struct seg64 *s = (const struct seg64 *)p;
      const struct sect64 *x = (const struct sect64 *)(s + 1);
      for (u32 k = 0; k < s->nsects; k++) {
        if (name_is(x[k].sect, "__la_symbol_ptr")) la = x[k].addr + slide, la_n = x[k].size / 8;
        if (name_is(x[k].sect, "__stub_helper")) sh_lo = x[k].addr + slide, sh_hi = sh_lo + x[k].size;
      }
    }
    p += c->size;
  }
  u64 unbound = 0;
  for (u64 i = 0; i < la_n; i++) {
    u64 v = ((const u64 *)la)[i];
    if (v >= sh_lo && v < sh_hi) unbound++;
  }
  t_puts("lazy ");
  t_puts(when);
  t_puts(": ");
  t_dec((long)unbound);
  t_puts(" of ");
  t_dec((long)la_n);
  t_puts(" unbound\n");
}

static void check(const char *what, int ok) { t_line(ok ? "ok" : "FAIL", what); }

#define PLUGIN "@executable_path/../PlugIns/Plugin.bundle/Contents/MacOS/Plugin"

int main(int argc, char **argv) {
  t_puts("main argc=");
  t_dec(argc);
  t_puts(" argv1=");
  t_puts(argc > 1 ? argv[1] : "-");
  t_nl();

  char exe[256];
  u32 sz = sizeof exe;
  check("_NSGetExecutablePath", _NSGetExecutablePath(exe, &sz) == 0 && t_streq(exe, "/Applications/Demo.app/Contents/MacOS/Demo"));

  lazy_state("before");
  t_puts("umbrella_fn=");
  t_dec(umbrella_fn());
  t_puts(" inner_value=");
  t_dec(inner_value());
  t_puts(" interposer_original=");
  t_dec(interposer_original());
  t_puts(" inner_name=");
  t_puts(inner_name());
  t_nl();
  lazy_state("after");

  check("weak-def coalesced to the app's copy", inner_coalesced_addr() == &coalesced && coalesced == 1);
  check("weak-def: a later strong definition beats the app's weak one", *inner_wk_later_addr() == 3);
  check("weak import from an absent library is null", gone_fn == 0);
  check("pointer in the program's data is rebased", *rebased_ptr == 9);
  tls_counter += 2;
  t_puts("tls_counter=");
  t_dec(tls_counter);
  t_nl();

  u32 n = _dyld_image_count();
  t_puts("images=");
  t_dec(n);
  t_nl();
  for (u32 i = 0; i < n; i++) {
    t_puts("  ");
    t_dec(i);
    t_puts(" ");
    t_puts(_dyld_get_image_name(i));
    t_nl();
    const char *q = dyld_image_path_containing_address(_dyld_get_image_header(i));
    if (!q || !t_streq(q, _dyld_get_image_name(i))) check("image path by header", 0);
  }
  check("image 0 is the program", _dyld_get_image_header(0) == _dyld_get_prog_image_header());

  struct dl_info di;
  check("dladdr(umbrella_fn)", dladdr((const void *)umbrella_fn, &di) && t_streq(di.dli_sname, "umbrella_fn") &&
                                  t_streq(leaf(di.dli_fname), "Umbrella"));
  void *via_default = dlsym(RTLD_DEFAULT, "umbrella_fn");
  check("dlsym(RTLD_DEFAULT, umbrella_fn)", via_default == (void *)umbrella_fn);

  _dyld_register_func_for_add_image(on_add);
  _dyld_register_func_for_remove_image(on_remove);
  _dyld_objc_notify_register(objc_mapped, objc_init, objc_unmapped);
  registered = 1;

  /* dlopen errors are reported, not fatal. */
  void *none = dlopen("@executable_path/../PlugIns/Nope.bundle/Contents/MacOS/Nope", RTLD_NOW);
  t_line("dlopen missing:", none ? "non-null" : "null");
  char *e = dlerror();
  t_line("dlerror:", e ? e : "(none)");
  t_line("dlerror again:", dlerror() ? "set" : "(none)");

  u64 frames0 = t_frames();
  for (int round = 1; round <= 2; round++) {
    t_puts("round ");
    t_dec(round);
    t_nl();
    void *h = dlopen(PLUGIN, RTLD_NOW);
    if (!h) {
      t_line("dlopen failed:", dlerror());
      return 3;
    }
    check("dlopen again gives the same handle", dlopen(PLUGIN, RTLD_NOW | RTLD_NOLOAD) == h);
    dlclose(h); /* drops the NOLOAD reference */
    int (*entry)(int) = (int (*)(int))dlsym(h, "plugin_entry");
    t_puts("plugin_entry(4)=");
    t_dec(entry ? entry(4) : -1);
    t_nl();
    check("dlsym(handle, missing) is null", dlsym(h, "no_such_symbol") == 0);
    t_line("dlerror:", dlerror());
    if (dladdr((const void *)entry, &di)) t_line("dladdr plugin_entry in", leaf(di.dli_fname));
    t_puts("images=");
    t_dec(_dyld_image_count());
    t_nl();
    int rc = dlclose(h);
    t_puts("dlclose=");
    t_dec(rc);
    t_nl();
    check("plugin gone after dlclose", dlopen(PLUGIN, RTLD_NOLOAD) == 0);
    check("frames back to the level before dlopen", t_frames() == frames0);
  }
  /* A bundle whose dependency is missing: dlerror, nothing left mapped, no initialiser. */
  u64 frames1 = t_frames();
  void *bh = dlopen("@executable_path/../PlugIns/Broken.bundle/Contents/MacOS/Broken", RTLD_NOW);
  check("dlopen(Broken) fails", bh == 0);
  t_line("dlerror:", dlerror());
  check("failed dlopen leaves no image and no frames", _dyld_image_count() == 5 && t_frames() == frames1);
  /* Images with Objective-C metadata are never unloaded. */
  void *oh = dlopen("@executable_path/../PlugIns/ObjcPlugin.bundle/Contents/MacOS/ObjcPlugin", RTLD_NOW);
  int (*oe)(void) = oh ? (int (*)(void))dlsym(oh, "objc_plugin_entry") : 0;
  if (!oh) t_line("dlerror:", dlerror());
  t_puts("objc_plugin_entry=");
  t_dec(oe ? oe() : -1);
  t_nl();
  int orc = oh ? dlclose(oh) : -1;
  t_puts("dlclose=");
  t_dec(orc);
  t_nl();
  check("objc plugin stays after dlclose", oh && dlopen("@executable_path/../PlugIns/ObjcPlugin.bundle/Contents/MacOS/ObjcPlugin", RTLD_NOLOAD) == oh);
  t_puts("dlclose(bogus)=");
  t_dec(dlclose((void *)0x10));
  t_nl();
  t_line("dlerror:", dlerror());
  return argc > 1 && t_streq(argv[1], "status=5") ? 5 : 0;
}
