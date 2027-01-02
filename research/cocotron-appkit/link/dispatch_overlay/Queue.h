// SPDX-License-Identifier: Apache-2.0
#import <dispatch/dispatch.h>
#import <mach/mach_time.h>
#pragma clang assume_nonnull begin
static inline dispatch_block_t __attribute__((ns_returns_retained))
tirolBlock(unsigned long flags, unsigned int qos, int priority,
           dispatch_block_t block) {
  if (qos)
    return dispatch_block_create_with_qos_class(flags, qos, priority, block);
  return dispatch_block_create(flags, block);
}
static inline dispatch_source_t __attribute__((ns_returns_retained))
tirolTimer(dispatch_queue_t q) {
  return dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, q);
}
static inline id<OS_dispatch_source_signal> __attribute__((ns_returns_retained))
tirolSignal(int sig, dispatch_queue_t _Nullable q) {
  return dispatch_source_create(DISPATCH_SOURCE_TYPE_SIGNAL, sig, 0, q);
}
static inline void tirolResume(id<OS_dispatch_source> source) {
  dispatch_resume((dispatch_source_t)source);
}
static inline void tirolHandler(id<OS_dispatch_source> source,
                                dispatch_block_t _Nullable block) {
  dispatch_source_set_event_handler((dispatch_source_t)source, block);
}
static inline int64_t tirolDistance(uint64_t a, uint64_t b) {
  mach_timebase_info_data_t t;
  mach_timebase_info(&t);
  __int128 n = ((__int128)b - a) * t.numer / t.denom;
  return n > INT64_MAX ? INT64_MAX : n < INT64_MIN ? INT64_MIN : n;
}
#pragma clang assume_nonnull end
// Keep the dispatch-created block opaque so Swift never re-bridges it.
#pragma clang assume_nonnull begin
void *tirolCreateItem(unsigned long flags, dispatch_block_t block);
void tirolReleaseItem(void *item);
void tirolCancelItem(void *item);
int tirolCancelled(void *item);
void tirolSubmit(dispatch_queue_t queue, void *item);
void tirolSubmitAfter(dispatch_queue_t queue, uint64_t deadline, void *item);
#pragma clang assume_nonnull end
