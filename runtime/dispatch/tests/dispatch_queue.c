/* Serial queue FIFO order, labels, global queue labels, current-queue label. */
#include "testlib.h"

static int order[200];
static int n;

static void record(void *ctxt) { order[n++] = (int)(long)ctxt; }

static const char *seen_label;
static void read_label(void *ctxt) {
  (void)ctxt;
  seen_label = dispatch_queue_get_label(DISPATCH_CURRENT_QUEUE_LABEL);
}

int main(void) {
  dispatch_queue_t q = dispatch_queue_create("org.tirol.r02.serial", DISPATCH_QUEUE_SERIAL);
  CHECK(q != 0);
  for (long i = 0; i < 200; i++) dispatch_async_f(q, (void *)i, record);
  dispatch_sync_f(q, 0, read_label);
  CHECK(n == 200);
  for (int i = 0; i < 200; i++) CHECK(order[i] == i);
  printf("fifo 200 ok\n");
  printf("label %s\n", dispatch_queue_get_label(q));
  printf("current %s\n", seen_label);
  printf("main %s\n", dispatch_queue_get_label(dispatch_get_main_queue()));
  printf("default %s\n", dispatch_queue_get_label(dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_DEFAULT, 0)));
  printf("high %s\n", dispatch_queue_get_label(dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_HIGH, 0)));
  printf("low %s\n", dispatch_queue_get_label(dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_LOW, 0)));
  printf("background %s\n", dispatch_queue_get_label(dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_BACKGROUND, 0)));
  printf("qos-ui %s\n", dispatch_queue_get_label(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0)));
  dispatch_release(q);
  PASS("dispatch_queue");
}
