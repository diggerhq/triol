// Tirol ApplicationServices accessibility client (U11): the AXUIElement C API
// subset an in-guest agent (E02 probe, AX server) needs. Original code,
// Apache-2.0. Names, error codes and value types follow the public macOS
// interface; CFStringRef/CFArrayRef are toll-free NSString/NSArray here.
#ifndef TIROL_AXUIELEMENT_H
#define TIROL_AXUIELEMENT_H
#import "NSAccessibility.h"
#include <sys/types.h>

typedef const void *CFTypeRef;
typedef const struct __CFString *CFStringRef;
typedef const struct __CFArray *CFArrayRef;
typedef const struct __AXUIElement *AXUIElementRef;
typedef const struct __AXValue *AXValueRef;
typedef int AXError;
typedef unsigned char Boolean;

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
    kAXErrorParameterizedAttributeUnsupported = -25213,
    kAXErrorNotEnoughPrecision = -25214,
};

typedef unsigned int AXValueType;
enum {
    kAXValueTypeIllegal = 0,
    kAXValueTypeCGPoint = 1,
    kAXValueTypeCGSize = 2,
    kAXValueTypeCGRect = 3,
    kAXValueTypeCFRange = 4,
    kAXValueTypeAXError = 5,
};
#define kAXValueIllegalType kAXValueTypeIllegal
#define kAXValueCGPointType kAXValueTypeCGPoint
#define kAXValueCGSizeType kAXValueTypeCGSize
#define kAXValueCGRectType kAXValueTypeCGRect
#define kAXValueCFRangeType kAXValueTypeCFRange
#define kAXValueAXErrorType kAXValueTypeAXError

typedef struct { double x, y; } CGPoint;
typedef struct { double width, height; } CGSize;
typedef struct { CGPoint origin; CGSize size; } CGRect;
typedef struct { long location, length; } CFRange;

// Like CFSTR(): interned, never released by the caller.
#define TIROL_AXSTR(s) ((CFStringRef)TirolAXName(s))
#define kAXRoleAttribute TIROL_AXSTR("AXRole")
#define kAXSubroleAttribute TIROL_AXSTR("AXSubrole")
#define kAXTitleAttribute TIROL_AXSTR("AXTitle")
#define kAXDescriptionAttribute TIROL_AXSTR("AXDescription")
#define kAXIdentifierAttribute TIROL_AXSTR("AXIdentifier")
#define kAXValueAttribute TIROL_AXSTR("AXValue")
#define kAXEnabledAttribute TIROL_AXSTR("AXEnabled")
#define kAXFocusedAttribute TIROL_AXSTR("AXFocused")
#define kAXParentAttribute TIROL_AXSTR("AXParent")
#define kAXChildrenAttribute TIROL_AXSTR("AXChildren")
#define kAXWindowsAttribute TIROL_AXSTR("AXWindows")
#define kAXPositionAttribute TIROL_AXSTR("AXPosition")
#define kAXSizeAttribute TIROL_AXSTR("AXSize")
#define kAXPressAction TIROL_AXSTR("AXPress")

// Lifetime: every AXUIElementRef and every Copy result is +1; release with CFRelease.
void CFRelease(CFTypeRef cf);
CFTypeRef CFRetain(CFTypeRef cf);

Boolean AXIsProcessTrusted(void);
AXUIElementRef AXUIElementCreateApplication(pid_t pid);
AXError AXUIElementGetPid(AXUIElementRef element, pid_t *pid);
AXError AXUIElementSetMessagingTimeout(AXUIElementRef element, float seconds);
AXError AXUIElementCopyAttributeNames(AXUIElementRef element, CFArrayRef *names);
AXError AXUIElementCopyAttributeValue(AXUIElementRef element, CFStringRef attribute, CFTypeRef *value);
AXError AXUIElementGetAttributeValueCount(AXUIElementRef element, CFStringRef attribute, long *count);
AXError AXUIElementCopyActionNames(AXUIElementRef element, CFArrayRef *names);
AXError AXUIElementPerformAction(AXUIElementRef element, CFStringRef action);

AXValueRef AXValueCreate(AXValueType type, const void *valuePtr);
AXValueType AXValueGetType(AXValueRef value);
Boolean AXValueGetValue(AXValueRef value, AXValueType type, void *valuePtr);

// Not implemented yet: each traps as `T0 UNSUPPORTED <launch> ax_<name>` (exit 77).
AXUIElementRef AXUIElementCreateSystemWide(void);
AXError AXUIElementSetAttributeValue(AXUIElementRef element, CFStringRef attribute, CFTypeRef value);
AXError AXUIElementIsAttributeSettable(AXUIElementRef element, CFStringRef attribute, Boolean *settable);
AXError AXUIElementCopyElementAtPosition(AXUIElementRef application, float x, float y, AXUIElementRef *element);
AXError AXUIElementCopyParameterizedAttributeValue(AXUIElementRef element, CFStringRef attribute,
                                                   CFTypeRef parameter, CFTypeRef *result);
typedef struct __AXObserver *AXObserverRef;
typedef void (*AXObserverCallback)(AXObserverRef, AXUIElementRef, CFStringRef, void *);
AXError AXObserverCreate(pid_t application, AXObserverCallback callback, AXObserverRef *outObserver);

// Tirol: the application object (answers -windows) behind a pid. Not retained.
void TirolAXRegisterApplication(pid_t pid, id app);
#endif
