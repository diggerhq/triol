/* Synthetic Swift heap object, arm64 Darwin metadata address point. */
#include "testlib.h"
#include "voucher.h"

static dispatch_queue_t queue;
static int runs;
static void *expected;

static void nested(void *unused) {
  (void)unused;
  dispatch_assert_queue(queue);
  dispatch_assert_queue(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0));
}

static void invoke(void *job, void *context, uint32_t flags) {
  CHECK(job == expected && !context && !flags);
  CHECK(!dispatch_swift_job_should_yield());
  CHECK(dispatch_verify_current_queue_4swiftonly(queue));
  CHECK(!dispatch_verify_current_queue_4swiftonly(dispatch_get_main_queue()));
  dispatch_assert_queue(queue);
  dispatch_assert_queue(dispatch_get_global_queue(QOS_CLASS_DEFAULT, 0));
  dispatch_sync_f(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), 0, nested);
  CHECK(!voucher_copy());
  runs++;
}
static void drain(void *unused) { (void)unused; }

int main(void) {
  dispatch_assert_queue(dispatch_get_main_queue());
  CHECK(!dispatch_get_global_queue(QOS_CLASS_DEFAULT, 4));
  CHECK(dispatch_get_global_queue(QOS_CLASS_DEFAULT, 0));
  queue = dispatch_queue_create("swift", 0);
  struct {
    uintptr_t kind, opaque, objc[3], type;
    void (*call)(void *, void *, uint32_t);
  } metadata = {.call = invoke};
  struct { void *metadata; uintptr_t refs; } job = {&metadata, 1};
  expected = &job;
  CHECK(!voucher_copy());
  struct voucher_s token = {1};
  CHECK(!voucher_adopt(&token));
  voucher_t copy = voucher_copy();
  CHECK(copy == &token);
  dispatch_suspend(queue);
  dispatch_async_swift_job(queue, &job, QOS_CLASS_DEFAULT);
  CHECK(!runs);
  dispatch_resume(queue);
  dispatch_sync_f(queue, 0, drain);
  CHECK(runs == 1);
  CHECK(voucher_adopt(0) == copy);
  CHECK(token.refs == 2);
  os_release(&token);
  CHECK(!voucher_copy());
  CHECK(!voucher_adopt(copy));
  CHECK(voucher_adopt(0) == copy);
  os_release(copy);
  CHECK(token.refs == 0);
  dispatch_release(queue);
  PASS("dispatch_swift");
}
