/* The few C library calls Carbon makes, declared here so the Mach-O build
 * needs no SDK headers (-ffreestanding). They bind to libSystem (C04) in
 * the guest and to the host libc in tests; prototypes match C11. */
#ifndef TIROL_CARBON_RT_H
#define TIROL_CARBON_RT_H
#include <stddef.h>
void *calloc(size_t n, size_t size);
void free(void *p);
void *memcpy(void *restrict dst, const void *restrict src, size_t n);
#endif
