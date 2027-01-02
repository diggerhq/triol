/* L04 libsystem_kernel: mach_msg and the MIG reply port. Apache-2.0, original code.
 *
 * mach_msg retries a send interrupted by a signal unless the caller asked to see
 * interruptions (MACH_SEND_INTERRUPT), and retries only the receive half when the receive
 * was interrupted (unless MACH_RCV_INTERRUPT). Constants below are the values recorded in
 * facts/xnu-l04.json; tools/run.py checks that they still match. */
#include "mig_support.h"

#define MACH_SEND_MSG 0x1
#define MACH_RCV_MSG 0x2
#define MACH_SEND_INTERRUPT 0x40
#define MACH_RCV_INTERRUPT 0x400
#define MACH_SEND_INTERRUPTED 0x10000007
#define MACH_RCV_INTERRUPTED 0x10004005
#define MACH_PORT_RIGHT_RECEIVE 1

kern_return_t mach_msg_trap(mach_msg_header_t *, int, u32, u32, mach_port_t, u32, mach_port_t);
kern_return_t mach_msg_overwrite_trap(mach_msg_header_t *, int, u32, u32, mach_port_t, u32,
                                      mach_port_t, mach_msg_header_t *);
mach_port_t mach_reply_port(void);
mach_port_t task_self_trap(void);
kern_return_t _kernelrpc_mach_port_mod_refs_trap(mach_port_t, mach_port_t, u32, int);

extern u32 l04_reply_port_main;

L04_HIDDEN void cpy(void *dst, const void *src, u32 n) {
  u8 *d = dst;
  const u8 *s = src;
  for (u32 i = 0; i < n; i++) d[i] = s[i];
}

kern_return_t mach_msg(mach_msg_header_t *msg, int option, u32 send_size, u32 rcv_size,
                       mach_port_t rcv_name, u32 timeout, mach_port_t notify) {
  kern_return_t kr;
  do {
    kr = mach_msg_trap(msg, option, send_size, rcv_size, rcv_name, timeout, notify);
  } while (kr == MACH_SEND_INTERRUPTED && !(option & MACH_SEND_INTERRUPT));
  while (kr == MACH_RCV_INTERRUPTED && !(option & MACH_RCV_INTERRUPT))
    kr = mach_msg_trap(msg, option & ~MACH_SEND_MSG, 0, rcv_size, rcv_name, timeout, notify);
  return kr;
}

kern_return_t mach_msg_overwrite(mach_msg_header_t *msg, int option, u32 send_size,
                                 u32 rcv_size, mach_port_t rcv_name, u32 timeout,
                                 mach_port_t notify, mach_msg_header_t *rcv_msg,
                                 u32 rcv_scatter_size) {
  kern_return_t kr;
  (void)rcv_scatter_size;
  do {
    kr = mach_msg_overwrite_trap(msg, option, send_size, rcv_size, rcv_name, timeout, notify,
                                 rcv_msg);
  } while (kr == MACH_SEND_INTERRUPTED && !(option & MACH_SEND_INTERRUPT));
  while (kr == MACH_RCV_INTERRUPTED && !(option & MACH_RCV_INTERRUPT))
    kr = mach_msg_overwrite_trap(msg, option & ~MACH_SEND_MSG, 0, rcv_size, rcv_name, timeout,
                                 notify, rcv_msg);
  return kr;
}

static u32 *reply_slot(void) {
  u64 tb;
  __asm__ volatile("mrs %0, TPIDRRO_EL0" : "=r"(tb));
  return tb ? (u32 *)(tb + 16) : &l04_reply_port_main;
}

mach_port_t mig_get_reply_port(void) {
  u32 *slot = reply_slot();
  if (*slot == 0) *slot = mach_reply_port();
  return *slot;
}

void mig_dealloc_reply_port(mach_port_t port) {
  u32 *slot = reply_slot();
  if (*slot == port) *slot = 0;
  _kernelrpc_mach_port_mod_refs_trap(task_self_trap(), port, MACH_PORT_RIGHT_RECEIVE, -1);
}

/* A successful RPC returns the loan to the calling thread. Its receive
 * right stays cached until the receive-error path explicitly deallocates it. */
void mig_put_reply_port(mach_port_t port) {
  (void)port;
}

/* libdispatch registers an immutable, process-lifetime table at startup.
 * Keep the clear slot even though CFRunLoop only calls adopt and revert. */
typedef struct {
  u64 version;
  int (*set)(mach_msg_header_t *);
  void (*clear)(mach_msg_header_t *);
  void *(*adopt)(mach_msg_header_t *);
  void (*revert)(void *);
} voucher_ops;
_Static_assert(__builtin_offsetof(voucher_ops, adopt) == 24 &&
               __builtin_offsetof(voucher_ops, revert) == 32, "LP64 voucher ABI");
static const voucher_ops *voucher_provider;

int __libkernel_voucher_init(const voucher_ops *ops) {
  __atomic_store_n(&voucher_provider, ops, __ATOMIC_RELEASE);
  return 0;
}

static const voucher_ops *registered_vouchers(void) {
  /* Use LDAR on baseline ARM64. Darwin acquire alone can emit LDAPR. */
  const voucher_ops *ops = __atomic_load_n(&voucher_provider, __ATOMIC_SEQ_CST);
  return ops && ops->version >= 1 ? ops : 0;
}

int voucher_mach_msg_set(mach_msg_header_t *msg) {
  const voucher_ops *ops = registered_vouchers();
  return ops && ops->set ? ops->set(msg) : 0;
}

/* F04 passes unmarked legacy words through and admits no live vouchers.
 * An unchanged state is the full LP64 sentinel, including the high bits.
 * Stop on any ownership transfer that would require a voucher provider. */
void *voucher_mach_msg_adopt(mach_msg_header_t *msg) {
  const voucher_ops *ops = registered_vouchers();
  if (ops && ops->adopt) return ops->adopt(msg);
  u8 *header = (u8 *)msg;
  u32 bits = g32(header, 0);
  u32 disposition = (bits >> 16) & 31;
  if (disposition) {
    if ((disposition != 17 && disposition != 19) || g32(header, 16)) {
      __asm__ volatile("brk #0x4c06");
      __builtin_unreachable();
    }
    /* A marked null right transfers nothing. Clear only its metadata. */
    p32(header, 0, bits & ~0x201f0000u);
  }
  return (void *)~0ul;
}

void voucher_mach_msg_revert(void *state) {
  const voucher_ops *ops = registered_vouchers();
  if (ops && ops->revert) {
    ops->revert(state);
    return;
  }
  if (state != (void *)~0ul) {
    __asm__ volatile("brk #0x4c06");
    __builtin_unreachable();
  }
}
