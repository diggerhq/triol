// SPDX-License-Identifier: Apache-2.0
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#include <errno.h>
#include <signal.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

extern char **environ;

// Declarations only. Dynamic lookup lets the ordinary AX control run even
// when the AppKit image omits the private class.
@protocol RemoteAX
+ (NSData *)remoteTokenForLocalUIElement:(id)element;
+ (void)registerRemoteUIProcessIdentifier:(pid_t)pid;
+ (void)unregisterRemoteUIProcessIdentifier:(pid_t)pid;
- (id)initWithRemoteToken:(NSData *)token;
- (pid_t)processIdentifier;
@end

static Class remoteClass(void)
{
    return NSClassFromString(@"NSAccessibilityRemoteUIElement");
}

static NSString *title(pid_t pid)
{
    return [NSString stringWithFormat:@"AX peer %d", pid];
}

static int serve(int fd)
{
    alarm(30);
    [NSApplication sharedApplication];
    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(50, 50, 250, 100)
        styleMask:NSTitledWindowMask backing:NSBackingStoreBuffered defer:NO];
    [window setTitle:title(getpid())];
    [window makeKeyAndOrderFront:nil];
    [NSApp finishLaunching];
    Class cls = remoteClass();
    NSData *token = nil;
    if ([cls respondsToSelector:@selector(remoteTokenForLocalUIElement:)])
        token = [cls remoteTokenForLocalUIElement:window];
    fprintf(stderr, "peer %d class=%s token bytes=%lu\n", getpid(),
        cls ? "present" : "absent", (unsigned long)[token length]);
    // The pipe carries only the original bytes. EOF marks the end.
    const unsigned char *p = [token bytes];
    NSUInteger left = [token length];
    while (left) {
        ssize_t n = write(fd, p, left);
        if (n < 0 && errno == EINTR)
            continue;
        if (n <= 0)
            return 2;
        p += n;
        left -= n;
    }
    close(fd);
    // finishLaunching started the AppKit AX server on this run loop.
    CFRunLoopRun();
    return 3;
}

static AXUIElementRef findWindow(pid_t pid)
{
    AXUIElementRef app = AXUIElementCreateApplication(pid);
    if (!app)
        return NULL;
    CFTypeRef windows = NULL;
    AXError error = AXUIElementCopyAttributeValue(app, CFSTR("AXWindows"), &windows);
    CFRelease(app);
    fprintf(stderr, "AXWindows status=%d\n", (int)error);
    AXUIElementRef found = NULL;
    if (!error && windows && CFGetTypeID(windows) == CFArrayGetTypeID()) {
        for (CFIndex i = 0; i < CFArrayGetCount(windows); ++i) {
            AXUIElementRef candidate = CFArrayGetValueAtIndex(windows, i);
            CFTypeRef value = NULL;
            pid_t owner = 0;
            if (CFGetTypeID(candidate) != AXUIElementGetTypeID() ||
                AXUIElementGetPid(candidate, &owner) != kAXErrorSuccess || owner != pid)
                continue;
            if (!AXUIElementCopyAttributeValue(candidate, CFSTR("AXTitle"), &value) && value) {
                if (CFEqual(value, (CFStringRef)title(pid)))
                    found = (AXUIElementRef)CFRetain(candidate);
                CFRelease(value);
            }
            if (found)
                break;
        }
    }
    if (windows)
        CFRelease(windows);
    return found;
}

static BOOL checkRole(AXUIElementRef window, BOOL live)
{
    CFTypeRef role = NULL;
    AXError error = AXUIElementCopyAttributeValue(window, CFSTR("AXRole"), &role);
    fprintf(stderr, "AXRole %s status=%d\n", live ? "live" : "after exit", (int)error);
    BOOL ok = live ? (!error && role && CFEqual(role, CFSTR("AXWindow"))) :
        (!role && (error == kAXErrorInvalidUIElement || error == kAXErrorCannotComplete));
    if (role)
        CFRelease(role);
    return ok;
}

static int runClient(pid_t pid, NSData *token)
{
    AXUIElementRef window = findWindow(pid);
    BOOL live = window && checkRole(window, YES);
    Class cls = remoteClass();
    id proxy = nil;
    BOOL registered = NO, remoteLive = NO, rejectsInvalid = NO;
    if ([token length] && [cls instancesRespondToSelector:@selector(initWithRemoteToken:)] &&
        [cls respondsToSelector:@selector(registerRemoteUIProcessIdentifier:)] &&
        [cls respondsToSelector:@selector(unregisterRemoteUIProcessIdentifier:)]) {
        proxy = [[cls alloc] initWithRemoteToken:token];
        if ([proxy respondsToSelector:@selector(processIdentifier)] &&
            (pid_t)[(id<RemoteAX>)proxy processIdentifier] == pid) {
            [cls registerRemoteUIProcessIdentifier:pid];
            registered = YES;
            remoteLive = [[proxy accessibilityAttributeValue:@"AXRole"] isEqual:@"AXWindow"] &&
                [[proxy accessibilityAttributeValue:@"AXTitle"] isEqual:title(pid)];
            id invalid = [[cls alloc] initWithRemoteToken:[NSData data]];
            rejectsInvalid = invalid == nil;
            [invalid release];
        }
    }
    int status = 0;
    int sent = kill(pid, SIGTERM);
    pid_t reaped;
    do {
        reaped = waitpid(pid, &status, 0);
    } while (reaped < 0 && errno == EINTR);
    BOOL exited = !sent && reaped == pid && WIFSIGNALED(status) && WTERMSIG(status) == SIGTERM;
    BOOL stale = live && exited && checkRole(window, NO);
    BOOL remoteGone = remoteLive && exited && ![proxy accessibilityAttributeValue:@"AXRole"];
    if (registered)
        [cls unregisterRemoteUIProcessIdentifier:pid];
    [proxy release];
    if (window)
        CFRelease(window);
    fprintf(stderr, "control live=%d unavailableAfterExit=%d peerExited=%d "
        "proxy live=%d unavailableAfterExit=%d rejectedEmpty=%d\n",
        live, stale, exited, remoteLive, remoteGone, rejectsInvalid);
    return live && stale && remoteLive && remoteGone && rejectsInvalid ? 0 : 1;
}

int main(int argc, char **argv)
{
    @autoreleasepool {
        if (argc == 3 && !strcmp(argv[1], "--serve"))
            return serve(atoi(argv[2]));
        if (argc != 1)
            return 2;
        alarm(25);
        int fds[2];
        if (pipe(fds))
            return 2;
        char fd[24];
        snprintf(fd, sizeof(fd), "%d", fds[1]);
        char *args[] = { argv[0], "--serve", fd, NULL };
        pid_t pid;
        if (posix_spawn(&pid, argv[0], NULL, NULL, args, environ) || pid <= 0)
            return 2;
        close(fds[1]);
        NSMutableData *token = [NSMutableData data];
        unsigned char bytes[4096];
        ssize_t n;
        while ((n = read(fds[0], bytes, sizeof(bytes))) != 0) {
            if (n < 0 && errno == EINTR)
                continue;
            if (n < 0 || [token length] + n > 1024 * 1024) {
                kill(pid, SIGTERM);
                waitpid(pid, NULL, 0);
                return 2;
            }
            [token appendBytes:bytes length:n];
        }
        close(fds[0]);
        [NSApplication sharedApplication];
        return runClient(pid, token);
    }
}
