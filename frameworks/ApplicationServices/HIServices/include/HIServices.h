/* U21 HIServices subset: Accessibility client (AXUIElement, AXObserver) and
 * Quartz event taps. Original declarations written from public interface
 * facts (names, constant strings, error and event numbers). No Apple header
 * text. Anything not declared here is outside the implemented set. */
#ifndef TIROL_HISERVICES_H
#define TIROL_HISERVICES_H

#include <CoreFoundation/CoreFoundation.h>
#include <stdint.h>

typedef int pid_t; /* same as the BSD type; C11 allows the repeat */
typedef int32_t AXError;
enum {
    kAXErrorSuccess = 0,
    kAXErrorFailure = -25200,
    kAXErrorIllegalArgument = -25201,
    kAXErrorInvalidUIElement = -25202,
    kAXErrorInvalidUIElementObserver = -25203,
    kAXErrorCannotComplete = -25204,
    kAXErrorAttributeUnsupported = -25205,
    kAXErrorActionUnsupported = -25206,
    kAXErrorNotificationUnsupported = -25207,
    kAXErrorNotImplemented = -25208,
    kAXErrorNotificationAlreadyRegistered = -25209,
    kAXErrorNotificationNotRegistered = -25210,
    kAXErrorAPIDisabled = -25211,
    kAXErrorNoValue = -25212,
};

typedef const struct __AXUIElement *AXUIElementRef;
typedef struct __AXObserver *AXObserverRef;
typedef void (*AXObserverCallback)(AXObserverRef observer,
                                   AXUIElementRef element,
                                   CFStringRef notification, void *refcon);

#define kAXTrustedCheckOptionPrompt CFSTR("AXTrustedCheckOptionPrompt")
#define kAXRoleAttribute CFSTR("AXRole")
#define kAXTitleAttribute CFSTR("AXTitle")
#define kAXWindowsAttribute CFSTR("AXWindows")
#define kAXChildrenAttribute CFSTR("AXChildren")
#define kAXParentAttribute CFSTR("AXParent")
#define kAXFocusedWindowAttribute CFSTR("AXFocusedWindow")
#define kAXEnabledAttribute CFSTR("AXEnabled")
#define kAXPressAction CFSTR("AXPress")
#define kAXTitleChangedNotification CFSTR("AXTitleChanged")
#define kAXWindowCreatedNotification CFSTR("AXWindowCreated")
#define kAXApplicationRole CFSTR("AXApplication")
#define kAXWindowRole CFSTR("AXWindow")
#define kAXButtonRole CFSTR("AXButton")

Boolean AXIsProcessTrusted(void);
Boolean AXIsProcessTrustedWithOptions(CFDictionaryRef options);
CFTypeID AXUIElementGetTypeID(void);
AXUIElementRef AXUIElementCreateApplication(pid_t pid);
AXUIElementRef AXUIElementCreateSystemWide(void);
AXError AXUIElementGetPid(AXUIElementRef element, pid_t *pid);
AXError AXUIElementCopyAttributeNames(AXUIElementRef element,
                                      CFArrayRef *names);
AXError AXUIElementCopyAttributeValue(AXUIElementRef element,
                                      CFStringRef attribute, CFTypeRef *value);
AXError AXUIElementCopyActionNames(AXUIElementRef element, CFArrayRef *names);
AXError AXUIElementPerformAction(AXUIElementRef element, CFStringRef action);

CFTypeID AXObserverGetTypeID(void);
AXError AXObserverCreate(pid_t application, AXObserverCallback callback,
                         AXObserverRef *observer);
AXError AXObserverAddNotification(AXObserverRef observer,
                                  AXUIElementRef element,
                                  CFStringRef notification, void *refcon);
AXError AXObserverRemoveNotification(AXObserverRef observer,
                                     AXUIElementRef element,
                                     CFStringRef notification);

/* Known but not implemented: each traps as T0 UNSUPPORTED (see README). */
AXError AXUIElementSetAttributeValue(AXUIElementRef e, CFStringRef a,
                                     CFTypeRef v);
AXError AXUIElementCopyElementAtPosition(AXUIElementRef app, float x,
                                         float y, AXUIElementRef *out);
AXError AXUIElementCopyParameterizedAttributeValue(AXUIElementRef e,
                                                   CFStringRef a,
                                                   CFTypeRef p, CFTypeRef *v);
AXError AXUIElementSetMessagingTimeout(AXUIElementRef e, float seconds);
AXError AXObserverAddNotificationAndCheckRemote(AXObserverRef o,
                                                AXUIElementRef e,
                                                CFStringRef n, void *r);

/* Quartz events */
typedef struct __CGEvent *CGEventRef;
typedef struct __CGEventTapProxy *CGEventTapProxy;
typedef uint32_t CGEventType;
typedef uint64_t CGEventMask;
typedef uint64_t CGEventFlags;
typedef uint32_t CGEventTapLocation;
typedef uint32_t CGEventTapPlacement;
typedef uint32_t CGEventTapOptions;
typedef uint32_t CGEventField;
typedef uint16_t CGKeyCode;
typedef const struct __CGEventSource *CGEventSourceRef;
typedef CGEventRef (*CGEventTapCallBack)(CGEventTapProxy proxy,
                                         CGEventType type, CGEventRef event,
                                         void *refcon);

enum {
    kCGEventNull = 0,
    kCGEventKeyDown = 10,
    kCGEventKeyUp = 11,
    kCGEventFlagsChanged = 12,
    kCGEventTapDisabledByTimeout = 0xFFFFFFFE,
    kCGEventTapDisabledByUserInput = 0xFFFFFFFF,
};
enum { kCGHIDEventTap = 0, kCGSessionEventTap = 1,
       kCGAnnotatedSessionEventTap = 2 };
enum { kCGHeadInsertEventTap = 0, kCGTailAppendEventTap = 1 };
enum { kCGEventTapOptionDefault = 0, kCGEventTapOptionListenOnly = 1 };
enum { kCGKeyboardEventKeycode = 9 };
#define kCGEventMaskForAllEvents (~(CGEventMask)0)
#define CGEventMaskBit(t) ((CGEventMask)1 << (t))

CFTypeID CGEventGetTypeID(void);
CGEventRef CGEventCreateKeyboardEvent(CGEventSourceRef source,
                                      CGKeyCode key, bool keyDown);
CGEventType CGEventGetType(CGEventRef event);
void CGEventSetType(CGEventRef event, CGEventType type);
int64_t CGEventGetIntegerValueField(CGEventRef event, CGEventField field);
void CGEventSetIntegerValueField(CGEventRef event, CGEventField field,
                                 int64_t value);
CGEventFlags CGEventGetFlags(CGEventRef event);
void CGEventSetFlags(CGEventRef event, CGEventFlags flags);
void CGEventPost(CGEventTapLocation tap, CGEventRef event);
CFMachPortRef CGEventTapCreate(CGEventTapLocation tap,
                               CGEventTapPlacement place,
                               CGEventTapOptions options,
                               CGEventMask eventsOfInterest,
                               CGEventTapCallBack callback, void *refcon);
void CGEventTapEnable(CFMachPortRef tap, bool enable);
bool CGEventTapIsEnabled(CFMachPortRef tap);

/* Known but not implemented: each traps as T0 UNSUPPORTED. */
CFMachPortRef CGEventTapCreateForPid(pid_t pid, CGEventTapPlacement p,
                                     CGEventTapOptions o, CGEventMask m,
                                     CGEventTapCallBack cb, void *r);
void CGEventTapPostEvent(CGEventTapProxy proxy, CGEventRef event);
void CGEventPostToPid(pid_t pid, CGEventRef event);

/* Tirol private: drain this process's accessibility and event-tap traffic
 * for up to timeout_ms. Stands in for CFRunLoop sources until CF lands.
 * Returns the number of callbacks run. */
int HIServicesPump(int timeout_ms);

/* Tirol private, app side: what AppKit (U01) publishes about its own
 * windows. Element 0 is the application. Values are copied out. */
enum { HIAXMaxString = 200, HIAXMaxElements = 32, HIAXMaxNames = 8 };
typedef struct {
    enum { HIAXNone, HIAXString, HIAXElements, HIAXElement, HIAXBool } kind;
    char string[HIAXMaxString + 1];
    uint32_t elements[HIAXMaxElements];
    int count;
    int flag;
} HIAXValue;
typedef struct {
    void *ctx;
    /* attribute names, each at most 31 bytes; returns count or -1 */
    int (*names)(void *ctx, uint32_t element, char names[][32], int max);
    /* kAXErrorSuccess, AttributeUnsupported, NoValue or InvalidUIElement */
    AXError (*copy)(void *ctx, uint32_t element, const char *attribute,
                    HIAXValue *out);
    int (*actions)(void *ctx, uint32_t element, char names[][32], int max);
    AXError (*perform)(void *ctx, uint32_t element, const char *action);
} HIAXProvider;

/* Start answering accessibility clients; at most one provider. */
int HIAXPublish(const HIAXProvider *provider);
/* Tell subscribed observers about a change of element. */
void HIAXPostNotification(uint32_t element, const char *notification);

#endif
