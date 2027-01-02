// SPDX-License-Identifier: Apache-2.0
#import <Foundation/Foundation.h>
#import "Fixture.h"
#include <stdlib.h>

@interface Subject : NSObject
@property int number;
@property int other;
@end

static Subject *subject;
static int removed;
@implementation Subject
- (void)removeObserver:(NSObject *)observer forKeyPath:(NSString *)key {
    [super removeObserver:observer forKeyPath:key];
    removed++;
}
@end

const void *fixture(void) { return (__bridge const void *)subject; }
int value(void) { return subject.number; }
void setValue(int number) { subject.number = number; }
void setOther(int number) { subject.other = number; }
int removals(void) { return removed; }
void requireRemoval(void) { if (removed != 1) exit(79); }

extern void exercise(void);
int main(void) {
    @autoreleasepool {
        subject = [Subject new];
        subject.number = 10;
        exercise();
        subject = nil;
    }
}
