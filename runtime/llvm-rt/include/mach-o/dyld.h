/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
#ifndef _TIROL_MACH_O_DYLD_H
#define _TIROL_MACH_O_DYLD_H
#include <_tirol/types.h>
#include <stdint.h>
#include <stdbool.h>
__TIROL_BEGIN
struct mach_header;
uint32_t _dyld_image_count(void);
const struct mach_header *_dyld_get_image_header(uint32_t);
intptr_t _dyld_get_image_vmaddr_slide(uint32_t);
const char *_dyld_get_image_name(uint32_t);
void _dyld_register_func_for_add_image(void (*)(const struct mach_header *, intptr_t));
void _dyld_register_func_for_remove_image(void (*)(const struct mach_header *, intptr_t));
int _NSGetExecutablePath(char *, uint32_t *);
/* struct dyld_unwind_sections / _dyld_find_unwind_sections are declared by libunwind itself. */
__TIROL_END
#endif
