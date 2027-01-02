// Foundation and U01 AppKit stand-ins for the U06 host test. Test-only.
#import "../Menus.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef id (*IMP)(id, SEL, ...);
extern id class_createInstance(Class, unsigned long);
extern id object_dispose(id);
extern BOOL class_respondsToSelector(Class, SEL);
extern IMP class_getMethodImplementation(Class, SEL);
extern Class class_getSuperclass(Class);
extern void *object_getIndexedIvars(id);
#define REFS(o) (*(unsigned long *)object_getIndexedIvars(o))

int live;
void Trace(const char *fmt, ...);

@implementation NSObject
+ (Class)class { return self; }
+ (id)alloc {
    NSObject *obj = class_createInstance(self, sizeof(unsigned long));
    REFS(obj) = 1;
    live++;
    return obj;
}
- (id)init { return self; }
- (id)retain { REFS(self)++; return self; }
- (void)release { if (!--REFS(self)) [self dealloc]; }
- (void)dealloc { live--; object_dispose(self); }
- (Class)class { return isa; }
- (BOOL)isKindOfClass:(Class)c {
    for (Class k = isa; k; k = class_getSuperclass(k)) if (k == c) return YES;
    return NO;
}
- (BOOL)respondsToSelector:(SEL)s { return class_respondsToSelector(isa, s); }
- (id)performSelector:(SEL)s withObject:(id)o {
    return class_getMethodImplementation(isa, s)(self, s, o);
}
@end

@interface U06String : NSString { @public char *bytes; }
@end
@implementation NSString
+ (id)stringWithUTF8String:(const char *)s {
    U06String *r = [U06String alloc];
    r->bytes = strdup(s);
    return r;  // caller owns (test-only simplification)
}
- (const char *)UTF8String { return ""; }
- (NSUInteger)length { return strlen([self UTF8String]); }
- (BOOL)isEqualToString:(NSString *)o { return !strcmp([self UTF8String], [o UTF8String]); }
@end
@implementation U06String
- (const char *)UTF8String { return bytes; }
- (void)dealloc { free(bytes); [super dealloc]; }
@end
@implementation NSConstantString
- (const char *)UTF8String { return bytes; }
- (id)retain { return self; }
- (void)release {}
@end

@implementation NSEvent
+ (NSEvent *)keyWithFlags:(NSUInteger)f characters:(NSString *)c {
    NSEvent *e = [self alloc];
    e->kind = NSEventTypeKeyDown; e->flags = f; e->chars = c;
    return e;
}
+ (NSEvent *)rightMouseAt:(NSPoint)p window:(NSWindow *)w {
    NSEvent *e = [self alloc];
    e->kind = NSEventTypeRightMouseDown; e->location = p; e->target = w;
    return e;
}
- (NSUInteger)type { return kind; }
- (NSUInteger)modifierFlags { return flags; }
- (NSString *)charactersIgnoringModifiers { return chars; }
- (NSPoint)locationInWindow { return location; }
- (NSWindow *)window { return target; }
@end

@implementation NSResponder
- (NSResponder *)nextResponder { return next; }
- (void)setNextResponder:(NSResponder *)r { next = r; }
- (NSMenu *)menu { return menu; }
- (void)setMenu:(NSMenu *)m { menu = m; }
@end

@implementation NSView
- (NSMenu *)menuForEvent:(NSEvent *)e { (void)e; return [self menu]; }
- (void)rightMouseDown:(NSEvent *)e {
    NSMenu *m = [self menuForEvent:e];
    if (m) [NSMenu popUpContextMenu:m withEvent:e forView:self];
}
@end

@implementation NSWindow
- (id)initWithContentView:(NSView *)v {
    content = v; first = v;
    [v setNextResponder:self];
    return self;
}
- (NSView *)contentView { return content; }
- (NSResponder *)firstResponder { return first; }
- (id)delegate { return delegate; }
- (void)setDelegate:(id)d { delegate = d; }
- (void)performClose:(id)sender {
    (void)sender;
    Trace("A performClose: window");
    [NSApp removeWindow:self];
}
@end

NSApplication *NSApp;

@implementation NSApplication
+ (NSApplication *)sharedApplication {
    if (!NSApp) { NSApp = [self alloc]; NSApp->running = YES; }
    return NSApp;
}
- (id)delegate { return delegate; }
- (void)setDelegate:(id)d { delegate = d; }
- (NSMenu *)mainMenu { return mainMenu; }
- (void)setMainMenu:(NSMenu *)m { mainMenu = m; U06MainMenuChanged(m); }
- (NSMenu *)servicesMenu { return servicesMenu; }
- (void)setServicesMenu:(NSMenu *)m { servicesMenu = m; U06ServicesMenuChanged(m); }
- (NSWindow *)keyWindow { return count ? windows[count - 1] : nil; }
- (void)addWindow:(NSWindow *)w { if (count < 8) windows[count++] = w; }
- (void)removeWindow:(NSWindow *)w {
    for (unsigned j = 0; j < count; j++)
        if (windows[j] == w) { windows[j] = windows[--count]; [w release]; return; }
}
// Documented nil-target search order, reduced to one key window: its
// responder chain, the window, its delegate, NSApp, the app delegate.
- (id)targetForAction:(SEL)a to:(id)t from:(id)s {
    (void)s;
    if (t) return [t respondsToSelector:a] ? t : nil;
    NSWindow *w = [self keyWindow];
    for (NSResponder *r = [w firstResponder]; r; r = [r nextResponder])
        if ([r respondsToSelector:a]) return r;
    if (w && [w delegate] && [[w delegate] respondsToSelector:a]) return [w delegate];
    if ([self respondsToSelector:a]) return self;
    if (delegate && [delegate respondsToSelector:a]) return delegate;
    return nil;
}
- (BOOL)sendAction:(SEL)a to:(id)t from:(id)s {
    id r = [self targetForAction:a to:t from:s];
    if (!r) return NO;
    [r performSelector:a withObject:s];
    return YES;
}
- (void)sendEvent:(NSEvent *)e {
    if ([e type] == NSEventTypeKeyDown) {
        if (!(([e modifierFlags] & NSEventModifierFlagCommand) && [mainMenu performKeyEquivalent:e]))
            Trace("K unhandled");
    } else if ([e type] == NSEventTypeRightMouseDown) {
        NSWindow *w = [e window];
        if (w) [[w contentView] rightMouseDown:e];
    }
    U06MenusNeedUpdate();
}
- (BOOL)isRunning { return running; }
- (void)terminate:(id)sender { (void)sender; Trace("A terminate: app"); running = NO; }
- (void)hide:(id)sender { (void)sender; Trace("A hide: app"); }
- (void)orderFrontStandardAboutPanel:(id)sender { (void)sender; U06Unsupported("about_panel"); }
@end
