/* L04 libsystem_kernel: helpers shared by the MIG client and mach_msg. Apache-2.0, original.
 * Freestanding: no libc, no compiler-generated memcpy/memset (built with -fno-builtin). */
#ifndef L04_MIG_SUPPORT_H
#define L04_MIG_SUPPORT_H
typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;
typedef unsigned long u64;
typedef int kern_return_t;
typedef u32 mach_port_t;
typedef struct mach_msg_header mach_msg_header_t;

#define L04_HIDDEN __attribute__((visibility("hidden")))

/* Messages are 4-byte packed (README: MIG wire format); access them bytewise so nothing
 * depends on the buffer's alignment. */
static inline void p8(u8 *m, u32 o, u8 v) { m[o] = v; }
static inline void p16(u8 *m, u32 o, u16 v) { m[o] = (u8)v; m[o + 1] = (u8)(v >> 8); }
static inline void p32(u8 *m, u32 o, u32 v) {
  m[o] = (u8)v; m[o + 1] = (u8)(v >> 8); m[o + 2] = (u8)(v >> 16); m[o + 3] = (u8)(v >> 24);
}
static inline void p64(u8 *m, u32 o, u64 v) { p32(m, o, (u32)v); p32(m, o + 4, (u32)(v >> 32)); }
static inline u8 g8(const u8 *m, u32 o) { return m[o]; }
static inline u16 g16(const u8 *m, u32 o) { return (u16)(m[o] | (m[o + 1] << 8)); }
static inline u32 g32(const u8 *m, u32 o) {
  return (u32)m[o] | ((u32)m[o + 1] << 8) | ((u32)m[o + 2] << 16) | ((u32)m[o + 3] << 24);
}
static inline u64 g64(const u8 *m, u32 o) { return (u64)g32(m, o) | ((u64)g32(m, o + 4) << 32); }
static inline u32 pad4(u32 n) { return (n + 3) & ~3u; }
L04_HIDDEN void cpy(void *dst, const void *src, u32 n);

kern_return_t mach_msg(mach_msg_header_t *msg, int option, u32 send_size, u32 rcv_size,
                       mach_port_t rcv_name, u32 timeout, mach_port_t notify);
mach_port_t mig_get_reply_port(void);
void mig_put_reply_port(mach_port_t port);
void mig_dealloc_reply_port(mach_port_t port);
#endif
