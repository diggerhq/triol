/* Shared by the L07 tests: one source builds on the Mac (reference capture, see
 * vectors/mac-reference.md) and in the Tirol guest (harness/crt.c). */
#ifndef L07_COMMON_H
#define L07_COMMON_H
#ifdef L07_GUEST
#include "malloc.h"
#include "tinyio.h"
#define L07_MAIN(fn)
#else
#include <malloc/malloc.h>
#include <mach/mach.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define L07_MAIN(fn) int main(void) { return fn(); }
#endif
#endif
