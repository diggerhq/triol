/* Tirol R01 STUB for L09 (runtime/blocks/), original. Block layout flags
   (public clang Blocks ABI) and the two SPI queries libobjc uses. */
#ifndef _TIROL_STUB_BLOCK_PRIVATE_H
#define _TIROL_STUB_BLOCK_PRIVATE_H
#include <Block.h>
#include <stdbool.h>
#include <stdint.h>
enum {
    BLOCK_HAS_COPY_DISPOSE = (1 << 25),
    BLOCK_IS_GLOBAL = (1 << 28),
    BLOCK_USE_STRET = (1 << 29),
    BLOCK_HAS_SIGNATURE = (1 << 30),
};
struct Block_layout {
    void *isa;
    volatile int32_t flags;
    int32_t reserved;
    void (*invoke)(void *, ...);
    struct Block_descriptor_1 { uintptr_t reserved, size; } *descriptor;
};
#ifdef __cplusplus
extern "C" {
#endif
bool _Block_has_signature(void *);
bool _Block_use_stret(void *);
const char *_Block_signature(void *);
#ifdef __cplusplus
}
#endif
#endif
