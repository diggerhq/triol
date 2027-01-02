// SPDX-License-Identifier: Apache-2.0
#include <CarbonCore/TextEncodingConverter.h>
#include <CarbonCore/MacErrors.h>

// Legacy web fallback policy for the supported classic Mac regions.
// Unlisted regions defer to PAL's own fallback.
OSStatus TECGetWebTextEncodings(RegionCode region, TextEncoding *out,
                                ItemCount capacity, ItemCount *actual) {
    if (!actual) return paramErr;
    *actual = 0;
    if (capacity && !out) return paramErr;
    TextEncoding preferred;
    switch (region) {
        case 0: // United States
        case 2: // Britain
            preferred = kTextEncodingWindowsLatin1;
            break;
        case 14: // Japan
            preferred = kTextEncodingShiftJIS;
            break;
        default:
            return kTECMissingTableErr;
    }
    if (capacity) out[0] = preferred;
    *actual = 1;
    return noErr;
}
