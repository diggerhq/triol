/* R01 (original, Apache-2.0). Answers objc-block-trampolines.mm's lookups
   (see block_trampolines.mm) from the trampolines linked into libobjc.

   objc4's layout: page group = 1 data page, then the remapped "segment",
   whose first page stands for the Mach-O header and whose second page is the
   trampoline page starting at _objc_blockTrampolineImpl. Each trampoline finds
   its data two pages below itself. So the segment handed back is exactly
   [Impl - PAGE_MAX_SIZE, Impl + PAGE_MAX_SIZE); Impl is page aligned by
   objc-blocktramps-arm64.s and tools/inspect.py checks it in the built dylib.
   Anything else asked of these four calls traps. */
#include <stdint.h>
#include <string.h>
#include <mach/vm_param.h>
#include "tirol_objc_port.h"
#include "tirol_trampolines.h"

#ifdef TIROL_PORT_TEST
/* tests/port maps the trampoline page at run time. */
extern const char *tirol_test_tramp_impl, *tirol_test_tramp_start, *tirol_test_tramp_last;
#define IMPL tirol_test_tramp_impl
#define START tirol_test_tramp_start
#define LAST tirol_test_tramp_last
#else
extern const char _objc_blockTrampolineImpl[], _objc_blockTrampolineStart[],
    _objc_blockTrampolineLast[];
#define IMPL _objc_blockTrampolineImpl
#define START _objc_blockTrampolineStart
#define LAST _objc_blockTrampolineLast
#endif

/* The handle and the "image header" are both this token. */
static const char tramp_token = 0;
#define TOKEN ((void *)&tramp_token)

void *tirol_tramp_dlopen(const char *path, int mode) {
    (void)mode;
    if (!path || strcmp(path, TIROL_TRAMP_PATH) != 0) tirol_objc_unsupported("objc_tramp_dlopen");
    return TOKEN;
}

void *tirol_tramp_dlsym(void *handle, const char *name) {
    if (handle != TOKEN) tirol_objc_unsupported("objc_tramp_dlsym_handle");
    if (strcmp(name, "_objc_blockTrampolineImpl") == 0) return (void *)IMPL;
    if (strcmp(name, "_objc_blockTrampolineStart") == 0) return (void *)START;
    if (strcmp(name, "_objc_blockTrampolineLast") == 0) return (void *)LAST;
    tirol_objc_unsupported("objc_tramp_dlsym");
}

const struct mach_header *tirol_tramp_image(const void *addr) {
    if ((const char *)addr != IMPL) tirol_objc_unsupported("objc_tramp_image");
    return (const struct mach_header *)TOKEN;
}

uint8_t *tirol_tramp_segment(const struct mach_header_64 *mh, const char *seg, unsigned long *size) {
    if ((const void *)mh != TOKEN || strcmp(seg, "__TEXT") != 0)
        tirol_objc_unsupported("objc_tramp_segment");
    if (((uintptr_t)IMPL & PAGE_MAX_MASK) != 0) tirol_objc_unsupported("objc_tramp_align");
    *size = 2 * PAGE_MAX_SIZE;
    return (uint8_t *)(IMPL - PAGE_MAX_SIZE);
}
