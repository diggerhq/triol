// SPDX-License-Identifier: Apache-2.0
#include <CoreUI/CUIDrawOptions.h>
#include <unistd.h>
#define CHECK(expr) do { if (!(expr)) return 40 + __LINE__; } while (0)
#define STRING(name, text) CHECK(name && CFEqual(name, CFSTR(text)))
#define LITERAL(name) STRING(name, #name)

int main(void) {
    STRING(kCUIWidgetKey, "widget");
    STRING(kCUIStateKey, "state");
    STRING(kCUIValueKey, "value");
    STRING(kCUISizeKey, "size");
    STRING(kCUIIsFlippedKey, "is.flipped");
    STRING(kCUIAnimationStartTimeKey, "animstart");
    STRING(kCUIAnimationTimeKey, "animend");
    STRING(kCUIWidgetButtonComboBox, "combobox");
    STRING(kCUIWidgetButtonLittleArrows, "littlearrows");
    STRING(kCUIWidgetProgressIndeterminateBar, "kCUIWidgetIndeterminateBar");
    STRING(kCUIStateActive, "normal");
    STRING(kCUIStateDisabled, "disabled");
    STRING(kCUIStatePressed, "pressed");
    STRING(kCUISizeMini, "mini");
    STRING(kCUISizeRegular, "regular");
    STRING(kCUISizeSmall, "small");
    LITERAL(kCUIMaskOnlyKey);
    LITERAL(kCUIOrientHorizontal);
    LITERAL(kCUIOrientationKey);
    LITERAL(kCUIPresentationStateActiveKey);
    LITERAL(kCUIPresentationStateInactive);
    LITERAL(kCUIPresentationStateKey);
    LITERAL(kCUIScaleKey);
    LITERAL(kCUIUserInterfaceLayoutDirectionKey);
    LITERAL(kCUIUserInterfaceLayoutDirectionLeftToRight);
    LITERAL(kCUIUserInterfaceLayoutDirectionRightToLeft);
    LITERAL(kCUIWidgetProgressBar);
    LITERAL(kCUIWidgetScrollBarTrackCorner);
    LITERAL(kCUIWidgetSwitchBorder);
    LITERAL(kCUIWidgetSwitchFill);
    LITERAL(kCUIWidgetSwitchFillMask);
    LITERAL(kCUIWidgetSwitchKnob);
    LITERAL(kCUIWidgetSwitchOnOffLabel);

    CFMutableDictionaryRef options = CFDictionaryCreateMutable(NULL, 0,
        &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
    CHECK(options);
    CFDictionarySetValue(options, kCUIWidgetKey, kCUIWidgetSwitchKnob);
    CFDictionarySetValue(options, kCUIStateKey, kCUIStateActive);
    CFDictionarySetValue(options, kCUIUserInterfaceLayoutDirectionKey,
                         kCUIUserInterfaceLayoutDirectionLeftToRight);
    CFStringRef state = CFStringCreateWithCString(NULL, "state", kCFStringEncodingUTF8);
    CHECK(state && CFDictionaryGetValue(options, state) == kCUIStateActive);
    CFDictionarySetValue(options, state, kCUIStatePressed);
    CHECK(CFDictionaryGetCount(options) == 3);
    CHECK(CFDictionaryGetValue(options, kCUIStateKey) == kCUIStatePressed);
    CHECK(CFDictionaryGetValue(options, CFSTR("widget")) == kCUIWidgetSwitchKnob);
    CHECK(!CFDictionaryContainsKey(options, kCUISizeKey));
    CHECK(!CFEqual(kCUIWidgetSwitchFill, kCUIWidgetSwitchFillMask));
    CFRelease(state);
    CFRelease(options);
    write(2, "options passed\n", 15);
    return 37;
}
