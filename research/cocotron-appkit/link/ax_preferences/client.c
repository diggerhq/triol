// SPDX-License-Identifier: Apache-2.0
#include "preferences.h"

int main(void)
{
    CGRect view = {{0, 0}, {400, 200}};
    CGRect caret = {{10, 15}, {1, 12}};
    if (!kAXSEnhanceTextLegibilityChangedNotification)
        return 1;
    if (_AXSEnhanceTextLegibilityEnabled())
        return 2;
    if (UAZoomEnabled())
        return 3;
    return UAZoomChangeFocus(&view, &caret, kUAZoomFocusTypeInsertionPoint) == -4 ? 0 : 4;
}
