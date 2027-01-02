// SPDX-License-Identifier: Apache-2.0
#include "preferences.h"
#ifdef AX_HOST_TEST
#include <assert.h>
#define CHECK assert
#else
#define CHECK(condition) do { if (!(condition)) __builtin_trap(); } while (0)
#endif
#include <string.h>

static unsigned posts, renders;
static CGRect received;
static UAZoomChangeFocusType kind;
static OSStatus result;

static OSStatus render(CGRect viewport, UAZoomChangeFocusType type)
{
    received = viewport;
    kind = type;
    ++renders;
    return result;
}

#ifdef AX_HOST_TEST
void *CFNotificationCenterGetLocalCenter(void) { return &posts; }

void CFNotificationCenterPostNotification(void *center, CFStringRef name,
    const void *object, const void *info, Boolean immediate)
{
    CHECK(center == &posts && !object && !info && immediate);
    CHECK(name == kAXSEnhanceTextLegibilityChangedNotification);
    CHECK(!strcmp(name->text, "com.apple.accessibility.text.legibility.status"));
    CHECK(_AXSEnhanceTextLegibilityEnabled() == (posts == 0));
    ++posts;
}
#else
static void changed(CFNotificationCenterRef center, void *observer,
    CFStringRef name, const void *object, CFDictionaryRef info)
{
    CHECK(center == CFNotificationCenterGetLocalCenter() && observer == &posts);
    CHECK(!object && !info && CFEqual(name, kAXSEnhanceTextLegibilityChangedNotification));
    CHECK(_AXSEnhanceTextLegibilityEnabled() == (posts == 0));
    ++posts;
}
#endif

int main(void)
{
#ifndef AX_HOST_TEST
    CFNotificationCenterRef center = CFNotificationCenterGetLocalCenter();
    CFStringRef expected = CFSTR("com.apple.accessibility.text.legibility.status");
    CHECK(CFEqual(expected, kAXSEnhanceTextLegibilityChangedNotification));
    CFNotificationCenterAddObserver(center, &posts, changed, expected, NULL,
        CFNotificationSuspensionBehaviorDeliverImmediately);
#endif
    CHECK(!_AXSEnhanceTextLegibilityEnabled());
    tirolSetTextLegibility(0);
    CHECK(!posts);
    tirolSetTextLegibility(1);
    tirolSetTextLegibility(1);
    CHECK(posts == 1 && _AXSEnhanceTextLegibilityEnabled());
    tirolSetTextLegibility(0);
    CHECK(posts == 2 && !_AXSEnhanceTextLegibilityEnabled());
#ifndef AX_HOST_TEST
    CFNotificationCenterRemoveObserver(center, &posts, expected, NULL);
#endif

    CGRect view = {{-100, 20}, {400, 200}};
    CGRect caret = {{20, 80}, {0, 20}};
    CHECK(!UAZoomEnabled());
    CHECK(UAZoomChangeFocus(&view, &caret, 1) == -4);
    CHECK(tirolConfigureZoom(1, render) == -50 && !UAZoomEnabled());
    CHECK(tirolConfigureZoom(2, render) == 0 && UAZoomEnabled());
    CHECK(UAZoomChangeFocus(NULL, &caret, 1) == -50);
    CHECK(UAZoomChangeFocus(&view, &caret, 2) == -50);
    CGRect bad = {{__builtin_nan(""), 0}, {1, 1}};
    CHECK(UAZoomChangeFocus(&view, &bad, 1) == -50);
    CHECK(!renders);
    CHECK(!UAZoomChangeFocus(&view, &caret, kUAZoomFocusTypeInsertionPoint));
    CHECK(renders == 1 && kind == 1);
    CHECK(received.origin.x == -80 && received.origin.y == 40);
    CHECK(received.size.width == 200 && received.size.height == 100);
    caret.origin.x = 299;
    caret.origin.y = 21;
    CHECK(!UAZoomChangeFocus(&view, &caret, 1));
    CHECK(received.origin.x == 100 && received.origin.y == 20);
    result = -77;
    CHECK(UAZoomChangeFocus(&view, NULL, kUAZoomFocusTypeOther) == -77);
    CHECK(renders == 3 && !kind && received.origin.x == 0 && received.origin.y == 70);
    CHECK(!tirolConfigureZoom(0, NULL) && !UAZoomEnabled());
    CHECK(UAZoomChangeFocus(&view, &caret, 1) == -4 && renders == 3);
}
