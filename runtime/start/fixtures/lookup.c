/* Synthetic legacy libdyld provider and client. */
typedef unsigned long word;
#ifdef PROVIDER
extern int getpid(void);
static int (*volatile pid)(void) = getpid;
#ifndef INITIAL
#define INITIAL 0
#endif
__attribute__((section("__DATA,__dyld"))) static volatile word slot[] = {0, INITIAL};
static int checked;

static int equal(const char *a, const char *b) {
  while (*a && *a == *b) {
    a++;
    b++;
  }
  return *a == *b;
}

static int verify(int initialized) {
  if (!slot[1] || slot[0] || pid() <= 0)
    return 71;
  int (*lookup)(const char *, void **) = (void *)slot[1];
  void *fn = (void *)1;
  if (lookup("__dyld_get_all_image_infos_extra", &fn) || fn)
    return 72;
  if (!lookup("__dyld_get_all_image_infos", &fn) || !fn)
    return 73;
  const word *info = ((const word *(*)(void))fn)();
  if (!info || info[0] != ((3ul << 32) | 16) || info[13] != (word)info || info[14] != 3 ||
      ((const unsigned char *)info)[25] != initialized || (unsigned)info[40] != 1 ||
      !equal((const char *)info[24], "/usr/lib/dyld"))
    return 74;
  const word *records = (const word *)info[1];
  for (unsigned i = 0; i < 3; i++) {
    const char *path = i == 0   ? "/bin/c05prog"
                       : i == 1 ? "/usr/lib/libSystem.B.dylib"
                                : "/usr/lib/system/libdyld.dylib";
    if (*(const unsigned *)records[i * 3] != 0xfeedfacf ||
        !equal((const char *)records[i * 3 + 1], path))
      return 75;
  }
  if (!lookup("__dyld_process_is_restricted", &fn) || !fn || !((_Bool (*)(void))fn)())
    return 76;
  if (lookup("__dyld_process_is_restricte", &fn) || fn)
    return 77;
  return 37;
}
__attribute__((constructor)) static void init(void) { checked = verify(0); }
int check(void) { return checked == 37 ? verify(1) : checked; }
#else
extern int check(void);
static int (*volatile test)(void) = check;
int main(void) { return test(); }
#endif
