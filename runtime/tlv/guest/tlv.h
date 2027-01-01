/* L01 guest TLV runtime: interface. Original code, Apache-2.0.
 *
 * A descriptor is what the static linker emits in S_THREAD_LOCAL_VARIABLES, 24 bytes:
 * the thunk a compiled access calls (x0 = descriptor, result x0 = variable address),
 * the key of the image's per-thread block and the variable's offset in that block. */
#ifndef TIROL_TLV_H
#define TIROL_TLV_H

#ifndef __ASSEMBLER__
typedef unsigned long tlv_u64;

struct tlv_descriptor {
  void *(*thunk)(struct tlv_descriptor *);
  tlv_u64 key;
  tlv_u64 offset;
};

#endif

/* Thread-specific data (TSD): TPIDRRO_EL0 holds the address of the calling thread's
 * slot array (u64 words, slot 0 = self, slot 1 = errno, as C04 uses it). When it is 0
 * the thread is the launch's initial thread and the runtime uses a static array.
 * TLV keys are slot numbers TLV_KEY_FIRST .. TLV_KEY_FIRST + TLV_MAX_IMAGES - 1 and
 * TLV_KEY_ATEXIT holds the thread's _tlv_atexit list. A TSD array must therefore have at
 * least TLV_TSD_SLOTS_MIN slots. These numbers are Tirol-defined (not Darwin's), pending
 * the pthread key contract (K01 and the pthread ABI ticket). */
#define TLV_KEY_FIRST 0x70ul
#define TLV_MAX_IMAGES 16ul
#define TLV_KEY_ATEXIT (TLV_KEY_FIRST + TLV_MAX_IMAGES)
#define TLV_TSD_SLOTS_MIN (TLV_KEY_ATEXIT + 1)

#define TLV_MAX_ALIGN_LOG2 12ul
#ifndef TLV_ARENA_SIZE
#define TLV_ARENA_SIZE (256ul * 1024)
#endif
#define TLV_ATEXIT_ROUNDS 8

/* Traps. Each stops the thread; none returns. */
#define TLV_BRK_UNBOUND 0x101 /* a thunk still bound to _tlv_bootstrap was called */
#define TLV_BRK_NOMEM 0x102   /* no room for a thread's block or an atexit entry */
#define TLV_BRK_BADKEY 0x103  /* a descriptor's key names no registered image */
#define TLV_BRK_ATEXIT 0x104  /* destructors kept registering more after 8 rounds */

/* Registration errors (negative returns of tirol_tlv_register). */
#define TLV_EINVAL -22l /* bad template or descriptor; nothing was changed */
#define TLV_EFULL -12l  /* TLV_MAX_IMAGES images already registered */

#ifndef __ASSEMBLER__
/* The symbol every descriptor thunk is bound to in an untouched image
 * (Mach-O name __tlv_bootstrap). Calling it means the loader never registered the image. */
void _tlv_bootstrap(void);

/* Fast path called through descriptors. Preserves every register except x0, x16, x17,
 * x30 and NZCV (clang's arm64-apple-macos TLV call convention, evidence/abi-probe.s). */
void *tlv_get_addr(struct tlv_descriptor *d);

/* Register one image's thread-local template and descriptors (what dyld does at load).
 * Checks everything first: each thunk must be _tlv_bootstrap, each key 0, each offset
 * < size, init_size <= size, size > 0 and align_log2 <= 12. Then assigns a key and rewrites
 * every descriptor (key first, thunk last with release order). Returns the key or a
 * negative TLV_E* value. `init` must stay valid and unchanged while the image is loaded. */
long tirol_tlv_register(const void *init, tlv_u64 init_size, tlv_u64 size, tlv_u64 align_log2,
                        struct tlv_descriptor *descs, tlv_u64 count);

/* Register a destructor for the calling thread (C++ thread_local; Mach-O __tlv_atexit).
 * Runs at _tlv_exit in reverse order of registration. */
void _tlv_atexit(void (*fn)(void *), void *obj);

/* Thread teardown (Mach-O __tlv_exit), called by the thread-exit path before the
 * thread's TSD goes away: runs its destructors, then frees every TLV block it owns. */
void _tlv_exit(void);

/* Bytes of the TLV arena in use (blocks, atexit entries and their headers). Tests use it
 * to check teardown frees everything. */
tlv_u64 tirol_tlv_arena_in_use(void);
#endif

#endif
