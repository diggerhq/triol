// N03 reference program for an authorized Mac: the same schedule as
// tests/rl_trace.c, written against real Foundation, printing the same lines.
// UNTESTED: this lane has no Mac. Build and capture per tests/mac/README.md;
// grade the 50 captures with tests/grade.py. The Mac result, not this file's
// author, decides whether tests/expected/rl_trace.txt is right.
#import <Foundation/Foundation.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>

static double U = 0.01;
static NSOperationQueue *gQ;
static NSLock *gOut;

static const char *ShortMode(NSString *m) {
    if (!m) return "-";
    if ([m isEqual:NSDefaultRunLoopMode]) return "default";
    if ([m isEqual:NSEventTrackingRunLoopMode]) return "tracking";
    return m.UTF8String;
}

static void Ev(const char *name, const char *allowed) {
    const char *run = "-";
    if (NSThread.isMainThread) run = ShortMode(NSRunLoop.mainRunLoop.currentMode);
    [gOut lock];
    printf("EV %s run=%s allowed=%s\n", name, run, allowed);
    fflush(stdout);
    [gOut unlock];
}

@interface Tracer : NSObject
@property(atomic) BOOL workerQuit;
@property int cFires;
@end

@implementation Tracer
- (void)workerMain {
    NSRunLoop *rl = NSRunLoop.currentRunLoop;
    NSTimer *keep = [NSTimer timerWithTimeInterval:1e9 repeats:NO block:^(NSTimer *t) {}];
    [rl addTimer:keep forMode:NSDefaultRunLoopMode];
    while (!self.workerQuit) [rl runMode:NSDefaultRunLoopMode beforeDate:NSDate.distantFuture];
    [keep invalidate];
}
- (void)ping { Ev("ping", "any"); }
- (void)quit { self.workerQuit = YES; }
- (void)timerA:(NSTimer *)t { Ev("timerA", "default"); }
- (void)timerB:(NSTimer *)t {
    Ev("timerB", "tracking");
    [NSOperationQueue.mainQueue addOperationWithBlock:^{ Ev("mainop2", "common"); }];
}
- (void)timerC:(NSTimer *)t {
    char name[16];
    snprintf(name, sizeof name, "timerC%d", ++self.cFires);
    Ev(name, "common");
    if (self.cFires == 3) [t invalidate];
}
- (void)timerD:(NSTimer *)t {
    Ev("timerD", "default");
    [NSNotificationCenter.defaultCenter postNotificationName:@"Tick" object:nil];
}
- (void)noteMain:(NSNotification *)n { Ev("note-main", "any"); }
- (void)delayed { Ev("delayed", "default"); }
- (void)cancelled { Ev("cancelled-SHOULD-NOT-RUN", "default"); }
- (void)perfTracking { Ev("perf-tracking", "tracking"); }
@end

static void RunModeUntil(NSRunLoopMode mode, NSDate *limit) {
    while (NSDate.date.timeIntervalSinceReferenceDate < limit.timeIntervalSinceReferenceDate) {
        if (![NSRunLoop.mainRunLoop runMode:mode beforeDate:limit]) { Ev("mode-empty", "any"); return; }
    }
}

int main(void) {
    @autoreleasepool {
        const char *s = getenv("N03_SCALE");
        if (s && atof(s) > 0) U = 0.01 * atof(s);
        gOut = [NSLock new];
        gQ = [NSOperationQueue new];
        gQ.name = @"trace";
        Tracer *tr = [Tracer new];
        Tracer *other = [Tracer new];
        NSRunLoop *rl = NSRunLoop.mainRunLoop;

        NSThread *w = [[NSThread alloc] initWithTarget:tr selector:@selector(workerMain) object:nil];
        [w start];
        [tr performSelector:@selector(ping) onThread:w withObject:nil waitUntilDone:YES];
        Ev("ping-done", "any");
        [tr performSelector:@selector(quit) onThread:w withObject:nil waitUntilDone:NO];

        [NSNotificationCenter.defaultCenter addObserver:tr selector:@selector(noteMain:) name:@"Tick" object:nil];
        [NSNotificationCenter.defaultCenter addObserverForName:@"Tick" object:nil queue:gQ usingBlock:^(NSNotification *n) {
            Ev(NSOperationQueue.currentQueue == gQ ? "note-queue" : "note-queue-WRONG-QUEUE", "any");
        }];

        NSDate *t0 = NSDate.date;
        NSDate *(^at)(double) = ^(double u) { return [t0 dateByAddingTimeInterval:u * U]; };
        NSTimer *ta = [[NSTimer alloc] initWithFireDate:at(5) interval:0 target:tr selector:@selector(timerA:) userInfo:nil repeats:NO];
        NSTimer *tb = [[NSTimer alloc] initWithFireDate:at(10) interval:0 target:tr selector:@selector(timerB:) userInfo:nil repeats:NO];
        NSTimer *tc = [[NSTimer alloc] initWithFireDate:at(6) interval:6 * U target:tr selector:@selector(timerC:) userInfo:nil repeats:YES];
        NSTimer *td = [[NSTimer alloc] initWithFireDate:at(15) interval:0 target:tr selector:@selector(timerD:) userInfo:nil repeats:NO];
        NSTimer *keep = [[NSTimer alloc] initWithFireDate:NSDate.distantFuture interval:0 target:tr selector:@selector(timerA:) userInfo:nil repeats:NO];
        [rl addTimer:ta forMode:NSDefaultRunLoopMode];
        [rl addTimer:tb forMode:NSEventTrackingRunLoopMode];
        [rl addTimer:tc forMode:NSRunLoopCommonModes];
        [rl addTimer:td forMode:NSDefaultRunLoopMode];
        [rl addTimer:keep forMode:NSEventTrackingRunLoopMode];
        [tr performSelector:@selector(delayed) withObject:nil afterDelay:27 * U + t0.timeIntervalSinceNow];
        [other performSelector:@selector(cancelled) withObject:nil afterDelay:28 * U + t0.timeIntervalSinceNow];
        [NSObject cancelPreviousPerformRequestsWithTarget:other selector:@selector(cancelled) object:nil];

        Ev("phase-default", "any");
        NSBlockOperation *o1 = [NSBlockOperation blockOperationWithBlock:^{
            Ev("op1", "any");
            [tr performSelectorOnMainThread:@selector(perfTracking) withObject:nil waitUntilDone:NO modes:@[ NSEventTrackingRunLoopMode ]];
        }];
        NSBlockOperation *o2 = [NSBlockOperation blockOperationWithBlock:^{
            Ev("op2", "any");
            [NSOperationQueue.mainQueue addOperationWithBlock:^{ Ev("mainop", "common"); }];
        }];
        [o2 addDependency:o1];
        [gQ addOperation:o2];
        [gQ addOperation:o1];

        RunModeUntil(NSDefaultRunLoopMode, at(8));
        Ev("phase-tracking", "any");
        RunModeUntil(NSEventTrackingRunLoopMode, at(20));
        Ev("phase-default", "any");
        RunModeUntil(NSDefaultRunLoopMode, at(32));
        Ev("end", "any");
        [keep invalidate];
        [td invalidate];
        [tc invalidate];
    }
    return 0;
}
