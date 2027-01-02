// SPDX-License-Identifier: Apache-2.0
// Host-only ABI stand-ins. The cross build uses the pinned headers instead.
#include <stddef.h>
#include <stdint.h>
typedef uint8_t Boolean;
typedef int32_t OSStatus;
typedef uint32_t UAZoomChangeFocusType;
enum { kUAZoomFocusTypeOther = 0, kUAZoomFocusTypeInsertionPoint = 1 };
typedef struct {
    struct { double x, y; } origin;
    struct { double width, height; } size;
} CGRect;
Boolean UAZoomEnabled(void);
OSStatus UAZoomChangeFocus(const CGRect *, const CGRect *, UAZoomChangeFocusType);
typedef const struct test_string *CFStringRef;
#define CFSTR(s) ((CFStringRef)&(const struct test_string){s})
struct test_string { const char *text; };
void *CFNotificationCenterGetLocalCenter(void);
void CFNotificationCenterPostNotification(void *, CFStringRef, const void *, const void *, Boolean);
