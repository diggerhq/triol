/* L16-1-2. Original code, Apache-2.0. See README for the Swift ABI pins. */
#include "internal.h"

typedef void (*invoke_t)(void *, void *, uint32_t);

static void invoke_job(void *job) {
  /* Swift 6.4.4 TargetDispatchClassMetadata on arm64 with ObjC interop:
   * kind, opaque, three ObjC words, vtable type, invoke. Read from the
   * metadata address point, not the preceding heap metadata header.
   * Swift owns both pointers and can destroy the job during invoke. */
  const unsigned char *metadata;
  invoke_t invoke;
  __builtin_memcpy(&metadata, job, sizeof metadata);
  __builtin_memcpy(&invoke, metadata + 6 * sizeof(void *), sizeof invoke);
  invoke(job, 0, 0);
}

EXPORT void dispatch_async_swift_job(dispatch_queue_t queue, void *job, dispatch_qos_class_t qos) {
  (void)qos; /* R02 inherits queue QoS, no per-item override. */
  dispatch_async_f(queue, job, invoke_job);
}

/* No cooperative pools or quantum expiry notifications on K01. */
EXPORT bool dispatch_swift_job_should_yield(void) { return false; }

EXPORT void dispatch_assert_queue(dispatch_queue_t queue) {
  if (!dispatch_verify_current_queue_4swiftonly(queue)) r02_crash(C_ASSERT_QUEUE);
}

/* R02 local vouchers. Adopt transfers +1 to the thread and returns the
 * displaced +1. Copy leaves the slot in place and makes a separate +1. */
#define TSD_VOUCHER 21
extern void *os_retain(void *object);
EXPORT voucher_t voucher_adopt(voucher_t voucher) {
  u64 *slot = &r02_tsd()[TSD_VOUCHER];
  voucher_t old = (voucher_t)*slot;
  *slot = (u64)voucher;
  return old;
}

EXPORT voucher_t voucher_copy(void) {
  voucher_t current = (voucher_t)r02_tsd()[TSD_VOUCHER];
  if (current) os_retain(current);
  return current;
}
