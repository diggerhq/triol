/* R02: Tirol libdispatch public interface (subset). Apache-2.0, original code.
 *
 * Names, signatures and constant values follow the public Darwin libdispatch API
 * (apple-oss-distributions/libdispatch and swift-corelibs-libdispatch, Apache-2.0,
 * read as interface facts; see PROVENANCE.json). Programs written against this
 * header also build unchanged against the macOS SDK's <dispatch/dispatch.h>.
 * Entry points Tirol does not implement yet are declared and trap as
 * UNSUPPORTED dispatch:<name> (README "Unsupported"). */
#ifndef TIROL_DISPATCH_H
#define TIROL_DISPATCH_H

#include <stddef.h>
#include <stdint.h>
#include <stdbool.h>

#define DISPATCH_API_VERSION 20181008

#ifdef __cplusplus
#define DISPATCH_EXPORT extern "C" __attribute__((visibility("default")))
#else
#define DISPATCH_EXPORT extern __attribute__((visibility("default")))
#endif
#define DISPATCH_NOTHROW __attribute__((__nothrow__))
#define DISPATCH_NORETURN __attribute__((__noreturn__))

typedef union {
  struct dispatch_object_s *_do;
  struct dispatch_queue_s *_dq;
  struct dispatch_source_s *_ds;
  struct dispatch_group_s *_dg;
  struct dispatch_semaphore_s *_dsema;
} dispatch_object_t __attribute__((__transparent_union__));

typedef struct dispatch_queue_s *dispatch_queue_t;
typedef struct dispatch_queue_s *dispatch_queue_global_t;
typedef struct dispatch_queue_s *dispatch_queue_serial_t;
typedef struct dispatch_queue_s *dispatch_queue_main_t;
typedef struct dispatch_queue_s *dispatch_queue_concurrent_t;
typedef struct dispatch_queue_attr_s *dispatch_queue_attr_t;
typedef struct dispatch_group_s *dispatch_group_t;
typedef struct dispatch_semaphore_s *dispatch_semaphore_t;
typedef struct dispatch_source_s *dispatch_source_t;
typedef const struct dispatch_source_type_s *dispatch_source_type_t;

typedef void (*dispatch_function_t)(void *);
typedef uint64_t dispatch_time_t;
typedef long dispatch_once_t;
typedef long dispatch_queue_priority_t;
typedef unsigned int dispatch_qos_class_t;

#ifdef __BLOCKS__
typedef void (^dispatch_block_t)(void);
#endif

#define DISPATCH_TIME_NOW (0ull)
#define DISPATCH_TIME_FOREVER (~0ull)
#define NSEC_PER_SEC 1000000000ull
#define NSEC_PER_MSEC 1000000ull
#define USEC_PER_SEC 1000000ull
#define NSEC_PER_USEC 1000ull

#define DISPATCH_QUEUE_PRIORITY_HIGH 2
#define DISPATCH_QUEUE_PRIORITY_DEFAULT 0
#define DISPATCH_QUEUE_PRIORITY_LOW (-2)
#define DISPATCH_QUEUE_PRIORITY_BACKGROUND (-32768)

#ifndef QOS_CLASS_USER_INTERACTIVE
#define QOS_CLASS_USER_INTERACTIVE 0x21
#define QOS_CLASS_USER_INITIATED 0x19
#define QOS_CLASS_DEFAULT 0x15
#define QOS_CLASS_UTILITY 0x11
#define QOS_CLASS_BACKGROUND 0x09
#define QOS_CLASS_UNSPECIFIED 0x00
#endif

#define DISPATCH_APPLY_AUTO ((dispatch_queue_t)0)
#define DISPATCH_QUEUE_SERIAL ((dispatch_queue_attr_t)0)

DISPATCH_EXPORT struct dispatch_queue_attr_s _dispatch_queue_attr_concurrent;
#define DISPATCH_QUEUE_CONCURRENT ((dispatch_queue_attr_t)&_dispatch_queue_attr_concurrent)

DISPATCH_EXPORT struct dispatch_queue_s _dispatch_main_q;

/* Objects */
DISPATCH_EXPORT void dispatch_retain(dispatch_object_t object) DISPATCH_NOTHROW;
DISPATCH_EXPORT void dispatch_release(dispatch_object_t object) DISPATCH_NOTHROW;
DISPATCH_EXPORT void *dispatch_get_context(dispatch_object_t object) DISPATCH_NOTHROW;
DISPATCH_EXPORT void dispatch_set_context(dispatch_object_t object, void *context) DISPATCH_NOTHROW;
DISPATCH_EXPORT void dispatch_set_finalizer_f(dispatch_object_t object,
                                              dispatch_function_t finalizer) DISPATCH_NOTHROW;
DISPATCH_EXPORT void dispatch_suspend(dispatch_object_t object) DISPATCH_NOTHROW;
DISPATCH_EXPORT void dispatch_resume(dispatch_object_t object) DISPATCH_NOTHROW;
DISPATCH_EXPORT void dispatch_activate(dispatch_object_t object) DISPATCH_NOTHROW;

/* Time: only DISPATCH_TIME_NOW and DISPATCH_TIME_FOREVER are served (no clock yet). */
DISPATCH_EXPORT dispatch_time_t dispatch_time(dispatch_time_t when, int64_t delta) DISPATCH_NOTHROW;

/* Queues */
DISPATCH_EXPORT dispatch_queue_global_t dispatch_get_global_queue(intptr_t identifier,
                                                                 uintptr_t flags) DISPATCH_NOTHROW;
#define dispatch_get_main_queue() ((dispatch_queue_main_t)&_dispatch_main_q)
DISPATCH_EXPORT dispatch_queue_t dispatch_queue_create(const char *label,
                                                       dispatch_queue_attr_t attr) DISPATCH_NOTHROW;
DISPATCH_EXPORT const char *dispatch_queue_get_label(dispatch_queue_t queue) DISPATCH_NOTHROW;
#define DISPATCH_CURRENT_QUEUE_LABEL ((dispatch_queue_t)0)
DISPATCH_EXPORT void dispatch_set_target_queue(dispatch_object_t object,
                                               dispatch_queue_t queue) DISPATCH_NOTHROW;
DISPATCH_EXPORT void dispatch_async_f(dispatch_queue_t queue, void *context,
                                      dispatch_function_t work) DISPATCH_NOTHROW;
DISPATCH_EXPORT void dispatch_sync_f(dispatch_queue_t queue, void *context,
                                     dispatch_function_t work);
DISPATCH_EXPORT void dispatch_barrier_async_f(dispatch_queue_t queue, void *context,
                                              dispatch_function_t work) DISPATCH_NOTHROW;
DISPATCH_EXPORT void dispatch_barrier_sync_f(dispatch_queue_t queue, void *context,
                                             dispatch_function_t work);
DISPATCH_EXPORT void dispatch_apply_f(size_t iterations, dispatch_queue_t queue,
                                      void *context, void (*work)(void *, size_t));
DISPATCH_EXPORT void dispatch_after_f(dispatch_time_t when, dispatch_queue_t queue,
                                      void *context, dispatch_function_t work);
DISPATCH_EXPORT void dispatch_queue_set_specific(dispatch_queue_t queue, const void *key,
                                                 void *context,
                                                 dispatch_function_t destructor);
DISPATCH_EXPORT void *dispatch_queue_get_specific(dispatch_queue_t queue, const void *key);
DISPATCH_EXPORT void *dispatch_get_specific(const void *key);
DISPATCH_EXPORT DISPATCH_NORETURN void dispatch_main(void);

/* Once */
DISPATCH_EXPORT void dispatch_once_f(dispatch_once_t *predicate, void *context,
                                     dispatch_function_t function);

/* Groups */
DISPATCH_EXPORT dispatch_group_t dispatch_group_create(void) DISPATCH_NOTHROW;
DISPATCH_EXPORT void dispatch_group_enter(dispatch_group_t group) DISPATCH_NOTHROW;
DISPATCH_EXPORT void dispatch_group_leave(dispatch_group_t group) DISPATCH_NOTHROW;
DISPATCH_EXPORT intptr_t dispatch_group_wait(dispatch_group_t group, dispatch_time_t timeout);
DISPATCH_EXPORT void dispatch_group_async_f(dispatch_group_t group, dispatch_queue_t queue,
                                            void *context, dispatch_function_t work) DISPATCH_NOTHROW;
DISPATCH_EXPORT void dispatch_group_notify_f(dispatch_group_t group, dispatch_queue_t queue,
                                             void *context, dispatch_function_t work) DISPATCH_NOTHROW;

/* Semaphores */
DISPATCH_EXPORT dispatch_semaphore_t dispatch_semaphore_create(intptr_t value) DISPATCH_NOTHROW;
DISPATCH_EXPORT intptr_t dispatch_semaphore_wait(dispatch_semaphore_t dsema, dispatch_time_t timeout);
DISPATCH_EXPORT intptr_t dispatch_semaphore_signal(dispatch_semaphore_t dsema) DISPATCH_NOTHROW;

/* Swift concurrency SPI. Opaque vouchers use OS object ownership. */
typedef struct voucher_s *voucher_t;
DISPATCH_EXPORT voucher_t voucher_copy(void);
DISPATCH_EXPORT voucher_t voucher_adopt(voucher_t voucher);
DISPATCH_EXPORT void dispatch_async_swift_job(dispatch_queue_t queue, void *job,
                                              dispatch_qos_class_t qos);
DISPATCH_EXPORT bool dispatch_swift_job_should_yield(void);
DISPATCH_EXPORT bool dispatch_verify_current_queue_4swiftonly(dispatch_queue_t queue);
#ifdef __APPLE__
DISPATCH_EXPORT void dispatch_assert_queue(dispatch_queue_t queue) __asm__("_dispatch_assert_queue$V2");
#else
DISPATCH_EXPORT void dispatch_assert_queue(dispatch_queue_t queue);
#endif

/* One-shot timer sources. */
struct timespec;
DISPATCH_EXPORT dispatch_time_t dispatch_walltime(const struct timespec *ts, int64_t delta);
DISPATCH_EXPORT const struct dispatch_source_type_s _dispatch_source_type_timer;
#define DISPATCH_SOURCE_TYPE_TIMER (&_dispatch_source_type_timer)
DISPATCH_EXPORT void dispatch_source_set_timer(dispatch_source_t source, dispatch_time_t start,
                                               uint64_t interval, uint64_t leeway);
DISPATCH_EXPORT void dispatch_source_set_event_handler_f(dispatch_source_t source,
                                                         dispatch_function_t handler);
DISPATCH_EXPORT dispatch_source_t dispatch_source_create(dispatch_source_type_t type, uintptr_t handle,
                                                         uintptr_t mask, dispatch_queue_t queue);

#ifdef __BLOCKS__
DISPATCH_EXPORT void dispatch_async(dispatch_queue_t queue, dispatch_block_t block);
DISPATCH_EXPORT void dispatch_sync(dispatch_queue_t queue, dispatch_block_t block);
DISPATCH_EXPORT void dispatch_barrier_async(dispatch_queue_t queue, dispatch_block_t block);
DISPATCH_EXPORT void dispatch_barrier_sync(dispatch_queue_t queue, dispatch_block_t block);
DISPATCH_EXPORT void dispatch_apply(size_t iterations, dispatch_queue_t queue,
                                    void (^block)(size_t));
DISPATCH_EXPORT void dispatch_after(dispatch_time_t when, dispatch_queue_t queue, dispatch_block_t block);
DISPATCH_EXPORT void dispatch_once(dispatch_once_t *predicate, dispatch_block_t block);
DISPATCH_EXPORT void dispatch_group_async(dispatch_group_t group, dispatch_queue_t queue,
                                          dispatch_block_t block);
DISPATCH_EXPORT void dispatch_group_notify(dispatch_group_t group, dispatch_queue_t queue,
                                           dispatch_block_t block);
#endif

#endif
