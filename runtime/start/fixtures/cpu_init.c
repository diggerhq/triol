/* SPDX-License-Identifier: Apache-2.0
 * Generated numbered constructors precede the executable's final one. */
__attribute__((used, section("__DATA,__objc_imageinfo")))
static const unsigned metadata[2] = {0, 64};

#ifdef PROVIDER
__attribute__((section("__DATA,__dyld"))) static volatile unsigned long slot[2] = {0, 0};
static __thread volatile unsigned next = 1;
static const void *main_header;
static unsigned phase;
typedef void (*event)(const char *, const void *);
typedef void (*mapping)(unsigned, const char **, const void **);

static void mapped(unsigned count, const char **paths, const void **headers) {
  if (phase || count != 2 || !headers[0] || !headers[1] || headers[0] == headers[1] ||
      paths[0][1] != 'u' || paths[1][1] != 'b') __builtin_trap();
  main_header = headers[1];
  phase = 1;
}

static void ready(const char *path, const void *header) {
  if (phase != 1 || header != main_header || path[1] != 'b' || next != COUNT)
    __builtin_trap();
  phase = 2;
}

static void step(unsigned index) {
  if (next != index) __builtin_trap();
  if (index == 1) {
    int (*lookup)(const char *, void **) = (void *)slot[1];
    void *fn = 0;
    if (!lookup || !lookup("__dyld_objc_notify_register", &fn) || !fn) __builtin_trap();
    ((void (*)(mapping, event, event))fn)(mapped, ready, 0);
  }
  if (phase != 1) __builtin_trap();
  ++next;
}

#include "steps.h"

int complete(void) { return phase == 2 && next == COUNT; }
#else
extern int complete(void);
static int (*volatile check)(void) = complete;
static unsigned calls;
__attribute__((constructor)) static void last(void) {
  if (!check() || calls++) __builtin_trap();
}
int main(void) { return calls == 1 && check() ? 37 : 91; }
#endif
