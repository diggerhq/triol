/* R01 (original, Apache-2.0). Linked-in block trampolines; see trampolines.c. */
#ifndef TIROL_TRAMPOLINES_H
#define TIROL_TRAMPOLINES_H
#include <stdint.h>
#include <mach-o/loader.h>
#ifdef __cplusplus
extern "C" {
#endif
#define TIROL_TRAMP_PATH "/usr/lib/libobjc-trampolines.dylib"
__attribute__((visibility("hidden"))) void *tirol_tramp_dlopen(const char *path, int mode);
__attribute__((visibility("hidden"))) void *tirol_tramp_dlsym(void *handle, const char *name);
__attribute__((visibility("hidden"))) const struct mach_header *tirol_tramp_image(const void *addr);
__attribute__((visibility("hidden"))) uint8_t *tirol_tramp_segment(const struct mach_header_64 *mh,
                                                                  const char *seg, unsigned long *size);
#ifdef __cplusplus
}
#endif
#endif
