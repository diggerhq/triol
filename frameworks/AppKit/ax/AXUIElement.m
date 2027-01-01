// Tirol AXUIElement client (U11). Original code, Apache-2.0. See AXUIElement.h.
//
// An element is (pid, object, generation). The object is not retained: an
// element whose object was forgotten (TirolAccessibilityForget) or whose
// address was reused reports kAXErrorInvalidUIElement, never a dangling send.
#import "AXUIElement.h"
#include <string.h>

@interface NSObject (TirolAXApp)
- (NSArray *)windows;
@end

@interface TirolAXElement : NSObject {
@public
    pid_t pid;
    id target;
    unsigned long long gen;
}
@end
@implementation TirolAXElement
@end

@interface TirolAXValue : NSObject {
@public
    AXValueType type;
    unsigned char bytes[32];
}
@end
@implementation TirolAXValue
@end

void CFRelease(CFTypeRef cf) { [(id)cf release]; }
CFTypeRef CFRetain(CFTypeRef cf) { return [(id)cf retain]; }

#define MAX_APPS 16
static struct { pid_t pid; id app; } apps[MAX_APPS];

void TirolAXRegisterApplication(pid_t pid, id app) {
    for (int i = 0; i < MAX_APPS; i++)
        if (!apps[i].app || apps[i].pid == pid) {
            apps[i].pid = pid;
            apps[i].app = app;
            TirolAccessibilitySetApplication(app);
            return;
        }
    TirolAXUnsupported("ax_app_table_full");
}

static id appFor(pid_t pid) {
    for (int i = 0; i < MAX_APPS; i++)
        if (apps[i].app && apps[i].pid == pid) return apps[i].app;
    return nil;
}

static TirolAXElement *wrap(pid_t pid, id obj) {
    TirolAXElement *e = [[TirolAXElement alloc] init];
    e->pid = pid;
    e->target = obj;
    e->gen = TirolAccessibilityTrack(obj);
    return e;
}

Boolean AXIsProcessTrusted(void) { return 1; } // one trust domain in the guest

AXUIElementRef AXUIElementCreateApplication(pid_t pid) {
    TirolAXElement *e = [[TirolAXElement alloc] init];
    e->pid = pid;
    return (AXUIElementRef)e; // target nil: resolved per call, so a late registration works
}

// Resolves an element to its live object. *isApp is set for application elements.
static AXError resolve(AXUIElementRef ref, id *obj, BOOL *isApp) {
    TirolAXElement *e = (TirolAXElement *)ref;
    if (!e) return kAXErrorIllegalArgument;
    if (!e->target) {
        *obj = appFor(e->pid);
        *isApp = YES;
        return *obj ? kAXErrorSuccess : kAXErrorCannotComplete;
    }
    if (TirolAccessibilityGeneration(e->target) != e->gen) return kAXErrorInvalidUIElement;
    *obj = e->target;
    *isApp = NO;
    return kAXErrorSuccess;
}

AXError AXUIElementGetPid(AXUIElementRef element, pid_t *pid) {
    if (!element || !pid) return kAXErrorIllegalArgument;
    *pid = ((TirolAXElement *)element)->pid;
    return kAXErrorSuccess;
}

AXError AXUIElementSetMessagingTimeout(AXUIElementRef element, float seconds) {
    // In-process calls never block; the timeout is accepted and has no effect.
    return element && seconds >= 0 ? kAXErrorSuccess : kAXErrorIllegalArgument;
}

// ------------------------------------------------------------------ attributes

static const char *const elementAttrs[] = {
    "AXRole", "AXSubrole", "AXTitle", "AXDescription", "AXIdentifier", "AXValue", "AXEnabled",
    "AXFocused", "AXParent", "AXChildren", "AXPosition", "AXSize",
};
static const char *const appAttrs[] = {"AXRole", "AXTitle", "AXChildren", "AXWindows"};
#define COUNT(a) (sizeof(a) / sizeof(a[0]))

static BOOL eq(NSString *a, const char *b) { return a && strcmp([a UTF8String], b) == 0; }

// AXEnabled is absent on windows and progress indicators (as the Mac reference shows).
static BOOL hasAttr(id obj, BOOL isApp, const char *name) {
    if (isApp) {
        for (unsigned i = 0; i < COUNT(appAttrs); i++)
            if (!strcmp(appAttrs[i], name)) return YES;
        return NO;
    }
    if (!strcmp(name, "AXEnabled")) {
        NSString *r = [obj accessibilityRole];
        return !eq(r, "AXWindow") && !eq(r, "AXProgressIndicator");
    }
    for (unsigned i = 0; i < COUNT(elementAttrs); i++)
        if (!strcmp(elementAttrs[i], name)) return YES;
    return NO;
}

AXError AXUIElementCopyAttributeNames(AXUIElementRef element, CFArrayRef *names) {
    id obj;
    BOOL isApp;
    if (!names) return kAXErrorIllegalArgument;
    AXError err = resolve(element, &obj, &isApp);
    if (err) return err;
    NSMutableArray *a = [[NSMutableArray alloc] init];
    const char *const *list = isApp ? appAttrs : elementAttrs;
    unsigned n = isApp ? COUNT(appAttrs) : COUNT(elementAttrs);
    for (unsigned i = 0; i < n; i++)
        if (hasAttr(obj, isApp, list[i])) [a addObject:TirolAXName(list[i])];
    *names = (CFArrayRef)a;
    return kAXErrorSuccess;
}

static NSArray *wrapAll(pid_t pid, NSArray *objs) {
    NSMutableArray *a = [[NSMutableArray alloc] init];
    for (NSUInteger i = 0; i < [objs count]; i++) {
        TirolAXElement *e = wrap(pid, [objs objectAtIndex:i]);
        [a addObject:e];
        [e release];
    }
    return a;
}

static NSArray *visibleWindows(id app) {
    NSArray *all = [app windows];
    NSMutableArray *a = [[[NSMutableArray alloc] init] autorelease];
    for (NSUInteger i = 0; i < [all count]; i++) {
        id w = [all objectAtIndex:i];
        if ([w isAccessibilityElement]) [a addObject:w];
    }
    return a;
}

// Top-left origin, as the AX API reports positions.
static NSRect axFrame(id obj) {
    NSRect r = [obj accessibilityFrame];
    r.origin.y = TirolAccessibilityScreenHeight() - r.origin.y - r.size.height;
    return r;
}

AXError AXUIElementCopyAttributeValue(AXUIElementRef element, CFStringRef attribute, CFTypeRef *value) {
    id obj;
    BOOL isApp;
    if (!attribute || !value) return kAXErrorIllegalArgument;
    AXError err = resolve(element, &obj, &isApp);
    if (err) return err;
    const char *name = [(NSString *)attribute UTF8String];
    if (!hasAttr(obj, isApp, name)) return kAXErrorAttributeUnsupported;
    pid_t pid = ((TirolAXElement *)element)->pid;
    id v = nil;
    if (isApp) {
        if (!strcmp(name, "AXRole")) v = [NSAccessibilityApplicationRole retain];
        else if (!strcmp(name, "AXTitle")) v = [obj respondsToSelector:@selector(accessibilityTitle)] ? [[obj accessibilityTitle] retain] : nil;
        else v = wrapAll(pid, visibleWindows(obj)); // AXChildren, AXWindows
    } else if (!strcmp(name, "AXRole")) v = [[obj accessibilityRole] retain];
    else if (!strcmp(name, "AXSubrole")) v = [[obj accessibilitySubrole] retain];
    else if (!strcmp(name, "AXTitle")) v = [[obj accessibilityTitle] retain];
    else if (!strcmp(name, "AXDescription")) v = [[obj accessibilityLabel] retain];
    else if (!strcmp(name, "AXIdentifier")) v = [[obj accessibilityIdentifier] retain];
    else if (!strcmp(name, "AXValue")) v = [[obj accessibilityValue] retain];
    else if (!strcmp(name, "AXEnabled")) v = [[NSNumber numberWithBool:[obj isAccessibilityEnabled]] retain];
    else if (!strcmp(name, "AXFocused")) v = [[NSNumber numberWithBool:[obj isAccessibilityFocused]] retain];
    else if (!strcmp(name, "AXChildren")) v = wrapAll(pid, [obj accessibilityChildren]);
    else if (!strcmp(name, "AXParent")) {
        id p = [obj accessibilityParent];
        if (p && p == TirolAccessibilityApplication()) v = (id)AXUIElementCreateApplication(pid);
        else if (p) v = wrap(pid, p);
    } else if (!strcmp(name, "AXPosition")) {
        NSRect r = axFrame(obj);
        CGPoint pt = {r.origin.x, r.origin.y};
        v = (id)AXValueCreate(kAXValueTypeCGPoint, &pt);
    } else if (!strcmp(name, "AXSize")) {
        NSRect r = axFrame(obj);
        CGSize sz = {r.size.width, r.size.height};
        v = (id)AXValueCreate(kAXValueTypeCGSize, &sz);
    }
    if (!v) return kAXErrorNoValue;
    *value = v;
    return kAXErrorSuccess;
}

AXError AXUIElementGetAttributeValueCount(AXUIElementRef element, CFStringRef attribute, long *count) {
    CFTypeRef v = 0;
    if (!count) return kAXErrorIllegalArgument;
    AXError err = AXUIElementCopyAttributeValue(element, attribute, &v);
    if (err) return err;
    if (![(id)v isKindOfClass:[NSArray class]]) {
        CFRelease(v);
        return kAXErrorIllegalArgument;
    }
    *count = (long)[(NSArray *)v count];
    CFRelease(v);
    return kAXErrorSuccess;
}

// ------------------------------------------------------------------ actions

static BOOL pressable(id obj) {
    NSString *r = [obj accessibilityRole];
    return [obj accessibilitySubrole] == nil && (eq(r, "AXButton") || eq(r, "AXCheckBox"));
}

AXError AXUIElementCopyActionNames(AXUIElementRef element, CFArrayRef *names) {
    id obj;
    BOOL isApp;
    if (!names) return kAXErrorIllegalArgument;
    AXError err = resolve(element, &obj, &isApp);
    if (err) return err;
    NSMutableArray *a = [[NSMutableArray alloc] init];
    if (!isApp && pressable(obj)) [a addObject:(id)kAXPressAction];
    *names = (CFArrayRef)a;
    return kAXErrorSuccess;
}

AXError AXUIElementPerformAction(AXUIElementRef element, CFStringRef action) {
    id obj;
    BOOL isApp;
    if (!action) return kAXErrorIllegalArgument;
    AXError err = resolve(element, &obj, &isApp);
    if (err) return err;
    if (isApp || !eq((NSString *)action, "AXPress") || !pressable(obj)) return kAXErrorActionUnsupported;
    return [obj accessibilityPerformPress] ? kAXErrorSuccess : kAXErrorCannotComplete;
}

// ------------------------------------------------------------------ values

static size_t valueSize(AXValueType t) {
    switch (t) {
    case kAXValueTypeCGPoint: return sizeof(CGPoint);
    case kAXValueTypeCGSize: return sizeof(CGSize);
    case kAXValueTypeCGRect: return sizeof(CGRect);
    case kAXValueTypeCFRange: return sizeof(CFRange);
    case kAXValueTypeAXError: return sizeof(AXError);
    default: return 0;
    }
}

AXValueRef AXValueCreate(AXValueType type, const void *valuePtr) {
    size_t n = valueSize(type);
    if (!n || !valuePtr) return 0;
    TirolAXValue *v = [[TirolAXValue alloc] init];
    v->type = type;
    memcpy(v->bytes, valuePtr, n);
    return (AXValueRef)v;
}

AXValueType AXValueGetType(AXValueRef value) {
    return value ? ((TirolAXValue *)value)->type : kAXValueTypeIllegal;
}

Boolean AXValueGetValue(AXValueRef value, AXValueType type, void *valuePtr) {
    TirolAXValue *v = (TirolAXValue *)value;
    if (!v || !valuePtr || v->type != type) return 0;
    memcpy(valuePtr, v->bytes, valueSize(type));
    return 1;
}

// ------------------------------------------------------------------ not yet

AXUIElementRef AXUIElementCreateSystemWide(void) { TirolAXUnsupported("ax_create_system_wide"); }
AXError AXUIElementSetAttributeValue(AXUIElementRef e, CFStringRef a, CFTypeRef v) {
    (void)e; (void)a; (void)v;
    TirolAXUnsupported("ax_set_attribute_value");
}
AXError AXUIElementIsAttributeSettable(AXUIElementRef e, CFStringRef a, Boolean *s) {
    (void)e; (void)a; (void)s;
    TirolAXUnsupported("ax_is_attribute_settable");
}
AXError AXUIElementCopyElementAtPosition(AXUIElementRef app, float x, float y, AXUIElementRef *e) {
    (void)app; (void)x; (void)y; (void)e;
    TirolAXUnsupported("ax_copy_element_at_position");
}
AXError AXUIElementCopyParameterizedAttributeValue(AXUIElementRef e, CFStringRef a, CFTypeRef p, CFTypeRef *r) {
    (void)e; (void)a; (void)p; (void)r;
    TirolAXUnsupported("ax_copy_parameterized_attribute_value");
}
AXError AXObserverCreate(pid_t pid, AXObserverCallback cb, AXObserverRef *o) {
    (void)pid; (void)cb; (void)o;
    TirolAXUnsupported("ax_observer_create");
}
