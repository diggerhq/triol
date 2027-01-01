/* Tirol AX attribute setting and observer notifications (U11-2).
 * Original code, Apache-2.0. Names, error codes and notification strings
 * follow the public macOS ApplicationServices interface.
 *
 * Standalone C99: it does not include U11's AXUIElement.h (worker/U11, not on
 * main). The error values are the same public kAXError* codes U11 uses. U11
 * binds its cells by implementing TirolAXTreeOps (below) for each pid.
 *
 * Threading: single-threaded, like the host tests and U11's server loop. No
 * call here may be made concurrently; callbacks run on the draining thread.
 */
#ifndef TIROL_AXOBSERVER_H
#define TIROL_AXOBSERVER_H
#include <stddef.h>
#include <stdint.h>
#include <sys/types.h>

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
};

/* Strings are interned: equal text gives the same pointer, never freed. */
typedef const struct __CFString *CFStringRef;
CFStringRef TirolAXString(const char *utf8);
const char *TirolAXStringUTF8(CFStringRef s);

#define kAXValueAttribute TirolAXString("AXValue")
#define kAXTitleAttribute TirolAXString("AXTitle")
#define kAXRoleAttribute TirolAXString("AXRole")
#define kAXFocusedAttribute TirolAXString("AXFocused")
#define kAXPositionAttribute TirolAXString("AXPosition")
#define kAXSizeAttribute TirolAXString("AXSize")

#define kAXValueChangedNotification TirolAXString("AXValueChanged")
#define kAXFocusedUIElementChangedNotification TirolAXString("AXFocusedUIElementChanged")
#define kAXWindowCreatedNotification TirolAXString("AXWindowCreated")
#define kAXWindowMovedNotification TirolAXString("AXWindowMoved")

/* Attribute values. CFTypeRef here is a TirolAXValue box (a stand-in for the
 * CFString/CFNumber/CFBoolean/AXValue objects; U11 maps them at its binding).
 * Boxes are reference counted with CFRetain/CFRelease. */
typedef const void *CFTypeRef;
typedef enum {
    TirolAXKindString = 1,
    TirolAXKindNumber = 2,
    TirolAXKindBoolean = 3,
    TirolAXKindPoint = 4,
} TirolAXKind;
#define TIROL_AX_STRING_MAX 255
typedef struct {
    TirolAXKind kind;
    union {
        char string[TIROL_AX_STRING_MAX + 1]; /* NUL-terminated UTF-8 */
        double number;
        Boolean boolean;
        struct { double x, y; } point;
    } u;
} TirolAXValue;

CFTypeRef TirolAXBoxCreate(const TirolAXValue *v);   /* +1, NULL if v is malformed */
const TirolAXValue *TirolAXBoxGet(CFTypeRef box);    /* NULL if not a value box */
CFTypeRef CFRetain(CFTypeRef cf);
void CFRelease(CFTypeRef cf);

/* The in-process element tree interface (stub for U11's real cells).
 * Node 0 is the application. Each op returns a public AXError:
 *  copy_value   kAXErrorAttributeUnsupported for an attribute the node lacks,
 *               kAXErrorInvalidUIElement for a node that no longer exists.
 *  is_settable  same errors; *settable = 0 for a read-only attribute.
 *  set_value    only called after is_settable said yes and the kind matched
 *               copy_value's; apply it, do not post notifications for it
 *               (the AX layer posts for AX-initiated sets).
 *  node_role    "AXApplication", "AXWindow", ... for notification routing. */
typedef struct {
    AXError (*copy_value)(void *ctx, uint64_t node, CFStringRef attr, TirolAXValue *out);
    AXError (*is_settable)(void *ctx, uint64_t node, CFStringRef attr, Boolean *settable);
    AXError (*set_value)(void *ctx, uint64_t node, CFStringRef attr, const TirolAXValue *v);
    const char *(*node_role)(void *ctx, uint64_t node);
} TirolAXTreeOps;

AXError TirolAXRegisterTree(pid_t pid, const TirolAXTreeOps *ops, void *ctx);
AXError TirolAXUnregisterTree(pid_t pid); /* drops its pending notifications */

/* Elements: (pid, node). +1; CFRelease. Equal pid and node = same element. */
typedef const struct __AXUIElement *AXUIElementRef;
AXUIElementRef AXUIElementCreateApplication(pid_t pid);
AXUIElementRef TirolAXUIElementCreate(pid_t pid, uint64_t node);
AXError TirolAXUIElementGetNode(AXUIElementRef e, pid_t *pid, uint64_t *node);

AXError AXUIElementCopyAttributeValue(AXUIElementRef e, CFStringRef attr, CFTypeRef *value);
AXError AXUIElementIsAttributeSettable(AXUIElementRef e, CFStringRef attr, Boolean *settable);
AXError AXUIElementSetAttributeValue(AXUIElementRef e, CFStringRef attr, CFTypeRef value);

/* Observers. A registration on element E for notification N receives N posted
 * for E; a registration on the application element (node 0) also receives N
 * posted for any element of that pid. The element passed to the callback is
 * borrowed for the call. */
typedef struct __AXObserver *AXObserverRef;
typedef void (*AXObserverCallback)(AXObserverRef observer, AXUIElementRef element,
                                   CFStringRef notification, void *refcon);
AXError AXObserverCreate(pid_t application, AXObserverCallback callback, AXObserverRef *out);
AXError AXObserverAddNotification(AXObserverRef o, AXUIElementRef e, CFStringRef n, void *refcon);
AXError AXObserverRemoveNotification(AXObserverRef o, AXUIElementRef e, CFStringRef n);
/* CFRelease(observer) removes all its registrations and pending deliveries. */

/* App side: post a notification for an app-initiated change (focus by click,
 * window created or moved by the app). Queued per observer; nothing is
 * delivered until a drain. kAXErrorCannotComplete if a queue is full (the
 * notification is dropped for that observer and counted). */
AXError TirolAXPostNotification(pid_t pid, uint64_t node, CFStringRef notification);

/* Run-loop-free delivery: deliver everything pending for one observer (or for
 * all observers when o is NULL), including notifications posted by callbacks,
 * in post order. A registration removed before its turn is not delivered.
 * Returns the number of callbacks made. Re-entrant calls return 0. */
size_t TirolAXObserverDrain(AXObserverRef o);

/* Fixed limits. Exceeding one returns kAXErrorCannotComplete. */
#define TIROL_AX_MAX_TREES 16
#define TIROL_AX_MAX_OBSERVERS 64
#define TIROL_AX_MAX_REGISTRATIONS 64 /* per observer */
#define TIROL_AX_MAX_PENDING 256      /* per observer */
#define TIROL_AX_MAX_DRAIN 4096       /* callbacks per drain call */
typedef struct {
    size_t live_elements, live_observers, live_boxes;
    size_t posted, queued, delivered, dropped_full;
} TirolAXStats;
void TirolAXGetStats(TirolAXStats *out);

#endif
