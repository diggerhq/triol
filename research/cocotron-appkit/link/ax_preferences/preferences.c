// SPDX-License-Identifier: Apache-2.0
#include "preferences.h"

CFStringRef kAXSEnhanceTextLegibilityChangedNotification =
    CFSTR("com.apple.accessibility.text.legibility.status");

static Boolean legible;
static double magnification;
static ZoomRenderer renderer;
enum { invalidArgument = -50, unavailable = -4 };

Boolean _AXSEnhanceTextLegibilityEnabled(void)
{
    return __atomic_load_n(&legible, __ATOMIC_ACQUIRE);
}

void tirolSetTextLegibility(Boolean enabled)
{
    Boolean next = !!enabled;
    if (__atomic_exchange_n(&legible, next, __ATOMIC_ACQ_REL) == next)
        return;
    CFNotificationCenterPostNotification(CFNotificationCenterGetLocalCenter(),
        kAXSEnhanceTextLegibilityChangedNotification, NULL, NULL, 1);
}

OSStatus tirolConfigureZoom(double scale, ZoomRenderer render)
{
    if (render && (!__builtin_isfinite(scale) || scale <= 1))
        return invalidArgument;
    magnification = scale;
    renderer = render;
    return 0;
}

Boolean UAZoomEnabled(void)
{
    return renderer != NULL;
}

static int validAxis(double origin, double length)
{
    return __builtin_isfinite(origin) && length >= 0 && __builtin_isfinite(origin + length);
}

static int validRect(const CGRect *r)
{
    return validAxis(r->origin.x, r->size.width) && validAxis(r->origin.y, r->size.height);
}

static double anchored(double start, double span, double extent, double center)
{
    double end = start + span - extent;
    double proposed = center - extent / 2;
    return proposed < start ? start : proposed > end ? end : proposed;
}

OSStatus UAZoomChangeFocus(const CGRect *view, const CGRect *highlight, UAZoomChangeFocusType type)
{
    if (!view || !validRect(view) || !view->size.width || !view->size.height ||
        (highlight && !validRect(highlight)) ||
        (type != kUAZoomFocusTypeOther && type != kUAZoomFocusTypeInsertionPoint))
        return invalidArgument;
    if (!renderer)
        return unavailable;

    // A caret can have zero width. Keep the sampled region inside the view.
    const CGRect *focus = highlight ? highlight : view;
    CGRect source = *view;
    source.size.width /= magnification;
    source.size.height /= magnification;
    if (!source.size.width || !source.size.height)
        return invalidArgument;
    source.origin.x = anchored(view->origin.x, view->size.width, source.size.width,
        focus->origin.x + focus->size.width / 2);
    source.origin.y = anchored(view->origin.y, view->size.height, source.size.height,
        focus->origin.y + focus->size.height / 2);
    return renderer(source, type);
}
