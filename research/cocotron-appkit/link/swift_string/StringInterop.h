// SPDX-License-Identifier: Apache-2.0
#include <objc/NSObject.h>
#include <stdarg.h>
#if __has_include(<TirolSharedURL.h>)
#include <TirolSharedURL.h>
#else
#pragma clang assume_nonnull begin
@interface NSString : NSObject
- (nullable instancetype)initWithBytes:(const void *)bytes length:(unsigned long)length encoding:(unsigned long)encoding;
- (const char * _Nullable)UTF8String;
- (unsigned long)lengthOfBytesUsingEncoding:(unsigned long)encoding;
@end
#pragma clang assume_nonnull end
#endif

#pragma clang assume_nonnull begin
typedef struct _NSRange { unsigned long location, length; } NSRange;
typedef enum __attribute__((enum_extensibility(open))) NSComparisonResult : long {
    NSOrderedAscending = -1, NSOrderedSame = 0, NSOrderedDescending = 1
} NSComparisonResult;
typedef enum __attribute__((flag_enum, enum_extensibility(open))) NSStringCompareOptions : unsigned long {
    NSCaseInsensitiveSearch = 1, NSLiteralSearch = 2, NSBackwardsSearch = 4,
    NSAnchoredSearch = 8, NSNumericSearch = 64, NSDiacriticInsensitiveSearch = 128,
    NSWidthInsensitiveSearch = 256, NSForcedOrderingSearch = 512, NSRegularExpressionSearch = 1024
} NSStringCompareOptions;

@interface NSCharacterSet : NSObject
+ (instancetype)whitespaceCharacterSet;
+ (instancetype)newlineCharacterSet;
+ (instancetype)whitespaceAndNewlineCharacterSet;
@end
@interface NSArray : NSObject
- (unsigned long)count;
- (id)objectAtIndex:(unsigned long)index;
@end
@interface NSString (TirolString)
+ (instancetype)stringWithCharacters:(const unsigned short *)chars length:(unsigned long)count;
- (instancetype)initWithString:(NSString *)str;
- (instancetype)initWithFormat:(NSString *)format arguments:(va_list)args;
- (unsigned long)length;
- (void)getCharacters:(unsigned short *)chars range:(NSRange)range;
- (NSString *)capitalizedString;
- (NSArray *)componentsSeparatedByCharactersInSet:(NSCharacterSet *)set;
- (NSString *)stringByTrimmingCharactersInSet:(NSCharacterSet *)set;
- (NSComparisonResult)caseInsensitiveCompare:(NSString *)str;
- (NSComparisonResult)localizedCaseInsensitiveCompare:(NSString *)str;
- (BOOL)localizedCaseInsensitiveContainsString:(NSString *)str;
- (BOOL)containsString:(NSString *)str;
- (NSRange)rangeOfString:(NSString *)str options:(NSStringCompareOptions)options range:(NSRange)range locale:(nullable id)locale;
- (NSString *)stringByReplacingOccurrencesOfString:(NSString *)str withString:(NSString *)other options:(NSStringCompareOptions)options range:(NSRange)range;
@end

static inline NSString *TSMake(const unsigned short *units, unsigned long count) {
    return [NSString stringWithCharacters:units length:count];
}
static inline void TSCopy(NSString *s, unsigned short *units, unsigned long count) {
    [s getCharacters:units range:(NSRange){0, count}];
}
static inline unsigned long TSLength(NSString *s) { return [s length]; }
static inline NSCharacterSet *TSWhitespace(void) { return [NSCharacterSet whitespaceCharacterSet]; }
static inline NSCharacterSet *TSNewline(void) { return [NSCharacterSet newlineCharacterSet]; }
static inline NSCharacterSet *TSBoth(void) { return [NSCharacterSet whitespaceAndNewlineCharacterSet]; }
static inline NSString *TSCapital(NSString *s) { return [s capitalizedString]; }
static inline NSString *TSTrim(NSString *s, NSCharacterSet *set) { return [s stringByTrimmingCharactersInSet:set]; }
static inline NSArray *TSSplit(NSString *s, NSCharacterSet *set) { return [s componentsSeparatedByCharactersInSet:set]; }
static inline unsigned long TSCount(NSArray *a) { return [a count]; }
static inline NSString *TSPart(NSArray *a, unsigned long i) { return [a objectAtIndex:i]; }
static inline NSComparisonResult TSCompare(NSString *a, NSString *b, _Bool localized) {
    return localized ? [a localizedCaseInsensitiveCompare:b] : [a caseInsensitiveCompare:b];
}
static inline _Bool TSContains(NSString *a, NSString *b, _Bool localized) {
    return localized ? [a localizedCaseInsensitiveContainsString:b] : [a containsString:b];
}
static inline NSRange TSFind(NSString *a, NSString *b, NSStringCompareOptions opts, NSRange range, NSObject *_Nullable locale) {
    return [a rangeOfString:b options:opts range:range locale:locale];
}
static inline NSString *TSReplace(NSString *a, NSString *b, NSString *c, NSStringCompareOptions opts, NSRange range) {
    return [a stringByReplacingOccurrencesOfString:b withString:c options:opts range:range];
}
static inline unsigned long TSByteCount(NSString *s, unsigned long encoding) { return [s lengthOfBytesUsingEncoding:encoding]; }
static inline NSString *TSFormat(NSString *format, va_list args) { return [[NSString alloc] initWithFormat:format arguments:args]; }
#pragma clang assume_nonnull end
