// Public type facts from R02 and Swift's DispatchGlobalExecutor.cpp.
#include <dispatch/dispatch.h>
extern void dispatch_async_swift_job(dispatch_queue_t, void *, dispatch_qos_class_t);

void probe(dispatch_queue_t queue, void *job, dispatch_qos_class_t qos) {
    dispatch_async_swift_job(queue, job, qos);
}
