/* Tirol libsystem_blocks: the in-memory Block ABI and the runtime's extra entry points.
 * Original, Apache-2.0. Layouts and flag values are interface facts from clang's
 * "Block Implementation Specification" (clang/docs/Block-ABI-Apple.rst, the contract
 * between the compiler and any blocks runtime); the struct and field names are Tirol's. */
#ifndef TIROL_BLOCK_PRIVATE_H
#define TIROL_BLOCK_PRIVATE_H
#include "Block.h"
typedef __SIZE_TYPE__ size_t;
typedef __UINT32_TYPE__ uint32_t;
typedef __INT32_TYPE__ int32_t;
typedef __UINTPTR_TYPE__ uintptr_t;

/* Block flags (struct block.flags). Bits 1..15 hold the heap reference count times two. */
enum {
    BLOCK_DEALLOCATING = 0x0001,
    BLOCK_REFCOUNT_MASK = 0xfffe,
    BLOCK_REFCOUNT_ONE = 2,
    BLOCK_IS_NOESCAPE = 1 << 23,
    BLOCK_NEEDS_FREE = 1 << 24,
    BLOCK_HAS_COPY_DISPOSE = 1 << 25,
    BLOCK_HAS_CTOR = 1 << 26,
    BLOCK_IS_GC = 1 << 27,
    BLOCK_IS_GLOBAL = 1 << 28,
    BLOCK_USE_STRET = 1 << 29,
    BLOCK_HAS_SIGNATURE = 1 << 30,
};
#define BLOCK_HAS_EXTENDED_LAYOUT (1u << 31)

/* Flags the compiler passes to _Block_object_assign / _Block_object_dispose. */
enum {
    BLOCK_FIELD_IS_OBJECT = 3,
    BLOCK_FIELD_IS_BLOCK = 7,
    BLOCK_FIELD_IS_BYREF = 8,
    BLOCK_FIELD_IS_WEAK = 16,
    BLOCK_BYREF_CALLER = 128,
    BLOCK_FIELD_ALL = BLOCK_FIELD_IS_OBJECT | BLOCK_FIELD_IS_BLOCK | BLOCK_FIELD_IS_BYREF |
                      BLOCK_FIELD_IS_WEAK | BLOCK_BYREF_CALLER,
};

/* __block variable flags (struct byref.flags); refcount bits as for blocks. */
enum {
    BLOCK_BYREF_LAYOUT_MASK = 0xf << 28,
    BLOCK_BYREF_LAYOUT_EXTENDED = 1 << 28,
    BLOCK_BYREF_IS_GC = 1 << 27,
    BLOCK_BYREF_HAS_COPY_DISPOSE = 1 << 25,
    BLOCK_BYREF_NEEDS_FREE = 1 << 24,
};

struct tirol_block_desc {          /* descriptor: always present */
    unsigned long reserved;
    unsigned long size;            /* size of the whole block literal */
};
struct tirol_block_desc_helpers {  /* follows when BLOCK_HAS_COPY_DISPOSE */
    void (*copy)(void *dst, const void *src);
    void (*dispose)(const void *);
};
struct tirol_block_desc_sig {      /* follows when BLOCK_HAS_SIGNATURE */
    const char *signature;
    const char *layout;            /* GC layout, or extended layout when that flag is set */
};

struct tirol_block {               /* every block literal starts with this */
    void *isa;
    volatile int32_t flags;
    int32_t reserved;
    void (*invoke)(void *, ...);
    struct tirol_block_desc *descriptor;
    /* captured variables follow */
};

struct tirol_byref {               /* every __block variable starts with this */
    void *isa;
    struct tirol_byref *forwarding;
    volatile int32_t flags;
    uint32_t size;                 /* size of the whole byref structure */
    /* BLOCK_BYREF_HAS_COPY_DISPOSE: keep, destroy; LAYOUT_EXTENDED: layout; then the variable */
};
struct tirol_byref_helpers {
    void (*keep)(struct tirol_byref *dst, struct tirol_byref *src);
    void (*destroy)(struct tirol_byref *);
};

/* Installed by the Objective-C runtime (ARC interaction): retain/release for captured
 * objects, and destructInstance run on a heap block before its memory is freed. */
typedef struct {
    size_t size;
    void (*retain)(const void *);
    void (*release)(const void *);
    void (*destructInstance)(const void *);
} Block_callbacks_RR;

void _Block_use_RR2(const Block_callbacks_RR *callbacks);
size_t Block_size(void *block);
int _Block_has_signature(void *block);
const char *_Block_signature(void *block);
int _Block_use_stret(void *block);
const char *_Block_layout(void *block);
const char *_Block_extended_layout(void *block);
int _Block_tryRetain(const void *block);
int _Block_isDeallocating(const void *block);
extern void *_NSConcreteMallocBlock[32];
extern void *_NSConcreteAutoBlock[32];
extern void *_NSConcreteFinalizingBlock[32];
extern void *_NSConcreteWeakBlockVariable[32];
#endif
