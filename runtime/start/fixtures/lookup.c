/* Synthetic legacy libdyld provider and client. */
#define TIROL_DYLD_NAMES_ONLY
#include "../../objc/port/include/mach-o/dyld_priv.h"
#undef TIROL_DYLD_NAMES_ONLY

typedef unsigned long word;
__attribute__((used, section("__DATA,__objc_imageinfo")))
static const unsigned metadata[2] = {0, 64};
#ifdef PROVIDER
extern int getpid(void);
static int (*volatile pid)(void) = getpid;
#ifndef INITIAL
#define INITIAL 0
#endif
#if INITIAL >= 2
int NXArgc = INITIAL == 4;
char **NXArgv;
char **environ;
#if INITIAL != 3
const char *__progname;
#endif
#endif
#if INITIAL >= 5
__attribute__((section("__DATA,__dyld"))) static volatile word slot[] = {
  0, 0, INITIAL == 7, (word)&NXArgc, (word)&NXArgv,
  INITIAL == 6 ? (word)&NXArgv : (word)&environ, (word)&__progname
};
#else
__attribute__((section("__DATA,__dyld"))) static volatile word slot[] = {0, INITIAL == 1};
#endif
static int checked;

static int equal(const char *a, const char *b) {
  while (*a && *a == *b) {
    a++;
    b++;
  }
  return *a == *b;
}

typedef void (*callback)(const void *, long);
static void (*add_image)(callback);
static void (*remove_image)(callback);
static const word *images;
static unsigned outer_count, nested_count;
static int failed;

// Derive each expected slide independently from the mapped LC_SEGMENT_64.
static int valid_image(const void *mh, long slide, unsigned i) {
  if (i >= 3 || images[3 * i] != (word)mh)
    return 0;
  const unsigned *header = mh;
  const unsigned *cmd = header + 8;
  for (unsigned n = 0; n < header[4]; n++) {
    if (cmd[0] == 0x19 && cmd[1] >= 72 && cmd[10] == 0 && cmd[11] == 0 && (cmd[12] || cmd[13])) {
      word vmaddr = cmd[6] | ((word)cmd[7] << 32);
      return vmaddr + slide == (word)mh;
    }
    cmd += cmd[1] / 4;
  }
  return 0;
}

static int check_cache(void) {
  int (*lookup)(const char *, void **) = (void *)slot[1];
  void *fn = (void *)1;
  if (lookup("__dyld_get_shared_cache_range_extra", &fn) || fn)
    return 0;
  if (!lookup("__dyld_get_shared_cache_range", &fn) || !fn)
    return 0;
  const void *(*range)(word *) = fn;
  word length = 0x123456789abcdef0ul;
  return !range(&length) && length == 0x123456789abcdef0ul && !range(0);
}

// A fixed launch never unloads an image, even during nested registration.
static void unexpected_removal(const void *mh, long slide) {
  (void)mh;
  (void)slide;
  failed = 1;
}

static void nested(const void *mh, long slide) {
  if (!valid_image(mh, slide, nested_count++))
    failed = 1;
}

static void outer(const void *mh, long slide) {
  if (!valid_image(mh, slide, outer_count++) || !check_cache())
    failed = 1;
  if (outer_count == 1) {
    remove_image(unexpected_removal);
    add_image(nested);
    if (nested_count != 3)
      failed = 1;
  }
}

typedef void (*mapped_fn)(unsigned, const char **, const void **);
typedef void (*event_fn)(const char *, const void *);
static unsigned phase;
static int replay;

static void mapped(unsigned count, const char **paths, const void **headers) {
  int (*lookup)(const char *, void **) = (void *)slot[1];
  void *fn = (void *)1;
  if (lookup(TIROL_DYLD_CACHE_OVERRIDE_LOOKUP "_extra", &fn) || fn ||
      !lookup(TIROL_DYLD_CACHE_OVERRIDE_LOOKUP, &fn) || !fn ||
      ((_Bool (*)(void))fn)() || !check_cache())
    failed = 1;
  if (phase || count != 2 || !equal(paths[0], "/usr/lib/system/libdyld.dylib") ||
      headers[0] != (const void *)images[6] || !equal(paths[1], "/bin/c05prog") ||
      headers[1] != (const void *)images[0])
    failed = 1;
  phase = 1;
}
static void ready(const char *path, const void *header) {
  if (replay && phase == 1) {
    if (!equal(path, "/usr/lib/system/libdyld.dylib") || header != (const void *)images[6])
      failed = 1;
  } else if (phase != (replay ? 2u : 1u) || !equal(path, "/bin/c05prog") ||
             header != (const void *)images[0]) {
    failed = 1;
  }
  ++phase;
}
static void removed(const char *path, const void *header) {
  (void)path;
  (void)header;
  failed = 1;
}

static word mach_call(long selector, word task, word name) {
  register word x0 __asm__("x0") = task;
  register word x1 __asm__("x1") = name;
  register long x16 __asm__("x16") = selector;
  __asm__ volatile("svc #0x80" : "+r"(x0), "+r"(x1) : "r"(x16) : "memory", "cc");
  return x0;
}

int check_data = 29;
static int task_images(const word *info) {
  word task = mach_call(-28, 0, 0), reply = mach_call(-26, 0, 0);
  if (!task || !reply) return 164;
  for (unsigned i = 0; i < 4; ++i) {
    unsigned msg[17] = {0x1513, 40, task, reply, 0, 3405, 0, 1, i == 3 ? 18 : 17, i ? 5 : 4};
    register word x0 __asm__("x0") = (word)msg;
    register word x1 __asm__("x1") = 3;
    register word x2 __asm__("x2") = 40;
    register word x3 __asm__("x3") = i == 1 ? 67 : 68;
    register word x4 __asm__("x4") = reply;
    register word x5 __asm__("x5") = 0;
    register word x6 __asm__("x6") = 0;
    register long x16 __asm__("x16") = -31;
    __asm__ volatile("svc #0x80" : "+r"(x0), "+r"(x1)
                     : "r"(x2), "r"(x3), "r"(x4), "r"(x5), "r"(x6), "r"(x16) : "memory", "cc");
    if (i == 1) {
      if (x0 != 0x10004004) return 165;
      continue;
    }
    if (x0 || msg[5] != 3505 || msg[3] != reply || msg[6] || msg[7] != 1) return 166;
    if (i == 3) {
      if (msg[1] != 36 || msg[8] != 46) return 170;
    } else if (!i) {
      if (msg[1] != 36 || msg[8] != 4) return 167;
    } else if (msg[1] != 60 || msg[8] || msg[9] != 5 ||
               (msg[10] | ((word)msg[11] << 32)) != (word)info ||
               msg[12] != 328 || msg[13] || msg[14] != 1 || msg[15] || msg[16] != 8)
      return 168;
  }
  return mach_call(-18, task, task) ? 169 : 0;
}

int check(void);
static int verify(int initialized) {
  if (!slot[1] || slot[0] || pid() <= 0)
    return 71;
  int (*lookup)(const char *, void **) = (void *)slot[1];
  void *fn = (void *)1;
  if (lookup("__dyld_darling_fork_prepare_extra", &fn) || fn ||
      lookup("__dyld_darling_fork_prepar", &fn) || fn ||
      lookup("__dyld_fork_child_extra", &fn) || fn ||
      !lookup("__dyld_darling_fork_prepare", &fn) || !fn)
    return 88;
  ((void (*)(void))fn)();
  ((void (*)(void))fn)();
  if (!lookup("__dyld_fork_child", &fn) || !fn) return 90;
  ((void (*)(void))fn)();
  if (lookup("__dyld_get_all_image_infos_extra", &fn) || fn)
    return 72;
  if (!lookup("__dyld_get_all_image_infos", &fn) || !fn)
    return 73;
  const word *info = ((const word *(*)(void))fn)();
  if (!info || info[0] != ((3ul << 32) | 16) || info[13] != (word)info || info[14] != 3 ||
      ((const unsigned char *)info)[25] != initialized || (unsigned)info[40] != 1 ||
      !equal((const char *)info[24], "/usr/lib/dyld"))
    return 74;
  int status = task_images(info);
  if (status) return status;
  const word *records = (const word *)info[1];
  if (lookup("__dyld_image_count_extra", &fn) || fn ||
      !lookup("__dyld_image_count", &fn) || !fn || ((unsigned (*)(void))fn)() != 3)
    return 160;
  if (lookup("__dyld_get_image_nam", &fn) || fn ||
      !lookup("__dyld_get_image_name", &fn) || !fn)
    return 161;
  const char *(*name_at)(unsigned) = fn;
  if (name_at(3) || name_at(~0u)) return 162;
  const char *expected_paths[] = {
    "/bin/c05prog", "/usr/lib/libSystem.B.dylib", "/usr/lib/system/libdyld.dylib"
  };
  for (unsigned i = 0; i < 3; ++i) {
    const char *path = name_at(i);
    if (!path || (word)path != records[3*i + 1] || !equal(path, expected_paths[i]))
      return 163;
  }
  if (lookup("__dyld__NSGetExecutablePat", &fn) || fn ||
      lookup("__dyld__NSGetExecutablePath_extra", &fn) || fn ||
      !lookup("__dyld__NSGetExecutablePath", &fn) || !fn)
    return 92;
  int (*get_path)(char *, unsigned *) = fn;
  enum { needed = sizeof("/bin/c05prog") };
  char buf[1026];
  unsigned size = 0;
  if (get_path(0, &size) != -1 || size != needed)
    return 93;
  for (unsigned i = 0; i < sizeof(buf); ++i)
    buf[i] = '!';
  size = needed - 1;
  if (get_path(buf, &size) != -1 || size != needed)
    return 94;
  for (unsigned i = 0; i < sizeof(buf); ++i)
    if (buf[i] != '!') return 95;
  if (get_path(buf, &size) || size != needed || buf[needed - 1] ||
      !equal(buf, "/bin/c05prog") || buf[needed] != '!')
    return 96;
  size = sizeof(buf);
  buf[0] = buf[needed - 1] = '!';
  if (get_path(buf, &size) || size != sizeof(buf) || buf[needed - 1] ||
      !equal(buf, "/bin/c05prog") || buf[needed] != '!')
    return 97;
#if INITIAL == 5
  if (slot[2] != records[0]) return 87;
#endif
  if (lookup("__dyld_dladdr_extra", &fn) || fn || !lookup("__dyld_dladdr", &fn) || !fn)
    return 84;
  int (*resolve)(const void *, word *) = fn;
  if (lookup("__dyld_is_memory_immutabl", &fn) || fn ||
      lookup("__dyld_is_memory_immutable_extra", &fn) || fn ||
      !lookup("__dyld_is_memory_immutable", &fn) || !fn)
    return 96;
  _Bool (*immutable)(const void *, word) = fn;
  if (!immutable("read-only", 10) || !immutable((const void *)check_cache, 4) ||
      immutable(&checked, sizeof checked) || immutable(&fn, sizeof fn) ||
      immutable(0, 1) || immutable((const void *)~0ul, 2) ||
      immutable((const void *)records[0], 0) || immutable((const void *)records[0], ~0ul))
    return 97;
  if (lookup("__dyld_image_path_containing_addres", &fn) || fn ||
      lookup("__dyld_image_path_containing_address_extra", &fn) || fn ||
      !lookup("__dyld_image_path_containing_address", &fn) || !fn)
    return 99;
  const char *(*image_path)(const void *) = fn;
  if (image_path(0) || image_path(&fn) || image_path((const void *)~0ul) ||
      image_path((const void *)info[4]) || image_path((const void *)(records[0] - 1)) ||
      image_path(&checked) != (const char *)records[7] ||
      image_path((const void *)slot) != (const char *)records[7])
    return 100;
  word result[6] = {11, 22, 33, 44, 55, 66};
  if (resolve((const void *)records[0], 0) || resolve(0, result + 1) ||
      resolve((const void *)(records[0] + 1), result + 1) ||
      resolve((const void *)info[4], result + 1) ||
      result[1] != 22 || result[2] != 33 || result[3] != 44 || result[4] != 55)
    return 85;
  for (unsigned i = 0; i < 3; i++) {
    const char *path = i == 0   ? "/bin/c05prog"
                       : i == 1 ? "/usr/lib/libSystem.B.dylib"
                                : "/usr/lib/system/libdyld.dylib";
    if (*(const unsigned *)records[i * 3] != 0xfeedfacf ||
        !equal((const char *)records[i * 3 + 1], path))
      return 75;
    const word header = records[3 * i];
    if (image_path((const void *)header) != (const char *)records[3 * i + 1] ||
        image_path((const void *)(header + 0x3fff)) != (const char *)records[3 * i + 1])
      return 101;
    // Each fixture maps its header at the start of a single 16 KiB TEXT.
    if (!immutable((const void *)header, 0x4000) ||
        !immutable((const void *)(header + 0x3fff), 1) ||
        immutable((const void *)(header + 0x3fff), 2) ||
        immutable((const void *)(header - 1), 2))
      return 98;
    if (resolve((const void *)header, result + 1) != 1 || result[0] != 11 || result[5] != 66 ||
        !equal((const char *)result[1], path) || result[2] != header ||
        !equal((const char *)result[3], "__dso_handle") || result[4] != header)
      return 86;
  }
  if (lookup("__dyld_dlopen_interna", &fn) || fn ||
      !lookup("__dyld_dlopen_internal", &fn) || !fn) return 110;
  void *(*open_image)(const char *, int, void *) = fn;
  if (lookup("__dyld_dlsym_internal_extra", &fn) || fn ||
      !lookup("__dyld_dlsym_internal", &fn) || !fn) return 111;
  void *(*symbol)(void *, const char *, void *) = fn;
  if (!lookup("__dyld_dlclose", &fn) || !fn) return 112;
  int (*close_image)(void *) = fn;
  if (lookup("__dyld_dlerror_extra", &fn) || fn ||
      !lookup("__dyld_dlerror", &fn) || !fn) return 152;
  const char *(*last_error)(void) = fn;
  if (last_error()) return 153;
  const char *provider = "/usr/lib/system/libdyld.dylib";
  if (open_image(0, 9, 0) || open_image("/bin/c05prog", 9, 0) ||
      open_image("/alternate/libdyld.dylib", 9, 0) || open_image(provider, 11, 0) ||
      open_image("libdyld.dylib", 9, 0) || open_image("/usr/lib/dyld", 9, 0)) return 113;
  const char *message = last_error();
  if (!message || !equal(message, "dlopen: image unavailable or invalid mode") ||
      last_error()) return 154;
  if (open_image("/missing.dylib", 1, 0)) return 155;
  void *h = open_image(provider, 9, check);
  if (last_error()) return 156;
  void *sys = open_image("/usr/lib/libSystem.B.dylib", 2, check);
  if (!h || !sys || h == sys || open_image(provider, 9, check) != h) return 114;
  if (symbol(h, "check", check) != check || symbol(h, "check_data", check) != &check_data ||
      symbol(sys, "getpid", check) != pid ||
      ((int (*)(void))symbol(sys, "getpid", check))() != pid()) return 115;
  if (symbol(h, "getpid", 0) || symbol(sys, "check", 0) || symbol(h, "_check", 0) ||
      symbol(h, "chec", 0) || symbol(h, "checks", 0) || symbol(h, "", 0) ||
      symbol(h, 0, 0) || symbol((void *)1, "check", 0) || !close_image((void *)1)) return 116;
  message = last_error();
  if (!message || !equal(message, "dlclose: invalid handle") || last_error()) return 157;
  if (symbol(h, "missing", 0)) return 158;
  message = last_error();
  if (!message || !equal(message, "dlsym: symbol unavailable or invalid handle") ||
      last_error()) return 159;
  if (close_image(h) || symbol(h, "check", 0) != check || close_image(h) ||
      symbol(h, "check", 0) || !close_image(h) || close_image(sys)) return 117;
  if (!lookup("__dyld_process_is_restricted", &fn) || !fn || !((_Bool(*)(void))fn)())
    return 76;
  if (lookup("__dyld_process_is_restricte", &fn) || fn)
    return 77;
  if (lookup("__dyld_register_func_for_remove_imag", &fn) || fn ||
      lookup("__dyld_register_func_for_remove_image_extra", &fn) || fn ||
      !lookup("__dyld_register_func_for_remove_image", &fn) || !fn)
    return 91;
  remove_image = fn;
  remove_image(unexpected_removal);
  if (!lookup("__dyld_register_func_for_add_image", &fn) || !fn)
    return 78;
  add_image = fn;
  images = records;
  outer_count = nested_count = 0;
  add_image(outer);
  if (failed || outer_count != 3 || nested_count != 3)
    return 79;
  if (lookup("__dyld_register_func_for_add_image_extra", &fn) || fn)
    return 80;
  if (lookup("__dyld_objc_notify_register_extra", &fn) || fn ||
      !lookup("__dyld_objc_notify_register", &fn) || !fn)
    return 81;
  if (initialized && phase != 2)
    return 82;
  replay = initialized;
  phase = 0;
  ((void (*)(mapped_fn, event_fn, event_fn))fn)(mapped, ready, removed);
  if (failed || phase != (initialized ? 3u : 1u))
    return 83;
  if (initialized) {
    // At the end of this fixture only the initial TSD thread right and
    // this newly acquired task right should remain. Drop each exactly once.
    const word *tsd;
    __asm__ volatile("mrs %0, tpidrro_el0" : "=r"(tsd));
    word task = mach_call(-28, 0, 0);
    if (!tsd || !tsd[3] || !task || mach_call(-18, task, tsd[3]) ||
        !mach_call(-18, task, tsd[3]) || mach_call(-18, task, task) ||
        !mach_call(-18, task, task)) return 89;
  }
  return 37;
}
#if INITIAL == 2 || INITIAL == 5
struct vars {
  const void *mh;
  int *argc;
  char ***argv, ***envp;
  const char **name;
};
__attribute__((constructor)) static void init(int argc, char **argv, char **envp,
                                               char **apple, const struct vars *v) {
  (void)apple;
#if INITIAL == 5
  if (!v->mh || slot[2] != (word)v->mh || slot[5] != (word)v->envp) {
    checked = 86;
    return;
  }
#endif
  if (v->argc != &NXArgc || v->argv != &NXArgv || v->envp != &environ ||
      v->name != &__progname || argc != 4 || NXArgc != argc || NXArgv != argv ||
      environ != envp || !equal(environ[0], "A=1") || !equal(__progname, "c05prog")) {
    checked = 84;
    return;
  }
  checked = verify(0);
}
#else
__attribute__((constructor)) static void init(void) { checked = verify(0); }
#endif
int check(void) { return checked == 37 ? verify(1) : checked; }
#else
extern int check(void);
static int (*volatile test)(void) = check;
#ifdef GLOBALS
extern char **environ;
int main(int argc, char **argv, char **envp) {
  return environ == envp && envp[0] && envp[4] == 0 ? test() : 85;
}
#else
int main(void) { return test(); }
#endif
#endif
