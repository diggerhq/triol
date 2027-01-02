// SPDX-License-Identifier: Apache-2.0
// Compile in place of Cocotron's unimplemented class, under manual retain/release.
#import <AppKit/NSAccessibilityRemoteUIElement.h>
#import "NSAccessibilityServer.h"
#import "RemoteAX.h"
#import "Registration.h"

@interface NSAccessibilityRemoteUIElement () {
    AXUIElementRef _remote;
    pid_t _owner;
    id _registration;
}
@end

static BOOL remoteApp;

@implementation NSAccessibilityRemoteUIElement

+ (void)setRemoteUIApp:(BOOL)enabled {
    @synchronized ([NSAccessibilityRemoteUIElement class]) { remoteApp = enabled; }
}

+ (BOOL)isRemoteUIApp {
    @synchronized ([NSAccessibilityRemoteUIElement class]) { return remoteApp; }
}

+ (void)registerRemoteUIProcessIdentifier:(pid_t)pid {
    @synchronized ([NSAccessibilityRemoteUIElement class]) { registerProcess(pid); }
}

+ (void)unregisterRemoteUIProcessIdentifier:(pid_t)pid {
    @synchronized ([NSAccessibilityRemoteUIElement class]) { unregisterProcess(pid); }
}

+ (NSData *)remoteTokenForLocalUIElement:(id)element {
    if (!element || [element isKindOfClass:[NSAccessibilityRemoteUIElement class]]) return nil;
    AXUIElementRef local = (AXUIElementRef)NSAccessibilityCreateAXUIElementRef(element);
    if (!local) return nil;
    CFDataRef data = TirolAXCopyRemoteToken(local);
    CFRelease(local);
    return [(NSData *)data autorelease];
}

- (instancetype)initWithRemoteToken:(NSData *)token {
    if (!(self = [super init])) return nil;
    if ([token isKindOfClass:[NSData class]])
        _remote = TirolAXCreateRemoteElement((CFDataRef)token);
    if (!_remote || AXUIElementGetPid(_remote, &_owner) != kAXErrorSuccess) {
        [self release];
        return nil;
    }
    @synchronized ([NSAccessibilityRemoteUIElement class]) {
        _registration = importLifetime(_owner);
    }
    return self;
}

- (pid_t)processIdentifier { return _owner; }

// WebViewImpl imports before registration, and WebPageMac imports UI tokens
// without registration. Neither path may bypass the transport identity check.
- (BOOL)registrationValid {
    @synchronized ([NSAccessibilityRemoteUIElement class]) {
        return lifetimeValid(_owner, _registration);
    }
}

- (id)accessibilityAttributeValue:(NSString *)name {
    if (!_remote || ![name isKindOfClass:[NSString class]] || ![self registrationValid])
        return nil;
    CFTypeRef value = NULL;
    AXError status = AXUIElementCopyAttributeValue(_remote, (CFStringRef)name, &value);
    // This subset exposes string attributes (role, role description, title).
    // Never hand a raw AXUIElementRef to a caller expecting an AppKit object.
    if (status == kAXErrorSuccess && value && CFGetTypeID(value) == CFStringGetTypeID() &&
        [self registrationValid])
        return [(NSString *)value autorelease];
    if (value) CFRelease(value);
    return nil;
}

- (void)dealloc {
    @synchronized ([NSAccessibilityRemoteUIElement class]) {
        releaseLifetime(_owner, _registration);
    }
    if (_remote) CFRelease(_remote);
    [super dealloc];
}
@end
