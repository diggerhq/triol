// SPDX-License-Identifier: Apache-2.0
#import <Foundation/NSItemProvider.h>
#import <Foundation/NSURL.h>
#import <Foundation/NSString.h>
static inline _Bool TirolOffers(NSItemProvider *item, const char *identifier) {
    return [item hasItemConformingToTypeIdentifier:[NSString stringWithUTF8String:identifier]];
}
static inline NSURL *TirolURL(const char *s) {
    return [NSURL URLWithString:[NSString stringWithUTF8String:s]];
}
