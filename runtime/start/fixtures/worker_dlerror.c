// Signed guest check of the legacy libdyld lookup slot on two C05 threads.
typedef unsigned long word;
#ifdef PROVIDER
__attribute__((section("__DATA,__dyld"))) static volatile word slot[2] = {0, 0};
int resolve(const char *name, void **fn) {
  int (*lookup)(const char *, void **) = (void *)slot[1];
  return lookup && lookup(name, fn);
}
#else
extern int resolve(const char *, void **);
extern int getpid(void);
static void *(*open_image)(const char *, int, void *);
static int (*close_image)(void *);
static const char *(*last_error)(void);

static long call(long nr, word a, word b, word c, word d, word e, word f) {
  register long x0 __asm__("x0") = a;
  register word x1 __asm__("x1") = b, x2 __asm__("x2") = c, x3 __asm__("x3") = d;
  register word x4 __asm__("x4") = e, x5 __asm__("x5") = f;
  register long x16 __asm__("x16") = nr;
  __asm__ volatile("svc #0x80\n\tcneg x0, x0, cs" : "+r"(x0), "+r"(x1)
                   : "r"(x2), "r"(x3), "r"(x4), "r"(x5), "r"(x16) : "cc", "memory");
  return x0;
}

static int read_once(const char *expected) {
  const char *actual = last_error();
  if (!actual) return 0;
  while (*actual && *actual == *expected) { ++actual; ++expected; }
  return *actual == *expected && !last_error();
}

static unsigned char memory[32768] __attribute__((aligned(16384)));
static volatile word stage;
static void worker(word self, word port, word fn, word round) {
  if (last_error()) call(1,41,0,0,0,0,0);
  if (open_image("/missing.dylib", 1, 0)) call(1,42,0,0,0,0,0);
  stage = 1;
  while (stage == 1) call(372,0,0,0,0,0,0);
  if (!read_once("dlopen: image unavailable or invalid mode")) call(1,43,0,0,0,0,0);
  // The next detached thread reuses this pthread address, not its error.
  if (!round && close_image(0) != -1) call(1,44,0,0,0,0,0);
  stage = 3;
  call(361,0,0,port,0,0,0);
  call(1,45,0,0,0,0,0);
}

static volatile word entries;
static void queue_worker(void) {
  if (++entries == 1) {
    if (last_error() || open_image("/missing.dylib", 1, 0)) call(1,54,0,0,0,0,0);
  } else if (entries != 2 || !read_once("dlopen: image unavailable or invalid mode")) {
    call(1,55,0,0,0,0,0);
  }
  stage = entries;
  call(368,4,0,0,0,0,0);
  call(1,56,0,0,0,0,0);
}

int main(void) {
  void *fn;
  if (!resolve("__dyld_dlerror", &fn) || !fn) return 46;
  last_error = fn;
  if (!resolve("__dyld_dlopen_internal", &fn) || !fn) return 47;
  open_image = fn;
  if (!resolve("__dyld_dlclose", &fn) || !fn) return 48;
  close_image = fn;
  word tsd;
  __asm__ volatile("mrs %0, tpidrro_el0" : "=r"(tsd));
  if (!tsd) {
    if (last_error() || open_image("/missing.dylib", 1, 0) ||
        !read_once("dlopen: image unavailable or invalid mode")) return 60;
    return 38;
  }
  if (getpid() <= 0) return 61;
  word data[] = {52,160,0,224ul | (40ul << 32),24,0,392};
  if (call(366,(word)worker,(word)queue_worker,16384,(word)data,52,160)) return 49;
  word self = (word)memory + 16384;
  for (word round = 0; round < 2; ++round) {
    stage = 0;
    if (last_error() || close_image(0) != -1) return 50;
    if (call(360,(word)worker,round,self,self,0x90008ff,0) != self) return 51;
    for (int i = 0; i < 16 && !stage; ++i) call(372,0,0,0,0,0,0);
    if (stage != 1 || !read_once("dlclose: invalid handle")) return 52;
    stage = 2;
    for (int i = 0; i < 16 && stage != 3; ++i) call(372,0,0,0,0,0,0);
    if (stage != 3 || last_error()) return 53;
  }
  // Parking and reusing a workqueue thread preserves its pending error.
  if (call(367,0,0,0,0,0,0)) return 57;
  stage = 0;
  for (word i = 1; i <= 2; ++i) {
    if (close_image(0) != -1 || call(368,0x20,0,1,0x040008ff,0,0)) return 58;
    for (int j = 0; j < 16 && stage != i; ++j) call(372,0,0,0,0,0,0);
    if (stage != i || !read_once("dlclose: invalid handle")) return 59;
  }
  return 37;
}
#endif
