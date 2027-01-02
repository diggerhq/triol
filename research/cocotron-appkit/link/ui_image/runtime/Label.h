// SPDX-License-Identifier: Apache-2.0
#import "../Bridge.h"
static inline const char *LabelTranslation(const char *key) {
    NSString *s = [NSString stringWithUTF8String:key];
    return [[[NSBundle mainBundle] localizedStringForKey:s value:nil table:nil] UTF8String];
}
