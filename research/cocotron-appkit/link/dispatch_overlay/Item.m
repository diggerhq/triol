// SPDX-License-Identifier: Apache-2.0
#import <Block.h>
#import <dispatch/dispatch.h>

void *tirolCreateItem(unsigned long flags, dispatch_block_t block) {
  return dispatch_block_create(flags, block);
}
void tirolReleaseItem(void *item) { Block_release(item); }
void tirolCancelItem(void *item) { dispatch_block_cancel(item); }
int tirolCancelled(void *item) { return dispatch_block_testcancel(item); }
void tirolSubmit(dispatch_queue_t queue, void *item) {
  dispatch_async(queue, item);
}
void tirolSubmitAfter(dispatch_queue_t queue, uint64_t deadline, void *item) {
  dispatch_after(deadline, queue, item);
}
